//! Types shared by every Lorx component: repositories, refs, events.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

/// `owner/name`, the address of a repository on a Lorx host.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct RepoSlug {
    pub owner: String,
    pub name: String,
}

impl std::str::FromStr for RepoSlug {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.split_once('/') {
            Some((o, n)) if !o.is_empty() && !n.is_empty() && !n.contains('/') => Ok(Self {
                owner: o.into(),
                name: n.trim_end_matches(".git").into(),
            }),
            _ => Err(format!("expected owner/name, got {s:?}")),
        }
    }
}

/// Everything that can trigger the actions engine or the review engine.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Event {
    /// One ref changed by a push: created (`before` is all zeros), updated, or deleted
    /// (`after` is all zeros).
    Push {
        repo: RepoSlug,
        r#ref: String,
        before: String,
        after: String,
        /// Whether `before` is not an ancestor of `after`: a force-push, or a moved tag.
        #[serde(default)]
        forced: bool,
        /// The account that pushed.
        #[serde(default)]
        pusher: Option<String>,
        /// The `ref_updates` row this came from (and `refs/lorx/history/<id>`, when the old
        /// head was kept).
        #[serde(default)]
        ref_update_id: Option<String>,
    },
    /// `head` and `base` are branch names; `head_sha` the head's commit when the event was
    /// written (absent in events from before HAL-1737).
    ChangeRequestOpened {
        repo: RepoSlug,
        number: u64,
        head: String,
        base: String,
        #[serde(default)]
        head_sha: Option<String>,
    },
    /// See [`Event::ChangeRequestOpened`]. CI acts on one only while its `head_sha` is still the
    /// request's head: an event a later push has overtaken is left to that push's own.
    ChangeRequestUpdated {
        repo: RepoSlug,
        number: u64,
        head: String,
        base: String,
        #[serde(default)]
        head_sha: Option<String>,
    },
    /// A comment on a change request written, edited, deleted, or its thread resolved or
    /// reopened (`action`). Not a change to the request itself: nothing that runs on pushes
    /// and new revisions runs on this.
    ChangeRequestCommented {
        repo: RepoSlug,
        number: u64,
        /// `created` (a new thread or a reply), `edited`, `deleted`, `resolved`, `unresolved`.
        #[serde(default = "created")]
        action: String,
        comment: String,
        /// The thread's first comment, for a reply.
        #[serde(default)]
        thread: Option<String>,
        author: String,
    },
    /// Whether a change request merges cleanly was worked out again: `clean`, `conflicts` or
    /// `unrelated`.
    ChangeRequestMergeability {
        repo: RepoSlug,
        number: u64,
        state: String,
        #[serde(default)]
        conflicts: Vec<String>,
    },
    /// A review: `approve`, `request_changes` or `comment`.
    ChangeRequestReviewed {
        repo: RepoSlug,
        number: u64,
        verdict: String,
        author: String,
    },
    Schedule {
        repo: RepoSlug,
        cron: String,
    },
    Manual {
        repo: RepoSlug,
        workflow: String,
    },
    /// A run was recorded: by a push, a change request, a schedule or by hand. `status` is
    /// `queued`, or `error` for a workflow that could not be planned.
    RunCreated {
        repo: RepoSlug,
        run: String,
        number: u64,
        workflow: String,
        trigger: String,
        commit: String,
        #[serde(default)]
        branch: Option<String>,
        status: String,
    },
    /// A run's status changed: `queued`, `running`, `passed`, `failed` or `cancelled`.
    RunUpdated {
        repo: RepoSlug,
        run: String,
        number: u64,
        status: String,
        /// The run's attempt (a re-run is the next one).
        attempt: u32,
    },
    /// A job is ready for a runner: what it needs has passed, or its last runner stopped
    /// answering. A runner whose labels include `labels` may take it.
    JobQueued {
        repo: RepoSlug,
        run: String,
        number: u64,
        job: String,
        key: String,
        labels: Vec<String>,
        /// The attempt it will be when leased.
        attempt: u32,
    },
    /// A runner leased a job.
    JobStarted {
        repo: RepoSlug,
        run: String,
        number: u64,
        job: String,
        key: String,
        runner: String,
        attempt: u32,
    },
    /// A job ended: `passed`, `cached`, `failed`, `cancelled` or `not_run`.
    JobFinished {
        repo: RepoSlug,
        run: String,
        number: u64,
        job: String,
        key: String,
        status: String,
        attempt: u32,
    },
}

