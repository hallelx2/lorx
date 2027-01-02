//! GitHub App → Lorx CI bridge: installation tokens, fetching a GitHub commit into a linked
//! Lorx repository, starting CI, and reporting Check Runs back to GitHub.
//!
//! Off unless `[github_app]` is configured. Webhook deliveries are stored first and handled
//! here, including after a restart, so GitHub can be answered quickly and a crash cannot
//! drop a push.

use std::{collections::HashMap, sync::Arc, time::Duration};

use chrono::Utc;
use hmac::{Hmac, KeyInit, Mac};
use jsonwebtoken::{Algorithm, EncodingKey, Header};
use lorx_actions::Trigger;
use lorx_core::Event;
use lorx_db::{
    DeliveryClaim, GithubRepoLink, Identity, JobStatus, NewGithubCheckRun, NewGithubInstallation,
    Run, RunJob,
};
use serde::Serialize;
use serde_json::{Value, json};
use sha2::Sha256;
use tokio::sync::{Mutex, Notify, OnceCell};

use crate::{actions, config::GitHubAppConfig, git, state::AppState};

const CONSUMER: &str = "github_checks";
const ATTEMPTS: u32 = 5;
const USER_AGENT: &str = concat!("lorx/", env!("CARGO_PKG_VERSION"));

fn backoff(state: &AppState, attempt: u32) -> Duration {
    if state
        .config
        .github_app
        .as_ref()
        .is_some_and(|c| c.fast_retry)
    {
        Duration::from_millis(20)
    } else {
        match attempt {
            1 => Duration::from_secs(15),
            2 => Duration::from_secs(45),
            3 => Duration::from_secs(120),
            4 => Duration::from_secs(300),
            _ => Duration::from_secs(600),
        }
    }
}

fn safe_reason(err: &anyhow::Error) -> String {
    let mut text = format!("{err:#}");
    for prefix in ["ghs_", "ghu_", "ghp_", "gho_", "github_pat_"] {
        while let Some(at) = text.find(prefix) {
            let end = text[at..]
                .find(|c: char| !c.is_ascii_alphanumeric() && c != '_')
                .map(|n| at + n)
                .unwrap_or(text.len());
            text.replace_range(at..end, "***");
        }
    }
    text.chars().filter(|c| !c.is_control()).take(300).collect()
}

/// Tells GitHub that Lorx could not start CI for this delivery.
async fn notice_failed_start(
    state: &AppState,
    event: &str,
    payload: &str,
    reason: &str,
) -> anyhow::Result<()> {
    if event != "push" && event != "pull_request" {
        return Ok(());
    }
    let payload: Value = serde_json::from_str(payload)?;
    let Some((repo, link)) = linked(state, &payload).await? else {
        return Ok(());
    };
    let sha = payload["after"]
        .as_str()
        .or_else(|| payload["pull_request"]["head"]["sha"].as_str())
        .filter(|s| !is_zero(s));
    let Some(sha) = sha else {
        return Ok(());
    };
    let app = state
        .github_app
        .as_ref()
        .ok_or_else(|| anyhow::anyhow!("GitHub App is not configured"))?;
    let token = app
        .installation_token(&state.http, link.installation_id)
        .await?;
    let summary = format!("Lorx could not start a run for this commit. {reason}");
    let details = format!(
        "{}/{}/{}/settings/github",
        state.config.web_base(),
        repo.owner_username,
        repo.name
    );
    let body = json!({
        "name": "Lorx",
        "head_sha": sha,
        "status": "completed",
        "conclusion": "failure",
        "completed_at": Utc::now().to_rfc3339(),
        "details_url": details,
        "output": {
            "title": "Lorx could not start",
            "summary": summary,
        }
    });
    let url = format!(
        "{}/repos/{}/{}/check-runs",
        app.api_base, link.github_owner, link.github_name
    );
    let res = state
        .http
        .post(&url)
        .header("accept", "application/vnd.github+json")
        .header("x-github-api-version", "2022-11-28")
        .header("user-agent", USER_AGENT)
        .bearer_auth(token)
        .json(&body)
        .send()
        .await?;
    anyhow::ensure!(
        res.status().is_success(),
        "GitHub refused the failed check: {}",
        res.status()
    );
    Ok(())
}

/// A retry that starts CI must not leave the "could not start" check failing the commit.
async fn clear_failed_start(state: &AppState, event: &str, payload: &str) -> anyhow::Result<()> {
    if event != "push" && event != "pull_request" {
        return Ok(());
    }
    let payload: Value = serde_json::from_str(payload)?;
    let Some((_, link)) = linked(state, &payload).await? else {
        return Ok(());
    };
    let sha = payload["after"]
        .as_str()
        .or_else(|| payload["pull_request"]["head"]["sha"].as_str())
        .filter(|s| !is_zero(s));
    let Some(sha) = sha else {
        return Ok(());
    };
    let app = state
        .github_app
        .as_ref()
        .ok_or_else(|| anyhow::anyhow!("GitHub App is not configured"))?;
    let token = app
        .installation_token(&state.http, link.installation_id)
        .await?;
    let url = format!(
        "{}/repos/{}/{}/commits/{sha}/check-runs?check_name=Lorx",
        app.api_base, link.github_owner, link.github_name
    );
    let res = state
        .http
        .get(&url)
        .header("accept", "application/vnd.github+json")
        .header("x-github-api-version", "2022-11-28")
        .header("user-agent", USER_AGENT)
        .bearer_auth(&token)
        .send()
        .await?;
    anyhow::ensure!(res.status().is_success(), "GitHub refused to list checks");
    let body: Value = res.json().await?;
    let Some(checks) = body["check_runs"].as_array() else {
        return Ok(());
    };
    for check in checks {
        let summary = check["output"]["summary"].as_str().unwrap_or("");
        if !summary.contains("Lorx could not start") {
            continue;
        }
        let Some(id) = check["id"].as_i64() else {
            continue;
        };
        let patch = format!(
            "{}/repos/{}/{}/check-runs/{id}",
            app.api_base, link.github_owner, link.github_name
        );
        let res = state
            .http
            .patch(&patch)
            .header("accept", "application/vnd.github+json")
            .header("x-github-api-version", "2022-11-28")
            .header("user-agent", USER_AGENT)
            .bearer_auth(&token)
            .json(&json!({
                "status": "completed",
                "conclusion": "success",
                "completed_at": Utc::now().to_rfc3339(),
                "output": {
                    "title": "Lorx started",
                    "summary": "A retry started CI for this commit.",
                }
            }))
            .send()
            .await?;
        anyhow::ensure!(
            res.status().is_success(),
            "GitHub refused to clear the failed check"
        );
    }
    Ok(())
}

/// Loaded GitHub App credentials. Absent when the feature is off.
pub struct GithubApp {
    pub api_base: String,
    pub git_base: String,
    pub webhook_secret: String,
    pub app_id: String,
    key: EncodingKey,
    tokens: Mutex<HashMap<i64, CachedToken>>,
    page: OnceCell<String>,
    slug: OnceCell<String>,
    wake: Notify,
}

/// A repository an installation can read, as GitHub describes it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GithubRepo {
    pub owner: String,
    pub name: String,
    pub private: bool,
    pub archived: bool,
    pub default_branch: String,
}

fn github_repo(v: &Value) -> Option<GithubRepo> {
    Some(GithubRepo {
        owner: v.pointer("/owner/login")?.as_str()?.to_owned(),
        name: v["name"].as_str()?.to_owned(),
        private: v["private"].as_bool().unwrap_or(true),
        archived: v["archived"].as_bool().unwrap_or(false),
        default_branch: v["default_branch"].as_str().unwrap_or("main").to_owned(),
    })
}

fn installation(v: &Value) -> anyhow::Result<NewGithubInstallation> {
    let missing = || anyhow::anyhow!("GitHub installation is missing its id or account");
    Ok(NewGithubInstallation {
        installation_id: v["id"].as_i64().ok_or_else(missing)?,
        account_id: v
            .pointer("/account/id")
            .and_then(Value::as_i64)
            .ok_or_else(missing)?,
        account_login: v
            .pointer("/account/login")
            .and_then(Value::as_str)
            .ok_or_else(missing)?
            .to_owned(),
        account_type: v
            .pointer("/account/type")
            .and_then(Value::as_str)
            .unwrap_or("User")
            .to_owned(),
        suspended_at: v["suspended_at"]
            .as_str()
            .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
            .map(|t| t.with_timezone(&Utc)),
    })
}

struct CachedToken {
    token: String,
    expires_at: chrono::DateTime<Utc>,
}

#[derive(Serialize)]
struct AppClaims {
    iat: i64,
    exp: i64,
    iss: String,
}

impl GithubApp {
    /// Loads the App from config: reads the private key and refuses a key that cannot sign.
    pub fn load(cfg: &GitHubAppConfig) -> anyhow::Result<Self> {
        let pem = match (&cfg.private_key, &cfg.private_key_file) {
            (Some(pem), _) if !pem.trim().is_empty() => pem.replace("\\n", "\n"),
            (_, Some(path)) => std::fs::read_to_string(path).map_err(|e| {
                anyhow::anyhow!("github_app.private_key_file {}: {e}", path.display())
            })?,
            _ => anyhow::bail!("github_app needs private_key or private_key_file"),
        };
        anyhow::ensure!(!cfg.app_id.trim().is_empty(), "github_app.app_id is empty");
        anyhow::ensure!(
            !cfg.webhook_secret.is_empty(),
            "github_app.webhook_secret is empty"
        );
        let key = EncodingKey::from_rsa_pem(pem.as_bytes())
            .map_err(|e| anyhow::anyhow!("github_app private key: {e}"))?;
        Ok(Self {
            api_base: cfg.api_base.trim_end_matches('/').to_owned(),
            git_base: cfg.git_base.trim_end_matches('/').to_owned(),
            webhook_secret: cfg.webhook_secret.clone(),
            app_id: cfg.app_id.clone(),
            key,
            tokens: Mutex::new(HashMap::new()),
            page: OnceCell::new(),
            slug: OnceCell::new(),
            wake: Notify::new(),
        })
    }

