//! `bit cr`: change requests from the command line, over the Lorx API (docs/API.md, "Step 3").
//!
//! Every command finds its repository with `target::resolve` and signs its calls with the
//! credential `bit auth login` stored (refreshed if about to expire). Reads work signed out on
//! public repositories. Server errors are shown with their code, and the codes a person can act
//! on are explained in plain words.

use std::io::Read;

use anyhow::{Context, Result, anyhow, bail};
use chrono::{DateTime, Utc};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::{
    api::{Api, ApiError},
    auth,
    target::{self, Target, git_ok, git_out, git_show},
    ui::{self, Style, clean_line, clean_text},
};

// ---------------------------------------------------------------------------------------------
// The API's shapes (crates/lorx-server/openapi.json: CrSummary, CrDetail and friends).

#[derive(Debug, Deserialize)]
struct Side {
    #[serde(rename = "ref")]
    name: String,
    sha: String,
    #[serde(default)]
    deleted: bool,
}

#[derive(Debug, Deserialize)]
struct Summary {
    number: u64,
    title: String,
    state: String,
    base: Side,
    head: Side,
    author: Option<String>,
    /// Imported from another forge: who opened it there (`author` is then null).
    #[serde(default)]
    imported: Option<Imported>,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
    merged_at: Option<DateTime<Utc>>,
    closed_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Deserialize)]
struct Imported {
    provider: String,
    login: String,
    #[serde(default)]
    from: Option<String>,
}

impl Summary {
    /// Who opened it: the account here, or `login (GitHub)` for one imported from GitHub.
    fn who(&self) -> Option<String> {
        self.author.clone().or_else(|| {
            self.imported.as_ref().map(|i| {
                let forge = match i.provider.as_str() {
                    "github" => "GitHub",
                    other => other,
                };
                format!("{} ({forge})", i.login)
            })
        })
    }
}

#[derive(Debug, Deserialize)]
struct Mergeable {
    state: String,
    #[serde(default)]
    conflicts: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct Revision {
    number: i64,
    head_sha: String,
    base_sha: String,
    forced: bool,
    created_at: DateTime<Utc>,
    pushed_by: Option<String>,
}

#[derive(Debug, Deserialize)]
struct Entry {
    kind: String,
    actor: Option<String>,
    at: DateTime<Utc>,
    #[serde(default)]
    data: Value,
}

#[derive(Debug, Deserialize)]
struct AutoMerge {
    method: String,
    delete_branch: bool,
    enabled_at: DateTime<Utc>,
    enabled_by: Option<String>,
}

#[derive(Debug, Deserialize)]
struct Detail {
    #[serde(flatten)]
    s: Summary,
    #[serde(default)]
    body: String,
    merge_sha: Option<String>,
    merged_by: Option<String>,
    mergeable: Option<Mergeable>,
    #[serde(default)]
    revisions: Vec<Revision>,
    #[serde(default)]
    timeline: Vec<Entry>,
    auto_merge: Option<AutoMerge>,
}

fn parse<T: serde::de::DeserializeOwned>(v: Value) -> Result<T> {
    serde_json::from_value(v).context("the server's answer was not what bit expected")
}

fn short(sha: &str) -> &str {
    &sha[..sha.len().min(7)]
}

// ---------------------------------------------------------------------------------------------
// Errors in plain words.

/// What a 409 (or 422) code means for the person who asked, and what to do next.
pub fn explain(code: &str) -> Option<&'static str> {
    Some(match code {
        "conflicts" => {
            "The change conflicts with its base branch. Resolve the conflicts on the head branch (merge the base into it and push), then merge again."
        }
        "draft" => "It is a draft. Mark it ready first: bit cr ready <number>.",
        "change_request_closed" => "It is already closed or merged.",
        "change_request_state" => "It is not in a state that allows this.",
        "change_request_exists" => {
            "A change request is already open for these branches (its number is in the message)."
        }
        "already_merged" => {
            "Its head branch reached the base while it was closed, so there is nothing to reopen."
        }
        "moved" => {
            "The head or base branch moved since this was worked out. Look again (bit cr view <number>) and retry."
        }
        "nothing_to_merge" => "The base already holds the head: there is nothing to merge.",
        "unrelated" | "unrelated_histories" => {
            "The head and base branches share no history, so they cannot be merged."
        }
        "rebase_conflicts" => {
            "A commit does not replay cleanly onto the base. Merge with --merge or --squash instead, or rebase locally and push."
        }
        "rebase_merge_commits" => {
            "The head holds a merge commit, which a rebase cannot replay. Merge with --merge or --squash instead."
        }
        "refused" => "A branch rule refused the change.",
        "branch_missing" => "The head or base branch no longer exists.",
        "not_merged" => "Only a merged change request can be reverted.",
        "revert_unknown" => {
            "Lorx does not know exactly what that merge brought in (it predates Lorx recording it, and was not a merge commit), so it will not guess at a revert. Revert it locally."
        }
        "revert_conflicts" => {
            "Later changes to the same lines conflict with taking it back. Revert it locally and resolve the conflicts."
        }
        "nothing_to_revert" => "The base no longer holds this change: there is nothing to revert.",
        _ => return None,
    })
}

/// `e` with what was being done in front, and the server's code explained.
fn failed(e: anyhow::Error, what: &str) -> anyhow::Error {
    match e.downcast::<ApiError>() {
        Ok(mut api) => {
            if let Some(why) = explain(&api.code) {
                api.hint = Some(match api.hint.take() {
                    Some(h) => format!("{why}\n  {h}"),
                    None => why.to_owned(),
                });
            }
            anyhow!("{what}: {api}")
        }
        Err(e) => e.context(what.to_owned()),
    }
}

