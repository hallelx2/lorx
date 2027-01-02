//! Checks, commit statuses and deployments that Cloudflare, Vercel and other GitHub Apps
//! already report, stored and shown beside Lorx's own runs. Linear issue keys in a change
//! request or GitHub pull request become links.
//!
//! Reading GitHub is best-effort: a missing permission or a failed request is logged and
//! Lorx's own CI continues.

use lorx_core::Repo;
use lorx_db::{GithubRepoLink, NewGithubDeployment, NewGithubExternalCheck, NewGithubPull};
use serde::Serialize;
use serde_json::Value;
use utoipa::ToSchema;

use crate::{github_app::GithubApp, state::AppState};

/// Prefixes that look like Linear keys (`SHA-256`, `UTF-8`) and are not issues.
const NOT_ISSUES: &[&str] = &[
    "SHA", "UTF", "ISO", "RFC", "HTTP", "HTTPS", "AES", "CRC", "TLS", "SSL", "COVID", "UUID",
    "UTC", "GMT", "IEEE", "ANSI", "ASCII", "MIME", "JSON", "HTML", "CSS", "XML", "YAML", "TOML",
    "SQL", "USB", "PCI", "DDR", "AMD", "ARM", "MD", "RSA", "OIDC", "CORS", "CSRF", "XSS",
];

/// One Linear issue mentioned in a title, body or branch.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ToSchema)]
pub struct LinearIssueOut {
    /// `HAL-1234`
    pub key: String,
    /// `https://linear.app/issue/HAL-1234`
    pub url: String,
}

/// One check or commit status from another GitHub App.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct ExternalCheckOut {
    /// `check_run` or `status`.
    pub kind: String,
    pub name: String,
    /// The GitHub App or status context that reported it.
    pub provider: String,
    pub status: String,
    pub conclusion: Option<String>,
    pub details_url: Option<String>,
    pub html_url: Option<String>,
    pub description: Option<String>,
}

/// One deployment of the commit.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct DeploymentOut {
    pub environment: String,
    pub provider: String,
    pub status: String,
    pub environment_url: Option<String>,
    pub log_url: Option<String>,
}

/// External checks and deployments of one commit.
#[derive(Debug, Clone, Default, Serialize, ToSchema)]
pub struct CommitChecksOut {
    pub checks: Vec<ExternalCheckOut>,
    pub deployments: Vec<DeploymentOut>,
}

/// Linear issue keys in `texts`, in first-seen order, without duplicates.
pub fn linear_issues(texts: &[&str]) -> Vec<LinearIssueOut> {
    let mut out = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    for text in texts {
        for key in keys_in(text) {
            if seen.insert(key.clone()) {
                out.push(LinearIssueOut {
                    url: format!("https://linear.app/issue/{key}"),
                    key,
                });
            }
        }
    }
    out
}

fn keys_in(text: &str) -> Vec<String> {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if !bytes[i].is_ascii_alphabetic() {
            i += 1;
            continue;
        }
        if i > 0 && is_key_char(bytes[i - 1]) {
            i += 1;
            continue;
        }
        let start = i;
        while i < bytes.len() && bytes[i].is_ascii_alphabetic() {
            i += 1;
        }
        let letters = i - start;
        if !(2..=10).contains(&letters) || i >= bytes.len() || bytes[i] != b'-' {
            continue;
        }
        i += 1;
        let digits_at = i;
        while i < bytes.len() && bytes[i].is_ascii_digit() {
            i += 1;
        }
        if i == digits_at {
            continue;
        }
        if i < bytes.len() && is_key_char(bytes[i]) {
            continue;
        }
        let prefix = text[start..start + letters].to_ascii_uppercase();
        if NOT_ISSUES.iter().any(|p| *p == prefix) {
            continue;
        }
        let number = &text[digits_at..i];
        if number.starts_with('0') && number.len() > 1 {
            continue;
        }
        out.push(format!("{prefix}-{number}"));
    }
    out
}

