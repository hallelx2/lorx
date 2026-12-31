use std::{
    sync::{Arc, RwLock},
    time::Duration,
};

use chrono::Utc;
use lorx_core::Instance;
use sea_orm::{
    ActiveModelTrait, ConnectOptions, ConnectionTrait, Database, DatabaseConnection, DbBackend,
    DbErr, EntityTrait, Set, SqlErr,
};
use sea_orm_migration::MigratorTrait;

use crate::{Migrator, entity::instance};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("database error: {0}")]
    Db(#[from] DbErr),
    #[error("unsupported database url {0:?}: expected sqlite:// or postgres://")]
    UnsupportedUrl(String),
    #[error("that username is taken")]
    UsernameTaken,
    #[error("that email address is already registered")]
    EmailTaken,
    #[error("that sign-up was already completed or has expired")]
    PendingGone,
    #[error("the owner already has a repository with that name")]
    RepoNameTaken,
    #[error("that identity is already linked to an account")]
    IdentityTaken,
    #[error("that would leave the account with no way to sign in")]
    LastSignInMethod,
    #[error("the repository already has a rule for that pattern")]
    BranchRuleExists,
    #[error("change request #{0} is already open from that branch to that base")]
    ChangeRequestExists(i64),
    #[error("the change request is no longer open")]
    ChangeRequestNotOpen,
    #[error("no such run")]
    RunNotFound,
    #[error("the run is still going: cancel it first")]
    RunStillGoing,
    #[error("could not give the run a number; try again")]
    RunNumbering,
    #[error("that GitHub repository is already linked")]
    GithubRepoTaken,
    #[error("the repository already runs another GitHub repository")]
    RepoAlreadyLinked,
    #[error("the repository no longer exists")]
    RepoGone,
    #[error("this database has no migration named {0}")]
    UnknownMigration(String),
}

/// Which database this server runs on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Backend {
    Sqlite,
    Postgres,
}

impl Backend {
    pub fn as_str(self) -> &'static str {
        match self {
            Backend::Sqlite => "sqlite",
            Backend::Postgres => "postgres",
        }
    }
}

/// What runs after a commit that wrote outbox events: each event bus's wake-up, so subscribers
/// in this process see them at once instead of at their next poll.
type Wake = Arc<dyn Fn() + Send + Sync>;

#[derive(Clone, Default)]
pub(crate) struct OutboxSignal(Arc<RwLock<Vec<Wake>>>);

impl std::fmt::Debug for OutboxSignal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let n = self.0.read().map_or(0, |w| w.len());
        f.debug_tuple("OutboxSignal").field(&n).finish()
    }
}

/// The only way into the database.
#[derive(Clone, Debug)]
pub struct Store {
    pub(crate) db: DatabaseConnection,
    backend: Backend,
    outbox_signal: OutboxSignal,
}

impl Store {
    /// Connects to `sqlite://path?mode=rwc` or `postgres://…`.
    ///
    /// SQLite gets the settings a server needs: WAL (readers never wait for the writer),
    /// foreign keys on (off by default in SQLite), and a busy timeout so concurrent writers
    /// queue instead of failing with "database is locked".
    pub async fn connect(url: &str) -> Result<Self, Error> {
        if url.starts_with("sqlite:") && (url.contains(":memory:") || url.contains("mode=memory")) {
            // Each pooled connection would get its own empty in-memory database, so migrations
            // would land on one connection and every other query would see no tables.
            return Err(Error::UnsupportedUrl(format!(
                "{url} (in-memory SQLite is not supported: use a file, e.g. sqlite://lorx.db?mode=rwc)"
            )));
        }
        let backend = if url.starts_with("sqlite:") {
            Backend::Sqlite
        } else if url.starts_with("postgres:") || url.starts_with("postgresql:") {
            Backend::Postgres
        } else {
            return Err(Error::UnsupportedUrl(url.to_owned()));
        };
        let mut opts = ConnectOptions::new(url.to_owned());
        opts.sqlx_logging(false)
            .acquire_timeout(Duration::from_secs(10));
        if backend == Backend::Sqlite {
            // One writer at a time is SQLite's model; a small pool keeps readers concurrent.
            opts.max_connections(8)
                .min_connections(1)
                .map_sqlx_sqlite_opts(|o| {
                    o.journal_mode(sea_orm::sqlx::sqlite::SqliteJournalMode::Wal)
                        .synchronous(sea_orm::sqlx::sqlite::SqliteSynchronous::Normal)
                        .foreign_keys(true)
                        .busy_timeout(Duration::from_secs(5))
                        .create_if_missing(true)
                });
        } else {
            opts.max_connections(32).min_connections(1);
        }
        let db = Database::connect(opts).await?;
        Ok(Self {
            db,
            backend,
            outbox_signal: OutboxSignal::default(),
        })
    }

