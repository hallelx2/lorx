//! The merge gate (HAL-1504): what a change request's base branch rules require before it can
//! merge, beyond merging cleanly.
//!
//! - `require_checks`: every CI run on the head has passed. The latest run of each workflow on
//!   that commit counts (a re-run replaces its first attempt), and there must be at least one.
//! - `review_block_at`: the review of the change (its merge base against its head, the engine
//!   and report `bit review` uses) finds nothing at least that severe.
//!
//! Several rules can match a base: the gate takes the strictest of each setting. The merge
//! endpoint refuses while anything blocks, auto-merge waits, and the change request shows why.

use gix::ObjectId;
use lorx_core::{Repo, ReviewLevel};
use lorx_db::RunFilter;
use serde::Serialize;
use utoipa::ToSchema;

use crate::{api::code::with_repo, error::ApiResult, state::AppState};

/// One reason a change request can't merge yet.
#[derive(Debug, Clone, Serialize, ToSchema, PartialEq, Eq)]
pub struct Blocker {
    /// `checks` (CI on the head) or `review` (findings in the change).
    pub kind: String,
    /// It can clear by itself: CI still to run or finish, or the review still to be read.
    pub pending: bool,
    pub message: String,
    /// What it rests on, one line each: the runs, or the findings with where they are.
    pub details: Vec<String>,
}

/// What the rules on a base branch ask of a merge into it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Required {
    pub checks: bool,
    pub review_block_at: Option<ReviewLevel>,
}

impl Required {
    pub fn any(&self) -> bool {
        self.checks || self.review_block_at.is_some()
    }
}

/// The strictest of the rules on `base` that match it.
pub async fn required(state: &AppState, repo_id: &str, base: &str) -> ApiResult<Required> {
    let mut req = Required::default();
    for rule in state.store.branch_rules(repo_id).await? {
        if !rule.matches(base) {
            continue;
        }
        req.checks |= rule.require_checks;
        // Info is the strictest: it blocks on anything.
        req.review_block_at = match (req.review_block_at, rule.review_block_at) {
            (Some(a), Some(b)) => Some(a.max(b)),
            (a, b) => a.or(b),
        };
    }
    Ok(req)
}

/// Why a change request from `head` into `base` (meeting at `merge_base`) can't merge yet.
/// Empty: nothing in the gate stops it.
pub async fn blockers(
    state: &AppState,
    repo: &Repo,
    base: &str,
    head: &str,
    merge_base: Option<&str>,
) -> ApiResult<Vec<Blocker>> {
    let req = required(state, &repo.id, base).await?;
    let mut out = Vec::new();
    if req.checks {
        out.extend(checks(state, repo, head).await?);
    }
    if let Some(level) = req.review_block_at {
        out.extend(review(state, repo, head, merge_base, level).await);
    }
    Ok(out)
}

fn short(sha: &str) -> &str {
    &sha[..sha.len().min(7)]
}