fn is_key_char(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

/// Query keys that would put a secret on a rendered check or deployment link.
const SECRET_QUERY: &[&str] = &[
    "access_token",
    "api_key",
    "apikey",
    "auth",
    "authorization",
    "client_secret",
    "key",
    "password",
    "refresh_token",
    "secret",
    "sig",
    "signature",
    "token",
    "x-amz-credential",
    "x-amz-security-token",
    "x-amz-signature",
];

/// Keeps an `http` or `https` URL with a host and no userinfo or secret query keys.
/// Anything else is dropped so a webhook cannot plant a `javascript:` link or a credential.
pub fn safe_url(url: Option<&str>) -> Option<String> {
    let url = url?.trim();
    if url.is_empty() || url.len() > 2000 {
        return None;
    }
    let parsed = url::Url::parse(url).ok()?;
    if parsed.scheme() != "http" && parsed.scheme() != "https" {
        return None;
    }
    parsed.host_str()?;
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return None;
    }
    if parsed.query_pairs().any(|(k, _)| {
        SECRET_QUERY
            .iter()
            .any(|secret| k.eq_ignore_ascii_case(secret))
    }) {
        return None;
    }
    Some(url.to_owned())
}

fn our_app_id(state: &AppState) -> Option<i64> {
    state
        .github_app
        .as_ref()
        .and_then(|a| a.app_id.parse().ok())
}

fn is_lorx_check(state: &AppState, check: &Value) -> bool {
    if let (Some(ours), Some(id)) = (
        our_app_id(state),
        check.pointer("/app/id").and_then(Value::as_i64),
    ) && ours == id
    {
        return true;
    }
    check["name"]
        .as_str()
        .is_some_and(|n| n == "Lorx" || n.starts_with("Lorx /"))
}

fn is_lorx_status(context: &str) -> bool {
    context == "Lorx" || context.starts_with("Lorx /")
}

/// Reads GitHub for this commit and stores what other Apps reported. Failures are logged.
pub async fn refresh_commit(state: &AppState, repo: &Repo, link: &GithubRepoLink, sha: &str) {
    if let Err(e) = refresh_commit_inner(state, repo, link, sha).await {
        tracing::warn!(
            error = %e,
            repo = %repo.id,
            sha,
            "reading GitHub checks and deployments failed"
        );
    }
}

async fn refresh_commit_inner(
    state: &AppState,
    repo: &Repo,
    link: &GithubRepoLink,
    sha: &str,
) -> anyhow::Result<()> {
    let Some(app) = state.github_app.as_ref() else {
        return Ok(());
    };
    let token = app
        .installation_token(&state.http, link.installation_id)
        .await?;
    fetch_check_runs(state, app, &token, repo, link, sha).await?;
    fetch_statuses(state, app, &token, repo, link, sha).await?;
    fetch_deployments(state, app, &token, repo, link, sha).await?;
    Ok(())
}

async fn fetch_check_runs(
    state: &AppState,
    app: &GithubApp,
    token: &str,
    repo: &Repo,
    link: &GithubRepoLink,
    sha: &str,
) -> anyhow::Result<()> {
    let path = format!(
        "/repos/{}/{}/commits/{sha}/check-runs?per_page=100",
        link.github_owner, link.github_name
    );
    let Some(body) = app.get(&state.http, token, &path).await? else {
        return Ok(());
    };
    let Some(runs) = body["check_runs"].as_array() else {
        return Ok(());
    };
    for check in runs {
        ingest_check_run(state, repo, check).await?;
    }
    Ok(())
}

async fn fetch_statuses(
    state: &AppState,
    app: &GithubApp,
    token: &str,
    repo: &Repo,
    link: &GithubRepoLink,
    sha: &str,
) -> anyhow::Result<()> {
    let path = format!(
        "/repos/{}/{}/commits/{sha}/statuses?per_page=100",
        link.github_owner, link.github_name
    );
    let Some(body) = app.get(&state.http, token, &path).await? else {
        return Ok(());
    };
    let Some(statuses) = body.as_array() else {
        return Ok(());
    };
    for status in statuses {
        ingest_status_value(state, repo, sha, status).await?;
    }
    Ok(())
}

