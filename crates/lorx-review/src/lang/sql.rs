//! SQL: tables, columns and schema changes from `.sql` files, and which tables a query reads or
//! writes (used for SQL found inside other languages too).

use std::collections::{BTreeMap, BTreeSet};

use tree_sitter::Node;

use super::{Extracted, LanguagePack, canonical, collapse, fact, field_text, line, parse, text};
use crate::fact::FactKind;

pub struct Sql;

impl LanguagePack for Sql {
    fn name(&self) -> &'static str {
        "sql"
    }

    fn handles(&self, path: &str) -> bool {
        path.ends_with(".sql")
    }

    fn extract(&self, _path: &str, source: &str) -> Extracted {
        let Some(tree) = parse(tree_sitter_sequel::LANGUAGE.into(), source) else {
            return Extracted {
                facts: Vec::new(),
                partial: true,
            };
        };
        let root = tree.root_node();
        let mut facts = Vec::new();
        let mut cursor = root.walk();
        let statements = root
            .children(&mut cursor)
            .filter(|n| n.kind() == "statement");
        for stmt in statements {
            let Some(body) = body_of(stmt) else {
                continue;
            };
            let whole = canonical(stmt, source, &|_| false, true);
            let at = line(stmt);
            match body.kind() {
                "create_table" => {
                    let Some(table) = object_name(body, source) else {
                        continue;
                    };
                    let mut columns = Vec::new();
                    if let Some(defs) = child_of_kind(body, "column_definitions") {
                        let mut c = defs.walk();
                        for def in defs.named_children(&mut c) {
                            if def.kind() != "column_definition" {
                                continue;
                            }
                            let Some(name) = field_text(def, "name", source) else {
                                continue;
                            };
                            let name_node = def.child_by_field_name("name");
                            let definition = canonical(
                                def,
                                source,
                                &|n| Some(n.id()) == name_node.map(|m| m.id()),
                                true,
                            );
                            columns.push(format!("{} {definition}", unquote(name)));
                            facts.push(fact(
                                FactKind::Column,
                                format!("{table}.{}", unquote(name)),
                                definition,
                                line(def),
                            ));
                        }
                    }
                    facts.push(fact(FactKind::Table, table, columns.join(", "), at));
                }
                "alter_table" => {
                    let Some(table) = object_name(body, source) else {
                        continue;
                    };
                    let mut c = body.walk();
                    for op in body.named_children(&mut c) {
                        let column = match op.kind() {
                            "add_column" => child_of_kind(op, "column_definition")
                                .and_then(|d| field_text(d, "name", source)),
                            "drop_column" | "alter_column" => field_text(op, "name", source),
                            "rename_column" => field_text(op, "old_name", source),
                            "object_reference" | "keyword_alter" | "keyword_table" => continue,
                            _ => None,
                        };
                        let target = match column {
                            Some(col) => format!("{table}.{}", unquote(col)),
                            None => table.clone(),
                        };
                        // The operation's own text: one ALTER can add a column with a
                        // default and another without, and each is judged alone.
                        facts.push(fact(
                            FactKind::Migration,
                            format!("{} {target}", op.kind()),
                            canonical(op, source, &|_| false, true),
                            line(op),
                        ));
                    }
                }
                "drop_table" | "drop_index" | "drop_view" | "create_index" | "create_view"
                | "rename_object" => {
                    let target = object_name(body, source)
                        .or_else(|| field_text(body, "column", source).map(unquote))
                        .unwrap_or_default();
                    facts.push(fact(
                        FactKind::Migration,
                        format!("{} {target}", body.kind()),
                        whole,
                        at,
                    ));
                }
                _ => {
                    // Keyed by what the statement does, not where it sits: adding a statement
                    // above must not make every later one look changed. Two statements with
                    // the same verb and tables become `key#2` in line order.
                    let tables = tables_in(stmt, source);
                    let names: Vec<&str> = tables.iter().map(|(t, _)| t.as_str()).collect();
                    let owner = format!("{} {}", body.kind(), names.join(","));
                    facts.push(fact(FactKind::Query, owner.clone(), collapse(&whole), at));
                    for (table, op) in tables {
                        facts.push(fact(
                            FactKind::QueryTable,
                            format!("{owner} -> {table}"),
                            op,
                            at,
                        ));
                    }
                }
            }
        }
        Extracted {
            facts,
            partial: root.has_error(),
        }
    }
}

