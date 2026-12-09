use crate::{
    admin, admin_invites, agent_service, auth_service, embedding_service, persistence,
    qdrant_service, rate_limiter, selection_cache::SelectionCache, state::AppState, tts_handler,
    tts_service, websocket,
};
use anyhow::{Context, Result};
use axum::{
    Router,
    http::StatusCode,
    response::{Html, IntoResponse},
    routing::{delete, get, post},
};
use dialect_coach_shared::config::{AppConfig, ElevenLabsTtsConfig, QdrantConfig, TtsVoices};
use persistence::UserPersistence;
use std::sync::Arc;
use tower_http::cors::{Any, CorsLayer};
use tower_http::trace::TraceLayer;
use tracing_subscriber::{layer::SubscriberExt, util::SubscriberInitExt};
use tts_service::eleven_labs_tts_provider::ElevenLabsTtsProvider;

pub fn init_logging() {
    tracing_subscriber::registry()
        .with(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()),
        )
        .with(tracing_subscriber::fmt::layer().with_writer(std::io::stderr))
        .init();
}

/// The application state and the TTS state its router serves, built from the configuration.
pub async fn build_state(config: &AppConfig) -> Result<(AppState, Option<tts_handler::TtsState>)> {
    let (qdrant, embeddings, agent, user_persistence) = init_services(config).await?;
    let (rate_limit_config, org_quota_checker, rate_limiter) =
        init_rate_limiter(&config.rate_limits);
    spawn_quota_checks(&org_quota_checker);
    let mut state = AppState {
        planning_generator: init_planning(&agent),
        translation_cache: Arc::new(SelectionCache::new(100)),
        auth_service: init_auth(user_persistence.clone()),
        admin_token: std::env::var("ADMIN_TOKEN").ok(),
        connections: Arc::default(),
        tts: None,
        voices: Arc::new(config.tts.voices.clone()),
        qdrant,
        agent,
        embeddings,
        user_persistence,
        rate_limiter,
        rate_limit_config,
        org_quota_checker,
    };
    state.tts = init_tts(&config.tts.eleven_labs, &state);
    let tts_state = state.tts.clone();
    Ok((state, tts_state))
}

type Services = (
    Option<Arc<qdrant_service::QdrantService>>,
    Arc<embedding_service::EmbeddingService>,
    Arc<agent_service::AgentService>,
    Arc<dyn UserPersistence>,
);

async fn init_services(config: &AppConfig) -> Result<Services> {
    let qdrant = init_qdrant(&config.qdrant).await?;
    let embeddings = init_embeddings()?;
    let agent = init_agent(&config.llm, qdrant.clone(), embeddings.clone())?;
    tracing::info!("Initializing user persistence...");
    let database_url = std::env::var("DATABASE_URL").ok();
    let user_persistence =
        init_persistence(database_url.as_deref(), &config.persistence.db_path).await?;
    Ok((qdrant, embeddings, agent, user_persistence))
}

/// Qdrant when the configuration enables it; then QDRANT_URL and QDRANT_API_KEY are required.
pub async fn init_qdrant(
    config: &QdrantConfig,
) -> Result<Option<Arc<qdrant_service::QdrantService>>> {
    if !config.enabled {
        tracing::info!("Qdrant disabled in the configuration: replies use no corpus examples");
        return Ok(None);
    }
    let url =
        std::env::var("QDRANT_URL").context("QDRANT_URL must be set when Qdrant is enabled")?;
    let api_key = std::env::var("QDRANT_API_KEY")
        .context("QDRANT_API_KEY must be set when Qdrant is enabled")?;
    let qdrant = qdrant_service::QdrantService::new(&url, &api_key)
        .await
        .context("Failed to initialize Qdrant service")?;
    qdrant.get_collection_info().await?;
    Ok(Some(Arc::new(qdrant)))
}

pub fn init_embeddings() -> Result<Arc<embedding_service::EmbeddingService>> {
    let embeddings = embedding_service::EmbeddingService::new()
        .context("Failed to initialize embedding service")?;
    Ok(Arc::new(embeddings))
}

pub fn init_agent(
    llm_config: &dialect_coach_shared::config::LlmConfig,
    qdrant: Option<Arc<qdrant_service::QdrantService>>,
    embeddings: Arc<embedding_service::EmbeddingService>,
) -> Result<Arc<agent_service::AgentService>> {
    let agent = agent_service::AgentService::from_config(llm_config, qdrant, embeddings)
        .context("Failed to initialize agent service")?;
    Ok(Arc::new(agent))
}

pub async fn init_persistence(
    database_url: Option<&str>,
    db_path: &str,
) -> Result<Arc<dyn UserPersistence>> {
    let user_persistence = persistence::create_persistence(database_url, db_path)
        .await
        .context("Failed to create persistence")?;
    user_persistence
        .initialize()
        .await
        .context("Failed to initialize user persistence")?;
    Ok(user_persistence)
}

pub fn init_auth(user_persistence: Arc<dyn UserPersistence>) -> Arc<dyn auth_service::AuthService> {
    Arc::new(auth_service::InviteCodeAuthService::new(user_persistence))
}

