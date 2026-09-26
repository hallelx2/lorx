use std::time::Duration;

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

/// The only way into the database.
#[derive(Clone, Debug)]
pub struct Store {
    pub(crate) db: DatabaseConnection,
    backend: Backend,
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
        Ok(Self { db, backend })
    }

    pub fn backend(&self) -> Backend {
        self.backend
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