async fn fetch_deployments(
    state: &AppState,
    app: &GithubApp,
    token: &str,
    repo: &Repo,
    link: &GithubRepoLink,
    sha: &str,
) -> anyhow::Result<()> {
    let path = format!(
        "/repos/{}/{}/deployments?sha={sha}&per_page=100",
        link.github_owner, link.github_name
    );
    let Some(body) = app.get(&state.http, token, &path).await? else {
        return Ok(());
    };
    let Some(deployments) = body.as_array() else {
        return Ok(());
    };
    for deployment in deployments {
        ingest_deployment_value(state, app, token, repo, link, deployment).await?;
    }
    Ok(())
}

async fn ingest_check_run(state: &AppState, repo: &Repo, check: &Value) -> anyhow::Result<()> {
    if is_lorx_check(state, check) {
        return Ok(());
    }
    let Some(id) = check["id"].as_i64() else {
        return Ok(());
    };
    if state.store.github_check_by_github_id(id).await?.is_some() {
        return Ok(());
    }
    let Some(sha) = check["head_sha"].as_str() else {
        return Ok(());
    };
    let name = check["name"].as_str().unwrap_or("check");
    let provider = check
        .pointer("/app/name")
        .or_else(|| check.pointer("/app/slug"))
        .and_then(Value::as_str)
        .unwrap_or(name);
    let details = safe_url(check["details_url"].as_str());
    let html = safe_url(check["html_url"].as_str());
    state
        .store
        .put_github_external_check(NewGithubExternalCheck {
            repo_id: &repo.id,
            head_sha: sha,
            kind: "check_run",
            external_id: id,
            name,
            provider,
            status: check["status"].as_str().unwrap_or("queued"),
            conclusion: check["conclusion"].as_str(),
            details_url: details.as_deref(),
            html_url: html.as_deref(),
            description: check
                .pointer("/output/title")
                .or_else(|| check.pointer("/output/summary"))
                .and_then(Value::as_str),
        })
        .await?;
    Ok(())
}

async fn ingest_status_value(
    state: &AppState,
    repo: &Repo,
    sha: &str,
    status: &Value,
) -> anyhow::Result<()> {
    let context = status["context"].as_str().unwrap_or("status");
    if is_lorx_status(context) {
        return Ok(());
    }
    let id = status["id"].as_i64().unwrap_or(0);
    if id == 0 {
        return Ok(());
    }
    let target = safe_url(status["target_url"].as_str());
    let state_name = status["state"].as_str().unwrap_or("pending");
    let (st, conclusion) = match state_name {
        "success" => ("completed", Some("success")),
        "failure" | "error" => ("completed", Some("failure")),
        "pending" => ("in_progress", None),
        other => (other, None),
    };
    state
        .store
        .put_github_external_check(NewGithubExternalCheck {
            repo_id: &repo.id,
            head_sha: sha,
            kind: "status",
            external_id: id,
            name: context,
            provider: context,
            status: st,
            conclusion,
            details_url: target.as_deref(),
            html_url: target.as_deref(),
            description: status["description"].as_str(),
        })
        .await?;
    Ok(())
}

