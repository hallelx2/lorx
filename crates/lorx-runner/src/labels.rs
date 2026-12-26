//! Labels a machine offers besides the ones its owner names: its OS and architecture, how
//! many CPUs and how much memory it has, and `docker` when Docker can run a job.

use std::{
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

/// The server stores at most this many labels on a runner.
pub const MAX_LABELS: usize = 32;

/// OS, architecture, `cpu-<N>`, `mem-<N>g` when memory can be read, and `docker` when Docker
/// answers. Always lowercase, as the server stores labels.
pub fn auto_labels() -> Vec<String> {
    merge_labels(
        &capability_labels(cpu_count(), memory_bytes(), docker_available()),
        &[os(), arch()],
    )
}

/// The hardware and capability labels, from values a test can supply.
pub fn capability_labels(cpus: usize, mem_bytes: Option<u64>, docker: bool) -> Vec<String> {
    let mut labels = vec![format!("cpu-{}", cpus.max(1))];
    if let Some(bytes) = mem_bytes {
        labels.push(format!("mem-{}g", memory_gb(bytes)));
    }
    if docker {
        labels.push("docker".to_owned());
    }
    labels
}

/// User labels first, then any of `extra` that aren't already there. Empty names go, and
/// everything is lowercased the way the server stores it.
pub fn merge_labels(user: &[String], extra: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    for l in user.iter().chain(extra) {
        let l = l.trim().to_lowercase();
        if l.is_empty() || out.contains(&l) {
            continue;
        }
        out.push(l);
    }
    out
}

/// Keep a label list within the server's limit. User labels stay first; OS and architecture
/// are kept when they would otherwise be dropped, so routing still sees the machine.
pub fn cap_labels(labels: Vec<String>) -> Vec<String> {
    if labels.len() <= MAX_LABELS {
        return labels;
    }
    let os = os();
    let arch = arch();
    let mut kept: Vec<String> = labels.iter().take(MAX_LABELS).cloned().collect();
    for required in [&os, &arch] {
        if kept.iter().any(|l| l == required) {
            continue;
        }
        if let Some(i) = kept
            .iter()
            .rposition(|l| l != &os && l != &arch && !is_machine_label(l))
            .or_else(|| kept.iter().rposition(|l| l != &os && l != &arch))
        {
            kept[i] = required.clone();
        }
    }
    kept
}

/// Labels this runner offers now: its custom ones, plus the machine's current capabilities.
/// Saved automatic labels are replaced so a runner does not keep advertising Docker, CPU or
/// memory it no longer has.
pub fn offered_labels(registered: &[String]) -> Vec<String> {
    let custom: Vec<String> = registered
        .iter()
        .filter(|l| !is_machine_label(l))
        .cloned()
        .collect();
    cap_labels(merge_labels(&custom, &auto_labels()))
}

/// OS, architecture, `cpu-<N>`, `mem-<N>g` and `docker`: the labels this crate detects.
pub fn is_machine_label(label: &str) -> bool {
    let l = label.trim().to_ascii_lowercase();
    l == os()
        || l == arch()
        || l == "linux"
        || l == "macos"
        || l == "windows"
        || l == "x64"
        || l == "arm64"
        || l == "docker"
        || is_cpu_label(&l)
        || is_mem_label(&l)
}

fn is_cpu_label(l: &str) -> bool {
    l.strip_prefix("cpu-")
        .is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()))
}

fn is_mem_label(l: &str) -> bool {
    l.strip_prefix("mem-")
        .and_then(|s| s.strip_suffix('g'))
        .is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()))
}

pub fn os() -> String {
    std::env::consts::OS.to_owned()
}

pub fn arch() -> String {
    match std::env::consts::ARCH {
        "x86_64" => "x64".to_owned(),
        "aarch64" => "arm64".to_owned(),
        a => a.to_owned(),
    }
}

pub fn cpu_count() -> usize {
    std::thread::available_parallelism().map_or(1, |n| n.get())
}