    fn jwt(&self) -> anyhow::Result<String> {
        let now = Utc::now().timestamp();
        let claims = AppClaims {
            iat: now - 60,
            exp: now + 540,
            iss: self.app_id.clone(),
        };
        Ok(jsonwebtoken::encode(
            &Header::new(Algorithm::RS256),
            &claims,
            &self.key,
        )?)
    }

    /// `GET` on GitHub's API. `None` when GitHub answers 404; any other failure is an error.
    pub(crate) async fn get(
        &self,
        http: &reqwest::Client,
        bearer: &str,
        path: &str,
    ) -> anyhow::Result<Option<Value>> {
        let res = http
            .get(format!("{}{path}", self.api_base))
            .header("accept", "application/vnd.github+json")
            .header("x-github-api-version", "2022-11-28")
            .header("user-agent", USER_AGENT)
            .timeout(Duration::from_secs(15))
            .bearer_auth(bearer)
            .send()
            .await?;
        let status = res.status();
        if status == reqwest::StatusCode::NOT_FOUND {
            return Ok(None);
        }
        let body: Value = res.json().await.unwrap_or(Value::Null);
        anyhow::ensure!(status.is_success(), "GitHub {path} {status}: {body}");
        Ok(Some(body))
    }

    /// The App's own page on GitHub, where people install it.
    pub async fn page(&self, http: &reqwest::Client) -> anyhow::Result<&str> {
        self.page
            .get_or_try_init(|| async {
                let app = self
                    .get(http, &self.jwt()?, "/app")
                    .await?
                    .ok_or_else(|| anyhow::anyhow!("GitHub does not know this App"))?;
                app["html_url"]
                    .as_str()
                    .map(|u| u.trim_end_matches('/').to_owned())
                    .ok_or_else(|| anyhow::anyhow!("GitHub App page missing"))
            })
            .await
            .map(String::as_str)
    }

    /// The App's slug, used to recognise comments this App wrote (`slug[bot]`).
    pub async fn slug(&self, http: &reqwest::Client) -> anyhow::Result<&str> {
        self.slug
            .get_or_try_init(|| async {
                let app = self
                    .get(http, &self.jwt()?, "/app")
                    .await?
                    .ok_or_else(|| anyhow::anyhow!("GitHub does not know this App"))?;
                app["slug"]
                    .as_str()
                    .map(str::to_owned)
                    .ok_or_else(|| anyhow::anyhow!("GitHub App slug missing"))
            })
            .await
            .map(String::as_str)
    }

    /// An installation, or `None` when it does not exist or was removed.
    pub async fn installation(
        &self,
        http: &reqwest::Client,
        installation_id: i64,
    ) -> anyhow::Result<Option<NewGithubInstallation>> {
        let path = format!("/app/installations/{installation_id}");
        let found = self.get(http, &self.jwt()?, &path).await?;
        found.as_ref().map(installation).transpose()
    }

    /// The installation on a person's own GitHub account, if there is one.
    pub async fn installation_for_user(
        &self,
        http: &reqwest::Client,
        login: &str,
    ) -> anyhow::Result<Option<NewGithubInstallation>> {
        let path = format!("/users/{}/installation", query_escape(login));
        let found = self.get(http, &self.jwt()?, &path).await?;
        found.as_ref().map(installation).transpose()
    }

    /// One page of the repositories an installation can read, and how many there are in all.
    pub async fn installation_repos(
        &self,
        http: &reqwest::Client,
        installation_id: i64,
        page: u32,
        per_page: u32,
    ) -> anyhow::Result<(Vec<GithubRepo>, u64)> {
        let token = self.installation_token(http, installation_id).await?;
        let path = format!("/installation/repositories?per_page={per_page}&page={page}");
        let body = self
            .get(http, &token, &path)
            .await?
            .ok_or_else(|| anyhow::anyhow!("GitHub installation has no repository list"))?;
        let repos = body["repositories"]
            .as_array()
            .map(|a| a.iter().filter_map(github_repo).collect())
            .unwrap_or_default();
        Ok((repos, body["total_count"].as_u64().unwrap_or(0)))
    }

    /// One repository, read through its installation.
    pub async fn repo(
        &self,
        http: &reqwest::Client,
        installation_id: i64,
        owner: &str,
        name: &str,
    ) -> anyhow::Result<Option<GithubRepo>> {
        let token = self.installation_token(http, installation_id).await?;
        let found = self
            .get(http, &token, &format!("/repos/{owner}/{name}"))
            .await?;
        Ok(found.as_ref().and_then(github_repo))
    }

    /// Whether the GitHub account behind `identity` administers `owner/name`. The answer must
    /// be about the same numeric account: a login can be renamed and taken by someone else.
    pub async fn is_admin(
        &self,
        http: &reqwest::Client,
        installation_id: i64,
        owner: &str,
        name: &str,
        identity: &Identity,
    ) -> anyhow::Result<bool> {
        let token = self.installation_token(http, installation_id).await?;
        let path = format!(
            "/repos/{owner}/{name}/collaborators/{}/permission",
            query_escape(&identity.login)
        );
        let Some(body) = self.get(http, &token, &path).await? else {
            return Ok(false);
        };
        let same = body
            .pointer("/user/id")
            .and_then(Value::as_u64)
            .is_some_and(|id| id.to_string() == identity.provider_user_id);
        Ok(same && body["permission"] == "admin")
    }

    /// Forgets the cached token of an installation whose access changed.
    async fn drop_token(&self, installation_id: i64) {
        self.tokens.lock().await.remove(&installation_id);
    }

    /// An installation access token, cached until a minute before it expires.
    pub async fn installation_token(
        &self,
        http: &reqwest::Client,
        installation_id: i64,
    ) -> anyhow::Result<String> {
        {
            let cache = self.tokens.lock().await;
            if let Some(cached) = cache.get(&installation_id)
                && cached.expires_at > Utc::now() + chrono::Duration::seconds(60)
            {
                return Ok(cached.token.clone());
            }
        }
        let jwt = self.jwt()?;
        let url = format!(
            "{}/app/installations/{installation_id}/access_tokens",
            self.api_base
        );
        let res = http
            .post(&url)
            .header("accept", "application/vnd.github+json")
            .header("x-github-api-version", "2022-11-28")
            .header("user-agent", USER_AGENT)
            .bearer_auth(jwt)
            .send()
            .await?;
        let status = res.status();
        let body: Value = res.json().await.unwrap_or(Value::Null);
        anyhow::ensure!(
            status.is_success(),
            "GitHub installation token {status}: {body}"
        );
        let token = body["token"]
            .as_str()
            .ok_or_else(|| anyhow::anyhow!("GitHub installation token missing"))?
            .to_owned();
        let expires_at = body["expires_at"]
            .as_str()
            .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
            .map(|t| t.with_timezone(&Utc))
            .unwrap_or_else(|| Utc::now() + chrono::Duration::minutes(50));
        self.tokens.lock().await.insert(
            installation_id,
            CachedToken {
                token: token.clone(),
                expires_at,
            },
        );
        Ok(token)
    }

    /// The installation of this App that covers `owner/name`, or `None` when none does.
    pub async fn installation_for_repo(
        &self,
        http: &reqwest::Client,
        owner: &str,
        name: &str,
    ) -> anyhow::Result<Option<i64>> {
        let jwt = self.jwt()?;
        let path = format!("/repos/{owner}/{name}/installation");
        match self.get(http, &jwt, &path).await? {
            Some(body) => body["id"]
                .as_i64()
                .map(Some)
                .ok_or_else(|| anyhow::anyhow!("GitHub installation id missing")),
            None => Ok(None),
        }
    }

    pub fn notify(&self) {
        self.wake.notify_waiters();
    }
}

/// Whether `X-Hub-Signature-256` matches `body` under `secret`. Missing, truncated or
/// wrong signatures fail; the comparison is constant-time.
pub fn verify_signature(secret: &str, body: &[u8], header: Option<&str>) -> bool {
    let Some(header) = header else {
        return false;
    };
    let Some(hex) = header.strip_prefix("sha256=") else {
        return false;
    };
    let Ok(expected) = hex::decode(hex) else {
        return false;
    };
    let Ok(mut mac) = Hmac::<Sha256>::new_from_slice(secret.as_bytes()) else {
        return false;
    };
    mac.update(body);
    mac.verify_slice(&expected).is_ok()
}

/// HMAC-SHA256 of `body` as GitHub sends it: `sha256=` plus lowercase hex.
pub fn sign_body(secret: &str, body: &[u8]) -> String {
    let mut mac = Hmac::<Sha256>::new_from_slice(secret.as_bytes()).expect("hmac key");
    mac.update(body);
    format!("sha256={}", hex::encode(mac.finalize().into_bytes()))
}

/// GitHub Check Run `status` and `conclusion` for a Lorx run status.
pub fn check_state(status: &str) -> (&'static str, Option<&'static str>) {
    match status {
        "queued" => ("queued", None),
        "running" => ("in_progress", None),
        "passed" => ("completed", Some("success")),
        "failed" | "error" => ("completed", Some("failure")),
        "cancelled" => ("completed", Some("cancelled")),
        "timed_out" => ("completed", Some("timed_out")),
        _ => ("queued", None),
    }
}

