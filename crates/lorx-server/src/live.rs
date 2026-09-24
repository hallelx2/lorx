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

/// A stream's hold on the limits; released when it ends.
struct StreamSlot {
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
    fn take(self: &Arc<Self>, key: &str) -> Option<StreamSlot> {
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

/// Starts the tail: new outbox events, from now on, into the fan-out.
pub fn spawn_tail(state: AppState) {
    tokio::spawn(async move {
        loop {
            let from = match state.store.latest_event_seq().await {
                Ok(s) => s,
                Err(e) => {
                    tracing::error!(error = %e, "reading the outbox's end failed");
                    tokio::select! {
                        () = state.shutdown.cancelled() => return,
                        () = tokio::time::sleep(Duration::from_secs(2)) => continue,
                    }
                }
            };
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
}

impl Topic {
    fn repo(&self) -> &Repo {
        match self {
            Topic::Repo { repo } | Topic::Cr { repo, .. } => repo,
        }
    }

    fn name(&self) -> String {
        match self {
            Topic::Repo { repo } => format!("repo:{}/{}", repo.owner_username, repo.name),
            Topic::Cr { repo, number } => {
                format!("cr:{}/{}#{number}", repo.owner_username, repo.name)
            }
        }
    }

    /// The read this topic stands for.
    fn action(&self) -> Action {
        match self {
            Topic::Repo { .. } => Action::Read(Area::Code),
            Topic::Cr { .. } => Action::Read(Area::ChangeRequests),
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
                | Event::ChangeRequestUpdated { number: n, .. } => n == number,
                _ => false,
            },
        }
    }
}

/// Parses `repo:owner/name` or `cr:owner/name#n`.
fn parse_topic(s: &str) -> Result<(String, String, Option<u64>), String> {
    let bad = || format!("{s:?} is not a topic. Use repo:<owner>/<name> or cr:<owner>/<name>#<n>.");
    let (kind, rest) = s.split_once(':').ok_or_else(bad)?;
    let (slug, number) = match kind {
        "repo" => (rest, None),
        "cr" => {
            let (slug, n) = rest.split_once('#').ok_or_else(bad)?;
            (slug, Some(n.parse::<u64>().map_err(|_| bad())?))
        }
        _ => return Err(bad()),
    };
    let (owner, name) = slug.split_once('/').ok_or_else(bad)?;
    if owner.is_empty() || name.is_empty() || name.contains('/') {
        return Err(bad());
    }
    Ok((owner.to_owned(), name.to_owned(), number))
}

#[derive(Deserialize, IntoParams)]
pub struct StreamQuery {
    /// Comma-separated: `repo:<owner>/<name>`, `cr:<owner>/<name>#<n>`. Up to 50.
    pub topics: String,
}

/// What each event's `data` is.
#[derive(Serialize, ToSchema)]
pub struct LiveOut {
    pub seq: i64,
    /// `push`, `change_request_opened`, `change_request_updated`, …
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
        let (owner, name, number) = parse_topic(n).map_err(|m| ApiError::field("topics", &m))?;
        let action = if number.is_some() {
            Action::Read(Area::ChangeRequests)
        } else {
            Action::Read(Area::Code)
        };
        let repo = load(&state, &principal, &owner, &name, action).await?;
        topics.push(match number {
            None => Topic::Repo { repo },
            Some(number) => {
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
        });
    }
    topics.dedup();
    let key = match principal.user() {
        Some(u) => format!("user:{}", u.id),
        None => format!(
            "ip:{}",
            crate::auth::context::limit_key_for_ip(ctx.ip.as_deref())
        ),
    };
    let slot = state
        .live
        .take(&key)
        .ok_or_else(|| ApiError::rate_limited(Duration::from_secs(5)))?;
    // Listening before looking back: an event committed in between is in one or the other.
    let mut rx = state.live.tx.subscribe();
    let after = match headers
        .get("last-event-id")
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
    {
        Some(id) => id.parse::<i64>().map_err(|_| {
            ApiError::field("Last-Event-ID", "Use the id of an event this stream sent.")
        })?,
        None => state.store.latest_event_seq().await?,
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
    let recheck_every = Duration::from_secs(state.config.live.recheck_secs.max(1));
    tokio::spawn(async move {
        let _slot = slot;
        let mut principal = principal;
        let mut cursor = after;
        let send = |live: &Live, topics: &[Topic]| -> Option<SseEvent> {
            let topic = topics.iter().find(|t| t.matches(live))?;
            SseEvent::default()
                .id(live.seq.to_string())
                .event(live.kind.clone())
                .json_data(out(live, topic.repo()))
                .ok()
        };
        'stream: loop {
            // Catching up from the outbox: everything after the cursor, in order.
            loop {
                let rows = match state.store.events_after(cursor, 500).await {
                    Ok(r) => r,
                    Err(e) => {
                        tracing::warn!(error = %e, "catching a live stream up failed");
                        break 'stream;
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
                    if let Some(ev) = send(&live, &topics)
                        && tx.send(ev).await.is_err()
                    {
                        break 'stream;
                    }
                }
            }
            let recheck = tokio::time::sleep(recheck_every);
            tokio::pin!(recheck);
            loop {
                tokio::select! {
                    () = state.shutdown.cancelled() => break 'stream,
                    () = tx.closed() => break 'stream,
                    () = &mut recheck => {
                        match still_allowed(&state, &principal, &topics).await {
                            Some(p) => principal = p,
                            None => {
                                if let Ok(ev) = SseEvent::default().event("revoked").json_data(
                                    serde_json::json!({ "message": "You can no longer see this. Sign in again or reload." }),
                                ) {
                                    let _ = tx.send(ev).await;
                                }
                                break 'stream;
                            }
                        }
                        recheck.as_mut().reset(tokio::time::Instant::now() + recheck_every);
                    }
                    msg = rx.recv() => match msg {
                        Ok(live) => {
                            if live.seq <= cursor {
                                continue;
                            }
                            cursor = live.seq;
                            if let Some(ev) = send(&live, &topics)
                                && tx.send(ev).await.is_err()
                            {
                                break 'stream;
                            }
                        }
                        // Behind the fan-out: back to the outbox from the cursor.
                        Err(broadcast::error::RecvError::Lagged(_)) => continue 'stream,
                        Err(broadcast::error::RecvError::Closed) => break 'stream,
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

/// The caller's access, checked afresh: its token or session still live, and every topic
/// still visible to it.
async fn still_allowed(
    state: &AppState,
    principal: &Principal,
    topics: &[Topic],
) -> Option<Principal> {
    let fresh = crate::authz::revalidate(state, principal).await.ok()??;
    for t in topics {
        let repo = state.store.repo_by_id(&t.repo().id).await.ok()??;
        crate::authz::permit(&fresh, t.action(), &crate::authz::Resource::Repo(&repo)).ok()?;
    }
    Some(fresh)
}