fn api_code(e: &anyhow::Error) -> Option<&str> {
    e.downcast_ref::<ApiError>().map(|a| a.code.as_str())
}

// ---------------------------------------------------------------------------------------------
// Shared.

/// Where a command acts: the repository, and a client for its host.
pub struct Ctx {
    pub target: Target,
    api: Api,
}

impl Ctx {
    pub fn new(repo: Option<&lorx_core::RepoSlug>, host: Option<&str>) -> Result<Self> {
        let target = target::resolve(repo, host)?;
        let token = auth::fresh_credential(&target.host)?.map(|c| c.secret().to_owned());
        let api = Api::new(&target.host, token)?;
        Ok(Self { target, api })
    }

    fn cr_path(&self, n: u64) -> String {
        format!("{}/crs/{n}", self.target.api())
    }

    fn detail(&self, n: u64) -> Result<Detail> {
        let v = self
            .api
            .get(&self.cr_path(n), &[])
            .map_err(|e| failed(e, &format!("could not read #{n} in {}", self.target.slug())))?;
        parse(v)
    }

    fn remote(&self) -> Result<&str> {
        self.target.remote.as_deref().with_context(|| {
            format!(
                "this checkout has no remote for {} on {}: add one (git remote add origin {}/{}.git) or run this in a clone",
                self.target.slug(),
                self.target.host,
                self.target.host,
                self.target.slug()
            )
        })
    }
}

fn state_word(style: Style, state: &str) -> String {
    colored_state(style, state, &clean_line(state))
}

/// `text` in the colour of `state`.
fn colored_state(style: Style, state: &str, text: &str) -> String {
    match state {
        "open" => style.green(text),
        "draft" => style.dim(text),
        "merged" => style.magenta(text),
        "closed" => style.red(text),
        _ => text.to_owned(),
    }
}

fn read_body_file(path: &str) -> Result<String> {
    if path == "-" {
        let mut s = String::new();
        std::io::stdin()
            .read_to_string(&mut s)
            .context("reading the body from stdin")?;
        return Ok(s);
    }
    std::fs::read_to_string(path).with_context(|| format!("reading {path}"))
}

// ---------------------------------------------------------------------------------------------
// create

pub struct CreateOptions {
    pub base: Option<String>,
    pub title: Option<String>,
    pub body: Option<String>,
    pub body_file: Option<String>,
    pub draft: bool,
}

/// A commit on the branch: its subject and the rest of its message.
struct Commit {
    sha: String,
    subject: String,
    body: String,
}

fn commits_between(base: &str, head: &str) -> Result<Vec<Commit>> {
    let out = git_out(&[
        "log",
        "--reverse",
        "--format=%H%x1f%s%x1f%b%x1e",
        &format!("{base}..{head}"),
    ])?;
    Ok(out
        .split('\x1e')
        .filter_map(|rec| {
            let rec = rec.trim_start_matches('\n');
            let mut parts = rec.splitn(3, '\x1f');
            let sha = parts.next()?.trim().to_owned();
            if sha.is_empty() {
                return None;
            }
            Some(Commit {
                sha,
                subject: parts.next().unwrap_or_default().to_owned(),
                body: parts.next().unwrap_or_default().trim().to_owned(),
            })
        })
        .collect())
}

/// Where the editor template's instructions start (git's own, from `commit --cleanup=scissors`).
const SCISSORS: &str = "# ------------------------ >8 ------------------------";

/// Title and body from the editor, starting from `title` and `body`.
fn title_and_body_in_editor(
    title: &str,
    body: &str,
    branch: &str,
    base: &str,
    commits: &[Commit],
) -> Result<(String, String)> {
    let git_dir = git_out(&["rev-parse", "--absolute-git-dir"])?;
    let path = std::path::Path::new(&git_dir).join("LORX_CR_EDITMSG");
    // Everything below the scissors line is left out, and nothing above it: a description may
    // well have Markdown headings, which start with '#'.
    let mut text = format!("{title}\n\n{body}\n\n{SCISSORS}\n");
    text.push_str("# Do not change or remove the line above: everything below it is left out.\n");
    text.push_str("# Write the change request's title on the first line, then a blank line and\n");
    text.push_str("# its description. An empty title cancels.\n#\n");
    text.push_str(&format!(
        "# {branch} into {base}, {} commits:\n",
        commits.len()
    ));
    for c in commits {
        text.push_str(&format!("#   {} {}\n", short(&c.sha), c.subject));
    }
    std::fs::write(&path, text).with_context(|| format!("writing {}", path.display()))?;
    ui::edit_file(&path)?;
    let written = std::fs::read_to_string(&path)?;
    let _ = std::fs::remove_file(&path);
    let kept: Vec<&str> = written
        .lines()
        .take_while(|l| l.trim_end() != SCISSORS)
        .collect::<Vec<_>>();
    let mut lines = kept.iter().skip_while(|l| l.trim().is_empty());
    let title = lines
        .next()
        .map(|l| l.trim().to_owned())
        .unwrap_or_default();
    if title.is_empty() {
        bail!("the title was empty, so no change request was opened");
    }
    let body = lines
        .copied()
        .collect::<Vec<_>>()
        .join("\n")
        .trim()
        .to_owned();
    Ok((title, body))
}

