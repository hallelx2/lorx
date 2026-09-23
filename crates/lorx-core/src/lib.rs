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
    Push {
        repo: RepoSlug,
        r#ref: String,
        before: String,
        after: String,
    },
    ChangeRequestOpened {
        repo: RepoSlug,
        number: u64,
        head: String,
        base: String,
    },
    ChangeRequestUpdated {
        repo: RepoSlug,
        number: u64,
        head: String,
        base: String,
    },
    Schedule {
        repo: RepoSlug,
        cron: String,
    },
    Manual {
        repo: RepoSlug,
        workflow: String,
    },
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
