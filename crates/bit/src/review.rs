//! `bit review` (HAL-1717): the review engine on a change here, before it is pushed. Reads the
//! changed files' two versions from git (or the working tree), turns them into facts with the
//! same engine the server and the Workers run (`lorx-review`), and shows what changed that
//! other code can see, and what the detectors found.
//!
//! Facts are cached by path and content under the cache directory, so a file reviewed once is
//! not read again until it changes.

use std::{
    io::Write,
    path::{Path, PathBuf},
    process::Command,
    time::Instant,
};

use anyhow::{Context, Result, anyhow, bail};
use lorx_review::{
    FACTS_VERSION, Fact, FactDiff, FactKind, FileDiff, FileFacts, Finding, Package, Repo, Review,
    Severity,
};
use serde::Serialize;
use sha2::{Digest, Sha256};

use crate::ui::{self, Style};

pub struct ReviewOptions {
    /// Compare against this instead of HEAD.
    pub base: Option<String>,
    /// Review the staged changes only.
    pub staged: bool,
    /// Review a commit against its parent.
    pub commit: Option<String>,
    pub json: bool,
    /// Every fact change, not just what other code can see.
    pub all: bool,
    /// Exit 1 when a finding is at least this severe.
    pub fail_on: Option<String>,
    pub no_cache: bool,
    /// In a CI job: LORX_HEAD against LORX_BASE, from the runner.
    pub ci: bool,
}

/// Where the new version of each file is read from.
enum Head {
    WorkTree,
    Index,
    Rev(String),
}

/// Fact kinds shown by default: what other code, clients or the database can see.
const VISIBLE: &[FactKind] = &[
    FactKind::PublicApi,
    FactKind::Route,
    FactKind::ApiSchema,
    FactKind::ApiField,
    FactKind::Table,
    FactKind::Column,
    FactKind::Migration,
    FactKind::QueryTable,
    FactKind::Directive,
];

#[derive(Serialize)]
struct Report<'a> {
    base: Option<&'a str>,
    head: String,
    files: usize,
    /// File versions read (a modified file has two: before and after).
    versions: usize,
    /// Of those, how many came from the fact cache.
    from_cache: usize,
    ms: u128,
    #[serde(flatten)]
    review: &'a Review,
}

