use crate::{models::session::CurrentUser, state::AppState};
use axum::{
    extract::{Request, State},
    http::StatusCode,
    middleware::Next,
    response::Response,
};

pub async fn handle(
    State(_s): State<AppState>,
    req: Request,
    next: Next,
) -> Result<Response, StatusCode> {
    let admin = req
        .extensions()
        .get::<CurrentUser>()
        .is_some_and(|u| u.roles.iter().any(|r| r == "admin"));
    if !admin {
        return Err(StatusCode::FORBIDDEN);
    }
    Ok(next.run(req).await)
}
