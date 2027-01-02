//! Live events (HAL-1495): what changed, pushed to open web and mobile screens as it happens.
//!
//! `GET /api/v1/events?topics=…` is a Server-Sent Events stream. Its events are the outbox's
//! (see `events`): durable, ordered by `seq`, which is each event's SSE id. A client that
//! reconnects with `Last-Event-ID` gets everything after it, read back from the outbox, then
//! the live stream, with nothing missed or repeated.
//!
//! One tail per server reads new outbox rows as they commit ([`EventBus::tail`]) and fans them
//! out in memory. A stream that falls behind the fan-out catches up from the database, so a
//! slow client costs a query, never a lost event. Swapping the bus (NATS, for several nodes)
//! swaps the tail; nothing here changes.
//!
//! **Topics** name what a screen shows: `repo:<owner>/<name>` (pushes, branches, tags,
//! change requests), `cr:<owner>/<name>#<n>` (one change request). Each is authorised when
//! the stream opens, as a read of that repository would be (a topic you cannot see is "not
//! found", like one that does not exist), and again every minute, with the caller's token or
//! session checked afresh: a stream never outlives the access that opened it.

use std::{collections::HashMap, convert::Infallible, sync::Arc, time::Duration};

use axum::{
    extract::{Query, State},
    http::HeaderMap,
    response::sse::{Event as SseEvent, KeepAlive, Sse},
};
use futures_util::Stream;
use lorx_core::{Event, Repo};
use serde::{Deserialize, Serialize};
use tokio::sync::broadcast;
use utoipa::{IntoParams, ToSchema};

use crate::{
    api::repos::load,
    auth::context::RequestContext,
    authz::{Action, Area, Principal},
    error::{ApiError, ApiResult},
    state::AppState,
};

/// Events held for streams that are momentarily behind; past this they catch up from the
/// database.
const FANOUT: usize = 4096;
/// How far back a reconnecting stream is replayed; further, and it is told to reload.
const MAX_CATCH_UP: i64 = 50_000;
/// How long a client may stop reading before its stream is dropped.
const SEND_TIMEOUT: Duration = Duration::from_secs(30);

/// One outbox event, as the fan-out carries it.
#[derive(Debug, Clone)]
pub struct Live {
    pub seq: i64,
    pub kind: String,
    pub repo_id: Option<String>,
    pub event: Event,
    pub at: chrono::DateTime<chrono::Utc>,
}

/// The in-memory fan-out of new events.
pub struct Fanout {
    tx: broadcast::Sender<Arc<Live>>,
    streams: Arc<tokio::sync::Semaphore>,
    per_client: std::sync::Mutex<HashMap<String, usize>>,
    max_per_client: usize,
}

impl Fanout {
    pub fn new(config: &crate::config::LiveConfig) -> Self {
        Self {
            tx: broadcast::channel(FANOUT).0,
            streams: Arc::new(tokio::sync::Semaphore::new(config.max_streams.max(1))),
            per_client: std::sync::Mutex::new(HashMap::new()),
            max_per_client: config.max_streams_per_client.max(1),
        }
    }
}

impl Fanout {
    /// New events from now on, for something in this server that waits on them (a runner's
    /// lease). Falling more than the fan-out's buffer behind reports `Lagged`.
    pub fn subscribe(&self) -> broadcast::Receiver<Arc<Live>> {
        self.tx.subscribe()
    }
}

/// A stream's hold on the limits; released when it ends.
pub(crate) struct StreamSlot {
    _global: tokio::sync::OwnedSemaphorePermit,
    key: String,
    fanout: Arc<Fanout>,
}

impl Drop for StreamSlot {
    fn drop(&mut self) {
        let mut map = self.fanout.per_client.lock().expect("stream slots");
        if let Some(n) = map.get_mut(&self.key) {
            *n -= 1;
            if *n == 0 {
                map.remove(&self.key);
            }
        }
    }
}