pub fn review(opts: ReviewOptions) -> Result<()> {
    let fail_on = match opts.fail_on.as_deref() {
        Some(s) => Some(
            Severity::parse(s)
                .ok_or_else(|| anyhow!("--fail-on takes info, low, medium, high or critical"))?,
        ),
        None => None,
    };
    crate::setup::git()?;
    let here = std::env::current_dir()?;
    let root = git_text(&here, &["rev-parse", "--show-toplevel"])
        .map(PathBuf::from)
        .ok_or_else(|| anyhow!("not in a git checkout: run this inside one"))?;
    let started = Instant::now();

    let (base, head) = match (&opts.commit, opts.staged) {
        _ if opts.ci => {
            let env = |k: &str| std::env::var(k).ok().filter(|v| !v.trim().is_empty());
            let Some(base) = env("LORX_BASE") else {
                let why = "No base commit to compare against (LORX_BASE is not set: a run \
                           started by hand, or a default branch's first push), so there is \
                           nothing to review.";
                if opts.json {
                    println!("{}", serde_json::json!({ "skipped": why }));
                } else {
                    println!("{why}");
                }
                return Ok(());
            };
            let head = env("LORX_HEAD").unwrap_or_else(|| "HEAD".into());
            let rev = |r: &str| {
                git_text(
                    &root,
                    &["rev-parse", "--verify", "-q", &format!("{r}^{{commit}}")],
                )
                .ok_or_else(|| anyhow!("no commit {r} in this checkout"))
            };
            (Some(rev(&base)?), Head::Rev(rev(&head)?))
        }
        (Some(c), _) => {
            let sha = git_text(
                &root,
                &["rev-parse", "--verify", &format!("{c}^{{commit}}")],
            )
            .ok_or_else(|| anyhow!("no commit {c}"))?;
            let parent = git_text(&root, &["rev-parse", "--verify", "-q", &format!("{sha}^")]);
            (parent, Head::Rev(sha))
        }
        (None, staged) => {
            let base = opts.base.clone().unwrap_or_else(|| "HEAD".into());
            let resolved = git_text(
                &root,
                &["rev-parse", "--verify", "-q", &format!("{base}^{{commit}}")],
            );
            if resolved.is_none() && opts.base.is_some() {
                bail!("no commit {base}");
            }
            (resolved, if staged { Head::Index } else { Head::WorkTree })
        }
    };

    let paths: Vec<String> = changed_paths(&root, base.as_deref(), &head)?
        .into_iter()
        .filter(|p| lorx_review::lang::pack_for(p).is_some())
        .collect();
    let cache = (!opts.no_cache).then(cache_dir).flatten();
    let mut from_cache = 0;
    let mut versions = 0;
    let mut pairs: Vec<(Option<FileFacts>, Option<FileFacts>)> = Vec::new();
    for path in &paths {
        let before = match &base {
            Some(b) => git_bytes(&root, &["show", &format!("{b}:{path}")]),
            None => None,
        };
        let after = read_head(&root, &head, path)?;
        let mut read = |bytes: Option<Vec<u8>>| {
            bytes.map(|b| {
                let (f, hit) = facts(cache.as_deref(), path, &b);
                versions += 1;
                from_cache += usize::from(hit);
                f
            })
        };
        let pair = (read(before), read(after));
        pairs.push(pair);
    }
    let diff = FactDiff::new(pairs.iter().map(|(b, a)| (b.as_ref(), a.as_ref())));
    let heads: Vec<FileFacts> = pairs.iter().filter_map(|(_, a)| a.clone()).collect();
    let packages = packages(&root, &head, &paths);
    let result = lorx_review::review_in(
        diff,
        Repo {
            heads: &heads,
            packages: &packages,
        },
        lorx_review::detectors(),
    );
    let ms = started.elapsed().as_millis();

    let head_name = match &head {
        Head::WorkTree => "working tree".to_string(),
        Head::Index => "staged changes".to_string(),
        Head::Rev(r) => short(r),
    };
    if opts.json {
        let report = Report {
            base: base.as_deref(),
            head: head_name,
            files: paths.len(),
            versions,
            from_cache,
            ms,
            review: &result,
        };
        println!("{}", serde_json::to_string_pretty(&report)?);
    } else {
        let style = Style {
            on: ui::use_color("auto"),
        };
        let against = match (&base, &head) {
            (Some(b), _) => short(b),
            (None, Head::Rev(_)) => "nothing (root commit)".into(),
            (None, _) => "nothing (no commits yet)".into(),
        };
        let mut out = String::new();
        out.push_str(&format!(
            "{} {head_name} against {against}: {} file{}, {versions} version{} read ({from_cache} from cache) in {ms} ms\n",
            style.bold("Reviewed"),
            paths.len(),
            if paths.len() == 1 { "" } else { "s" },
            if versions == 1 { "" } else { "s" },
        ));
        print_findings(&mut out, &result.findings, style);
        print_changes(&mut out, &result.diff, opts.all, style);
        print!("{out}");
        std::io::stdout().flush().ok();
    }

    if let Some(min) = fail_on
        && result.findings.iter().any(|f| f.severity >= min)
    {
        return Err(crate::Exit(1).into());
    }
    Ok(())
}

fn print_findings(out: &mut String, findings: &[Finding], style: Style) {
    if findings.is_empty() {
        out.push_str(&format!("{}\n", style.green("No findings.")));
        return;
    }
    out.push_str(&format!(
        "\n{} finding{}\n",
        findings.len(),
        if findings.len() == 1 { "" } else { "s" }
    ));
    for f in findings {
        let sev = f.severity.as_str().to_ascii_uppercase();
        let sev = match f.severity {
            Severity::Critical | Severity::High => style.red(&sev),
            Severity::Medium => style.yellow(&sev),
            _ => style.dim(&sev),
        };
        let at = if f.at.line > 0 {
            format!("{}:{}", f.at.path, f.at.line)
        } else {
            f.at.path.clone()
        };
        out.push_str(&format!(
            "  {sev} {} {} {}\n      {}\n",
            style.cyan(f.category.as_str()),
            at,
            style.dim(&format!("[{}]", f.rule)),
            f.message
        ));
    }
}

