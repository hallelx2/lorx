//! Where jobs run on this machine, and keeping that within the disk (HAL-2187).
//!
//! Each repository gets one directory per slot, `jobs/<repo>/<slot>/`: the checkout, updated in
//! place from one job to the next so a build tool's own incremental state survives, and the
//! job's `cache:` directories, kept beside it and linked into it. A slot runs one job at a time,
//! so nothing in it is ever shared by two running jobs. When the jobs directory is over its cap,
//! or the disk is short of room, the idle slots used longest ago go first.

use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    process::Command,
    time::SystemTime,
};

use anyhow::{Context, Result};

/// How much of the disk the runner may keep.
#[derive(Debug, Clone, Copy)]
pub struct Limits {
    /// The most the kept checkouts and caches may take together.
    pub max_bytes: u64,
    /// Room to leave free on the disk they are on.
    pub min_free: u64,
}

/// `owner/name` as a directory name: readable, with a hash so two names that read alike
/// (`a/b_c`, `a_b/c`) never share one.
pub fn repo_dir_name(repo: &str) -> String {
    let readable: String = repo
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '-' | '_') {
                c
            } else {
                '_'
            }
        })
        .take(80)
        .collect();
    format!("{readable}-{:08x}", fnv1a(repo.as_bytes()) as u32)
}

fn fnv1a(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |h, b| {
        (h ^ u64::from(*b)).wrapping_mul(0x0100_0000_01b3)
    })
}

/// The slot's directory for `repo`: `jobs/<repo>/<slot>`.
pub fn slot_dir(data: &Path, repo: &str, slot: usize) -> PathBuf {
    data.join("jobs")
        .join(repo_dir_name(repo))
        .join(slot.to_string())
}

const USED: &str = ".used";

/// Marks the slot as used now: the eviction order.
pub fn touch(slot: &Path) -> Result<()> {
    std::fs::create_dir_all(slot)?;
    std::fs::write(slot.join(USED), b"")?;
    Ok(())
}

/// How long a container job's cache volume is kept unused (HAL-1739).
pub const VOLUME_KEEP: std::time::Duration = std::time::Duration::from_secs(7 * 24 * 3600);

/// Notes that the cache volumes `names` are used now: one file per volume in `dir`, its
/// modified time the last use.
pub fn note_volumes(dir: &Path, names: &[String]) -> Result<()> {
    std::fs::create_dir_all(dir)?;
    for n in names {
        std::fs::write(dir.join(n), b"")?;
    }
    Ok(())
}

/// Removes, with `tool` (`docker` or `podman`), the cache volumes noted in `dir` and unused for
/// longer than `keep`; their names. A volume a running job holds is refused by the tool and
/// kept for the next look; one already gone is forgotten.
pub fn prune_volumes(dir: &Path, tool: &str, keep: std::time::Duration) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let now = SystemTime::now();
    let mut gone = Vec::new();
    for e in entries.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if !name.starts_with("lorx-cache-") {
            continue;
        }
        let used = e
            .metadata()
            .and_then(|m| m.modified())
            .unwrap_or(SystemTime::UNIX_EPOCH);
        if now.duration_since(used).unwrap_or_default() <= keep {
            continue;
        }
        let out = std::process::Command::new(tool)
            .args(["volume", "rm", &name])
            .stdin(std::process::Stdio::null())
            .output();
        let removed = match &out {
            Ok(o) if o.status.success() => true,
            // Already gone: nothing left to keep track of.
            Ok(o) => String::from_utf8_lossy(&o.stderr)
                .to_lowercase()
                .contains("no such volume"),
            Err(_) => false,
        };
        if removed {
            let _ = std::fs::remove_file(e.path());
            gone.push(name);
        }
    }
    gone
}

fn last_used(slot: &Path) -> SystemTime {
    std::fs::metadata(slot.join(USED))
        .or_else(|_| std::fs::metadata(slot))
        .and_then(|m| m.modified())
        .unwrap_or(SystemTime::UNIX_EPOCH)
}

