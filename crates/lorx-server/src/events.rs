//! Delivering events to the parts of Lorx that act on them (HAL-1434).
//!
//! Events are written to the database's outbox (`events`) in the same transaction as the
//! change they report, so a crash can neither lose one nor invent one. The bus delivers them:
//! each consumer has a durable cursor and reads everything after it, at least once, in order,
//! across restarts. A consumer acknowledges what it has handled; anything unacknowledged is
//! delivered again after a restart, so handlers must be idempotent.
//!
//! [`EventBus`] is a trait so a broker (NATS) can replace the database once Lorx runs on more
//! than one node: a relay then moves outbox rows to the broker, and subscribers read from it.

use std::{collections::VecDeque, sync::Arc, time::Duration};

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use lorx_core::Event;
use lorx_db::Store;
use tokio::sync::Notify;

/// One delivered event.
#[derive(Debug, Clone)]
pub struct Delivered {
    /// Its place in the outbox: acknowledge this.
    pub seq: i64,
    pub id: String,
    pub repo_id: Option<String>,
    pub created_at: DateTime<Utc>,
    pub event: Event,
}

#[async_trait]
pub trait EventBus: Send + Sync {
    /// New events were committed: wake subscribers now rather than at their next poll.
    fn notify(&self);

    /// A durable subscription under `consumer`: it starts after the last event that consumer
    /// acknowledged, or at the beginning.
    async fn subscribe(&self, consumer: &str) -> Result<Box<dyn Subscription>, lorx_db::Error>;

    /// Everything after `seq`, as it arrives, with no cursor kept: for fanning events out to
    /// live screens, which resume from their own last event.
    async fn tail(&self, after: i64) -> Result<Box<dyn Subscription>, lorx_db::Error>;
}

#[async_trait]
pub trait Subscription: Send {
    /// The next event, waiting for one if there is none yet.
    async fn next(&mut self) -> Result<Delivered, lorx_db::Error>;

    /// Everything up to and including `seq` is handled.
    async fn ack(&mut self, seq: i64) -> Result<(), lorx_db::Error>;
}

/// The bus over the database outbox.
pub struct DbEventBus {
    store: Store,
    wake: Arc<Notify>,
    /// How often a waiting subscriber looks anyway: events committed by another process (a
    /// second server on the same database) do not wake this one.
    poll: Duration,
}

impl DbEventBus {
    /// The bus over `store`'s outbox. Commits through the store that write events wake its
    /// subscribers at once.
    pub fn new(store: Store) -> Self {
        let wake = Arc::new(Notify::new());
        let signal = wake.clone();
        store.on_events_committed(move || signal.notify_waiters());
        Self {
            store,
            wake,
            poll: Duration::from_secs(2),
        }
    }
}

#[async_trait]
impl EventBus for DbEventBus {
    fn notify(&self) {
        self.wake.notify_waiters();
    }

    async fn subscribe(&self, consumer: &str) -> Result<Box<dyn Subscription>, lorx_db::Error> {
        let read = self.store.event_cursor(consumer).await?;
        Ok(Box::new(DbSubscription {
            store: self.store.clone(),
            wake: self.wake.clone(),
            poll: self.poll,
            consumer: consumer.to_owned(),
            read,
            buffer: VecDeque::new(),
        }))
    }

    async fn tail(&self, after: i64) -> Result<Box<dyn Subscription>, lorx_db::Error> {
        Ok(Box::new(DbSubscription {
            store: self.store.clone(),
            wake: self.wake.clone(),
            poll: self.poll,
            // No consumer: acknowledging records nothing.
            consumer: String::new(),
            read: after,
            buffer: VecDeque::new(),
        }))
    }
}

struct DbSubscription {
    store: Store,
    wake: Arc<Notify>,
    poll: Duration,
    consumer: String,
    /// The last seq handed out (not necessarily acknowledged).
    read: i64,
    buffer: VecDeque<Delivered>,
}

#[async_trait]
impl Subscription for DbSubscription {
    async fn next(&mut self) -> Result<Delivered, lorx_db::Error> {
        loop {
            if let Some(d) = self.buffer.pop_front() {
                return Ok(d);
            }
            // Register for a wake-up before looking, so an event committed between the look
            // and the wait still wakes us.
            let woken = self.wake.notified();
            tokio::pin!(woken);
            woken.as_mut().enable();
            let rows = self.store.events_after(self.read, 100).await?;
            if rows.is_empty() {
                let _ = tokio::time::timeout(self.poll, woken).await;
                continue;
            }
            for r in rows {
                self.read = r.seq;
                match serde_json::from_str::<Event>(&r.payload) {
                    Ok(event) => self.buffer.push_back(Delivered {
                        seq: r.seq,
                        id: r.id,
                        repo_id: r.repo_id,
                        created_at: r.created_at,
                        event,
                    }),
                    // From a newer server, or damaged: nothing here can act on it.
                    Err(e) => tracing::warn!(
                        consumer = %self.consumer, seq = r.seq, kind = %r.kind, error = %e,
                        "skipping an event this server cannot read"
                    ),
                }
            }
        }
    }

    async fn ack(&mut self, seq: i64) -> Result<(), lorx_db::Error> {
        if self.consumer.is_empty() {
            return Ok(());
        }
        self.store.advance_event_cursor(&self.consumer, seq).await
    }
}
