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
//!   descendants inherit: the server's pid and start time. Any running server sweeps, at start
//!   and every minute, for processes whose owner is no longer running and kills them. The start
//!   time makes a reused pid harmless: a process belongs to a live owner only if a process with
//!   that pid exists *and* started at that moment.
//!
//! The sweep only reads what the kernel shows this user (`/proc/<pid>/environ` is readable for
//! one's own processes only), so it can only ever touch processes this user started.

use std::sync::OnceLock;

/// The environment variable naming the server that started a git process: `<pid>:<start>`.
pub const ENV_OWNER: &str = "LORX_GIT_OWNER";

/// This process's owner tag, `<pid>:<start>`.
pub fn owner_tag() -> &'static str {
    static TAG: OnceLock<String> = OnceLock::new();
    TAG.get_or_init(|| {
        let pid = std::process::id();
        // Without /proc the start time is unknown; 0 never matches a live process's, so an
        // orphan's owner then reads as gone, which is the safe way to be wrong for a sweep
        // that only runs where /proc exists.
        format!("{pid}:{}", start_time(pid).unwrap_or(0))
    })
}

/// When `pid` started, in clock ticks since boot: field 22 of `/proc/<pid>/stat`.
fn start_time(pid: u32) -> Option<u64> {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    // The command name (field 2) is in parentheses and may itself contain spaces or ')'.
    let rest = &stat[stat.rfind(')')? + 1..];
    // After the name: state is field 3, so start time (22) is the 20th here.
    rest.split_whitespace().nth(19)?.parse().ok()
}

/// Whether the owner a tag names is still running.
fn owner_alive(tag: &str) -> bool {
    let Some((pid, start)) = tag.split_once(':') else {
        return false;
    };
    let (Ok(pid), Ok(start)) = (pid.parse::<u32>(), start.parse::<u64>()) else {
        return false;
    };
    start != 0 && start_time(pid) == Some(start)
}

/// The owner tag in a process's environment, if it has one.
fn owner_of(pid: u32) -> Option<String> {
    let env = std::fs::read(format!("/proc/{pid}/environ")).ok()?;
    let key = format!("{ENV_OWNER}=");
    env.split(|b| *b == 0)
        .find_map(|kv| kv.strip_prefix(key.as_bytes()))
        .map(|v| String::from_utf8_lossy(v).into_owned())
}

/// Kills every process this user can see whose owning server is gone. Returns how many.
pub fn sweep() -> usize {
    let Ok(dir) = std::fs::read_dir("/proc") else {
        return 0;
    };
    let me = owner_tag();
    let mut killed = 0;
    for entry in dir.flatten() {
        let Some(pid) = entry
            .file_name()
            .to_str()
            .and_then(|n| n.parse::<u32>().ok())
        else {
            continue;
        };
        let Some(owner) = owner_of(pid) else {
            continue;
        };
        if owner == me || owner_alive(&owner) {
            continue;
        }
        let Ok(raw) = i32::try_from(pid) else {
            continue;
        };
        if nix::sys::signal::kill(
            nix::unistd::Pid::from_raw(raw),
            nix::sys::signal::Signal::SIGKILL,
        )
        .is_ok()
        {
            tracing::warn!(pid, owner = %owner, "killed a git process whose server is gone");
            killed += 1;
        }
    }
    killed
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
        assert!(owner_alive(owner_tag()));
        let pid = std::process::id();
        let start = start_time(pid).unwrap();
        assert!(
            !owner_alive(&format!("{pid}:{}", start + 1)),
            "same pid, different start"
        );
        assert!(!owner_alive("nonsense"));
        assert!(!owner_alive(&format!("{pid}:0")));
    }

    #[test]
    fn orphans_of_a_dead_owner_are_killed_and_live_owners_are_left_alone() {
        // A process that has exited: its pid names nobody (or, if reused, someone who started
        // later, which the start time tells apart).
        let mut gone = std::process::Command::new("true").spawn().unwrap();
        let gone_pid = gone.id();
        let gone_start = start_time(gone_pid).unwrap_or(1);
        gone.wait().unwrap();

        let mut orphan = sleeper(&format!("{gone_pid}:{gone_start}"));
        let mut ours = sleeper(owner_tag());
        // Owned by a live process that is not this one: another server on the machine.
        let mut other = std::process::Command::new("sleep")
            .arg("60")
            .spawn()
            .unwrap();
        let other_tag = format!("{}:{}", other.id(), start_time(other.id()).unwrap());
        let mut theirs = sleeper(&other_tag);

        sweep();
        assert!(
            wait_gone(&mut orphan),
            "an orphan whose server is gone is killed"
        );
        assert!(running(&mut ours), "this server's own git is left alone");
        assert!(running(&mut theirs), "a live server's git is left alone");

        for c in [&mut ours, &mut theirs, &mut other] {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
}
