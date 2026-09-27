//! `bit import github <owner/repo>`: a GitHub repository's pull requests, with their commits and
//! conversations, as change requests on Lorx (HAL-1594).
//!
//! GitHub is read with your own credentials (`GITHUB_TOKEN`, else `gh auth token`), which are
//! never sent to Lorx. For each pull request, its head (GitHub keeps it at `refs/pull/<n>/head`,
//! even after the branch is deleted) is pushed to `refs/imported/pull/<n>/head` on Lorx, then the
//! records go to the import endpoint in batches. Running it again adds only what is new.

use std::process::Command;

use anyhow::{Context, Result, bail};
use serde_json::{Value, json};

use crate::{api, repo::signed_in};

/// Pull requests per request to Lorx, at most, and bytes per request (the server takes 2 MB).
const BATCH: usize = 50;
const BATCH_BYTES: usize = 1_500_000;

pub struct Options<'a> {
    pub host: &'a str,
    /// On GitHub: `owner/name`.
    pub github: &'a str,
    /// On Lorx: `owner/name` (default: yours, with the same name).
    pub target: Option<&'a str>,
}

fn github_token() -> Result<String> {
    if let Ok(t) = std::env::var("GITHUB_TOKEN")
        && !t.trim().is_empty()
    {
        return Ok(t.trim().to_owned());
    }
    let out = Command::new("gh")
        .args(["auth", "token"])
        .output()
        .context("reading GitHub: set GITHUB_TOKEN, or sign in with `gh auth login`")?;
    let t = String::from_utf8_lossy(&out.stdout).trim().to_owned();
    if !out.status.success() || t.is_empty() {
        bail!("reading GitHub: set GITHUB_TOKEN, or sign in with `gh auth login`");
    }
    Ok(t)
}

struct GitHub {
    client: reqwest::blocking::Client,
    token: String,
}

impl GitHub {
    fn new() -> Result<Self> {
        Ok(GitHub {
            client: reqwest::blocking::Client::builder()
                .user_agent(concat!("bit/", env!("CARGO_PKG_VERSION")))
                .timeout(std::time::Duration::from_secs(60))
                .build()?,
            token: github_token()?,
        })
    }

    /// Every item of a paged GitHub list.
    fn all(&self, path: &str) -> Result<Vec<Value>> {
        let mut out = Vec::new();
        for page in 1..=100 {
            let sep = if path.contains('?') { '&' } else { '?' };
            let url = format!("https://api.github.com{path}{sep}per_page=100&page={page}");
            // A dropped connection or a GitHub hiccup is tried again, a little later each time.
            let mut attempt = 0;
            let res = loop {
                attempt += 1;
                let sent = self
                    .client
                    .get(&url)
                    .bearer_auth(&self.token)
                    .header("accept", "application/vnd.github+json")
                    .header("x-github-api-version", "2022-11-28")
                    .send();
                match sent {
                    Ok(r) if r.status().is_server_error() && attempt < 5 => {}
                    Ok(r) => break r,
                    Err(_) if attempt < 5 => {}
                    Err(e) => return Err(e).with_context(|| format!("reading GitHub {path}")),
                }
                std::thread::sleep(std::time::Duration::from_secs(2 * attempt));
            };
            if !res.status().is_success() {
                bail!("GitHub answered {} for {path}", res.status());
            }
            let items: Vec<Value> = res.json()?;
            let n = items.len();
            out.extend(items);
            if n < 100 {
                break;
            }
        }
        Ok(out)
    }
}

fn login(v: &Value) -> String {
    // A deleted account shows as null: GitHub itself calls it "ghost".
    v["login"].as_str().unwrap_or("ghost").to_owned()
}

