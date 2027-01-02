//! Configuration: built-in defaults, then an optional TOML file, then `LORX_*` environment
//! variables, then command-line flags. Later sources win.
//!
//! ```toml
//! listen = "0.0.0.0:4040"
//! data_dir = "/var/lib/lorx"
//! database_url = "postgres://lorx@localhost/lorx"   # default: SQLite inside data_dir
//! public_url = "https://lorx.example.com"
//! otlp_endpoint = "http://localhost:4317"
//! request_timeout_ms = 30000
//! [log]
//! format = "json"                                   # or "pretty"
//! filter = "info,lorx_server=debug"
//! ```
//! Nested keys use a double underscore in the environment: `LORX_LOG__FORMAT=json`.

use std::{
    net::SocketAddr,
    path::{Path, PathBuf},
};

use figment::{
    Figment,
    providers::{Env, Format, Serialized, Toml},
};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    /// Address the HTTP server binds.
    pub listen: SocketAddr,
    /// Where repositories, the SQLite database and scratch space live.
    pub data_dir: PathBuf,
    /// `sqlite://…` or `postgres://…`. Unset means SQLite at `<data_dir>/lorx.db`.
    pub database_url: Option<String>,
    /// The URL people reach this server at, used in links and emails.
    pub public_url: Option<String>,
    /// OTLP gRPC endpoint for traces. Unset means no export.
    pub otlp_endpoint: Option<String>,
    /// Upper bound for one JSON API request under `/api/v1`, in milliseconds. Git transfers and
    /// event streams are mounted outside `/api/v1` and are exempt.
    pub request_timeout_ms: u64,
    /// The web app's URL, for links in emails (password reset). Defaults to `public_url`.
    pub web_url: Option<String>,
    /// 32+ random bytes, hex-encoded, that sign device cookies. Unset: generated once and kept in
    /// `<data_dir>/secret.key`. Set it explicitly when several servers share one database.
    pub secret_key: Option<String>,
    /// Browser origins allowed to call the API with credentials, when the web app is served
    /// from a different origin than the API (e.g. `https://lorx.example.com`). Empty: same
    /// origin only.
    pub cors_origins: Vec<String>,
    pub log: LogConfig,
    pub auth: AuthConfig,
    pub mail: MailConfig,
    pub repos: RepoConfig,
    pub git: GitConfig,
    /// git over SSH. Off unless `ssh.listen` is set.
    pub ssh: SshConfig,
    /// Live event streams (`GET /events`).
    pub live: LiveConfig,
    /// Sign in with GitHub. Absent: the option is not offered.
    pub github: Option<GitHubConfig>,
    /// Sign in with Google. Absent: the option is not offered.
    pub google: Option<GoogleConfig>,
    /// GitHub App CI bridge. Absent: GitHub cannot trigger Lorx CI, and existing
    /// deployments are unchanged.
    pub github_app: Option<GitHubAppConfig>,
    /// Cloud machines Lorx starts when jobs wait (HAL-1707). Each stops itself when idle, so
    /// it costs nothing between runs.
    pub runner_pools: Vec<RunnerPoolConfig>,
    /// The actions engine's waits.
    pub actions: ActionsConfig,
    /// Secrets for actions (HAL-2342).
    pub secrets: SecretsConfig,
}

/// Where the key that seals secrets' data keys lives. It never goes in the database.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct SecretsConfig {
    /// 32 bytes, raw or as 64 hex characters (`openssl rand -hex 32`), readable by the server
    /// only. Unset: secrets cannot be set or given to jobs; everything else runs.
    pub master_key_file: Option<PathBuf>,
    /// Keys sealed with before the current one, kept while their secrets are re-sealed
    /// (rotation): they open, never seal.
    pub previous_key_files: Vec<PathBuf>,
}

/// How the actions engine waits for work.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ActionsConfig {
    /// A runner waiting on `POST /runner/lease` is woken by a `job_queued` event it could take
    /// (HAL-2179), from any server, since every server tails the shared outbox. It also looks
    /// again this often, in seconds, for what only one process hears: a runner removed or
    /// drained through another server.
    pub lease_backstop_secs: u64,
    /// How long a runner holds a job without a heartbeat, in seconds. Runners are told to
    /// heartbeat four times in that span. A runner that stops answering loses its job this long
    /// after its last heartbeat, when the reaper's timer for that lease fires (HAL-2180).
    pub lease_secs: u64,
    /// The reaper sleeps until the next lease runs out, woken early by a job starting. This
    /// often, in seconds, it also sweeps for expired leases anyway, in case it missed a start.
    pub reap_backstop_secs: u64,
    /// Whether runners may hold `GET /runner/stream` open to be told at once when a job they
    /// hold is cancelled or given away (HAL-2181). Off, the endpoint answers 404 and runners
    /// hear at their next heartbeat, as older ones always do.
    pub runner_stream: bool,
}

