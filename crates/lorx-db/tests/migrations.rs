//! HAL-1474: migrations run on SQLite and Postgres, a second run is a no-op, and every `down`
//! works. The Postgres half runs when LORX_TEST_PG_URL points at an admin connection.

use lorx_db::{Backend, Store, admin};

async fn exercise(store: &Store) {
    store.migrate().await.unwrap();
    let applied = store.applied_migrations().await.unwrap();
    assert!(!applied.is_empty());
    store.migrate().await.unwrap();
    assert_eq!(
        store.applied_migrations().await.unwrap(),
        applied,
        "second run is a no-op"
    );

    let first = store.instance().await.unwrap();
    assert_eq!(
        store.instance().await.unwrap(),
        first,
        "instance is created once"
    );

    store.migrate_down_all().await.unwrap();
    assert!(
        store.applied_migrations().await.unwrap().is_empty(),
        "every migration rolls back"
    );
    store.migrate().await.unwrap();
    assert_eq!(
        store.applied_migrations().await.unwrap(),
        applied,
        "and applies again"
    );
    store.ping().await.unwrap();
}

#[tokio::test]
async fn sqlite_migrations_are_idempotent_and_reversible() {
    let dir = tempfile::tempdir().unwrap();
    let url = format!("sqlite://{}?mode=rwc", dir.path().join("t.db").display());
    let store = Store::connect(&url).await.unwrap();
    assert_eq!(store.backend(), Backend::Sqlite);
    exercise(&store).await;
}

#[tokio::test]
async fn postgres_migrations_are_idempotent_and_reversible() {
    let Some(admin_url) = std::env::var("LORX_TEST_PG_URL")
        .ok()
        .filter(|s| !s.is_empty())
    else {
        // CI sets LORX_REQUIRE_PG so the Postgres half can never be skipped by accident there.
        assert!(
            std::env::var_os("LORX_REQUIRE_PG").is_none(),
            "LORX_REQUIRE_PG is set but LORX_TEST_PG_URL is not"
        );
        eprintln!(
            "skipping: LORX_TEST_PG_URL not set (CI sets it; see .github/workflows/rust.yml)"
        );
        return;
    };
    let name = format!("lorx_test_{}", lorx_db::new_id().to_lowercase());
    admin::create_database(&admin_url, &name).await.unwrap();
    let store = Store::connect(&admin::database_url(&admin_url, &name))
        .await
        .unwrap();
    assert_eq!(store.backend(), Backend::Postgres);
    exercise(&store).await;
    drop(store);
    admin::drop_database(&admin_url, &name).await.unwrap();
}

#[tokio::test]
async fn unsupported_urls_are_refused() {
    let err = Store::connect("mysql://x").await.unwrap_err();
    assert!(err.to_string().contains("unsupported database url"));
    for url in ["sqlite::memory:", "sqlite://file.db?mode=memory"] {
        let err = Store::connect(url).await.unwrap_err();
        assert!(
            err.to_string()
                .contains("in-memory SQLite is not supported"),
            "{url}: {err}"
        );
    }
}

/// Two servers starting against one database at the same moment end up with one instance.
#[tokio::test]
async fn concurrent_first_starts_share_one_instance() {
    let dir = tempfile::tempdir().unwrap();
    let url = format!("sqlite://{}?mode=rwc", dir.path().join("t.db").display());
    let a = Store::connect(&url).await.unwrap();
    a.migrate().await.unwrap();
    let b = Store::connect(&url).await.unwrap();
    for _ in 0..3 {
        let (x, y) = tokio::join!(a.instance(), b.instance());
        assert_eq!(x.unwrap(), y.unwrap());
    }
}

/// `migrate-down` stopped halfway leaves everything as it was, so it can be run again.
#[tokio::test]
async fn a_failed_undo_changes_nothing() {
    use sea_orm::ConnectionTrait;
    let dir = tempfile::tempdir().unwrap();
    let url = format!("sqlite://{}?mode=rwc", dir.path().join("t.db").display());
    let store = Store::connect(&url).await.unwrap();
    store.migrate().await.unwrap();
    let db = sea_orm::Database::connect(&url).await.unwrap();
    let rename = |a: &str, b: &str| format!("ALTER TABLE {a} RENAME TO {b}");
    let table = "github_installation_members";
    db.execute_unprepared(&rename(table, "away")).await.unwrap();
    let keep = "m20261230_000027_google_signin";
    assert!(store.migrate_down_to(keep).await.is_err());
    db.execute_unprepared(&rename("away", table)).await.unwrap();
    assert_eq!(store.migrate_down_to(keep).await.unwrap().len(), 1);
}

/// An older server refuses a database with migrations it does not know, so going back to one
/// starts by undoing them. Rows from before must survive that.
#[tokio::test]
async fn undoing_newer_migrations_keeps_older_rows() {
    let dir = tempfile::tempdir().unwrap();
    let url = format!("sqlite://{}?mode=rwc", dir.path().join("t.db").display());
    let store = Store::connect(&url).await.unwrap();
    store.migrate().await.unwrap();
    let keep = "m20261230_000027_google_signin";
    let instance = store.instance().await.unwrap();
    assert!(store.migrate_down_to("m0_not_one_of_ours").await.is_err());

    let undone = store.migrate_down_to(keep).await.unwrap();
    assert_eq!(
        undone.last().unwrap(),
        "m20261231_000028_github_installations"
    );
    let left = store.applied_migrations().await.unwrap();
    assert_eq!(left.last().unwrap(), keep);
    assert_eq!(store.instance().await.unwrap(), instance);
    assert!(store.migrate_down_to(keep).await.unwrap().is_empty());
    store.migrate().await.unwrap();
}