fn check_name(workflow: &str) -> String {
    format!("Lorx / {workflow}")
}

fn query_escape(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char);
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// Starts webhook processing and the Check Run consumer. Does nothing when the App is off,
/// so an unconfigured deployment runs the same background work as before.
pub async fn spawn(state: AppState) -> anyhow::Result<()> {
    if state.github_app.is_none() {
        return Ok(());
    }
    // Hide every linked repository before SSH or HTTP can read it, then copy GitHub's
    // answer. A repository stays private until that copy confirms it is public.
    hide_linked(&state).await?;
    sync_linked_visibility(&state).await?;
    tokio::spawn(delivery_loop(state.clone()));
    tokio::spawn(check_loop(state.clone()));
    tokio::spawn(visibility_loop(state));
    Ok(())
}

/// Makes every linked repository private. Used before the first visibility copy.
async fn hide_linked(state: &AppState) -> anyhow::Result<()> {
    let links = state.store.github_links().await?;
    for link in links {
        hide_repo(state, &link.repo_id).await?;
    }
    Ok(())
}

/// Sets a repository private while holding its visibility lock.
pub(crate) async fn hide_repo(state: &AppState, repo_id: &str) -> anyhow::Result<()> {
    let lock = state.visibility_lock(repo_id).await;
    let _guard = lock.lock().await;
    write_private(state, repo_id).await
}

/// Hides the repository only when the failed link is still the one stored, and no newer
/// visibility copy has confirmed it since `seen`.
pub(crate) async fn hide_if_current(
    state: &AppState,
    repo_id: &str,
    owner: &str,
    name: &str,
    seen: u64,
) -> anyhow::Result<()> {
    let lock = state.visibility_lock(repo_id).await;
    let _guard = lock.lock().await;
    if state.visibility_epoch(repo_id) != seen {
        return Ok(());
    }
    let Some(current) = state.store.github_link_by_repo(repo_id).await? else {
        return Ok(());
    };
    if !current.github_owner.eq_ignore_ascii_case(owner)
        || !current.github_name.eq_ignore_ascii_case(name)
    {
        return Ok(());
    }
    write_private(state, repo_id).await
}

/// Marks the repository unconfirmed before the write, so a failed write still hides it.
pub(crate) async fn write_private(state: &AppState, repo_id: &str) -> anyhow::Result<()> {
    state.hold_visibility_unconfirmed(repo_id);
    if state.take_visibility_write_failure() {
        anyhow::bail!("visibility write failed");
    }
    state
        .store
        .set_repo_visibility(repo_id, lorx_core::Visibility::Private)
        .await?;
    state.clear_visibility_unconfirmed(repo_id);
    Ok(())
}

fn same_link(current: &GithubRepoLink, link: &GithubRepoLink) -> bool {
    current.installation_id == link.installation_id
        && current
            .github_owner
            .eq_ignore_ascii_case(&link.github_owner)
        && current.github_name.eq_ignore_ascii_case(&link.github_name)
}

async fn visibility_loop(state: AppState) {
    loop {
        tokio::select! {
            () = state.shutdown.cancelled() => return,
            () = tokio::time::sleep(Duration::from_secs(60)) => {}
        }
        if let Err(e) = sync_linked_visibility(&state).await {
            tracing::error!(error = %e, "GitHub visibility sync failed");
        }
    }
}

/// Copies each linked GitHub repository's visibility onto Lorx, so a public GitHub
/// repository's runs are readable signed-out and a private one stays hidden.
async fn sync_linked_visibility(state: &AppState) -> anyhow::Result<()> {
    let Some(app) = state.github_app.clone() else {
        return Ok(());
    };
    let links = state.store.github_links().await?;
    let mut failed = None;
    for link in links {
        if let Err(e) = copy_visibility(state, &app, &link).await {
            tracing::warn!(error = %e, repo = %link.repo_id, "copying GitHub visibility failed");
            // copy_visibility already tried to hide this link. A failed write leaves the
            // repository unconfirmed, and readers treat that as private.
            if state.visibility_unconfirmed(&link.repo_id) {
                failed = Some(e);
            }
        }
    }
    match failed {
        Some(e) => Err(e),
        None => Ok(()),
    }
}

async fn refresh_visibility(state: &AppState, link: &GithubRepoLink) -> anyhow::Result<()> {
    let Some(app) = state.github_app.as_ref() else {
        return Ok(());
    };
    copy_visibility(state, app, link).await
}

pub(crate) async fn copy_visibility(
    state: &AppState,
    app: &GithubApp,
    link: &GithubRepoLink,
) -> anyhow::Result<()> {
    // One lookup at a time per repository, and the lookup happens under the lock, so an
    // older answer cannot overwrite a newer one.
    let lock = state.visibility_lock(&link.repo_id).await;
    let _guard = lock.lock().await;
    let found = match app
        .repo(
            &state.http,
            link.installation_id,
            &link.github_owner,
            &link.github_name,
        )
        .await
    {
        Ok(found) => found,
        Err(e) => {
            // Conceal before the link read. If that read fails too, readers still hide the
            // public row.
            state.hold_visibility_unconfirmed(&link.repo_id);
            match state.store.github_link_by_repo(&link.repo_id).await {
                Ok(Some(current)) if same_link(&current, link) => {
                    write_private(state, &link.repo_id).await?;
                }
                Ok(_) => state.clear_visibility_unconfirmed(&link.repo_id),
                Err(read) => return Err(read.into()),
            }
            return Err(e);
        }
    };
    // A later link or sync may have replaced this one while GitHub was answering.
    let current = match state.store.github_link_by_repo(&link.repo_id).await {
        Ok(current) => current,
        Err(e) => {
            state.hold_visibility_unconfirmed(&link.repo_id);
            return Err(e.into());
        }
    };
    let Some(current) = current else {
        return Ok(());
    };
    if !same_link(&current, link) {
        return Ok(());
    }
    let want = match found {
        Some(gh) if !gh.private => lorx_core::Visibility::Public,
        // Missing or private: signed-out visitors must not read it.
        _ => lorx_core::Visibility::Private,
    };
    let repo = match state.store.repo_by_id(&link.repo_id).await {
        Ok(Some(repo)) => repo,
        Ok(None) => return Ok(()),
        Err(e) => {
            state.hold_visibility_unconfirmed(&link.repo_id);
            return Err(e.into());
        }
    };
    if repo.visibility != want {
        if want == lorx_core::Visibility::Private {
            write_private(state, &repo.id).await?;
        } else {
            state.store.set_repo_visibility(&repo.id, want).await?;
        }
    }
    state.clear_visibility_unconfirmed(&repo.id);
    state.bump_visibility_epoch(&repo.id);
    Ok(())
}

async fn delivery_loop(state: AppState) {
    loop {
        if let Err(e) = drain_deliveries(&state).await {
            tracing::error!(error = %e, "processing GitHub webhook deliveries failed");
        }
        let wait = async {
            if let Some(app) = &state.github_app {
                app.wake.notified().await;
            } else {
                std::future::pending::<()>().await;
            }
        };
        tokio::select! {
            () = state.shutdown.cancelled() => return,
            () = wait => {}
            () = tokio::time::sleep(Duration::from_secs(2)) => {}
        }
    }
}

async fn drain_deliveries(state: &AppState) -> anyhow::Result<()> {
    if state.github_app.is_none() {
        return Ok(());
    }
    // One at a time: a claimed row is handled before the next is taken, so a slow
    // fetch cannot leave later rows sitting in `processing` until the stale window.
    for _ in 0..20 {
        let mut claimed = state
            .store
            .claim_due_github_deliveries(1, chrono::Duration::minutes(30))
            .await?;
        let Some(d) = claimed.pop() else {
            break;
        };
        let attempts = d.attempts;
        match handle_delivery(state, &d.id, &d.event, &d.payload).await {
            Ok(()) => {
                state
                    .store
                    .finish_github_delivery(&d.id, "done", attempts)
                    .await?;
                if d.error.is_some()
                    && let Err(e) = clear_failed_start(state, &d.event, &d.payload).await
                {
                    tracing::warn!(error = %e, delivery = %d.id, "could not clear a failed-start check");
                }
            }
            Err(e) => {
                let reason = safe_reason(&e);
                tracing::warn!(error = %reason, delivery = %d.id, attempt = attempts, "GitHub delivery failed");
                let exhausted = attempts >= ATTEMPTS as i32;
                // Keep failed so a later sweep retries until ATTEMPTS, then mark exhausted.
                // A GitHub redelivery of the same id requeues an exhausted row.
                if exhausted {
                    tracing::error!(delivery = %d.id, "giving up on a GitHub delivery");
                    if let Err(notice) =
                        notice_failed_start(state, &d.event, &d.payload, &reason).await
                    {
                        tracing::warn!(error = %notice, delivery = %d.id, "could not post a failed check for a lost push");
                    }
                    state
                        .store
                        .finish_github_delivery_with(
                            &d.id,
                            "exhausted",
                            attempts,
                            Some(&reason),
                            None,
                        )
                        .await?;
                } else {
                    let wait = backoff(state, attempts as u32);
                    state
                        .store
                        .finish_github_delivery_with(
                            &d.id,
                            "failed",
                            attempts,
                            Some(&reason),
                            Some(Utc::now() + chrono::Duration::from_std(wait).unwrap_or_default()),
                        )
                        .await?;
                }
            }
        }
    }
    Ok(())
}

/// Records a verified delivery. Duplicate of a finished one is ignored.
pub async fn accept_delivery(
    state: &AppState,
    id: &str,
    event: &str,
    payload: &str,
) -> Result<DeliveryClaim, lorx_db::Error> {
    let claim = state
        .store
        .claim_github_delivery(id, event, payload)
        .await?;
    if claim != DeliveryClaim::Duplicate
        && let Some(app) = &state.github_app
    {
        app.notify();
    }
    Ok(claim)
}

