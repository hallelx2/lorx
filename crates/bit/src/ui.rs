//! Terminal output: cleaning server text before it is printed, fitting tables to the screen,
//! colour, relative times, the editor and the pager.

use std::io::{IsTerminal, Write};

use anyhow::{Context, Result, bail};
use chrono::{DateTime, Utc};

/// Server-supplied text on one line: no control characters (no terminal escapes), no newlines.
pub fn clean_line(s: &str) -> String {
    s.chars()
        .map(|c| if c == '\n' || c == '\t' { ' ' } else { c })
        .filter(|c| !c.is_control())
        .collect()
}

/// Server-supplied text over several lines: newlines and tabs kept, other control characters
/// (terminal escapes among them) dropped.
pub fn clean_text(s: &str) -> String {
    s.chars()
        .filter(|&c| c == '\n' || c == '\t' || !c.is_control())
        .collect()
}

pub fn stdout_is_terminal() -> bool {
    std::io::stdout().is_terminal()
}

/// Whether to colour standard output: `always`, `never`, or `auto` (a terminal, and no
/// `NO_COLOR`).
pub fn use_color(choice: &str) -> bool {
    match choice {
        "always" => true,
        "never" => false,
        _ => stdout_is_terminal() && std::env::var_os("NO_COLOR").is_none_or(|v| v.is_empty()),
    }
}

/// The terminal's width in columns: the terminal itself, else `COLUMNS`, else 100.
pub fn width() -> usize {
    #[cfg(unix)]
    if let Ok(ws) = rustix::termios::tcgetwinsize(std::io::stdout())
        && ws.ws_col > 0
    {
        return ws.ws_col as usize;
    }
    std::env::var("COLUMNS")
        .ok()
        .and_then(|c| c.parse().ok())
        .filter(|&c: &usize| c > 0)
        .unwrap_or(100)
}

/// How many columns `s` takes (one per character; good enough for the names and titles shown).
pub fn cols(s: &str) -> usize {
    s.chars().count()
}

/// `s` cut to `max` columns, with an ellipsis when cut.
pub fn truncate(s: &str, max: usize) -> String {
    if cols(s) <= max {
        return s.to_owned();
    }
    if max == 0 {
        return String::new();
    }
    let mut out: String = s.chars().take(max - 1).collect();
    out.push('…');
    out
}

/// `s` padded with spaces to `n` columns.
pub fn pad(s: &str, n: usize) -> String {
    let mut out = s.to_owned();
    for _ in cols(s)..n {
        out.push(' ');
    }
    out
}

/// "just now", "5m ago", "3h ago", "2d ago", then the date.
pub fn ago(t: DateTime<Utc>) -> String {
    ago_from(t, Utc::now())
}

pub fn ago_from(t: DateTime<Utc>, now: DateTime<Utc>) -> String {
    let secs = (now - t).num_seconds();
    match secs {
        ..60 => "just now".into(),
        60..3600 => format!("{}m ago", secs / 60),
        3600..86_400 => format!("{}h ago", secs / 3600),
        86_400..2_592_000 => format!("{}d ago", secs / 86_400),
        _ => t.format("%Y-%m-%d").to_string(),
    }
}

/// ANSI styles, or nothing when colour is off.
#[derive(Clone, Copy)]
pub struct Style {
    pub on: bool,
}

impl Style {
    fn wrap(&self, code: &str, s: &str) -> String {
        if self.on {
            format!("\x1b[{code}m{s}\x1b[0m")
        } else {
            s.to_owned()
        }
    }
    pub fn bold(&self, s: &str) -> String {
        self.wrap("1", s)
    }
    pub fn dim(&self, s: &str) -> String {
        self.wrap("2", s)
    }
    pub fn green(&self, s: &str) -> String {
        self.wrap("32", s)
    }
    pub fn red(&self, s: &str) -> String {
        self.wrap("31", s)
    }
    pub fn cyan(&self, s: &str) -> String {
        self.wrap("36", s)
    }
    pub fn magenta(&self, s: &str) -> String {
        self.wrap("35", s)
    }
    pub fn yellow(&self, s: &str) -> String {
        self.wrap("33", s)
    }
}

