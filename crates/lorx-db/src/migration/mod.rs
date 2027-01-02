//! Migrations, written once and run on both backends at startup.
//! Every migration has a `down`, or says in its doc comment why it cannot.

use sea_orm_migration::prelude::*;

mod m20260923_000001_instance;
mod m20260923_000002_accounts;
mod m20260923_000003_repos;
mod m20260923_000004_tokens;
mod m20260923_000005_devices;
mod m20260923_000006_identities;
mod m20260924_000007_pushes;
mod m20260924_000008_code_cache;
mod m20260924_000009_ssh_keys_unique;
mod m20260924_000010_change_requests;
mod m20260925_000011_events_by_repo;
mod m20260925_000012_cr_comments;
mod m20260925_000013_mergeability;
mod m20260925_000014_merged_change;
mod m20260925_000015_auto_merge;
mod m20260925_000016_imported;
mod m20260926_000017_commit_index;
mod m20260926_000018_runs;
mod m20260927_000019_free_and_pro;
mod m20260927_000020_runners;
mod m20261006_000021_merge_gate;
mod m20261006_000022_fail_fast;
mod m20261006_000023_lease_index;
mod m20261007_000024_secrets;
mod m20261007_000025_secret_reach;
mod m20261226_000026_github_app;
mod m20261230_000027_google_signin;
mod m20261231_000028_github_installations;
mod m20270102_000029_github_delivery_retry;
mod m20270102_000030_github_pr_comments;
mod m20270102_000031_github_external;

pub struct Migrator;

#[async_trait::async_trait]
impl MigratorTrait for Migrator {
    fn migrations() -> Vec<Box<dyn MigrationTrait>> {
        vec![
            Box::new(m20260923_000001_instance::Migration),
            Box::new(m20260923_000002_accounts::Migration),
            Box::new(m20260923_000003_repos::Migration),
            Box::new(m20260923_000004_tokens::Migration),
            Box::new(m20260923_000005_devices::Migration),
            Box::new(m20260923_000006_identities::Migration),
            Box::new(m20260924_000007_pushes::Migration),
            Box::new(m20260924_000008_code_cache::Migration),
            Box::new(m20260924_000009_ssh_keys_unique::Migration),
            Box::new(m20260924_000010_change_requests::Migration),
            Box::new(m20260925_000011_events_by_repo::Migration),
            Box::new(m20260925_000012_cr_comments::Migration),
            Box::new(m20260925_000013_mergeability::Migration),
            Box::new(m20260925_000014_merged_change::Migration),
            Box::new(m20260925_000015_auto_merge::Migration),
            Box::new(m20260925_000016_imported::Migration),
            Box::new(m20260926_000017_commit_index::Migration),
            Box::new(m20260926_000018_runs::Migration),
            Box::new(m20260927_000019_free_and_pro::Migration),
            Box::new(m20260927_000020_runners::Migration),
            Box::new(m20261006_000021_merge_gate::Migration),
            Box::new(m20261006_000022_fail_fast::Migration),
            Box::new(m20261006_000023_lease_index::Migration),
            Box::new(m20261007_000024_secrets::Migration),
            Box::new(m20261007_000025_secret_reach::Migration),
            Box::new(m20261226_000026_github_app::Migration),
            Box::new(m20261230_000027_google_signin::Migration),
            Box::new(m20261231_000028_github_installations::Migration),
            Box::new(m20270102_000029_github_delivery_retry::Migration),
            Box::new(m20270102_000030_github_pr_comments::Migration),
            Box::new(m20270102_000031_github_external::Migration),
        ]
    }
}
