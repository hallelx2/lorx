//! Language packs: one per language, each turning a file's text into facts. Everything after
//! this layer reads facts, so adding a language means adding a pack and nothing else.

use std::collections::BTreeMap;

use tree_sitter::{Language, Node, Parser, Tree};

use crate::fact::{Fact, FactKind};

pub mod flow;
pub mod openapi;
pub mod rust;
pub mod sql;
pub mod typescript;

/// What a pack read from one file.
pub struct Extracted {
    pub facts: Vec<Fact>,
    /// The parser had to recover from syntax errors.
    pub partial: bool,
}

pub trait LanguagePack: Sync {
    fn name(&self) -> &'static str;
    fn handles(&self, path: &str) -> bool;
    fn extract(&self, path: &str, source: &str) -> Extracted;
}

static PACKS: [&dyn LanguagePack; 4] = [
    &rust::Rust,
    &typescript::TypeScript,
    &sql::Sql,
    &openapi::OpenApi,
];

/// Every pack, in the order they are asked.
pub fn packs() -> &'static [&'static dyn LanguagePack] {
    &PACKS
}

/// The pack that reads this path, if any.
pub fn pack_for(path: &str) -> Option<&'static dyn LanguagePack> {
    PACKS.iter().copied().find(|p| p.handles(path))
}

pub(crate) fn parse(language: Language, source: &str) -> Option<Tree> {
    let mut parser = Parser::new();
    parser.set_language(&language).ok()?;
    parser.parse(source, None)
}

pub(crate) fn text<'s>(node: Node, source: &'s str) -> &'s str {
    &source[node.byte_range()]
}

pub(crate) fn line(node: Node) -> u32 {
    u32::try_from(node.start_position().row + 1).unwrap_or(u32::MAX)
}

pub(crate) fn field_text<'s>(node: Node, field: &str, source: &'s str) -> Option<&'s str> {
    node.child_by_field_name(field).map(|n| text(n, source))
}

pub(crate) fn fact(
    kind: FactKind,
    key: impl Into<String>,
    value: impl Into<String>,
    line: u32,
) -> Fact {
    Fact {
        kind,
        key: key.into(),
        value: value.into(),
        line,
    }
}

/// Node kinds written out whole as one token (string and character literals), so their insides
/// are never re-spaced.
const LITERALS: &[&str] = &[
    "string_literal",
    "raw_string_literal",
    "char_literal",
    "string",
    "template_string",
];

/// Writes a node's tokens in one canonical spacing, so formatting (line breaks, indentation,
/// trailing commas, comments) never changes a fact's value. `skip` leaves out subtrees, such as
/// a function's body; `fold_keywords` lowercases SQL keywords.
pub(crate) fn canonical(
    node: Node,
    source: &str,
    skip: &dyn Fn(Node) -> bool,
    fold_keywords: bool,
) -> String {
    let mut out = Canon::default();
    leaves(node, source, skip, fold_keywords, &mut out);
    out.text
}

fn leaves(node: Node, source: &str, skip: &dyn Fn(Node) -> bool, fold: bool, out: &mut Canon) {
    if skip(node) || is_comment(node) {
        return;
    }
    if node.child_count() == 0 || LITERALS.contains(&node.kind()) {
        let t = text(node, source);
        if t.trim().is_empty() {
            return;
        }
        if fold && node.kind().starts_with("keyword_") {
            out.push(&t.to_ascii_lowercase());
        } else {
            out.push(t);
        }
        return;
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        leaves(child, source, skip, fold, out);
    }
}

pub(crate) fn is_comment(node: Node) -> bool {
    matches!(
        node.kind(),
        "comment" | "line_comment" | "block_comment" | "marginalia"
    )
}

#[derive(Default)]
struct Canon {
    text: String,
    prev: String,
}

/// Operators written with a space on each side.
const SPACED: &[&str] = &[
    "->", "=>", "=", "==", "===", "!=", "!==", "<=", ">=", "+=", "-=", "&&", "||", "??", "|", "+",
];
const CLOSERS: &[&str] = &[")", "]", "}", ">"];

impl Canon {
    fn push(&mut self, tok: &str) {
        // A comma left by a skipped item (a private field between public ones, or the first
        // one) has nothing to separate.
        if tok == "," && matches!(self.prev.as_str(), "," | "{" | "(" | "[" | "") {
            return;
        }
        if CLOSERS.contains(&tok) && self.prev == "," {
            // A trailing comma is formatting, not meaning.
            self.text.pop();
            self.prev = "x".into();
        }
        if spaced(&self.prev, tok) {
            self.text.push(' ');
        }
        self.text.push_str(tok);
        self.prev.clear();
        self.prev.push_str(tok);
    }
}