async fn handle_delivery(
    state: &AppState,
    delivery: &str,
    event: &str,
    payload: &str,
) -> anyhow::Result<()> {
    match event {
        "ping" => Ok(()),
        "installation" | "installation_repositories" => handle_installation(state, payload).await,
        "push" => handle_push(state, delivery, payload).await,
        "pull_request" => handle_pull_request(state, delivery, payload).await,
        "check_run" => {
            crate::github_external::handle_check_run(state, payload).await?;
            handle_check_run(state, payload).await
        }
        "check_suite" => handle_check_suite(state, payload).await,
        "status" => crate::github_external::handle_status(state, payload).await,
        "deployment" => crate::github_external::handle_deployment(state, payload).await,
        "deployment_status" => {
            crate::github_external::handle_deployment_status(state, payload).await
        }
        _ => Ok(()),
    }
}

/// The App was installed, removed, suspended, or given different repositories. Deliveries can
/// arrive late or out of order, so the payload only says which installation to ask GitHub about.
async fn handle_installation(state: &AppState, payload: &str) -> anyhow::Result<()> {
    let payload: Value = serde_json::from_str(payload)?;
    match payload.pointer("/installation/id").and_then(Value::as_i64) {
        Some(id) => refresh_installation(state, id).await,
        None => Ok(()),
    }
}

/// Records what GitHub says now about an installation, and whether each repository linked
/// through it can still be reached.
pub async fn refresh_installation(state: &AppState, installation_id: i64) -> anyhow::Result<()> {
    let Some(app) = state.github_app.as_ref() else {
        return Ok(());
    };
    app.drop_token(installation_id).await;
    let found = app.installation(&state.http, installation_id).await?;
    match &found {
        Some(i) => state.store.put_github_installation(i).await?,
        None => {
            state
                .store
                .remove_github_installation(installation_id)
                .await?;
        }
    }
    let active = found.is_some_and(|i| i.suspended_at.is_none());
    // One repository GitHub does not answer for must not hold back the others. The error is
    // still returned at the end, so the delivery is tried again.
    let mut failed = None;
    for link in state
        .store
        .github_links_by_installation(installation_id)
        .await?
    {
        let reachable = if active {
            match app
                .installation_for_repo(&state.http, &link.github_owner, &link.github_name)
                .await
            {
                Ok(at) => at == Some(installation_id),
                Err(e) => {
                    failed = Some(e);
                    continue;
                }
            }
        } else {
            false
        };
        if state.store.set_github_link_access(&link, reachable).await? {
            tracing::info!(repo = %link.repo_id, reachable, "GitHub access to a linked repository changed");
        }
    }
    if active {
        finish_checks(state, installation_id).await?;
    }
    failed.map_or(Ok(()), Err)
}

/// Brings checks up to date whose runs moved on while the App could not write to GitHub.
async fn finish_checks(state: &AppState, installation_id: i64) -> anyhow::Result<()> {
    for check in state
        .store
        .unfinished_github_checks(installation_id, 200)
        .await?
    {
        let Some(run) = state.store.run_by_id(&check.run_id).await? else {
            continue;
        };
        if check_state(&run.status) != (check.status.as_str(), check.conclusion.as_deref())
            && let Err(e) = sync_check(state, &run).await
        {
            tracing::warn!(error = %e, run = %run.id, "finishing a GitHub Check Run failed");
        }
    }
    Ok(())
}

fn repo_names(payload: &Value) -> Option<(String, String)> {
    let repo = payload.get("repository")?;
    let name = repo.get("name")?.as_str()?.to_owned();
    let owner = repo
        .pointer("/owner/login")
        .or_else(|| repo.pointer("/owner/name"))
        .and_then(|v| v.as_str())?
        .to_owned();
    Some((owner, name))
}

pub(crate) async fn linked_repo(
    state: &AppState,
    payload: &Value,
) -> anyhow::Result<Option<(lorx_core::Repo, GithubRepoLink)>> {
    linked(state, payload).await
}

async fn linked(
    state: &AppState,
    payload: &Value,
) -> anyhow::Result<Option<(lorx_core::Repo, GithubRepoLink)>> {
    let Some((owner, name)) = repo_names(payload) else {
        return Ok(None);
    };
    let Some(link) = state.store.github_link_by_github(&owner, &name).await? else {
        return Ok(None);
    };
    if !link.enabled || link.access_lost_at.is_some() {
        return Ok(None);
    }
    if let Some(installation) = state
        .store
        .github_installation(link.installation_id)
        .await?
        && (installation.suspended_at.is_some() || installation.removed_at.is_some())
    {
        return Ok(None);
    }
    if let Some(id) = payload.pointer("/installation/id").and_then(|v| v.as_i64())
        && id != link.installation_id
    {
        return Ok(None);
    }
    let Some(repo) = state.store.repo_by_id(&link.repo_id).await? else {
        return Ok(None);
    };
    if repo.deleted_at.is_some() {
        return Ok(None);
    }
    Ok(Some((repo, link)))
}

/// Re-run of one check: GitHub asks the App that created it. Anything Lorx did not create
/// for this linked repository and installation is ignored.
async fn handle_check_run(state: &AppState, payload: &str) -> anyhow::Result<()> {
    let payload: Value = serde_json::from_str(payload)?;
    if payload["action"].as_str() != Some("rerequested") {
        return Ok(());
    }
    let Some((repo, link)) = linked(state, &payload).await? else {
        return Ok(());
    };
    if !our_app(state, &payload["check_run"]) {
        return Ok(());
    }
    let Some(check_id) = payload["check_run"]["id"].as_i64() else {
        return Ok(());
    };
    let Some(stored) = state.store.github_check_by_github_id(check_id).await? else {
        return Ok(());
    };
    if stored.installation_id != link.installation_id
        || !same_github(&stored.github_owner, &link.github_owner)
        || !same_github(&stored.github_name, &link.github_name)
    {
        return Ok(());
    }
    let Some(run) = state.store.run_by_id(&stored.run_id).await? else {
        return Ok(());
    };
    if run.repo_id != repo.id || run.trigger != "github" {
        return Ok(());
    }
    rerun_github_run(state, &run).await
}

/// Re-run all checks: every Lorx run on that commit of the linked repository.
async fn handle_check_suite(state: &AppState, payload: &str) -> anyhow::Result<()> {
    let payload: Value = serde_json::from_str(payload)?;
    if payload["action"].as_str() != Some("rerequested") {
        return Ok(());
    }
    let Some((repo, link)) = linked(state, &payload).await? else {
        return Ok(());
    };
    if !our_app(state, &payload["check_suite"]) {
        return Ok(());
    }
    let Some(sha) = payload["check_suite"]["head_sha"].as_str() else {
        return Ok(());
    };
    let runs = state
        .store
        .runs_of_repo(
            &repo.id,
            &lorx_db::RunFilter {
                commit: Some(sha.to_owned()),
                ..Default::default()
            },
            1000,
        )
        .await?;
    for run in runs {
        if run.trigger != "github" {
            continue;
        }
        let Some(stored) = state.store.github_check_run(&run.id).await? else {
            continue;
        };
        if stored.installation_id != link.installation_id
            || !same_github(&stored.github_owner, &link.github_owner)
            || !same_github(&stored.github_name, &link.github_name)
        {
            continue;
        }
        rerun_github_run(state, &run).await?;
    }
    Ok(())
}

fn same_github(a: &str, b: &str) -> bool {
    a.eq_ignore_ascii_case(b)
}

fn our_app(state: &AppState, node: &Value) -> bool {
    let Some(app) = state.github_app.as_ref() else {
        return false;
    };
    match node["app"]["id"].as_i64() {
        Some(id) => app.app_id.parse::<i64>().ok() == Some(id),
        None => true,
    }
}

async fn rerun_github_run(state: &AppState, run: &Run) -> anyhow::Result<()> {
    if run.status == "error" {
        return Ok(());
    }
    match state.store.rerun(&run.id, false).await {
        Ok(_) => Ok(()),
        Err(lorx_db::Error::RunStillGoing) => Ok(()),
        Err(e) => Err(e.into()),
    }
}

async fn handle_push(state: &AppState, delivery: &str, payload: &str) -> anyhow::Result<()> {
    let payload: Value = serde_json::from_str(payload)?;
    if payload["deleted"].as_bool() == Some(true) {
        return Ok(());
    }
    let Some(r#ref) = payload["ref"].as_str() else {
        return Ok(());
    };
    let Some(branch) = r#ref.strip_prefix("refs/heads/") else {
        return Ok(());
    };
    let Some(sha) = payload["after"].as_str().filter(|s| !is_zero(s)) else {
        return Ok(());
    };
    let Some((repo, link)) = linked(state, &payload).await? else {
        return Ok(());
    };
    refresh_visibility(state, &link).await?;
    crate::github_external::refresh_commit(state, &repo, &link, sha).await;
    fetch_and_start(
        state,
        &repo,
        &link,
        sha,
        Some(branch),
        &format!("+{sha}:refs/github/commits/{sha}"),
        Some(branch),
        Trigger::Push {
            branch: branch.to_owned(),
            changed: None,
        },
        json!({
            "github": {
                "owner": link.github_owner,
                "name": link.github_name,
                "event": "push",
                "ref": r#ref,
            },
            "ref": r#ref,
            "after": sha,
        }),
        Some(delivery),
        Scope::Push {
            owner: link.github_owner.clone(),
            name: link.github_name.clone(),
            branch: branch.to_owned(),
        },
    )
    .await
}

