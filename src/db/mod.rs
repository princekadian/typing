//! Local SQLite storage. All access goes through [`worker::Worker`] on its own thread, so typing
//! never waits for the disk.
pub mod backup;
pub mod repository;
pub mod worker;

use rusqlite::Connection;
use thiserror::Error;

/// Migrations in order. Entry `n` upgrades the schema to version `n + 1`. Never edit a released
/// one; add another.
pub const MIGRATIONS: &[&str] = &[include_str!("../../migrations/0001_initial.sql")];

#[derive(Debug, Error)]
pub enum DbError {
    #[error("database: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("stored data is damaged: {0}")]
    Json(#[from] serde_json::Error),
    #[error("file: {0}")]
    Io(#[from] std::io::Error),
    #[error("this database was made by a newer version (schema {found}, supported {supported})")]
    TooNew { found: usize, supported: usize },
    #[error("{0}")]
    Invalid(String),
}

pub type Result<T> = std::result::Result<T, DbError>;

/// Applies missing migrations. Each one runs in its own transaction together with its version
/// number, so an interrupted upgrade continues where it stopped.
pub fn migrate(conn: &mut Connection, migrations: &[&str], now: i64) -> Result<()> {
    let found: usize =
        conn.pragma_query_value(None, "user_version", |r| r.get::<_, u32>(0))? as usize;
    if found > migrations.len() {
        return Err(DbError::TooNew { found, supported: migrations.len() });
    }
    for (i, sql) in migrations.iter().enumerate().skip(found) {
        let version = (i + 1) as u32;
        let tx = conn.transaction()?;
        tx.execute_batch(sql)?;
        tx.execute(
            "INSERT INTO schema_versions (version, applied_at) VALUES (?1, ?2)",
            (version, now),
        )?;
        tx.pragma_update(None, "user_version", version)?;
        tx.commit()?;
        tracing::info!("database is now at schema {version}");
    }
    Ok(())
}

/// Seconds since the Unix epoch.
pub fn unix_now() -> i64 {
    chrono::Utc::now().timestamp()
}

/// Local calendar day of a Unix time, `YYYY-MM-DD`.
pub fn local_day(at: i64) -> String {
    use chrono::TimeZone;
    chrono::Local
        .timestamp_opt(at, 0)
        .earliest()
        .map_or_else(|| "1970-01-01".into(), |t| t.format("%Y-%m-%d").to_string())
}
