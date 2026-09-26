//! bit keeping itself current (HAL-1598): `bit upgrade` downloads this platform's build from
//! where the installers do (`https://git.lorx.space/dl/bit`, or `BIT_DOWNLOAD_URL`), checks it
//! against the release's SHA256SUMS and puts it in place of the running binary; and, at most
//! once a day on an interactive terminal, bit says when a newer version is out.

use std::{
    io::Read,
    path::{Path, PathBuf},
    sync::mpsc,
    time::Duration,
};

use anyhow::{Context, Result, anyhow, bail};
use semver::Version;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// Where releases are published, as the installers know it.
pub const DEFAULT_BASE: &str = "https://git.lorx.space/dl/bit";

/// The version this binary is.
pub fn current() -> Version {
    Version::parse(env!("CARGO_PKG_VERSION")).expect("the crate version is semver")
}

fn base() -> String {
    std::env::var("BIT_DOWNLOAD_URL")
        .ok()
        .filter(|u| !u.is_empty())
        .unwrap_or_else(|| DEFAULT_BASE.to_owned())
        .trim_end_matches('/')
        .to_owned()
}

/// The release archive for the platform this binary was built for, as the installers name it
/// (Linux builds are the static musl ones).
pub fn target() -> Option<&'static str> {
    Some(match (std::env::consts::OS, std::env::consts::ARCH) {
        ("linux", "x86_64") => "x86_64-unknown-linux-musl",
        ("linux", "aarch64") => "aarch64-unknown-linux-musl",
        ("macos", "x86_64") => "x86_64-apple-darwin",
        ("macos", "aarch64") => "aarch64-apple-darwin",
        ("windows", "x86_64") => "x86_64-pc-windows-msvc",
        ("windows", "aarch64") => "aarch64-pc-windows-msvc",
        _ => return None,
    })
}

fn archive_name(version: &Version, target: &str) -> String {
    let ext = if target.contains("windows") {
        "zip"
    } else {
        "tar.gz"
    };
    format!("bit-{version}-{target}.{ext}")
}

fn client(timeout: Duration) -> Result<reqwest::blocking::Client> {
    Ok(reqwest::blocking::Client::builder()
        .user_agent(concat!("bit/", env!("CARGO_PKG_VERSION")))
        .timeout(timeout)
        .https_only(!base().starts_with("http://"))
        .build()?)
}

fn get_text(client: &reqwest::blocking::Client, url: &str) -> Result<String> {
    let res = client
        .get(url)
        .send()
        .with_context(|| format!("could not reach {url}"))?;
    if !res.status().is_success() {
        bail!("{url} answered {}", res.status());
    }
    Ok(res.text()?)
}

/// The newest published version.
pub fn latest(timeout: Duration) -> Result<Version> {
    let text = get_text(&client(timeout)?, &format!("{}/latest", base()))?;
    parse_version(&text)
}

fn parse_version(text: &str) -> Result<Version> {
    let v = text.trim().trim_start_matches('v');
    Version::parse(v).map_err(|e| anyhow!("{v:?} is not a version: {e}"))
}

/// Where this binary came from, which decides whether it may replace itself.
#[derive(Debug, PartialEq, Eq)]
pub enum Source {
    /// The installers' build: bit replaces itself.
    Release,
    /// `cargo install`: cargo does the upgrade.
    Cargo,
}

pub fn source(exe: &Path) -> Source {
    let cargo_bin = std::env::var_os("CARGO_HOME")
        .map(PathBuf::from)
        .or_else(|| dirs::home_dir().map(|h| h.join(".cargo")))
        .map(|c| c.join("bin"));
    match cargo_bin {
        Some(dir) if exe.parent().is_some_and(|p| same_dir(p, &dir)) => Source::Cargo,
        _ => Source::Release,
    }
}

fn same_dir(a: &Path, b: &Path) -> bool {
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(a), Ok(b)) => a == b,
        _ => a == b,
    }
}

/// The SHA-256 `SHA256SUMS` gives for `name`: `<hash>  <name>` or `<hash> *<name>`.
fn expected_sum(sums: &str, name: &str) -> Option<String> {
    sums.lines().find_map(|l| {
        let (hash, rest) = l.split_once(' ')?;
        let file = rest.trim_start_matches(' ').trim_start_matches('*');
        (hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit()) && file == name)
            .then(|| hash.to_ascii_lowercase())
    })
}