async fn handle_pull_request(
    state: &AppState,
    delivery: &str,
    payload: &str,
) -> anyhow::Result<()> {
    let payload: Value = serde_json::from_str(payload)?;
    let action = payload["action"].as_str().unwrap_or("");
    let Some(number) = payload["number"]
        .as_u64()
        .or_else(|| payload["pull_request"]["number"].as_u64())
    else {
        return Ok(());
    };
    if action == "closed" {
        let Some((repo, link)) = linked(state, &payload).await? else {
            return Ok(());
        };
        // A late close after the pull request was reopened must not cancel the new runs.
        if pull_is_open(state, &link, number).await? {
            return Ok(());
        }
        return cancel_closed_pull(state, &repo, &link, number).await;
    }
    if !matches!(action, "opened" | "synchronize" | "reopened") {
        return Ok(());
    }
    let Some(sha) = payload["pull_request"]["head"]["sha"].as_str() else {
        return Ok(());
    };
    let branch = payload["pull_request"]["head"]["ref"]
        .as_str()
        .unwrap_or("HEAD");
    let Some((repo, link)) = linked(state, &payload).await? else {
        return Ok(());
    };
    refresh_visibility(state, &link).await?;
    if let Err(e) = crate::github_external::remember_pull(state, &repo, &payload).await {
        tracing::warn!(error = %e, "storing a GitHub pull request for Linear links failed");
    }
    crate::github_external::refresh_commit(state, &repo, &link, sha).await;
    // A late opened/synchronize after the pull request was closed must not start runs.
    if !pull_is_open(state, &link, number).await? {
        return Ok(());
    }
    let trusted_branch = same_repo_head(&payload, &link).then_some(branch);
    if let Some(base) = payload["pull_request"]["base"]["ref"].as_str()
        && git::valid_branch_name(base).await
    {
        let app = state
            .github_app
            .as_ref()
            .ok_or_else(|| anyhow::anyhow!("GitHub App is not configured"))?;
        if let Ok(token) = app
            .installation_token(&state.http, link.installation_id)
            .await
        {
            let url = format!(
                "{}/{}/{}.git",
                app.git_base, link.github_owner, link.github_name
            );
            let dir = state.data.repo(&repo.id);
            let _ = git::fetch(
                &dir,
                &url,
                &format!("+refs/heads/{base}:refs/github/bases/{number}"),
                &token,
            )
            .await;
        }
    }
    fetch_and_start(
        state,
        &repo,
        &link,
        sha,
        Some(branch),
        &format!("+refs/pull/{number}/head:refs/github/pull/{number}/head"),
        trusted_branch,
        Trigger::ChangeRequest {
            branch: branch.to_owned(),
            changed: None,
        },
        json!({
            "github": {
                "owner": link.github_owner,
                "name": link.github_name,
                "event": "pull_request",
                "number": number,
                "action": action,
            },
            "head_ref": branch,
            "base_ref": payload["pull_request"]["base"]["ref"].as_str().unwrap_or("main"),
            "after": sha,
        }),
        Some(delivery),
        Scope::Pull {
            owner: link.github_owner.clone(),
            name: link.github_name.clone(),
            number,
        },
    )
    .await
}

/// Which GitHub runs belong together for cancellation: one branch, or one pull request.
/// A fork's pull request is its number, never a branch of the same name.
#[derive(Clone, Debug)]
enum Scope {
    Push {
        owner: String,
        name: String,
        branch: String,
    },
    Pull {
        owner: String,
        name: String,
        number: u64,
    },
}

impl Scope {
    fn tip_ref(&self) -> String {
        match self {
            Scope::Push { branch, .. } => format!("refs/heads/{branch}"),
            Scope::Pull { number, .. } => format!("refs/pull/{number}/head"),
        }
    }

    fn local_tip_ref(&self) -> String {
        match self {
            Scope::Push { branch, .. } => format!("refs/github/tips/heads/{branch}"),
            Scope::Pull { number, .. } => format!("refs/github/tips/pull/{number}"),
        }
    }

    fn matches(&self, run: &Run) -> bool {
        if run.trigger != "github" {
            return false;
        }
        let detail: Value = serde_json::from_str(&run.trigger_detail).unwrap_or_default();
        let same_github = |owner: &str, name: &str| {
            detail.pointer("/github/owner").and_then(Value::as_str) == Some(owner)
                && detail.pointer("/github/name").and_then(Value::as_str) == Some(name)
        };
        match self {
            Scope::Push {
                owner,
                name,
                branch,
            } => {
                same_github(owner, name)
                    && detail.pointer("/github/event").and_then(Value::as_str) == Some("push")
                    && run.branch.as_deref() == Some(branch.as_str())
            }
            Scope::Pull {
                owner,
                name,
                number,
            } => {
                same_github(owner, name)
                    && detail.pointer("/github/event").and_then(Value::as_str)
                        == Some("pull_request")
                    && detail.pointer("/github/number").and_then(Value::as_u64) == Some(*number)
            }
        }
    }
}

fn scope_of(detail: &Value, branch: Option<&str>) -> Option<Scope> {
    let owner = detail.pointer("/github/owner")?.as_str()?.to_owned();
    let name = detail.pointer("/github/name")?.as_str()?.to_owned();
    match detail.pointer("/github/event").and_then(Value::as_str) {
        Some("push") => Some(Scope::Push {
            owner,
            name,
            branch: branch?.to_owned(),
        }),
        Some("pull_request") => Some(Scope::Pull {
            owner,
            name,
            number: detail.pointer("/github/number")?.as_u64()?,
        }),
        _ => None,
    }
}

fn is_zero(sha: &str) -> bool {
    sha.bytes().all(|b| b == b'0')
}

/// A pull request whose head repository is the linked GitHub repository. Fork heads stay
/// untrusted for secrets.
fn same_repo_head(payload: &Value, link: &GithubRepoLink) -> bool {
    let Some(full) = payload
        .pointer("/pull_request/head/repo/full_name")
        .and_then(|v| v.as_str())
    else {
        return false;
    };
    let expected = format!("{}/{}", link.github_owner, link.github_name);
    full.eq_ignore_ascii_case(&expected)
}

async fn record_github_head(dir: &std::path::Path, branch: &str, sha: &str) -> anyhow::Result<()> {
    if !git::valid_branch_name(branch).await {
        anyhow::bail!("GitHub branch name is not a valid ref: {branch}");
    }
    git::update_refs(
        dir,
        &[(format!("refs/github/heads/{branch}"), sha.to_owned())],
    )
    .await?;
    Ok(())
}

#[allow(clippy::too_many_arguments)]
async fn fetch_and_start(
    state: &AppState,
    repo: &lorx_core::Repo,
    link: &GithubRepoLink,
    sha: &str,
    branch: Option<&str>,
    refspec: &str,
    trusted_branch: Option<&str>,
    trigger: Trigger,
    mut detail: Value,
    delivery: Option<&str>,
    scope: Scope,
) -> anyhow::Result<()> {
    let app = state
        .github_app
        .as_ref()
        .ok_or_else(|| anyhow::anyhow!("GitHub App is not configured"))?;
    let token = app
        .installation_token(&state.http, link.installation_id)
        .await?;
    let url = format!(
        "{}/{}/{}.git",
        app.git_base, link.github_owner, link.github_name
    );
    let dir = state.data.repo(&repo.id);
    git::fetch(&dir, &url, refspec, &token).await?;
    // Keep the commit reachable even if the remote ref moves, and confirm it arrived.
    git::fetch(
        &dir,
        &url,
        &format!("+{sha}:refs/github/commits/{sha}"),
        &token,
    )
    .await
    .ok();
    let got = git::rev_parse(&dir, &format!("{sha}^{{commit}}")).await?;
    anyhow::ensure!(got == sha, "fetched {got}, expected {sha}");
    // The tip GitHub has now, not the SHA this webhook named: a late delivery must not
    // move the trusted head back, and must not cancel the newest commit's run.
    // A failed tip fetch fails the delivery so it is retried.
    if let Some(trusted) = trusted_branch {
        let tip = fetch_tip(&dir, &url, &token, &scope).await?;
        record_github_head(&dir, trusted, &tip).await?;
        // Another delivery may have recorded a newer tip while this one wrote. Read again
        // so a stale handler cannot leave the trusted head behind.
        let tip = fetch_tip(&dir, &url, &token, &scope).await?;
        record_github_head(&dir, trusted, &tip).await?;
    }
    if let Scope::Pull { number, .. } = &scope {
        let base = detail["base_ref"].as_str().unwrap_or("main");
        if git::valid_branch_name(base).await {
            let _ = git::fetch(
                &dir,
                &url,
                &format!("+refs/heads/{base}:refs/github/bases/{number}"),
                &token,
            )
            .await;
        }
    }

    if let Some(id) = delivery {
        detail["event"] = json!(id);
    }
    let already: Vec<String> = if let Some(id) = delivery {
        state
            .store
            .runs_for_event(&repo.id, id)
            .await?
            .into_iter()
            .map(|r| r.workflow)
            .collect()
    } else {
        Vec::new()
    };
    actions::start(
        state,
        repo,
        sha,
        branch,
        "github",
        detail,
        None,
        |_| Some(trigger.clone()),
        &already,
    )
    .await?;
    // A run cancelled before this one existed named only the commit. Name the run now.
    name_replacements(state, repo, sha).await?;
    // Read the tip again immediately before cancelling, so a newer commit that arrived
    // while this delivery ran is not cancelled.
    let tip = fetch_tip(&dir, &url, &token, &scope).await?;
    cancel_superseded(state, repo, &scope, &tip).await?;
    Ok(())
}

