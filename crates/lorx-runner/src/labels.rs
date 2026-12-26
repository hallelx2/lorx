//! Labels a machine offers besides the ones its owner names: its OS and architecture, how
//! many CPUs and how much memory it has, and `docker` when Docker can run a job.

use std::process::{Command, Stdio};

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

/// Labels this runner offers now: what it registered with, plus the machine's current ones.
pub fn offered_labels(registered: &[String]) -> Vec<String> {
    merge_labels(registered, &auto_labels())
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

/// This machine's memory, where it can be read.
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

fn docker_available() -> bool {
    Command::new("docker")
        .arg("--version")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

#[cfg(target_os = "linux")]
fn linux_memory_bytes() -> Option<u64> {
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
}