impl Default for ActionsConfig {
    fn default() -> Self {
        Self {
            lease_backstop_secs: 10,
            lease_secs: 60,
            reap_backstop_secs: 60,
            runner_stream: true,
        }
    }
}

impl ActionsConfig {
    /// See [`ActionsConfig::lease_secs`]. At least 2 s, so a 1 s heartbeat fits in it twice.
    /// Below 4 s, runners heartbeat fewer than four times a lease: for tests, not for use.
    pub fn lease(&self) -> chrono::Duration {
        chrono::Duration::seconds(self.lease_secs.max(2) as i64)
    }

    /// How often a runner should heartbeat: four times a lease, so one or two lost requests never
    /// cost it the job. At most every 20 s, however long the lease: a runner silent for a minute
    /// shows as offline, and runner pools start machines for work they think nobody is taking.
    pub fn heartbeat_every_secs(&self) -> u64 {
        (self.lease_secs / 4).clamp(1, 20)
    }
}

/// A set of stopped cloud machines, each registered as a runner named as its machine, that Lorx
/// starts when an owner's jobs wait with no runner to take them.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RunnerPoolConfig {
    /// For logs.
    pub name: String,
    /// The account whose repositories' waiting jobs start these machines.
    pub owner: String,
    /// The labels its runners offer: a job starts a machine only if it could run there.
    pub labels: Vec<String>,
    /// How long a job waits before a machine is started for it, in seconds. Short, but long
    /// enough for a runner that is already online to take it.
    #[serde(default = "default_start_after_secs")]
    pub start_after_secs: u64,
    /// Jobs that have waited longer than this start nothing, however long they stay queued:
    /// work nothing has taken in that time should not keep machines running. Seconds.
    #[serde(default = "default_max_wait_secs")]
    pub max_wait_secs: u64,
    /// How long a started machine has to boot and its runner to check in, in seconds. A start
    /// that led nowhere by then makes the machine wait longer before the next.
    #[serde(default = "default_boot_secs")]
    pub boot_secs: u64,
    pub gce: GcePoolConfig,
}

fn default_start_after_secs() -> u64 {
    20
}

fn default_max_wait_secs() -> u64 {
    6 * 3600
}

fn default_boot_secs() -> u64 {
    180
}

/// Google Compute Engine instances. The server authenticates as the machine it runs on (the
/// metadata server's token), so its service account needs `compute.instances.get` and `start`
/// on them, and nothing else.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GcePoolConfig {
    pub project: String,
    pub zone: String,
    pub instances: Vec<String>,
    /// For tests: where the Compute API and the metadata server are.
    #[serde(default = "default_compute_api")]
    pub compute_api: String,
    #[serde(default = "default_metadata_url")]
    pub metadata_url: String,
}

fn default_compute_api() -> String {
    "https://compute.googleapis.com/compute/v1".into()
}

