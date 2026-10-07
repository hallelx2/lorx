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

/// Looks up each of `names`: the environment first, then [`FILE`]. The file is opened only when
/// something is not in the environment, and refused unless git ignores it.
pub fn find(
    root: &Path,
    names: &BTreeSet<String>,
    env: impl Fn(&str) -> Option<String>,
) -> Result<Found> {
    let mut values = BTreeMap::new();
    let mut rest = Vec::new();
    for name in names {
        match env(name) {
            Some(v) => {
                values.insert(name.clone(), Zeroizing::new(v));
            }
            None => rest.push(name.clone()),
        }
    }
    let path = root.join(FILE);
    if !rest.is_empty() && path.exists() {
        refuse_unless_ignored(root)?;
        let text = Zeroizing::new(
            std::fs::read_to_string(&path).map_err(|e| anyhow::anyhow!("reading {FILE}: {e}"))?,
        );
        let mut file = parse(&text)?;
        rest.retain(|name| match file.remove(name) {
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

/// A secrets file git would commit is not read: one `git add -A` and its values are history.
fn refuse_unless_ignored(root: &Path) -> Result<()> {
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
            "{FILE} is tracked by git, so its secrets would be pushed: not reading it. \
             Remove it from the index (git rm --cached {FILE}), add it to .gitignore, and \
             change every value in it, since its history has them"
        );
    }
    // Exit 0: ignored. A tracked file never is, which the check above has said already.
    if !git(&["check-ignore", "-q", "--", FILE]) {
        bail!(
            "{FILE} is not ignored by git, so it could be committed: not reading it. \
             Add the line `{FILE}` to .gitignore"
        );
    }
    Ok(())
}

/// `NAME=value` lines. Blank lines and `#` comments are skipped; `export ` before a name and
/// quotes around a value are allowed, as in a shell. An error names the line, never its text,
/// since that may hold a value.
fn parse(text: &str) -> Result<BTreeMap<String, Zeroizing<String>>> {
    let mut out = BTreeMap::new();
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
        let value = ['"', '\'']
            .into_iter()
            .find_map(|q| {
                value
                    .strip_prefix(q)
                    .and_then(|v| v.strip_suffix(q))
                    .filter(|_| value.len() >= 2)
            })
            .unwrap_or(value);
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
            "# deploys\n\nTOKEN=abc=def\nexport KEY = \"two words\"\nSINGLE='x'\nEMPTY=\nQ=\"\n",
        )
        .unwrap();
        let got: BTreeMap<&str, &str> = got.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
        assert_eq!(
            got,
            BTreeMap::from([
                ("TOKEN", "abc=def"),
                ("KEY", "two words"),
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
