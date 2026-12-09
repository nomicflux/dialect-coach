use dialect_coach_backend::startup;
use dialect_coach_shared::config::{CONFIG_PATH, load_config};

use anyhow::{Context, Result};
use std::net::SocketAddr;

#[tokio::main]
async fn main() -> Result<()> {
    dotenvy::dotenv().ok();
    let config = load_config(CONFIG_PATH).with_context(|| {
        format!(
            "FATAL: {CONFIG_PATH} not found or invalid. Ensure {CONFIG_PATH} exists in the working directory."
        )
    })?;

    startup::init_logging();

    let (state, tts_state) = startup::build_state(&config).await?;
    let app = startup::build_router(state, tts_state);

    // Start server
    let addr: SocketAddr = config.server.bind_address.parse()?;
    tracing::info!("Backend server listening on {}", addr);

    let listener = tokio::net::TcpListener::bind(addr).await?;
    axum::serve(listener, app).await?;

    Ok(())
}