    pub fn backend(&self) -> Backend {
        self.backend
    }

    /// Starts a transaction that will write. On SQLite it becomes the writer at once: in WAL
    /// mode a transaction that reads first cannot take the write lock once another writer has
    /// committed since its read, and SQLite fails it at once ("database is locked") without
    /// waiting out the busy timeout (HAL-1695). A write as the first statement takes the lock
    /// where the busy timeout does wait: this one matches no rows. Postgres needs nothing.
    pub(crate) async fn begin_write(&self) -> Result<sea_orm::DatabaseTransaction, Error> {
        use sea_orm::{ConnectionTrait, TransactionTrait};
        let txn = self.db.begin().await?;
        if self.backend == Backend::Sqlite {
            txn.execute_unprepared("DELETE FROM seaql_migrations WHERE 0")
                .await?;
        }
        Ok(txn)
    }

    /// Adds something to run after each commit that wrote outbox events (every one added runs,
    /// so a second bus on this store is woken as well as the first). Every clone of this store
    /// shares them.
    pub fn on_events_committed(&self, f: impl Fn() + Send + Sync + 'static) {
        if let Ok(mut w) = self.outbox_signal.0.write() {
            w.push(Arc::new(f));
        }
    }

    /// Commits a transaction that wrote outbox events, then wakes their subscribers.
    pub(crate) async fn commit_events(
        &self,
        txn: sea_orm::DatabaseTransaction,
    ) -> Result<(), Error> {
        txn.commit().await?;
        // Called outside the lock: a wake-up that registers another must not deadlock.
        let wakes: Vec<Wake> = self
            .outbox_signal
            .0
            .read()
            .map(|w| w.clone())
            .unwrap_or_default();
        for f in wakes {
            f();
        }
        Ok(())
    }

    /// Applies every pending migration. Running it again is a no-op.
    pub async fn migrate(&self) -> Result<(), Error> {
        Migrator::up(&self.db, None).await?;
        Ok(())
    }

    /// Rolls every migration back (used by tests that prove each `down` works).
    pub async fn migrate_down_all(&self) -> Result<(), Error> {
        Migrator::down(&self.db, None).await?;
        Ok(())
    }

    /// Rolls back the last `steps` migrations, to test what one does to existing rows.
    pub async fn migrate_down(&self, steps: u32) -> Result<(), Error> {
        Migrator::down(&self.db, Some(steps)).await?;
        Ok(())
    }

    /// Rolls back every migration applied after `name`, so an older server can open the
    /// database again: it refuses one with migrations it does not know. Returns those rolled
    /// back, newest first.
    pub async fn migrate_down_to(&self, name: &str) -> Result<Vec<String>, Error> {
        let applied = self.applied_migrations().await?;
        let Some(at) = applied.iter().position(|m| m == name) else {
            return Err(Error::UnknownMigration(name.to_owned()));
        };
        let mut undone = applied[at + 1..].to_vec();
        undone.reverse();
        if !undone.is_empty() {
            Migrator::down(&self.db, Some(undone.len() as u32)).await?;
        }
        Ok(undone)
    }

