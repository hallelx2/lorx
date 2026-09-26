//! An account's contributions and activity (HAL-1597): a year of commits (by verified email, on
//! default branches), change requests and reviews, day by day; the repositories most recently
//! committed to; and a feed of what they did. Only repositories the viewer can read count.

use std::collections::{BTreeMap, HashMap};

use axum::{
    Json,
    extract::{Path, Query, State},
};
use chrono::{DateTime, Duration, NaiveDate, Utc};
use lorx_core::{Repo, User, Visibility};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};

use crate::{
    authz::{Action, Area, Principal, Resource, permit},
    error::{ApiError, ApiResult, ErrorBody},
    state::AppState,
};

/// At most this many commits are read for one calendar (a year of very busy work).
const MAX_COMMITS: u64 = 50_000;

#[derive(Deserialize, IntoParams)]
pub struct ContributionRange {
    /// The first day, `YYYY-MM-DD` (default: a year before `to`).
    pub from: Option<NaiveDate>,
    /// The last day, `YYYY-MM-DD` (default: today, UTC).
    pub to: Option<NaiveDate>,
}

#[derive(Serialize, ToSchema)]
pub struct ContributionDay {
    /// `YYYY-MM-DD`: the author's own day for commits, UTC for the rest.
    pub date: String,
    pub count: u64,
}

#[derive(Serialize, ToSchema)]
pub struct ContributedRepo {
    /// `owner/name`
    pub full_name: String,
    pub owner: String,
    pub name: String,
    /// `public` or `private`
    pub visibility: String,
    pub description: String,
    /// Commits in the range.
    pub commits: u64,
    /// The latest of them.
    pub last_commit_at: DateTime<Utc>,
}

#[derive(Serialize, ToSchema)]
pub struct Contributions {
    pub username: String,
    pub from: String,
    pub to: String,
    /// Everything below, added up.
    pub total: u64,
    pub commits: u64,
    pub change_requests: u64,
    pub reviews: u64,
    /// Days with at least one contribution, in order.
    pub days: Vec<ContributionDay>,
    /// The repositories committed to in the range, most recently first.
    pub repos: Vec<ContributedRepo>,
}

#[derive(Deserialize, IntoParams)]
pub struct ActivityPage {
    /// Only activity before this instant: the previous page's `next_before`.
    pub before: Option<DateTime<Utc>>,
    /// Up to 50 items; 20 by default.
    pub limit: Option<u64>,
}

#[derive(Serialize, ToSchema)]
pub struct ActivityCommit {
    pub sha: String,
    pub summary: String,
}

#[derive(Serialize, ToSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ActivityItem {
    /// Commits to one repository on one day.
    Commits {
        repo: String,
        date: String,
        count: u64,
        at: DateTime<Utc>,
        /// The newest few.
        commits: Vec<ActivityCommit>,
    },
    ChangeRequestOpened {
        repo: String,
        number: i64,
        title: String,
        /// Its state now.
        state: String,
        at: DateTime<Utc>,
    },
    ChangeRequestMerged {
        repo: String,
        number: i64,
        title: String,
        at: DateTime<Utc>,
    },
    Review {
        repo: String,
        number: i64,
        title: String,
        /// `approve`, `request_changes` or `comment`
        verdict: String,
        at: DateTime<Utc>,
    },
}

impl ActivityItem {
    fn at(&self) -> DateTime<Utc> {
        match self {
            ActivityItem::Commits { at, .. }
            | ActivityItem::ChangeRequestOpened { at, .. }
            | ActivityItem::ChangeRequestMerged { at, .. }
            | ActivityItem::Review { at, .. } => *at,
        }
    }
}

#[derive(Serialize, ToSchema)]
pub struct Activity {
    pub items: Vec<ActivityItem>,
    /// Pass as `before` for the next page; `null` at the end.
    pub next_before: Option<DateTime<Utc>>,
}

async fn account(state: &AppState, username: &str) -> ApiResult<User> {
    state
        .store
        .user_by_username(username)
        .await?
        .filter(|u| u.disabled_at.is_none())
        .ok_or_else(|| ApiError::not_found("No such user."))
}

/// The repositories among `ids` the viewer can read, by id: nothing from a private repository
/// the viewer cannot see, and nothing from a deleted one, ever reaches an answer.
async fn readable(
    state: &AppState,
    principal: &Principal,
    ids: Vec<String>,
) -> ApiResult<HashMap<String, Repo>> {
    let mut out = HashMap::new();
    let mut seen = std::collections::HashSet::new();
    for id in ids {
        if !seen.insert(id.clone()) {
            continue;
        }
        if let Some(r) = state.store.repo_by_id(&id).await?
            && r.deleted_at.is_none()
            && permit(principal, Action::Read(Area::Code), &Resource::Repo(&r)).is_ok()
        {
            out.insert(id, r);
        }
    }
    Ok(out)
}

fn full_name(r: &Repo) -> String {
    format!("{}/{}", r.owner_username, r.name)
}