impl Fanout {
    /// A slot for one more stream for `key` (see [`client_key`]), within the server's and the
    /// client's limits; `None` when there is none. Shared by every kind of stream (HAL-2182).
    pub(crate) fn take(self: &Arc<Self>, key: &str) -> Option<StreamSlot> {
        let global = self.streams.clone().try_acquire_owned().ok()?;
        let mut map = self.per_client.lock().expect("stream slots");
        let n = map.entry(key.to_owned()).or_insert(0);
        if *n >= self.max_per_client {
            return None;
        }
        *n += 1;
        Some(StreamSlot {
            _global: global,
            key: key.to_owned(),
            fanout: self.clone(),
        })
    }
}

/// Whose streams count together against `live.max_streams_per_client`: the account, or for an
/// anonymous caller, its address.
pub(crate) fn client_key(principal: &Principal, ctx: &RequestContext) -> String {
    match principal.user() {
        Some(u) => format!("user:{}", u.id),
        None => format!(
            "ip:{}",
            crate::auth::context::limit_key_for_ip(ctx.ip.as_deref())
        ),
    }
}

/// Starts the tail: new outbox events, from now on, into the fan-out. After an error it
/// resumes from the last event it forwarded, never from the outbox's end, so nothing committed
/// meanwhile is skipped.
pub fn spawn_tail(state: AppState) {
    tokio::spawn(async move {
        let mut last: Option<i64> = None;
        loop {
            let from = match last {
                Some(seq) => seq,
                None => match state.store.latest_event_seq().await {
                    Ok(s) => s,
                    Err(e) => {
                        tracing::error!(error = %e, "reading the outbox's end failed");
                        tokio::select! {
                            () = state.shutdown.cancelled() => return,
                            () = tokio::time::sleep(Duration::from_secs(2)) => continue,
                        }
                    }
                },
            };
            last = Some(from);
            let mut sub = match state.events.tail(from).await {
                Ok(s) => s,
                Err(e) => {
                    tracing::error!(error = %e, "tailing the outbox failed");
                    tokio::select! {
                        () = state.shutdown.cancelled() => return,
                        () = tokio::time::sleep(Duration::from_secs(2)) => continue,
                    }
                }
            };
            loop {
                let next = tokio::select! {
                    () = state.shutdown.cancelled() => return,
                    n = sub.next() => n,
                };
                match next {
                    Ok(d) => {
                        last = Some(d.seq);
                        // Nobody listening is fine.
                        let _ = state.live.tx.send(Arc::new(Live {
                            seq: d.seq,
                            kind: d.event.kind().to_owned(),
                            repo_id: d.repo_id,
                            event: d.event,
                            at: d.created_at,
                        }));
                    }
                    Err(e) => {
                        tracing::error!(error = %e, "reading the outbox for live events failed");
                        tokio::time::sleep(Duration::from_secs(1)).await;
                        break;
                    }
                }
            }
        }
    });
}

/// What a stream listens to.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Topic {
    Repo { repo: Repo },
    Cr { repo: Repo, number: u64 },
    Run { repo: Repo, number: u64 },
}

impl Topic {
    fn repo(&self) -> &Repo {
        match self {
            Topic::Repo { repo } | Topic::Cr { repo, .. } | Topic::Run { repo, .. } => repo,
        }
    }

    fn name(&self) -> String {
        match self {
            Topic::Repo { repo } => format!("repo:{}/{}", repo.owner_username, repo.name),
            Topic::Cr { repo, number } => {
                format!("cr:{}/{}#{number}", repo.owner_username, repo.name)
            }
            Topic::Run { repo, number } => {
                format!("run:{}/{}#{number}", repo.owner_username, repo.name)
            }
        }
    }

    /// The read this topic stands for.
    fn action(&self) -> Action {
        match self {
            Topic::Repo { .. } => Action::Read(Area::Code),
            Topic::Cr { .. } => Action::Read(Area::ChangeRequests),
            Topic::Run { .. } => Action::Read(Area::Runs),
        }
    }

