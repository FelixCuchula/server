#[derive(Clone)]
pub struct AppState {
    pub db: sqlx::PgPool,
    // true = producción, false = desarrollo
    pub production: bool,
}

// Solo PRODUCTION=false activa el modo desarrollo.
// Si la variable falta o tiene otro valor, se asume producción.
pub fn is_production() -> bool {
    !std::env::var("PRODUCTION").is_ok_and(|v| v.trim().eq_ignore_ascii_case("false"))
}