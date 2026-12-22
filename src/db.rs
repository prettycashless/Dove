use crate::error::Result;
use sqlx::{sqlite::SqlitePoolOptions, SqlitePool};
use std::path::Path;

pub async fn init_pool(database_url: &str) -> Result<SqlitePool> {
    // Ensure parent directory exists for file-backed SQLite databases.
    if let Some(path_part) = database_url.strip_prefix("sqlite://") {
        let clean_path = path_part.split('?').next().unwrap_or(path_part);
        if clean_path != ":memory:" && !clean_path.is_empty() {
            if let Some(parent) = Path::new(clean_path).parent() {
                if !parent.as_os_str().is_empty() {
                    std::fs::create_dir_all(parent).ok();
                }
            }
        }
    }

    let pool = SqlitePoolOptions::new()
        .max_connections(5)
        .connect(database_url)
        .await?;

    // Pragmas suitable for reliable local SQLite operation
    sqlx::query("PRAGMA foreign_keys = ON;").execute(&pool).await?;
    sqlx::query("PRAGMA busy_timeout = 5000;").execute(&pool).await?;

    // Run embedded migrations automatically on startup
    sqlx::migrate!("./migrations").run(&pool).await?;

    Ok(pool)
}
