//! Runs, their jobs and their logs (HAL-1611): the scheduler's state. A job waits until what it
//! needs has passed, is queued, is leased to one runner at a time for a while (heartbeats
//! extend the lease), and goes back to the queue when the lease runs out, up to
//! [`MAX_ATTEMPTS`] times. Every change of state is one conditional update, so two runners can
//! never hold the same job and a late heartbeat cannot revive a cancelled one.

use std::collections::HashMap;

use chrono::{DateTime, Duration, Utc};
use lorx_core::{Event, RepoSlug};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, ConnectionTrait, DatabaseTransaction, EntityTrait,
    PaginatorTrait, QueryFilter, QueryOrder, QuerySelect, Set, TransactionTrait,
    sea_query::{Expr, ExprTrait},
};

use crate::{
    Backend, Error, NewEvent, Store,
    entity::{repos, run_jobs, run_log_lines, runs, users},
    new_id,
};

/// Leases a job may lose before it fails.
pub const MAX_ATTEMPTS: i32 = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JobStatus {
    Waiting,
    Queued,
    Running,
    Passed,
    Cached,
    Failed,
    Cancelled,
    NotRun,
}

impl JobStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            JobStatus::Waiting => "waiting",
            JobStatus::Queued => "queued",
            JobStatus::Running => "running",
            JobStatus::Passed => "passed",
            JobStatus::Cached => "cached",
            JobStatus::Failed => "failed",
            JobStatus::Cancelled => "cancelled",
            JobStatus::NotRun => "not_run",
        }
    }

    pub fn parse(s: &str) -> JobStatus {
        match s {
            "queued" => JobStatus::Queued,
            "running" => JobStatus::Running,
            "passed" => JobStatus::Passed,
            "cached" => JobStatus::Cached,
            "failed" => JobStatus::Failed,
            "cancelled" => JobStatus::Cancelled,
            "not_run" => JobStatus::NotRun,
            _ => JobStatus::Waiting,
        }
    }

    pub fn finished(self) -> bool {
        matches!(
            self,
            JobStatus::Passed
                | JobStatus::Cached
                | JobStatus::Failed
                | JobStatus::Cancelled
                | JobStatus::NotRun
        )
    }

    fn succeeded(self) -> bool {
        matches!(self, JobStatus::Passed | JobStatus::Cached)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Run {
    pub id: String,
    pub repo_id: String,
    pub number: i64,
    pub workflow: String,
    pub trigger: String,
    /// JSON.
    pub trigger_detail: String,
    pub actor_id: Option<String>,
    pub commit_sha: String,
    pub branch: Option<String>,
    /// queued | running | passed | failed | cancelled | error
    pub status: String,
    pub attempt: i32,
    /// JSON: the workflow's problems, for a run that could not be planned.
    pub problems: String,
    pub created_at: DateTime<Utc>,
    pub started_at: Option<DateTime<Utc>>,
    pub finished_at: Option<DateTime<Utc>>,
    /// Its workflow's `fail_fast: false`: a failure stops only what needs it. Otherwise (the
    /// default) the first job to fail ends the run (HAL-2145).
    pub keep_going: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunJob {
    pub id: String,
    pub run_id: String,
    pub key: String,
    pub job: String,
    pub level: i32,
    pub needs: Vec<String>,
    /// JSON: what a runner needs to run it.
    pub spec: String,
    pub labels: Vec<String>,
    pub status: JobStatus,
    pub runner_id: Option<String>,
    pub lease_until: Option<DateTime<Utc>>,
    pub attempt: i32,
    /// JSON: the steps' outcomes, and any error.
    pub result: String,
    pub created_at: DateTime<Utc>,
    pub queued_at: Option<DateTime<Utc>>,
    pub started_at: Option<DateTime<Utc>>,
    pub finished_at: Option<DateTime<Utc>>,
}

pub struct NewRun {
    pub repo_id: String,
    pub workflow: String,
    pub trigger: String,
    pub trigger_detail: String,
    pub actor_id: Option<String>,
    pub commit_sha: String,
    pub branch: Option<String>,
    /// JSON array; non-empty (with no jobs) records a run that could not be planned.
    pub problems: String,
    /// Its workflow's `fail_fast: false`.
    pub keep_going: bool,
    pub jobs: Vec<NewRunJob>,
}

pub struct NewRunJob {
    pub key: String,
    pub job: String,
    pub level: i32,
    pub needs: Vec<String>,
    pub spec: String,
    pub labels: Vec<String>,
}

/// A job a runner has just been given.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Leased {
    pub job: RunJob,
    pub run: Run,
}

#[derive(Debug, Clone, Default)]
pub struct RunFilter {
    pub status: Option<String>,
    pub branch: Option<String>,
    pub commit: Option<String>,
    /// Runs numbered below this.
    pub before: Option<i64>,
}

fn json_list(s: &str) -> Vec<String> {
    serde_json::from_str(s).unwrap_or_default()
}

fn run(m: runs::Model) -> Run {
    Run {
        id: m.id,
        repo_id: m.repo_id,
        number: m.number,
        workflow: m.workflow,
        trigger: m.trigger,
        trigger_detail: m.trigger_detail,
        actor_id: m.actor_id,
        commit_sha: m.commit_sha,
        branch: m.branch,
        status: m.status,
        attempt: m.attempt,
        problems: m.problems,
        created_at: m.created_at,
        started_at: m.started_at,
        finished_at: m.finished_at,
        keep_going: m.keep_going,
    }
}

fn job(m: run_jobs::Model) -> RunJob {
    RunJob {
        needs: json_list(&m.needs),
        labels: json_list(&m.labels),
        status: JobStatus::parse(&m.status),
        id: m.id,
        run_id: m.run_id,
        key: m.key,
        job: m.job,
        level: m.level,
        spec: m.spec,
        runner_id: m.runner_id,
        lease_until: m.lease_until,
        attempt: m.attempt,
        result: m.result,
        created_at: m.created_at,
        queued_at: m.queued_at,
        started_at: m.started_at,
        finished_at: m.finished_at,
    }
}

async fn set_job_status(
    db: &impl ConnectionTrait,
    id: &str,
    from: &[JobStatus],
    to: JobStatus,
    extra: impl FnOnce(sea_orm::UpdateMany<run_jobs::Entity>) -> sea_orm::UpdateMany<run_jobs::Entity>,
) -> Result<bool, Error> {
    let q = run_jobs::Entity::update_many()
        .col_expr(run_jobs::Column::Status, Expr::value(to.as_str()))
        .filter(run_jobs::Column::Id.eq(id))
        .filter(run_jobs::Column::Status.is_in(from.iter().map(|s| s.as_str())));
    Ok(extra(q).exec(db).await?.rows_affected == 1)
}

/// A stable 64-bit key for a named lock (FNV-1a): the same on every server and build.
fn lock_key(name: &str) -> i64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in name.bytes() {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h as i64
}

/// A run as it stood inside a transaction, before the transaction changed it: comparing it
/// with the run afterwards gives the events the change reports. Diffing, rather than an event
/// at each update, covers every path, including the jobs [`settle`] moves on as a consequence.
#[derive(Debug, Default)]
struct Before {
    /// `None`: the run is being created.
    run: Option<(String, i32)>,
    /// Each job's status and attempt, by id.
    jobs: HashMap<String, (JobStatus, i32)>,
}

impl Before {
    /// The run as it is now. Take it after the run's lock and before changing anything.
    async fn of(db: &impl ConnectionTrait, run_id: &str) -> Result<Self, Error> {
        let run = runs::Entity::find_by_id(run_id.to_owned())
            .one(db)
            .await?
            .map(|r| (r.status, r.attempt));
        let jobs = run_jobs::Entity::find()
            .filter(run_jobs::Column::RunId.eq(run_id))
            .all(db)
            .await?
            .into_iter()
            .map(|j| (j.id, (JobStatus::parse(&j.status), j.attempt)))
            .collect();
        Ok(Self { run, jobs })
    }

    /// A run that did not exist before this transaction.
    fn created() -> Self {
        Self::default()
    }
}

/// `owner/name` of a repository, read in the transaction.
async fn repo_slug(db: &impl ConnectionTrait, repo_id: &str) -> Result<RepoSlug, Error> {
    let r = repos::Entity::find_by_id(repo_id.to_owned())
        .one(db)
        .await?
        .ok_or(Error::RunNotFound)?;
    let owner = users::Entity::find_by_id(r.owner_id.clone())
        .one(db)
        .await?
        .map(|u| u.username)
        .unwrap_or_default();
    Ok(RepoSlug {
        owner,
        name: r.name,
    })
}

/// What changed in a run since `before`, as outbox events: a new run first, then jobs that
/// finished, started and were queued (in plan order within each), then the run's own status.
async fn changes(
    db: &impl ConnectionTrait,
    run_id: &str,
    before: &Before,
) -> Result<Vec<NewEvent>, Error> {
    let r = runs::Entity::find_by_id(run_id.to_owned())
        .one(db)
        .await?
        .ok_or(Error::RunNotFound)?;
    let mut jobs = run_jobs::Entity::find()
        .filter(run_jobs::Column::RunId.eq(run_id))
        .all(db)
        .await?;
    jobs.sort_by_key(|j| j.position);
    let repo = repo_slug(db, &r.repo_id).await?;
    let number = r.number as u64;
    let mut finished = Vec::new();
    let mut started = Vec::new();
    let mut queued = Vec::new();
    for j in &jobs {
        let now = (JobStatus::parse(&j.status), j.attempt);
        if before.jobs.get(&j.id) == Some(&now) {
            continue;
        }
        let (status, attempt) = now;
        let attempt = u32::try_from(attempt).unwrap_or(0);
        match status {
            JobStatus::Queued => queued.push(Event::JobQueued {
                repo: repo.clone(),
                run: r.id.clone(),
                number,
                job: j.id.clone(),
                key: j.key.clone(),
                labels: json_list(&j.labels),
                attempt: attempt + 1,
            }),
            JobStatus::Running => started.push(Event::JobStarted {
                repo: repo.clone(),
                run: r.id.clone(),
                number,
                job: j.id.clone(),
                key: j.key.clone(),
                runner: j.runner_id.clone().unwrap_or_default(),
                attempt,
            }),
            s if s.finished() => finished.push(Event::JobFinished {
                repo: repo.clone(),
                run: r.id.clone(),
                number,
                job: j.id.clone(),
                key: j.key.clone(),
                status: s.as_str().to_owned(),
                attempt,
            }),
            // Waiting: nothing for anyone to act on yet.
            _ => {}
        }
    }
    let mut events = Vec::new();
    if before.run.is_none() {
        events.push(Event::RunCreated {
            repo: repo.clone(),
            run: r.id.clone(),
            number,
            workflow: r.workflow.clone(),
            trigger: r.trigger.clone(),
            commit: r.commit_sha.clone(),
            branch: r.branch.clone(),
            status: r.status.clone(),
        });
    }
    events.extend(finished);
    events.extend(started);
    events.extend(queued);
    if let Some((status, attempt)) = &before.run
        && (*status != r.status || *attempt != r.attempt)
    {
        events.push(Event::RunUpdated {
            repo,
            run: r.id.clone(),
            number,
            status: r.status.clone(),
            attempt: u32::try_from(r.attempt).unwrap_or(0),
        });
    }
    Ok(events
        .into_iter()
        .map(|e| NewEvent {
            kind: e.kind().to_owned(),
            repo_id: Some(r.repo_id.clone()),
            payload: serde_json::to_string(&e).expect("event serialises"),
        })
        .collect())
}

impl Store {
    /// Serialises the transactions that work on one thing (a run, a repository's numbering, a
    /// job's log) until this transaction ends. It must be the transaction's first statement.
    ///
    /// On Postgres, an advisory lock per name: without it, two jobs of a run finishing at once
    /// would each settle the run without seeing the other's result, and what needs both would
    /// wait forever. On SQLite, one writer at a time already, but a transaction that reads
    /// before it writes fails at once (WAL, SQLITE_BUSY_SNAPSHOT) if another commits in
    /// between: writing first makes it the writer where the busy timeout does wait.
    async fn lock(&self, txn: &DatabaseTransaction, name: &str) -> Result<(), Error> {
        match self.backend() {
            Backend::Postgres => {
                txn.execute_unprepared(&format!(
                    "SELECT pg_advisory_xact_lock({})",
                    lock_key(name)
                ))
                .await?;
            }
            // `begin_write` made the transaction SQLite's one writer already.
            Backend::Sqlite => {}
        }
        Ok(())
    }

    /// Writes what changed in `run_id` since `before` to the outbox, then commits. The outbox
    /// lock is taken here, after the run's: every transaction that holds both takes them in that
    /// order, so they cannot deadlock.
    async fn commit_run(
        &self,
        txn: DatabaseTransaction,
        run_id: &str,
        before: &Before,
    ) -> Result<(), Error> {
        let events = changes(&txn, run_id, before).await?;
        if events.is_empty() {
            txn.commit().await?;
            return Ok(());
        }
        self.lock_outbox(&txn).await?;
        Self::insert_events(&txn, events).await?;
        self.commit_events(txn).await
    }
}

/// Moves a run's waiting jobs on: queued once all they need succeeded, not run once any of it
/// did not; then brings the run's own status up to date. Returns the run's status.
///
/// A run fails fast unless its workflow says `fail_fast: false` (HAL-2145): once a job has
/// failed, nothing else of the run is worth a machine's time. Jobs not started don't run, and
/// running ones are cancelled, which their runners learn at their next heartbeat. Each says which
/// job's failure stopped it.
async fn settle(
    db: &impl ConnectionTrait,
    run_id: &str,
    now: DateTime<Utc>,
) -> Result<String, Error> {
    let keep_going = runs::Entity::find_by_id(run_id.to_owned())
        .one(db)
        .await?
        .ok_or(Error::RunNotFound)?
        .keep_going;
    loop {
        let jobs: Vec<RunJob> = run_jobs::Entity::find()
            .filter(run_jobs::Column::RunId.eq(run_id))
            .all(db)
            .await?
            .into_iter()
            .map(job)
            .collect();
        let status_of = |k: &str| jobs.iter().find(|j| j.key == k).map(|j| j.status);
        let mut moved = false;
        // The first job to fail, by when it finished.
        let failed = jobs
            .iter()
            .filter(|j| j.status == JobStatus::Failed)
            .min_by_key(|j| (j.finished_at, j.key.clone()));
        if !keep_going && let Some(failed) = failed {
            let why = format!("the run failed: {} failed", failed.key);
            let not_run = serde_json::json!({ "error": why }).to_string();
            let stopped = serde_json::json!({ "error": format!("stopped: {why}") }).to_string();
            for j in jobs.iter().filter(|j| !j.status.finished()) {
                moved |= if j.status == JobStatus::Running {
                    set_job_status(
                        db,
                        &j.id,
                        &[JobStatus::Running],
                        JobStatus::Cancelled,
                        |q| {
                            q.col_expr(run_jobs::Column::FinishedAt, Expr::value(now))
                                .col_expr(
                                    run_jobs::Column::LeaseUntil,
                                    Expr::value(Option::<DateTime<Utc>>::None),
                                )
                                .col_expr(run_jobs::Column::Result, Expr::value(stopped.as_str()))
                        },
                    )
                    .await?
                } else {
                    set_job_status(
                        db,
                        &j.id,
                        &[JobStatus::Waiting, JobStatus::Queued],
                        JobStatus::NotRun,
                        |q| {
                            q.col_expr(run_jobs::Column::FinishedAt, Expr::value(now))
                                .col_expr(run_jobs::Column::Result, Expr::value(not_run.as_str()))
                        },
                    )
                    .await?
                };
            }
            if moved {
                continue;
            }
        }
        for j in jobs.iter().filter(|j| j.status == JobStatus::Waiting) {
            let needs: Vec<Option<JobStatus>> = j.needs.iter().map(|n| status_of(n)).collect();
            if needs
                .iter()
                .any(|s| matches!(s, Some(s) if s.finished() && !s.succeeded()))
            {
                moved |= set_job_status(db, &j.id, &[JobStatus::Waiting], JobStatus::NotRun, |q| {
                    q.col_expr(run_jobs::Column::FinishedAt, Expr::value(now))
                        .col_expr(
                            run_jobs::Column::Result,
                            Expr::value(r#"{"error":"a job it needs did not pass"}"#),
                        )
                })
                .await?;
            } else if needs.iter().all(|s| s.is_none_or(|s| s.succeeded())) {
                moved |= set_job_status(db, &j.id, &[JobStatus::Waiting], JobStatus::Queued, |q| {
                    q.col_expr(run_jobs::Column::QueuedAt, Expr::value(now))
                })
                .await?;
            }
        }
        if !moved {
            // The run: finished once every job is; then failed, cancelled or passed.
            let all_done = jobs.iter().all(|j| j.status.finished());
            let status = if jobs.is_empty() {
                None
            } else if all_done {
                Some(if jobs.iter().any(|j| j.status == JobStatus::Failed) {
                    "failed"
                } else if jobs.iter().any(|j| j.status == JobStatus::Cancelled) {
                    "cancelled"
                } else if jobs.iter().any(|j| j.status == JobStatus::NotRun) {
                    "failed"
                } else {
                    "passed"
                })
            } else if jobs
                .iter()
                .any(|j| j.status == JobStatus::Running || j.status.finished())
            {
                Some("running")
            } else {
                Some("queued")
            };
            let current = runs::Entity::find_by_id(run_id.to_owned())
                .one(db)
                .await?
                .ok_or(Error::RunNotFound)?;
            let Some(status) = status else {
                return Ok(current.status);
            };
            if current.status != status {
                let mut q = runs::Entity::update_many()
                    .col_expr(runs::Column::Status, Expr::value(status))
                    .filter(runs::Column::Id.eq(run_id));
                if all_done {
                    q = q.col_expr(runs::Column::FinishedAt, Expr::value(now));
                } else {
                    q = q.col_expr(
                        runs::Column::FinishedAt,
                        Expr::value(Option::<DateTime<Utc>>::None),
                    );
                }
                q.exec(db).await?;
            }
            return Ok(status.to_owned());
        }
    }
}

impl Store {
    /// Records a run and its jobs, numbered after the repository's last run, and queues what can
    /// start. A run with problems and no jobs is recorded as `error`.
    pub async fn create_run(&self, new: NewRun) -> Result<Run, Error> {
        let now = Utc::now();
        // Numbers are unique per repository; two runs created at once retry the loser.
        for _ in 0..5 {
            let txn = self.begin_write().await?;
            // Numbering is per repository: one run numbered at a time.
            self.lock(&txn, &format!("runs-of:{}", new.repo_id)).await?;
            let last = runs::Entity::find()
                .filter(runs::Column::RepoId.eq(new.repo_id.as_str()))
                .order_by_desc(runs::Column::Number)
                .one(&txn)
                .await?
                .map_or(0, |r| r.number);
            let id = new_id();
            let status = if new.jobs.is_empty() {
                "error"
            } else {
                "queued"
            };
            let inserted = runs::ActiveModel {
                id: Set(id.clone()),
                repo_id: Set(new.repo_id.clone()),
                number: Set(last + 1),
                workflow: Set(new.workflow.clone()),
                trigger: Set(new.trigger.clone()),
                trigger_detail: Set(new.trigger_detail.clone()),
                actor_id: Set(new.actor_id.clone()),
                commit_sha: Set(new.commit_sha.clone()),
                branch: Set(new.branch.clone()),
                status: Set(status.to_owned()),
                attempt: Set(1),
                problems: Set(new.problems.clone()),
                created_at: Set(now),
                started_at: Set(None),
                finished_at: Set(new.jobs.is_empty().then_some(now)),
                keep_going: Set(new.keep_going),
            }
            .insert(&txn)
            .await;
            if let Err(e) = inserted {
                let _ = txn.rollback().await;
                if e.to_string().to_lowercase().contains("unique") {
                    continue;
                }
                return Err(e.into());
            }
            for (position, j) in new.jobs.iter().enumerate() {
                run_jobs::ActiveModel {
                    id: Set(new_id()),
                    run_id: Set(id.clone()),
                    key: Set(j.key.clone()),
                    job: Set(j.job.clone()),
                    level: Set(j.level),
                    position: Set(position as i32),
                    needs: Set(serde_json::to_string(&j.needs).expect("serialises")),
                    spec: Set(j.spec.clone()),
                    labels: Set(serde_json::to_string(&j.labels).expect("serialises")),
                    status: Set(JobStatus::Waiting.as_str().to_owned()),
                    runner_id: Set(None),
                    lease_until: Set(None),
                    attempt: Set(0),
                    result: Set("{}".to_owned()),
                    created_at: Set(now),
                    queued_at: Set(None),
                    started_at: Set(None),
                    finished_at: Set(None),
                    job_token_hash: Set(None),
                    log_lines: Set(0),
                    log_bytes: Set(0),
                    log_truncated: Set(false),
                }
                .insert(&txn)
                .await?;
            }
            settle(&txn, &id, now).await?;
            let created = runs::Entity::find_by_id(id.clone())
                .one(&txn)
                .await?
                .ok_or(Error::RunNotFound)?;
            self.commit_run(txn, &id, &Before::created()).await?;
            return Ok(run(created));
        }
        Err(Error::RunNumbering)
    }

    pub async fn run_by_number(&self, repo_id: &str, number: i64) -> Result<Option<Run>, Error> {
        Ok(runs::Entity::find()
            .filter(runs::Column::RepoId.eq(repo_id))
            .filter(runs::Column::Number.eq(number))
            .one(&self.db)
            .await?
            .map(run))
    }

    /// The runs an event already started, one per workflow (events are delivered at least
    /// once).
    pub async fn runs_for_event(&self, repo_id: &str, event_id: &str) -> Result<Vec<Run>, Error> {
        Ok(runs::Entity::find()
            .filter(runs::Column::RepoId.eq(repo_id))
            .filter(runs::Column::TriggerDetail.contains(format!("\"event\":\"{event_id}\"")))
            .all(&self.db)
            .await?
            .into_iter()
            .map(run)
            .collect())
    }

    pub async fn run_by_id(&self, id: &str) -> Result<Option<Run>, Error> {
        Ok(runs::Entity::find_by_id(id.to_owned())
            .one(&self.db)
            .await?
            .map(run))
    }

    /// Queued and running runs of a repository, newest first.
    pub async fn unfinished_runs_of_repo(&self, repo_id: &str) -> Result<Vec<Run>, Error> {
        Ok(runs::Entity::find()
            .filter(runs::Column::RepoId.eq(repo_id))
            .filter(runs::Column::Status.is_in(["queued", "running"]))
            .order_by_desc(runs::Column::Number)
            .all(&self.db)
            .await?
            .into_iter()
            .map(run)
            .collect())
    }

    /// Replaces a run's trigger detail. Used to record why a GitHub run was cancelled.
    pub async fn set_run_trigger_detail(&self, run_id: &str, detail: &str) -> Result<(), Error> {
        runs::Entity::update_many()
            .col_expr(runs::Column::TriggerDetail, Expr::value(detail.to_owned()))
            .filter(runs::Column::Id.eq(run_id))
            .exec(&self.db)
            .await?;
        Ok(())
    }

    /// Reads a run's trigger detail, applies `revise`, and writes it back in one transaction,
    /// so a concurrent cancellation reason is not replaced by a stale snapshot.
    pub async fn revise_run_trigger_detail(
        &self,
        run_id: &str,
        revise: impl FnOnce(&str) -> String,
    ) -> Result<(), Error> {
        let txn = self.begin_write().await?;
        // Lock the row before reading it, so a concurrent revision cannot write a stale copy.
        runs::Entity::update_many()
            .col_expr(
                runs::Column::TriggerDetail,
                Expr::col(runs::Column::TriggerDetail),
            )
            .filter(runs::Column::Id.eq(run_id))
            .exec(&txn)
            .await?;
        let Some(row) = runs::Entity::find_by_id(run_id.to_owned())
            .one(&txn)
            .await?
        else {
            txn.commit().await?;
            return Ok(());
        };
        let detail = revise(&row.trigger_detail);
        runs::Entity::update_many()
            .col_expr(runs::Column::TriggerDetail, Expr::value(detail))
            .filter(runs::Column::Id.eq(run_id))
            .exec(&txn)
            .await?;
        txn.commit().await?;
        Ok(())
    }

    /// GitHub-triggered runs, newest first, for reconciling Check Runs after a failed update.
    /// `before` is the `(created_at, id)` of the last run from the previous page.
    pub async fn github_triggered_runs(
        &self,
        limit: u64,
        before: Option<(DateTime<Utc>, String)>,
    ) -> Result<Vec<Run>, Error> {
        let mut query = runs::Entity::find().filter(runs::Column::Trigger.eq("github"));
        if let Some((created, id)) = before {
            query = query.filter(
                sea_orm::Condition::any()
                    .add(runs::Column::CreatedAt.lt(created))
                    .add(
                        sea_orm::Condition::all()
                            .add(runs::Column::CreatedAt.eq(created))
                            .add(runs::Column::Id.lt(id)),
                    ),
            );
        }
        Ok(query
            .order_by_desc(runs::Column::CreatedAt)
            .order_by_desc(runs::Column::Id)
            .limit(limit)
            .all(&self.db)
            .await?
            .into_iter()
            .map(run)
            .collect())
    }

    /// A repository's runs, newest first.
    pub async fn runs_of_repo(
        &self,
        repo_id: &str,
        filter: &RunFilter,
        limit: u64,
    ) -> Result<Vec<Run>, Error> {
        let mut q = runs::Entity::find().filter(runs::Column::RepoId.eq(repo_id));
        if let Some(s) = &filter.status {
            q = q.filter(runs::Column::Status.eq(s.as_str()));
        }
        if let Some(b) = &filter.branch {
            q = q.filter(runs::Column::Branch.eq(b.as_str()));
        }
        if let Some(c) = &filter.commit {
            q = q.filter(runs::Column::CommitSha.eq(c.as_str()));
        }
        if let Some(n) = filter.before {
            q = q.filter(runs::Column::Number.lt(n));
        }
        Ok(q.order_by_desc(runs::Column::Number)
            .limit(limit)
            .all(&self.db)
            .await?
            .into_iter()
            .map(run)
            .collect())
    }

    /// A run's jobs, by level then as planned.
    pub async fn run_jobs(&self, run_id: &str) -> Result<Vec<RunJob>, Error> {
        Ok(run_jobs::Entity::find()
            .filter(run_jobs::Column::RunId.eq(run_id))
            .order_by_asc(run_jobs::Column::Position)
            .all(&self.db)
            .await?
            .into_iter()
            .map(job)
            .collect())
    }

    /// The jobs of several runs in one query, by run id, each run's as [`Store::run_jobs`]
    /// orders them.
    pub async fn jobs_of_runs(
        &self,
        run_ids: &[String],
    ) -> Result<HashMap<String, Vec<RunJob>>, Error> {
        let mut by_run: HashMap<String, Vec<RunJob>> = HashMap::new();
        if run_ids.is_empty() {
            return Ok(by_run);
        }
        for m in run_jobs::Entity::find()
            .filter(run_jobs::Column::RunId.is_in(run_ids.iter().map(String::as_str)))
            .order_by_asc(run_jobs::Column::Position)
            .all(&self.db)
            .await?
        {
            by_run.entry(m.run_id.clone()).or_default().push(job(m));
        }
        Ok(by_run)
    }

    pub async fn run_job(&self, id: &str) -> Result<Option<RunJob>, Error> {
        Ok(run_jobs::Entity::find_by_id(id.to_owned())
            .one(&self.db)
            .await?
            .map(job))
    }

    /// Gives `runner_id` the oldest queued job it can take (its labels include the job's) from
    /// one of `repos`, for `lease_for`, and records `job_token_hash` as that job's token. `None`
    /// when there is nothing for it. A runner is only ever offered jobs from repositories it
    /// serves: `repos` is never widened here.
    pub async fn lease_job(
        &self,
        runner_id: &str,
        labels: &[String],
        repos: &[String],
        lease_for: Duration,
        job_token_hash: &str,
    ) -> Result<Option<Leased>, Error> {
        if repos.is_empty() {
            return Ok(None);
        }
        let in_repos = sea_orm::sea_query::Query::select()
            .column(runs::Column::Id)
            .from(runs::Entity)
            .and_where(runs::Column::RepoId.is_in(repos.iter().cloned()))
            .to_owned();
        let now = Utc::now();
        // Oldest first, a page at a time: jobs this runner cannot take (a label it lacks) never
        // hide the ones behind them.
        // In the order jobs became ready, and within one run as planned; `after` is where the
        // previous page ended, in that same order.
        let mut after: Option<(Option<DateTime<Utc>>, String, i32)> = None;
        loop {
            let mut q = run_jobs::Entity::find()
                .filter(run_jobs::Column::Status.eq(JobStatus::Queued.as_str()))
                .filter(run_jobs::Column::RunId.in_subquery(in_repos.clone()))
                .order_by_asc(run_jobs::Column::QueuedAt)
                .order_by_asc(run_jobs::Column::RunId)
                .order_by_asc(run_jobs::Column::Position)
                .limit(200);
            if let Some((at, run, pos)) = &after {
                use sea_orm::Condition;
                q = q.filter(
                    Condition::any()
                        .add(run_jobs::Column::QueuedAt.gt(*at))
                        .add(
                            Condition::all()
                                .add(run_jobs::Column::QueuedAt.eq(*at))
                                .add(run_jobs::Column::RunId.gt(run.as_str())),
                        )
                        .add(
                            Condition::all()
                                .add(run_jobs::Column::QueuedAt.eq(*at))
                                .add(run_jobs::Column::RunId.eq(run.as_str()))
                                .add(run_jobs::Column::Position.gt(*pos)),
                        ),
                );
            }
            let page = q.all(&self.db).await?;
            let Some(last) = page.last() else {
                return Ok(None);
            };
            after = Some((last.queued_at, last.run_id.clone(), last.position));
            if let Some(leased) = self
                .lease_from(&page, runner_id, labels, lease_for, now, job_token_hash)
                .await?
            {
                return Ok(Some(leased));
            }
            if page.len() < 200 {
                return Ok(None);
            }
        }
    }

    async fn lease_from(
        &self,
        candidates: &[run_jobs::Model],
        runner_id: &str,
        labels: &[String],
        lease_for: Duration,
        now: DateTime<Utc>,
        job_token_hash: &str,
    ) -> Result<Option<Leased>, Error> {
        for c in candidates {
            let wanted: Vec<String> = json_list(&c.labels);
            if !wanted.iter().all(|l| labels.contains(l)) {
                continue;
            }
            let txn = self.begin_write().await?;
            self.lock(&txn, &format!("run:{}", c.run_id)).await?;
            let before = Before::of(&txn, &c.run_id).await?;
            let took = set_job_status(&txn, &c.id, &[JobStatus::Queued], JobStatus::Running, |q| {
                q.col_expr(run_jobs::Column::RunnerId, Expr::value(runner_id))
                    .col_expr(run_jobs::Column::LeaseUntil, Expr::value(now + lease_for))
                    .col_expr(
                        run_jobs::Column::Attempt,
                        Expr::col(run_jobs::Column::Attempt).add(1),
                    )
                    .col_expr(run_jobs::Column::StartedAt, Expr::value(now))
                    .col_expr(run_jobs::Column::JobTokenHash, Expr::value(job_token_hash))
                    // Each attempt gets the whole log allowance.
                    .col_expr(run_jobs::Column::LogLines, Expr::value(0i64))
                    .col_expr(run_jobs::Column::LogBytes, Expr::value(0i64))
                    .col_expr(run_jobs::Column::LogTruncated, Expr::value(false))
            })
            .await?;
            if !took {
                // Another runner got there first.
                txn.rollback().await?;
                continue;
            }
            // The runner must still exist and be taking jobs as the lease commits: one removed
            // or drained while it waited for work never gets a job (or its token). On Postgres
            // the row is locked until commit, so removing it waits for this lease and then
            // requeues it; SQLite's one writer at a time does the same.
            let mut q = crate::entity::runners::Entity::find_by_id(runner_id.to_owned())
                .filter(crate::entity::runners::Column::Draining.eq(false));
            if self.backend() == crate::Backend::Postgres {
                q = q.lock_shared();
            }
            if q.one(&txn).await?.is_none() {
                txn.rollback().await?;
                return Ok(None);
            }
            runs::Entity::update_many()
                .col_expr(runs::Column::StartedAt, Expr::value(now))
                .filter(runs::Column::Id.eq(c.run_id.as_str()))
                .filter(runs::Column::StartedAt.is_null())
                .exec(&txn)
                .await?;
            settle(&txn, &c.run_id, now).await?;
            let leased_job = run_jobs::Entity::find_by_id(c.id.clone())
                .one(&txn)
                .await?
                .ok_or(Error::RunNotFound)?;
            let leased_run = runs::Entity::find_by_id(c.run_id.clone())
                .one(&txn)
                .await?
                .ok_or(Error::RunNotFound)?;
            self.commit_run(txn, &c.run_id, &before).await?;
            return Ok(Some(Leased {
                job: job(leased_job),
                run: run(leased_run),
            }));
        }
        Ok(None)
    }

    /// Extends `runner_id`'s lease on a job. `false` when the job is no longer theirs to run
    /// (cancelled, or given to another runner after the lease ran out): the runner stops.
    pub async fn heartbeat_job(
        &self,
        job_id: &str,
        runner_id: &str,
        lease_for: Duration,
    ) -> Result<bool, Error> {
        let r = run_jobs::Entity::update_many()
            .col_expr(
                run_jobs::Column::LeaseUntil,
                Expr::value(Utc::now() + lease_for),
            )
            .filter(run_jobs::Column::Id.eq(job_id))
            .filter(run_jobs::Column::RunnerId.eq(runner_id))
            .filter(run_jobs::Column::Status.eq(JobStatus::Running.as_str()))
            .exec(&self.db)
            .await?;
        Ok(r.rows_affected == 1)
    }

    /// Records how a job `runner_id` ran went. `false` when it was no longer theirs.
    pub async fn finish_job(
        &self,
        job_id: &str,
        runner_id: &str,
        status: JobStatus,
        result: &str,
    ) -> Result<bool, Error> {
        let now = Utc::now();
        let Some(j) = run_jobs::Entity::find_by_id(job_id.to_owned())
            .one(&self.db)
            .await?
        else {
            return Ok(false);
        };
        let txn = self.begin_write().await?;
        self.lock(&txn, &format!("run:{}", j.run_id)).await?;
        let before = Before::of(&txn, &j.run_id).await?;
        let done = run_jobs::Entity::update_many()
            .col_expr(run_jobs::Column::Status, Expr::value(status.as_str()))
            .col_expr(run_jobs::Column::Result, Expr::value(result))
            .col_expr(run_jobs::Column::FinishedAt, Expr::value(now))
            .col_expr(
                run_jobs::Column::LeaseUntil,
                Expr::value(Option::<DateTime<Utc>>::None),
            )
            .col_expr(
                run_jobs::Column::JobTokenHash,
                Expr::value(Option::<String>::None),
            )
            .filter(run_jobs::Column::Id.eq(job_id))
            .filter(run_jobs::Column::RunnerId.eq(runner_id))
            .filter(run_jobs::Column::Status.eq(JobStatus::Running.as_str()))
            .exec(&txn)
            .await?
            .rows_affected
            == 1;
        if done {
            settle(&txn, &j.run_id, now).await?;
            self.commit_run(txn, &j.run_id, &before).await?;
        } else {
            // Not this runner's to finish: nothing changed, and nothing is reported.
            txn.rollback().await?;
        }
        Ok(done)
    }

    /// When the next lease runs out: the earliest `lease_until` among running jobs, or `None`
    /// with nothing running (HAL-2180). One read of the `run_jobs_lease` index.
    pub async fn next_lease_end(&self) -> Result<Option<DateTime<Utc>>, Error> {
        Ok(run_jobs::Entity::find()
            .select_only()
            .column(run_jobs::Column::LeaseUntil)
            .filter(run_jobs::Column::Status.eq(JobStatus::Running.as_str()))
            .filter(run_jobs::Column::LeaseUntil.is_not_null())
            .order_by_asc(run_jobs::Column::LeaseUntil)
            .into_tuple::<Option<DateTime<Utc>>>()
            .one(&self.db)
            .await?
            .flatten())
    }

    /// Puts jobs whose lease has run out back in the queue (or fails them after
    /// [`MAX_ATTEMPTS`]). Returns the ids of the runs changed.
    pub async fn requeue_expired(&self, now: DateTime<Utc>) -> Result<Vec<String>, Error> {
        let expired = run_jobs::Entity::find()
            .filter(run_jobs::Column::Status.eq(JobStatus::Running.as_str()))
            .filter(run_jobs::Column::LeaseUntil.lt(now))
            .all(&self.db)
            .await?;
        let mut touched = Vec::new();
        for j in expired {
            let txn = self.begin_write().await?;
            self.lock(&txn, &format!("run:{}", j.run_id)).await?;
            self.lock(&txn, &format!("log:{}", j.id)).await?;
            let before = Before::of(&txn, &j.run_id).await?;
            let lost = |q: sea_orm::UpdateMany<run_jobs::Entity>| {
                q.filter(run_jobs::Column::LeaseUntil.lt(now))
                    .col_expr(
                        run_jobs::Column::RunnerId,
                        Expr::value(Option::<String>::None),
                    )
                    .col_expr(
                        run_jobs::Column::LeaseUntil,
                        Expr::value(Option::<DateTime<Utc>>::None),
                    )
                    .col_expr(
                        run_jobs::Column::JobTokenHash,
                        Expr::value(Option::<String>::None),
                    )
            };
            let moved = if j.attempt < MAX_ATTEMPTS {
                set_job_status(&txn, &j.id, &[JobStatus::Running], JobStatus::Queued, |q| {
                    lost(q).col_expr(run_jobs::Column::QueuedAt, Expr::value(now))
                })
                .await?
            } else {
                set_job_status(&txn, &j.id, &[JobStatus::Running], JobStatus::Failed, |q| {
                    lost(q)
                        .col_expr(run_jobs::Column::FinishedAt, Expr::value(now))
                        .col_expr(
                            run_jobs::Column::Result,
                            Expr::value(format!(
                                r#"{{"error":"its runner stopped answering, {MAX_ATTEMPTS} times"}}"#
                            )),
                        )
                })
                .await?
            };
            if moved {
                append_lines(
                    &txn,
                    &j.id,
                    &[format!(
                        "(lorx: the runner stopped answering during attempt {}; {})",
                        j.attempt,
                        if j.attempt < MAX_ATTEMPTS {
                            "trying again"
                        } else {
                            "giving up"
                        }
                    )],
                    now,
                )
                .await?;
                settle(&txn, &j.run_id, now).await?;
                touched.push(j.run_id.clone());
                self.commit_run(txn, &j.run_id, &before).await?;
            } else {
                // Heartbeated, finished or cancelled since it was read: not lost after all.
                txn.rollback().await?;
            }
        }
        touched.sort();
        touched.dedup();
        Ok(touched)
    }

    /// Ends every lease `runner_id` holds now (a runner revoked or gone for good) and puts its
    /// jobs back in the queue, as a lapsed lease would be. Returns the ids of the runs changed.
    pub async fn release_runner(&self, runner_id: &str) -> Result<Vec<String>, Error> {
        let now = Utc::now();
        run_jobs::Entity::update_many()
            .col_expr(
                run_jobs::Column::LeaseUntil,
                Expr::value(now - Duration::seconds(1)),
            )
            .filter(run_jobs::Column::RunnerId.eq(runner_id))
            .filter(run_jobs::Column::Status.eq(JobStatus::Running.as_str()))
            .exec(&self.db)
            .await?;
        self.requeue_expired(now).await
    }

    /// The running job a job token belongs to, with its run, while it runs.
    pub async fn job_by_token_hash(&self, hash: &str) -> Result<Option<Leased>, Error> {
        let Some(j) = run_jobs::Entity::find()
            .filter(run_jobs::Column::JobTokenHash.eq(hash))
            .filter(run_jobs::Column::Status.eq(JobStatus::Running.as_str()))
            .one(&self.db)
            .await?
        else {
            return Ok(None);
        };
        let Some(r) = runs::Entity::find_by_id(j.run_id.clone())
            .one(&self.db)
            .await?
        else {
            return Ok(None);
        };
        Ok(Some(Leased {
            job: job(j),
            run: run(r),
        }))
    }

    /// Cancels what of a run has not finished: waiting and queued jobs at once, running ones
    /// when their runner next checks in. Returns the run's status.
    pub async fn cancel_run(&self, run_id: &str) -> Result<String, Error> {
        let now = Utc::now();
        let txn = self.begin_write().await?;
        self.lock(&txn, &format!("run:{run_id}")).await?;
        let before = Before::of(&txn, run_id).await?;
        run_jobs::Entity::update_many()
            .col_expr(
                run_jobs::Column::Status,
                Expr::value(JobStatus::Cancelled.as_str()),
            )
            .col_expr(run_jobs::Column::FinishedAt, Expr::value(now))
            .col_expr(
                run_jobs::Column::LeaseUntil,
                Expr::value(Option::<DateTime<Utc>>::None),
            )
            .filter(run_jobs::Column::RunId.eq(run_id))
            .filter(run_jobs::Column::Status.is_in([
                JobStatus::Waiting.as_str(),
                JobStatus::Queued.as_str(),
                JobStatus::Running.as_str(),
            ]))
            .exec(&txn)
            .await?;
        let status = settle(&txn, run_id, now).await?;
        self.commit_run(txn, run_id, &before).await?;
        Ok(status)
    }

    /// Marks a run cancelled even if an earlier job had already failed. Used when a newer
    /// GitHub commit or a closed pull request replaces the run.
    pub async fn mark_run_cancelled(&self, run_id: &str) -> Result<(), Error> {
        let now = Utc::now();
        let txn = self.begin_write().await?;
        self.lock(&txn, &format!("run:{run_id}")).await?;
        let before = Before::of(&txn, run_id).await?;
        runs::Entity::update_many()
            .col_expr(runs::Column::Status, Expr::value("cancelled"))
            .col_expr(runs::Column::FinishedAt, Expr::value(now))
            .filter(runs::Column::Id.eq(run_id))
            .exec(&txn)
            .await?;
        self.commit_run(txn, run_id, &before).await?;
        Ok(())
    }

    /// Runs a finished run again as its next attempt: every job, or (`failed_only`) the ones
    /// that did not pass and those that depend on them.
    pub async fn rerun(&self, run_id: &str, failed_only: bool) -> Result<Run, Error> {
        let now = Utc::now();
        let txn = self.begin_write().await?;
        self.lock(&txn, &format!("run:{run_id}")).await?;
        let r = runs::Entity::find_by_id(run_id.to_owned())
            .one(&txn)
            .await?
            .ok_or(Error::RunNotFound)?;
        let jobs: Vec<RunJob> = run_jobs::Entity::find()
            .filter(run_jobs::Column::RunId.eq(run_id))
            .all(&txn)
            .await?
            .into_iter()
            .map(job)
            .collect();
        if jobs.iter().any(|j| !j.status.finished()) {
            return Err(Error::RunStillGoing);
        }
        let before = Before::of(&txn, run_id).await?;
        for j in jobs
            .iter()
            .filter(|j| !failed_only || !j.status.succeeded())
        {
            run_jobs::Entity::update_many()
                .col_expr(
                    run_jobs::Column::Status,
                    Expr::value(JobStatus::Waiting.as_str()),
                )
                .col_expr(
                    run_jobs::Column::RunnerId,
                    Expr::value(Option::<String>::None),
                )
                .col_expr(
                    run_jobs::Column::LeaseUntil,
                    Expr::value(Option::<DateTime<Utc>>::None),
                )
                .col_expr(run_jobs::Column::Attempt, Expr::value(0))
                .col_expr(run_jobs::Column::Result, Expr::value("{}"))
                .col_expr(
                    run_jobs::Column::QueuedAt,
                    Expr::value(Option::<DateTime<Utc>>::None),
                )
                .col_expr(
                    run_jobs::Column::StartedAt,
                    Expr::value(Option::<DateTime<Utc>>::None),
                )
                .col_expr(
                    run_jobs::Column::FinishedAt,
                    Expr::value(Option::<DateTime<Utc>>::None),
                )
                .filter(run_jobs::Column::Id.eq(j.id.as_str()))
                .exec(&txn)
                .await?;
            run_log_lines::Entity::delete_many()
                .filter(run_log_lines::Column::JobId.eq(j.id.as_str()))
                .exec(&txn)
                .await?;
        }
        let mut detail: serde_json::Value =
            serde_json::from_str(&r.trigger_detail).unwrap_or_else(|_| serde_json::json!({}));
        if let Some(obj) = detail.as_object_mut() {
            obj.remove("closed_pr");
            obj.remove("superseded_by");
        }
        runs::Entity::update_many()
            .col_expr(runs::Column::Attempt, Expr::value(r.attempt + 1))
            .col_expr(
                runs::Column::StartedAt,
                Expr::value(Option::<DateTime<Utc>>::None),
            )
            .col_expr(
                runs::Column::FinishedAt,
                Expr::value(Option::<DateTime<Utc>>::None),
            )
            .col_expr(runs::Column::Status, Expr::value("queued"))
            .col_expr(runs::Column::TriggerDetail, Expr::value(detail.to_string()))
            .filter(runs::Column::Id.eq(run_id))
            .exec(&txn)
            .await?;
        settle(&txn, run_id, now).await?;
        let updated = runs::Entity::find_by_id(run_id.to_owned())
            .one(&txn)
            .await?
            .ok_or(Error::RunNotFound)?;
        self.commit_run(txn, run_id, &before).await?;
        Ok(run(updated))
    }

    /// Adds lines to a job's log. Returns the sequence number of the last one.
    pub async fn append_log(&self, job_id: &str, lines: &[String]) -> Result<i64, Error> {
        let txn = self.begin_write().await?;
        // A job's lines are numbered one writer at a time (a runner, and the reaper noting it
        // lost the runner, may write at once).
        self.lock(&txn, &format!("log:{job_id}")).await?;
        let seq = append_lines(&txn, job_id, lines, Utc::now()).await?;
        txn.commit().await?;
        Ok(seq)
    }

    /// Appends a runner's lines to the job's current attempt, which keeps at most `max_lines`
    /// lines and `max_bytes` bytes. The line that would go past either is replaced by one saying
    /// the log stops there, and nothing more is kept for this attempt. Returns the lines kept.
    pub async fn append_runner_log(
        &self,
        job_id: &str,
        lines: &[String],
        max_lines: i64,
        max_bytes: i64,
    ) -> Result<usize, Error> {
        let txn = self.begin_write().await?;
        self.lock(&txn, &format!("log:{job_id}")).await?;
        let Some(j) = run_jobs::Entity::find_by_id(job_id.to_owned())
            .one(&txn)
            .await?
        else {
            txn.rollback().await?;
            return Ok(0);
        };
        if j.log_truncated || lines.is_empty() {
            txn.rollback().await?;
            return Ok(0);
        }
        let (mut n, mut bytes) = (j.log_lines, j.log_bytes);
        let mut kept: Vec<String> = Vec::with_capacity(lines.len());
        let mut truncated = false;
        for l in lines {
            let size = l.len() as i64;
            // Room is kept for the closing line.
            if n + 2 > max_lines || bytes + size > max_bytes {
                truncated = true;
                break;
            }
            kept.push(l.clone());
            n += 1;
            bytes += size;
        }
        if truncated {
            kept.push(format!(
                "… the log stops here: an attempt keeps at most {max_lines} lines and {} MB",
                max_bytes / 1_000_000
            ));
            n += 1;
        }
        append_lines(&txn, job_id, &kept, Utc::now()).await?;
        run_jobs::Entity::update_many()
            .col_expr(run_jobs::Column::LogLines, Expr::value(n))
            .col_expr(run_jobs::Column::LogBytes, Expr::value(bytes))
            .col_expr(run_jobs::Column::LogTruncated, Expr::value(truncated))
            .filter(run_jobs::Column::Id.eq(job_id))
            .exec(&txn)
            .await?;
        txn.commit().await?;
        Ok(kept.len())
    }

    /// A job's log lines after `after` (a sequence number; 0 for the start), `limit` at a time.
    pub async fn log_lines(
        &self,
        job_id: &str,
        after: i64,
        limit: u64,
    ) -> Result<Vec<(i64, String, DateTime<Utc>)>, Error> {
        Ok(run_log_lines::Entity::find()
            .filter(run_log_lines::Column::JobId.eq(job_id))
            .filter(run_log_lines::Column::Seq.gt(after))
            .order_by_asc(run_log_lines::Column::Seq)
            .limit(limit)
            .all(&self.db)
            .await?
            .into_iter()
            .map(|l| (l.seq, l.line, l.at))
            .collect())
    }

    /// The newest `tail` lines of a job's log, oldest first, and how many lines the job has stored.
    pub async fn log_tail(
        &self,
        job_id: &str,
        tail: u64,
    ) -> Result<(Vec<(i64, String, DateTime<Utc>)>, u64), Error> {
        let txn = self.db.begin().await?;
        let total = run_log_lines::Entity::find()
            .filter(run_log_lines::Column::JobId.eq(job_id))
            .count(&txn)
            .await?;
        let mut rows = run_log_lines::Entity::find()
            .filter(run_log_lines::Column::JobId.eq(job_id))
            .order_by_desc(run_log_lines::Column::Seq)
            .limit(tail)
            .all(&txn)
            .await?;
        txn.commit().await?;
        rows.reverse();
        Ok((
            rows.into_iter().map(|l| (l.seq, l.line, l.at)).collect(),
            total,
        ))
    }
}

async fn append_lines(
    db: &impl ConnectionTrait,
    job_id: &str,
    lines: &[String],
    at: DateTime<Utc>,
) -> Result<i64, Error> {
    let last = run_log_lines::Entity::find()
        .filter(run_log_lines::Column::JobId.eq(job_id))
        .order_by_desc(run_log_lines::Column::Seq)
        .one(db)
        .await?
        .map_or(0, |l| l.seq);
    if lines.is_empty() {
        return Ok(last);
    }
    let rows = lines
        .iter()
        .enumerate()
        .map(|(i, l)| run_log_lines::ActiveModel {
            job_id: Set(job_id.to_owned()),
            seq: Set(last + 1 + i as i64),
            line: Set(l.clone()),
            at: Set(at),
        });
    for chunk in rows.collect::<Vec<_>>().chunks(200) {
        run_log_lines::Entity::insert_many(chunk.to_vec())
            .exec(db)
            .await?;
    }
    Ok(last + lines.len() as i64)
}
