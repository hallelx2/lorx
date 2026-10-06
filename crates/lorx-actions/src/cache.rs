//! The content-addressed step cache (HAL-1505): a step is keyed by everything that decides its
//! outcome (its command, environment, image, the job's matrix values, and the files it reads),
//! and a step whose key has passed before is not run again.
//!
//! The files a step reads are, for now, the job's `paths` when it has them, and the whole
//! checkout otherwise: tracked files by git's own content ids, and anything modified or not yet
//! committed by hashing it as it is on disk. (Tracing exactly which files a step opens comes
//! with the managed runners, HAL-1509.)

use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    process::Command,
};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// Bump when what goes into a key changes, so old entries stop matching.
const KEY_VERSION: &str = "lorx-step-key/3";

/// Environment variables Lorx sets that describe where a step runs, not what it does: left out
/// of keys, so the same step in two jobs or workflows is the same step. `LORX_HEAD` (the
/// commit a runner checked out) is here too: the files digest already pins what it holds, so
/// the same tree on another branch or a re-run is the same work. `LORX_BASE` is not: what a
/// review finds depends on what it compares against.
pub const METADATA_ENV: &[&str] = &["LORX_JOB", "LORX_WORKFLOW", "LORX_HEAD"];

/// Everything that decides a step's outcome. Not the job's name or the step's place: the same
/// commands on the same inputs are the same work wherever they are written, and share results.
#[derive(Debug, Clone)]
pub struct StepInputs<'a> {
    /// The key of the step before it in its job (empty for a job's first step): a step often
    /// depends on what the ones before it left in the workspace (`cargo test` after `cargo
    /// build`), so a step is only the same step after the same steps.
    pub previous: &'a str,
    pub command: &'a str,
    /// The matrix values reach a step as `MATRIX_*` variables, so they are here too.
    pub env: &'a BTreeMap<String, String>,
    /// The image a container step runs in, by digest when it can be resolved (a moved tag is
    /// another image).
    pub image: Option<&'a str>,
    /// [`files_digest`] of the files it reads.
    pub files: &'a str,
    /// The versions of the tools it calls and its job's `cache_inputs`, measured on the machine
    /// ([`crate::tools::Measured::text`]): what the files don't pin (HAL-2272).
    pub tools: &'a str,
}

/// The step's key: a SHA-256, hex.
pub fn step_key(i: &StepInputs<'_>) -> String {
    let mut h = Sha256::new();
    let mut field = |name: &str, value: &str| {
        // Length-prefixed, so no two different inputs can run together into the same bytes.
        h.update(name.as_bytes());
        h.update((value.len() as u64).to_le_bytes());
        h.update(value.as_bytes());
    };
    field("v", KEY_VERSION);
    field("previous", i.previous);
    field("command", i.command);
    for (k, v) in i.env {
        if !METADATA_ENV.contains(&k.as_str()) {
            field("env", &format!("{k}={v}"));
        }
    }
    field("image", i.image.unwrap_or(""));
    field("files", i.files);
    field("tools", i.tools);
    hex::encode(h.finalize())
}

#[derive(Debug, thiserror::Error)]
pub enum CacheError {
    #[error("git: {0}")]
    Git(String),
    #[error("{0}")]
    Io(#[from] std::io::Error),
}

fn git(root: &Path, args: &[&str]) -> Result<Vec<u8>, CacheError> {
    let out = Command::new("git")
        .args(args)
        .current_dir(root)
        .output()
        .map_err(|e| CacheError::Git(format!("could not run git: {e}")))?;
    if !out.status.success() {
        return Err(CacheError::Git(
            String::from_utf8_lossy(&out.stderr).trim().to_owned(),
        ));
    }
    Ok(out.stdout)
}

fn nul_separated(bytes: &[u8]) -> impl Iterator<Item = String> + '_ {
    bytes
        .split(|b| *b == 0)
        .filter(|s| !s.is_empty())
        .map(|s| String::from_utf8_lossy(s).into_owned())
}

/// A digest of the checkout's files under `paths` (globs; every file when `None`): each file's
/// path and content, as git knows it or as it is on disk when it differs from git's.
pub fn files_digest(root: &Path, paths: Option<&[String]>) -> Result<String, CacheError> {
    let matcher = match paths {
        Some(globs) => {
            let mut b = globset::GlobSetBuilder::new();
            for g in globs {
                if let Ok(glob) = globset::GlobBuilder::new(g).literal_separator(true).build() {
                    b.add(glob);
                }
            }
            Some(b.build().map_err(|e| CacheError::Git(e.to_string()))?)
        }
        None => None,
    };
    let wanted = |p: &str| matcher.as_ref().is_none_or(|m| m.is_match(p));

    // Tracked files: `<mode> <blob> <stage>\t<path>`.
    let mut ids: BTreeMap<String, String> = BTreeMap::new();
    for entry in nul_separated(&git(root, &["ls-files", "-s", "-z"])?) {
        let Some((meta, path)) = entry.split_once('\t') else {
            continue;
        };
        if !wanted(path) {
            continue;
        }
        let blob = meta.split(' ').nth(1).unwrap_or_default();
        ids.insert(path.to_owned(), format!("git:{blob}"));
    }
    // Changed since the index, and not yet tracked: as they are on disk.
    let changed = git(root, &["ls-files", "-m", "-z"])?;
    let untracked = git(root, &["ls-files", "--others", "--exclude-standard", "-z"])?;
    for path in nul_separated(&changed).chain(nul_separated(&untracked)) {
        if !wanted(&path) {
            continue;
        }
        let full = root.join(&path);
        let id = match std::fs::read(&full) {
            Ok(bytes) => format!("sha256:{}", hex::encode(Sha256::digest(&bytes))),
            // Deleted since: gone is a state too.
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => "deleted".to_owned(),
            Err(e) => return Err(e.into()),
        };
        ids.insert(path, id);
    }
    let mut h = Sha256::new();
    for (path, id) in &ids {
        h.update(path.as_bytes());
        h.update([0]);
        h.update(id.as_bytes());
        h.update([0]);
    }
    Ok(hex::encode(h.finalize()))
}

