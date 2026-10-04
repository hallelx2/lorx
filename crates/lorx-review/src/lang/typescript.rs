//! TypeScript and JavaScript (TSX for `.tsx`/`.jsx`): declarations with their signatures,
//! exports, imports, calls and complexity per function, file directives such as `"use client"`,
//! and SQL in strings. Keys are names within the file (`Class.method` for members).

use std::collections::{BTreeMap, HashMap};

use tree_sitter::{Language, Node};

use super::{
    BodyStats, Extracted, LanguagePack, canonical, collapse, fact, field_text, line,
    looks_like_sql, parse, query_facts, text,
};
use crate::fact::{Fact, FactKind};

pub struct TypeScript;

const EXTENSIONS: &[&str] = &[".ts", ".mts", ".cts", ".js", ".mjs", ".cjs", ".tsx", ".jsx"];

impl LanguagePack for TypeScript {
    fn name(&self) -> &'static str {
        "typescript"
    }

    fn handles(&self, path: &str) -> bool {
        !path.ends_with(".d.ts") && EXTENSIONS.iter().any(|e| path.ends_with(e))
    }

    fn extract(&self, path: &str, source: &str) -> Extracted {
        let language: Language = if path.ends_with(".tsx") || path.ends_with(".jsx") {
            tree_sitter_typescript::LANGUAGE_TSX.into()
        } else {
            tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into()
        };
        let Some(tree) = parse(language, source) else {
            return Extracted {
                facts: Vec::new(),
                partial: true,
            };
        };
        let root = tree.root_node();
        let mut walk = Walk {
            source,
            facts: Vec::new(),
            owners: HashMap::new(),
            exported: export_list(root, source),
        };
        walk.directives(root);
        walk.program(root);
        walk.queries(root);
        Extracted {
            facts: walk.facts,
            partial: root.has_error(),
        }
    }
}

struct Walk<'s> {
    source: &'s str,
    facts: Vec<Fact>,
    owners: HashMap<usize, String>,
    /// Local names exported by `export { a, b as c }`, with the names they are exported as.
    exported: BTreeMap<String, Vec<String>>,
}

/// Names exported by export clauses without a declaration.
fn export_list(root: Node, source: &str) -> BTreeMap<String, Vec<String>> {
    let mut out: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut c = root.walk();
    for stmt in root.named_children(&mut c) {
        if stmt.kind() != "export_statement" || stmt.child_by_field_name("source").is_some() {
            continue;
        }
        let mut c2 = stmt.walk();
        for clause in stmt
            .named_children(&mut c2)
            .filter(|n| n.kind() == "export_clause")
        {
            let mut c3 = clause.walk();
            for spec in clause.named_children(&mut c3) {
                let Some(name) = field_text(spec, "name", source) else {
                    continue;
                };
                let alias = field_text(spec, "alias", source).unwrap_or(name);
                out.entry(name.to_string())
                    .or_default()
                    .push(alias.to_string());
            }
        }
    }
    out
}

const FUNCTIONS: &[&str] = &[
    "function_declaration",
    "generator_function_declaration",
    "function_expression",
    "arrow_function",
    "method_definition",
    "generator_function",
];

