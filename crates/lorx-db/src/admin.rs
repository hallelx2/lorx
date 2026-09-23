//! Creating and dropping whole Postgres databases: provisioning, and giving each integration
//! test its own database.

use sea_orm::{ConnectionTrait, Database};

use crate::Error;

fn check_name(name: &str) -> Result<(), Error> {
    if name.is_empty()
        || name.len() > 63
        || !name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
    {
        return Err(Error::UnsupportedUrl(format!(
            "invalid database name {name:?}"
        )));
    }
    Ok(())
}

/// Creates database `name` using an admin connection URL.
pub async fn create_database(admin_url: &str, name: &str) -> Result<(), Error> {
    check_name(name)?;
    let db = Database::connect(admin_url).await?;
    db.execute_unprepared(&format!("CREATE DATABASE \"{name}\""))
        .await?;
    db.close().await?;
    Ok(())
}

/// Drops database `name`, disconnecting anyone still using it.
pub async fn drop_database(admin_url: &str, name: &str) -> Result<(), Error> {
    check_name(name)?;
    let db = Database::connect(admin_url).await?;
    db.execute_unprepared(&format!("DROP DATABASE IF EXISTS \"{name}\" WITH (FORCE)"))
        .await?;
    db.close().await?;
    Ok(())
}

/// The admin URL with its database swapped for `name`.
pub fn database_url(admin_url: &str, name: &str) -> String {
    let (base, query) = match admin_url.split_once('?') {
        Some((b, q)) => (b, Some(q)),
        None => (admin_url, None),
    };
    let base = match base.rfind('/') {
        // keep "postgres://host" intact when there is no path
        Some(i) if base[..i].contains("//") && i > base.find("//").unwrap_or(0) + 1 => &base[..i],
        _ => base,
    };
    match query {
        Some(q) => format!("{base}/{name}?{q}"),
        None => format!("{base}/{name}"),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn swaps_the_database() {
        assert_eq!(
            super::database_url("postgres://u:p@h:5432/postgres", "x"),
            "postgres://u:p@h:5432/x"
        );
        assert_eq!(
            super::database_url("postgres://u:p@h/postgres?sslmode=disable", "x"),
            "postgres://u:p@h/x?sslmode=disable"
        );
        assert_eq!(
            super::database_url("postgres://u:p@h", "x"),
            "postgres://u:p@h/x"
        );
    }
}
