use serde::Serialize;
use sqlx::{FromRow, PgPool};
use uuid::Uuid;

#[derive(FromRow, Serialize)]
pub struct Migration {
    // <columnas>
    pub version: i64,
    pub description: String,
    pub installed_on: chrono::DateTime<chrono::Utc>,
    pub success: bool,
    pub execution_time: i64,
    // </columnas>
}

#[allow(dead_code)]
impl Migration {
    pub async fn find_all(db: &PgPool) -> Result<Vec<Self>, sqlx::Error> {
        sqlx::query_as("SELECT * FROM migrations ORDER BY id").fetch_all(db).await
    }

    pub async fn find_by_id(db: &PgPool, id: Uuid) -> Result<Option<Self>, sqlx::Error> {
        sqlx::query_as("SELECT * FROM migrations WHERE id = $1").bind(id).fetch_optional(db).await
    }
}