async fn checks(state: &AppState, repo: &Repo, head: &str) -> ApiResult<Option<Blocker>> {
    let filter = RunFilter {
        commit: Some(head.to_owned()),
        ..Default::default()
    };
    let runs = state.store.runs_of_repo(&repo.id, &filter, 100).await?;
    // Newest first: the first of each workflow is its latest.
    let mut latest: Vec<&lorx_db::Run> = Vec::new();
    for r in &runs {
        if !latest.iter().any(|l| l.workflow == r.workflow) {
            latest.push(r);
        }
    }
    if latest.is_empty() {
        return Ok(Some(Blocker {
            kind: "checks".into(),
            pending: true,
            message: format!(
                "Waiting for CI: no run on {} yet. A workflow in .lorx/actions runs on every push.",
                short(head)
            ),
            details: Vec::new(),
        }));
    }
    let running: Vec<&&lorx_db::Run> = latest
        .iter()
        .filter(|r| matches!(r.status.as_str(), "queued" | "running"))
        .collect();
    let failed: Vec<&&lorx_db::Run> = latest
        .iter()
        .filter(|r| matches!(r.status.as_str(), "failed" | "cancelled" | "error"))
        .collect();
    if failed.is_empty() && running.is_empty() {
        return Ok(None);
    }
    let line = |r: &lorx_db::Run| format!("{} #{}: {}", r.workflow, r.number, r.status);
    let details = failed
        .iter()
        .chain(running.iter())
        .map(|r| line(r))
        .collect();
    Ok(Some(if failed.is_empty() {
        Blocker {
            kind: "checks".into(),
            pending: true,
            message: format!("Waiting for CI on {} to finish.", short(head)),
            details,
        }
    } else {
        Blocker {
            kind: "checks".into(),
            pending: false,
            message: format!(
                "CI didn't pass on {}: {}. Fix it and push, or re-run it.",
                short(head),
                failed
                    .iter()
                    .map(|r| format!("{} #{} {}", r.workflow, r.number, r.status))
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
            details,
        }
    }))
}

async fn review(
    state: &AppState,
    repo: &Repo,
    head: &str,
    merge_base: Option<&str>,
    level: ReviewLevel,
) -> Option<Blocker> {
    let parse = |s: &str| ObjectId::from_hex(s.as_bytes()).ok();
    let Some(head_id) = parse(head) else {
        return Some(unread(head, "its head isn't a commit id"));
    };
    let base_id = merge_base.and_then(parse);
    let report = match with_repo(state, repo, move |r| {
        crate::code_review::review(r, base_id, head_id)
    })
    .await
    {
        Ok(r) => r,
        Err(e) => {
            tracing::warn!(error = %e.message(), repo = %repo.id, head, "the merge gate's review failed");
            return Some(unread(head, e.message()));
        }
    };
    let blocking: Vec<&lorx_review::Finding> = report
        .review
        .findings
        .iter()
        .filter(|f| ReviewLevel::parse(f.severity.as_str()).is_some_and(|s| level.blocks(s)))
        .collect();
    if blocking.is_empty() {
        return None;
    }
    let n = blocking.len();
    Some(Blocker {
        kind: "review".into(),
        pending: false,
        message: format!(
            "The review found {n} finding{} at {} or above in this change. Fix {} and push.",
            if n == 1 { "" } else { "s" },
            level.as_str(),
            if n == 1 { "it" } else { "them" },
        ),
        details: blocking
            .iter()
            .map(|f| {
                let at = if f.at.line > 0 {
                    format!("{}:{}", f.at.path, f.at.line)
                } else {
                    f.at.path.clone()
                };
                format!("{} {} at {at}: {}", f.severity.as_str(), f.rule, f.message)
            })
            .collect(),
    })
}

/// The review couldn't be read: it blocks (a gate that can't look must not open), and may
/// clear when looked at again.
fn unread(head: &str, why: &str) -> Blocker {
    Blocker {
        kind: "review".into(),
        pending: true,
        message: format!(
            "The review of {} couldn't run ({why}), so the merge waits for it.",
            short(head)
        ),
        details: Vec::new(),
    }
}

/// The one message a refused merge carries: every blocker, in order.
pub fn refusal(blockers: &[Blocker]) -> String {
    blockers
        .iter()
        .map(|b| {
            if b.details.is_empty() {
                b.message.clone()
            } else {
                format!("{} {}", b.message, b.details.join("; "))
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn info_is_the_strictest_level_and_blocks_on_everything() {
        assert!(ReviewLevel::Info.blocks(ReviewLevel::Critical));
        assert!(ReviewLevel::Info.blocks(ReviewLevel::Info));
        assert!(ReviewLevel::High.blocks(ReviewLevel::Critical));
        assert!(ReviewLevel::High.blocks(ReviewLevel::High));
        assert!(!ReviewLevel::High.blocks(ReviewLevel::Medium));
        assert!(!ReviewLevel::Critical.blocks(ReviewLevel::High));
        // Two rules on a base: the stricter wins.
        assert_eq!(ReviewLevel::High.max(ReviewLevel::Low), ReviewLevel::Low);
    }

    #[test]
    fn a_refusal_names_every_blocker_and_what_it_rests_on() {
        let b = vec![
            Blocker {
                kind: "checks".into(),
                pending: true,
                message: "Waiting for CI on abc1234 to finish.".into(),
                details: vec!["ci #3: running".into()],
            },
            Blocker {
                kind: "review".into(),
                pending: false,
                message:
                    "The review found 1 finding at high or above in this change. Fix it and push."
                        .into(),
                details: vec!["high builtin:data-leak/no-secrets-in-logs at src/a.rs:2: x".into()],
            },
        ];
        let m = refusal(&b);
        assert!(m.contains("ci #3: running"), "{m}");
        assert!(m.contains("src/a.rs:2"), "{m}");
    }
}
