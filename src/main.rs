mod models;
mod routes;
mod server;
mod state;

use server::Server;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    dotenvy::dotenv().ok();
    tracing_subscriber::fmt()
        .with_env_filter("info,tower_http=debug,sqlx::postgres::notice=warn")
        .init();

    let server = Server::new().await?;
    server.listen().await
}
