//! One status comment per GitHub pull request, edited in place as runs finish.
//!
//! Quiet when everything passes and there is no preview or review finding, unless a
//! comment already exists. Missing Pull requests write permission is a warning, not a
//! failed check.

use std::time::Duration;

use gix::ObjectId;
use lorx_db::{JobStatus, Run, RunFilter, RunJob};
use lorx_review::Severity;
use serde_json::{Value, json};

use crate::{github_app::GithubApp, state::AppState};

/// Hidden marker so a retry or a lost database row still finds the same comment.
pub const MARKER: &str = "<!-- lorx:pr-status -->";

const USER_AGENT: &str = concat!("lorx/", env!("CARGO_PKG_VERSION"));
const SUMMARY_TEXT: usize = 80;

/// Updates the pull request comment for this run, if the run belongs to a GitHub PR.
pub async fn sync_for_run(state: &AppState, run: &Run) -> anyhow::Result<()> {
    if run.trigger != "github" {
        return Ok(());
    }
    let detail: Value = serde_json::from_str(&run.trigger_detail).unwrap_or_default();
    if detail.pointer("/github/event").and_then(Value::as_str) != Some("pull_request") {
        return Ok(());
    }
    let Some(number) = detail.pointer("/github/number").and_then(Value::as_u64) else {
        return Ok(());
    };
    let Some(owner) = detail.pointer("/github/owner").and_then(Value::as_str) else {
        return Ok(());
    };
    let Some(name) = detail.pointer("/github/name").and_then(Value::as_str) else {
        return Ok(());
    };
    sync_pull(state, run, owner, name, number).await
}

async fn sync_pull(
    state: &AppState,
    run: &Run,
    owner: &str,
    name: &str,
    number: u64,
) -> anyhow::Result<()> {
    let lock = state
        .pr_comment_lock(&format!("{}/{owner}/{name}#{number}", run.repo_id))
        .await;
    let _guard = lock.lock().await;

    let Some(repo) = state.store.repo_by_id(&run.repo_id).await? else {
        return Ok(());
    };
    let Some(link) = state.store.github_link_by_repo(&run.repo_id).await? else {
        return Ok(());
    };
    if !link.enabled {
        return Ok(());
    }
    if let Some(i) = state
        .store
        .github_installation(link.installation_id)
        .await?
        && (i.removed_at.is_some() || i.suspended_at.is_some())
    {
        return Ok(());
    }

    let latest = latest_commit(state, &run.repo_id, owner, name, number).await?;
    let Some(sha) = latest else {
        return Ok(());
    };
    let runs = pr_runs(state, &run.repo_id, owner, name, number, &sha).await?;
    if runs.is_empty() {
        return Ok(());
    }
    if runs
        .iter()
        .any(|r| matches!(r.status.as_str(), "queued" | "running"))
    {
        return Ok(());
    }

    let mut jobs = Vec::new();
    for r in &runs {
        jobs.extend(state.store.run_jobs(&r.id).await?);
    }
    let preview = preview_url(&jobs);
    let review = review_of(state, &repo, &runs, &sha).await;
    let existing = state
        .store
        .github_pr_comment(owner, name, number as i64)
        .await?;
    let failed = runs
        .iter()
        .any(|r| matches!(r.status.as_str(), "failed" | "error" | "timed_out"));
    let cancelled = runs.iter().any(|r| r.status == "cancelled");
    let findings = review.as_ref().is_some_and(|r| r.findings > 0);
    let posted = existing.as_ref().is_some_and(|c| c.comment_id.is_some());
    let should_have = failed || cancelled || preview.is_some() || findings || posted;
    if !should_have && existing.is_some() {
        return Ok(());
    }

    let main = main_duration(state, &repo, &runs).await?;
    let body = render(&CommentView {
        sha: &sha,
        runs: &runs,
        jobs: &jobs,
        preview: preview.as_deref(),
        review: review.as_ref(),
        main_secs: main,
        web: &state.config.web_base(),
        lorx_owner: &repo.owner_username,
        lorx_repo: &repo.name,
    });

    let app = state
        .github_app
        .as_ref()
        .ok_or_else(|| anyhow::anyhow!("GitHub App is not configured"))?;
    let token = match app
        .installation_token(&state.http, link.installation_id)
        .await
    {
        Ok(t) => t,
        Err(e) => {
            tracing::warn!(error = %e, "could not get a GitHub token to update a pull request comment");
            return Ok(());
        }
    };

    if !should_have {
        match find_marked(state, app, &token, owner, name, number).await {
            Ok(Some(_)) => {}
            Ok(None) => return Ok(()),
            Err(e) if is_forbidden(&e) => {
                tracing::warn!(
                    github_owner = owner,
                    github_repo = name,
                    pull = number,
                    "GitHub refused to write a pull request comment: the Lorx CI App needs Pull requests: Read and write, and existing installations must approve that permission"
                );
                return Ok(());
            }
            Err(e) => return Err(e),
        }
    }

    // Re-read the tip immediately before writing so an older run cannot publish after a newer one.
    if latest_commit(state, &run.repo_id, owner, name, number)
        .await?
        .as_deref()
        != Some(sha.as_str())
    {
        return Ok(());
    }

    match upsert_comment(
        state,
        app,
        &token,
        owner,
        name,
        number,
        link.installation_id,
        &sha,
        &body,
        existing.as_ref().and_then(|c| c.comment_id),
        existing.as_ref().and_then(|c| c.body.as_deref()),
        existing.as_ref().map(|c| c.head_sha.as_str()),
    )
    .await
    {
        Ok(()) => Ok(()),
        Err(e) if is_forbidden(&e) => {
            tracing::warn!(
                github_owner = owner,
                github_repo = name,
                pull = number,
                "GitHub refused to write a pull request comment: the Lorx CI App needs Pull requests: Read and write, and existing installations must approve that permission"
            );
            Ok(())
        }
        Err(e) => Err(e),
    }
}