impl Event {
    /// The kind, as stored and as sent to subscribers: `push`, `change_request_opened`, ...
    pub fn kind(&self) -> &'static str {
        match self {
            Event::Push { .. } => "push",
            Event::ChangeRequestOpened { .. } => "change_request_opened",
            Event::ChangeRequestUpdated { .. } => "change_request_updated",
            Event::ChangeRequestCommented { .. } => "change_request_commented",
            Event::ChangeRequestReviewed { .. } => "change_request_reviewed",
            Event::ChangeRequestMergeability { .. } => "change_request_mergeability",
            Event::Schedule { .. } => "schedule",
            Event::Manual { .. } => "manual",
            Event::RunCreated { .. } => "run_created",
            Event::RunUpdated { .. } => "run_updated",
            Event::JobQueued { .. } => "job_queued",
            Event::JobStarted { .. } => "job_started",
            Event::JobFinished { .. } => "job_finished",
        }
    }

    /// The run an event is about: its id and number.
    pub fn run(&self) -> Option<(&str, u64)> {
        match self {
            Event::RunCreated { run, number, .. }
            | Event::RunUpdated { run, number, .. }
            | Event::JobQueued { run, number, .. }
            | Event::JobStarted { run, number, .. }
            | Event::JobFinished { run, number, .. } => Some((run, *number)),
            _ => None,
        }
    }

    pub fn repo(&self) -> &RepoSlug {
        match self {
            Event::Push { repo, .. }
            | Event::ChangeRequestOpened { repo, .. }
            | Event::ChangeRequestUpdated { repo, .. }
            | Event::ChangeRequestCommented { repo, .. }
            | Event::ChangeRequestReviewed { repo, .. }
            | Event::ChangeRequestMergeability { repo, .. }
            | Event::Schedule { repo, .. }
            | Event::Manual { repo, .. }
            | Event::RunCreated { repo, .. }
            | Event::RunUpdated { repo, .. }
            | Event::JobQueued { repo, .. }
            | Event::JobStarted { repo, .. }
            | Event::JobFinished { repo, .. } => repo,
        }
    }
}

fn created() -> String {
    "created".into()
}

/// The object id git uses for "no object": the `before` of a created ref, the `after` of a
/// deleted one.
pub const ZERO_OID: &str = "0000000000000000000000000000000000000000";

/// Whether `oid` is all zeros (SHA-1 or SHA-256 length).
pub fn is_zero_oid(oid: &str) -> bool {
    !oid.is_empty() && oid.bytes().all(|b| b == b'0')
}

/// A rule on the branches of one repository whose names match `pattern`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BranchRule {
    pub id: String,
    pub repo_id: String,
    /// A branch name, or a glob: `*` matches within one path segment, `**` across segments
    /// (`release/*`, `hotfix/**`).
    pub pattern: String,
    /// Refuse pushes that are not fast-forwards.
    pub block_force_push: bool,
    /// Refuse deleting the branch.
    pub block_deletion: bool,
    /// Refuse direct pushes that update the branch: it changes only by merging a change
    /// request. Creating it is still allowed, so the first push to an empty repository works.
    pub require_change_request: bool,
    /// A change request into the branch merges only once every CI run on its head has passed
    /// (HAL-1504).
    pub require_checks: bool,
    /// A change request into the branch can't merge while the review of its change finds
    /// something at least this severe (HAL-1504). `None`: the review doesn't block.
    pub review_block_at: Option<ReviewLevel>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

