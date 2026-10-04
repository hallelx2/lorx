//! Language packs: one per language, each turning a file's text into facts. Everything after
//! this layer reads facts, so adding a language means adding a pack and nothing else.

use std::collections::BTreeMap;

use tree_sitter::{Language, Node, Parser, Tree};

use crate::fact::{Fact, FactKind};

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
}

impl BodyStats {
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
    }
}

/// Words a SQL statement starts with.
const SQL_START: &[&str] = &[
    "select", "insert", "update", "delete", "with", "create", "alter", "drop", "replace", "upsert",
    "merge", "truncate",
];
/// One of these must appear too, so prose like "Delete this branch?" is not taken for SQL.
const SQL_BODY: &[&str] = &[
    " from ", " into ", " set ", " table ", " values", " where ", " index ", " join ",
];

/// Whether a string literal's content is a SQL statement.
pub(crate) fn looks_like_sql(s: &str) -> bool {
    let t = s.trim_start().trim_start_matches('(').trim_start();
    let first: String = t
        .chars()
        .take_while(|c| c.is_ascii_alphabetic())
        .collect::<String>()
        .to_ascii_lowercase();
    if !SQL_START.contains(&first.as_str()) {
        return false;
    }
    let spaced = format!(
        " {} ",
        t.split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .to_ascii_lowercase()
    );
    SQL_BODY.iter().any(|w| spaced.contains(w))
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
    }
}