async fn latest_commit(
    state: &AppState,
    repo_id: &str,
    owner: &str,
    name: &str,
    number: u64,
) -> anyhow::Result<Option<String>> {
    let dir = state.data.repo(repo_id);
    if let Ok(sha) = crate::git::rev_parse(&dir, &format!("refs/github/pull/{number}/head")).await {
        return Ok(Some(sha));
    }
    let runs = state
        .store
        .runs_of_repo(repo_id, &RunFilter::default(), 200)
        .await?;
    Ok(runs
        .into_iter()
        .find_map(|r| pr_match(&r, owner, name, number).then_some(r.commit_sha)))
}

async fn pr_runs(
    state: &AppState,
    repo_id: &str,
    owner: &str,
    name: &str,
    number: u64,
    sha: &str,
) -> anyhow::Result<Vec<Run>> {
    let runs = state
        .store
        .runs_of_repo(
            repo_id,
            &RunFilter {
                commit: Some(sha.to_owned()),
                ..RunFilter::default()
            },
            100,
        )
        .await?;
    let mut latest: Vec<Run> = Vec::new();
    for run in runs {
        if !pr_match(&run, owner, name, number) {
            continue;
        }
        if latest.iter().any(|r| r.workflow == run.workflow) {
            continue;
        }
        latest.push(run);
    }
    Ok(latest)
}

fn pr_match(run: &Run, owner: &str, name: &str, number: u64) -> bool {
    if run.trigger != "github" {
        return false;
    }
    let detail: Value = serde_json::from_str(&run.trigger_detail).unwrap_or_default();
    detail.pointer("/github/event").and_then(Value::as_str) == Some("pull_request")
        && detail
            .pointer("/github/owner")
            .and_then(Value::as_str)
            .is_some_and(|v| v.eq_ignore_ascii_case(owner))
        && detail
            .pointer("/github/name")
            .and_then(Value::as_str)
            .is_some_and(|v| v.eq_ignore_ascii_case(name))
        && detail.pointer("/github/number").and_then(Value::as_u64) == Some(number)
}

fn preview_url(jobs: &[RunJob]) -> Option<String> {
    for job in jobs {
        let result: Value = serde_json::from_str(&job.result).unwrap_or_default();
        for key in ["preview", "preview_url"] {
            if let Some(url) = result[key].as_str().and_then(safe_http_url) {
                return Some(url);
            }
        }
    }
    None
}