/// A `cache:` entry as a path inside the checkout: `./target/` is `target`. `None` for anything
/// that would reach outside it or into `.git`.
fn inside(dir: &str) -> Option<String> {
    let mut parts = Vec::new();
    for p in dir.trim().split(['/', '\\']) {
        match p {
            "" | "." => {}
            ".." => return None,
            p => parts.push(p),
        }
    }
    if parts.is_empty()
        || parts[0] == ".git"
        || dir.trim().starts_with('/')
        || dir.trim().starts_with('\\')
        || parts[0].contains(':')
    {
        return None;
    }
    Some(parts.join("/"))
}

/// Links each of the job's `cache:` directories in the checkout to its kept copy in the slot,
/// and tells git to leave the links out, so the step cache's view of the checkout never reads
/// into them. Each directory stands alone: one that can't be set up is noted and left out, the
/// rest are linked. Returns notes for the job's log; an error only when git couldn't be told,
/// and then no link is left behind.
pub fn link_caches(slot: &Path, checkout: &Path, dirs: &[String]) -> Result<Vec<String>> {
    let mut notes = Vec::new();
    let mut linked: Vec<(String, PathBuf)> = Vec::new();
    for dir in dirs {
        let Some(rel) = inside(dir) else {
            notes.push(format!(
                "(lorx-runner: cache {dir:?} is not a directory inside the checkout: not kept)"
            ));
            continue;
        };
        // Under its own name (`caches/<whole path>/<name>`): a tool that follows the link and
        // looks at the real path (Node's module lookup wants `node_modules`) sees what it expects.
        let name = rel.rsplit('/').next().unwrap_or(&rel);
        let kept = slot
            .join("caches")
            .join(rel.replace('%', "%25").replace('/', "%2F"))
            .join(name);
        let link = checkout.join(&rel);
        let made = (|| -> std::io::Result<bool> {
            match std::fs::symlink_metadata(&link) {
                Ok(m) if m.file_type().is_symlink() => std::fs::remove_file(&link)?,
                Ok(_) => return Ok(false),
                Err(_) => {}
            }
            std::fs::create_dir_all(&kept)?;
            if let Some(parent) = link.parent() {
                std::fs::create_dir_all(parent)?;
            }
            symlink_dir(&kept, &link)?;
            Ok(true)
        })();
        match made {
            Ok(true) => linked.push((rel, link)),
            Ok(false) => notes.push(format!(
                "(lorx-runner: cache {rel} is in the repository itself: not kept)"
            )),
            Err(e) => notes.push(format!(
                "(lorx-runner: could not set up cache {rel}: {e}; it starts empty)"
            )),
        }
    }
    let mut text = String::from("# Written by lorx-runner: this job's cache directories.\n");
    for (rel, _) in &linked {
        text.push('/');
        text.push_str(rel);
        text.push('\n');
    }
    let info = checkout.join(".git").join("info");
    let told =
        std::fs::create_dir_all(&info).and_then(|()| std::fs::write(info.join("exclude"), text));
    if let Err(e) = told {
        // A link git doesn't know to leave out is an untracked file to it, and the step cache
        // would try to read it: no link, then.
        for (_, link) in &linked {
            let _ = std::fs::remove_file(link);
        }
        return Err(e).context("telling git to leave the cache directories out");
    }
    Ok(notes)
}

#[cfg(unix)]
fn symlink_dir(target: &Path, link: &Path) -> std::io::Result<()> {
    std::os::unix::fs::symlink(target, link)
}

#[cfg(windows)]
fn symlink_dir(target: &Path, link: &Path) -> std::io::Result<()> {
    std::os::windows::fs::symlink_dir(target, link)
}

