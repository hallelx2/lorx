//! Types shared by every Lorx component: repositories, refs, events.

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
    Push { repo: RepoSlug, r#ref: String, before: String, after: String },
    ChangeRequestOpened { repo: RepoSlug, number: u64, head: String, base: String },
    ChangeRequestUpdated { repo: RepoSlug, number: u64, head: String, base: String },
    Schedule { repo: RepoSlug, cron: String },
    Manual { repo: RepoSlug, workflow: String },
}