/// Fills in the replacing run on checks that were cancelled before that run existed.
async fn name_replacements(
    state: &AppState,
    repo: &lorx_core::Repo,
    commit: &str,
) -> anyhow::Result<()> {
    // Two passes: a cancellation created during the first pass has a higher number
    // and would otherwise be skipped by the cursor.
    for _ in 0..2 {
        let mut before = None;
        loop {
            let runs = state
                .store
                .runs_of_repo(
                    &repo.id,
                    &lorx_db::RunFilter {
                        status: Some("cancelled".into()),
                        before,
                        ..Default::default()
                    },
                    200,
                )
                .await?;
            if runs.is_empty() {
                break;
            }
            before = runs.last().map(|r| r.number);
            for run in runs {
                // Reload so a concurrent cancellation reason is not overwritten.
                let Some(run) = state.store.run_by_id(&run.id).await? else {
                    continue;
                };
                let detail: Value = serde_json::from_str(&run.trigger_detail).unwrap_or_default();
                let by = &detail["superseded_by"];
                if by["commit"].as_str() != Some(commit) || by["named"].as_bool() == Some(true) {
                    continue;
                }
                let Some(scope) = scope_of(&detail, run.branch.as_deref()) else {
                    continue;
                };
                let Some(replacement) =
                    replacement_run(state, repo, &scope, commit, &run.workflow).await?
                else {
                    continue;
                };
                let number = replacement.number;
                state
                    .store
                    .revise_run_trigger_detail(&run.id, |raw| {
                        let mut detail: Value = serde_json::from_str(raw).unwrap_or_default();
                        if detail["superseded_by"]["commit"].as_str() == Some(commit)
                            && detail["superseded_by"]["named"].as_bool() != Some(true)
                        {
                            detail["superseded_by"]["number"] = json!(number);
                            detail["superseded_by"]["named"] = json!(false);
                        }
                        detail.to_string()
                    })
                    .await?;
                let Some(updated) = state.store.run_by_id(&run.id).await? else {
                    continue;
                };
                if !sync_check(state, &updated).await? {
                    continue;
                }
                let Some(latest) = state.store.run_by_id(&run.id).await? else {
                    continue;
                };
                let latest_detail: Value =
                    serde_json::from_str(&latest.trigger_detail).unwrap_or_default();
                if latest_detail["closed_pr"].as_u64().is_some() {
                    // The pull request closed after the replacement summary was written.
                    // A successful closed-PR update finishes the pending name, so the
                    // check loop does not keep sending the same summary.
                    if sync_check(state, &latest).await.unwrap_or(false) {
                        finish_replacement_name(state, &run.id, number).await?;
                    }
                    continue;
                }
                state
                    .store
                    .revise_run_trigger_detail(&run.id, |raw| {
                        let mut detail: Value = serde_json::from_str(raw).unwrap_or_default();
                        if detail["closed_pr"].as_u64().is_none()
                            && detail["superseded_by"]["commit"].as_str() == Some(commit)
                            && detail["superseded_by"]["number"].as_i64() == Some(number)
                        {
                            detail["superseded_by"]["named"] = json!(true);
                        }
                        detail.to_string()
                    })
                    .await?;
            }
        }
    }
    Ok(())
}

/// The commit GitHub currently has at this branch or pull request head.
async fn fetch_tip(
    dir: &std::path::Path,
    url: &str,
    token: &str,
    scope: &Scope,
) -> anyhow::Result<String> {
    let local = scope.local_tip_ref();
    git::fetch(dir, url, &format!("+{}:{local}", scope.tip_ref()), token).await?;
    Ok(git::rev_parse(dir, &format!("{local}^{{commit}}")).await?)
}

/// Cancels queued and running GitHub runs of this branch or pull request whose commit is
/// not `tip`. The run at `tip` is never cancelled, even if its webhook has not arrived.
async fn cancel_superseded(
    state: &AppState,
    repo: &lorx_core::Repo,
    scope: &Scope,
    tip: &str,
) -> anyhow::Result<()> {
    let dir = state.data.repo(&repo.id);
    let unfinished = state.store.unfinished_runs_of_repo(&repo.id).await?;
    for run in unfinished {
        if run.commit_sha == tip || !scope.matches(&run) {
            continue;
        }
        match keeps_going(&dir, &run).await {
            Ok(true) => continue,
            Ok(false) => {}
            Err(e) => {
                tracing::warn!(error = %e, run = %run.id, "could not read whether a run opts out of cancellation");
                continue;
            }
        }
        let replacement = replacement_run(state, repo, scope, tip, &run.workflow).await?;
        mark_cancelled_because(
            state,
            &run,
            json!({
                "superseded_by": {
                    "commit": tip,
                    "number": replacement.as_ref().map(|r| r.number),
                }
            }),
        )
        .await?;
    }
    Ok(())
}

async fn pull_is_open(
    state: &AppState,
    link: &GithubRepoLink,
    number: u64,
) -> anyhow::Result<bool> {
    let app = state
        .github_app
        .as_ref()
        .ok_or_else(|| anyhow::anyhow!("GitHub App is not configured"))?;
    let token = app
        .installation_token(&state.http, link.installation_id)
        .await?;
    let path = format!(
        "/repos/{}/{}/pulls/{number}",
        link.github_owner, link.github_name
    );
    let Some(body) = app.get(&state.http, &token, &path).await? else {
        return Ok(false);
    };
    Ok(body["state"].as_str() == Some("open"))
}

async fn cancel_closed_pull(
    state: &AppState,
    repo: &lorx_core::Repo,
    link: &GithubRepoLink,
    number: u64,
) -> anyhow::Result<()> {
    let scope = Scope::Pull {
        owner: link.github_owner.clone(),
        name: link.github_name.clone(),
        number,
    };
    for run in state.store.unfinished_runs_of_repo(&repo.id).await? {
        if !scope.matches(&run) {
            continue;
        }
        mark_cancelled_because(state, &run, json!({ "closed_pr": number })).await?;
    }
    Ok(())
}

async fn replacement_run(
    state: &AppState,
    repo: &lorx_core::Repo,
    scope: &Scope,
    tip: &str,
    workflow: &str,
) -> anyhow::Result<Option<Run>> {
    let runs = state
        .store
        .runs_of_repo(
            &repo.id,
            &lorx_db::RunFilter {
                commit: Some(tip.to_owned()),
                ..Default::default()
            },
            1000,
        )
        .await?;
    Ok(runs
        .into_iter()
        .find(|r| r.workflow == workflow && scope.matches(r)))
}

async fn keeps_going(dir: &std::path::Path, run: &Run) -> anyhow::Result<bool> {
    let set = actions::workflows_at(dir, &run.commit_sha).await?;
    Ok(set
        .workflows
        .iter()
        .find(|w| w.name == run.workflow)
        .is_some_and(|w| !w.parsed.workflow.cancel_in_progress))
}

/// Marks a replacement name finished when the stored detail still names that run.
async fn finish_replacement_name(
    state: &AppState,
    run_id: &str,
    number: i64,
) -> anyhow::Result<()> {
    state
        .store
        .revise_run_trigger_detail(run_id, |raw| {
            let mut detail: Value = serde_json::from_str(raw).unwrap_or_default();
            if detail["superseded_by"]["number"].as_i64() == Some(number) {
                detail["superseded_by"]["named"] = json!(true);
            }
            detail.to_string()
        })
        .await?;
    Ok(())
}

async fn mark_cancelled_because(state: &AppState, run: &Run, extra: Value) -> anyhow::Result<()> {
    state
        .store
        .revise_run_trigger_detail(&run.id, |raw| {
            let mut detail: Value = serde_json::from_str(raw).unwrap_or_else(|_| json!({}));
            if let Some(obj) = extra.as_object() {
                for (k, v) in obj {
                    detail[k] = v.clone();
                }
            }
            detail.to_string()
        })
        .await?;
    let status = state.store.cancel_run(&run.id).await?;
    if status != "cancelled" {
        state.store.mark_run_cancelled(&run.id).await?;
    }
    Ok(())
}

async fn check_loop(state: AppState) {
    let mut failing: Option<(i64, u32)> = None;
    loop {
        if let Err(e) = reconcile_checks(&state).await {
            tracing::error!(error = %e, "reconciling GitHub Check Runs failed");
        }
        let mut sub = match state.events.subscribe(CONSUMER).await {
            Ok(s) => s,
            Err(e) => {
                tracing::error!(error = %e, "subscribing GitHub checks to events failed");
                tokio::select! {
                    () = state.shutdown.cancelled() => return,
                    () = tokio::time::sleep(Duration::from_secs(5)) => continue,
                }
            }
        };
        loop {
            let next = tokio::select! {
                () = state.shutdown.cancelled() => return,
                n = sub.next() => n,
                () = tokio::time::sleep(Duration::from_secs(5)) => {
                    if let Err(e) = reconcile_checks(&state).await {
                        tracing::error!(error = %e, "reconciling GitHub Check Runs failed");
                    }
                    continue;
                }
            };
            let delivered = match next {
                Ok(d) => d,
                Err(e) => {
                    tracing::error!(error = %e, "reading events for GitHub checks failed");
                    break;
                }
            };
            if let Err(e) = handle_run_event(&state, &delivered).await {
                let tries = match failing {
                    Some((seq, n)) if seq == delivered.seq => n + 1,
                    _ => 1,
                };
                if tries < ATTEMPTS {
                    tracing::warn!(error = %e, event = %delivered.id, attempt = tries, "updating a GitHub Check Run failed; retrying");
                    failing = Some((delivered.seq, tries));
                    tokio::select! {
                        () = state.shutdown.cancelled() => return,
                        () = tokio::time::sleep(Duration::from_secs(u64::from(tries))) => {}
                    }
                    break;
                }
                tracing::error!(error = %e, event = %delivered.id, "giving up updating a GitHub Check Run");
            }
            failing = None;
            if let Err(e) = sub.ack(delivered.seq).await {
                tracing::error!(error = %e, "acknowledging a GitHub check event failed");
                break;
            }
        }
    }
}