/// Pushes `branch` to `remote` when the remote's copy is missing or behind. Refuses when the
/// remote has commits this checkout does not.
fn push_if_needed(remote: &str, branch: &str) -> Result<()> {
    let head = git_out(&["rev-parse", "HEAD"])?;
    let listed = git_out(&["ls-remote", remote, &format!("refs/heads/{branch}")])
        .with_context(|| format!("asking {remote} where {branch} is"))?;
    let tip = listed.split_whitespace().next().map(str::to_owned);
    match tip {
        Some(t) if t == head => {
            if !git_ok(&[
                "rev-parse",
                "--verify",
                "--quiet",
                &format!("{branch}@{{upstream}}"),
            ]) {
                let _ = git_ok(&[
                    "fetch",
                    "-q",
                    remote,
                    &format!("+refs/heads/{branch}:refs/remotes/{remote}/{branch}"),
                ]);
                let _ = git_ok(&[
                    "branch",
                    "-q",
                    &format!("--set-upstream-to={remote}/{branch}"),
                    branch,
                ]);
            }
            return Ok(());
        }
        Some(t) if !git_ok(&["merge-base", "--is-ancestor", &t, "HEAD"]) => bail!(
            "{remote}/{branch} has commits this checkout does not ({}): pull them first (git pull), then run bit cr create again",
            short(&t)
        ),
        Some(_) => eprintln!(
            "{remote}/{branch} is behind your branch: pushing it (git push -u {remote} {branch})"
        ),
        None => {
            eprintln!("{branch} is not on {remote} yet: pushing it (git push -u {remote} {branch})")
        }
    }
    git_show(&["push", "-u", remote, branch])
}

