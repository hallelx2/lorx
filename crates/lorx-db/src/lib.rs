//! Lorx's database: one schema, one set of migrations and one data-access layer that run on
//! SQLite (the `lorx serve` default for self-hosting) and on Postgres (managed Lorx).
//!
//! Handlers talk to [`Store`] and get `lorx_core` types back; SeaORM stays inside this crate.
//! Conventions every table follows:
//! - primary keys are ULIDs stored as text, so ids sort by creation time and look the same on
//!   both backends;
//! - timestamps are stored in UTC (the UI renders relative times, the database keeps real ones);
//! - records the design lets people restore (repositories: 30 days) carry `deleted_at`;
//! - "who did it" columns store an actor reference (`user:…`, `agent:…`, `review`, `system`).

mod accounts;
pub mod admin;
mod change_requests;
mod code_cache;
mod contributions;
mod cr_comments;
mod cr_import;
mod devices;
mod entity;
mod github;
mod identities;
mod migration;
mod pushes;
mod repos;
mod runners;
mod runs;
mod secrets;
mod ssh_keys;
mod store;
mod tokens;

pub use accounts::{
    NewAuditEvent, NewPendingSignup, NewSession, PendingSignup, key as normalise_key,
};
pub use change_requests::{
    AutoMerge, ChangeRequest, CrEdit, CrEvent, CrFilter, CrState, CrTotals, Mergeability,
    NewChangeRequest, NewRevision, Revision,
};
pub use contributions::{AuthoredCommit, CrActivity, IndexedCommit, RepoScan, ReviewActivity};
pub use cr_comments::{Anchor, Comment, NewComment, NewReview, Review};
pub use cr_import::{ImportReport, ImportedComment, ImportedCr, ImportedReview};
pub use devices::{
    DeviceAuthorization, DeviceClient, DeviceStatus, NewDeviceAuthorization, NewDeviceSession,
    NewDeviceTokens, Poll, Refresh,
};
pub use github::{
    DeliveryClaim, GithubCheckRun, GithubDelivery, GithubDeployment, GithubExternalCheck,
    GithubInstallation, GithubPrComment, GithubPull, GithubRepoLink, NewGithubCheckRun,
    NewGithubDeployment, NewGithubExternalCheck, NewGithubInstallation, NewGithubPull,
    NewGithubRepoLink,
};
pub use identities::{FlowIntent, Identity, NewOAuthFlow, OAuthFlow, ProviderProfile};
pub use migration::Migrator;
pub use pushes::{
    BranchRuleFlags, NewEvent, NewRefUpdate, RefUpdate, RefUpdateStatus, Settlement, StoredEvent,
};
pub use repos::NewRepo;
pub use runners::{NewRunner, Runner, RunnerScope, WaitingJob};
pub use runs::{JobStatus, Leased, MAX_ATTEMPTS, NewRun, NewRunJob, Run, RunFilter, RunJob};
pub use secrets::{SealedSecret, SecretMeta, SecretScope};
pub use ssh_keys::{AddKeyError, KeyUse, NewSshKey, SshKey};
pub use store::{Backend, Error, Store};
pub use tokens::NewToken;

/// A new primary key: a ULID as 26 characters of Crockford base32, sortable by creation time.
pub fn new_id() -> String {
    ulid::Ulid::generate().to_string()
}