fn print_changes(out: &mut String, diff: &FactDiff, all: bool, style: Style) {
    let shown = |k: FactKind| all || VISIBLE.contains(&k);
    let mut hidden = 0;
    let mut any = false;
    for file in &diff.files {
        let mut lines: Vec<String> = Vec::new();
        if let Some(why) = &file.unreadable {
            lines.push(format!("    {}", style.yellow(&format!("not read: {why}"))));
        }
        for c in &file.changed {
            if !shown(c.kind) {
                hidden += 1;
                continue;
            }
            lines.push(format!(
                "    {} {} {}",
                style.yellow("~"),
                label(c.kind),
                c.key
            ));
            lines.push(format!("        {}", style.red(&format!("- {}", c.before))));
            lines.push(format!(
                "        {}",
                style.green(&format!("+ {}", c.after))
            ));
        }
        let mut one = |mark: String, f: &Fact, note: &str| {
            if !shown(f.kind) {
                hidden += 1;
                return;
            }
            let value = if f.value.is_empty() || f.value.len() > 100 {
                String::new()
            } else {
                format!("  {}", style.dim(&f.value))
            };
            lines.push(format!(
                "    {mark} {} {}{value}{note}",
                label(f.kind),
                f.key
            ));
        };
        for f in &file.added {
            one(style.green("+"), f, "");
        }
        for f in &file.removed {
            one(style.red("-"), f, "");
        }
        let unsure = style.dim("  (file has syntax errors; may still be there)");
        for f in &file.possibly_removed {
            one(style.red("-?"), f, &unsure);
        }
        for f in &file.possibly_added {
            one(style.green("+?"), f, &unsure);
        }
        if !lines.is_empty() {
            any = true;
            out.push_str(&format!("\n{}{}\n", style.bold(&file.path), status(file)));
            for l in lines {
                out.push_str(&l);
                out.push('\n');
            }
        }
    }
    if !any {
        out.push_str(&format!(
            "{}\n",
            style.dim("Nothing other code can see changed.")
        ));
    }
    if hidden > 0 {
        out.push_str(&format!(
            "{}\n",
            style.dim(&format!(
                "{hidden} internal change{} (signatures, calls, complexity) not shown: --all shows them",
                if hidden == 1 { "" } else { "s" }
            ))
        ));
    }
}

fn status(file: &FileDiff) -> &'static str {
    match file.status {
        lorx_review::FileStatus::Added => " (new)",
        lorx_review::FileStatus::Deleted => " (deleted)",
        lorx_review::FileStatus::Modified => "",
    }
}

fn label(kind: FactKind) -> &'static str {
    match kind {
        FactKind::Symbol => "symbol",
        FactKind::PublicApi => "public api",
        FactKind::Import => "import",
        FactKind::Call => "call",
        FactKind::Complexity => "complexity",
        FactKind::Query => "query",
        FactKind::QueryTable => "table use",
        FactKind::Table => "table",
        FactKind::Column => "column",
        FactKind::Migration => "migration",
        FactKind::Route => "route",
        FactKind::ApiSchema => "api schema",
        FactKind::ApiField => "api field",
        FactKind::Directive => "directive",
        FactKind::Sink => "sensitive data to",
        FactKind::Secret => "secret in code",
        FactKind::DynamicSql => "formatted sql",
        FactKind::DynamicShell => "formatted shell",
        FactKind::LoopCall => "call in loop",
        FactKind::NestedLoop => "nested loop",
    }
}

/// Facts for one version of a file, from the cache when this path and content were read
/// before: (facts, from cache).
fn facts(cache: Option<&Path>, path: &str, bytes: &[u8]) -> (FileFacts, bool) {
    let file = cache.map(|dir| {
        let mut h = Sha256::new();
        h.update(path.as_bytes());
        h.update([0]);
        h.update(lorx_review::blob_id(bytes).as_bytes());
        dir.join(format!("{}.json", hex::encode(h.finalize())))
    });
    if let Some(f) = &file
        && let Ok(text) = std::fs::read_to_string(f)
        && let Ok(cached) = serde_json::from_str::<FileFacts>(&text)
        && cached.version == FACTS_VERSION
    {
        return (cached, true);
    }
    let fresh = lorx_review::facts(path, bytes);
    if let Some(f) = file
        && let Ok(text) = serde_json::to_string(&fresh)
    {
        // Written aside and renamed, so a concurrent review never reads half a file.
        let tmp = f.with_extension(format!("tmp{}", std::process::id()));
        if std::fs::write(&tmp, text).is_ok() {
            let _ = std::fs::rename(&tmp, &f);
        }
    }
    (fresh, false)
}

/// `<cache>/lorx/facts/v<FACTS_VERSION>`, created if needed.
fn cache_dir() -> Option<PathBuf> {
    let dir = dirs::cache_dir()?
        .join("lorx")
        .join("facts")
        .join(format!("v{FACTS_VERSION}"));
    std::fs::create_dir_all(&dir).ok()?;
    Some(dir)
}