pub fn create(ctx: &Ctx, opts: CreateOptions) -> Result<()> {
    let remote = ctx.remote()?.to_owned();
    let branch = target::current_branch()
        .context("HEAD is detached: switch to the branch with your change (git switch <branch>)")?;
    let base = match opts.base {
        Some(b) => b,
        None => {
            let r = ctx
                .api
                .get(&ctx.target.api(), &[])
                .map_err(|e| failed(e, &format!("could not read {}", ctx.target.slug())))?;
            r["default_branch"]
                .as_str()
                .context("the repository has no default branch")?
                .to_owned()
        }
    };
    if branch == base {
        bail!(
            "you are on {base}, the branch the change would merge into: switch to the branch with your change, or name another base with --base"
        );
    }
    git_out(&[
        "fetch",
        "-q",
        &remote,
        &format!("+refs/heads/{base}:refs/remotes/{remote}/{base}"),
    ])
    .with_context(|| format!("fetching {base} from {remote}"))?;
    let commits = commits_between(&format!("refs/remotes/{remote}/{base}"), "HEAD")?;
    if commits.is_empty() {
        bail!("{branch} has no commits that {base} does not: commit your change first");
    }
    let body_given = match (&opts.body, &opts.body_file) {
        (Some(b), _) => Some(b.clone()),
        (None, Some(f)) => Some(read_body_file(f)?),
        (None, None) => None,
    };
    let single = (commits.len() == 1).then(|| &commits[0]);
    let (title, body) = match (opts.title, single) {
        (Some(t), _) => {
            let body =
                body_given.unwrap_or_else(|| single.map(|c| c.body.clone()).unwrap_or_default());
            (t, body)
        }
        (None, Some(c)) => (
            c.subject.clone(),
            body_given.unwrap_or_else(|| c.body.clone()),
        ),
        // The description came from stdin, so the editor would get no terminal to read from.
        (None, None) if opts.body_file.as_deref() == Some("-") => bail!(
            "{branch} has {} commits, so bit cannot take the title from one: with -F -, pass --title too",
            commits.len()
        ),
        (None, None) => title_and_body_in_editor(
            "",
            body_given.as_deref().unwrap_or_default(),
            &branch,
            &base,
            &commits,
        )?,
    };
    push_if_needed(&remote, &branch)?;
    let res = ctx
        .api
        .post(
            &format!("{}/crs", ctx.target.api()),
            json!({ "head": branch, "base": base, "title": title, "body": body, "draft": opts.draft }),
        )
        .map_err(|e| failed(e, &format!("could not open a change request for {branch} into {base}")))?;
    let cr: Detail = parse(res)?;
    let kind = if cr.s.state == "draft" {
        "draft change request"
    } else {
        "change request"
    };
    println!(
        "Opened {kind} #{} in {}: {}",
        cr.s.number,
        ctx.target.slug(),
        clean_line(&cr.s.title)
    );
    println!(
        "  {} → {}",
        clean_line(&cr.s.head.name),
        clean_line(&cr.s.base.name)
    );
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// list

pub struct ListOptions {
    pub state: String,
    pub author: Option<String>,
    pub limit: usize,
    pub json: bool,
}

pub fn list(ctx: &Ctx, opts: ListOptions) -> Result<()> {
    let mut items: Vec<Value> = Vec::new();
    let mut cursor: Option<String> = None;
    let mut totals = Value::Null;
    while items.len() < opts.limit {
        let mut q = vec![
            ("state", opts.state.clone()),
            ("limit", (opts.limit - items.len()).min(100).to_string()),
        ];
        if let Some(a) = &opts.author {
            q.push(("author", a.clone()));
        }
        if let Some(c) = &cursor {
            q.push(("cursor", c.clone()));
        }
        let page = ctx
            .api
            .get(&format!("{}/crs", ctx.target.api()), &q)
            .map_err(|e| {
                failed(
                    e,
                    &format!("could not list change requests in {}", ctx.target.slug()),
                )
            })?;
        totals = page["totals"].clone();
        let got = page["items"].as_array().cloned().unwrap_or_default();
        let empty = got.is_empty();
        items.extend(got);
        cursor = page["next_cursor"].as_str().map(str::to_owned);
        if cursor.is_none() || empty {
            break;
        }
    }
    items.truncate(opts.limit);
    if opts.json {
        println!("{}", serde_json::to_string_pretty(&items)?);
        return Ok(());
    }
    let crs: Vec<Summary> = items.into_iter().map(parse).collect::<Result<_>>()?;
    let tty = ui::stdout_is_terminal();
    if crs.is_empty() {
        let which = if opts.state == "all" {
            String::new()
        } else {
            format!("{} ", opts.state)
        };
        eprintln!("No {which}change requests in {}", ctx.target.slug());
        return Ok(());
    }
    if !tty {
        // For scripts: one tab-separated line each, nothing cut.
        for c in &crs {
            println!(
                "{}\t{}\t{}\t{}\t{}\t{}\t{}",
                c.number,
                clean_line(&c.title),
                clean_line(&c.head.name),
                clean_line(&c.base.name),
                clean_line(c.who().as_deref().unwrap_or("")),
                c.state,
                c.updated_at.to_rfc3339()
            );
        }
        return Ok(());
    }
    let style = Style {
        on: ui::use_color("auto"),
    };
    let count = |k: &str| totals[k].as_u64().unwrap_or(0);
    eprintln!(
        "{}: {} open, {} merged, {} closed{}",
        ctx.target.slug(),
        count("open"),
        count("merged"),
        count("closed"),
        if opts.author.is_some() {
            " (by that author)"
        } else {
            ""
        }
    );
    let rows: Vec<[String; 6]> = crs
        .iter()
        .map(|c| {
            [
                format!("#{}", c.number),
                clean_line(&c.title),
                format!(
                    "{} → {}",
                    clean_line(&c.head.name),
                    clean_line(&c.base.name)
                ),
                clean_line(c.who().as_deref().unwrap_or("(deleted)")),
                c.state.clone(),
                ui::ago(c.updated_at),
            ]
        })
        .collect();
    let widest = |i: usize, cap: usize| {
        rows.iter()
            .map(|r| ui::cols(&r[i]))
            .max()
            .unwrap_or(0)
            .min(cap)
    };
    let (w_num, w_branch, w_author, w_state, w_when) = (
        widest(0, 8),
        widest(2, 40),
        widest(3, 16),
        widest(4, 6),
        widest(5, 10),
    );
    let width = ui::width();
    let fixed = w_num + w_branch + w_author + w_state + w_when + 10;
    // The title takes what is left; on a narrow screen the branches give way first.
    let (w_title, w_branch) = if width >= fixed + 20 {
        (width - fixed, w_branch)
    } else {
        let without = fixed - w_branch - 2;
        (width.saturating_sub(without).max(10), 0)
    };
    for r in &rows {
        let mut line = format!(
            "{}  {}",
            style.bold(&ui::pad(&r[0], w_num)),
            ui::pad(&ui::truncate(&r[1], w_title), w_title)
        );
        if w_branch > 0 {
            line.push_str(&format!(
                "  {}",
                style.cyan(&ui::pad(&ui::truncate(&r[2], w_branch), w_branch))
            ));
        }
        line.push_str(&format!(
            "  {}  {}  {}",
            ui::pad(&ui::truncate(&r[3], w_author), w_author),
            colored_state(style, &r[4], &ui::pad(&r[4], w_state)),
            style.dim(&r[5])
        ));
        println!("{}", line.trim_end());
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// view

fn describe(e: &Entry) -> String {
    let d = &e.data;
    let s = |k: &str| clean_line(d[k].as_str().unwrap_or(""));
    match e.kind.as_str() {
        "opened" => "opened it".into(),
        "revision" => {
            let forced = if d["forced"].as_bool() == Some(true) {
                " (force-pushed)"
            } else {
                ""
            };
            format!(
                "pushed revision {} at {}{forced}",
                d["revision"].as_i64().unwrap_or(0),
                short(d["head"].as_str().unwrap_or(""))
            )
        }
        "retitled" => format!("retitled it from \"{}\" to \"{}\"", s("from"), s("to")),
        "edited" => "edited the description".into(),
        "ready" => "marked it ready for review".into(),
        "draft" => "turned it back into a draft".into(),
        "base_changed" => format!("changed the base from {} to {}", s("from"), s("to")),
        "closed" => match d["reason"].as_str() {
            Some(r) if !r.is_empty() => format!("closed it: {}", clean_line(r)),
            _ => "closed it".into(),
        },
        "reopened" => "reopened it".into(),
        "merged" => format!("merged it as {}", short(d["sha"].as_str().unwrap_or(""))),
        "head_deleted" => "deleted the head branch".into(),
        "head_restored" => "restored the head branch".into(),
        "revert_opened" => format!(
            "opened #{} to revert it (branch {})",
            d["number"].as_i64().unwrap_or(0),
            s("branch")
        ),
        "auto_merge_enabled" => format!(
            "armed auto-merge ({}{})",
            s("method"),
            if d["delete_branch"].as_bool() == Some(true) {
                ", delete branch"
            } else {
                ""
            }
        ),
        "auto_merge_disabled" => match d["reason"].as_str() {
            Some(r) if !r.is_empty() => format!("disarmed auto-merge: {}", clean_line(r)),
            _ => "disarmed auto-merge".into(),
        },
        other => clean_line(other).replace('_', " "),
    }
}

pub fn view(ctx: &Ctx, n: u64, json_out: bool) -> Result<()> {
    let mut cr = ctx.detail(n)?;
    // Mergeability is worked out in the background; reading schedules it. Wait a moment.
    for _ in 0..10 {
        if cr.mergeable.as_ref().is_none_or(|m| m.state != "unknown") {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(300));
        cr = ctx.detail(n)?;
    }
    if json_out {
        let v = ctx
            .api
            .get(&ctx.cr_path(n), &[])
            .map_err(|e| failed(e, &format!("could not read #{n}")))?;
        println!("{}", serde_json::to_string_pretty(&v)?);
        return Ok(());
    }
    let style = Style {
        on: ui::use_color("auto"),
    };
    let s = &cr.s;
    let mut out = String::new();
    out.push_str(&format!(
        "{} {}\n",
        style.bold(&clean_line(&s.title)),
        style.dim(&format!("#{}", s.number))
    ));
    out.push_str(&format!(
        "{} · {} wants to merge {} into {} · opened {} · updated {}\n",
        state_word(style, &s.state),
        clean_line(s.who().as_deref().unwrap_or("(deleted account)")),
        style.cyan(&clean_line(&s.head.name)),
        style.cyan(&clean_line(&s.base.name)),
        ui::ago(s.created_at),
        ui::ago(s.updated_at)
    ));
    if let Some(from) = s.imported.as_ref().and_then(|i| i.from.as_deref()) {
        out.push_str(&style.dim(&format!("Imported from {}\n", clean_line(from))));
    }
    out.push_str(&format!(
        "Head {}{} · base {}\n",
        short(&s.head.sha),
        if s.head.deleted {
            " (branch deleted)"
        } else {
            ""
        },
        short(&s.base.sha)
    ));
    match s.state.as_str() {
        "merged" => out.push_str(&format!(
            "Merged by {} {}{}\n",
            clean_line(cr.merged_by.as_deref().unwrap_or("someone")),
            s.merged_at.map(ui::ago).unwrap_or_default(),
            cr.merge_sha
                .as_deref()
                .map(|m| format!(", base now at {}", short(m)))
                .unwrap_or_default()
        )),
        "closed" => out.push_str(&format!(
            "Closed {}\n",
            s.closed_at.map(ui::ago).unwrap_or_default()
        )),
        _ => {}
    }
    if let Some(m) = &cr.mergeable {
        let line = match m.state.as_str() {
            "clean" => style.green("merges cleanly"),
            "conflicts" => {
                let files = m
                    .conflicts
                    .iter()
                    .map(|f| format!("\n  {}", clean_line(f)))
                    .collect::<String>();
                format!(
                    "{}{files}",
                    style.red(&format!("conflicts with {} in:", clean_line(&s.base.name)))
                )
            }
            "unrelated" => style.red("the head and base share no history"),
            "unknown" => style.yellow("still being worked out"),
            other => clean_line(other),
        };
        out.push_str(&format!("Mergeable: {line}\n"));
    }
    if let Some(a) = &cr.auto_merge {
        out.push_str(&format!(
            "Auto-merge: armed by {} {} to {}{}\n",
            clean_line(a.enabled_by.as_deref().unwrap_or("someone")),
            ui::ago(a.enabled_at),
            clean_line(&a.method),
            if a.delete_branch {
                " and delete the branch"
            } else {
                ""
            }
        ));
    }
    let body = clean_text(cr.body.trim());
    out.push('\n');
    if body.is_empty() {
        out.push_str(&style.dim("No description."));
        out.push('\n');
    } else {
        for l in body.lines() {
            out.push_str(&format!("  {l}\n"));
        }
    }
    out.push_str(&format!(
        "\n{}\n",
        style.bold(&format!("Revisions ({})", cr.revisions.len()))
    ));
    for r in &cr.revisions {
        out.push_str(&format!(
            "  {:>3}  {} on {}  {}{}{}\n",
            r.number,
            short(&r.head_sha),
            short(&r.base_sha),
            ui::ago(r.created_at),
            r.pushed_by
                .as_deref()
                .map(|p| format!(" by {}", clean_line(p)))
                .unwrap_or_default(),
            if r.forced { " (force-pushed)" } else { "" }
        ));
    }
    const RECENT: usize = 10;
    let skip = cr.timeline.len().saturating_sub(RECENT);
    let heading = if skip > 0 {
        format!("Timeline (latest {RECENT} of {})", cr.timeline.len())
    } else {
        "Timeline".into()
    };
    out.push_str(&format!("\n{}\n", style.bold(&heading)));
    for e in cr.timeline.iter().skip(skip) {
        out.push_str(&format!(
            "  {}  {} {}\n",
            style.dim(&ui::pad(&ui::ago(e.at), 10)),
            clean_line(e.actor.as_deref().unwrap_or("Lorx")),
            describe(e)
        ));
    }
    print!("{out}");
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// checkout

pub fn checkout(ctx: &Ctx, n: u64, branch: Option<String>, force: bool) -> Result<()> {
    if !target::in_checkout() {
        bail!(
            "not in a git checkout: clone the repository first (bit clone {})",
            ctx.target.slug()
        );
    }
    let cr = ctx.detail(n)?;
    let head = &cr.s.head.name;
    if cr.s.head.deleted {
        bail!(
            "#{n}'s head branch {} was deleted; its last head was {}",
            clean_line(head),
            short(&cr.s.head.sha)
        );
    }
    let source = ctx.target.fetch_source();
    let local = branch.unwrap_or_else(|| head.clone());
    // The fetched head goes to the remote-tracking ref when there is a remote, else FETCH_HEAD.
    let fetched = match &ctx.target.remote {
        Some(r) => {
            git_out(&[
                "fetch",
                "-q",
                r,
                &format!("+refs/heads/{head}:refs/remotes/{r}/{head}"),
            ])
            .with_context(|| format!("fetching {head}"))?;
            format!("refs/remotes/{r}/{head}")
        }
        None => {
            git_out(&["fetch", "-q", &source, &format!("refs/heads/{head}")])
                .with_context(|| format!("fetching {head}"))?;
            git_out(&["rev-parse", "FETCH_HEAD"])?
        }
    };
    let tip = git_out(&["rev-parse", &format!("{fetched}^{{commit}}")])?;
    match target::local_branch_sha(&local) {
        None => {
            git_out(&["switch", "-q", "-c", &local, &fetched])?;
            if let Some(r) = &ctx.target.remote {
                let _ = git_ok(&[
                    "branch",
                    "-q",
                    &format!("--set-upstream-to={r}/{head}"),
                    &local,
                ]);
            }
            println!(
                "Switched to a new branch {local} at {} (#{n}: {})",
                short(&tip),
                clean_line(&cr.s.title)
            );
        }
        Some(sha) if sha == tip => {
            git_out(&["switch", "-q", &local])?;
            println!("Switched to {local}, already at {} (#{n})", short(&tip));
        }
        Some(sha) if git_ok(&["merge-base", "--is-ancestor", &sha, &tip]) => {
            git_out(&["switch", "-q", &local])?;
            git_out(&["merge", "-q", "--ff-only", &tip])?;
            println!(
                "Switched to {local} and fast-forwarded it to {} (#{n})",
                short(&tip)
            );
        }
        Some(sha) if force => {
            git_out(&["switch", "-q", "-C", &local, &fetched])?;
            println!(
                "Reset {local} from {} to #{n}'s head {} (--force)",
                short(&sha),
                short(&tip)
            );
        }
        Some(sha) => bail!(
            "your branch {local} ({}) has commits #{n}'s head ({}) does not. Keep them with --branch <another name>, or replace the branch with --force",
            short(&sha),
            short(&tip)
        ),
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// diff

#[derive(Debug, Deserialize)]
struct DiffLine {
    kind: String,
    text: String,
    #[serde(default)]
    no_newline: bool,
}

#[derive(Debug, Deserialize)]
struct DiffHunk {
    header: String,
    lines: Vec<DiffLine>,
}

#[derive(Debug, Deserialize)]
struct DiffFile {
    path: String,
    old_path: Option<String>,
    status: String,
    binary: bool,
    #[serde(default)]
    large: bool,
    hunks_omitted: bool,
    hunks: Vec<DiffHunk>,
}

#[derive(Debug, Deserialize)]
struct CrFiles {
    files: Vec<DiffFile>,
    files_truncated: bool,
}

/// One file as `git diff` prints it.
fn render_file(f: &DiffFile, style: Style, out: &mut String) {
    let path = clean_line(&f.path);
    let old = clean_line(f.old_path.as_deref().unwrap_or(&f.path));
    out.push_str(&style.bold(&format!("diff --git a/{old} b/{path}")));
    out.push('\n');
    match f.status.as_str() {
        "added" => out.push_str(&style.bold("new file\n")),
        "deleted" => out.push_str(&style.bold("deleted file\n")),
        "renamed" => out.push_str(&style.bold(&format!("rename from {old}\nrename to {path}\n"))),
        _ => {}
    }
    if f.large {
        out.push_str(&style.dim("(too large to diff: over 1 MB)\n"));
        return;
    }
    let (a, b) = (
        if f.status == "added" {
            "/dev/null".to_owned()
        } else {
            format!("a/{old}")
        },
        if f.status == "deleted" {
            "/dev/null".to_owned()
        } else {
            format!("b/{path}")
        },
    );
    if f.binary {
        out.push_str(&format!("Binary files {a} and {b} differ\n"));
        return;
    }
    if f.hunks.is_empty() {
        return;
    }
    out.push_str(&style.bold(&format!("--- {a}\n+++ {b}")));
    out.push('\n');
    for h in &f.hunks {
        out.push_str(&style.cyan(&clean_line(&h.header)));
        out.push('\n');
        for l in &h.lines {
            let text = clean_line(&l.text);
            let line = match l.kind.as_str() {
                "add" => style.green(&format!("+{text}")),
                "del" => style.red(&format!("-{text}")),
                _ => format!(" {text}"),
            };
            out.push_str(&line);
            out.push('\n');
            if l.no_newline {
                out.push_str("\\ No newline at end of file\n");
            }
        }
    }
}

pub fn diff(ctx: &Ctx, n: u64, name_only: bool, color: &str) -> Result<()> {
    let path = format!("{}/files", ctx.cr_path(n));
    let files: CrFiles = parse(
        ctx.api
            .get(&path, &[])
            .map_err(|e| failed(e, &format!("could not read #{n}'s changes")))?,
    )?;
    let style = Style {
        on: ui::use_color(color),
    };
    let mut out = String::new();
    for f in &files.files {
        if name_only {
            out.push_str(&clean_line(&f.path));
            out.push('\n');
            continue;
        }
        if f.hunks_omitted && !f.large {
            // Left out of the listing for size: this file's own request has all its hunks.
            let one: CrFiles = parse(
                ctx.api
                    .get(&path, &[("file", f.path.clone())])
                    .map_err(|e| failed(e, &format!("could not read {}", clean_line(&f.path))))?,
            )?;
            match one.files.into_iter().find(|g| g.path == f.path) {
                Some(g) if !g.hunks_omitted => render_file(&g, style, &mut out),
                _ => {
                    render_file(f, style, &mut out);
                    out.push_str(&style.dim("(this file's diff is too long to show here)\n"));
                }
            }
            continue;
        }
        render_file(f, style, &mut out);
    }
    if files.files_truncated {
        out.push_str(
            &style.dim("(more files changed than can be listed; the rest are not shown)\n"),
        );
    }
    if name_only {
        print!("{out}");
        return Ok(());
    }
    ui::page(&out)
}

// ---------------------------------------------------------------------------------------------
// merge

pub struct MergeOptions {
    pub method: &'static str,
    pub delete_branch: bool,
    pub auto: bool,
    pub disable_auto: bool,
    pub subject: Option<String>,
    pub body: Option<String>,
}

/// The files a conflicting request conflicts in, from `…/conflicts`, or the stored answer.
fn conflict_files(ctx: &Ctx, n: u64) -> Vec<String> {
    if let Ok(v) = ctx.api.get(&format!("{}/conflicts", ctx.cr_path(n)), &[])
        && let Some(files) = v["files"].as_array()
        && !files.is_empty()
    {
        return files
            .iter()
            .filter_map(|f| f["path"].as_str().map(clean_line))
            .collect();
    }
    ctx.detail(n)
        .ok()
        .and_then(|d| d.mergeable)
        .map(|m| m.conflicts.iter().map(|c| clean_line(c)).collect())
        .unwrap_or_default()
}

/// After a merge that deleted the head branch: leave the checkout on the base and drop the local
/// copy of the head, when it holds nothing the merged head did not.
fn tidy_local(ctx: &Ctx, cr: &Summary) {
    let Some(remote) = ctx.target.remote.as_deref() else {
        return;
    };
    if !target::in_checkout() {
        return;
    }
    let (head, base) = (&cr.head.name, &cr.base.name);
    let _ = git_ok(&[
        "fetch",
        "-q",
        remote,
        &format!("+refs/heads/{base}:refs/remotes/{remote}/{base}"),
    ]);
    let _ = git_ok(&["update-ref", "-d", &format!("refs/remotes/{remote}/{head}")]);
    let Some(local) = target::local_branch_sha(head) else {
        return;
    };
    if !git_ok(&["merge-base", "--is-ancestor", &local, &cr.head.sha]) {
        eprintln!("Kept your local branch {head}: it has commits that were not merged.");
        return;
    }
    if target::current_branch().as_deref() == Some(head.as_str()) {
        if !git_ok(&["switch", "-q", base]) {
            eprintln!(
                "Kept your local branch {head}: could not switch to {base} (uncommitted changes?)."
            );
            return;
        }
        let _ = git_ok(&[
            "merge",
            "-q",
            "--ff-only",
            &format!("refs/remotes/{remote}/{base}"),
        ]);
        eprintln!("Switched to {base}.");
    }
    if git_ok(&["branch", "-q", "-D", head]) {
        eprintln!("Deleted your local branch {head}.");
    }
}

pub fn merge(ctx: &Ctx, n: u64, opts: MergeOptions) -> Result<()> {
    if opts.method == "rebase" && (opts.subject.is_some() || opts.body.is_some()) {
        bail!(
            "--subject and --body are for --merge and --squash: a rebase keeps each commit's own message"
        );
    }
    let path = ctx.cr_path(n);
    if opts.disable_auto {
        ctx.api
            .delete(&format!("{path}/auto-merge"))
            .map_err(|e| failed(e, &format!("could not disarm auto-merge on #{n}")))?;
        println!("Auto-merge disarmed on #{n}.");
        return Ok(());
    }
    let cr = ctx.detail(n)?;
    let mut body = json!({
        "method": opts.method,
        "delete_branch": opts.delete_branch,
        "commit_title": opts.subject,
        "commit_message": opts.body,
    });
    if opts.auto {
        let res = ctx
            .api
            .put(&format!("{path}/auto-merge"), body)
            .map_err(|e| failed(e, &format!("could not arm auto-merge on #{n}")))?;
        let now: Detail = parse(res)?;
        if now.s.state == "merged" {
            println!(
                "#{n} could merge at once, so it did: merged into {} ({}){}.",
                clean_line(&now.s.base.name),
                opts.method,
                now.merge_sha
                    .as_deref()
                    .map(|m| format!(" as {}", short(m)))
                    .unwrap_or_default()
            );
            if opts.delete_branch {
                tidy_local(ctx, &now.s);
            }
        } else {
            let waiting = match (
                now.s.state.as_str(),
                now.mergeable.as_ref().map(|m| m.state.as_str()),
            ) {
                ("draft", _) => "once it is marked ready and merges cleanly",
                (_, Some("conflicts")) => "once its conflicts are resolved",
                _ => "once it merges cleanly",
            };
            println!(
                "Auto-merge armed: #{n} will merge into {} ({}{}) {waiting}, as you, even with this machine off.",
                clean_line(&now.s.base.name),
                opts.method,
                if opts.delete_branch {
                    ", deleting the branch"
                } else {
                    ""
                }
            );
        }
        return Ok(());
    }
    body["head_sha"] = json!(cr.s.head.sha);
    let res = match ctx.api.post(&format!("{path}/merge"), body) {
        Ok(v) => v,
        Err(e) if api_code(&e) == Some("conflicts") => {
            let files = conflict_files(ctx, n);
            let mut err = failed(e, &format!("cannot merge #{n}")).to_string();
            if !files.is_empty() {
                err.push_str("\n  Conflicting files:");
                for f in files {
                    err.push_str(&format!("\n    {f}"));
                }
            }
            err.push_str(&format!(
                "\n  To resolve locally: bit cr checkout {n}, git merge {}/{}, fix the files, commit and push.",
                ctx.target.remote.as_deref().unwrap_or("origin"),
                clean_line(&cr.s.base.name)
            ));
            return Err(anyhow!(err));
        }
        Err(e) => return Err(failed(e, &format!("cannot merge #{n}"))),
    };
    let sha = res["merge_sha"].as_str().unwrap_or_default();
    println!(
        "Merged #{n} into {} ({}) as {}: {}",
        clean_line(&cr.s.base.name),
        opts.method,
        short(sha),
        clean_line(&cr.s.title)
    );
    if res["branch_deleted"].as_bool() == Some(true) {
        println!(
            "Deleted the branch {} on {}.",
            clean_line(&cr.s.head.name),
            ctx.target.host
        );
        tidy_local(ctx, &cr.s);
    } else if opts.delete_branch {
        eprintln!(
            "The branch {} was not deleted on the server.",
            clean_line(&cr.s.head.name)
        );
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// close, reopen, ready, revert

pub fn close(ctx: &Ctx, n: u64, reason: Option<String>) -> Result<()> {
    let cr: Detail = parse(
        ctx.api
            .post(
                &format!("{}/close", ctx.cr_path(n)),
                json!({ "reason": reason }),
            )
            .map_err(|e| failed(e, &format!("could not close #{n}")))?,
    )?;
    println!("Closed #{n}: {}", clean_line(&cr.s.title));
    Ok(())
}

pub fn reopen(ctx: &Ctx, n: u64) -> Result<()> {
    let cr: Detail = parse(
        ctx.api
            .post(&format!("{}/reopen", ctx.cr_path(n)), json!({}))
            .map_err(|e| failed(e, &format!("could not reopen #{n}")))?,
    )?;
    let draft = if cr.s.state == "draft" {
        " as a draft"
    } else {
        ""
    };
    println!("Reopened #{n}{draft}: {}", clean_line(&cr.s.title));
    Ok(())
}

pub fn ready(ctx: &Ctx, n: u64, undo: bool) -> Result<()> {
    let cr: Detail = parse(
        ctx.api
            .patch(&ctx.cr_path(n), json!({ "draft": undo }))
            .map_err(|e| failed(e, &format!("could not change #{n}")))?,
    )?;
    if undo {
        println!("#{n} is a draft again: {}", clean_line(&cr.s.title));
    } else {
        println!("#{n} is ready for review: {}", clean_line(&cr.s.title));
    }
    Ok(())
}

pub fn revert(
    ctx: &Ctx,
    n: u64,
    title: Option<String>,
    body: Option<String>,
    draft: bool,
) -> Result<()> {
    let cr: Detail = parse(
        ctx.api
            .post(
                &format!("{}/revert", ctx.cr_path(n)),
                json!({ "title": title, "body": body, "draft": draft }),
            )
            .map_err(|e| failed(e, &format!("could not revert #{n}")))?,
    )?;
    println!(
        "Opened #{} to revert #{n}: {}",
        cr.s.number,
        clean_line(&cr.s.title)
    );
    println!(
        "  {} → {}",
        clean_line(&cr.s.head.name),
        clean_line(&cr.s.base.name)
    );
    println!("Merge it like any other: bit cr merge {}", cr.s.number);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_imported_change_request_is_credited_to_its_github_author() {
        let summary = |author: Option<&str>, imported: Option<serde_json::Value>| -> Summary {
            serde_json::from_value(serde_json::json!({
                "number": 1, "title": "t", "state": "merged",
                "base": { "ref": "main", "sha": "a" }, "head": { "ref": "x", "sha": "b" },
                "author": author, "imported": imported,
                "created_at": "2026-09-01T00:00:00Z", "updated_at": "2026-09-01T00:00:00Z",
                "merged_at": null, "closed_at": null
            }))
            .unwrap()
        };
        assert_eq!(summary(Some("anna"), None).who().as_deref(), Some("anna"));
        let imported = serde_json::json!({ "provider": "github", "login": "octo", "profile_url": "https://github.com/octo", "from": "https://github.com/o/r/pull/1" });
        assert_eq!(
            summary(None, Some(imported)).who().as_deref(),
            Some("octo (GitHub)")
        );
        // An account removed since: nobody to credit.
        assert_eq!(summary(None, None).who(), None);
    }

    #[test]
    fn every_documented_merge_conflict_code_is_explained() {
        for code in [
            "conflicts",
            "draft",
            "change_request_closed",
            "moved",
            "nothing_to_merge",
            "unrelated",
            "rebase_conflicts",
            "rebase_merge_commits",
            "refused",
            "branch_missing",
            "not_merged",
            "revert_unknown",
            "revert_conflicts",
            "nothing_to_revert",
            "change_request_exists",
            "already_merged",
        ] {
            assert!(explain(code).is_some(), "{code}");
        }
    }

    #[test]
    fn a_file_renders_as_git_diff_does() {
        let f: DiffFile = serde_json::from_value(json!({
            "path": "a.txt", "status": "modified", "binary": false, "hunks_omitted": false,
            "additions": 1, "deletions": 1,
            "hunks": [{ "header": "@@ -1 +1 @@", "lines": [
                { "kind": "del", "text": "a", "old": 1 },
                { "kind": "add", "text": "b", "new": 1, "no_newline": true }
            ]}]
        }))
        .unwrap();
        let mut out = String::new();
        render_file(&f, Style { on: false }, &mut out);
        assert_eq!(
            out,
            "diff --git a/a.txt b/a.txt\n--- a/a.txt\n+++ b/a.txt\n@@ -1 +1 @@\n-a\n+b\n\\ No newline at end of file\n"
        );
    }
}
