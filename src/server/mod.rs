use crate::{
    models::session,
    routes,
    state::{AppState, is_production},
};
use axum::{
    Json, Router,
    extract::DefaultBodyLimit,
    http::{HeaderValue, Method, StatusCode, header},
    routing::get,
};
use serde_json::json;
use sqlx::migrate::MigrateDatabase;
use std::{env, error::Error, net::SocketAddr, sync::Arc, time::Duration};
use tower_governor::{GovernorLayer, governor::GovernorConfigBuilder};
use tower_http::{
    cors::{AllowOrigin, CorsLayer},
    services::ServeDir,
    trace::TraceLayer,
};

pub struct Server {
    port: u16,
    app: Router,
}

impl Server {
    pub async fn new() -> Result<Self, Box<dyn Error>> {
        let port = env::var("PORT").unwrap_or_else(|_| "8080".into()).parse()?;
        let state = Self::connect_to_database().await?;
        Self::spawn_session_cleanup(state.db.clone());
        let production = state.production;
        let app = Self::middlewares(Self::routes(state), production)?;
        Ok(Self { port, app })
    }

    async fn connect_to_database() -> Result<AppState, Box<dyn Error>> {
        let url = env::var("DATABASE_URL")?;

        if !sqlx::Postgres::database_exists(&url).await? {
            sqlx::Postgres::create_database(&url).await?;
            println!("🆕 Base de datos creada");
        }

        let db = sqlx::PgPool::connect(&url).await?;
        sqlx::migrate!().run(&db).await?;

        let name: String = sqlx::query_scalar("SELECT current_database()::text")
            .fetch_one(&db)
            .await?;
        println!("✅ Base de datos conectada: {name}");

        let production = is_production();
        println!(
            "⚙️  Modo: {}",
            if production { "PRODUCCIÓN" } else { "DESARROLLO" }
        );

        Ok(AppState { db, production })
    }

    // Tarea en segundo plano: borra las sesiones vencidas al arrancar y luego cada hora
    fn spawn_session_cleanup(db: sqlx::PgPool) {
        tokio::spawn(async move {
            let mut timer = tokio::time::interval(Duration::from_secs(3600));
            loop {
                timer.tick().await;
                match session::cleanup_expired(&db).await {
                    Ok(n) if n > 0 => tracing::info!("sesiones vencidas borradas: {n}"),
                    Ok(_) => {}
                    Err(e) => tracing::error!("error limpiando sesiones: {e}"),
                }
            }
        });
    }

    fn routes(state: AppState) -> Router {
        Router::new()
            .route(
                "/status",
                get(|| async { Json(json!({ "status": "online" })) }),
            )
            .merge(routes::router(state.clone()))
            .nest_service("/gallery", ServeDir::new("public/gallery"))
            .fallback(|| async {
                (
                    StatusCode::NOT_FOUND,
                    Json(json!({ "error": "Ruta no encontrada" })),
                )
            })
            .with_state(state)
    }

    fn middlewares(app: Router, production: bool) -> Result<Router, Box<dyn Error>> {
        let origins = env::var("ORIGINS")
            .unwrap_or_else(|_| "http://localhost:5173".into())
            .split(',')
            .map(|o| o.trim().parse::<HeaderValue>())
            .collect::<Result<Vec<_>, _>>()?;

        let cors = CorsLayer::new()
            .allow_origin(AllowOrigin::list(origins))
            .allow_methods([
                Method::GET,
                Method::POST,
                Method::PUT,
                Method::PATCH,
                Method::DELETE,
            ])
            .allow_headers([header::CONTENT_TYPE, header::AUTHORIZATION])
            .allow_credentials(true);

        let app = app
            .layer(DefaultBodyLimit::max(10 * 1024 * 1024))
            .layer(cors)
            .layer(TraceLayer::new_for_http());

        // PRODUCTION=true  -> máx. 1 petición/seg por IP, con ráfaga de 10
        // PRODUCTION=false -> sin límite, para no estorbar mientras pruebas
        if production {
            let config = Arc::new(
                GovernorConfigBuilder::default()
                    .per_second(1)
                    .burst_size(10)
                    .finish()
                    .ok_or("config del rate limiter inválida")?,
            );
            Ok(app.layer(GovernorLayer::new(config)))
        } else {
            Ok(app)
        }
    }

    pub async fn listen(self) -> Result<(), Box<dyn Error>> {
        let listener = tokio::net::TcpListener::bind(("0.0.0.0", self.port)).await?;
        routes::print();
        println!("🚀 Servidor en http://localhost:{}", self.port);
        // Se necesita la IP del cliente para el límite de peticiones
        axum::serve(
            listener,
            self.app.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .await?;
        Ok(())
    }
}