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