async fn ingest_deployment_value(
    state: &AppState,
    app: &GithubApp,
    token: &str,
    repo: &Repo,
    link: &GithubRepoLink,
    deployment: &Value,
) -> anyhow::Result<()> {
    let Some(id) = deployment["id"].as_i64() else {
        return Ok(());
    };
    let Some(sha) = deployment["sha"].as_str() else {
        return Ok(());
    };
    let environment = deployment["environment"].as_str().unwrap_or("deployment");
    let provider = deployment
        .pointer("/creator/login")
        .and_then(Value::as_str)
        .unwrap_or("github");
    let path = format!(
        "/repos/{}/{}/deployments/{id}/statuses?per_page=1",
        link.github_owner, link.github_name
    );
    let latest = app.get(&state.http, token, &path).await?;
    let status_node = latest
        .as_ref()
        .and_then(Value::as_array)
        .and_then(|a| a.first());
    let status = status_node
        .and_then(|s| s["state"].as_str())
        .unwrap_or("pending");
    let environment_url = safe_url(
        status_node
            .and_then(|s| s["environment_url"].as_str())
            .or_else(|| status_node.and_then(|s| s["target_url"].as_str())),
    );
    let log_url = safe_url(status_node.and_then(|s| s["log_url"].as_str()));
    state
        .store
        .put_github_deployment(NewGithubDeployment {
            repo_id: &repo.id,
            head_sha: sha,
            deployment_id: id,
            environment,
            provider,
            status,
            environment_url: environment_url.as_deref(),
            log_url: log_url.as_deref(),
        })
        .await?;
    Ok(())
}

/// Handles `check_run` events from other Apps. Lorx's own re-runs stay in `github_app`.
pub async fn handle_check_run(state: &AppState, payload: &str) -> anyhow::Result<()> {
    let payload: Value = serde_json::from_str(payload)?;
    let Some((repo, _)) = crate::github_app::linked_repo(state, &payload).await? else {
        return Ok(());
    };
    ingest_check_run(state, &repo, &payload["check_run"]).await
}

/// Handles GitHub `status` events.
pub async fn handle_status(state: &AppState, payload: &str) -> anyhow::Result<()> {
    let payload: Value = serde_json::from_str(payload)?;
    let Some((repo, _)) = crate::github_app::linked_repo(state, &payload).await? else {
        return Ok(());
    };
    let Some(sha) = payload["sha"].as_str() else {
        return Ok(());
    };
    ingest_status_value(state, &repo, sha, &payload).await
}

/// Handles `deployment` events.
pub async fn handle_deployment(state: &AppState, payload: &str) -> anyhow::Result<()> {
    let payload: Value = serde_json::from_str(payload)?;
    let Some((repo, link)) = crate::github_app::linked_repo(state, &payload).await? else {
        return Ok(());
    };
    let Some(app) = state.github_app.as_ref() else {
        return Ok(());
    };
    let token = app
        .installation_token(&state.http, link.installation_id)
        .await?;
    ingest_deployment_value(state, app, &token, &repo, &link, &payload["deployment"]).await
}

/// Handles `deployment_status` events.
pub async fn handle_deployment_status(state: &AppState, payload: &str) -> anyhow::Result<()> {
    let payload: Value = serde_json::from_str(payload)?;
    let Some((repo, _)) = crate::github_app::linked_repo(state, &payload).await? else {
        return Ok(());
    };
    let deployment = &payload["deployment"];
    let status = &payload["deployment_status"];
    let Some(id) = deployment["id"].as_i64() else {
        return Ok(());
    };
    let Some(sha) = deployment["sha"]
        .as_str()
        .or_else(|| status["sha"].as_str())
    else {
        return Ok(());
    };
    let environment = deployment["environment"]
        .as_str()
        .or_else(|| status["environment"].as_str())
        .unwrap_or("deployment");
    let provider = deployment
        .pointer("/creator/login")
        .or_else(|| status.pointer("/creator/login"))
        .and_then(Value::as_str)
        .unwrap_or("github");
    let environment_url = safe_url(
        status["environment_url"]
            .as_str()
            .or_else(|| status["target_url"].as_str()),
    );
    let log_url = safe_url(status["log_url"].as_str());
    state
        .store
        .put_github_deployment(NewGithubDeployment {
            repo_id: &repo.id,
            head_sha: sha,
            deployment_id: id,
            environment,
            provider,
            status: status["state"].as_str().unwrap_or("pending"),
            environment_url: environment_url.as_deref(),
            log_url: log_url.as_deref(),
        })
        .await?;
    Ok(())
}