fn day_start(d: NaiveDate) -> DateTime<Utc> {
    d.and_hms_opt(0, 0, 0).expect("midnight").and_utc()
}

/// An account's contributions over a range of days (a year by default): commits to default
/// branches (by the account's verified emails, on the author's own day), change requests
/// opened and reviews given, with the repositories most recently committed to. Only what the
/// viewer can read counts.
#[utoipa::path(
    get,
    path = "/users/{username}/contributions",
    tag = "users",
    params(("username" = String, Path), ContributionRange),
    responses(
        (status = 200, body = Contributions),
        (status = 404, body = ErrorBody),
        (status = 422, body = ErrorBody)
    )
)]
pub async fn contributions(
    State(state): State<AppState>,
    principal: Principal,
    Path(username): Path<String>,
    Query(range): Query<ContributionRange>,
) -> ApiResult<Json<Contributions>> {
    let user = account(&state, &username).await?;
    let to = range.to.unwrap_or_else(|| Utc::now().date_naive());
    let from = range.from.unwrap_or(to - Duration::days(364));
    if from > to {
        return Err(ApiError::field("from", "Must be on or before `to`."));
    }
    if (to - from).num_days() > 370 {
        return Err(ApiError::field("from", "Ask for a year at most."));
    }
    let (from_s, to_s) = (from.to_string(), to.to_string());
    // A commit's day is the author's own, up to 14 hours either side of UTC: read a day more at
    // each end and keep the ones whose day is in range.
    let lo = day_start(from) - Duration::days(1);
    let hi = day_start(to) + Duration::days(2);
    let keys = state.store.verified_email_keys(&user.id).await?;
    let commits = state
        .store
        .commits_by_emails(&keys, lo, hi, MAX_COMMITS)
        .await?
        .into_iter()
        .filter(|c| c.authored_day >= from_s && c.authored_day <= to_s)
        .collect::<Vec<_>>();
    let (crs, reviews) = (
        state
            .store
            .change_requests_opened_by(
                &user.id,
                day_start(from),
                day_start(to) + Duration::days(1),
                10_000,
            )
            .await?,
        state
            .store
            .reviews_by(
                &user.id,
                day_start(from),
                day_start(to) + Duration::days(1),
                10_000,
            )
            .await?,
    );
    let ids: Vec<String> = commits
        .iter()
        .map(|c| c.repo_id.clone())
        .chain(crs.iter().map(|c| c.repo_id.clone()))
        .chain(reviews.iter().map(|r| r.repo_id.clone()))
        .collect();
    let repos = readable(&state, &principal, ids).await?;

    let mut days: BTreeMap<String, u64> = BTreeMap::new();
    let mut per_repo: HashMap<&str, (u64, DateTime<Utc>)> = HashMap::new();
    let mut n_commits = 0;
    for c in commits.iter().filter(|c| repos.contains_key(&c.repo_id)) {
        *days.entry(c.authored_day.clone()).or_default() += 1;
        let e = per_repo.entry(&c.repo_id).or_insert((0, c.authored_at));
        e.0 += 1;
        e.1 = e.1.max(c.authored_at);
        n_commits += 1;
    }
    let mut n_crs = 0;
    for c in crs.iter().filter(|c| repos.contains_key(&c.repo_id)) {
        *days.entry(c.at.date_naive().to_string()).or_default() += 1;
        n_crs += 1;
    }
    let mut n_reviews = 0;
    for r in reviews.iter().filter(|r| repos.contains_key(&r.repo_id)) {
        *days.entry(r.at.date_naive().to_string()).or_default() += 1;
        n_reviews += 1;
    }
    let mut top: Vec<ContributedRepo> = per_repo
        .into_iter()
        .filter_map(|(id, (n, last))| {
            let r = repos.get(id)?;
            Some(ContributedRepo {
                full_name: full_name(r),
                owner: r.owner_username.clone(),
                name: r.name.clone(),
                visibility: match r.visibility {
                    Visibility::Public => "public",
                    Visibility::Private => "private",
                }
                .to_owned(),
                description: r.description.clone(),
                commits: n,
                last_commit_at: last,
            })
        })
        .collect();
    top.sort_by(|a, b| {
        b.last_commit_at
            .cmp(&a.last_commit_at)
            .then_with(|| a.full_name.cmp(&b.full_name))
    });
    Ok(Json(Contributions {
        username: user.username,
        from: from_s,
        to: to_s,
        total: n_commits + n_crs + n_reviews,
        commits: n_commits,
        change_requests: n_crs,
        reviews: n_reviews,
        days: days
            .into_iter()
            .map(|(date, count)| ContributionDay { date, count })
            .collect(),
        repos: top,
    }))
}