/// What is remembered about a step that passed.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Passed {
    pub job: String,
    pub step: String,
    pub seconds: f64,
    pub at: String,
}

/// Steps that passed, one small file each, by key.
#[derive(Debug, Clone)]
pub struct Store {
    dir: PathBuf,
}

impl Store {
    pub fn new(dir: impl Into<PathBuf>) -> Store {
        Store { dir: dir.into() }
    }

    fn path(&self, key: &str) -> PathBuf {
        self.dir
            .join(&key[..2.min(key.len())])
            .join(format!("{key}.json"))
    }

    pub fn passed(&self, key: &str) -> Option<Passed> {
        serde_json::from_slice(&std::fs::read(self.path(key)).ok()?).ok()
    }

    /// Remembers that the step with `key` passed. Written aside and renamed, so a reader never
    /// sees half a record.
    pub fn record(&self, key: &str, passed: &Passed) -> Result<(), CacheError> {
        let path = self.path(key);
        let dir = path.parent().expect("a record has a directory");
        std::fs::create_dir_all(dir)?;
        // Unique per write, not just per process: a runner records from several jobs at once.
        static WRITES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let n = WRITES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let tmp = dir.join(format!(".{key}.{}.{n}", std::process::id()));
        std::fs::write(&tmp, serde_json::to_vec(passed).expect("serialises"))?;
        std::fs::rename(tmp, path)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(previous: &str, command: &str, env: &BTreeMap<String, String>, files: &str) -> String {
        step_key(&StepInputs {
            previous,
            command,
            env,
            image: None,
            files,
            tools: "",
        })
    }

    #[test]
    fn a_key_changes_with_anything_that_decides_the_outcome() {
        let e = BTreeMap::new();
        let base = key("", "cargo test", &e, "abc");
        assert_eq!(base, key("", "cargo test", &e, "abc"), "stable");
        assert_ne!(base, key("", "cargo test -q", &e, "abc"));
        assert_ne!(base, key("", "cargo test", &e, "abd"));
        assert_ne!(
            base,
            key("k1", "cargo test", &e, "abc"),
            "after different steps"
        );
        let e2 = BTreeMap::from([("RUST_LOG".to_owned(), "debug".to_owned())]);
        assert_ne!(base, key("", "cargo test", &e2, "abc"));
        let m = BTreeMap::from([("MATRIX_OS".to_owned(), "linux".to_owned())]);
        assert_ne!(base, key("", "cargo test", &m, "abc"));
        // Fields cannot run together: "ab"+"c" is not "a"+"bc".
        assert_ne!(key("", "ab", &e, "c"), key("", "a", &e, "bc"));
    }

    #[test]
    fn the_same_step_in_another_job_is_the_same_step() {
        let a = BTreeMap::from([("LORX_JOB".to_owned(), "lint".to_owned())]);
        let b = BTreeMap::from([
            ("LORX_JOB".to_owned(), "test".to_owned()),
            ("LORX_WORKFLOW".to_owned(), "nightly".to_owned()),
        ]);
        assert_eq!(key("", "npm ci", &a, "f"), key("", "npm ci", &b, "f"));
    }

    /// HAL-2212: the commit a runner checked out doesn't change a step (its files do), but the
    /// base a review compares against does.
    #[test]
    fn the_head_commit_is_not_in_a_key_and_the_base_is() {
        let env = |pairs: &[(&str, &str)]| {
            pairs
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect::<BTreeMap<_, _>>()
        };
        let one = env(&[("LORX_HEAD", "aaa"), ("LORX_BASE", "111")]);
        let other_head = env(&[("LORX_HEAD", "bbb"), ("LORX_BASE", "111")]);
        let other_base = env(&[("LORX_HEAD", "aaa"), ("LORX_BASE", "222")]);
        assert_eq!(
            key("", "cargo fmt", &one, "f"),
            key("", "cargo fmt", &other_head, "f")
        );
        assert_ne!(
            key("", "bit review", &one, "f"),
            key("", "bit review", &other_base, "f")
        );
    }

    #[test]
    fn the_store_remembers_passes() {
        let dir = tempfile::tempdir().unwrap();
        let s = Store::new(dir.path());
        assert_eq!(s.passed("ab12"), None);
        let p = Passed {
            job: "t".into(),
            step: "run".into(),
            seconds: 1.5,
            at: "now".into(),
        };
        s.record("ab12", &p).unwrap();
        assert_eq!(s.passed("ab12"), Some(p));
    }
}