fn spaced(prev: &str, tok: &str) -> bool {
    if prev.is_empty() {
        return false;
    }
    if tok == "}" {
        return prev != "{";
    }
    if tok == "{" || prev == "{" || matches!(prev, "," | ";" | ":") {
        return true;
    }
    if SPACED.contains(&tok) || SPACED.contains(&prev) {
        return true;
    }
    let first = tok.chars().next().unwrap_or(' ');
    let last = prev.chars().last().unwrap_or(' ');
    let wordy = |c: char| c.is_alphanumeric() || c == '_' || c == '$';
    let quote = |c: char| matches!(c, '"' | '\'' | '`');
    (wordy(last) && (wordy(first) || quote(first)))
        || (quote(last) && wordy(first) && prev.len() > 1)
        || (matches!(prev, ")" | "]" | ">") && wordy(first))
}

/// Complexity and calls counted over a function body.
#[derive(Default)]
pub(crate) struct BodyStats {
    pub decisions: u32,
    pub calls: BTreeMap<String, u32>,
    /// The function these are about.
    pub owner: String,
    /// What each loop the scan is inside iterates over (`""` when it is not a collection).
    pub loops: Vec<String>,
    /// Calls inside loops worth reporting: (kind, how many, first line), where kind is
    /// `round_trip` or `alloc`.
    pub loop_calls: BTreeMap<String, (&'static str, u32, u32)>,
    /// Data-flow facts found in the body (sinks, dynamic SQL and shell, secrets, nested loops).
    pub flow: Vec<Fact>,
}

impl BodyStats {
    pub(crate) fn new(owner: &str) -> BodyStats {
        BodyStats {
            owner: owner.to_string(),
            ..BodyStats::default()
        }
    }

    /// A sensitive name reaching `via` (`log`, `error` or `response`).
    pub(crate) fn sink(
        &mut self,
        sink: &str,
        via: &str,
        name: &str,
        sensitivity: flow::Sensitivity,
        at: u32,
        source: &str,
    ) {
        // The line, and the lines around it: a fix is a patch, and `git apply` wants context.
        let lines = source.lines().count() as u32;
        let around = |l: u32| (l >= 1 && l <= lines).then(|| line_text(source, l));
        let value = serde_json::json!({
            "sink": sink,
            "via": via,
            "name": name,
            "sensitivity": sensitivity,
            "text": line_text(source, at),
            "before": around(at.wrapping_sub(1)),
            "after": around(at + 1),
        });
        // Keyed by what the line says, not where it is: a second leak added to a function
        // that already had one is a new key (so a new finding), and moving code is not.
        self.flow.push(fact(
            FactKind::Sink,
            format!(
                "{} -> {via} {name} :: {}",
                self.owner,
                collapse(line_text(source, at))
            ),
            value.to_string(),
            at,
        ));
    }

    /// Formatted SQL or shell, keyed by its text (not its position, which a new statement
    /// above it would shift).
    pub(crate) fn dynamic(&mut self, kind: FactKind, text: &str, at: u32) {
        let text = collapse(text);
        self.flow
            .push(fact(kind, format!("{} -> {text}", self.owner), text, at));
    }

    /// A credential in code, keyed by its kind and fingerprint: a second one, or a rotated
    /// one, is a new key.
    pub(crate) fn secret(&mut self, kind: &str, literal: &str, at: u32) {
        let fp = flow::fingerprint(literal);
        self.flow.push(fact(
            FactKind::Secret,
            format!("{} -> {kind} {fp}", self.owner),
            fp,
            at,
        ));
    }

    /// Entering a loop over `expr` (whose header is `header`): a loop over the same thing it
    /// is already inside is quadratic.
    pub(crate) fn enter_loop(&mut self, expr: &str, at: u32, header: &str) {
        if !expr.is_empty() && self.loops.iter().any(|l| l == expr) {
            self.flow.push(fact(
                FactKind::NestedLoop,
                format!("{} -> {expr} :: {}", self.owner, collapse(header)),
                expr,
                at,
            ));
        }
        self.loops.push(expr.to_string());
    }

    pub(crate) fn leave_loop(&mut self) {
        self.loops.pop();
    }

    /// A call made inside a loop: kept when it is a round trip or an allocation.
    pub(crate) fn loop_call(&mut self, callee: &str, full: &str, at: u32) {
        if self.loops.is_empty() {
            return;
        }
        let leaf = flow::call_leaf(callee);
        // An N+1 is one round trip per item of a collection; paging through results in a
        // `while`/`loop` makes one per page, which is the point of paging.
        let over_items = self.loops.iter().any(|l| !l.is_empty());
        // Judged here, on the whole call (`client.get(u).send`), not later on its short name.
        let kind = if over_items && (flow::is_round_trip(full) || flow::is_round_trip(callee)) {
            "round_trip"
        } else if self.loops.len() >= 2 && matches!(leaf.as_str(), "clone" | "to_vec") {
            // Copies in a doubly nested loop: where the cost multiplies.
            "alloc"
        } else {
            return;
        };
        let e = self
            .loop_calls
            .entry(callee.to_string())
            .or_insert((kind, 0, at));
        e.1 += 1;
    }