#[cfg(not(any(unix, windows)))]
fn symlink_dir(_: &Path, _: &Path) -> std::io::Result<()> {
    Err(std::io::Error::other("links are not supported here"))
}

/// Bytes under `dir`, links not followed.
pub fn dir_size(dir: &Path) -> u64 {
    let mut total = 0;
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&d) else {
            continue;
        };
        for e in entries.flatten() {
            let Ok(m) = e.metadata() else { continue };
            if m.is_dir() {
                stack.push(e.path());
            } else {
                total += m.len();
            }
        }
    }
    total
}

/// Bytes free for this user on the disk holding `path`, from POSIX `df`; `None` where that
/// can't be read.
pub fn free_bytes(path: &Path) -> Option<u64> {
    if cfg!(windows) {
        return None;
    }
    let out = Command::new("df").arg("-Pk").arg(path).output().ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let kb: u64 = text
        .lines()
        .nth(1)?
        .split_whitespace()
        .nth(3)?
        .parse()
        .ok()?;
    Some(kb * 1024)
}

/// Removes idle slots, least recently used first, until the jobs directory is within
/// `limits.max_bytes` and the disk has `limits.min_free` free (or no idle slot is left).
/// `busy` are the slots running a job now, never touched.
///
/// Still short of room with no job running, it then clears `shared`: build directories every
/// job writes to, outside the slots (the `CARGO_TARGET_DIR` a machine's runner service sets,
/// HAL-2361). Only with nothing running, since every job may be building into them; the next
/// build fills them again. Returns what it removed, for the runner's output.
pub fn make_room(
    data: &Path,
    busy: &HashSet<PathBuf>,
    limits: Limits,
    shared: &[PathBuf],
) -> Vec<String> {
    let jobs = data.join("jobs");
    let mut slots = Vec::new();
    for repo in std::fs::read_dir(&jobs).into_iter().flatten().flatten() {
        for slot in std::fs::read_dir(repo.path())
            .into_iter()
            .flatten()
            .flatten()
        {
            if slot.path().is_dir() {
                slots.push(slot.path());
            }
        }
    }
    let sizes: Vec<u64> = slots.iter().map(|s| dir_size(s)).collect();
    let mut total: u64 = sizes.iter().sum();
    let mut idle: Vec<(SystemTime, PathBuf, u64)> = slots
        .into_iter()
        .zip(sizes)
        .filter(|(s, _)| !busy.contains(s))
        .map(|(s, n)| (last_used(&s), s, n))
        .collect();
    idle.sort_by_key(|(at, _, _)| *at);
    let short_of_room = || free_bytes(data).is_some_and(|f| f < limits.min_free);
    let mut said = Vec::new();
    for (_, slot, size) in idle {
        if total <= limits.max_bytes && !short_of_room() {
            break;
        }
        if std::fs::remove_dir_all(&slot).is_ok() {
            total = total.saturating_sub(size);
            said.push(format!(
                "Removed {} ({}), the least recently used, to keep within the disk limits.",
                slot.strip_prefix(&jobs).unwrap_or(&slot).display(),
                say_bytes(size)
            ));
            if let Some(repo) = slot.parent() {
                // Only goes if empty.
                let _ = std::fs::remove_dir(repo);
            }
        }
    }
    if busy.is_empty() && short_of_room() {
        for dir in shared.iter().filter(|d| d.is_dir()) {
            if let Err(why) = clearable(dir, data) {
                said.push(format!(
                    "Left the shared build directory {} alone, short of room as the disk is: {why}.",
                    dir.display()
                ));
                continue;
            }
            let size = dir_size(dir);
            if std::fs::remove_dir_all(dir).is_ok() {
                said.push(format!(
                    "Cleared the shared build directory {} ({}): the disk was short of room.",
                    dir.display(),
                    say_bytes(size)
                ));
            }
            if !short_of_room() {
                break;
            }
        }
    }
    said
}

