use axum::{
    extract::{
        ws::{Message, WebSocket, WebSocketUpgrade},
        State,
    },
    response::IntoResponse,
    routing::get,
    Router,
};
use dotenvy::dotenv;
use sqlx::PgPool;
use std::net::SocketAddr;
use tokio::net::TcpListener;
use uuid::Uuid;

#[tokio::main]
async fn main() {
    dotenv().ok();

    let database_url =
        std::env::var("DATABASE_URL").expect("DATABASE_URL no definida");

    let pool = PgPool::connect(&database_url)
        .await
        .expect("No se pudo conectar a PostgreSQL");

    println!("✅ PostgreSQL conectado");

    let app = Router::new()
        .route("/", get(|| async { "Server online" }))
        .route("/ws", get(ws_handler))
        .with_state(pool);

    let addr = SocketAddr::from(([0, 0, 0, 0], 3000));
    println!("🚀 WebSocket server en {}", addr);

    let listener = TcpListener::bind(addr).await.unwrap();

    axum::serve(listener, app).await.unwrap();
}

async fn ws_handler(
    ws: WebSocketUpgrade,
    State(pool): State<PgPool>,
) -> impl IntoResponse {
    ws.on_upgrade(|socket| handle_socket(socket, pool))
}

async fn handle_socket(mut socket: WebSocket, pool: PgPool) {
    let connection_id = Uuid::new_v4();

    // registrar conexión
    let _ = sqlx::query!(
        "INSERT INTO connections (id) VALUES ($1)",
        connection_id
    )
    .execute(&pool)
    .await;

    println!("🔌 Cliente conectado: {}", connection_id);

    while let Some(msg) = socket.recv().await {
        match msg {
            Ok(Message::Binary(data)) => {
                // guardar binario
                let _ = sqlx::query!(
                    "INSERT INTO packets (connection_id, payload) VALUES ($1, $2)",
                    connection_id,
                    data
                )
                .execute(&pool)
                .await;

                // eco binario
                let _ = socket
                    .send(Message::Binary(data))
                    .await;
            }
            Ok(Message::Close(_)) => break,
            _ => {}
        }
    }

    println!("❌ Cliente desconectado: {}", connection_id);
}