/// The paths that differ between `base` and `head` (every path in `head` when there is no
/// base). Renames are a deletion and an addition, so both versions are seen.
fn changed_paths(root: &Path, base: Option<&str>, head: &Head) -> Result<Vec<String>> {
    let nul = |s: Vec<u8>| -> Vec<String> {
        String::from_utf8_lossy(&s)
            .split('\0')
            .filter(|p| !p.is_empty())
            .map(str::to_string)
            .collect()
    };
    let run = |args: &[&str]| -> Result<Vec<String>> {
        git_bytes(root, args)
            .map(nul)
            .with_context(|| format!("git {}", args.join(" ")))
    };
    let mut paths = match (base, head) {
        (Some(b), Head::WorkTree) => run(&["diff", "--name-only", "--no-renames", "-z", b])?,
        (Some(b), Head::Index) => {
            run(&["diff", "--cached", "--name-only", "--no-renames", "-z", b])?
        }
        (Some(b), Head::Rev(r)) => run(&["diff", "--name-only", "--no-renames", "-z", b, r])?,
        (None, Head::Rev(r)) => run(&["ls-tree", "-r", "--name-only", "-z", r])?,
        (None, _) => run(&["ls-files", "-z"])?,
    };
    if matches!(head, Head::WorkTree) {
        paths.extend(run(&["ls-files", "--others", "--exclude-standard", "-z"])?);
    }
    paths.sort();
    paths.dedup();
    Ok(paths)
}

/// The new version of a file, `None` when it does not exist there.
fn read_head(root: &Path, head: &Head, path: &str) -> Result<Option<Vec<u8>>> {
    Ok(match head {
        // Only a missing file is a deletion; any other read error must not make every fact in
        // the file look removed.
        Head::WorkTree => match std::fs::read(root.join(path)) {
            Ok(b) => Some(b),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(e) => bail!("reading {path}: {e}"),
        },
        Head::Index => git_bytes(root, &["show", &format!(":{path}")]),
        Head::Rev(r) => git_bytes(root, &["show", &format!("{r}:{path}")]),
    })
}

/// The packages the changed files belong to: for each, the nearest `Cargo.toml` with a
/// `[package]`, or `package.json`, above it, and whether it is marked never published
/// (`publish = false`, `publish.workspace = true` under a workspace that says so, or
/// `"private": true`).
fn packages(root: &Path, head: &Head, paths: &[String]) -> Vec<Package> {
    let read = |p: &str| {
        read_head(root, head, p)
            .ok()
            .flatten()
            .map(|b| String::from_utf8_lossy(&b).into_owned())
    };
    let workspace_internal =
        read("Cargo.toml").is_some_and(|t| cargo_publish_false(&t, "[workspace.package]"));
    let mut found: Vec<Package> = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    for path in paths {
        let mut dir = Path::new(path).parent();
        while let Some(d) = dir {
            let at = d.to_string_lossy().replace('\\', "/");
            if !seen.insert(at.clone()) {
                break;
            }
            let join = |f: &str| {
                if at.is_empty() {
                    f.to_string()
                } else {
                    format!("{at}/{f}")
                }
            };
            if let Some(toml) = read(&join("Cargo.toml"))
                && toml.contains("[package]")
            {
                let internal = cargo_publish_false(&toml, "[package]")
                    || (toml.contains("publish.workspace = true") && workspace_internal);
                found.push(Package {
                    root: at,
                    name: toml_name(&toml).unwrap_or_default(),
                    internal,
                });
                break;
            }
            if let Some(json) = read(&join("package.json"))
                && let Ok(v) = serde_json::from_str::<serde_json::Value>(&json)
            {
                found.push(Package {
                    root: at,
                    name: v["name"].as_str().unwrap_or_default().to_string(),
                    internal: v["private"].as_bool() == Some(true),
                });
                break;
            }
            dir = d.parent();
        }
    }
    found
}

/// Whether a Cargo.toml section says `publish = false` (or an empty registry list).
fn cargo_publish_false(toml: &str, section: &str) -> bool {
    let mut inside = false;
    for line in toml.lines().map(str::trim) {
        if line.starts_with('[') {
            inside = line == section;
            continue;
        }
        if inside
            && let Some(v) = line.strip_prefix("publish")
            && let Some(v) = v.trim_start().strip_prefix('=')
        {
            let v = v.trim();
            return v == "false" || v.replace(' ', "") == "[]";
        }
    }
    false
}

fn toml_name(toml: &str) -> Option<String> {
    let mut inside = false;
    for line in toml.lines().map(str::trim) {
        if line.starts_with('[') {
            inside = line == "[package]";
            continue;
        }
        if inside && let Some(v) = line.strip_prefix("name") {
            let v = v.trim_start().strip_prefix('=')?.trim();
            return Some(v.trim_matches('"').to_string());
        }
    }
    None
}

fn git_bytes(root: &Path, args: &[&str]) -> Option<Vec<u8>> {
    let out = Command::new("git")
        .args(args)
        .current_dir(root)
        .output()
        .ok()?;
    out.status.success().then_some(out.stdout)
}

fn git_text(root: &Path, args: &[&str]) -> Option<String> {
    git_bytes(root, args).map(|b| String::from_utf8_lossy(&b).trim().to_string())
}

fn short(rev: &str) -> String {
    if rev.len() == 40 || rev.len() == 64 {
        rev[..7].to_string()
    } else {
        rev.to_string()
    }
}