/// Cargo's mark in every target directory it makes (`CACHEDIR.TAG`, from the Cache Directory
/// Tagging Specification).
const CACHEDIR_SIGNATURE: &str = "Signature: 8a477f597d28d172789f06886806bc55";

/// Whether `dir` may be cleared as a shared build directory: only something that is plainly a
/// cargo target directory, nowhere near the runner's own files, that no build holds now. A
/// wrong `CARGO_TARGET_DIR` (`/home/runner`, `/`) must never cost the runner its credential,
/// its data or `bit` itself.
fn clearable(dir: &Path, data: &Path) -> Result<(), String> {
    let meta = std::fs::symlink_metadata(dir).map_err(|e| format!("cannot read it: {e}"))?;
    if meta.file_type().is_symlink() {
        return Err("it is a symbolic link".into());
    }
    let dir = std::fs::canonicalize(dir).map_err(|e| format!("cannot resolve it: {e}"))?;
    if dir.components().count() < 4 {
        // `/`, `/home`, `/home/runner`: never a build directory of its own.
        return Err("it is too near the root".into());
    }
    let data = std::fs::canonicalize(data).unwrap_or_else(|_| data.to_owned());
    if data.starts_with(&dir) || dir.starts_with(&data) {
        return Err("it holds the runner's data, or is inside it".into());
    }
    if let Some(home) = dirs::home_dir()
        && let Ok(home) = std::fs::canonicalize(home)
        && home.starts_with(&dir)
    {
        return Err("it holds the home directory".into());
    }
    let tag = std::fs::read_to_string(dir.join("CACHEDIR.TAG")).unwrap_or_default();
    if !tag.starts_with(CACHEDIR_SIGNATURE) {
        return Err("it has no CACHEDIR.TAG, so it is not plainly a cargo target directory".into());
    }
    // Cargo holds this lock while it builds (another runner's job, or a step's own cargo).
    for profile in ["debug", "release"] {
        let lock = dir.join(profile).join(".cargo-lock");
        if let Ok(f) = std::fs::File::open(&lock)
            && f.try_lock().is_err()
        {
            return Err(format!("a build holds {}", lock.display()));
        }
    }
    Ok(())
}

/// The build directories every job on this machine writes to outside its slot: the
/// `CARGO_TARGET_DIR` the runner was started with, when set (and not inside a slot).
pub fn shared_build_dirs(data: &Path) -> Vec<PathBuf> {
    shared_from(std::env::var_os("CARGO_TARGET_DIR"), data)
}

/// [`shared_build_dirs`] from a given `CARGO_TARGET_DIR`: absolute, and not inside a slot (a
/// relative one, or one in a checkout, is that job's own).
fn shared_from(target: Option<std::ffi::OsString>, data: &Path) -> Vec<PathBuf> {
    target
        .map(PathBuf::from)
        .filter(|d| d.is_absolute() && !d.starts_with(data.join("jobs")))
        .into_iter()
        .collect()
}

/// Reads `500M`, `30G`, `1T` (powers of 1024; a trailing `B` and plain bytes are fine).
pub fn parse_size(text: &str) -> Result<u64, String> {
    let t = text.trim().to_ascii_uppercase();
    let t = t
        .strip_suffix("IB")
        .or_else(|| t.strip_suffix('B'))
        .unwrap_or(&t);
    let (n, unit) = t.split_at(t.find(|c: char| !c.is_ascii_digit()).unwrap_or(t.len()));
    let n: u64 = n
        .parse()
        .map_err(|_| format!("{text:?}: expected a size like 500M, 30G or 1T"))?;
    let shift = match unit {
        "" => 0,
        "K" => 10,
        "M" => 20,
        "G" => 30,
        "T" => 40,
        _ => return Err(format!("{text:?}: expected K, M, G or T, like 30G")),
    };
    n.checked_mul(1 << shift)
        .ok_or_else(|| format!("{text:?} is too large"))
}