fn safe_http_url(url: &str) -> Option<String> {
    let url = url.trim();
    let parsed = reqwest::Url::parse(url).ok()?;
    if parsed.scheme() != "https" && parsed.scheme() != "http" {
        return None;
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return None;
    }
    let host = parsed.host_str()?;
    let mut clean = format!("{}://{host}", parsed.scheme());
    if let Some(port) = parsed.port() {
        clean.push_str(&format!(":{port}"));
    }
    clean.push_str(parsed.path());
    Some(clean)
}

struct ReviewSummary {
    findings: usize,
    blocking: usize,
}

async fn review_of(
    state: &AppState,
    repo: &lorx_core::Repo,
    runs: &[Run],
    head: &str,
) -> Option<ReviewSummary> {
    let detail: Value = serde_json::from_str(&runs.first()?.trigger_detail).ok()?;
    let number = detail.pointer("/github/number")?.as_u64()?;
    let base_ref = detail["base_ref"].as_str().unwrap_or("main");
    let dir = state.data.repo(&repo.id);
    let base = crate::git::rev_parse(&dir, &format!("refs/github/bases/{number}"))
        .await
        .ok()
        .or(
            crate::git::rev_parse(&dir, &format!("refs/github/heads/{base_ref}"))
                .await
                .ok(),
        )?;
    let merge = crate::git::merge_base(&dir, &base, head)
        .await
        .ok()
        .flatten()
        .unwrap_or(base);
    let head_id = ObjectId::from_hex(head.as_bytes()).ok()?;
    let base_id = ObjectId::from_hex(merge.as_bytes()).ok()?;
    let path = dir.clone();
    let report = tokio::task::spawn_blocking(move || {
        let r = crate::code::open(&path).ok()?;
        crate::code_review::review(&r, Some(base_id), head_id).ok()
    })
    .await
    .ok()??;
    let findings = report.review.findings.len();
    if findings == 0 {
        return None;
    }
    let blocking = report
        .review
        .findings
        .iter()
        .filter(|f| f.severity >= Severity::High)
        .count();
    Some(ReviewSummary { findings, blocking })
}

async fn main_duration(
    state: &AppState,
    repo: &lorx_core::Repo,
    runs: &[Run],
) -> anyhow::Result<Option<i64>> {
    let mut total = 0i64;
    let mut any = false;
    for run in runs {
        let previous = state
            .store
            .runs_of_repo(
                &repo.id,
                &RunFilter {
                    status: Some("passed".into()),
                    branch: Some(repo.default_branch.clone()),
                    ..RunFilter::default()
                },
                50,
            )
            .await?;
        if let Some(main) = previous.into_iter().find(|r| r.workflow == run.workflow)
            && let Some(secs) = duration_secs(&main)
        {
            total += secs;
            any = true;
        }
    }
    Ok(any.then_some(total))
}

fn duration_secs(run: &Run) -> Option<i64> {
    let start = run.started_at.or(Some(run.created_at))?;
    let end = run.finished_at?;
    Some((end - start).num_seconds().max(0))
}

struct CommentView<'a> {
    sha: &'a str,
    runs: &'a [Run],
    jobs: &'a [RunJob],
    preview: Option<&'a str>,
    review: Option<&'a ReviewSummary>,
    main_secs: Option<i64>,
    web: &'a str,
    lorx_owner: &'a str,
    lorx_repo: &'a str,
}