/// The `bit` (or `bit.exe`) inside a release archive.
fn extract(archive: &[u8], zip: bool) -> Result<Vec<u8>> {
    if zip {
        let mut z = zip::ZipArchive::new(std::io::Cursor::new(archive))
            .context("the download is not a zip archive")?;
        let mut f = z
            .by_name("bit.exe")
            .context("the archive has no bit.exe in it")?;
        let mut out = Vec::new();
        f.read_to_end(&mut out)?;
        return Ok(out);
    }
    let mut tar = tar::Archive::new(flate2::read::GzDecoder::new(archive));
    for entry in tar
        .entries()
        .context("the download is not a tar.gz archive")?
    {
        let mut entry = entry?;
        if entry.path()?.as_os_str() == "bit" {
            let mut out = Vec::new();
            entry.read_to_end(&mut out)?;
            return Ok(out);
        }
    }
    bail!("the archive has no bit in it")
}

pub struct UpgradeOptions {
    /// A version to install instead of the latest (may be older: an explicit downgrade).
    pub version: Option<String>,
    /// Only say whether there is a newer version.
    pub check: bool,
}

pub fn run(opts: UpgradeOptions) -> Result<()> {
    let now = current();
    let wanted = match &opts.version {
        Some(v) => parse_version(v)?,
        None => latest(Duration::from_secs(20))?,
    };
    // Remember what we learnt, so the daily notice does not ask again today.
    if opts.version.is_none() {
        let _ = save_check(&wanted);
    }
    if opts.check {
        if wanted > now {
            println!("bit {wanted} is out (you have {now}): run bit upgrade");
        } else {
            println!("bit {now} is the latest");
        }
        return Ok(());
    }
    if opts.version.is_none() && wanted <= now {
        println!("bit {now} is the latest");
        return Ok(());
    }
    if wanted == now {
        println!("bit {now} is already installed");
        return Ok(());
    }
    let exe = std::env::current_exe().context("could not tell where bit is installed")?;
    if source(&exe) == Source::Cargo {
        bail!(
            "this bit was installed with cargo ({}): upgrade it with cargo install --locked --path crates/bit from an up-to-date checkout of Lorx",
            exe.display()
        );
    }
    let target = target().ok_or_else(|| {
        anyhow!(
            "there is no bit build for {} {}: build it from source",
            std::env::consts::OS,
            std::env::consts::ARCH
        )
    })?;
    let name = archive_name(&wanted, target);
    let base = base();
    let client = client(Duration::from_secs(300))?;
    eprintln!("Downloading bit {wanted} for {target}");
    let sums = get_text(&client, &format!("{base}/v{wanted}/SHA256SUMS"))?;
    let want = expected_sum(&sums, &name)
        .ok_or_else(|| anyhow!("bit {wanted} has no build for {target}"))?;
    let url = format!("{base}/v{wanted}/{name}");
    let res = client
        .get(&url)
        .send()
        .with_context(|| format!("could not reach {url}"))?;
    if !res.status().is_success() {
        bail!("{url} answered {}", res.status());
    }
    let archive = res.bytes()?;
    let got = hex::encode(Sha256::digest(&archive));
    if got != want {
        bail!("{name} does not match its checksum: not installing it");
    }
    let binary = extract(&archive, name.ends_with(".zip"))?;
    replace(&exe, &binary)?;
    println!("Upgraded bit {now} to {wanted} ({})", exe.display());
    Ok(())
}

/// Puts `binary` in place of the running executable at `exe`.
fn replace(exe: &Path, binary: &[u8]) -> Result<()> {
    let dir = exe
        .parent()
        .ok_or_else(|| anyhow!("{} has no directory", exe.display()))?;
    // Written next to it first, so the swap is a rename on the same filesystem and a failed
    // download never leaves a half-written bit.
    let mut staged = tempfile::Builder::new()
        .prefix(".bit-upgrade")
        .tempfile_in(dir)
        .with_context(|| format!("could not write to {} (is it yours?)", dir.display()))?;
    std::io::Write::write_all(&mut staged, binary)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(staged.path(), std::fs::Permissions::from_mode(0o755))?;
    }
    // Replaces the running binary (on Windows, by moving it aside, as a running exe cannot be
    // overwritten).
    self_replace::self_replace(staged.path()).context("could not replace the running bit")?;
    Ok(())
}

// ---- the daily notice ------------------------------------------------------------------------

#[derive(Serialize, Deserialize)]
struct Checked {
    at: chrono::DateTime<chrono::Utc>,
    latest: String,
}

fn check_file() -> Option<PathBuf> {
    crate::hosts::config_dir()
        .ok()
        .map(|d| d.join("update-check.json"))
}

fn load_check() -> Option<Checked> {
    serde_json::from_slice(&std::fs::read(check_file()?).ok()?).ok()
}