/// This machine's memory, where it can be read. On Linux this is the lower of host memory
/// and the process's cgroup limit, so a container does not advertise the host's RAM.
pub fn memory_bytes() -> Option<u64> {
    #[cfg(target_os = "linux")]
    {
        linux_memory_bytes()
    }
    #[cfg(target_os = "macos")]
    {
        macos_memory_bytes()
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    {
        None
    }
}

/// Nearest gigabyte, at least 1: a 16 GB machine often reports a little under 16.
pub fn memory_gb(bytes: u64) -> u64 {
    ((bytes + (1 << 29)) >> 30).max(1)
}

/// The lower of host memory and a finite cgroup limit.
pub fn effective_memory(host: Option<u64>, cgroup: Option<u64>) -> Option<u64> {
    match (host, cgroup) {
        (Some(h), Some(c)) => Some(h.min(c)),
        (Some(h), None) => Some(h),
        (None, Some(c)) => Some(c),
        (None, None) => None,
    }
}

/// A cgroup memory file: `max` and the v1 "unlimited" value mean no limit.
pub fn parse_cgroup_memory(text: &str, v1: bool) -> Option<u64> {
    let t = text.trim();
    if t.is_empty() || t == "max" {
        return None;
    }
    let n: u64 = t.parse().ok()?;
    if v1 && n >= (1 << 62) {
        return None;
    }
    Some(n)
}

fn docker_available() -> bool {
    command_succeeds("docker", &["info"], Duration::from_secs(3))
}

fn command_succeeds(program: &str, args: &[&str], wait: Duration) -> bool {
    let mut child = match Command::new(program)
        .args(args)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    {
        Ok(c) => c,
        Err(_) => return false,
    };
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return status.success(),
            Ok(None) if start.elapsed() >= wait => {
                let _ = child.kill();
                let _ = child.wait();
                return false;
            }
            Ok(None) => thread::sleep(Duration::from_millis(50)),
            Err(_) => return false,
        }
    }
}

#[cfg(target_os = "linux")]
fn linux_memory_bytes() -> Option<u64> {
    effective_memory(meminfo_bytes(), cgroup_memory_limit())
}

#[cfg(target_os = "linux")]
fn meminfo_bytes() -> Option<u64> {
    let info = std::fs::read_to_string("/proc/meminfo").ok()?;
    let kb: u64 = info
        .lines()
        .find_map(|l| l.strip_prefix("MemTotal:"))?
        .trim()
        .trim_end_matches("kB")
        .trim()
        .parse()
        .ok()?;
    Some(kb * 1024)
}

/// The tightest finite memory limit on this process's cgroup path.
#[cfg(target_os = "linux")]
fn cgroup_memory_limit() -> Option<u64> {
    let text = std::fs::read_to_string("/proc/self/cgroup").ok()?;
    let mut min: Option<u64> = None;
    for line in text.lines() {
        let Some((controllers, path)) = parse_cgroup_line(line) else {
            continue;
        };
        let v2 = controllers.is_empty();
        if !v2 && !controllers.split(',').any(|c| c == "memory") {
            continue;
        }
        let root = if v2 {
            std::path::PathBuf::from("/sys/fs/cgroup")
        } else {
            std::path::PathBuf::from("/sys/fs/cgroup/memory")
        };
        let rel = path.trim_start_matches('/');
        let mut dir = if rel.is_empty() {
            root.clone()
        } else {
            root.join(rel)
        };
        loop {
            let file = if v2 {
                dir.join("memory.max")
            } else {
                dir.join("memory.limit_in_bytes")
            };
            if let Ok(body) = std::fs::read_to_string(&file)
                && let Some(limit) = parse_cgroup_memory(&body, !v2)
            {
                min = Some(min.map_or(limit, |m| m.min(limit)));
            }
            if dir == root || !dir.starts_with(&root) {
                break;
            }
            if !dir.pop() {
                break;
            }
        }
    }
    min
}