fn default_metadata_url() -> String {
    "http://metadata.google.internal/computeMetadata/v1".into()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AuthConfig {
    /// Anyone may create an account. Off: accounts come from invites and SSO only.
    pub signup_open: bool,
    /// Send `Secure` cookies (with the `__Host-` prefix). Unset: on when `public_url` is https.
    pub cookie_secure: Option<bool>,
    /// A browser session ("keep me signed in" off) ends after this long without use…
    pub session_idle_hours: i64,
    /// …and at most this long after sign-in.
    pub session_max_days: i64,
    /// "Keep me signed in" sessions last this long.
    pub remember_days: i64,
    pub code_ttl_secs: i64,
    pub code_max_attempts: i32,
    pub resend_cooldown_secs: i64,
    pub reset_ttl_secs: i64,
    /// Refuse passwords found in known breaches (Have I Been Pwned, k-anonymity).
    pub breach_check: bool,
    /// How many reverse proxies you run in front of Lorx (e.g. 1 for nginx or a Cloudflare
    /// tunnel). The client IP is then read from `X-Forwarded-For` that many hops from the right,
    /// the entries your proxies appended; anything further left is client-supplied and ignored.
    /// 0 (the default) ignores the header and uses the connection's address.
    pub proxy_hops: usize,
    /// A pending sign-up (not yet verified) can be kept alive by resending codes for at most
    /// this long.
    pub signup_ttl_hours: i64,
    /// Codes one pending sign-up may be sent in total.
    pub max_code_sends: i32,
    pub audit_retention_days: i64,
    /// How long a step-up (re-entering the password before a risky action) stays valid.
    pub step_up_ttl_secs: i64,
    /// A session this fresh counts as stepped up already: someone who just signed in has just
    /// proven who they are.
    pub step_up_grace_secs: i64,
    /// How long a device code (`bit auth login`) waits for approval.
    pub device_code_ttl_secs: i64,
    /// How often a device may poll, at first (RFC 8628 adds 5 seconds per `slow_down`).
    pub device_poll_interval_secs: i32,
    /// How long a device's access token works before it is refreshed.
    pub access_token_ttl_secs: i64,
    /// How long a device stays signed in without refreshing.
    pub refresh_token_ttl_days: i64,
    /// A refresh token presented again this soon after its use is taken for a concurrent retry
    /// (answered `invalid_grant`); later, for theft (the device is signed out).
    pub refresh_reuse_grace_secs: i64,
    /// A device stays signed in at most this long, however often it refreshes: then it must be
    /// approved again.
    pub device_session_max_days: i64,
    /// Public OAuth clients allowed to use the device flow.
    pub oauth_clients: Vec<String>,
}

/// A GitHub OAuth app this server signs people in with. Create one at
/// <https://github.com/settings/developers> with the callback URL
/// `<web_url>/api/v1/auth/github/callback` (the web origin; on lorx.space the site proxies `/api/v1`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GitHubConfig {
    pub client_id: String,
    pub client_secret: String,
    /// Where GitHub's OAuth pages are (GitHub Enterprise, or a test double).
    #[serde(default = "github_oauth_base")]
    pub oauth_base: String,
    /// Where GitHub's API is.
    #[serde(default = "github_api_base")]
    pub api_base: String,
}

fn github_oauth_base() -> String {
    "https://github.com".into()
}

fn github_api_base() -> String {
    "https://api.github.com".into()
}

/// A Google OAuth client this server signs people in with. Create one at
/// <https://console.cloud.google.com/apis/credentials> with the callback URL
/// `<web_url>/api/v1/auth/google/callback` (the web origin; on lorx.space the site proxies `/api/v1`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GoogleConfig {
    pub client_id: String,
    pub client_secret: String,
    /// Token issuer. Google uses `https://accounts.google.com`.
    #[serde(default = "google_issuer")]
    pub issuer: String,
    /// Where Google's OAuth authorization page is (or a test double).
    #[serde(default = "google_oauth_base")]
    pub oauth_base: String,
    /// Where the authorization code is exchanged.
    #[serde(default = "google_token_url")]
    pub token_url: String,
    /// Where Google publishes the keys that sign ID tokens.
    #[serde(default = "google_jwks_url")]
    pub jwks_url: String,
}

fn google_issuer() -> String {
    "https://accounts.google.com".into()
}

fn google_oauth_base() -> String {
    "https://accounts.google.com".into()
}

fn google_token_url() -> String {
    "https://oauth2.googleapis.com/token".into()
}

fn google_jwks_url() -> String {
    "https://www.googleapis.com/oauth2/v3/certs".into()
}

/// A GitHub App that runs Lorx CI for linked repositories and reports Check Runs.
/// Create one at <https://github.com/settings/apps> with the webhook URL
/// `<public_url>/api/v1/github/app/webhook`.
#[derive(Clone, Serialize, Deserialize)]
pub struct GitHubAppConfig {
    /// The App's numeric id, as GitHub shows it.
    pub app_id: String,
    /// PEM private key. Prefer `private_key_file` in production.
    #[serde(default)]
    pub private_key: Option<String>,
    /// Path to the App's PEM private key.
    #[serde(default)]
    pub private_key_file: Option<std::path::PathBuf>,
    /// Secret configured on the App's webhook.
    pub webhook_secret: String,
    /// Where GitHub's API is.
    #[serde(default = "github_api_base")]
    pub api_base: String,
    /// Where git fetches GitHub repositories from (`https://github.com`).
    #[serde(default = "github_oauth_base")]
    pub git_base: String,
    /// Tests only: retry a failed delivery in milliseconds, not minutes.
    #[serde(default)]
    pub fast_retry: bool,
}