async fn handle_run_event(
    state: &AppState,
    delivered: &crate::events::Delivered,
) -> anyhow::Result<()> {
    if state.github_app.is_none() {
        return Ok(());
    }
    let run_id = match &delivered.event {
        Event::RunCreated { run, trigger, .. } if trigger == "github" => run.clone(),
        Event::RunUpdated { run, .. } => run.clone(),
        _ => return Ok(()),
    };
    let Some(run) = state.store.run_by_id(&run_id).await? else {
        return Ok(());
    };
    if run.trigger != "github" {
        return Ok(());
    }
    // Reload immediately before the GitHub update so a replacement name written
    // while this event was queued is not overwritten by the older summary.
    let Some(run) = state.store.run_by_id(&run_id).await? else {
        return Ok(());
    };
    sync_check(state, &run).await?;
    crate::github_pr_comment::sync_for_run(state, &run).await?;
    Ok(())
}

async fn reconcile_checks(state: &AppState) -> anyhow::Result<()> {
    if state.github_app.is_none() {
        return Ok(());
    }
    let mut before = None;
    loop {
        let runs = state
            .store
            .github_triggered_runs(200, before.clone())
            .await?;
        if runs.is_empty() {
            break;
        }
        before = runs.last().map(|run| (run.created_at, run.id.clone()));
        for run in runs {
            let (status, conclusion) = check_state(&run.status);
            let stored = state.store.github_check_run(&run.id).await?;
            let pending_number = (run.status == "cancelled")
                .then(|| serde_json::from_str::<Value>(&run.trigger_detail).ok())
                .flatten()
                .and_then(|detail| {
                    let number = detail["superseded_by"]["number"].as_i64()?;
                    (detail["superseded_by"]["named"].as_bool() != Some(true)).then_some(number)
                });
            let stale = match &stored {
                None => true,
                Some(check) => {
                    check.status != status
                        || check.conclusion.as_deref() != conclusion
                        || pending_number.is_some()
                }
            };
            if stale {
                match sync_check(state, &run).await {
                    Ok(true) if pending_number.is_some() => {
                        let number = pending_number.expect("pending name");
                        let Some(latest) = state.store.run_by_id(&run.id).await? else {
                            continue;
                        };
                        let latest_detail: Value =
                            serde_json::from_str(&latest.trigger_detail).unwrap_or_default();
                        if latest_detail["closed_pr"].as_u64().is_some() {
                            // The closed-PR summary is what the check must keep. Once that
                            // update succeeds, the pending replacement name is finished.
                            if sync_check(state, &latest).await.unwrap_or(false) {
                                finish_replacement_name(state, &run.id, number).await?;
                            }
                            continue;
                        }
                        let _ = state
                            .store
                            .revise_run_trigger_detail(&run.id, |raw| {
                                let mut detail: Value =
                                    serde_json::from_str(raw).unwrap_or_default();
                                if detail["closed_pr"].as_u64().is_none()
                                    && detail["superseded_by"]["number"].as_i64() == Some(number)
                                {
                                    detail["superseded_by"]["named"] = json!(true);
                                }
                                detail.to_string()
                            })
                            .await;
                    }
                    Ok(_) => {}
                    Err(e) => {
                        tracing::warn!(error = %e, run = %run.id, "reconciling a GitHub Check Run failed");
                    }
                }
            }
            if let Err(e) = crate::github_pr_comment::sync_for_run(state, &run).await {
                tracing::warn!(error = %e, run = %run.id, "reconciling a GitHub pull request comment failed");
            }
        }
    }
    Ok(())
}

struct CheckTarget {
    owner: String,
    name: String,
    installation_id: i64,
}

/// Failures named in a check's summary. The Details link has the rest.
const SUMMARY_ITEMS: usize = 10;
/// Characters kept of each name or message. Workflow authors choose both, and GitHub refuses a
/// summary over 65,535 characters.
const SUMMARY_TEXT: usize = 300;

/// What GitHub shows on the check's page: how the run went and, when it did not pass, each failed
/// job with its step, or what is wrong with the workflow file and where.
fn check_summary(run: &Run, jobs: &[RunJob]) -> String {
    let mut out = format!(
        "Lorx run {} #{} is `{}` for `{}`.",
        code(&run.workflow),
        run.number,
        run.status,
        run.commit_sha
    );
    let lines: Vec<String> = match run.status.as_str() {
        "failed" => jobs
            .iter()
            .filter(|j| j.status == JobStatus::Failed)
            .map(failed_job)
            .collect(),
        "error" => serde_json::from_str::<Vec<Value>>(&run.problems)
            .unwrap_or_default()
            .iter()
            .map(workflow_problem)
            .collect(),
        "cancelled" => cancelled_reason(run).into_iter().collect(),
        _ => Vec::new(),
    };
    if lines.is_empty() {
        return out;
    }
    out.push('\n');
    for line in lines.iter().take(SUMMARY_ITEMS) {
        out.push_str("\n- ");
        out.push_str(line);
    }
    if lines.len() > SUMMARY_ITEMS {
        out.push_str(&format!("\n- and {} more", lines.len() - SUMMARY_ITEMS));
    }
    out
}

fn failed_job(job: &RunJob) -> String {
    let key = code(&job.key);
    let result: Value = serde_json::from_str(&job.result).unwrap_or_default();
    let step = result["steps"].as_array().and_then(|steps| {
        steps
            .iter()
            .find(|s| matches!(s["outcome"].as_str(), Some("failed" | "timed_out")))
    });
    if let Some(step) = step {
        let name = code(step["name"].as_str().unwrap_or("step"));
        return if step["outcome"] == "timed_out" {
            format!("Job {key} ran out of time at step {name}.")
        } else if let Some(code) = step["code"].as_i64() {
            format!("Job {key} failed at step {name} (exit code {code}).")
        } else {
            format!("Job {key} failed at step {name}.")
        };
    }
    match result["error"].as_str() {
        Some(why) => format!("Job {key} could not run: {}", code(why)),
        None => format!("Job {key} failed."),
    }
}

fn cancelled_reason(run: &Run) -> Option<String> {
    let detail: Value = serde_json::from_str(&run.trigger_detail).ok()?;
    if let Some(n) = detail["closed_pr"].as_u64() {
        return Some(format!("Pull request {n} was closed."));
    }
    let by = &detail["superseded_by"];
    let commit = by["commit"].as_str()?;
    match by["number"].as_i64() {
        Some(n) => Some(format!("Replaced by run #{n} for {}.", code(commit))),
        None => Some(format!("Replaced by {}.", code(commit))),
    }
}

fn workflow_problem(p: &Value) -> String {
    let message = code(
        p["message"]
            .as_str()
            .unwrap_or("This workflow is not valid."),
    );
    match (p["file"].as_str(), p["line"].as_u64()) {
        (Some(file), Some(line)) => format!("{} line {line}: {message}", code(file)),
        (Some(file), None) => format!("{}: {message}", code(file)),
        _ => message,
    }
}

