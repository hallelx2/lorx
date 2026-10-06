//! Lorx Review on the server (HAL-2269): the review of two commits of a repository, with the same
//! engine (`lorx-review`) and the same report as `bit review --json` and the CI `review` job, so
//! the pages that show a review read exactly what the engine found.
//!
//! Synchronous (gix); callers run it in `with_repo`. Facts are a pure function of a file's path
//! and bytes, so they are kept in memory by path, blob id and `FACTS_VERSION`: a file reviewed
//! before costs nothing, across requests and repositories.

use std::{
    collections::HashMap,
    sync::{Mutex, OnceLock},
    time::Instant,
};

use gix::{ObjectId, Repository};
use lorx_review::{FACTS_VERSION, FactDiff, FileFacts, Repo, Report};

use crate::code::{self, CodeError, budget};

type Result<T> = std::result::Result<T, CodeError>;

/// Facts kept in memory, by (path, blob id). Bounded: past this many it starts afresh.
const CACHE_ENTRIES: usize = 50_000;

fn cache() -> &'static Mutex<HashMap<(String, ObjectId), FileFacts>> {
    static CACHE: OnceLock<Mutex<HashMap<(String, ObjectId), FileFacts>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

/// One changed file: its path and the blob before and after (`None`: not there).
struct Changed {
    path: String,
    before: Option<ObjectId>,
    after: Option<ObjectId>,
}

/// The files a language pack reads that differ from `base` to `head` (every such file in `head`
/// when there is no base). Renames are a deletion and an addition, as `bit review` sees them.
fn changed(repo: &Repository, base: Option<ObjectId>, head: ObjectId) -> Result<Vec<Changed>> {
    let err = |e: &dyn std::fmt::Display| CodeError::Git(e.to_string());
    let old = match base {
        Some(b) => Some(
            repo.find_tree(code::tree_of(repo, b)?)
                .map_err(|e| err(&e))?,
        ),
        None => None,
    };
    let new = repo
        .find_tree(code::tree_of(repo, head)?)
        .map_err(|e| err(&e))?;
    let mut options = gix::diff::Options::default();
    options.track_path();
    options.track_rewrites(None);
    let changes = repo
        .diff_tree_to_tree(old.as_ref(), Some(&new), Some(options))
        .map_err(|e| err(&e))?;
    use gix::object::tree::diff::ChangeDetached as C;
    let mut out = Vec::new();
    for change in changes {
        budget::check()?;
        let (path, before, after) = match &change {
            C::Addition {
                location,
                entry_mode,
                id,
                ..
            } => match entry_mode.is_blob_or_symlink() {
                true => (location.to_string(), None, Some(*id)),
                false => continue,
            },
            C::Deletion {
                location,
                entry_mode,
                id,
                ..
            } => match entry_mode.is_blob_or_symlink() {
                true => (location.to_string(), Some(*id), None),
                false => continue,
            },
            C::Modification {
                location,
                previous_entry_mode,
                previous_id,
                entry_mode,
                id,
                ..
            } => (
                location.to_string(),
                previous_entry_mode
                    .is_blob_or_symlink()
                    .then_some(*previous_id),
                entry_mode.is_blob_or_symlink().then_some(*id),
            ),
            C::Rewrite { .. } => continue,
        };
        if (before.is_some() || after.is_some()) && lorx_review::lang::pack_for(&path).is_some() {
            out.push(Changed {
                path,
                before,
                after,
            });
        }
    }
    out.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(out)
}

/// The facts of one blob, from the cache when it has them: (facts, from cache).
fn facts(repo: &Repository, path: &str, id: ObjectId) -> Result<(FileFacts, bool)> {
    let key = (path.to_owned(), id);
    if let Some(f) = cache().lock().ok().and_then(|c| c.get(&key).cloned())
        && f.version == FACTS_VERSION
    {
        return Ok((f, true));
    }
    let bytes = code::blob_bytes(repo, id)?;
    let fresh = lorx_review::facts(path, &bytes);
    if let Ok(mut c) = cache().lock() {
        if c.len() >= CACHE_ENTRIES {
            c.clear();
        }
        c.insert(key, fresh.clone());
    }
    Ok((fresh, false))
}

/// Reviews `head` against `base` (`None`: against nothing, every file new).
pub fn review(repo: &Repository, base: Option<ObjectId>, head: ObjectId) -> Result<Report> {
    let started = Instant::now();
    let files = changed(repo, base, head)?;
    let (mut versions, mut from_cache) = (0, 0);
    let mut pairs: Vec<(Option<FileFacts>, Option<FileFacts>)> = Vec::with_capacity(files.len());
    for f in &files {
        budget::check()?;
        let mut read = |id: Option<ObjectId>| -> Result<Option<FileFacts>> {
            let Some(id) = id else { return Ok(None) };
            let (facts, hit) = facts(repo, &f.path, id)?;
            versions += 1;
            from_cache += usize::from(hit);
            Ok(Some(facts))
        };
        let before = read(f.before)?;
        let after = read(f.after)?;
        pairs.push((before, after));
    }
    let diff = FactDiff::new(pairs.iter().map(|(b, a)| (b.as_ref(), a.as_ref())));
    let heads: Vec<FileFacts> = pairs.iter().filter_map(|(_, a)| a.clone()).collect();
    let paths: Vec<String> = files.iter().map(|f| f.path.clone()).collect();
    let packages = lorx_review::report::packages(&paths, |p| {
        code::text_at(repo, head, p)
            .ok()
            .flatten()
            .map(|b| String::from_utf8_lossy(&b).into_owned())
    });
    let review = lorx_review::review_in(
        diff,
        Repo {
            heads: &heads,
            packages: &packages,
        },
        lorx_review::detectors(),
    );
    Ok(Report {
        base: base.map(|b| b.to_string()),
        head: head.to_string(),
        files: files.len(),
        versions,
        from_cache,
        ms: started.elapsed().as_millis() as u64,
        review,
    })
}