    pub(crate) fn facts(&self, owner: &str, line: u32, out: &mut Vec<Fact>) {
        out.push(fact(
            FactKind::Complexity,
            owner,
            (1 + self.decisions).to_string(),
            line,
        ));
        for (callee, n) in &self.calls {
            out.push(fact(
                FactKind::Call,
                format!("{owner} -> {callee}"),
                n.to_string(),
                line,
            ));
        }
        for (callee, (kind, n, at)) in &self.loop_calls {
            out.push(fact(
                FactKind::LoopCall,
                format!("{owner} -> {callee}"),
                format!("{kind} {n}"),
                *at,
            ));
        }
        out.extend(self.flow.iter().cloned());
    }
}

/// The text of a 1-based line, without its newline.
pub(crate) fn line_text(source: &str, line: u32) -> &str {
    source
        .lines()
        .nth(line.saturating_sub(1) as usize)
        .unwrap_or("")
}

/// Every name used inside `{...}` placeholders of a format string: `{token}`, `{x.secret:?}`
/// give `token` and `secret`.
pub(crate) fn inline_format_names(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let b = s.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'{' {
            if b.get(i + 1) == Some(&b'{') {
                i += 2;
                continue;
            }
            if let Some(end) = s[i..].find('}') {
                let inner = &s[i + 1..i + end];
                let expr = inner.split(':').next().unwrap_or("").trim();
                if let Some(last) = expr.rsplit('.').next()
                    && !last.is_empty()
                    && last.chars().all(|c| c.is_alphanumeric() || c == '_')
                {
                    out.push(last.to_string());
                }
                i += end + 1;
                continue;
            }
        }
        i += 1;
    }
    out
}

/// Whether a format string has at least one `{...}` placeholder (`{{` is a literal brace).
pub(crate) fn has_placeholder(s: &str) -> bool {
    let b = s.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'{' {
            if b.get(i + 1) == Some(&b'{') {
                i += 2;
                continue;
            }
            return true;
        }
        i += 1;
    }
    false
}

/// Words a SQL statement starts with.
/// The words a statement starts with, each with what its grammar requires later, so prose
/// ("Delete this branch?", "Merge main into feature", "Update available from 1.2") is not
/// taken for SQL.
const SQL_GRAMMAR: &[(&str, &[&str])] = &[
    ("select", &[" from ", " where "]),
    ("insert", &[" into "]),
    ("update", &[" set "]),
    ("delete", &[" from "]),
    ("with", &[" as ("]),
    (
        "create",
        &[" table ", " index ", " view ", " trigger ", " schema "],
    ),
    ("alter", &[" table "]),
    (
        "drop",
        &[" table ", " index ", " view ", " column ", " schema "],
    ),
    ("replace", &[" into "]),
    ("upsert", &[" into "]),
    ("merge", &[" using "]),
    ("truncate", &[" table "]),
];

/// Whether a string literal's content is a SQL statement.
pub(crate) fn looks_like_sql(s: &str) -> bool {
    let t = s.trim_start().trim_start_matches('(').trim_start();
    let first: String = t
        .chars()
        .take_while(|c| c.is_ascii_alphabetic())
        .collect::<String>()
        .to_ascii_lowercase();
    let Some((_, needs)) = SQL_GRAMMAR.iter().find(|(w, _)| *w == first) else {
        return false;
    };
    let spaced = format!(
        " {} ",
        t.split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .to_ascii_lowercase()
    );
    needs.iter().any(|w| spaced.contains(w))
}

/// Whitespace collapsed to single spaces.
pub(crate) fn collapse(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Adds `Query` and `QueryTable` facts for a SQL string found in code, owned by `owner`.
pub(crate) fn query_facts(owner: &str, n: usize, sql_text: &str, line: u32, out: &mut Vec<Fact>) {
    out.push(fact(
        FactKind::Query,
        format!("{owner}#{n}"),
        collapse(sql_text),
        line,
    ));
    for (table, op) in sql::tables(sql_text) {
        out.push(fact(
            FactKind::QueryTable,
            format!("{owner} -> {table}"),
            op,
            line,
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sql_is_recognised_without_prose() {
        assert!(looks_like_sql("SELECT id FROM runs WHERE id = ?"));
        assert!(looks_like_sql("\n  insert into runs (id) values ($1)"));
        assert!(looks_like_sql("(SELECT 1 FROM a) UNION (SELECT 2 FROM b)"));
        assert!(!looks_like_sql("Delete this branch?"));
        assert!(!looks_like_sql("update available"));
        assert!(!looks_like_sql("selected"));
        // Commit messages that start like SQL (found on Lorx's own history).
        assert!(!looks_like_sql("Merge change request #{} from {}"));
        assert!(!looks_like_sql(
            "Merge {} into {}\n\nResolved conflicts in:\n{}\n"
        ));
        assert!(!looks_like_sql("Update {} from upstream"));
        assert!(looks_like_sql("MERGE INTO t USING s ON t.id = s.id"));
        assert!(looks_like_sql("UPDATE runs SET x = 1"));
        assert!(looks_like_sql("WITH n AS (SELECT 1) SELECT * FROM n"));
    }
}