    /// The same topic on a freshly read repository.
    fn with_repo(&self, repo: Repo) -> Topic {
        match self {
            Topic::Repo { .. } => Topic::Repo { repo },
            Topic::Cr { number, .. } => Topic::Cr {
                repo,
                number: *number,
            },
            Topic::Run { number, .. } => Topic::Run {
                repo,
                number: *number,
            },
        }
    }

    fn matches(&self, live: &Live) -> bool {
        if live.repo_id.as_deref() != Some(self.repo().id.as_str()) {
            return false;
        }
        match self {
            Topic::Repo { .. } => true,
            Topic::Cr { number, .. } => match &live.event {
                Event::ChangeRequestOpened { number: n, .. }
                | Event::ChangeRequestUpdated { number: n, .. }
                | Event::ChangeRequestCommented { number: n, .. }
                | Event::ChangeRequestReviewed { number: n, .. }
                | Event::ChangeRequestMergeability { number: n, .. } => n == number,
                _ => false,
            },
            Topic::Run { number, .. } => live.event.run().is_some_and(|(_, n)| n == *number),
        }
    }
}

/// The part of a repository an event is about: a reader needs access to that part to see it
/// (a token for code alone sees pushes, not change requests).
fn area_of(event: &Event) -> Area {
    match event {
        Event::Push { .. } => Area::Code,
        Event::ChangeRequestOpened { .. }
        | Event::ChangeRequestUpdated { .. }
        | Event::ChangeRequestCommented { .. }
        | Event::ChangeRequestReviewed { .. }
        | Event::ChangeRequestMergeability { .. } => Area::ChangeRequests,
        Event::Schedule { .. }
        | Event::Manual { .. }
        | Event::RunCreated { .. }
        | Event::RunUpdated { .. }
        | Event::JobQueued { .. }
        | Event::JobStarted { .. }
        | Event::JobFinished { .. } => Area::Runs,
    }
}

const AREAS: [Area; 3] = [Area::Code, Area::ChangeRequests, Area::Runs];

/// What a stream may see: its topics, and per topic the areas the caller can read there.
struct Access {
    principal: Principal,
    topics: Vec<Topic>,
    readable: Vec<Vec<Area>>,
}

/// The outcome of checking a stream's access again.
enum Check {
    Kept,
    Revoked,
    /// The check itself failed (a database error): keep the stream, check again later.
    Unknown,
}

impl Access {
    fn new(principal: Principal, topics: Vec<Topic>) -> Self {
        let readable = topics
            .iter()
            .map(|t| readable_areas(&principal, t.repo()))
            .collect();
        Self {
            principal,
            topics,
            readable,
        }
    }

    fn repo_ids(&self) -> Vec<String> {
        let mut ids: Vec<String> = self.topics.iter().map(|t| t.repo().id.clone()).collect();
        ids.sort();
        ids.dedup();
        ids
    }

    /// The event as this stream sends it, if one of its topics carries it and the caller may
    /// read the part of the repository it is about.
    fn render(&self, live: &Live) -> Option<SseEvent> {
        let area = area_of(&live.event);
        let (topic, _) = self
            .topics
            .iter()
            .zip(&self.readable)
            .find(|(t, areas)| t.matches(live) && areas.contains(&area))?;
        SseEvent::default()
            .id(live.seq.to_string())
            .event(live.kind.clone())
            .json_data(out(live, topic.repo()))
            .ok()
    }

    /// Checks the caller and every topic afresh.
    async fn recheck(&mut self, state: &AppState) -> Check {
        let fresh = match crate::authz::revalidate(state, &self.principal).await {
            Ok(Some(p)) => p,
            Ok(None) => return Check::Revoked,
            Err(e) => {
                tracing::warn!(error = %e, "rechecking a live stream's access failed; keeping it");
                return Check::Unknown;
            }
        };
        let mut topics = Vec::with_capacity(self.topics.len());
        let mut readable = Vec::with_capacity(self.topics.len());
        for t in &self.topics {
            let mut repo = match state.store.repo_by_id(&t.repo().id).await {
                Ok(Some(r)) => r,
                Ok(None) => return Check::Revoked,
                Err(e) => {
                    tracing::warn!(error = %e, "rechecking a live stream's access failed; keeping it");
                    return Check::Unknown;
                }
            };
            state.conceal_unconfirmed(&mut repo);
            if crate::authz::permit(&fresh, t.action(), &crate::authz::Resource::Repo(&repo))
                .is_err()
            {
                return Check::Revoked;
            }
            readable.push(readable_areas(&fresh, &repo));
            topics.push(t.with_repo(repo));
        }
        self.principal = fresh;
        self.topics = topics;
        self.readable = readable;
        Check::Kept
    }
}