fn render(view: &CommentView<'_>) -> String {
    let short = view.sha.get(..7).unwrap_or(view.sha);
    let total = view.jobs.len().max(view.runs.len());
    let failed_jobs: Vec<&RunJob> = view
        .jobs
        .iter()
        .filter(|j| j.status == JobStatus::Failed)
        .collect();
    let failed_runs = view
        .runs
        .iter()
        .filter(|r| matches!(r.status.as_str(), "failed" | "error" | "timed_out"))
        .count();
    let failed = failed_jobs.len().max(failed_runs);
    let cancelled = view.runs.iter().any(|r| r.status == "cancelled")
        || view.jobs.iter().any(|j| j.status == JobStatus::Cancelled);
    let passed_jobs = view
        .jobs
        .iter()
        .filter(|j| matches!(j.status, JobStatus::Passed | JobStatus::Cached))
        .count();
    let headline = if cancelled && failed == 0 {
        format!("Lorx · {short} · cancelled")
    } else if failed == 0
        && (view.runs.iter().all(|r| r.status == "passed")
            || (passed_jobs == view.jobs.len() && !view.jobs.is_empty()))
    {
        format!("Lorx · {short} · {total} of {total} passed")
    } else {
        format!("Lorx · {short} · {failed} of {total} failed")
    };

    let mut lines = vec![MARKER.to_owned(), headline];
    for job in &failed_jobs {
        lines.push(failed_line(job, view));
    }
    for run in view.runs {
        if run.status == "error" {
            lines.push(format!("❌ {} workflow is not valid", code(&run.workflow)));
        }
    }
    let passed: Vec<&RunJob> = view
        .jobs
        .iter()
        .filter(|j| matches!(j.status, JobStatus::Passed | JobStatus::Cached))
        .collect();
    if !passed.is_empty() {
        let names = passed
            .iter()
            .map(|j| code(&j.key))
            .collect::<Vec<_>>()
            .join(" ");
        let secs: i64 = view.runs.iter().filter_map(duration_secs).sum();
        let mut timing = format!("✅ {names} · {secs} s");
        if let Some(main) = view.main_secs {
            let delta = main - secs;
            if delta > 0 {
                timing.push_str(&format!(", {delta} s faster than main"));
            } else if delta < 0 {
                timing.push_str(&format!(", {} s slower than main", -delta));
            } else {
                timing.push_str(", same as main");
            }
        }
        lines.push(timing);
    } else {
        let secs: i64 = view.runs.iter().filter_map(duration_secs).sum();
        let mut timing = format!("{secs} s");
        if let Some(main) = view.main_secs {
            let delta = main - secs;
            if delta > 0 {
                timing.push_str(&format!(", {delta} s faster than main"));
            } else if delta < 0 {
                timing.push_str(&format!(", {} s slower than main", -delta));
            } else {
                timing.push_str(", same as main");
            }
        }
        lines.push(timing);
    }
    if let Some(review) = view.review {
        let findings = if review.findings == 1 {
            "1 finding".to_owned()
        } else {
            format!("{} findings", review.findings)
        };
        lines.push(format!(
            "🔍 Review: {findings}, {} blocking",
            review.blocking
        ));
    }
    if let Some(preview) = view.preview {
        lines.push(format!("🚀 Preview: {preview}"));
    }
    let mut body = lines.join("\n");
    body = redact(&body);
    body
}

fn failed_line(job: &RunJob, view: &CommentView<'_>) -> String {
    let key = code(&job.key);
    let result: Value = serde_json::from_str(&job.result).unwrap_or_default();
    let step = result["steps"].as_array().and_then(|steps| {
        steps
            .iter()
            .find(|s| matches!(s["outcome"].as_str(), Some("failed" | "timed_out")))
    });
    let mut line = if let Some(step) = step {
        let name = code(step["name"].as_str().unwrap_or("step"));
        if step["outcome"] == "timed_out" {
            format!("❌ {key} ran out of time at step {name}")
        } else if let Some(code) = step["code"].as_i64() {
            format!("❌ {key} failed at step {name} (exit code {code})")
        } else {
            format!("❌ {key} failed at step {name}")
        }
    } else {
        format!("❌ {key} failed")
    };
    let run = view.runs.iter().find(|r| r.id == job.run_id);
    if let Some(run) = run {
        let url = format!(
            "{}/{}/{}/actions/runs/{}?job={}",
            view.web.trim_end_matches('/'),
            view.lorx_owner,
            view.lorx_repo,
            run.number,
            job.id
        );
        line.push_str(&format!(" · [log]({url})"));
    }
    line
}

fn code(text: &str) -> String {
    let mut out = String::from("`");
    for (i, c) in text.trim().chars().enumerate() {
        if i == SUMMARY_TEXT {
            out.push('…');
            break;
        }
        out.push(match c {
            '`' => '\'',
            '[' | ']' | '(' | ')' => ' ',
            c if c.is_control() => ' ',
            c => c,
        });
    }
    if out.len() == 1 {
        out.push('?');
    }
    out.push('`');
    out
}

