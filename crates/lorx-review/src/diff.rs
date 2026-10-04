//! Base facts against head facts: what a change added, removed and changed, per file. This is
//! what every detector and rule reads.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::fact::{Fact, FactKind, FileFacts};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FileStatus {
    Added,
    Deleted,
    Modified,
}

/// A fact whose key is in both versions with a different value.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Changed {
    pub kind: FactKind,
    pub key: String,
    pub before: String,
    pub after: String,
    pub line_before: u32,
    pub line_after: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileDiff {
    pub path: String,
    pub status: FileStatus,
    pub blob_before: Option<String>,
    pub blob_after: Option<String>,
    pub added: Vec<Fact>,
    pub removed: Vec<Fact>,
    pub changed: Vec<Changed>,
}

impl FileDiff {
    pub fn is_empty(&self) -> bool {
        self.added.is_empty() && self.removed.is_empty() && self.changed.is_empty()
    }
}

/// The fact diff of a whole change: one entry per file whose facts differ.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FactDiff {
    pub files: Vec<FileDiff>,
}

impl FactDiff {
    /// Diffs each file's two versions (`None` where the file does not exist) and keeps the
    /// files whose facts differ, ordered by path.
    pub fn new<'a>(
        pairs: impl IntoIterator<Item = (Option<&'a FileFacts>, Option<&'a FileFacts>)>,
    ) -> FactDiff {
        let mut files: Vec<FileDiff> = pairs
            .into_iter()
            .filter_map(|(b, a)| diff(b, a))
            .filter(|d| !d.is_empty())
            .collect();
        files.sort_by(|x, y| x.path.cmp(&y.path));
        FactDiff { files }
    }

    /// Every change of one kind across the whole diff.
    pub fn changes(&self, kind: FactKind) -> impl Iterator<Item = (&FileDiff, &Changed)> {
        self.files.iter().flat_map(move |f| {
            f.changed
                .iter()
                .filter(move |c| c.kind == kind)
                .map(move |c| (f, c))
        })
    }
}

/// The diff of one file, or `None` when neither version exists.
pub fn diff(before: Option<&FileFacts>, after: Option<&FileFacts>) -> Option<FileDiff> {
    let (path, status) = match (before, after) {
        (None, None) => return None,
        (None, Some(a)) => (a.path.clone(), FileStatus::Added),
        (Some(b), None) => (b.path.clone(), FileStatus::Deleted),
        (Some(_), Some(a)) => (a.path.clone(), FileStatus::Modified),
    };
    let index = |f: Option<&FileFacts>| -> BTreeMap<(FactKind, String), Fact> {
        f.map(|f| {
            f.facts
                .iter()
                .map(|x| ((x.kind, x.key.clone()), x.clone()))
                .collect()
        })
        .unwrap_or_default()
    };
    let old = index(before);
    let new = index(after);
    let mut out = FileDiff {
        path,
        status,
        blob_before: before.map(|f| f.blob.clone()),
        blob_after: after.map(|f| f.blob.clone()),
        added: Vec::new(),
        removed: Vec::new(),
        changed: Vec::new(),
    };
    for (k, b) in &old {
        match new.get(k) {
            None => out.removed.push(b.clone()),
            Some(a) if a.value != b.value => out.changed.push(Changed {
                kind: a.kind,
                key: a.key.clone(),
                before: b.value.clone(),
                after: a.value.clone(),
                line_before: b.line,
                line_after: a.line,
            }),
            Some(_) => {}
        }
    }
    for (k, a) in &new {
        if !old.contains_key(k) {
            out.added.push(a.clone());
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::facts;

    #[test]
    fn a_signature_change_is_one_changed_fact() {
        let before = facts(
            "crates/x/src/lib.rs",
            b"pub fn plan(w: u32) -> u32 { w }\npub fn keep() {}\n",
        );
        let after = facts(
            "crates/x/src/lib.rs",
            b"// moved and reformatted\npub fn keep() {}\n\npub fn plan(\n    w: u32,\n    strict: bool,\n) -> u32 {\n    w\n}\n",
        );
        let d = diff(Some(&before), Some(&after)).unwrap();
        let api: Vec<_> = d
            .changed
            .iter()
            .filter(|c| c.kind == FactKind::PublicApi)
            .collect();
        assert_eq!(api.len(), 1);
        assert_eq!(api[0].key, "x::plan");
        assert_eq!(api[0].before, "pub fn plan(w: u32) -> u32");
        assert_eq!(api[0].after, "pub fn plan(w: u32, strict: bool) -> u32");
        assert_eq!((api[0].line_before, api[0].line_after), (1, 4));
        assert!(d.added.is_empty() && d.removed.is_empty());
    }

    #[test]
    fn added_and_deleted_files() {
        let f = facts("src/a.ts", b"export const x = 1;");
        let added = diff(None, Some(&f)).unwrap();
        assert_eq!(added.status, FileStatus::Added);
        assert!(!added.added.is_empty() && added.removed.is_empty());
        let deleted = diff(Some(&f), None).unwrap();
        assert_eq!(deleted.status, FileStatus::Deleted);
        assert_eq!(deleted.removed.len(), added.added.len());
        assert!(diff(None, None).is_none());
    }

    #[test]
    fn unchanged_facts_make_no_entry() {
        let a = facts("src/a.ts", b"export function f() { return 1; }");
        let b = facts("src/a.ts", b"export function f() {\n  return 1;\n}\n");
        assert!(FactDiff::new([(Some(&a), Some(&b))]).files.is_empty());
    }
}
