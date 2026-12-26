//! A user-level background service that keeps `run` going: a systemd user unit on Linux, a
//! launchd agent on macOS. Restart on failure, never as root.

use std::{
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

use anyhow::{Context, Result, bail};

/// How the service starts the runner.
#[derive(Debug, Clone)]
pub struct ServiceSpec {
    /// The binary (`bit` or `lorx-runner`).
    pub program: PathBuf,
    /// Arguments after the binary (`runner run`, or `run`).
    pub args: Vec<String>,
    /// PATH the service should see, so jobs find git and the rest.
    pub path: String,
}

impl ServiceSpec {
    /// The service for this process: `bit runner run` or `lorx-runner run`.
    pub fn current(command: &str) -> Result<Self> {
        let program = std::env::current_exe().context("finding this runner's binary")?;
        let args = if command == "bit runner" {
            vec!["runner".to_owned(), "run".to_owned()]
        } else {
            vec!["run".to_owned()]
        };
        Ok(Self {
            program,
            args,
            path: service_search_path(),
        })
    }
}

/// systemd user unit text.
pub fn systemd_unit(spec: &ServiceSpec) -> String {
    let exec = systemd_exec(spec);
    format!(
        "\
# Lorx runner: takes CI jobs from Lorx and runs them on this machine.
[Unit]
Description=Lorx runner
After=network-online.target
Wants=network-online.target

[Service]
Type=simple
ExecStart={exec}
Restart=on-failure
RestartSec=10
KillSignal=SIGTERM
TimeoutStopSec=30min
Environment=PATH={path}

[Install]
WantedBy=default.target
",
        path = spec.path
    )
}

/// launchd agent plist text. KeepAlive with SuccessfulExit false restarts on failure only.
pub fn launchd_plist(spec: &ServiceSpec) -> String {
    let mut args = vec![spec.program.display().to_string()];
    args.extend(spec.args.iter().cloned());
    let args_xml: String = args
        .iter()
        .map(|a| format!("    <string>{}</string>\n", xml_escape(a)))
        .collect();
    format!(
        "\
<?xml version=\"1.0\" encoding=\"UTF-8\"?>
<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">
<plist version=\"1.0\">
<dict>
  <key>Label</key>
  <string>space.lorx.runner</string>
  <key>ProgramArguments</key>
  <array>
{args_xml}  </array>
  <key>RunAtLoad</key>
  <true/>
  <key>KeepAlive</key>
  <dict>
    <key>SuccessfulExit</key>
    <false/>
  </dict>
  <key>EnvironmentVariables</key>
  <dict>
    <key>PATH</key>
    <string>{path}</string>
  </dict>
</dict>
</plist>
",
        path = xml_escape(&spec.path)
    )
}

/// Where the service file lives for this user.
pub fn service_path() -> Result<PathBuf> {
    match std::env::consts::OS {
        "linux" => Ok(linux_config_dir()?.join("systemd/user/lorx-runner.service")),
        "macos" => Ok(home_dir()?.join("Library/LaunchAgents/space.lorx.runner.plist")),
        other => bail!("a background runner service is supported on Linux and macOS, not {other}"),
    }
}

/// Writes the service file and starts it. An existing service is replaced and restarted.
pub fn install(spec: &ServiceSpec) -> Result<PathBuf> {
    let path = service_path()?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
    }
    let body = match std::env::consts::OS {
        "linux" => systemd_unit(spec),
        "macos" => launchd_plist(spec),
        other => bail!("a background runner service is supported on Linux and macOS, not {other}"),
    };
    std::fs::write(&path, body).with_context(|| format!("writing {}", path.display()))?;
    start(&path)?;
    Ok(path)
}

/// Stops the service if it is running and removes its file. Missing is fine.
pub fn uninstall() -> Result<bool> {
    let path = match service_path() {
        Ok(p) => p,
        Err(_) => return Ok(false),
    };
    let present = path.exists();
    stop(&path);
    if present {
        std::fs::remove_file(&path).with_context(|| format!("removing {}", path.display()))?;
    }
    Ok(present)
}