fn redact(text: &str) -> String {
    let mut out = text.to_owned();
    for prefix in ["ghs_", "ghu_", "ghp_", "gho_", "github_pat_"] {
        while let Some(at) = out.find(prefix) {
            let end = out[at..]
                .find(|c: char| !c.is_ascii_alphanumeric() && c != '_')
                .map(|n| at + n)
                .unwrap_or(out.len());
            out.replace_range(at..end, "***");
        }
    }
    out
}

fn is_forbidden(err: &anyhow::Error) -> bool {
    let text = format!("{err:#}");
    text.contains("403") || text.contains("Resource not accessible")
}

#[allow(clippy::too_many_arguments)]
async fn upsert_comment(
    state: &AppState,
    app: &GithubApp,
    token: &str,
    owner: &str,
    name: &str,
    number: u64,
    installation_id: i64,
    sha: &str,
    body: &str,
    mut stored_id: Option<i64>,
    stored_body: Option<&str>,
    stored_sha: Option<&str>,
) -> anyhow::Result<()> {
    if stored_body == Some(body)
        && stored_sha == Some(sha)
        && let Some(id) = stored_id
    {
        match get_comment(state, app, token, owner, name, id).await? {
            CommentLookup::Present => return Ok(()),
            CommentLookup::Missing => {
                state
                    .store
                    .clear_github_pr_comment_id(owner, name, number as i64)
                    .await?;
                stored_id = None;
            }
        }
    }
    let claimed = state
        .store
        .claim_github_pr_comment(owner, name, number as i64, installation_id, sha)
        .await?;
    let mut comment_id = stored_id.or(claimed.comment_id);
    if comment_id.is_none() {
        comment_id = find_marked(state, app, token, owner, name, number).await?;
    }
    if let Some(id) = comment_id {
        match patch_comment(state, app, token, owner, name, id, body).await {
            Ok(()) => {
                state
                    .store
                    .set_github_pr_comment(owner, name, number as i64, id, sha, body)
                    .await?;
                return Ok(());
            }
            Err(e) if is_missing(&e) => {
                state
                    .store
                    .clear_github_pr_comment_id(owner, name, number as i64)
                    .await?;
            }
            Err(e) => return Err(e),
        }
    }
    if let Some(found) = find_marked(state, app, token, owner, name, number).await? {
        patch_comment(state, app, token, owner, name, found, body).await?;
        state
            .store
            .set_github_pr_comment(owner, name, number as i64, found, sha, body)
            .await?;
        return Ok(());
    }
    let id = create_comment(state, app, token, owner, name, number, body).await?;
    // A concurrent create may have landed first. Keep the oldest marked comment.
    if let Some(found) = find_marked(state, app, token, owner, name, number).await?
        && found != id
    {
        patch_comment(state, app, token, owner, name, found, body).await?;
        state
            .store
            .set_github_pr_comment(owner, name, number as i64, found, sha, body)
            .await?;
        return Ok(());
    }
    state
        .store
        .set_github_pr_comment(owner, name, number as i64, id, sha, body)
        .await?;
    Ok(())
}

async fn find_marked(
    state: &AppState,
    app: &GithubApp,
    token: &str,
    owner: &str,
    name: &str,
    number: u64,
) -> anyhow::Result<Option<i64>> {
    let url = format!(
        "{}/repos/{owner}/{name}/issues/{number}/comments?per_page=100",
        app.api_base
    );
    let res = state
        .http
        .get(&url)
        .header("accept", "application/vnd.github+json")
        .header("x-github-api-version", "2022-11-28")
        .header("user-agent", USER_AGENT)
        .timeout(Duration::from_secs(15))
        .bearer_auth(token)
        .send()
        .await?;
    let status = res.status();
    if status.as_u16() == 403 {
        anyhow::bail!("listing pull request comments 403");
    }
    let value: Value = res.json().await.unwrap_or(Value::Null);
    anyhow::ensure!(
        status.is_success(),
        "listing pull request comments {status}: {value}"
    );
    let Some(comments) = value.as_array() else {
        return Ok(None);
    };
    let slug = app.slug(&state.http).await.unwrap_or("");
    let bot = format!("{slug}[bot]");
    Ok(comments.iter().find_map(|c| {
        let marked = c["body"].as_str().is_some_and(|b| b.contains(MARKER));
        let login = c
            .pointer("/user/login")
            .and_then(Value::as_str)
            .unwrap_or("");
        let ours = login.eq_ignore_ascii_case(&bot)
            || c.pointer("/performed_via_github_app/slug")
                .and_then(Value::as_str)
                .is_some_and(|s| s.eq_ignore_ascii_case(slug));
        (marked && ours).then(|| c["id"].as_i64()).flatten()
    }))
}