impl Walk<'_> {
    fn directives(&mut self, root: Node) {
        let mut c = root.walk();
        for stmt in root.named_children(&mut c) {
            if crate::lang::is_comment(stmt) {
                continue;
            }
            let directive = (stmt.kind() == "expression_statement")
                .then(|| stmt.named_child(0))
                .flatten()
                .filter(|s| s.kind() == "string");
            match directive {
                Some(s) => {
                    let t = text(s, self.source);
                    let inner = t.trim_matches(|c| c == '"' || c == '\'');
                    self.facts
                        .push(fact(FactKind::Directive, inner, "", line(stmt)));
                }
                None => break,
            }
        }
    }

    fn program(&mut self, root: Node) {
        let mut c = root.walk();
        let stmts: Vec<Node> = root.named_children(&mut c).collect();
        for stmt in stmts {
            match stmt.kind() {
                "export_statement" => self.export(stmt),
                "import_statement" => {
                    let Some(from) = stmt.child_by_field_name("source") else {
                        continue;
                    };
                    let from = text(from, self.source).trim_matches(|c| c == '"' || c == '\'');
                    let mut c2 = stmt.walk();
                    let what = stmt
                        .named_children(&mut c2)
                        .find(|n| n.kind() == "import_clause")
                        .map(|n| canonical(n, self.source, &|_| false, false))
                        .unwrap_or_default();
                    self.facts
                        .push(fact(FactKind::Import, from, what, line(stmt)));
                }
                _ => self.declaration(stmt, None),
            }
        }
    }

    fn export(&mut self, stmt: Node) {
        let src = self.source;
        if let Some(from) = stmt.child_by_field_name("source") {
            // A re-export is part of this module's API.
            let value = canonical(stmt, src, &|_| false, false);
            let from = text(from, src).trim_matches(|c| c == '"' || c == '\'');
            self.facts.push(fact(
                FactKind::PublicApi,
                format!("export from {from}"),
                value,
                line(stmt),
            ));
            return;
        }
        let is_default = {
            let mut c = stmt.walk();
            stmt.children(&mut c).any(|n| n.kind() == "default")
        };
        if let Some(decl) = stmt.child_by_field_name("declaration") {
            let alias = is_default.then(|| "default".to_string());
            self.declaration(decl, Some(alias));
        } else if let Some(value) = stmt.child_by_field_name("value") {
            let shown = match value.kind() {
                "identifier" => text(value, src).to_string(),
                k if FUNCTIONS.contains(&k) => {
                    self.function(value, "default", true, None);
                    return;
                }
                k => format!("<{k}>"),
            };
            self.facts
                .push(fact(FactKind::PublicApi, "default", shown, line(stmt)));
        }
    }

    /// `exported` is `Some(alias)` inside an export statement (`Some(Some("default"))` for a
    /// default export), `None` for a plain declaration, which may still be exported by name.
    fn declaration(&mut self, decl: Node, exported: Option<Option<String>>) {
        let src = self.source;
        let name = field_text(decl, "name", src).map(str::to_string);
        let public_as = |this: &Self, name: &str| this.public_as(&exported, name);
        match decl.kind() {
            "function_declaration" | "generator_function_declaration" => {
                let Some(n) = name else { return };
                let names = public_as(self, &n);
                self.function(decl, &n, false, Some(&names));
            }
            "class_declaration" | "abstract_class_declaration" => {
                let Some(n) = name else { return };
                let names = public_as(self, &n);
                self.class(decl, &n, &names);
            }
            "interface_declaration" | "type_alias_declaration" | "enum_declaration" => {
                let Some(n) = name else { return };
                let value = canonical(decl, src, &|_| false, false);
                for p in public_as(self, &n) {
                    self.facts
                        .push(fact(FactKind::PublicApi, p, value.clone(), line(decl)));
                }
                self.facts
                    .push(fact(FactKind::Symbol, n, value, line(decl)));
            }
            "lexical_declaration" | "variable_declaration" => {
                let mut c = decl.walk();
                let declarators: Vec<Node> = decl
                    .named_children(&mut c)
                    .filter(|d| d.kind() == "variable_declarator")
                    .collect();
                for d in declarators {
                    let Some(n) = field_text(d, "name", src).map(str::to_string) else {
                        continue;
                    };
                    let names = public_as(self, &n);
                    match d.child_by_field_name("value") {
                        Some(v) if FUNCTIONS.contains(&v.kind()) => {
                            self.function_value(d, v, &n, &names);
                        }
                        value => {
                            let shown = match (d.child_by_field_name("type"), value) {
                                (Some(t), _) => {
                                    format!("{n}{}", canonical(t, src, &|_| false, false))
                                }
                                (None, Some(v)) => format!("{n} = <{}>", v.kind()),
                                (None, None) => n.clone(),
                            };
                            for p in &names {
                                self.facts.push(fact(
                                    FactKind::PublicApi,
                                    p.clone(),
                                    shown.clone(),
                                    line(d),
                                ));
                            }
                            self.facts
                                .push(fact(FactKind::Symbol, n.clone(), shown, line(d)));
                            self.owners.insert(d.id(), n);
                        }
                    }
                }
            }
            _ => {}
        }
    }

    /// The names a declaration is exported under: its own (and `default`) inside an export
    /// statement, plus any `export { name as alias }` elsewhere in the file.
    fn public_as(&self, exported: &Option<Option<String>>, name: &str) -> Vec<String> {
        let mut names = match exported {
            Some(Some(alias)) => vec![name.to_string(), alias.clone()],
            Some(None) => vec![name.to_string()],
            None => Vec::new(),
        };
        if let Some(more) = self.exported.get(name) {
            names.extend(more.iter().cloned());
        }
        names.sort();
        names.dedup();
        names
    }

    /// `const f = (a: A): R => ...`: a function under the variable's name.
    fn function_value(&mut self, declarator: Node, value: Node, name: &str, public: &[String]) {
        let src = self.source;
        let body = value.child_by_field_name("body");
        let ty = declarator
            .child_by_field_name("type")
            .map(|t| canonical(t, src, &|_| false, false))
            .unwrap_or_default();
        let signature = format!(
            "const {name}{ty} = {}",
            canonical(value, src, &|n| Some(n) == body, false)
        );
        self.record_function(declarator, value, name, signature, public);
    }

    fn function(
        &mut self,
        node: Node,
        name: &str,
        public_default: bool,
        public: Option<&[String]>,
    ) {
        let body = node.child_by_field_name("body");
        let signature = canonical(node, self.source, &|n| Some(n) == body, false);
        let names: Vec<String> = match public {
            Some(p) => p.to_vec(),
            None if public_default => vec![name.to_string()],
            None => Vec::new(),
        };
        self.record_function(node, node, name, signature, &names);
    }

    fn record_function(
        &mut self,
        at: Node,
        func: Node,
        key: &str,
        signature: String,
        public: &[String],
    ) {
        for p in public {
            self.facts.push(fact(
                FactKind::PublicApi,
                p.clone(),
                signature.clone(),
                line(at),
            ));
        }
        self.facts
            .push(fact(FactKind::Symbol, key, signature, line(at)));
        self.owners.insert(func.id(), key.to_string());
        if let Some(body) = func.child_by_field_name("body") {
            let mut stats = BodyStats::default();
            self.scan(body, &mut stats);
            stats.facts(key, line(at), &mut self.facts);
        }
    }

    fn class(&mut self, decl: Node, name: &str, public: &[String]) {
        let src = self.source;
        let body = decl.child_by_field_name("body");
        let header = canonical(decl, src, &|n| Some(n) == body, false);
        for p in public {
            self.facts.push(fact(
                FactKind::PublicApi,
                p.clone(),
                header.clone(),
                line(decl),
            ));
        }
        self.facts
            .push(fact(FactKind::Symbol, name, header, line(decl)));
        let Some(body) = body else { return };
        let mut c = body.walk();
        let members: Vec<Node> = body.named_children(&mut c).collect();
        for m in members {
            let Some(mn) = field_text(m, "name", src) else {
                continue;
            };
            let key = format!("{name}.{mn}");
            let hidden = mn.starts_with('#') || {
                let mut c2 = m.walk();
                m.children(&mut c2).any(|x| {
                    x.kind() == "accessibility_modifier"
                        && matches!(text(x, src), "private" | "protected")
                })
            };
            let member_public: Vec<String> = if public.is_empty() || hidden {
                Vec::new()
            } else {
                vec![key.clone()]
            };
            match m.kind() {
                "method_definition" | "method_signature" | "abstract_method_signature" => {
                    self.function(m, &key, false, Some(&member_public));
                }
                "public_field_definition" | "property_signature" => {
                    let value = m.child_by_field_name("value");
                    let shown = canonical(m, src, &|n| Some(n) == value, false);
                    for p in &member_public {
                        self.facts.push(fact(
                            FactKind::PublicApi,
                            p.clone(),
                            shown.clone(),
                            line(m),
                        ));
                    }
                    self.facts.push(fact(FactKind::Symbol, key, shown, line(m)));
                }
                _ => {}
            }
        }
    }

    fn scan(&self, node: Node, stats: &mut BodyStats) {
        match node.kind() {
            "if_statement" | "for_statement" | "for_in_statement" | "while_statement"
            | "do_statement" | "switch_case" | "catch_clause" | "ternary_expression" => {
                stats.decisions += 1;
            }
            "binary_expression" => {
                if matches!(
                    field_text(node, "operator", self.source),
                    Some("&&" | "||" | "??")
                ) {
                    stats.decisions += 1;
                }
            }
            "call_expression" => {
                if let Some(f) = node.child_by_field_name("function")
                    && let Some(callee) = self.callee(f)
                {
                    *stats.calls.entry(callee).or_default() += 1;
                }
            }
            "class_declaration" | "function_declaration" => return,
            _ => {}
        }
        let mut c = node.walk();
        for child in node.children(&mut c) {
            self.scan(child, stats);
        }
    }

    fn callee(&self, f: Node) -> Option<String> {
        match f.kind() {
            "identifier" | "member_expression" | "super" | "import" => {
                let full = canonical(f, self.source, &|_| false, false);
                if full.len() <= 48 && !full.contains('(') {
                    Some(full)
                } else {
                    field_text(f, "property", self.source).map(|p| format!(".{p}"))
                }
            }
            _ => None,
        }
    }

    fn queries(&mut self, root: Node) {
        let mut found: Vec<(String, String, u32)> = Vec::new();
        collect_strings(root, self.source, &mut |node, content| {
            if looks_like_sql(content) {
                let owner = owner_of(node, &self.owners).unwrap_or_else(|| "<file>".into());
                found.push((owner, content.to_string(), line(node)));
            }
        });
        let mut counts: HashMap<String, usize> = HashMap::new();
        for (owner, sql, at) in found {
            let n = counts.entry(owner.clone()).or_default();
            *n += 1;
            query_facts(&owner, *n, &sql, at, &mut self.facts);
        }
    }
}