pub fn installed() -> bool {
    service_path().is_ok_and(|p| p.exists())
}

fn start(path: &Path) -> Result<()> {
    if std::env::var_os("LORX_RUNNER_SERVICE_SKIP_START").is_some() {
        println!(
            "Wrote the runner service to {} (not started: LORX_RUNNER_SERVICE_SKIP_START is set).",
            path.display()
        );
        return Ok(());
    }
    match std::env::consts::OS {
        "linux" => start_systemd(),
        "macos" => start_launchd(path),
        _ => Ok(()),
    }
}

fn start_systemd() -> Result<()> {
    if !command_ok("systemctl", &["--user", "daemon-reload"]) {
        println!(
            "Wrote the systemd user unit, but `systemctl --user` isn't available in this session."
        );
        println!("Start it with: systemctl --user enable --now lorx-runner.service");
        println!("To keep it running after you log out: loginctl enable-linger \"$USER\"");
        return Ok(());
    }
    if !command_ok(
        "systemctl",
        &["--user", "enable", "--now", "lorx-runner.service"],
    ) {
        bail!(
            "could not start the runner service: systemctl --user enable --now lorx-runner.service"
        );
    }
    println!("The runner service is enabled and running (systemd user unit lorx-runner.service).");
    println!("To keep it running after you log out: loginctl enable-linger \"$USER\"");
    Ok(())
}

fn start_launchd(path: &Path) -> Result<()> {
    let uid = uid();
    let domain = format!("gui/{uid}");
    let _ = Command::new("launchctl")
        .args(["bootout", &domain, &path.display().to_string()])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    let bootstrapped = Command::new("launchctl")
        .args(["bootstrap", &domain, &path.display().to_string()])
        .status()
        .is_ok_and(|s| s.success());
    if !bootstrapped {
        let loaded = Command::new("launchctl")
            .args(["load", "-w", &path.display().to_string()])
            .status()
            .is_ok_and(|s| s.success());
        if !loaded {
            println!(
                "Wrote the launchd agent to {}, but launchctl could not start it in this session.",
                path.display()
            );
            println!("Start it with: launchctl load -w {}", path.display());
            return Ok(());
        }
    }
    let _ = Command::new("launchctl")
        .args(["enable", &format!("{domain}/space.lorx.runner")])
        .status();
    let _ = Command::new("launchctl")
        .args(["kickstart", "-k", &format!("{domain}/space.lorx.runner")])
        .status();
    println!("The runner service is loaded (launchd agent space.lorx.runner).");
    Ok(())
}

fn stop(path: &Path) {
    if std::env::var_os("LORX_RUNNER_SERVICE_SKIP_START").is_some() {
        return;
    }
    match std::env::consts::OS {
        "linux" => {
            let _ = Command::new("systemctl")
                .args(["--user", "disable", "--now", "lorx-runner.service"])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
            let _ = Command::new("systemctl")
                .args(["--user", "daemon-reload"])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
        }
        "macos" => {
            let uid = uid();
            let domain = format!("gui/{uid}");
            let _ = Command::new("launchctl")
                .args(["bootout", &domain, &path.display().to_string()])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
            let _ = Command::new("launchctl")
                .args(["unload", "-w", &path.display().to_string()])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
        }
        _ => {}
    }
}