/// Text from a repository, as a code span: GitHub makes no link, image, HTML or mention of what is
/// inside one. On one line and cut short.
fn code(text: &str) -> String {
    let mut out = String::from("`");
    for (i, c) in text.trim().chars().enumerate() {
        if i == SUMMARY_TEXT {
            out.push('…');
            break;
        }
        out.push(match c {
            '`' => '\'',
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

async fn sync_check(state: &AppState, run: &Run) -> anyhow::Result<bool> {
    let lock = state.check_lock(&run.id).await;
    let _guard = lock.lock().await;
    // Reload under the lock so an older snapshot cannot PATCH after a newer one.
    let Some(run) = state.store.run_by_id(&run.id).await? else {
        return Ok(false);
    };
    let run = &run;
    let app = state
        .github_app
        .as_ref()
        .ok_or_else(|| anyhow::anyhow!("GitHub App is not configured"))?;
    let stored = state.store.github_check_run(&run.id).await?;
    let target = if let Some(existing) = &stored {
        CheckTarget {
            owner: existing.github_owner.clone(),
            name: existing.github_name.clone(),
            installation_id: existing.installation_id,
        }
    } else {
        let Some(link) = state.store.github_link_by_repo(&run.repo_id).await? else {
            return Ok(false);
        };
        if !link.enabled {
            return Ok(false);
        }
        CheckTarget {
            owner: link.github_owner,
            name: link.github_name,
            installation_id: link.installation_id,
        }
    };
    let Some(repo) = state.store.repo_by_id(&run.repo_id).await? else {
        return Ok(false);
    };
    // GitHub refuses checks from an App that is removed or suspended. A suspended one is
    // brought up to date when it returns.
    if let Some(i) = state
        .store
        .github_installation(target.installation_id)
        .await?
        && (i.removed_at.is_some() || i.suspended_at.is_some())
    {
        return Ok(false);
    }
    let token = app
        .installation_token(&state.http, target.installation_id)
        .await?;
    let name = check_name(&run.workflow);
    let (status, conclusion) = check_state(&run.status);
    let details_url = format!(
        "{}/{}/{}/actions/runs/{}",
        state.config.web_base(),
        repo.owner_username,
        repo.name,
        run.number
    );
    // A failed read stops here, so the check is tried again rather than finished without saying
    // what failed.
    let jobs = if run.status == "failed" {
        state.store.run_jobs(&run.id).await?
    } else {
        Vec::new()
    };
    let summary = check_summary(run, &jobs);
    let check_run_id = if let Some(existing) = stored {
        patch_check(
            state,
            app,
            &token,
            &target,
            existing.check_run_id,
            status,
            conclusion,
            &details_url,
            &summary,
            run,
        )
        .await?;
        existing.check_run_id
    } else if let Some(id) =
        find_check(state, app, &token, &target, &run.commit_sha, &name, &run.id).await?
    {
        patch_check(
            state,
            app,
            &token,
            &target,
            id,
            status,
            conclusion,
            &details_url,
            &summary,
            run,
        )
        .await?;
        id
    } else {
        create_check(
            state,
            app,
            &token,
            &target,
            &name,
            &run.commit_sha,
            status,
            conclusion,
            &details_url,
            &summary,
            run,
        )
        .await?
    };
    state
        .store
        .put_github_check_run(NewGithubCheckRun {
            run_id: &run.id,
            check_run_id,
            github_owner: &target.owner,
            github_name: &target.name,
            installation_id: target.installation_id,
            head_sha: &run.commit_sha,
            name: &name,
            status,
            conclusion,
        })
        .await?;
    Ok(true)
}

async fn find_check(
    state: &AppState,
    app: &GithubApp,
    token: &str,
    target: &CheckTarget,
    head_sha: &str,
    name: &str,
    run_id: &str,
) -> anyhow::Result<Option<i64>> {
    let url = format!(
        "{}/repos/{}/{}/commits/{head_sha}/check-runs?check_name={}",
        app.api_base,
        target.owner,
        target.name,
        query_escape(name)
    );
    let res = state
        .http
        .get(&url)
        .header("accept", "application/vnd.github+json")
        .header("x-github-api-version", "2022-11-28")
        .header("user-agent", USER_AGENT)
        .bearer_auth(token)
        .send()
        .await?;
    let status = res.status();
    let value: Value = res.json().await.unwrap_or(Value::Null);
    anyhow::ensure!(
        status.is_success(),
        "listing GitHub Check Runs {status}: {value}"
    );
    let Some(checks) = value["check_runs"].as_array() else {
        return Ok(None);
    };
    Ok(checks.iter().find_map(|c| {
        let same_name = c["name"].as_str() == Some(name);
        let same_run = c["external_id"].as_str() == Some(run_id);
        (same_name && same_run).then(|| c["id"].as_i64()).flatten()
    }))
}

#[allow(clippy::too_many_arguments)]
async fn create_check(
    state: &AppState,
    app: &GithubApp,
    token: &str,
    target: &CheckTarget,
    name: &str,
    head_sha: &str,
    status: &str,
    conclusion: Option<&str>,
    details_url: &str,
    summary: &str,
    run: &Run,
) -> anyhow::Result<i64> {
    let mut body = json!({
        "name": name,
        "head_sha": head_sha,
        "status": status,
        "details_url": details_url,
        "external_id": run.id,
        "output": {
            "title": name,
            "summary": summary,
        }
    });
    if status == "in_progress" {
        body["started_at"] = json!(Utc::now().to_rfc3339());
    }
    if let Some(c) = conclusion {
        body["conclusion"] = json!(c);
        body["completed_at"] = json!(Utc::now().to_rfc3339());
    }
    let url = format!(
        "{}/repos/{}/{}/check-runs",
        app.api_base, target.owner, target.name
    );
    let res = state
        .http
        .post(&url)
        .header("accept", "application/vnd.github+json")
        .header("x-github-api-version", "2022-11-28")
        .header("user-agent", USER_AGENT)
        .bearer_auth(token)
        .json(&body)
        .send()
        .await?;
    let http_status = res.status();
    let value: Value = res.json().await.unwrap_or(Value::Null);
    anyhow::ensure!(
        http_status.is_success(),
        "creating GitHub Check Run {http_status}: {value}"
    );
    value["id"]
        .as_i64()
        .ok_or_else(|| anyhow::anyhow!("GitHub Check Run id missing"))
}

#[allow(clippy::too_many_arguments)]
async fn patch_check(
    state: &AppState,
    app: &GithubApp,
    token: &str,
    target: &CheckTarget,
    check_run_id: i64,
    status: &str,
    conclusion: Option<&str>,
    details_url: &str,
    summary: &str,
    run: &Run,
) -> anyhow::Result<()> {
    let mut body = json!({
        "status": status,
        "details_url": details_url,
        "output": {
            "title": check_name(&run.workflow),
            "summary": summary,
        }
    });
    if let Some(c) = conclusion {
        body["conclusion"] = json!(c);
        body["completed_at"] = json!(Utc::now().to_rfc3339());
    }
    let url = format!(
        "{}/repos/{}/{}/check-runs/{check_run_id}",
        app.api_base, target.owner, target.name
    );
    let res = state
        .http
        .patch(&url)
        .header("accept", "application/vnd.github+json")
        .header("x-github-api-version", "2022-11-28")
        .header("user-agent", USER_AGENT)
        .bearer_auth(token)
        .json(&body)
        .send()
        .await?;
    let http_status = res.status();
    anyhow::ensure!(
        http_status.is_success(),
        "updating GitHub Check Run {http_status}"
    );
    Ok(())
}

/// Shared with tests that need a loaded App without going through config files.
pub fn app_from_config(cfg: &GitHubAppConfig) -> anyhow::Result<Arc<GithubApp>> {
    Ok(Arc::new(GithubApp::load(cfg)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signatures_must_match_and_use_the_sha256_prefix() {
        let body = br#"{"ok":true}"#;
        let secret = "webhook-secret";
        let good = sign_body(secret, body);
        assert!(verify_signature(secret, body, Some(&good)));
        assert!(!verify_signature(secret, body, None));
        assert!(!verify_signature(secret, body, Some("sha256=00")));
        assert!(!verify_signature(secret, b"other", Some(&good)));
        assert!(!verify_signature("other", body, Some(&good)));
        assert!(!verify_signature(secret, body, Some("sha1=abcd")));
        // Same length, one nibble off: still refused.
        let mut bad = good.clone();
        bad.pop();
        bad.push(if good.ends_with('0') { '1' } else { '0' });
        assert!(!verify_signature(secret, body, Some(&bad)));
    }

    fn run(status: &str, problems: Value) -> Run {
        Run {
            id: "r1".into(),
            repo_id: "p1".into(),
            number: 8,
            workflow: "ci".into(),
            trigger: "github".into(),
            trigger_detail: "{}".into(),
            actor_id: None,
            commit_sha: "abc123".into(),
            branch: None,
            status: status.into(),
            attempt: 1,
            problems: problems.to_string(),
            created_at: Utc::now(),
            started_at: None,
            finished_at: None,
            keep_going: false,
        }
    }

    fn job(key: &str, status: JobStatus, result: Value) -> RunJob {
        RunJob {
            id: key.into(),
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
    fn a_failed_check_names_every_failed_job_and_why() {
        let jobs = [
            job("lint", JobStatus::Passed, json!({})),
            job(
                "test",
                JobStatus::Failed,
                json!({ "steps": [
                    { "name": "setup", "outcome": "passed", "seconds": 1.0 },
                    { "name": "unit", "outcome": "failed", "seconds": 1.0, "code": 2 },
                    { "name": "after", "outcome": "not_run" },
                ]}),
            ),
            job(
                "slow",
                JobStatus::Failed,
                json!({ "steps": [{ "name": "wait", "outcome": "timed_out", "seconds": 60.0 }] }),
            ),
            job(
                "image",
                JobStatus::Failed,
                json!({ "steps": [], "error": "no such image" }),
            ),
            job("lost", JobStatus::Failed, json!({})),
            job("deploy", JobStatus::NotRun, json!({})),
        ];
        assert_eq!(
            check_summary(&run("failed", json!([])), &jobs),
            "Lorx run `ci` #8 is `failed` for `abc123`.\n\
             \n- Job `test` failed at step `unit` (exit code 2).\
             \n- Job `slow` ran out of time at step `wait`.\
             \n- Job `image` could not run: `no such image`\
             \n- Job `lost` failed."
        );
        assert_eq!(
            check_summary(&run("passed", json!([])), &[]),
            "Lorx run `ci` #8 is `passed` for `abc123`."
        );
    }

    #[test]
    fn a_check_summary_shows_repository_text_as_text_and_stays_short() {
        let trap = "`[log in](https://evil.example) @anna\n# <img src=x>";
        let shown = code(trap);
        assert_eq!(shown.matches('`').count(), 2, "{shown}");
        assert!(!shown.contains('\n'), "{shown}");
        assert_eq!(code(" "), "`?`");

        let long = "é".repeat(100_000);
        let jobs: Vec<_> = (0..200)
            .map(|_| {
                job(
                    &long,
                    JobStatus::Failed,
                    json!({ "steps": [{ "name": long, "outcome": "failed" }] }),
                )
            })
            .collect();
        let summary = check_summary(&run("failed", json!([])), &jobs);
        // GitHub's limit is 65,535 characters.
        assert!(summary.len() < 20_000, "{}", summary.len());
        assert!(summary.ends_with("- and 190 more"), "{summary}");
    }

    #[test]
    fn lorx_run_status_maps_to_github_check_state() {
        assert_eq!(check_state("queued"), ("queued", None));
        assert_eq!(check_state("running"), ("in_progress", None));
        assert_eq!(check_state("passed"), ("completed", Some("success")));
        assert_eq!(check_state("failed"), ("completed", Some("failure")));
        assert_eq!(check_state("error"), ("completed", Some("failure")));
        assert_eq!(check_state("cancelled"), ("completed", Some("cancelled")));
        assert_eq!(check_state("timed_out"), ("completed", Some("timed_out")));
    }
}