/// `0::/path` (v2) or `N:controllers:/path` (v1).
pub fn parse_cgroup_line(line: &str) -> Option<(&str, &str)> {
    let mut parts = line.splitn(3, ':');
    let _id = parts.next()?;
    let controllers = parts.next()?;
    let path = parts.next()?;
    Some((controllers, path))
}

#[cfg(target_os = "macos")]
fn macos_memory_bytes() -> Option<u64> {
    let out = Command::new("sysctl")
        .args(["-n", "hw.memsize"])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    String::from_utf8_lossy(&out.stdout).trim().parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capability_labels_name_cpu_memory_and_docker() {
        assert_eq!(
            capability_labels(8, Some(16 * (1 << 30)), true),
            ["cpu-8", "mem-16g", "docker"]
        );
        assert_eq!(capability_labels(1, None, false), ["cpu-1"]);
        // A little under 16 GB still counts as 16.
        assert_eq!(memory_gb(16 * (1 << 30) - 200_000_000), 16);
        assert_eq!(memory_gb(1), 1);
    }

    #[test]
    fn merge_keeps_user_labels_and_adds_missing_auto_ones() {
        let merged = merge_labels(
            &["GPU".into(), " linux ".into(), "".into()],
            &["linux".into(), "cpu-4".into(), "gpu".into()],
        );
        assert_eq!(merged, ["gpu", "linux", "cpu-4"]);
    }

    #[test]
    fn this_machine_reports_cpu_and_os_labels() {
        let labels = auto_labels();
        assert!(
            labels.iter().any(|l| l.starts_with("cpu-")),
            "missing cpu label: {labels:?}"
        );
        assert!(labels.contains(&os()), "missing os: {labels:?}");
        assert!(labels.contains(&arch()), "missing arch: {labels:?}");
        if memory_bytes().is_some() {
            assert!(
                labels
                    .iter()
                    .any(|l| l.starts_with("mem-") && l.ends_with('g')),
                "missing mem label: {labels:?}"
            );
        }
        for l in &labels {
            assert!(
                l.chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.')),
                "label {l:?} is not one the server accepts"
            );
        }
    }

    #[test]
    fn offered_labels_replace_stale_machine_labels() {
        let offered = offered_labels(&[
            "gpu".into(),
            "docker".into(),
            "cpu-1".into(),
            "mem-1g".into(),
            os(),
            arch(),
        ]);
        assert!(offered.contains(&"gpu".to_owned()), "{offered:?}");
        assert!(offered.iter().any(|l| l.starts_with("cpu-")), "{offered:?}");
        let cpu = format!("cpu-{}", cpu_count());
        assert!(offered.contains(&cpu), "{offered:?}");
        if !docker_available() {
            assert!(
                !offered.iter().any(|l| l == "docker"),
                "stale docker label kept: {offered:?}"
            );
        }
    }

    #[test]
    fn cap_labels_stays_within_the_server_limit() {
        let mut labels: Vec<String> = (0..40).map(|i| format!("custom-{i}")).collect();
        labels.push(os());
        labels.push(arch());
        let capped = cap_labels(labels);
        assert_eq!(capped.len(), MAX_LABELS);
        assert!(capped.contains(&os()), "{capped:?}");
        assert!(capped.contains(&arch()), "{capped:?}");
        assert_eq!(capped[0], "custom-0");
    }

    #[test]
    fn cgroup_memory_uses_the_tighter_limit() {
        assert_eq!(parse_cgroup_memory("max\n", false), None);
        assert_eq!(
            parse_cgroup_memory("15706890240\n", false),
            Some(15706890240)
        );
        assert_eq!(
            parse_cgroup_memory("9223372036854771712\n", true),
            None,
            "v1 unlimited"
        );
        assert_eq!(
            effective_memory(Some(16 << 30), Some(2 << 30)),
            Some(2 << 30)
        );
        assert_eq!(
            parse_cgroup_line("0::/system.slice/job"),
            Some(("", "/system.slice/job"))
        );
        assert_eq!(
            parse_cgroup_line("4:memory:/docker/abc"),
            Some(("memory", "/docker/abc"))
        );
    }
}