fn owner_of(node: Node, owners: &HashMap<usize, String>) -> Option<String> {
    let mut n = node.parent();
    while let Some(p) = n {
        if let Some(k) = owners.get(&p.id()) {
            return Some(k.clone());
        }
        n = p.parent();
    }
    None
}

/// String and template literal contents; `${...}` in a template becomes `?`.
fn collect_strings(node: Node, source: &str, f: &mut dyn FnMut(Node, &str)) {
    match node.kind() {
        "string" => {
            let t = text(node, source);
            f(node, t.get(1..t.len().saturating_sub(1)).unwrap_or(""));
        }
        "template_string" => {
            let mut s = String::new();
            let mut c = node.walk();
            for part in node.children(&mut c) {
                match part.kind() {
                    "`" => {}
                    "template_substitution" => s.push('?'),
                    _ => s.push_str(text(part, source)),
                }
            }
            f(node, &collapse(&s));
        }
        _ => {
            let mut c = node.walk();
            for child in node.children(&mut c) {
                collect_strings(child, source, f);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn facts(path: &str, src: &str) -> Vec<Fact> {
        crate::fact::finish(TypeScript.extract(path, src).facts)
    }

    fn value(facts: &[Fact], kind: FactKind, key: &str) -> Option<String> {
        facts
            .iter()
            .find(|f| f.kind == kind && f.key == key)
            .map(|f| f.value.clone())
    }

    fn keys(facts: &[Fact], kind: FactKind) -> Vec<String> {
        facts
            .iter()
            .filter(|f| f.kind == kind)
            .map(|f| f.key.clone())
            .collect()
    }

    #[test]
    fn exports_and_signatures() {
        let f = facts(
            "src/a.ts",
            "import { x } from \"./x\";\nexport function plan(w: Workflow,\n  t?: Trigger,\n): Plan { return x(w); }\nfunction hidden() {}\nconst helper = (a: number): number => a + 1;\nexport { helper as plus };\nexport interface Run { id: string; state: State }\nexport default class Store { constructor(private db: Db) {} async save(r: Run): Promise<void> { await this.db.query(`INSERT INTO runs (id) VALUES (${r.id})`); } private secret() {} }",
        );
        assert_eq!(
            value(&f, FactKind::PublicApi, "plan").unwrap(),
            "function plan(w: Workflow, t?: Trigger): Plan"
        );
        assert_eq!(
            keys(&f, FactKind::PublicApi),
            [
                "Run",
                "Store",
                "Store.constructor",
                "Store.save",
                "default",
                "plan",
                "plus"
            ]
        );
        assert_eq!(value(&f, FactKind::Import, "./x").unwrap(), "{ x }");
        assert!(value(&f, FactKind::Symbol, "hidden").is_some());
        assert_eq!(value(&f, FactKind::Call, "plan -> x").unwrap(), "1");
        assert_eq!(
            value(&f, FactKind::Call, "Store.save -> this.db.query").unwrap(),
            "1"
        );
        assert_eq!(
            value(&f, FactKind::Query, "Store.save#1").unwrap(),
            "INSERT INTO runs (id) VALUES (?)"
        );
        assert_eq!(
            value(&f, FactKind::QueryTable, "Store.save -> runs").unwrap(),
            "write"
        );
    }

    #[test]
    fn directives_and_tsx() {
        let f = facts(
            "src/app/page.tsx",
            "'use client';\n// a page\nexport default function Page({ id }: { id: string }) {\n  return id ? <View id={id} /> : null;\n}",
        );
        assert_eq!(keys(&f, FactKind::Directive), ["use client"]);
        assert_eq!(keys(&f, FactKind::PublicApi), ["Page", "default"]);
        assert_eq!(value(&f, FactKind::Complexity, "Page").unwrap(), "2");
    }

    #[test]
    fn formatting_does_not_change_facts() {
        let a = facts(
            "a.ts",
            "export const f = (a: number, b: string): void => { g(a); };",
        );
        let b = facts(
            "a.ts",
            "export const f = (\n  a: number,\n  b: string, // why\n): void => {\n  g(a)\n}",
        );
        let strip = |f: &[Fact]| {
            f.iter()
                .map(|f| (f.kind, f.key.clone(), f.value.clone()))
                .collect::<Vec<_>>()
        };
        assert_eq!(strip(&a), strip(&b));
    }
}