enum CommentLookup {
    Present,
    Missing,
}

async fn get_comment(
    state: &AppState,
    app: &GithubApp,
    token: &str,
    owner: &str,
    name: &str,
    id: i64,
) -> anyhow::Result<CommentLookup> {
    let url = format!("{}/repos/{owner}/{name}/issues/comments/{id}", app.api_base);
    let res = state
        .http
        .get(&url)
        .header("accept", "application/vnd.github+json")
        .header("x-github-api-version", "2022-11-28")
        .header("user-agent", USER_AGENT)
        .timeout(Duration::from_secs(15))
        .bearer_auth(token)
        .send()
        .await?;
    let status = res.status();
    if status.as_u16() == 403 {
        anyhow::bail!("reading a pull request comment 403");
    }
    if status.as_u16() == 404 {
        return Ok(CommentLookup::Missing);
    }
    anyhow::ensure!(
        status.is_success(),
        "reading a pull request comment {status}"
    );
    Ok(CommentLookup::Present)
}

async fn create_comment(
    state: &AppState,
    app: &GithubApp,
    token: &str,
    owner: &str,
    name: &str,
    number: u64,
    body: &str,
) -> anyhow::Result<i64> {
    let url = format!(
        "{}/repos/{owner}/{name}/issues/{number}/comments",
        app.api_base
    );
    let res = state
        .http
        .post(&url)
        .header("accept", "application/vnd.github+json")
        .header("x-github-api-version", "2022-11-28")
        .header("user-agent", USER_AGENT)
        .timeout(Duration::from_secs(15))
        .bearer_auth(token)
        .json(&json!({ "body": body }))
        .send()
        .await?;
    let status = res.status();
    if status.as_u16() == 403 {
        anyhow::bail!("creating a pull request comment 403");
    }
    let value: Value = res.json().await.unwrap_or(Value::Null);
    anyhow::ensure!(
        status.is_success(),
        "creating a pull request comment {status}: {value}"
    );
    value["id"]
        .as_i64()
        .ok_or_else(|| anyhow::anyhow!("GitHub comment id missing"))
}

async fn patch_comment(
    state: &AppState,
    app: &GithubApp,
    token: &str,
    owner: &str,
    name: &str,
    id: i64,
    body: &str,
) -> anyhow::Result<()> {
    let url = format!("{}/repos/{owner}/{name}/issues/comments/{id}", app.api_base);
    let res = state
        .http
        .patch(&url)
        .header("accept", "application/vnd.github+json")
        .header("x-github-api-version", "2022-11-28")
        .header("user-agent", USER_AGENT)
        .timeout(Duration::from_secs(15))
        .bearer_auth(token)
        .json(&json!({ "body": body }))
        .send()
        .await?;
    let status = res.status();
    if status.as_u16() == 403 {
        anyhow::bail!("updating a pull request comment 403");
    }
    if status.as_u16() == 404 {
        anyhow::bail!("updating a pull request comment 404");
    }
    anyhow::ensure!(
        status.is_success(),
        "updating a pull request comment {status}"
    );
    Ok(())
}