/// The statement proper, past any `WITH ...` clause: `WITH old AS (...) DELETE FROM jobs` is a
/// delete.
fn body_of(stmt: Node) -> Option<Node> {
    let mut c = stmt.walk();
    stmt.named_children(&mut c)
        .find(|n| !matches!(n.kind(), "keyword_with" | "cte") && !crate::lang::is_comment(*n))
}

fn child_of_kind<'t>(node: Node<'t>, kind: &str) -> Option<Node<'t>> {
    let mut c = node.walk();
    node.named_children(&mut c).find(|n| n.kind() == kind)
}

fn object_name(node: Node, source: &str) -> Option<String> {
    child_of_kind(node, "object_reference").map(|r| reference(r, source))
}

/// `schema.table` as written, without quotes.
fn reference(node: Node, source: &str) -> String {
    unquote(&collapse(text(node, source)).replace(' ', ""))
}

fn unquote(s: &str) -> String {
    s.chars()
        .filter(|c| !matches!(c, '"' | '`' | '[' | ']'))
        .collect()
}

/// The tables a SQL string touches, each with `read`, `write` or `ddl`.
pub(crate) fn tables(sql: &str) -> Vec<(String, &'static str)> {
    let Some(tree) = parse(tree_sitter_sequel::LANGUAGE.into(), sql) else {
        return Vec::new();
    };
    let root = tree.root_node();
    let mut all: BTreeMap<String, BTreeSet<&'static str>> = BTreeMap::new();
    let mut cursor = root.walk();
    for stmt in root
        .children(&mut cursor)
        .filter(|n| n.kind() == "statement")
    {
        for (t, op) in tables_in(stmt, sql) {
            all.entry(t).or_default().insert(op);
        }
    }
    all.into_iter()
        .map(|(t, ops)| {
            let op = if ops.contains("ddl") {
                "ddl"
            } else if ops.contains("write") {
                "write"
            } else {
                "read"
            };
            (t, op)
        })
        .collect()
}

fn tables_in(stmt: Node, source: &str) -> Vec<(String, &'static str)> {
    let first = body_of(stmt).map(|n| n.kind()).unwrap_or_default();
    let ctes = cte_names(stmt, source);
    let mut out: BTreeMap<String, &'static str> = BTreeMap::new();
    visit(stmt, &mut |node| {
        if node.kind() != "object_reference" {
            return;
        }
        let Some(parent) = node.parent() else {
            return;
        };
        let op = match parent.kind() {
            "insert" => "write",
            "relation" if parent.parent().map(|g| g.kind()) == Some("update") => "write",
            "from" if first == "delete" => "write",
            "relation" | "from" | "join" => "read",
            "create_table" | "alter_table" | "drop_table" | "create_index" | "create_view"
            | "drop_view" | "rename_object" => "ddl",
            _ => return,
        };
        let name = reference(node, source);
        if ctes.contains(&name.to_ascii_lowercase()) {
            return;
        }
        let entry = out.entry(name).or_insert(op);
        if rank(op) > rank(entry) {
            *entry = op;
        }
    });
    out.into_iter().collect()
}

fn rank(op: &str) -> u8 {
    match op {
        "ddl" => 2,
        "write" => 1,
        _ => 0,
    }
}

/// Names defined by `WITH name AS (...)`, which are not tables.
fn cte_names(stmt: Node, source: &str) -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    visit(stmt, &mut |node| {
        if node.kind() == "cte"
            && let Some(id) = node.named_child(0).filter(|n| n.kind() == "identifier")
        {
            names.insert(unquote(text(id, source)).to_ascii_lowercase());
        }
    });
    names
}