/// A pull request and its conversation, as the import endpoint takes it.
fn record(gh: &GitHub, full: &str, pr: &Value) -> Result<Value> {
    let n = pr["number"].as_i64().unwrap_or_default();
    let merged = !pr["merged_at"].is_null();
    let state = if merged {
        "merged"
    } else if pr["state"] == "closed" {
        "closed"
    } else if pr["draft"].as_bool() == Some(true) {
        "draft"
    } else {
        "open"
    };
    let mut comments = Vec::new();
    for c in gh.all(&format!("/repos/{full}/issues/{n}/comments"))? {
        comments.push(json!({
            "url": c["html_url"], "author": login(&c["user"]),
            "body": c["body"].as_str().unwrap_or_default(), "created_at": c["created_at"],
        }));
    }
    let mut reviews = Vec::new();
    let mut review_urls = std::collections::HashMap::new();
    for r in gh.all(&format!("/repos/{full}/pulls/{n}/reviews"))? {
        let verdict = match r["state"].as_str() {
            Some("APPROVED") => "approve",
            Some("CHANGES_REQUESTED") => "request_changes",
            Some("COMMENTED") | Some("DISMISSED") => "comment",
            _ => continue, // PENDING: never submitted.
        };
        let Some(at) = r["submitted_at"].as_str() else {
            continue;
        };
        review_urls.insert(r["id"].as_i64().unwrap_or_default(), r["html_url"].clone());
        reviews.push(json!({
            "url": r["html_url"], "author": login(&r["user"]), "verdict": verdict,
            "body": r["body"].as_str().unwrap_or_default(), "created_at": at,
        }));
    }
    let line_comments = gh.all(&format!("/repos/{full}/pulls/{n}/comments"))?;
    let urls: std::collections::HashMap<i64, Value> = line_comments
        .iter()
        .map(|c| (c["id"].as_i64().unwrap_or_default(), c["html_url"].clone()))
        .collect();
    for c in &line_comments {
        let side = match c["side"].as_str() {
            Some("LEFT") => "old",
            _ => "new",
        };
        comments.push(json!({
            "url": c["html_url"], "author": login(&c["user"]),
            "body": c["body"].as_str().unwrap_or_default(), "created_at": c["created_at"],
            "review_url": c["pull_request_review_id"].as_i64().and_then(|id| review_urls.get(&id).cloned()),
            "in_reply_to_url": c["in_reply_to_id"].as_i64().and_then(|id| urls.get(&id).cloned()),
            "path": c["path"], "side": side,
            // Outdated comments have no current line; their original one still reads.
            "line": if c["line"].is_null() { c["original_line"].clone() } else { c["line"].clone() },
            "start_line": if c["start_line"].is_null() { c["original_start_line"].clone() } else { c["start_line"].clone() },
        }));
    }
    Ok(json!({
        "number": n,
        "url": pr["html_url"],
        "author": login(&pr["user"]),
        "title": pr["title"],
        "body": pr["body"].as_str().unwrap_or_default(),
        "state": state,
        "base_ref": pr["base"]["ref"],
        "head_ref": pr["head"]["ref"],
        "base_sha": pr["base"]["sha"],
        "head_sha": pr["head"]["sha"],
        "merge_sha": if merged { pr["merge_commit_sha"].clone() } else { Value::Null },
        "merged_by": if merged { pr["merged_by"]["login"].clone() } else { Value::Null },
        "created_at": pr["created_at"],
        "updated_at": pr["updated_at"],
        "closed_at": pr["closed_at"],
        "merged_at": pr["merged_at"],
        "comments": comments,
        "reviews": reviews,
    }))
}

fn git(
    dir: &std::path::Path,
    args: &[&str],
    envs: &[(&str, &str)],
) -> Result<std::process::Output> {
    let mut c = crate::setup::git()?;
    c.arg("-C").arg(dir).args(args);
    for (k, v) in envs {
        c.env(k, v);
    }
    c.output().context("running git")
}