impl std::fmt::Debug for GitHubAppConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GitHubAppConfig")
            .field("app_id", &self.app_id)
            .field(
                "private_key",
                &self.private_key.as_ref().map(|_| "<redacted>"),
            )
            .field("private_key_file", &self.private_key_file)
            .field("webhook_secret", &"<redacted>")
            .field("api_base", &self.api_base)
            .field("git_base", &self.git_base)
            .field("fast_retry", &self.fast_retry)
            .finish()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct GitConfig {
    /// The largest push git over HTTPS accepts, in bytes, counted both on the wire and after
    /// decompression (git itself enforces the second, so a gzip-encoded push cannot grow past
    /// it).
    pub max_request_bytes: u64,
    /// A git request whose body sends nothing for this long is aborted.
    pub idle_timeout_secs: u64,
    /// No git request runs longer than this.
    pub max_duration_secs: u64,
    /// Git processes serving requests at once, server-wide.
    pub max_concurrent: usize,
    /// Git requests at once from one account (or, anonymously, one address).
    pub max_per_client: usize,
    /// The program git runs as the server's receive hooks: the `lorx` binary, run as
    /// `lorx hook pre-receive` and `lorx hook post-receive`. Unset: the running `lorx`.
    pub hook_program: Option<std::path::PathBuf>,
    /// The most refs one push may create, update or delete.
    pub max_ref_updates: usize,
    /// How long after the longest a git request can run (`max_duration_secs`) a ref update
    /// that no hook reported is settled against the repository's refs.
    pub settle_grace_secs: u64,
}

impl Default for GitConfig {
    fn default() -> Self {
        Self {
            max_request_bytes: 4 << 30,
            idle_timeout_secs: 60,
            max_duration_secs: 3600,
            max_concurrent: 64,
            max_per_client: 8,
            hook_program: None,
            max_ref_updates: 1000,
            settle_grace_secs: 60,
        }
    }
}

/// Live event streams (HAL-1495).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct LiveConfig {
    /// How often an open stream's access is checked again.
    pub recheck_secs: u64,
    /// Streams open at once, server-wide.
    pub max_streams: usize,
    /// Streams open at once per account (or, anonymously, per address).
    pub max_streams_per_client: usize,
}

impl Default for LiveConfig {
    fn default() -> Self {
        Self {
            recheck_secs: 60,
            max_streams: 10_000,
            max_streams_per_client: 16,
        }
    }
}

/// git over SSH (HAL-1432): clone, fetch and push with a registered key, as `git@<host>`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct SshConfig {
    /// Where to listen, e.g. `0.0.0.0:2222`. Unset: no SSH, and repositories show no SSH clone
    /// address.
    pub listen: Option<SocketAddr>,
    /// The host people connect to, when it is not the public URL's (a TCP proxy in front, say).
    pub public_host: Option<String>,
    /// The port people connect to, when it is not the one listened on (22 forwarded to 2222).
    pub public_port: Option<u16>,
    /// From connecting to being signed in, at most (the version exchange included).
    pub login_timeout_secs: u64,
    /// Connections at once, server-wide.
    pub max_connections: usize,
    /// Connections at once from one address.
    pub max_connections_per_address: usize,
}