    /// Names of the migrations applied so far.
    pub async fn applied_migrations(&self) -> Result<Vec<String>, Error> {
        Ok(Migrator::get_applied_migrations(&self.db)
            .await?
            .into_iter()
            .map(|m| m.name().to_owned())
            .collect())
    }

    /// A round trip to the database.
    pub async fn ping(&self) -> Result<(), Error> {
        self.db.execute_unprepared("SELECT 1").await?;
        Ok(())
    }

    /// This installation's identity, created on first call. The `singleton` column is unique,
    /// so when two servers start at once exactly one insert wins and both read the same row.
    pub async fn instance(&self) -> Result<Instance, Error> {
        if let Some(row) = instance::Entity::find().one(&self.db).await? {
            return Ok(Instance {
                id: row.id,
                created_at: row.created_at,
            });
        }
        let row = instance::ActiveModel {
            id: Set(crate::new_id()),
            singleton: Set(1),
            created_at: Set(Utc::now()),
        };
        match row.insert(&self.db).await {
            Ok(row) => Ok(Instance {
                id: row.id,
                created_at: row.created_at,
            }),
            Err(e) if matches!(e.sql_err(), Some(SqlErr::UniqueConstraintViolation(_))) => {
                // Lost the race: the winner's row is there now.
                let row = instance::Entity::find()
                    .one(&self.db)
                    .await?
                    .ok_or_else(|| {
                        DbErr::RecordNotFound("instance row missing after a unique conflict".into())
                    })?;
                Ok(Instance {
                    id: row.id,
                    created_at: row.created_at,
                })
            }
            // Anything else (read-only database, disk full, ...) is a real failure.
            Err(e) => Err(e.into()),
        }
    }

    /// The SeaORM backend, for code in this crate.
    #[allow(dead_code)]
    pub(crate) fn db_backend(&self) -> DbBackend {
        self.db.get_database_backend()
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use sea_orm::{ConnectionTrait, Statement};

    use super::Store;

    /// Transactions that read, then write, at the same time: on SQLite each must wait its turn
    /// rather than fail with "database is locked" (HAL-1695).
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn concurrent_read_then_write_transactions_all_commit_on_sqlite() {
        let dir = tempfile::tempdir().unwrap();
        let url = format!("sqlite://{}?mode=rwc", dir.path().join("t.db").display());
        let store = Store::connect(&url).await.unwrap();
        store.migrate().await.unwrap();
        store
            .db
            .execute_unprepared("CREATE TABLE hal1695 (n INTEGER NOT NULL)")
            .await
            .unwrap();
        let tasks: Vec<_> = (0..8)
            .map(|i| {
                let store = store.clone();
                tokio::spawn(async move {
                    let txn = store.begin_write().await?;
                    let seen = txn
                        .query_one_raw(Statement::from_string(
                            txn.get_database_backend(),
                            "SELECT COUNT(*) AS c FROM hal1695",
                        ))
                        .await?
                        .and_then(|r| r.try_get::<i64>("", "c").ok())
                        .unwrap_or(0);
                    // Let the others read in the meantime.
                    tokio::time::sleep(Duration::from_millis(20)).await;
                    txn.execute_unprepared(&format!(
                        "INSERT INTO hal1695 (n) VALUES ({})",
                        seen + i
                    ))
                    .await?;
                    txn.commit().await?;
                    Ok::<_, super::Error>(())
                })
            })
            .collect();
        for t in tasks {
            t.await.unwrap().expect("a transaction failed");
        }
        let n = store
            .db
            .query_one_raw(Statement::from_string(
                store.db.get_database_backend(),
                "SELECT COUNT(*) AS c FROM hal1695",
            ))
            .await
            .unwrap()
            .unwrap()
            .try_get::<i64>("", "c")
            .unwrap();
        assert_eq!(n, 8);
    }
}
