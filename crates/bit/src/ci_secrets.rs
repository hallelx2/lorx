//! The secrets `bit run` gives its jobs (HAL-2345): each one a planned job names, from this
//! process's environment, or else from `.lorx/secrets.env` in the checkout. Never from the
//! server: a laptop is not a runner, and a repository's secrets do not leave it for one.
//!
//! The file is read only when git ignores it, so it cannot be committed by accident. What a job
//! is given is masked in everything it prints, and a job with secrets is never cached, as on a
//! runner (`LocalRunner`).

use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

use anyhow::{Result, bail};
use zeroize::Zeroizing;

/// Where the fallback file lives, from the checkout's root.
pub const FILE: &str = ".lorx/secrets.env";

/// The values found for `names`, and the names found nowhere (their jobs fail, naming them).
pub struct Found {
    pub values: BTreeMap<String, Zeroizing<String>>,
    pub missing: Vec<String>,
}

/// Looks up each of `names`: the environment first, then [`FILE`]. An empty value counts as
/// unset (an `export TOKEN=` left in a shell profile is not a token). The file, whenever it
/// exists, is refused unless git ignores it: one that would be committed is a leak however its
/// values are found.
pub fn find(
    root: &Path,
    names: &BTreeSet<String>,
    env: impl Fn(&str) -> Option<String>,
) -> Result<Found> {
    let path = root.join(FILE);
    let exists = path.symlink_metadata().is_ok();
    if exists {
        refuse_unless_safe(root, &path)?;
    }
    let mut values = BTreeMap::new();
    let mut rest = Vec::new();
    for name in names {
        match env(name).filter(|v| !v.is_empty()) {
            Some(v) => {
                values.insert(name.clone(), Zeroizing::new(v));
            }
            None => rest.push(name.clone()),
        }
    }
    if !rest.is_empty() && exists {
        let text = Zeroizing::new(
            std::fs::read_to_string(&path).map_err(|e| anyhow::anyhow!("reading {FILE}: {e}"))?,
        );
        let mut file = parse(&text)?;
        rest.retain(|name| match file.remove(name).filter(|v| !v.is_empty()) {
            Some(v) => {
                values.insert(name.clone(), v);
                false
            }
            None => true,
        });
    }
    Ok(Found {
        values,
        missing: rest,
    })
}

/// Values under this many characters are not masked.
pub use lorx_actions::secrets::MIN_MASKED_CHARS as MIN_MASKED;

/// A secrets file git would commit is not read: one `git add -A` and its values are history.
/// Nor is a symlink, which could point at a file git tracks, or one under a symlinked `.lorx`.
fn refuse_unless_safe(root: &Path, path: &Path) -> Result<()> {
    let lorx = root.join(".lorx");
    if lorx
        .symlink_metadata()
        .is_ok_and(|m| m.file_type().is_symlink())
    {
        bail!(
            ".lorx is a symbolic link, so git can't say whether {FILE} is ignored: so bit won't use it. Make .lorx a directory"
        );
    }
    if path
        .symlink_metadata()
        .is_ok_and(|m| m.file_type().is_symlink())
    {
        bail!(
            "{FILE} is a symbolic link, which could point at a file git tracks: so bit won't use it. Make it a plain file"
        );
    }
    let git = |args: &[&str]| {
        std::process::Command::new("git")
            .args(args)
            .current_dir(root)
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false)
    };
    if git(&["ls-files", "--error-unmatch", "--", FILE]) {
        bail!(
            "{FILE} is tracked by git, so its secrets would be pushed: so bit won't use it. \
             Remove it from the index (git rm --cached {FILE}), add it to .gitignore, and \
             change every value in it, since its history has them"
        );
    }
    // Exit 0: ignored. A tracked file never is, which the check above has said already.
    if !git(&["check-ignore", "-q", "--", FILE]) {
        bail!(
            "{FILE} is not ignored by git, so it could be committed: so bit won't use it. \
             Add the line `{FILE}` to .gitignore"
        );
    }
    Ok(())
}

/// `NAME=value` lines, as dotenv files go. Blank lines and `#` comments are skipped, and so is
/// ` #...` after an unquoted value; `export ` before a name and quotes around a value are
/// allowed. Nothing inside quotes is unescaped, and a value is one line. A later line for the
/// same name wins. An error names the line, never its text, since that may hold a value.
fn parse(text: &str) -> Result<BTreeMap<String, Zeroizing<String>>> {
    let mut out = BTreeMap::new();
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    for (i, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let line = line.strip_prefix("export ").unwrap_or(line);
        let Some((name, value)) = line.split_once('=') else {
            bail!("{FILE}, line {}: not NAME=value", i + 1);
        };
        let name = name.trim();
        if !valid_name(name) {
            bail!(
                "{FILE}, line {}: a name is letters, digits and _, not starting with a digit",
                i + 1
            );
        }
        let value = value.trim();
        // Quoted: up to the closing quote, whatever follows (a comment). A lone quote is a value.
        let value = match value.chars().next() {
            Some(q @ ('"' | '\'')) => match value[1..].find(q) {
                Some(end) => &value[1..1 + end],
                None => value,
            },
            _ => value.split(" #").next().unwrap_or(value).trim_end(),
        };
        out.insert(name.to_owned(), Zeroizing::new(value.to_owned()));
    }
    Ok(out)
}

fn valid_name(name: &str) -> bool {
    let mut chars = name.chars();
    chars
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_file_is_name_value_lines_with_comments_export_and_quotes() {
        let got = parse(
            "\u{feff}# deploys\n\nTOKEN=old\r\nexport KEY = \"two # words\"\nSINGLE='x'\nEMPTY=\nQ=\"\nC=val # note\nD=\"quoted\" # note\nTOKEN=abc=def\n",
        )
        .unwrap();
        let got: BTreeMap<&str, &str> = got.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
        assert_eq!(
            got,
            BTreeMap::from([
                ("TOKEN", "abc=def"),
                ("KEY", "two # words"),
                ("C", "val"),
                ("D", "quoted"),
                ("SINGLE", "x"),
                ("EMPTY", ""),
                ("Q", "\""),
            ])
        );
    }

    #[test]
    fn a_bad_line_is_named_by_number_and_its_text_kept_out() {
        let e = parse("A=1\nhunter2-no-equals\n").err().unwrap().to_string();
        assert!(e.contains("line 2") && !e.contains("hunter2"), "{e}");
        let e = parse("9LIVES=x\n").err().unwrap().to_string();
        assert!(e.contains("line 1"), "{e}");
    }
}
