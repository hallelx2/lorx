//! git processes left behind by a Lorx server that died (HAL-1536).
//!
//! The server stops a request's git on its own (a deadline, a stalled body, a dropped
//! connection), but only while it is alive. A server that dies (a crash, `kill -9`, a test the
//! harness killed) leaves its git children re-parented to init, and `git http-backend` with a
//! closed body pipe spins instead of exiting. Two layers stop that:
//!
//! - **Parent-death signal.** Every git the server starts (see [`crate::git::command`]) asks
//!   the kernel for SIGKILL when the server goes, so the direct child dies with it.
//! - **A sweep.** The signal is not inherited by git's own children (upload-pack,
//!   receive-pack, the hooks), and on platforms without it nothing covers the child either.
//!   Every git the server starts carries [`ENV_OWNER`] in its environment, which all of its
//!   descendants inherit: the server's pid, start time and pid namespace. Any running server
//!   sweeps, at start and every minute, for processes whose owner is no longer running and
//!   kills them. The start time makes a reused pid harmless: a process belongs to a live owner
//!   only if a process with that pid exists *and* started at that moment.
//!
//! What the sweep will touch, and nothing else:
//! - processes of the user the server runs as (a server running as root can read every
//!   process's environment, so this is checked, not assumed);
//! - in the server's own pid namespace, owned by a server in that namespace: a pid means
//!   something else in a container, so a Lorx on the host never judges a container's git, or
//!   the other way round;
//! - pinned before the kill: the process is opened as a pidfd and its start time checked again
//!   through it, so a process that exits and has its pid reused in between is never signalled.

use std::sync::OnceLock;

/// The environment variable naming the server that started a git process:
/// `<pid>:<start>:<pid namespace>`.
pub const ENV_OWNER: &str = "LORX_GIT_OWNER";

/// This process's owner tag, `<pid>:<start>:<pid namespace>`.
pub fn owner_tag() -> &'static str {
    static TAG: OnceLock<String> = OnceLock::new();
    TAG.get_or_init(|| {
        let pid = std::process::id();
        // Without /proc the start time and namespace are unknown (0). The sweep only runs
        // where /proc exists, and a tag with namespace 0 never matches it.
        format!(
            "{pid}:{}:{}",
            start_time(pid).unwrap_or(0),
            pid_namespace("self").unwrap_or(0)
        )
    })
}

/// The inode of a process's pid namespace (`/proc/<pid>/ns/pid`).
fn pid_namespace(pid: &str) -> Option<u64> {
    use std::os::unix::fs::MetadataExt;
    std::fs::metadata(format!("/proc/{pid}/ns/pid"))
        .ok()
        .map(|m| m.ino())
}

struct Owner {
    pid: u32,
    start: u64,
    namespace: u64,
}

fn parse_owner(tag: &str) -> Option<Owner> {
    let mut parts = tag.split(':');
    let owner = Owner {
        pid: parts.next()?.parse().ok()?,
        start: parts.next()?.parse().ok()?,
        namespace: parts.next()?.parse().ok()?,
    };
    parts.next().is_none().then_some(owner)
}

/// When `pid` started, in clock ticks since boot: field 22 of `/proc/<pid>/stat`.
fn start_time(pid: u32) -> Option<u64> {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    // The command name (field 2) is in parentheses and may itself contain spaces or ')'.
    let rest = &stat[stat.rfind(')')? + 1..];
    // After the name: state is field 3, so start time (22) is the 20th here.
    rest.split_whitespace().nth(19)?.parse().ok()
}

/// Whether the owner is still running. Only meaningful for an owner in this pid namespace.
fn owner_alive(owner: &Owner) -> bool {
    owner.start != 0 && start_time(owner.pid) == Some(owner.start)
}

/// The owner tag in a process's environment, if it has one.
fn owner_of(pid: u32) -> Option<String> {
    let env = std::fs::read(format!("/proc/{pid}/environ")).ok()?;
    let key = format!("{ENV_OWNER}=");
    env.split(|b| *b == 0)
        .find_map(|kv| kv.strip_prefix(key.as_bytes()))
        .map(|v| String::from_utf8_lossy(v).into_owned())
}

/// Kills every process of this user, in this pid namespace, whose owning server is gone.
/// Returns how many.
pub fn sweep() -> usize {
    use std::os::unix::fs::MetadataExt;
    let Ok(dir) = std::fs::read_dir("/proc") else {
        return 0;
    };
    let me = owner_tag();
    let Some(namespace) = pid_namespace("self") else {
        return 0;
    };
    let uid = nix::unistd::geteuid().as_raw();
    let mut killed = 0;
    for entry in dir.flatten() {
        let Some(pid) = entry
            .file_name()
            .to_str()
            .and_then(|n| n.parse::<u32>().ok())
        else {
            continue;
        };
        // This user's processes only, whatever this server could read.
        if entry.metadata().map(|m| m.uid()).ok() != Some(uid) {
            continue;
        }
        // Its start time now, to tell it from a later process that reuses the pid.
        let Some(started) = start_time(pid) else {
            continue;
        };
        let Some(tag) = owner_of(pid) else {
            continue;
        };
        if tag == me {
            continue;
        }
        let Some(owner) = parse_owner(&tag) else {
            continue;
        };
        // Pids are only comparable within one namespace: the owner's and the process's must
        // both be this server's.
        if owner.namespace != namespace
            || pid_namespace(&pid.to_string()) != Some(namespace)
            || owner_alive(&owner)
        {
            continue;
        }
        if kill_if_still(pid, started) {
            tracing::warn!(pid, owner = %tag, "killed a git process whose server is gone");
            killed += 1;
        }
    }
    killed
}