/// Stores a GitHub pull request's title, body and branch.
pub async fn remember_pull(state: &AppState, repo: &Repo, payload: &Value) -> anyhow::Result<()> {
    let Some(number) = payload["number"]
        .as_i64()
        .or_else(|| payload["pull_request"]["number"].as_i64())
    else {
        return Ok(());
    };
    let title = payload["pull_request"]["title"].as_str().unwrap_or("");
    let body = payload["pull_request"]["body"].as_str().unwrap_or("");
    let head_ref = payload["pull_request"]["head"]["ref"]
        .as_str()
        .unwrap_or("");
    let head_sha = payload["pull_request"]["head"]["sha"]
        .as_str()
        .unwrap_or("");
    state
        .store
        .put_github_pull(NewGithubPull {
            repo_id: &repo.id,
            number,
            title,
            body,
            head_ref,
            head_sha,
        })
        .await?;
    Ok(())
}

/// Stored checks and deployments of `sha`. Empty when nothing was read.
pub async fn report(state: &AppState, repo_id: &str, sha: &str) -> CommitChecksOut {
    let checks = state
        .store
        .github_external_checks(repo_id, sha)
        .await
        .unwrap_or_default()
        .into_iter()
        .map(|c| ExternalCheckOut {
            kind: c.kind,
            name: c.name,
            provider: c.provider,
            status: c.status,
            conclusion: c.conclusion,
            details_url: c.details_url,
            html_url: c.html_url,
            description: c.description,
        })
        .collect();
    let deployments = state
        .store
        .github_deployments(repo_id, sha)
        .await
        .unwrap_or_default()
        .into_iter()
        .map(|d| DeploymentOut {
            environment: d.environment,
            provider: d.provider,
            status: d.status,
            environment_url: d.environment_url,
            log_url: d.log_url,
        })
        .collect();
    CommitChecksOut {
        checks,
        deployments,
    }
}

/// Linear issues named on a GitHub pull request, if Lorx stored it.
pub async fn pull_linear_issues(
    state: &AppState,
    repo_id: &str,
    number: i64,
) -> Vec<LinearIssueOut> {
    match state.store.github_pull(repo_id, number).await {
        Ok(Some(p)) => linear_issues(&[&p.title, &p.body, &p.head_ref]),
        _ => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn linear_keys_are_found_and_lookalikes_are_not() {
        let found = linear_issues(&[
            "HAL-1234 show preview",
            "Fixes HAL-99. Not SHA-256, UTF-8, ISO-8601 or HTTP-404.",
            "hal-1234-preview",
        ]);
        let keys: Vec<_> = found.iter().map(|i| i.key.as_str()).collect();
        assert_eq!(keys, ["HAL-1234", "HAL-99"]);
        assert_eq!(found[0].url, "https://linear.app/issue/HAL-1234");
    }

    #[test]
    fn only_http_urls_are_kept() {
        assert_eq!(
            safe_url(Some("https://vercel.example/x")).as_deref(),
            Some("https://vercel.example/x")
        );
        assert!(safe_url(Some("javascript:alert(1)")).is_none());
        assert!(safe_url(Some("")).is_none());
    }

    #[test]
    fn urls_with_credentials_or_secret_query_params_are_dropped() {
        assert!(safe_url(Some("https://user:token@host.example/deploy")).is_none());
        assert!(safe_url(Some("https://user@host.example/deploy")).is_none());
        assert!(safe_url(Some("http://token@host.example/x")).is_none());
        assert!(safe_url(Some("HTTPS://User:Pass@Host.example/x")).is_none());
        assert!(safe_url(Some("https://host.example/x?access_token=secret")).is_none());
        assert!(safe_url(Some("https://host.example/x?token=abc&ok=1")).is_none());
        assert!(safe_url(Some("ftp://host.example/x")).is_none());
        assert_eq!(
            safe_url(Some("https://host.example/x?sha=abc")).as_deref(),
            Some("https://host.example/x?sha=abc")
        );
    }
}
