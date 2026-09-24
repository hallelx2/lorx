//! SSH keys become one per server (HAL-1485), each with a use: `auth` (git over SSH),
//! `signing` (commit and tag signatures) or `both`.
//!
//! Until now a key was unique per user and use, and only device approval added keys (always
//! `signing`). A key that authenticates must name exactly one account, and a signature must
//! name exactly one signer, so the fingerprint becomes unique across the server. Rows that
//! would break that are resolved first:
//! - one user holding a key twice, once for each use, keeps one row with `both`;
//! - two users holding the same key: the one who added it first keeps it.
//!
//! `down` restores the per-user index; the merged and removed rows stay as they are.

use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[derive(DeriveIden)]
enum SshKeys {
    Table,
    UserId,
    Fingerprint,
    Kind,
}

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        let db = manager.get_connection();
        // One user, one key, both uses: the older row becomes `both`, the newer one goes.
        db.execute_unprepared(
            "UPDATE ssh_keys SET kind = 'both' WHERE EXISTS (
               SELECT 1 FROM ssh_keys k2
               WHERE k2.user_id = ssh_keys.user_id AND k2.fingerprint = ssh_keys.fingerprint
                 AND k2.kind <> ssh_keys.kind
                 AND (k2.created_at > ssh_keys.created_at
                      OR (k2.created_at = ssh_keys.created_at AND k2.id > ssh_keys.id)))",
        )
        .await?;
        // Then every later copy of a fingerprint, whoever holds it, goes.
        db.execute_unprepared(
            "DELETE FROM ssh_keys WHERE EXISTS (
               SELECT 1 FROM ssh_keys k2
               WHERE k2.fingerprint = ssh_keys.fingerprint
                 AND (k2.created_at < ssh_keys.created_at
                      OR (k2.created_at = ssh_keys.created_at AND k2.id < ssh_keys.id)))",
        )
        .await?;
        manager
            .drop_index(
                Index::drop()
                    .name("ssh_keys_user_fingerprint_kind")
                    .table(SshKeys::Table)
                    .to_owned(),
            )
            .await?;
        manager
            .create_index(
                Index::create()
                    .name("ssh_keys_fingerprint")
                    .table(SshKeys::Table)
                    .col(SshKeys::Fingerprint)
                    .unique()
                    .to_owned(),
            )
            .await?;
        manager
            .create_index(
                Index::create()
                    .name("ssh_keys_user")
                    .table(SshKeys::Table)
                    .col(SshKeys::UserId)
                    .to_owned(),
            )
            .await?;
        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .drop_index(
                Index::drop()
                    .name("ssh_keys_user")
                    .table(SshKeys::Table)
                    .to_owned(),
            )
            .await?;
        manager
            .drop_index(
                Index::drop()
                    .name("ssh_keys_fingerprint")
                    .table(SshKeys::Table)
                    .to_owned(),
            )
            .await?;
        manager
            .create_index(
                Index::create()
                    .name("ssh_keys_user_fingerprint_kind")
                    .table(SshKeys::Table)
                    .col(SshKeys::UserId)
                    .col(SshKeys::Fingerprint)
                    .col(SshKeys::Kind)
                    .unique()
                    .to_owned(),
            )
            .await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use sea_orm::{ConnectionTrait, Database, Statement};
    use sea_orm_migration::MigratorTrait;

    use crate::Migrator;

    #[tokio::test]
    async fn duplicate_keys_are_merged_or_dropped_before_the_fingerprint_becomes_unique() {
        let dir = tempfile::tempdir().unwrap();
        let url = format!("sqlite://{}?mode=rwc", dir.path().join("t.db").display());
        let db = Database::connect(&url).await.unwrap();
        // Everything before this migration (found by name: later ones come after it).
        let before = Migrator::migrations()
            .iter()
            .position(|m| m.name() == "m20260924_000009_ssh_keys_unique")
            .expect("this migration is listed") as u32;
        Migrator::up(&db, Some(before)).await.unwrap();
        for (id, name) in [("u1", "anna"), ("u2", "bob")] {
            db.execute_unprepared(&format!(
                "INSERT INTO users (id, username, username_key, name, kind, plan, security_stamp, created_at)
                 VALUES ('{id}', '{name}', '{name}', '{name}', 'personal', 'self', 's', '2026-01-01T00:00:00Z')"
            ))
            .await
            .unwrap();
        }
        let key = |id: &str, user: &str, kind: &str, fp: &str, at: &str| {
            format!(
                "INSERT INTO ssh_keys (id, user_id, kind, title, public_key, fingerprint, created_at)
                 VALUES ('{id}', '{user}', '{kind}', '{id}', 'ssh-ed25519 AAAA', '{fp}', '{at}')"
            )
        };
        for sql in [
            // anna has key A twice, once for each use: one row, `both`.
            key("k1", "u1", "signing", "A", "2026-01-01T00:00:01Z"),
            key("k2", "u1", "auth", "A", "2026-01-01T00:00:02Z"),
            // bob added key A later: anna had it first.
            key("k3", "u2", "signing", "A", "2026-01-01T00:00:03Z"),
            // bob added key B first, anna later: bob keeps it.
            key("k4", "u2", "signing", "B", "2026-01-01T00:00:01Z"),
            key("k5", "u1", "signing", "B", "2026-01-01T00:00:02Z"),
        ] {
            db.execute_unprepared(&sql).await.unwrap();
        }
        Migrator::up(&db, None).await.unwrap();
        let rows = db
            .query_all_raw(Statement::from_string(
                db.get_database_backend(),
                "SELECT id, user_id, kind FROM ssh_keys ORDER BY id",
            ))
            .await
            .unwrap();
        let got: Vec<(String, String, String)> = rows
            .iter()
            .map(|r| {
                (
                    r.try_get("", "id").unwrap(),
                    r.try_get("", "user_id").unwrap(),
                    r.try_get("", "kind").unwrap(),
                )
            })
            .collect();
        assert_eq!(
            got,
            vec![
                ("k1".into(), "u1".into(), "both".into()),
                ("k4".into(), "u2".into(), "signing".into()),
            ]
        );
        // And the fingerprint is unique from now on.
        assert!(
            db.execute_unprepared(&key("k6", "u2", "auth", "A", "2026-01-01T00:00:09Z"))
                .await
                .is_err()
        );
    }
}