/// Runs a command line the way git runs `core.editor` and `core.pager`: through the shell, so
/// `code --wait` and `less -R` work.
fn shell(cmdline: &str, args: &[&str]) -> std::process::Command {
    if cfg!(windows) {
        let mut c = std::process::Command::new("cmd");
        c.arg("/C").arg(cmdline).args(args);
        c
    } else {
        let mut c = std::process::Command::new("sh");
        c.arg("-c")
            .arg(format!("{cmdline} \"$@\""))
            .arg(cmdline)
            .args(args);
        c
    }
}

/// git's idea of a program to use (`git var GIT_EDITOR`, `git var GIT_PAGER`): it honours
/// `GIT_EDITOR`, `core.editor`, `VISUAL`, `EDITOR` (and the pager equivalents) in git's order.
fn git_var(name: &str) -> Option<String> {
    let out = std::process::Command::new("git")
        .args(["var", name])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let v = String::from_utf8_lossy(&out.stdout).trim().to_owned();
    (!v.is_empty()).then_some(v)
}

/// Opens `path` in the editor git would use and waits for it to close.
pub fn edit_file(path: &std::path::Path) -> Result<()> {
    let editor = git_var("GIT_EDITOR")
        .context("no editor: set GIT_EDITOR, core.editor or EDITOR, or give --title and --body")?;
    let status = shell(&editor, &[&path.to_string_lossy()])
        .status()
        .with_context(|| format!("running the editor ({editor})"))?;
    if !status.success() {
        bail!("the editor ({editor}) exited with {status}; nothing was sent");
    }
    Ok(())
}

/// Shows `text`: through git's pager when standard output is a terminal, else printed.
pub fn page(text: &str) -> Result<()> {
    let pager = if stdout_is_terminal() {
        git_var("GIT_PAGER").filter(|p| p != "cat")
    } else {
        None
    };
    if let Some(pager) = pager {
        let mut cmd = shell(&pager, &[]);
        if std::env::var_os("LESS").is_none() {
            cmd.env("LESS", "FRX");
        }
        if std::env::var_os("LV").is_none() {
            cmd.env("LV", "-c");
        }
        if let Ok(mut child) = cmd.stdin(std::process::Stdio::piped()).spawn() {
            if let Some(mut stdin) = child.stdin.take() {
                // The reader quitting early (q in less) closes the pipe: not an error.
                let _ = stdin.write_all(text.as_bytes());
            }
            let _ = child.wait();
            return Ok(());
        }
    }
    let mut out = std::io::stdout().lock();
    match out.write_all(text.as_bytes()) {
        Err(e) if e.kind() == std::io::ErrorKind::BrokenPipe => Ok(()),
        other => Ok(other?),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn server_text_loses_escapes() {
        assert_eq!(clean_line("a\x1b[31mb\nc"), "a[31mb c");
        assert_eq!(clean_text("a\x1b]0;x\x07\nb\tc"), "a]0;x\nb\tc");
    }

    #[test]
    fn truncation_and_padding() {
        assert_eq!(truncate("hello world", 5), "hell…");
        assert_eq!(truncate("hi", 5), "hi");
        assert_eq!(pad("é", 3), "é  ");
    }

    #[test]
    fn relative_times() {
        let now = Utc::now();
        assert_eq!(ago_from(now, now), "just now");
        assert_eq!(ago_from(now - chrono::Duration::minutes(5), now), "5m ago");
        assert_eq!(ago_from(now - chrono::Duration::hours(3), now), "3h ago");
        assert_eq!(ago_from(now - chrono::Duration::days(2), now), "2d ago");
    }
}