impl BranchRule {
    /// Whether this rule applies to `branch` (a name without `refs/heads/`).
    pub fn matches(&self, branch: &str) -> bool {
        glob_match(self.pattern.as_bytes(), branch.as_bytes())
    }
}

/// A review finding's severity, as a branch rule names the least severe one that blocks a
/// merge: the review engine's severities, most severe first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ReviewLevel {
    Critical,
    High,
    Medium,
    Low,
    Info,
}

impl ReviewLevel {
    pub const ALL: [ReviewLevel; 5] = [
        ReviewLevel::Critical,
        ReviewLevel::High,
        ReviewLevel::Medium,
        ReviewLevel::Low,
        ReviewLevel::Info,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            ReviewLevel::Critical => "critical",
            ReviewLevel::High => "high",
            ReviewLevel::Medium => "medium",
            ReviewLevel::Low => "low",
            ReviewLevel::Info => "info",
        }
    }

    pub fn parse(s: &str) -> Option<ReviewLevel> {
        ReviewLevel::ALL.into_iter().find(|l| l.as_str() == s)
    }

    /// Whether a finding of severity `found` is at least as severe as this level.
    pub fn blocks(self, found: ReviewLevel) -> bool {
        found <= self
    }
}

/// `*` matches any run of characters except `/`; `**` matches any run including `/`, and
/// `**/` may also match nothing (`a/**/b` matches `a/b`).
///
/// Dynamic programming over (pattern position, text position): time and memory are
/// O(pattern × text) whatever the pattern, so no rule can make matching blow up (a
/// backtracking matcher takes seconds on `**a**a**a**a**ab` against 80 characters).
pub fn glob_match(pattern: &[u8], text: &[u8]) -> bool {
    // Tokens: a literal byte, `*`, `**`, or `**/` (which may match nothing).
    #[derive(Clone, Copy)]
    enum Tok {
        Lit(u8),
        Star,
        DoubleStar,
        DoubleStarSlash,
    }
    let mut toks = Vec::with_capacity(pattern.len());
    let mut i = 0;
    while i < pattern.len() {
        if pattern[i] == b'*' {
            if pattern.get(i + 1) == Some(&b'*') {
                if pattern.get(i + 2) == Some(&b'/') {
                    toks.push(Tok::DoubleStarSlash);
                    i += 3;
                } else {
                    toks.push(Tok::DoubleStar);
                    i += 2;
                }
                // Further stars add nothing.
                while pattern.get(i) == Some(&b'*') {
                    i += 1;
                }
            } else {
                toks.push(Tok::Star);
                i += 1;
            }
        } else {
            toks.push(Tok::Lit(pattern[i]));
            i += 1;
        }
    }
    // row[j]: the tokens so far match text[..j].
    let n = text.len();
    let mut row = vec![false; n + 1];
    row[0] = true;
    for tok in toks {
        let mut next = vec![false; n + 1];
        match tok {
            Tok::Lit(c) => {
                for j in 0..n {
                    next[j + 1] = row[j] && text[j] == c;
                }
            }
            Tok::Star => {
                // Extends a match over any bytes but `/`.
                for j in 0..=n {
                    next[j] = row[j] || (j > 0 && next[j - 1] && text[j - 1] != b'/');
                }
            }
            Tok::DoubleStar => {
                for j in 0..=n {
                    next[j] = row[j] || (j > 0 && next[j - 1]);
                }
            }
            Tok::DoubleStarSlash => {
                // Nothing, or any run of bytes that ends in `/`.
                let mut started = false; // some earlier position matched so far
                for j in 0..=n {
                    if j > 0 && started && text[j - 1] == b'/' {
                        next[j] = true;
                    }
                    if row[j] {
                        next[j] = true;
                        started = true;
                    }
                }
            }
        }
        row = next;
    }
    row[n]
}