fn readable_areas(principal: &Principal, repo: &Repo) -> Vec<Area> {
    AREAS
        .into_iter()
        .filter(|a| {
            crate::authz::permit(
                principal,
                Action::Read(*a),
                &crate::authz::Resource::Repo(repo),
            )
            .is_ok()
        })
        .collect()
}

/// What a topic names inside its repository.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Within {
    Repo,
    Cr(u64),
    Run(u64),
}

/// Parses `repo:owner/name`, `cr:owner/name#n` or `run:owner/name#n`.
fn parse_topic(s: &str) -> Result<(String, String, Within), String> {
    let bad = || {
        format!(
            "{s:?} is not a topic. Use repo:<owner>/<name>, cr:<owner>/<name>#<n> or run:<owner>/<name>#<n>."
        )
    };
    let (kind, rest) = s.split_once(':').ok_or_else(bad)?;
    let numbered = |rest: &str| -> Result<(String, u64), String> {
        let (slug, n) = rest.split_once('#').ok_or_else(bad)?;
        Ok((slug.to_owned(), n.parse::<u64>().map_err(|_| bad())?))
    };
    let (slug, within) = match kind {
        "repo" => (rest.to_owned(), Within::Repo),
        "cr" => {
            let (slug, n) = numbered(rest)?;
            (slug, Within::Cr(n))
        }
        "run" => {
            let (slug, n) = numbered(rest)?;
            (slug, Within::Run(n))
        }
        _ => return Err(bad()),
    };
    let (owner, name) = slug.split_once('/').ok_or_else(bad)?;
    if owner.is_empty() || name.is_empty() || name.contains('/') {
        return Err(bad());
    }
    Ok((owner.to_owned(), name.to_owned(), within))
}

#[derive(Deserialize, IntoParams)]
pub struct StreamQuery {
    /// Comma-separated: `repo:<owner>/<name>`, `cr:<owner>/<name>#<n>`, `run:<owner>/<name>#<n>`.
    /// Up to 50.
    pub topics: String,
}

/// What each event's `data` is.
#[derive(Serialize, ToSchema)]
pub struct LiveOut {
    pub seq: i64,
    /// `push`, `change_request_opened`, `change_request_updated`, `run_created`, `run_updated`,
    /// `job_queued`, `job_started`, `job_finished`, …
    pub kind: String,
    /// `owner/name`
    pub repo: Option<String>,
    pub at: chrono::DateTime<chrono::Utc>,
    /// For a push: `created`, `deleted`, `forced` or `updated`.
    pub change: Option<String>,
    /// The event itself.
    #[schema(value_type = Object)]
    pub event: serde_json::Value,
}

fn out(live: &Live, repo: &Repo) -> LiveOut {
    let change = match &live.event {
        Event::Push {
            before,
            after,
            forced,
            ..
        } => {
            let zero = |s: &str| s.bytes().all(|b| b == b'0');
            Some(
                if zero(before) {
                    "created"
                } else if zero(after) {
                    "deleted"
                } else if *forced {
                    "forced"
                } else {
                    "updated"
                }
                .to_owned(),
            )
        }
        _ => None,
    };
    LiveOut {
        seq: live.seq,
        kind: live.kind.clone(),
        repo: Some(format!("{}/{}", repo.owner_username, repo.name)),
        at: live.at,
        change,
        event: serde_json::to_value(&live.event).unwrap_or(serde_json::Value::Null),
    }
}