fn is_missing(err: &anyhow::Error) -> bool {
    format!("{err:#}").contains("404")
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Utc;
    use lorx_db::JobStatus;

    fn run(status: &str) -> Run {
        Run {
            id: "r1".into(),
            repo_id: "p1".into(),
            number: 8,
            workflow: "ci".into(),
            trigger: "github".into(),
            trigger_detail: "{}".into(),
            actor_id: None,
            commit_sha: "a1b2c3d4".into(),
            branch: None,
            status: status.into(),
            attempt: 1,
            problems: "[]".into(),
            created_at: Utc::now(),
            started_at: Some(Utc::now()),
            finished_at: Some(Utc::now()),
            keep_going: false,
        }
    }

    fn job(key: &str, status: JobStatus, result: Value) -> RunJob {
        RunJob {
            id: "j1".into(),
            run_id: "r1".into(),
            key: key.into(),
            job: key.into(),
            level: 1,
            needs: vec![],
            spec: "{}".into(),
            labels: vec![],
            status,
            runner_id: None,
            lease_until: None,
            attempt: 1,
            result: result.to_string(),
            created_at: Utc::now(),
            queued_at: None,
            started_at: None,
            finished_at: None,
        }
    }

    #[test]
    fn a_failed_comment_names_the_step_exit_code_and_log() {
        let jobs = [job(
            "test",
            JobStatus::Failed,
            json!({ "steps": [{ "name": "unit", "outcome": "failed", "code": 1 }] }),
        )];
        let body = render(&CommentView {
            sha: "a1b2c3dffff",
            runs: &[run("failed")],
            jobs: &jobs,
            preview: None,
            review: None,
            main_secs: Some(50),
            web: "https://lorx.example",
            lorx_owner: "anna",
            lorx_repo: "app",
        });
        assert!(body.starts_with(MARKER), "{body}");
        assert!(body.contains("a1b2c3d"), "{body}");
        assert!(body.contains("exit code 1"), "{body}");
        assert!(body.contains("/anna/app/actions/runs/8?job=j1"), "{body}");
        assert!(body.contains("main"), "{body}");
    }

    #[test]
    fn a_comment_never_includes_job_error_text() {
        let jobs = [job(
            "test",
            JobStatus::Failed,
            json!({
                "steps": [{ "name": "unit", "outcome": "failed", "code": 1 }],
                "error": "leaked ghs_thisisnotarealtokenvalue"
            }),
        )];
        let body = render(&CommentView {
            sha: "a1b2c3dffff",
            runs: &[run("failed")],
            jobs: &jobs,
            preview: None,
            review: None,
            main_secs: None,
            web: "https://lorx.example",
            lorx_owner: "anna",
            lorx_repo: "app",
        });
        assert!(!body.contains("ghs_thisisnotarealtokenvalue"), "{body}");
        assert!(!body.contains("leaked"), "{body}");
    }

    #[test]
    fn preview_urls_must_be_http_without_credentials() {
        assert!(safe_http_url("https://my-app-pr-42.example.dev").is_some());
        assert!(safe_http_url("javascript:alert(1)").is_none());
        assert!(safe_http_url("https://user:pass@evil.example").is_none());
        let cleaned = safe_http_url(
            "https://my-app-pr-42.example.dev/ok?token=ghs_thisisnotarealtokenvalue#secret",
        )
        .unwrap();
        assert_eq!(cleaned, "https://my-app-pr-42.example.dev/ok");
    }

    #[test]
    fn a_cancelled_comment_is_not_rendered_as_passed() {
        let jobs = [job("lint", JobStatus::Cancelled, json!({}))];
        let body = render(&CommentView {
            sha: "a1b2c3dffff",
            runs: &[run("cancelled")],
            jobs: &jobs,
            preview: None,
            review: None,
            main_secs: None,
            web: "https://lorx.example",
            lorx_owner: "anna",
            lorx_repo: "app",
        });
        assert!(body.contains("cancelled"), "{body}");
        assert!(!body.contains("passed"), "{body}");
    }

    #[test]
    fn step_names_cannot_mention_github_users() {
        let jobs = [job(
            "test",
            JobStatus::Failed,
            json!({ "steps": [{ "name": "@victim", "outcome": "failed", "code": 1 }] }),
        )];
        let body = render(&CommentView {
            sha: "a1b2c3dffff",
            runs: &[run("failed")],
            jobs: &jobs,
            preview: None,
            review: None,
            main_secs: None,
            web: "https://lorx.example",
            lorx_owner: "anna",
            lorx_repo: "app",
        });
        assert!(body.contains("`@victim`"), "{body}");
    }
}
