use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions, SqliteSynchronous};
use sqlx::SqlitePool;
use std::path::Path;
use std::str::FromStr;
use std::time::Duration;

use crate::domain::errors::DomainError;

pub async fn create_sqlite_pool(database_path: Option<&Path>) -> Result<SqlitePool, DomainError> {
    let options = match database_path {
        Some(path) => SqliteConnectOptions::new()
            .filename(path)
            .create_if_missing(true)
            .journal_mode(SqliteJournalMode::Wal)
            .synchronous(SqliteSynchronous::Normal)
            .busy_timeout(Duration::from_secs(5))
            .foreign_keys(true),
        None => SqliteConnectOptions::from_str("sqlite::memory:")
            .map_err(|e| DomainError::Database(e.to_string()))?
            .busy_timeout(Duration::from_secs(5))
            .foreign_keys(true),
    };

    let pool_options = SqlitePoolOptions::new()
        .max_connections(if database_path.is_some() { 10 } else { 1 })
        .acquire_timeout(Duration::from_secs(15));

    let pool_options = if database_path.is_none() {
        pool_options.idle_timeout(None).max_lifetime(None)
    } else {
        pool_options
    };

    let pool = pool_options
        .connect_with(options)
        .await
        .map_err(|e| DomainError::Database(format!("Failed to open SQLite pool: {e}")))?;

    sqlx::migrate!("./migrations")
        .run(&pool)
        .await
        .map_err(|e| DomainError::Database(format!("Failed to run SQLite migrations: {e}")))?;

    Ok(pool)
}