fn save_check(latest: &Version) -> Result<()> {
    let path = check_file().ok_or_else(|| anyhow!("no configuration directory"))?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(
        path,
        serde_json::to_vec(&Checked {
            at: chrono::Utc::now(),
            latest: latest.to_string(),
        })?,
    )?;
    Ok(())
}

/// Whether to look for a new version around this command: a person at a terminal (not a
/// script, a pipe or CI), who has not turned it off.
pub fn notice_wanted(quiet_command: bool) -> bool {
    use std::io::IsTerminal;
    !quiet_command
        && std::io::stderr().is_terminal()
        && std::io::stdout().is_terminal()
        && std::env::var_os("CI").is_none()
        && std::env::var_os("BIT_NO_UPDATE_CHECK").is_none_or(|v| v.is_empty() || v == "0")
}

/// A look for a newer version, running beside the command. `finish` prints the notice if the
/// answer (fresh, or remembered from earlier today) is a newer version.
pub struct Notice {
    known: Option<Version>,
    pending: Option<mpsc::Receiver<Option<Version>>>,
}

impl Notice {
    pub fn start(wanted: bool) -> Notice {
        if !wanted {
            return Notice {
                known: None,
                pending: None,
            };
        }
        if let Some(c) = load_check()
            && chrono::Utc::now() - c.at < chrono::Duration::hours(24)
        {
            return Notice {
                known: Version::parse(&c.latest).ok(),
                pending: None,
            };
        }
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let found = latest(Duration::from_secs(2)).ok();
            if let Some(v) = &found {
                let _ = save_check(v);
            }
            let _ = tx.send(found);
        });
        Notice {
            known: None,
            pending: Some(rx),
        }
    }

    pub fn finish(self) {
        // Never waits: an answer not in by the time the command is done is used next time.
        let found = self
            .known
            .or_else(|| self.pending.and_then(|rx| rx.try_recv().ok().flatten()));
        if let Some(v) = found
            && v > current()
        {
            eprintln!("\nbit {v} is out (you have {}): run bit upgrade", current());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checksum_lines_are_read_in_both_modes_and_names_match_whole() {
        let a = "a".repeat(64);
        let b = "B".repeat(64);
        let sums = format!(
            "{a}  bit-0.2.0-x86_64-unknown-linux-musl.tar.gz\n{b} *bit-0.2.0-x86_64-pc-windows-msvc.zip\n"
        );
        assert_eq!(
            expected_sum(&sums, "bit-0.2.0-x86_64-unknown-linux-musl.tar.gz"),
            Some(a.clone())
        );
        assert_eq!(
            expected_sum(&sums, "bit-0.2.0-x86_64-pc-windows-msvc.zip"),
            Some(b.to_ascii_lowercase())
        );
        assert_eq!(
            expected_sum(&sums, "bit-0.2.0-x86_64-unknown-linux-musl.tar"),
            None
        );
        assert_eq!(expected_sum(&sums, "unknown-linux-musl.tar.gz"), None);
    }

    #[test]
    fn archives_are_named_as_the_installers_expect() {
        let v = Version::new(0, 2, 0);
        assert_eq!(
            archive_name(&v, "aarch64-apple-darwin"),
            "bit-0.2.0-aarch64-apple-darwin.tar.gz"
        );
        assert_eq!(
            archive_name(&v, "x86_64-pc-windows-msvc"),
            "bit-0.2.0-x86_64-pc-windows-msvc.zip"
        );
        assert!(target().is_some(), "this platform has a release build");
    }

    #[test]
    fn versions_parse_with_or_without_a_v() {
        assert_eq!(parse_version("0.1.0\n").unwrap(), Version::new(0, 1, 0));
        assert_eq!(parse_version("v0.2.1").unwrap(), Version::new(0, 2, 1));
        assert!(parse_version("latest").is_err());
    }

    #[test]
    fn the_binary_comes_out_of_either_archive() {
        // tar.gz
        let mut tar_bytes = Vec::new();
        {
            let gz = flate2::write::GzEncoder::new(&mut tar_bytes, flate2::Compression::fast());
            let mut t = tar::Builder::new(gz);
            let mut h = tar::Header::new_gnu();
            h.set_size(4);
            h.set_mode(0o755);
            h.set_cksum();
            t.append_data(&mut h, "bit", &b"ELF!"[..]).unwrap();
            t.into_inner().unwrap().finish().unwrap();
        }
        assert_eq!(extract(&tar_bytes, false).unwrap(), b"ELF!");
        assert!(extract(&tar_bytes, true).is_err());
        assert!(extract(b"not an archive", false).is_err());
    }
}