/// What an account has been doing, newest first: commits to default branches (grouped by
/// repository and day), change requests opened and merged, and reviews. Only what the viewer can
/// read.
#[utoipa::path(
    get,
    path = "/users/{username}/activity",
    tag = "users",
    params(("username" = String, Path), ActivityPage),
    responses((status = 200, body = Activity), (status = 404, body = ErrorBody))
)]
pub async fn activity(
    State(state): State<AppState>,
    principal: Principal,
    Path(username): Path<String>,
    Query(page): Query<ActivityPage>,
) -> ApiResult<Json<Activity>> {
    let user = account(&state, &username).await?;
    let limit = page.limit.unwrap_or(20).clamp(1, 50);
    let before = page
        .before
        .unwrap_or_else(|| Utc::now() + Duration::minutes(1));
    // Before anything git can date, and inside every backend's timestamp range (Postgres stops
    // at 4713 BC; chrono's minimum is far earlier).
    let since = day_start(NaiveDate::from_ymd_opt(1900, 1, 1).expect("a date"));
    // Enough of each source to fill a page after grouping and filtering; commits come in
    // groups, so read more of them.
    let keys = state.store.verified_email_keys(&user.id).await?;
    let commits = state
        .store
        .commits_by_emails(&keys, since, before, limit * 25)
        .await?;
    let opened = state
        .store
        .change_requests_opened_by(&user.id, since, before, limit)
        .await?;
    let merged = state
        .store
        .change_requests_merged_by(&user.id, since, before, limit)
        .await?;
    let reviews = state
        .store
        .reviews_by(&user.id, since, before, limit)
        .await?;
    let ids: Vec<String> = commits
        .iter()
        .map(|c| c.repo_id.clone())
        .chain(opened.iter().map(|c| c.repo_id.clone()))
        .chain(merged.iter().map(|c| c.repo_id.clone()))
        .chain(reviews.iter().map(|r| r.repo_id.clone()))
        .collect();
    let repos = readable(&state, &principal, ids).await?;
    let name = |id: &str| repos.get(id).map(full_name);

    // Each item with the oldest instant it covers: the next page starts below that, so a
    // day's commits are never shown twice.
    let mut items: Vec<(ActivityItem, DateTime<Utc>)> = Vec::new();
    // Commits grouped by repository and day, in the order their newest commit came.
    let mut groups: Vec<(String, String, Vec<&lorx_db::AuthoredCommit>)> = Vec::new();
    let commits_read = commits.len() as u64;
    for c in &commits {
        let Some(repo) = name(&c.repo_id) else {
            continue;
        };
        match groups
            .iter_mut()
            .find(|(r, d, _)| *r == repo && *d == c.authored_day)
        {
            Some(g) => g.2.push(c),
            None => groups.push((repo, c.authored_day.clone(), vec![c])),
        }
    }
    for (repo, date, list) in groups {
        let oldest = list.last().map_or(before, |c| c.authored_at);
        items.push((
            ActivityItem::Commits {
                repo,
                date,
                count: list.len() as u64,
                at: list[0].authored_at,
                commits: list
                    .iter()
                    .take(5)
                    .map(|c| ActivityCommit {
                        sha: c.sha.clone(),
                        summary: c.summary.clone(),
                    })
                    .collect(),
            },
            oldest,
        ));
    }
    for c in &opened {
        if let Some(repo) = name(&c.repo_id) {
            items.push((
                ActivityItem::ChangeRequestOpened {
                    repo,
                    number: c.number,
                    title: c.title.clone(),
                    state: c.state.clone(),
                    at: c.at,
                },
                c.at,
            ));
        }
    }
    for c in &merged {
        if let Some(repo) = name(&c.repo_id) {
            items.push((
                ActivityItem::ChangeRequestMerged {
                    repo,
                    number: c.number,
                    title: c.title.clone(),
                    at: c.at,
                },
                c.at,
            ));
        }
    }
    for r in &reviews {
        if let Some(repo) = name(&r.repo_id) {
            items.push((
                ActivityItem::Review {
                    repo,
                    number: r.number,
                    title: r.title.clone(),
                    verdict: r.verdict.clone(),
                    at: r.at,
                },
                r.at,
            ));
        }
    }
    items.sort_by_key(|(i, _)| std::cmp::Reverse(i.at()));
    // More may follow when any source filled what was asked of it or the page overflowed.
    let more = commits_read >= limit * 25
        || opened.len() as u64 >= limit
        || merged.len() as u64 >= limit
        || reviews.len() as u64 >= limit
        || items.len() as u64 > limit;
    // The page: the first `limit` items, then anything else newer than the oldest instant they
    // cover (else the next page, which starts below that instant, would never show it).
    let cut = items
        .iter()
        .take(limit as usize)
        .map(|(_, oldest)| *oldest)
        .min();
    let page: Vec<ActivityItem> = items
        .into_iter()
        .enumerate()
        .filter(|(n, (i, _))| (*n as u64) < limit || cut.is_some_and(|c| i.at() >= c))
        .map(|(_, (i, _))| i)
        .collect();
    Ok(Json(Activity {
        items: page,
        next_before: if more { cut } else { None },
    }))
}