/// SIGKILLs `pid` only if it is still the process that started at `started`: pinned as a
/// pidfd first, then checked, so a pid reused in between is never signalled.
fn kill_if_still(pid: u32, started: u64) -> bool {
    use rustix::process::{Pid, PidfdFlags, Signal, pidfd_open, pidfd_send_signal};
    let Some(raw) = i32::try_from(pid).ok().and_then(Pid::from_raw) else {
        return false;
    };
    let Ok(fd) = pidfd_open(raw, PidfdFlags::empty()) else {
        // Gone already, or a kernel without pidfds (before 5.3): not worth a blind kill.
        return false;
    };
    // The fd now names that process for good. If the pid was reused before it was opened,
    // the start time says so.
    if start_time(pid) != Some(started) {
        return false;
    }
    pidfd_send_signal(&fd, Signal::KILL).is_ok()
}

/// Sweeps now, then every minute until shutdown.
pub fn spawn(state: crate::AppState) {
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(std::time::Duration::from_secs(60));
        loop {
            tokio::select! {
                () = state.shutdown.cancelled() => break,
                _ = tick.tick() => {}
            }
            // Reading /proc is blocking file I/O, a few thousand small reads at most.
            let _ = tokio::task::spawn_blocking(sweep).await;
        }
    });
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;

    fn ns() -> u64 {
        pid_namespace("self").unwrap()
    }

    fn sleeper(owner: &str) -> std::process::Child {
        std::process::Command::new("sleep")
            .arg("60")
            .env(ENV_OWNER, owner)
            .spawn()
            .expect("start sleep")
    }

    fn running(child: &mut std::process::Child) -> bool {
        child.try_wait().expect("try_wait").is_none()
    }

    fn wait_gone(child: &mut std::process::Child) -> bool {
        for _ in 0..50 {
            if !running(child) {
                return true;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        false
    }

    #[test]
    fn this_process_reads_as_alive_and_a_reused_pid_does_not() {
        assert!(owner_alive(&parse_owner(owner_tag()).unwrap()));
        let pid = std::process::id();
        let start = start_time(pid).unwrap();
        let reused = parse_owner(&format!("{pid}:{}:{}", start + 1, ns())).unwrap();
        assert!(!owner_alive(&reused), "same pid, different start");
        let unknown = parse_owner(&format!("{pid}:0:{}", ns())).unwrap();
        assert!(!owner_alive(&unknown));
        assert!(parse_owner("nonsense").is_none());
        assert!(parse_owner("1:2").is_none(), "a tag names its namespace");
        assert!(parse_owner("1:2:3:4").is_none());
    }

    #[test]
    fn orphans_of_a_dead_owner_are_killed_and_everything_else_is_left_alone() {
        // A process that has exited: its pid names nobody (or, if reused, someone who started
        // later, which the start time tells apart). Read while it is a zombie, before reaping.
        let mut gone = std::process::Command::new("true").spawn().unwrap();
        let gone_pid = gone.id();
        let gone_start = start_time(gone_pid).unwrap_or(1);
        gone.wait().unwrap();

        let mut orphan = sleeper(&format!("{gone_pid}:{gone_start}:{}", ns()));
        let mut ours = sleeper(owner_tag());
        // Owned by a live process that is not this one: another server on the machine.
        let mut other = std::process::Command::new("sleep")
            .arg("60")
            .spawn()
            .unwrap();
        let other_tag = format!(
            "{}:{}:{}",
            other.id(),
            start_time(other.id()).unwrap(),
            ns()
        );
        let mut theirs = sleeper(&other_tag);
        // Owned by a server in another pid namespace (a container): its pid means nothing
        // here, so it is never judged dead from here.
        let mut foreign = sleeper(&format!("{gone_pid}:{gone_start}:{}", ns() + 1));

        sweep();
        assert!(
            wait_gone(&mut orphan),
            "an orphan whose server is gone is killed"
        );
        assert!(running(&mut ours), "this server's own git is left alone");
        assert!(running(&mut theirs), "a live server's git is left alone");
        assert!(
            running(&mut foreign),
            "another namespace's git is left alone"
        );

        for c in [&mut ours, &mut theirs, &mut other, &mut foreign] {
            let _ = c.kill();
            let _ = c.wait();
        }
    }

    #[test]
    fn a_process_is_only_killed_if_it_is_still_the_one_that_was_checked() {
        let mut child = std::process::Command::new("sleep")
            .arg("60")
            .spawn()
            .unwrap();
        let start = start_time(child.id()).unwrap();
        // A different start time: what a reused pid looks like.
        assert!(!kill_if_still(child.id(), start + 1));
        assert!(running(&mut child), "left alone");
        assert!(kill_if_still(child.id(), start));
        assert!(wait_gone(&mut child));
        assert!(
            !kill_if_still(child.id(), start),
            "a process that has gone is not signalled"
        );
    }
}