/// Who can see a repository.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Visibility {
    /// Anyone, signed in or not, can read it.
    Public,
    /// Only its owner (and, from Step 1c, people the owner grants access) can see that it
    /// exists.
    Private,
}

impl Visibility {
    pub fn as_str(self) -> &'static str {
        match self {
            Visibility::Public => "public",
            Visibility::Private => "private",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "public" => Some(Visibility::Public),
            "private" => Some(Visibility::Private),
            _ => None,
        }
    }
}

/// A hosted repository. Its bare git directory lives at `<data>/repos/<id>.git`, keyed by id so
/// renames and transfers never move files.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Repo {
    pub id: String,
    /// The owning account. Step 1c adds organisations as owners.
    pub owner_id: String,
    pub owner_username: String,
    /// As created; unique per owner case-insensitively.
    pub name: String,
    pub description: String,
    pub visibility: Visibility,
    pub default_branch: String,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    /// Soft-deleted: restorable until `purge_after`, then removed with its git data.
    pub deleted_at: Option<DateTime<Utc>>,
    pub purge_after: Option<DateTime<Utc>>,
}

impl Repo {
    pub fn slug(&self) -> RepoSlug {
        RepoSlug {
            owner: self.owner_username.clone(),
            name: self.name.clone(),
        }
    }
}

/// How much of one area a token may touch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Level {
    #[default]
    None,
    Read,
    Write,
}

/// A token's permission per repository area.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Permissions {
    pub code: Level,
    pub change_requests: Level,
    pub issues: Level,
    pub runs: Level,
    pub releases: Level,
    /// Create repositories under the token's own account. Off unless granted: a token minted
    /// before this existed keeps exactly what it had.
    pub create_repos: bool,
}

impl Permissions {
    pub fn is_empty(&self) -> bool {
        *self == Permissions::default()
    }
}

/// Which repositories a token reaches.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RepoScope {
    /// Every repository the token's owner owns.
    AllMine,
    /// One repository, by id.
    Repo(String),
    /// Every repository of an organisation, by id (Step 1c).
    Org(String),
}

/// A credential that is not a browser session.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TokenKind {
    /// A personal access token (`lorx_pat_`).
    Pat,
    /// A short-lived access token a device received through the device flow (`lorx_at_`),
    /// tied to that device's session.
    Access,
}

impl TokenKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            TokenKind::Pat => "pat",
            TokenKind::Access => "access",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "pat" => Some(TokenKind::Pat),
            "access" => Some(TokenKind::Access),
            _ => None,
        }
    }
}

/// A token as stored: never its secret.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Token {
    pub id: String,
    pub user_id: String,
    pub kind: TokenKind,
    pub name: String,
    /// The secret's last four characters, for telling tokens apart.
    pub last4: String,
    pub repo_scope: RepoScope,
    pub permissions: Permissions,
    pub created_at: DateTime<Utc>,
    pub expires_at: DateTime<Utc>,
    /// Renewals never extend past this (a year after creation).
    pub max_expires_at: DateTime<Utc>,
    pub last_used_at: Option<DateTime<Utc>>,
    pub last_used_ip: Option<String>,
    pub revoked_at: Option<DateTime<Utc>>,
    /// For an access token: the device session it belongs to. It dies with that session.
    pub session_id: Option<String>,
}

impl Token {
    pub fn live_at(&self, now: DateTime<Utc>) -> bool {
        self.revoked_at.is_none() && self.expires_at > now
    }
}

/// This Lorx installation: created on first start, stable for the life of the data.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Instance {
    pub id: String,
    pub created_at: DateTime<Utc>,
}

/// A person's account.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct User {
    pub id: String,
    /// As the person typed it; unique case-insensitively.
    pub username: String,
    pub name: String,
    pub created_at: DateTime<Utc>,
    /// When the primary email was confirmed. Unverified accounts cannot sign in.
    pub verified_at: Option<DateTime<Utc>>,
    pub disabled_at: Option<DateTime<Utc>>,
    /// Changes when the password does; signs device cookies so a reset invalidates them.
    pub security_stamp: String,
    /// `free` or `pro`. Everyone is on Free until Pro opens.
    pub plan: String,
}