pub fn github(o: Options<'_>) -> Result<()> {
    let (token, me) = signed_in(o.host)?;
    let Some((gh_owner, gh_name)) = o.github.split_once('/') else {
        bail!("give the GitHub repository as owner/name");
    };
    let target = o
        .target
        .map(str::to_owned)
        .unwrap_or_else(|| format!("{me}/{gh_name}"));
    let Some((owner, name)) = target.split_once('/') else {
        bail!("give the Lorx repository as owner/name");
    };
    if api::repo(o.host, &token, owner, name)?.is_none() {
        bail!(
            "{target} does not exist on {}: create it first (bit repo create {name}, or push the repository)",
            o.host
        );
    }
    let gh = GitHub::new()?;
    let full = format!("{gh_owner}/{gh_name}");
    let pulls = gh.all(&format!(
        "/repos/{full}/pulls?state=all&sort=created&direction=asc"
    ))?;
    println!("{} pull requests on github.com/{full}.", pulls.len());
    if pulls.is_empty() {
        return Ok(());
    }

    // Their heads, from GitHub into a scratch repository, then onto Lorx: only those Lorx does
    // not have yet (an imported head is never moved).
    let scratch = tempfile::tempdir()?;
    let dir = scratch.path();
    git(dir, &["init", "-q", "--bare"], &[])?;
    // GitHub's credentials go to git through the environment, never the command line.
    let basic = base64_basic(&gh.token);
    let header = format!("Authorization: Basic {basic}");
    let gh_env = [
        ("GIT_CONFIG_COUNT", "1"),
        ("GIT_CONFIG_KEY_0", "http.https://github.com/.extraheader"),
        ("GIT_CONFIG_VALUE_0", header.as_str()),
        ("GIT_TERMINAL_PROMPT", "0"),
    ];
    let fetched = git(
        dir,
        &[
            "fetch",
            "-q",
            &format!("https://github.com/{full}.git"),
            "+refs/pull/*/head:refs/pull/*/head",
        ],
        &gh_env,
    )?;
    if !fetched.status.success() {
        bail!(
            "fetching the pull requests' commits from GitHub failed: {}",
            String::from_utf8_lossy(&fetched.stderr).trim()
        );
    }
    let lorx_url = format!("{}/{target}.git", o.host);
    let have = git(dir, &["ls-remote", &lorx_url, "refs/imported/pull/*"], &[])?;
    let have: std::collections::HashSet<String> = String::from_utf8_lossy(&have.stdout)
        .lines()
        .filter_map(|l| l.split('\t').nth(1).map(str::to_owned))
        .collect();
    let refspecs: Vec<String> = pulls
        .iter()
        .filter_map(|p| p["number"].as_i64())
        .filter(|n| !have.contains(&format!("refs/imported/pull/{n}/head")))
        .map(|n| format!("refs/pull/{n}/head:refs/imported/pull/{n}/head"))
        .collect();
    for chunk in refspecs.chunks(200) {
        let mut args = vec!["push", "-q", lorx_url.as_str()];
        args.extend(chunk.iter().map(String::as_str));
        let pushed = git(dir, &args, &[])?;
        if !pushed.status.success() {
            bail!(
                "pushing the pull requests' commits to Lorx failed: {}",
                String::from_utf8_lossy(&pushed.stderr).trim()
            );
        }
    }
    println!("Pushed {} pull request heads to {target}.", refspecs.len());

    let (mut created, mut updated, mut refused) = (0, 0, Vec::new());
    let mut send = |items: &mut Vec<Value>| -> Result<()> {
        if items.is_empty() {
            return Ok(());
        }
        let report = api::import_change_requests(
            o.host,
            &token,
            owner,
            name,
            &json!({ "provider": "github", "items": std::mem::take(items) }),
        )?;
        for item in report["items"].as_array().cloned().unwrap_or_default() {
            match item["status"].as_str() {
                Some("created") => created += 1,
                Some("updated") => updated += 1,
                _ => refused.push(format!(
                    "#{}: {}",
                    item["number"],
                    item["error"].as_str().unwrap_or("refused")
                )),
            }
        }
        println!(
            "  {} of {} done",
            created + updated + refused.len(),
            pulls.len()
        );
        Ok(())
    };
    // Batches under the server's request size (2 MB) and its 50 per request.
    let (mut items, mut size) = (Vec::new(), 0usize);
    for pr in &pulls {
        let item = record(&gh, &full, pr)?;
        let len = item.to_string().len();
        if !items.is_empty() && (items.len() >= BATCH || size + len > BATCH_BYTES) {
            send(&mut items)?;
            size = 0;
        }
        size += len;
        items.push(item);
    }
    send(&mut items)?;
    println!(
        "Imported into {target}: {created} new, {updated} brought up to date, {} refused.",
        refused.len()
    );
    for r in &refused {
        println!("  {r}");
    }
    if refused.is_empty() {
        Ok(())
    } else {
        bail!("{} pull requests were not imported", refused.len())
    }
}

/// `x-access-token:<token>`, base64, as GitHub takes a token over git's HTTP basic auth.
fn base64_basic(token: &str) -> String {
    use base64::Engine;
    base64::engine::general_purpose::STANDARD.encode(format!("x-access-token:{token}"))
}

#[cfg(test)]
mod tests {
    #[test]
    fn basic_is_base64() {
        // printf 'x-access-token:abc' | base64
        assert_eq!(super::base64_basic("abc"), "eC1hY2Nlc3MtdG9rZW46YWJj");
        assert_eq!(super::base64_basic("ab"), "eC1hY2Nlc3MtdG9rZW46YWI=");
    }
}
