use crate::{
    models::session::{self, CurrentUser, SESSION_SECONDS},
    state::AppState,
};
use argon2::{
    Argon2,
    password_hash::{
        PasswordHash, PasswordHasher, PasswordVerifier, SaltString, rand_core::OsRng,
    },
};
use axum::{
    Extension, Json,
    extract::State,
    http::{HeaderMap, HeaderName, StatusCode, header},
};
use serde::Deserialize;
use std::sync::LazyLock;
use uuid::Uuid;

type Cookie = ([(HeaderName, String); 1], StatusCode);

#[derive(Deserialize)]
pub struct Credenciales {
    email: String,
    password: String,
}

#[derive(Deserialize)]
pub struct CambioPassword {
    actual: String,
    nueva: String,
}

// Hash falso con los mismos parámetros que los reales.
// Se verifica cuando el email NO existe, para que tarde igual
// y no se pueda descubrir qué emails están registrados.
static DUMMY_HASH: LazyLock<String> = LazyLock::new(|| {
    let salt = SaltString::generate(&mut OsRng);
    Argon2::default()
        .hash_password(b"contrasena-falsa", &salt)
        .expect("no se pudo generar el hash falso")
        .to_string()
});

fn error_interno(e: impl std::fmt::Display) -> StatusCode {
    tracing::error!("{e}");
    StatusCode::INTERNAL_SERVER_ERROR
}

fn cookie(token: &str, seconds: u32, production: bool) -> Cookie {
    // true  -> añade "; Secure" (la cookie solo viaja por HTTPS)
    // false -> sin Secure, para que funcione en http://localhost
    let secure = if production { "; Secure" } else { "" };
    let value =
        format!("session={token}; HttpOnly; SameSite=Lax; Path=/; Max-Age={seconds}{secure}");
    ([(header::SET_COOKIE, value)], StatusCode::NO_CONTENT)
}

// POST /api/auth/login
pub async fn pub_login_post(
    State(s): State<AppState>,
    Json(data): Json<Credenciales>,
) -> Result<Cookie, StatusCode> {
    let row: Option<(Uuid, String)> =
        sqlx::query_as("SELECT id, password_hash FROM users WHERE email = $1")
            .bind(data.email.trim().to_lowercase())
            .fetch_optional(&s.db)
            .await
            .map_err(error_interno)?;

    // Si el usuario no existe, se verifica contra el hash falso (mismo tiempo de respuesta)
    let existe = row.is_some();
    let (id, hash) = row.unwrap_or_else(|| (Uuid::nil(), DUMMY_HASH.clone()));

    let ok = tokio::task::spawn_blocking(move || {
        PasswordHash::new(&hash).is_ok_and(|h| {
            Argon2::default()
                .verify_password(data.password.as_bytes(), &h)
                .is_ok()
        })
    })
    .await
    .map_err(error_interno)?;

    // Mismo 401 para "no existe" y "contraseña incorrecta"
    if !ok || !existe {
        return Err(StatusCode::UNAUTHORIZED);
    }

    let token = session::create(&s.db, id).await.map_err(error_interno)?;
    Ok(cookie(&token, SESSION_SECONDS, s.production))
}

// GET /api/auth/me
pub async fn a_me(Extension(user): Extension<CurrentUser>) -> Json<CurrentUser> {
    Json(user)
}

// POST /api/auth/logout
// Es pública a propósito: así, aunque la sesión ya haya expirado,
// el navegador siempre recibe la orden de borrar la cookie.
pub async fn pub_logout_post(
    State(s): State<AppState>,
    headers: HeaderMap,
) -> Result<Cookie, StatusCode> {
    if let Some(token) = session::token(&headers) {
        session::delete(&s.db, token).await.map_err(error_interno)?;
    }
    Ok(cookie("", 0, s.production))
}

// POST /api/auth/logoutall
// Cierra la sesión en todos los dispositivos del usuario
pub async fn a_logoutall_post(
    State(s): State<AppState>,
    Extension(user): Extension<CurrentUser>,
) -> Result<Cookie, StatusCode> {
    session::delete_all_for_user(&s.db, user.id)
        .await
        .map_err(error_interno)?;
    Ok(cookie("", 0, s.production))
}

// POST /api/auth/changepassword   body: { "actual": "...", "nueva": "..." }
// Verifica la contraseña actual, guarda la nueva, cierra TODAS las sesiones
// (por si alguien más estaba dentro) y abre una nueva para este dispositivo.
pub async fn a_changepassword_post(
    State(s): State<AppState>,
    Extension(user): Extension<CurrentUser>,
    Json(data): Json<CambioPassword>,
) -> Result<Cookie, StatusCode> {
    if data.nueva.len() < 8 {
        return Err(StatusCode::BAD_REQUEST);
    }

    let hash: String = sqlx::query_scalar("SELECT password_hash FROM users WHERE id = $1")
        .bind(user.id)
        .fetch_one(&s.db)
        .await
        .map_err(error_interno)?;

    // Some(hash nuevo) si la contraseña actual es correcta, None si no
    let nuevo_hash = tokio::task::spawn_blocking(move || {
        let valida = PasswordHash::new(&hash).is_ok_and(|h| {
            Argon2::default()
                .verify_password(data.actual.as_bytes(), &h)
                .is_ok()
        });
        if !valida {
            return Ok(None);
        }
        let salt = SaltString::generate(&mut OsRng);
        Argon2::default()
            .hash_password(data.nueva.as_bytes(), &salt)
            .map(|h| Some(h.to_string()))
    })
    .await
    .map_err(error_interno)?
    .map_err(error_interno)?
    .ok_or(StatusCode::UNAUTHORIZED)?;

    sqlx::query("UPDATE users SET password_hash = $1 WHERE id = $2")
        .bind(nuevo_hash)
        .bind(user.id)
        .execute(&s.db)
        .await
        .map_err(error_interno)?;

    session::delete_all_for_user(&s.db, user.id)
        .await
        .map_err(error_interno)?;
    let token = session::create(&s.db, user.id)
        .await
        .map_err(error_interno)?;
    Ok(cookie(&token, SESSION_SECONDS, s.production))
}