/// Streams events for the topics asked for: first everything after `Last-Event-ID` (when
/// reconnecting), then each new one as it happens. The first event is `ready`; `revoked`
/// ends a stream whose access has gone.
#[utoipa::path(
    get,
    path = "/events",
    tag = "events",
    params(StreamQuery, ("Last-Event-ID" = Option<String>, Header, description = "Resume after this event (EventSource sends it on reconnecting).")),
    responses(
        (status = 200, description = "`text/event-stream`. Each event's id is its `seq`, its name its `kind`, its data a `LiveOut`.", content_type = "text/event-stream", body = LiveOut),
        (status = 404, description = "A topic names something that does not exist, or that you cannot see", body = crate::error::ErrorBody),
        (status = 422, body = crate::error::ErrorBody),
        (status = 429, description = "Too many streams open at once", body = crate::error::ErrorBody),
    )
)]
pub async fn stream(
    State(state): State<AppState>,
    ctx: RequestContext,
    principal: Principal,
    headers: HeaderMap,
    Query(q): Query<StreamQuery>,
) -> ApiResult<Sse<impl Stream<Item = Result<SseEvent, Infallible>>>> {
    let names: Vec<&str> = q
        .topics
        .split(',')
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .collect();
    if names.is_empty() || names.len() > 50 {
        return Err(ApiError::field("topics", "Name between 1 and 50 topics."));
    }
    let mut topics = Vec::new();
    for n in &names {
        let (owner, name, within) = parse_topic(n).map_err(|m| ApiError::field("topics", &m))?;
        let action = match within {
            Within::Repo => Action::Read(Area::Code),
            Within::Cr(_) => Action::Read(Area::ChangeRequests),
            Within::Run(_) => Action::Read(Area::Runs),
        };
        let repo = load(&state, &principal, &owner, &name, action).await?;
        topics.push(match within {
            Within::Repo => Topic::Repo { repo },
            Within::Cr(number) => {
                if state
                    .store
                    .change_request(&repo.id, number as i64)
                    .await?
                    .is_none()
                {
                    return Err(ApiError::not_found("Change request not found."));
                }
                Topic::Cr { repo, number }
            }
            Within::Run(number) => {
                if state
                    .store
                    .run_by_number(&repo.id, number as i64)
                    .await?
                    .is_none()
                {
                    return Err(ApiError::not_found("Run not found."));
                }
                Topic::Run { repo, number }
            }
        });
    }
    topics.dedup();
    let key = client_key(&principal, &ctx);
    let slot = state
        .live
        .take(&key)
        .ok_or_else(|| ApiError::rate_limited(Duration::from_secs(5)))?;
    // Listening before looking back: an event committed in between is in one or the other.
    let mut rx = state.live.tx.subscribe();
    let latest = state.store.latest_event_seq().await?;
    let (after, reset) = match headers
        .get("last-event-id")
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
    {
        None => (latest, None),
        Some(id) => {
            let id = id.parse::<i64>().ok().filter(|n| *n >= 0).ok_or_else(|| {
                ApiError::field("Last-Event-ID", "Use the id of an event this stream sent.")
            })?;
            if id > latest {
                // Ahead of the outbox (restored from an older backup, or not ours): start
                // from now, and say the screen should reload.
                (latest, Some("ahead"))
            } else if latest - id > MAX_CATCH_UP {
                // Away too long to replay: start from now, and say so.
                (latest, Some("too_far_behind"))
            } else {
                (id, None)
            }
        }
    };
    let (tx, out_rx) = tokio::sync::mpsc::channel::<SseEvent>(64);
    let ready = SseEvent::default()
        .event("ready")
        .json_data(serde_json::json!({
            "topics": topics.iter().map(Topic::name).collect::<Vec<_>>(),
            "after": after,
        }));
    if let Ok(ev) = ready {
        let _ = tx.send(ev).await;
    }
    if let Some(why) = reset
        && let Ok(ev) = SseEvent::default()
            .event("reset")
            .json_data(serde_json::json!({
                "reason": why,
                "message": "Some events could not be replayed. Reload to see the current state.",
            }))
    {
        let _ = tx.send(ev).await;
    }
    let recheck_every = Duration::from_secs(state.config.live.recheck_secs.max(1));
    let mut access = Access::new(principal, topics);
    tokio::spawn(async move {
        let _slot = slot;
        let mut cursor = after;
        // One deadline for the whole stream, whatever it is doing: catching up, waiting, or
        // behind the fan-out.
        let mut recheck_at = tokio::time::Instant::now() + recheck_every;
        'stream: loop {
            // Catching up from the outbox: its topics' repositories, after the cursor, in order.
            let repo_ids = access.repo_ids();
            loop {
                if tokio::time::Instant::now() >= recheck_at {
                    if !recheck(&mut access, &state, &tx).await {
                        return;
                    }
                    recheck_at = tokio::time::Instant::now() + recheck_every;
                }
                let rows = match state.store.repo_events_after(cursor, &repo_ids, 500).await {
                    Ok(r) => r,
                    Err(e) => {
                        tracing::warn!(error = %e, "catching a live stream up failed");
                        return;
                    }
                };
                if rows.is_empty() {
                    break;
                }
                for r in rows {
                    cursor = r.seq;
                    let Ok(event) = serde_json::from_str::<Event>(&r.payload) else {
                        continue;
                    };
                    let live = Live {
                        seq: r.seq,
                        kind: r.kind,
                        repo_id: r.repo_id,
                        event,
                        at: r.created_at,
                    };
                    if let Some(ev) = access.render(&live)
                        && !deliver(&state, &tx, ev).await
                    {
                        return;
                    }
                }
            }
            loop {
                tokio::select! {
                    () = state.draining.cancelled() => return,
                    () = state.shutdown.cancelled() => return,
                    () = tx.closed() => return,
                    () = tokio::time::sleep_until(recheck_at) => {
                        if !recheck(&mut access, &state, &tx).await {
                            return;
                        }
                        recheck_at = tokio::time::Instant::now() + recheck_every;
                    }
                    msg = rx.recv() => match msg {
                        Ok(live) => {
                            if live.seq <= cursor {
                                continue;
                            }
                            cursor = live.seq;
                            if let Some(ev) = access.render(&live)
                                && !deliver(&state, &tx, ev).await
                            {
                                return;
                            }
                        }
                        // Behind the fan-out: back to the outbox from the cursor.
                        Err(broadcast::error::RecvError::Lagged(_)) => continue 'stream,
                        Err(broadcast::error::RecvError::Closed) => return,
                    },
                }
            }
        }
    });
    let stream = futures_util::stream::unfold(out_rx, |mut rx| async move {
        rx.recv().await.map(|ev| (Ok::<_, Infallible>(ev), rx))
    });
    Ok(Sse::new(stream).keep_alive(KeepAlive::new().interval(Duration::from_secs(15))))
}

/// Hands an event to the client's connection, unless the client has stopped reading for
/// longer than [`SEND_TIMEOUT`] or the server is stopping. Whether the stream goes on.
async fn deliver(state: &AppState, tx: &tokio::sync::mpsc::Sender<SseEvent>, ev: SseEvent) -> bool {
    tokio::select! {
        sent = tx.send(ev) => sent.is_ok(),
        () = state.draining.cancelled() => false,
        () = state.shutdown.cancelled() => false,
        () = tokio::time::sleep(SEND_TIMEOUT) => {
            tracing::info!("dropping a live stream whose client stopped reading");
            false
        }
    }
}

/// Checks a stream's access again; on revocation tells the client and says to stop.
async fn recheck(
    access: &mut Access,
    state: &AppState,
    tx: &tokio::sync::mpsc::Sender<SseEvent>,
) -> bool {
    match access.recheck(state).await {
        Check::Kept | Check::Unknown => true,
        Check::Revoked => {
            if let Ok(ev) = SseEvent::default().event("revoked").json_data(
                serde_json::json!({ "message": "You can no longer see this. Sign in again or reload." }),
            ) {
                let _ = tokio::time::timeout(SEND_TIMEOUT, tx.send(ev)).await;
            }
            false
        }
    }
}
