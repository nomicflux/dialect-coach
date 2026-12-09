use anyhow::Result;
use dialect_coach_backend::{
    agent_service::AgentService, embedding_service::EmbeddingService,
    qdrant_service::QdrantService, rag_config::RAGConfig, test_utils::TestStats,
    test_utils::run_self_chat_test,
};
use dialect_coach_shared::config::{CONFIG_PATH, TtsVoices, load_config};
use dialect_coach_shared::{Dialect, Formality, dialect_features};
use std::sync::Arc;

#[tokio::main]
async fn main() -> Result<()> {
    dotenvy::dotenv().ok();

    tracing_subscriber::fmt()
        .with_max_level(tracing::Level::INFO)
        .init();

    println!("Initializing services...");
    let config = load_config(CONFIG_PATH).expect("Failed to load config/config.yaml");
    let url = std::env::var("QDRANT_URL")?;
    let api_key = std::env::var("QDRANT_API_KEY")?;
    let qdrant = Arc::new(QdrantService::new(&url, &api_key).await?);
    let embeddings = Arc::new(EmbeddingService::new()?);
    let agent = AgentService::from_config(&config.llm, Some(qdrant.clone()), embeddings.clone())?;

    println!("Starting RAG configuration tests...\n");
    let results = run_tests(&agent, &qdrant, &embeddings, &config.tts.voices).await?;
    print_summary(&results);

    Ok(())
}

/// Every test configuration on every test dialect, in order.
async fn run_tests(
    agent: &AgentService,
    qdrant: &QdrantService,
    embeddings: &EmbeddingService,
    voices: &TtsVoices,
) -> Result<Vec<TestStats>> {
    let mut results = Vec::new();
    for config in get_test_configs() {
        for (dialect, formality, seed) in get_test_dialects() {
            print_test_header(&config, &dialect);
            let features = dialect_features(dialect, voices);
            let stats =
                run_self_chat_test(agent, qdrant, embeddings, config, features, formality, seed)
                    .await?;
            print_test_result(&stats);
            results.push(stats);
        }
    }
    Ok(results)
}

fn get_test_configs() -> Vec<RAGConfig> {
    // Testing with content_with_formality (old conversation) and content_without_formality (old random)
    // Other vector types set to 0 for minimal testing until multi-vector retrieval is implemented
    vec![
        RAGConfig::new(0, 0, 0, 0, 0, 0),
        RAGConfig::new(5, 0, 0, 0, 0, 0),
        RAGConfig::new(25, 0, 0, 0, 0, 0),
        RAGConfig::new(0, 5, 0, 0, 0, 0),
        RAGConfig::new(0, 25, 0, 0, 0, 0),
        RAGConfig::new(5, 5, 0, 0, 0, 0),
        RAGConfig::new(5, 25, 0, 0, 0, 0),
        RAGConfig::new(25, 5, 0, 0, 0, 0),
        RAGConfig::new(25, 25, 0, 0, 0, 0),
    ]
}

fn get_test_dialects() -> Vec<(Dialect, Formality, &'static str)> {
    vec![
        (
            Dialect::SpanishArgentinian,
            Formality::Informal,
            "¿Che, qué hacés?",
        ),
        (
            Dialect::SpanishCuban,
            Formality::Informal,
            "¿Qué bola asere?",
        ),
        (Dialect::ArabicLevantine, Formality::Informal, "كيفك؟"),
        (Dialect::ArabicGulf, Formality::Informal, "شلونك؟"),
        (
            Dialect::FrenchQuebecois,
            Formality::Informal,
            "Comment ça va?",
        ),
    ]
}

fn print_test_header(config: &RAGConfig, dialect: &Dialect) {
    println!(
        "[TEST] Testing: {}/{} content_with/without_formality on {}",
        config.content_with_formality_limit,
        config.content_without_formality_limit,
        dialect.name()
    );
}

fn print_test_result(stats: &TestStats) {
    println!(
        "[TEST] Cosine MSE - Mean: {:.6}, Median: {:.6}, Variance: {:.8}",
        stats.cosine_mse_mean, stats.cosine_mse_median, stats.cosine_mse_variance
    );
    println!(
        "[TEST] L2 MSE - Mean: {:.6}, Median: {:.6}, Variance: {:.8}",
        stats.l2_mse_mean, stats.l2_mse_median, stats.l2_mse_variance
    );
}

fn print_summary(results: &[TestStats]) {
    println!("\n[TEST][SUMMARY] === SUMMARY ===\n");
    println!("[TEST][SUMMARY] Configurations by cosine MSE (lower is better):\n");

    let mut sorted = results.to_vec();
    sorted.sort_by(|a, b| a.cosine_mse_mean.partial_cmp(&b.cosine_mse_mean).unwrap());

    for (i, stats) in sorted.iter().enumerate() {
        println!(
            "[TEST][SUMMARY] {}. {}/{} on {} - Cosine: {:.6}, L2: {:.6}",
            i + 1,
            stats.config.content_with_formality_limit,
            stats.config.content_without_formality_limit,
            stats.dialect,
            stats.cosine_mse_mean,
            stats.l2_mse_mean
        );
    }
}