fn visit<'t>(node: Node<'t>, f: &mut dyn FnMut(Node<'t>)) {
    f(node);
    let mut c = node.walk();
    for child in node.children(&mut c) {
        visit(child, f);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fact::Fact;

    fn facts(src: &str) -> Vec<Fact> {
        crate::fact::finish(Sql.extract("m.sql", src).facts)
    }

    fn get<'f>(facts: &'f [Fact], kind: FactKind, key: &str) -> Option<&'f Fact> {
        facts.iter().find(|f| f.kind == kind && f.key == key)
    }

    #[test]
    fn tables_and_columns() {
        let f = facts("CREATE TABLE runs (\n  id TEXT PRIMARY KEY,\n  org_id TEXT NOT NULL\n);");
        assert_eq!(
            get(&f, FactKind::Table, "runs").unwrap().value,
            "id text primary key, org_id text not null"
        );
        assert_eq!(
            get(&f, FactKind::Column, "runs.org_id").unwrap().value,
            "text not null"
        );
        assert_eq!(get(&f, FactKind::Column, "runs.org_id").unwrap().line, 3);
    }

    #[test]
    fn schema_changes() {
        let f = facts(
            "ALTER TABLE runs DROP COLUMN n;\nALTER TABLE runs ADD COLUMN x TEXT NOT NULL;\nDROP TABLE old;\nALTER TABLE runs RENAME COLUMN a TO b;",
        );
        let keys: Vec<_> = f
            .iter()
            .filter(|f| f.kind == FactKind::Migration)
            .map(|f| f.key.as_str())
            .collect();
        assert_eq!(
            keys,
            [
                "add_column runs.x",
                "drop_column runs.n",
                "drop_table old",
                "rename_column runs.a"
            ]
        );
    }

    #[test]
    fn reads_and_writes() {
        assert_eq!(
            tables("SELECT r.id FROM runs r JOIN orgs o ON o.id = r.org_id WHERE r.org_id = ?"),
            [("orgs".to_string(), "read"), ("runs".to_string(), "read")]
        );
        assert_eq!(
            tables("INSERT INTO runs (id) VALUES ($1)"),
            [("runs".to_string(), "write")]
        );
        assert_eq!(
            tables("UPDATE runs SET x = 1 WHERE id = 2"),
            [("runs".to_string(), "write")]
        );
        assert_eq!(
            tables("DELETE FROM jobs WHERE id = 2"),
            [("jobs".to_string(), "write")]
        );
    }

    #[test]
    fn a_with_clause_does_not_hide_the_write() {
        assert_eq!(
            tables(
                "WITH old AS (SELECT id FROM runs) DELETE FROM jobs WHERE id IN (SELECT id FROM old)"
            ),
            [("jobs".to_string(), "write"), ("runs".to_string(), "read")]
        );
        assert_eq!(
            tables("WITH n AS (SELECT 1 AS x) UPDATE runs SET x = (SELECT x FROM n)"),
            [("runs".to_string(), "write")]
        );
    }

    #[test]
    fn a_new_statement_above_does_not_change_the_ones_below() {
        let strip = |f: &[Fact]| {
            f.iter()
                .filter(|f| matches!(f.kind, FactKind::Query | FactKind::QueryTable))
                .map(|f| (f.kind, f.key.clone(), f.value.clone()))
                .collect::<Vec<_>>()
        };
        let before = facts("SELECT id FROM runs;\nDELETE FROM jobs WHERE id = 1;");
        let after =
            facts("UPDATE orgs SET n = 1;\nSELECT id FROM runs;\nDELETE FROM jobs WHERE id = 1;");
        let added: Vec<_> = strip(&after)
            .into_iter()
            .filter(|f| !strip(&before).contains(f))
            .map(|(_, k, _)| k)
            .collect();
        assert_eq!(added, ["update orgs", "update orgs -> orgs"]);
        assert!(strip(&before).iter().all(|f| strip(&after).contains(f)));
    }

    #[test]
    fn formatting_does_not_change_facts() {
        let a = facts("create table t (a int not null, b text);");
        let b = facts("CREATE TABLE t (\n  a INT NOT NULL,\n  b TEXT\n);");
        let strip = |f: &[Fact]| {
            f.iter()
                .map(|f| (f.kind, f.key.clone(), f.value.clone()))
                .collect::<Vec<_>>()
        };
        assert_eq!(strip(&a), strip(&b));
    }
}