pub fn say_bytes(n: u64) -> String {
    const G: f64 = (1u64 << 30) as f64;
    const M: f64 = (1u64 << 20) as f64;
    let f = n as f64;
    if f >= G {
        format!("{:.1} GB", f / G)
    } else {
        format!("{:.0} MB", f / M)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// HAL-1739: a cache volume unused past the limit is removed, one used lately is kept, and
    /// one the tool refuses (a job holds it) stays noted for the next look.
    #[test]
    fn cache_volumes_unused_for_a_week_go_and_the_rest_stay() {
        let dir = std::env::temp_dir().join(format!("lorx-vol-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        note_volumes(&dir, &["lorx-cache-old".into(), "lorx-cache-new".into()]).unwrap();
        let old = SystemTime::now() - VOLUME_KEEP - std::time::Duration::from_secs(60);
        std::fs::File::options()
            .write(true)
            .open(dir.join("lorx-cache-old"))
            .unwrap()
            .set_modified(old)
            .unwrap();
        // A tool that refuses keeps everything.
        assert!(prune_volumes(&dir, "false", VOLUME_KEEP).is_empty());
        assert!(dir.join("lorx-cache-old").exists());
        // One that removes: only the old one goes.
        assert_eq!(
            prune_volumes(&dir, "true", VOLUME_KEEP),
            ["lorx-cache-old".to_owned()]
        );
        assert!(!dir.join("lorx-cache-old").exists());
        assert!(dir.join("lorx-cache-new").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn repo_names_that_read_alike_get_their_own_directories() {
        let a = repo_dir_name("a/b_c");
        let b = repo_dir_name("a_b/c");
        assert!(a.starts_with("a_b_c-") && b.starts_with("a_b_c-"));
        assert_ne!(a, b);
        assert!(!repo_dir_name("../x").contains('/'));
    }

    #[test]
    fn only_directories_inside_the_checkout_are_cached() {
        assert_eq!(inside("./target/").as_deref(), Some("target"));
        assert_eq!(
            inside("apps/site/.next").as_deref(),
            Some("apps/site/.next")
        );
        for bad in [
            "",
            ".",
            "../x",
            "a/../../x",
            "/etc",
            ".git/hooks",
            "C:/x",
            "\\x",
        ] {
            assert_eq!(inside(bad), None, "{bad}");
        }
    }

    #[test]
    fn sizes_read_as_people_write_them() {
        assert_eq!(parse_size("30G"), Ok(30 << 30));
        assert_eq!(parse_size("500mb"), Ok(500 << 20));
        assert_eq!(parse_size("2GiB"), Ok(2 << 30));
        assert_eq!(parse_size("4096"), Ok(4096));
        assert!(parse_size("30X").is_err());
        assert!(parse_size("G").is_err());
    }

    #[cfg(unix)]
    #[test]
    fn caches_are_linked_kept_and_left_out_of_git() {
        let tmp = tempfile::tempdir().unwrap();
        let slot = tmp.path().join("slot");
        let checkout = slot.join("checkout");
        std::fs::create_dir_all(checkout.join(".git")).unwrap();
        std::fs::create_dir_all(checkout.join("vendor")).unwrap();
        let notes = link_caches(
            &slot,
            &checkout,
            &["target".into(), "vendor".into(), "../up".into()],
        )
        .unwrap();
        // A job's build output lands in the kept copy, outside the checkout.
        std::fs::write(checkout.join("target").join("built"), "x").unwrap();
        assert!(slot.join("caches/target/target/built").exists());
        // A directory the repository has itself is left alone; one outside it is refused.
        assert_eq!(notes.len(), 2, "{notes:?}");
        assert!(
            !std::fs::symlink_metadata(checkout.join("vendor"))
                .unwrap()
                .file_type()
                .is_symlink()
        );
        let exclude = std::fs::read_to_string(checkout.join(".git/info/exclude")).unwrap();
        assert!(exclude.lines().any(|l| l == "/target"), "{exclude}");
        assert!(!exclude.contains("vendor"), "{exclude}");
        // Linking again (the next job) replaces the link and keeps what was built.
        link_caches(&slot, &checkout, &["target".into()]).unwrap();
        assert!(checkout.join("target/built").exists());
    }

    #[cfg(unix)]
    #[test]
    fn a_cache_that_cannot_be_set_up_leaves_the_others_linked_and_excluded() {
        let tmp = tempfile::tempdir().unwrap();
        let slot = tmp.path().join("slot");
        let checkout = slot.join("checkout");
        std::fs::create_dir_all(checkout.join(".git")).unwrap();
        // `blocked/out` can't be made: `blocked` is a file.
        std::fs::write(checkout.join("blocked"), "x").unwrap();
        let notes =
            link_caches(&slot, &checkout, &["blocked/out".into(), "target".into()]).unwrap();
        assert_eq!(notes.len(), 1, "{notes:?}");
        assert!(notes[0].contains("blocked/out"), "{notes:?}");
        let exclude = std::fs::read_to_string(checkout.join(".git/info/exclude")).unwrap();
        assert!(exclude.lines().any(|l| l == "/target"), "{exclude}");
        assert!(checkout.join("target").is_dir());
    }

    #[cfg(unix)]
    #[test]
    fn when_git_cannot_be_told_no_link_is_left() {
        let tmp = tempfile::tempdir().unwrap();
        let slot = tmp.path().join("slot");
        let checkout = slot.join("checkout");
        std::fs::create_dir_all(&checkout).unwrap();
        // `.git` a file (as in a worktree): `.git/info/exclude` can't be written.
        std::fs::write(checkout.join(".git"), "gitdir: elsewhere\n").unwrap();
        assert!(link_caches(&slot, &checkout, &["target".into()]).is_err());
        assert!(std::fs::symlink_metadata(checkout.join("target")).is_err());
    }

    #[test]
    fn the_least_recently_used_idle_slot_goes_first_and_a_busy_one_never() {
        let tmp = tempfile::tempdir().unwrap();
        let data = tmp.path();
        let old = slot_dir(data, "anna/app", 0);
        let busy = slot_dir(data, "anna/app", 1);
        let new = slot_dir(data, "anna/web", 0);
        for (s, n) in [(&old, 3000), (&busy, 3000), (&new, 3000)] {
            touch(s).unwrap();
            std::fs::write(s.join("blob"), vec![0u8; n]).unwrap();
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        touch(&new).unwrap();
        let limits = Limits {
            max_bytes: 6500,
            min_free: 0,
        };
        let said = make_room(data, &HashSet::from([busy.clone()]), limits, &[]);
        assert_eq!(said.len(), 1, "{said:?}");
        assert!(!old.exists() && busy.exists() && new.exists());
        // Already within the cap: nothing more goes.
        assert!(make_room(data, &HashSet::new(), limits, &[]).is_empty());
    }

    /// HAL-2361: short of room with no job running, the shared build directory is cleared;
    /// with a job running, it is left alone, as is everything when there is room.
    #[test]
    fn a_shared_build_directory_is_cleared_only_when_short_of_room_and_idle() {
        let root = std::env::temp_dir().join(format!("lorx-shared-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let data = root.join("data");
        let target = root.join("target");
        std::fs::create_dir_all(data.join("jobs")).unwrap();
        let fill = || {
            std::fs::create_dir_all(target.join("debug")).unwrap();
            std::fs::write(target.join("debug").join("big"), vec![0u8; 4096]).unwrap();
            std::fs::write(
                target.join("CACHEDIR.TAG"),
                format!("{CACHEDIR_SIGNATURE}\n# made by cargo\n"),
            )
            .unwrap();
        };
        // No disk has this much free: always short of room.
        let short = Limits {
            max_bytes: u64::MAX,
            min_free: u64::MAX,
        };
        let roomy = Limits {
            max_bytes: u64::MAX,
            min_free: 0,
        };
        let shared = [target.clone()];
        fill();
        // A job running: kept.
        let busy = HashSet::from([data.join("jobs").join("r").join("0")]);
        assert!(make_room(&data, &busy, short, &shared).is_empty());
        assert!(target.exists());
        // Room enough: kept.
        assert!(make_room(&data, &HashSet::new(), roomy, &shared).is_empty());
        assert!(target.exists());
        // Idle and short of room: cleared, and said.
        let said = make_room(&data, &HashSet::new(), short, &shared);
        assert!(!target.exists());
        assert_eq!(said.len(), 1, "{said:?}");
        assert!(
            said[0].contains("Cleared the shared build directory"),
            "{said:?}"
        );
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn the_shared_build_directory_is_the_runner_s_cargo_target_dir_outside_its_slots() {
        let data = Path::new("/srv/lorx-runner");
        // Through the same function, without touching this process's environment, which other
        // tests share.
        let pick = |v: Option<&str>| shared_from(v.map(std::ffi::OsString::from), data);
        assert_eq!(
            pick(Some("/home/runner/.cache/lorx-ci/target")),
            [PathBuf::from("/home/runner/.cache/lorx-ci/target")]
        );
        assert!(
            pick(Some("target")).is_empty(),
            "a relative one is a job's own"
        );
        assert!(pick(Some("/srv/lorx-runner/jobs/x/0/checkout/target")).is_empty());
        assert!(pick(None).is_empty());
    }

    /// HAL-2361 review: whatever `CARGO_TARGET_DIR` says, only a plain cargo target directory
    /// away from the runner's own files, with no build holding it, is ever cleared.
    #[test]
    fn only_a_plain_idle_cargo_target_away_from_the_runner_s_files_is_cleared() {
        let root = tempfile::tempdir().unwrap();
        let base = root.path().join("a").join("b");
        let data = base.join("runner-data");
        std::fs::create_dir_all(data.join("jobs")).unwrap();
        let tagged = |d: &Path| {
            std::fs::create_dir_all(d.join("debug")).unwrap();
            std::fs::write(d.join("CACHEDIR.TAG"), format!("{CACHEDIR_SIGNATURE}\n")).unwrap();
        };
        // The data directory itself, a parent of it, or one inside it: refused.
        tagged(&data);
        assert!(
            clearable(&data, &data)
                .unwrap_err()
                .contains("runner's data")
        );
        tagged(&base);
        assert!(
            clearable(&base, &data)
                .unwrap_err()
                .contains("runner's data")
        );
        // Too near the root.
        assert!(
            clearable(Path::new("/"), &data)
                .unwrap_err()
                .contains("root")
        );
        // No cargo mark.
        let plain = base.parent().unwrap().join("plain");
        std::fs::create_dir_all(&plain).unwrap();
        assert!(
            clearable(&plain, &data)
                .unwrap_err()
                .contains("CACHEDIR.TAG")
        );
        // A symbolic link to a target.
        let target = base.parent().unwrap().join("target");
        tagged(&target);
        let link = base.parent().unwrap().join("link");
        std::os::unix::fs::symlink(&target, &link).unwrap();
        assert!(
            clearable(&link, &data)
                .unwrap_err()
                .contains("symbolic link")
        );
        // A plain one: fine. Held by a build: refused.
        assert_eq!(clearable(&target, &data), Ok(()));
        let lock = std::fs::File::create(target.join("debug").join(".cargo-lock")).unwrap();
        lock.lock().unwrap();
        assert!(
            clearable(&target, &data)
                .unwrap_err()
                .contains("a build holds")
        );
        lock.unlock().unwrap();
        assert_eq!(clearable(&target, &data), Ok(()));
    }
}
