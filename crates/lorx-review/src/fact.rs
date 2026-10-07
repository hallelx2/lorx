//! Facts: what review knows about one file's content, as a pure function of its bytes.

use serde::{Deserialize, Serialize};
use sha1::{Digest, Sha1};

/// Bumped whenever an extractor changes what it produces, so facts cached under an older
/// version are recomputed instead of compared against new ones.
pub const FACTS_VERSION: u32 = 10;

/// Files above this size are not parsed (generated code, bundles, lockfiles): their facts would
/// cost more than they tell, and one of them could stall a review.
pub const MAX_FILE_BYTES: usize = 2 * 1024 * 1024;

/// What a fact is about. Facts are listed in this order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum FactKind {
    /// Any named item: a function, type, constant, trait, class, method. The value is its
    /// signature (for functions, everything but the body), written canonically.
    Symbol,
    /// A symbol other code can depend on: Rust `pub` (in a `pub` module chain), a TypeScript
    /// export. The value is the part of it that callers see.
    PublicApi,
    /// `use` / `import`: the key is the path imported from.
    Import,
    /// `caller -> callee`, the value how many times.
    Call,
    /// Cyclomatic complexity of a function, as a number.
    Complexity,
    /// A SQL string in code (or a statement in a `.sql` file), whitespace collapsed.
    Query,
    /// `owner -> table`: a query reads or writes a table. The value is `read`, `write` or `ddl`.
    QueryTable,
    /// A table created in SQL; the value is its column list.
    Table,
    /// `table.column` and its definition.
    Column,
    /// A schema change in SQL (`drop_column runs.n`); the value is the statement.
    Migration,
    /// `METHOD /path` from an OpenAPI document; the value is the operation without its prose.
    Route,
    /// A schema in an OpenAPI document's components.
    ApiSchema,
    /// `Schema.property` in an OpenAPI document; the value says whether it is required.
    ApiField,
    /// A file-level directive such as `"use client"`.
    Directive,
    /// `owner -> via name`: a sensitive value (by its name) reaching a log, an error message
    /// or a response. The value is JSON: where it goes, how sensitive it is, and the line's
    /// text (so a fix can redact it).
    Sink,
    /// `owner kind`: a literal that is a real credential. The value is a fingerprint, never
    /// the secret.
    Secret,
    /// A SQL statement built by formatting values into it instead of binding them.
    DynamicSql,
    /// A shell command line built by formatting values into it.
    DynamicShell,
    /// `owner -> callee`: a database or network round trip, or an allocation, made inside a
    /// loop. The value is `round_trip <n>` or `alloc <n>`: which, and how many such calls.
    LoopCall,
    /// `owner expr`: a loop over `expr` inside another loop over the same `expr`.
    NestedLoop,
    /// `owner -> operation_id`: a function that serves an HTTP operation (Rust `#[utoipa::path]`).
    /// The value is `METHOD /path` as the attribute writes it (without any prefix the router
    /// nests it under).
    Handler,
    /// A test function (`#[test]`, `#[tokio::test]`): the key is its symbol.
    Test,
    /// `owner -> METHOD /path`: a call to an HTTP API (`api.GET("/api/v1/...")` with
    /// openapi-fetch, or `fetch` of an `/api/` URL). Path parameters are written `{}`. `ANY`
    /// for an `/api/` URL built for something else (a link, an image, an `EventSource`).
    ApiCall,
}

/// One thing known about a file.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(utoipa::ToSchema))]
pub struct Fact {
    pub kind: FactKind,
    /// Unique within a file and kind.
    pub key: String,
    pub value: String,
    /// 1-based line where it starts, for pointing at it. Not part of its identity: moving code
    /// does not change its facts.
    pub line: u32,
}

/// Everything known about one version of one file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(utoipa::ToSchema))]
pub struct FileFacts {
    pub path: String,
    /// git's blob id for the content, so facts can be cached by what git already knows.
    pub blob: String,
    pub version: u32,
    /// The language pack that read it, if any did.
    pub language: Option<String>,
    /// Why nothing was extracted from a file a pack handles (too large, not UTF-8).
    pub skipped: Option<String>,
    /// The parser recovered from syntax errors: facts may be incomplete.
    pub partial: bool,
    /// Sorted by kind, then key.
    pub facts: Vec<Fact>,
}

/// git's object id for a blob with these bytes.
pub fn blob_id(bytes: &[u8]) -> String {
    let mut hasher = Sha1::new();
    hasher.update(format!("blob {}\0", bytes.len()).as_bytes());
    hasher.update(bytes);
    hex::encode(hasher.finalize())
}

/// Sorts facts and makes keys unique per kind: a second fact with the same key (two `impl`
/// blocks defining the same helper name, a repeated import) becomes `key#2`, in line order.
pub(crate) fn finish(mut facts: Vec<Fact>) -> Vec<Fact> {
    facts.sort_by(|a, b| {
        (a.kind, &a.key, a.line, &a.value).cmp(&(b.kind, &b.key, b.line, &b.value))
    });
    let mut out: Vec<Fact> = Vec::with_capacity(facts.len());
    let mut run = 1;
    for mut f in facts {
        match out.last() {
            Some(prev) if prev.kind == f.kind && strip_ordinal(&prev.key) == f.key => {
                run += 1;
                f.key = format!("{}#{run}", f.key);
            }
            _ => run = 1,
        }
        out.push(f);
    }
    out.sort_by(|a, b| (a.kind, &a.key).cmp(&(b.kind, &b.key)));
    out
}

fn strip_ordinal(key: &str) -> &str {
    match key.rsplit_once('#') {
        Some((base, n)) if !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) => base,
        _ => key,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blob_id_matches_git() {
        // `printf 'hello\n' | git hash-object --stdin`
        assert_eq!(
            blob_id(b"hello\n"),
            "ce013625030ba8dba906f756967f9e9ca394464a"
        );
        assert_eq!(blob_id(b""), "e69de29bb2d1d6434b8b29ae775ad8c2e48c5391");
    }

    #[test]
    fn repeated_keys_get_ordinals_in_line_order() {
        let f = |key: &str, line| Fact {
            kind: FactKind::Import,
            key: key.into(),
            value: String::new(),
            line,
        };
        let out = finish(vec![f("a", 9), f("a", 2), f("b", 1), f("a", 5)]);
        let keys: Vec<_> = out.iter().map(|f| (f.key.as_str(), f.line)).collect();
        assert_eq!(keys, [("a", 2), ("a#2", 5), ("a#3", 9), ("b", 1)]);
    }
}