/// An email address on an account.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Email {
    pub id: String,
    pub user_id: String,
    pub address: String,
    pub primary: bool,
    pub verified_at: Option<DateTime<Utc>>,
}

/// How a session was signed in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SignInMethod {
    Password,
    EmailCode,
    Passkey,
    Github,
    Google,
    DeviceCode,
    Sso,
}

impl SignInMethod {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Password => "password",
            Self::EmailCode => "email_code",
            Self::Passkey => "passkey",
            Self::Github => "github",
            Self::Google => "google",
            Self::DeviceCode => "device_code",
            Self::Sso => "sso",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "password" => Self::Password,
            "email_code" => Self::EmailCode,
            "passkey" => Self::Passkey,
            "github" => Self::Github,
            "google" => Self::Google,
            "device_code" => Self::DeviceCode,
            "sso" => Self::Sso,
            _ => return None,
        })
    }
}

/// A signed-in session: a browser, `bit` on a laptop, the phone app.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Session {
    pub id: String,
    pub user_id: String,
    pub method: SignInMethod,
    /// "Firefox on Linux", "bit 0.3.1 on MacBook Pro"
    pub name: String,
    pub ip: Option<String>,
    pub created_at: DateTime<Utc>,
    pub last_used_at: DateTime<Utc>,
    pub expires_at: DateTime<Utc>,
    pub remember: bool,
}

/// Who did something, for audit and timelines.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Actor {
    User { id: String },
    Anonymous,
    System,
}

/// One security-relevant event. Append-only.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuditEvent {
    pub id: String,
    pub occurred_at: DateTime<Utc>,
    pub actor: Actor,
    /// `auth.signin`, `token.create`, …
    pub action: String,
    /// The account the event concerns, when there is one (a failed sign-in names its target).
    pub subject_user_id: Option<String>,
    pub ip: Option<String>,
    pub user_agent: Option<String>,
    pub request_id: String,
    pub details: serde_json::Value,
}

#[cfg(test)]
mod tests {
    use super::glob_match;

    fn m(p: &str, t: &str) -> bool {
        glob_match(p.as_bytes(), t.as_bytes())
    }

    #[test]
    fn globs() {
        assert!(m("main", "main"));
        assert!(!m("main", "main2"));
        assert!(m("release/*", "release/1.0"));
        assert!(!m("release/*", "release/1.0/hotfix"));
        assert!(!m("release/*", "release"));
        assert!(m("release/**", "release/1.0/hotfix"));
        assert!(m("**", "anything/at/all"));
        assert!(m("*", "main"));
        assert!(!m("*", "feat/x"));
        assert!(m("feat-*", "feat-login"));
        assert!(m("a/**/b", "a/b"));
        assert!(m("a/**/b", "a/x/y/b"));
        assert!(!m("a/**/b", "a/x/c"));
        assert!(m("a/**/b", "a/x/b"));
        assert!(!m("a/**/b", "a/xb"));
        assert!(m("**/b", "b"));
        assert!(m("**/b", "x/y/b"));
        assert!(!m("*/b", "x/y/b"));
        assert!(m("a*c", "abbc"));
        assert!(!m("a*c", "ab/c"));
    }

    #[test]
    fn no_pattern_is_slow() {
        let text = "a".repeat(1000);
        let started = std::time::Instant::now();
        for p in [
            "**a**a**a**a**a**a**a**ab",
            "*a*a*a*a*a*a*a*a*ab",
            &"*a".repeat(120),
        ] {
            assert!(!m(p, &text) || p.ends_with('a'));
        }
        assert!(started.elapsed() < std::time::Duration::from_millis(200));
    }
}