fn init_planning(
    agent: &agent_service::AgentService,
) -> Arc<agent_service::planning::PlanGenerator> {
    Arc::new(agent_service::planning::PlanGenerator::new(
        agent.planning_agent.clone(),
        agent.ocr_agent.clone(),
    ))
}

pub fn init_rate_limiter(
    rate_limits: &dialect_coach_shared::config::RateLimitsConfig,
) -> (
    Arc<rate_limiter::config::RateLimitConfig>,
    Arc<rate_limiter::org_quota::OrgQuotaChecker>,
    Arc<rate_limiter::service::RateLimiter>,
) {
    let config = Arc::new(rate_limiter::config::RateLimitConfig::from_yaml_config(
        rate_limits,
    ));
    let org_quota_checker = Arc::new(rate_limiter::org_quota::OrgQuotaChecker::new());
    let rate_limiter = Arc::new(rate_limiter::service::RateLimiter::new(
        org_quota_checker.clone(),
    ));
    (config, org_quota_checker, rate_limiter)
}

/// Checks the Anthropic and ElevenLabs organization quotas in the background.
fn spawn_quota_checks(org_quota_checker: &Arc<rate_limiter::org_quota::OrgQuotaChecker>) {
    let anthropic_admin_key = std::env::var("ANTHROPIC_ADMIN_API_KEY").ok();
    let elevenlabs_api_key = std::env::var("ELEVEN_LABS_API_KEY").ok();
    org_quota_checker
        .clone()
        .spawn_background_task(anthropic_admin_key, elevenlabs_api_key);
}

/// TTS state when ElevenLabs is enabled and its provider initializes.
pub fn init_tts(config: &ElevenLabsTtsConfig, state: &AppState) -> Option<tts_handler::TtsState> {
    let provider = eleven_labs_provider(config, state.voices.clone())?;
    Some(tts_handler::TtsState {
        service: Arc::new(tts_service::TtsService::new(Arc::new(provider))),
        user_persistence: state.user_persistence.clone(),
        rate_limiter: state.rate_limiter.clone(),
        rate_limit_config: state.rate_limit_config.clone(),
        connections: state.connections.clone(),
    })
}

fn eleven_labs_provider(
    config: &ElevenLabsTtsConfig,
    voices: Arc<TtsVoices>,
) -> Option<ElevenLabsTtsProvider> {
    if !config.enabled {
        tracing::info!("ElevenLabs disabled in the configuration: text-to-speech is off");
        return None;
    }
    ElevenLabsTtsProvider::from_config(config, voices)
        .inspect(|_| tracing::info!("TTS service is available"))
        .inspect_err(|e| {
            tracing::warn!(
                "TTS service initialization failed: {}. TTS endpoints will return errors.",
                e
            )
        })
        .ok()
}

pub fn build_router(state: AppState, tts_state: Option<tts_handler::TtsState>) -> Router {
    Router::new()
        .route("/health", get(health_check))
        .route("/ws", get(websocket::websocket_handler))
        .route("/admin", get(serve_admin_html))
        .route("/admin/api/status", get(admin::status::get_admin_status))
        .route("/admin/api/invites", post(admin_invites::create_invite))
        .route("/admin/api/invites", get(admin_invites::list_invites))
        .route(
            "/admin/api/invites/{code}",
            delete(admin_invites::delete_invite),
        )
        .nest("/api/tts", tts_router(tts_state))
        .layer(TraceLayer::new_for_http())
        .layer(
            CorsLayer::new()
                .allow_origin(Any)
                .allow_methods(Any)
                .allow_headers(Any),
        )
        .with_state(state)
}

/// The TTS routes, or routes that report the service unavailable when TTS is off.
fn tts_router(tts_state: Option<tts_handler::TtsState>) -> Router<AppState> {
    match tts_state {
        // Add TTS routes only if TTS service is available
        Some(tts_state) => Router::new()
            .route("/status", get(tts_handler::status_handler))
            .route("/cache", delete(tts_handler::clear_cache_handler))
            .with_state(tts_state),
        // Add fallback TTS endpoints that return service unavailable
        None => Router::new()
            .route("/status", get(tts_handler::tts_unavailable_handler))
            .route("/cache", delete(tts_handler::tts_unavailable_handler)),
    }
}

async fn health_check() -> impl IntoResponse {
    (StatusCode::OK, "OK")
}

async fn serve_admin_html() -> Result<Html<String>, StatusCode> {
    match std::fs::read_to_string("static/admin.html") {
        Ok(content) => Ok(Html(content)),
        Err(_) => Err(StatusCode::NOT_FOUND),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn disabled_qdrant_needs_no_connection_settings() {
        let qdrant = init_qdrant(&QdrantConfig { enabled: false }).await.unwrap();
        assert!(qdrant.is_none());
    }

    #[test]
    fn disabled_eleven_labs_gives_no_provider() {
        let config = ElevenLabsTtsConfig {
            enabled: false,
            url: "https://api.elevenlabs.io/v1/".into(),
            model: "eleven_multilingual_v2".into(),
        };
        assert!(eleven_labs_provider(&config, Arc::default()).is_none());
    }
}