fn command_ok(cmd: &str, args: &[&str]) -> bool {
    Command::new(cmd)
        .args(args)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

fn systemd_exec(spec: &ServiceSpec) -> String {
    let mut parts = vec![quote_systemd(&spec.program.display().to_string())];
    parts.extend(spec.args.iter().map(|a| quote_systemd(a)));
    parts.join(" ")
}

fn quote_systemd(s: &str) -> String {
    if s.chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '/' | '.' | '_' | '-' | '+'))
    {
        s.to_owned()
    } else {
        format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
    }
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn service_search_path() -> String {
    let mut parts = Vec::new();
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        parts.push(dir.display().to_string());
    }
    if let Some(home) = std::env::var_os("HOME") {
        let home = PathBuf::from(home);
        parts.push(home.join(".local/bin").display().to_string());
        parts.push(home.join(".cargo/bin").display().to_string());
    }
    parts.extend(
        ["/usr/local/bin", "/usr/bin", "/bin"]
            .into_iter()
            .map(str::to_owned),
    );
    if let Ok(existing) = std::env::var("PATH") {
        for p in existing.split(':').filter(|p| !p.is_empty()) {
            if !parts.iter().any(|e| e == p) {
                parts.push(p.to_owned());
            }
        }
    }
    parts.join(":")
}

fn linux_config_dir() -> Result<PathBuf> {
    if let Some(p) = std::env::var_os("XDG_CONFIG_HOME").filter(|p| !p.is_empty()) {
        return Ok(PathBuf::from(p));
    }
    Ok(home_dir()?.join(".config"))
}

fn home_dir() -> Result<PathBuf> {
    std::env::var_os("HOME")
        .filter(|h| !h.is_empty())
        .map(PathBuf::from)
        .or_else(dirs::home_dir)
        .context("no home directory on this system")
}

fn uid() -> u32 {
    #[cfg(unix)]
    {
        rustix_uid()
    }
    #[cfg(not(unix))]
    {
        0
    }
}

#[cfg(unix)]
fn rustix_uid() -> u32 {
    // Avoid a new dependency: `id -u` is on every Unix this runner supports.
    Command::new("id")
        .arg("-u")
        .output()
        .ok()
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .and_then(|s| s.trim().parse().ok())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec() -> ServiceSpec {
        ServiceSpec {
            program: PathBuf::from("/home/runner/.local/bin/bit"),
            args: vec!["runner".into(), "run".into()],
            path: "/home/runner/.local/bin:/usr/bin:/bin".into(),
        }
    }

    #[test]
    fn systemd_unit_restarts_on_failure_and_runs_bit_runner() {
        let unit = systemd_unit(&spec());
        assert!(unit.contains("ExecStart=/home/runner/.local/bin/bit runner run"));
        assert!(unit.contains("Restart=on-failure"));
        assert!(unit.contains("RestartSec=10"));
        assert!(unit.contains("WantedBy=default.target"));
        assert!(unit.contains("TimeoutStopSec=30min"));
        assert!(!unit.contains("User=root"));
    }

    #[test]
    fn launchd_plist_restarts_on_failure_and_runs_bit_runner() {
        let plist = launchd_plist(&spec());
        assert!(plist.contains("<string>space.lorx.runner</string>"));
        assert!(plist.contains("<string>/home/runner/.local/bin/bit</string>"));
        assert!(plist.contains("<string>runner</string>"));
        assert!(plist.contains("<string>run</string>"));
        assert!(plist.contains("<key>SuccessfulExit</key>"));
        assert!(plist.contains("<false/>"));
        assert!(plist.contains("<key>RunAtLoad</key>"));
    }

    #[test]
    fn systemd_quotes_a_path_with_spaces() {
        let unit = systemd_unit(&ServiceSpec {
            program: PathBuf::from("/home/runner/My Apps/bit"),
            args: vec!["runner".into(), "run".into()],
            path: "/usr/bin".into(),
        });
        assert!(unit.contains("ExecStart=\"/home/runner/My Apps/bit\" runner run"));
    }

    #[test]
    fn launchd_escapes_xml_in_paths() {
        let plist = launchd_plist(&ServiceSpec {
            program: PathBuf::from("/tmp/a&b/bit"),
            args: vec!["run".into()],
            path: "/usr/bin".into(),
        });
        assert!(plist.contains("<string>/tmp/a&amp;b/bit</string>"));
    }
}
