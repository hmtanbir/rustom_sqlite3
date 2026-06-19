use crate::config::AppConfig;
use crate::errors::AppError;
use sqlx::{
    SqlitePool,
    sqlite::{SqliteConnectOptions, SqlitePoolOptions},
};
use std::str::FromStr;

/// Initialize and configure the SQLite connection pool.
/// Automatically runs pending database migrations upon establishment.
pub async fn init_db(config: &AppConfig) -> Result<SqlitePool, AppError> {
    tracing::info!("Initializing SQLite connection pool...");

    let options = SqliteConnectOptions::from_str(&config.database_url)
        .map_err(|e| {
            AppError::Unexpected(anyhow::anyhow!("Invalid database connection string: {}", e))
        })?
        .create_if_missing(true);

    let pool = SqlitePoolOptions::new()
        .max_connections(10)
        .acquire_timeout(std::time::Duration::from_secs(5))
        .connect_with(options)
        .await
        .map_err(AppError::Database)?;

    tracing::info!("Applying pending migrations...");
    let mut migrator = sqlx::migrate!("./db/migrations");
    migrator.set_ignore_missing(true);
    let _: () = migrator
        .run(&pool)
        .await
        .map_err(|e| AppError::Unexpected(anyhow::anyhow!("Migration failed: {}", e)))?;

    tracing::info!("SQLite database is ready.");

    // Seed data if the table is empty
    tracing::info!("Checking if seed data is needed...");
    let seed_sql = include_str!("../../db/seeds/20260612000001_seed_users.sql");
    let _ = sqlx::query(seed_sql)
        .execute(&pool)
        .await
        .map_err(|e| tracing::warn!("Failed to execute seed data: {}", e));

    Ok(pool)
}
