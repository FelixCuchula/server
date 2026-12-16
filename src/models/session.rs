use argon2::password_hash::rand_core::{OsRng, RngCore};
use axum::http::{HeaderMap, header};
use serde::Serialize;
use sha2::{Digest, Sha256};
use sqlx::{FromRow, PgPool};
use uuid::Uuid;

// Duración de la sesión. La cookie y la base de datos usan esta misma constante.
pub const SESSION_SECONDS: u32 = 8 * 60 * 60;

// Máximo de sesiones por usuario si MAX_SESSIONS no está en el .env
const DEFAULT_MAX_SESSIONS: i64 = 5;

// El token son 32 bytes aleatorios en hexadecimal = 64 caracteres
const TOKEN_LEN: usize = 64;

// Fila de la tabla "sessions". No es Serialize a propósito: nunca debe salir en un JSON.
// db:pull reescribe lo que hay entre los marcadores (omite columnas con "token" o "password").
#[allow(dead_code)]
#[derive(FromRow)]
pub struct Session {
    // <columnas>
    pub user_id: Uuid,
    pub expires_at: chrono::DateTime<chrono::Utc>,
    // </columnas>
}

#[derive(Clone, FromRow, Serialize)]
pub struct CurrentUser {
    pub id: Uuid,
    pub email: String,
    pub roles: Vec<String>,
}

fn to_hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

// En la base se guarda solo el hash del token (SHA-256 en hex).
// Al ser un token aleatorio de 256 bits, no necesita sal ni algo lento como Argon2.
fn hash_token(token: &str) -> String {
    to_hex(&Sha256::digest(token.as_bytes()))
}

fn max_sessions() -> i64 {
    std::env::var("MAX_SESSIONS")
        .ok()
        .and_then(|v| v.trim().parse::<i64>().ok())
        .filter(|n| *n > 0)
        .unwrap_or(DEFAULT_MAX_SESSIONS)
}

// Lee el token desde la cookie "session".
// Devuelve None si:
//   - no hay cookie
//   - hay más de una cookie "session" (ambiguo, evita sesiones fantasma)
//   - el formato no es el esperado (así ni se consulta la base)
pub fn token(headers: &HeaderMap) -> Option<&str> {
    let mut found = headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .filter_map(|c| c.trim().strip_prefix("session="));

    let token = found.next()?;
    if found.next().is_some() {
        return None;
    }
    (token.len() == TOKEN_LEN && token.bytes().all(|b| b.is_ascii_hexdigit())).then_some(token)
}

// Crea una sesión nueva y devuelve el token (solo viaja al cliente, nunca se guarda tal cual).
// Si el usuario supera MAX_SESSIONS, se borran las más antiguas.
pub async fn create(db: &PgPool, user_id: Uuid) -> Result<String, sqlx::Error> {
    // Token generado en Rust con el generador del sistema operativo: sin viaje extra a la base
    let mut bytes = [0u8; 32];
    OsRng.fill_bytes(&mut bytes);
    let token = to_hex(&bytes);

    let mut tx = db.begin().await?;

    sqlx::query(
        "INSERT INTO sessions (token_hash, user_id, expires_at)
         VALUES ($1, $2, now() + make_interval(secs => $3))",
    )
    .bind(hash_token(&token))
    .bind(user_id)
    .bind(f64::from(SESSION_SECONDS))
    .execute(&mut *tx)
    .await?;

    // Se queda con las N más recientes de este usuario y borra el resto
    sqlx::query(
        "DELETE FROM sessions
         WHERE user_id = $1
           AND token_hash NOT IN (
               SELECT token_hash FROM sessions
               WHERE user_id = $1
               ORDER BY expires_at DESC
               LIMIT $2
           )",
    )
    .bind(user_id)
    .bind(max_sessions())
    .execute(&mut *tx)
    .await?;

    tx.commit().await?;
    Ok(token)
}

pub async fn find_user(db: &PgPool, token: &str) -> Result<Option<CurrentUser>, sqlx::Error> {
    sqlx::query_as(
        "SELECT u.id, u.email,
            ARRAY(SELECT r.name FROM user_roles ur JOIN roles r ON r.id = ur.role_id WHERE ur.user_id = u.id) AS roles
         FROM sessions s JOIN users u ON u.id = s.user_id
         WHERE s.token_hash = $1 AND s.expires_at > now()",
    )
    .bind(hash_token(token))
    .fetch_optional(db)
    .await
}

// Cierra una sola sesión (logout normal)
pub async fn delete(db: &PgPool, token: &str) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM sessions WHERE token_hash = $1")
        .bind(hash_token(token))
        .execute(db)
        .await?;
    Ok(())
}

// Cierra todas las sesiones de un usuario ("cerrar sesión en todos lados"
// y al cambiar la contraseña)
pub async fn delete_all_for_user(db: &PgPool, user_id: Uuid) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM sessions WHERE user_id = $1")
        .bind(user_id)
        .execute(db)
        .await?;
    Ok(())
}

// Borra las sesiones vencidas. Devuelve cuántas borró.
pub async fn cleanup_expired(db: &PgPool) -> Result<u64, sqlx::Error> {
    let r = sqlx::query("DELETE FROM sessions WHERE expires_at < now()")
        .execute(db)
        .await?;
    Ok(r.rows_affected())
}