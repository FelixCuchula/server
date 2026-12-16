use crate::{
    models::{session::CurrentUser, user::User},
    state::AppState,
};
use argon2::{
    Argon2,
    password_hash::{PasswordHasher, SaltString, rand_core::OsRng},
};
use axum::{
    Extension, Json,
    extract::{Path, State},
    http::StatusCode,
};
use serde::Deserialize;
use uuid::Uuid;

#[derive(Deserialize)]
pub struct NuevoUsuario {
    email: String,
    password: String,
}

fn error_interno(e: impl std::fmt::Display) -> StatusCode {
    tracing::error!("{e}");
    StatusCode::INTERNAL_SERVER_ERROR
}

// POST /api/usuarios/register
pub async fn pub_register_post(
    State(s): State<AppState>,
    Json(data): Json<NuevoUsuario>,
) -> Result<(StatusCode, Json<Uuid>), StatusCode> {
    let email = data.email.trim().to_lowercase();
    if !email.contains('@') || data.password.len() < 8 {
        return Err(StatusCode::BAD_REQUEST);
    }

    let hash = tokio::task::spawn_blocking(move || {
        let salt = SaltString::generate(&mut OsRng);
        Argon2::default()
            .hash_password(data.password.as_bytes(), &salt)
            .map(|h| h.to_string())
    })
    .await
    .map_err(error_interno)?
    .map_err(error_interno)?;

    let id: Uuid =
        sqlx::query_scalar("INSERT INTO users (email, password_hash) VALUES ($1, $2) RETURNING id")
            .bind(email)
            .bind(hash)
            .fetch_one(&s.db)
            .await
            .map_err(|e| match e.as_database_error() {
                Some(db) if db.is_unique_violation() => StatusCode::CONFLICT,
                _ => error_interno(e),
            })?;

    Ok((StatusCode::CREATED, Json(id)))
}

// GET /api/usuarios/total  (antes era pública, ahora solo admin)
pub async fn ar_total(State(s): State<AppState>) -> Result<Json<i64>, StatusCode> {
    sqlx::query_scalar("SELECT COUNT(*) FROM users")
        .fetch_one(&s.db)
        .await
        .map(Json)
        .map_err(error_interno)
}

// GET /api/usuarios/lista
pub async fn ar_lista(State(s): State<AppState>) -> Result<Json<Vec<User>>, StatusCode> {
    User::find_all(&s.db).await.map(Json).map_err(error_interno)
}

// GET /api/usuarios/usuario/{id}
// Un usuario solo puede ver su propio perfil; el admin puede ver cualquiera.
pub async fn a_usuario_get(
    State(s): State<AppState>,
    Extension(actual): Extension<CurrentUser>,
    Path(id): Path<Uuid>,
) -> Result<Json<User>, StatusCode> {
    let es_admin = actual.roles.iter().any(|r| r == "admin");
    if actual.id != id && !es_admin {
        return Err(StatusCode::FORBIDDEN);
    }

    User::find_by_id(&s.db, id)
        .await
        .map_err(error_interno)?
        .map(Json)
        .ok_or(StatusCode::NOT_FOUND)
}

// POST /api/usuarios/usuario
// Pendiente de implementar: devuelve 501 para no aparentar que creó algo
pub async fn ar_usuario_post() -> StatusCode {
    StatusCode::NOT_IMPLEMENTED
}