impl Default for SshConfig {
    fn default() -> Self {
        Self {
            listen: None,
            public_host: None,
            public_port: None,
            login_timeout_secs: 30,
            max_connections: 1024,
            max_connections_per_address: 32,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct RepoConfig {
    /// How long a deleted repository can be restored before it and its git data are removed.
    pub restore_days: i64,
    /// A repository directory with no row is removed once it is this old (so a create in
    /// progress is never swept).
    pub orphan_grace_secs: u64,
}

impl Default for RepoConfig {
    fn default() -> Self {
        Self {
            restore_days: 30,
            orphan_grace_secs: 3600,
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct MailConfig {
    pub provider: MailProvider,
    /// The From header, e.g. `Lorx <noreply@lorx.example.com>`.
    pub from: String,
    pub resend_api_key: Option<String>,
    /// For `provider = "smtp"`: a mailbox's outgoing server.
    pub smtp: Option<SmtpConfig>,
}

/// An SMTP server to send through, e.g. a hosted mailbox (Hostinger: `smtp.hostinger.com`,
/// port 465, the mailbox's address and password).
#[derive(Clone, Serialize, Deserialize)]
pub struct SmtpConfig {
    pub host: String,
    /// 465 (TLS from the start) by default; 587 upgrades with STARTTLS.
    #[serde(default = "default_smtp_port")]
    pub port: u16,
    pub username: String,
    pub password: String,
    /// `tls` (implicit TLS), `starttls`, or `none` (only for a server on this machine).
    /// Unset: `tls` on port 465, `starttls` otherwise.
    #[serde(default)]
    pub security: Option<SmtpSecurity>,
}

/// Never shows the API key.
impl std::fmt::Debug for MailConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MailConfig")
            .field("provider", &self.provider)
            .field("from", &self.from)
            .field(
                "resend_api_key",
                &self.resend_api_key.as_ref().map(|_| "<redacted>"),
            )
            .field("smtp", &self.smtp)
            .finish()
    }
}

fn default_smtp_port() -> u16 {
    465
}

/// Never shows the password (configs get logged when they fail to load).
impl std::fmt::Debug for SmtpConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SmtpConfig")
            .field("host", &self.host)
            .field("port", &self.port)
            .field("username", &self.username)
            .field("password", &"<redacted>")
            .field("security", &self.security)
            .finish()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SmtpSecurity {
    Tls,
    Starttls,
    None,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MailProvider {
    /// Write mail to the log (the default until a provider is configured).
    Log,
    Resend,
    /// Any SMTP server, e.g. a hosted mailbox (see `mail.smtp`).
    Smtp,
}

impl Default for AuthConfig {
    fn default() -> Self {
        Self {
            signup_open: true,
            cookie_secure: None,
            session_idle_hours: 24,
            session_max_days: 7,
            remember_days: 30,
            code_ttl_secs: 15 * 60,
            code_max_attempts: 5,
            resend_cooldown_secs: 30,
            reset_ttl_secs: 30 * 60,
            breach_check: true,
            proxy_hops: 0,
            signup_ttl_hours: 24,
            max_code_sends: 5,
            audit_retention_days: 365,
            step_up_ttl_secs: 300,
            step_up_grace_secs: 300,
            device_code_ttl_secs: 900,
            device_poll_interval_secs: 5,
            access_token_ttl_secs: 3600,
            refresh_token_ttl_days: 30,
            device_session_max_days: 365,
            refresh_reuse_grace_secs: 30,
            oauth_clients: vec!["bit".into(), "lorx-mobile".into()],
        }
    }
}

impl Default for MailConfig {
    fn default() -> Self {
        Self {
            provider: MailProvider::Log,
            from: "Lorx <noreply@localhost>".into(),
            resend_api_key: None,
            smtp: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct LogConfig {
    pub format: LogFormat,
    /// A `tracing` filter directive, e.g. `info,lorx_server=debug`.
    pub filter: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LogFormat {
    Pretty,
    Json,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            // bit's default host is http://localhost:4040
            listen: SocketAddr::from(([127, 0, 0, 1], 4040)),
            data_dir: PathBuf::from("data"),
            database_url: None,
            public_url: None,
            otlp_endpoint: None,
            request_timeout_ms: 30_000,
            web_url: None,
            secret_key: None,
            cors_origins: Vec::new(),
            log: LogConfig::default(),
            auth: AuthConfig::default(),
            mail: MailConfig::default(),
            repos: RepoConfig::default(),
            git: GitConfig::default(),
            ssh: SshConfig::default(),
            live: LiveConfig::default(),
            github: None,
            google: None,
            github_app: None,
            runner_pools: Vec::new(),
            actions: ActionsConfig::default(),
            secrets: SecretsConfig::default(),
        }
    }
}

impl Default for LogConfig {
    fn default() -> Self {
        Self {
            format: LogFormat::Pretty,
            filter: "info".into(),
        }
    }
}

impl Config {
    /// Defaults, then `file` (if given), then `LORX_*` variables.
    pub fn load(file: Option<&Path>) -> Result<Self, Box<figment::Error>> {
        let mut fig = Figment::from(Serialized::defaults(Config::default()));
        if let Some(file) = file {
            fig = fig.merge(Toml::file_exact(file));
        }
        fig.merge(Env::prefixed("LORX_").split("__"))
            .extract()
            .map_err(Box::new)
    }

    /// Whether cookies carry `Secure` (and the `__Host-` prefix).
    pub fn cookies_secure(&self) -> bool {
        self.auth.cookie_secure.unwrap_or_else(|| {
            self.public_url
                .as_deref()
                .is_some_and(|u| u.starts_with("https://"))
        })
    }

    /// Where links in emails point: the web app.
    /// Where this server is reached (API and git): `public_url`, or the listen address.
    pub fn public_base(&self) -> String {
        self.public_url
            .clone()
            .unwrap_or_else(|| format!("http://{}", self.listen))
            .trim_end_matches('/')
            .to_owned()
    }

    pub fn web_base(&self) -> String {
        self.web_url
            .clone()
            .or_else(|| self.public_url.clone())
            .unwrap_or_else(|| format!("http://{}", self.listen))
            .trim_end_matches('/')
            .to_owned()
    }

    /// The database to use: the configured URL, or SQLite inside the data directory.
    pub fn database_url(&self) -> String {
        match &self.database_url {
            Some(url) => url.clone(),
            None => format!(
                "sqlite://{}?mode=rwc",
                self.data_dir.join("lorx.db").display()
            ),
        }
    }
}
