mod chunking;
mod embeddings;
mod llm;
mod loaders;
mod processor;
mod qdrant;
mod upload;

use anyhow::{Context, Result};
use clap::{Args, Parser, Subcommand};
use dialect_coach_shared::config::ProviderDriver;
use dialect_coach_shared::{Dialect, Language};
use std::fs;
use std::io::BufReader;
use std::num::NonZeroUsize;
use std::path::PathBuf;

#[derive(Parser)]
#[command(name = "corpus-processor")]
#[command(about = "Process dialect corpus data for RAG", long_about = None)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Args)]
struct ProcessArgs {
    /// Language to process
    #[arg(short, long)]
    language: String,

    /// Dialect to process
    #[arg(short, long)]
    dialect: String,

    /// Input corpus file or directory
    #[arg(short, long)]
    input: String,

    /// Output directory for <dialect-id>_enriched.jsonl (overwritten on each nonempty normal run)
    #[arg(short, long, default_value = "output")]
    output: String,

    /// Corpus processor YAML used to configure the corpus tagger (local.yaml beside it overrides it)
    #[arg(long, default_value = "config/config.yaml")]
    config: PathBuf,

    /// Override the endpoint for the selected corpus provider
    #[arg(long)]
    llm_base_url: Option<String>,

    /// Maximum chunk size in characters
    #[arg(long, default_value = "512")]
    chunk_size: usize,

    #[arg(long, default_value = "50")]
    overlap: usize,

    /// Stop after processing this many chunks (useful for testing)
    #[arg(long)]
    max_chunks: Option<usize>,

    /// Maximum simultaneous tagging requests (default: 1 for Ollama, 10 for hosted)
    #[arg(long)]
    concurrency: Option<NonZeroUsize>,

    /// Dry run: enrich/filter but do NOT embed/save
    #[arg(long)]
    dry_run: bool,
}

#[derive(Args)]
struct UpdateArgs {
    #[arg(short = 'f', long = "dialect-from")]
    dialect_from: String,
    #[arg(short = 't', long = "dialect-to")]
    dialect_to: String,
    #[arg(short = 'u', long = "url")]
    url: Option<String>,
    #[arg(short = 'k', long = "key")]
    api_key: Option<String>,
}

#[derive(Subcommand)]
enum Commands {
    /// Load corpus files and generate embeddings
    Process(ProcessArgs),

    Delete {
        #[arg(short, long)]
        dialect: String,
        #[arg(short, long)]
        url: Option<String>,
        #[arg(short = 'k', long)]
        api_key: Option<String>,
    },

    /// Upload processed documents to Qdrant
    Upload {
        /// Path to processed documents (JSONL file)
        #[arg(short, long)]
        input: String,

        /// Qdrant server URL (can also use QDRANT_URL env var)
        #[arg(short, long)]
        url: Option<String>,

        /// Qdrant API key (optional, can also use QDRANT_API_KEY env var)
        #[arg(short = 'k', long)]
        api_key: Option<String>,
    },

    /// List available dialects
    List,

    Update(UpdateArgs),

    /// Check status of Qdrant collection and loaded dialects
    Status {
        /// Qdrant server URL (can also use QDRANT_URL env var)
        #[arg(short, long)]
        url: Option<String>,

        /// Qdrant API key (optional, can also use QDRANT_API_KEY env var)
        #[arg(short = 'k', long)]
        api_key: Option<String>,
    },

    /// Reset (Delete & Recreate) the Qdrant collection. WARNING: Destructive!
    ResetCollection {
        /// Qdrant server URL (can also use QDRANT_URL env var)
        #[arg(short, long)]
        url: Option<String>,

        /// Qdrant API key (optional, can also use QDRANT_API_KEY env var)
        #[arg(short = 'k', long)]
        api_key: Option<String>,

        /// Skip confirmation prompt
        #[arg(long)]
        force: bool,
    },
}

fn get_qdrant_url(url: Option<String>) -> String {
    url.or_else(|| std::env::var("QDRANT_URL").ok().filter(|s| !s.is_empty()))
        .expect("Qdrant URL must be provided via --url flag or QDRANT_URL env var")
}

fn get_qdrant_key(api_key: Option<String>) -> Option<String> {
    api_key.or_else(|| std::env::var("QDRANT_API_KEY").ok())
}

async fn get_qdrant_service(
    url: Option<String>,
    api_key: Option<String>,
) -> Result<qdrant::QdrantService> {
    let qdrant_url = get_qdrant_url(url);
    println!("Connecting to: {}", qdrant_url);
    let qdrant_api_key = get_qdrant_key(api_key);
    if let Some(key) = qdrant_api_key {
        qdrant::QdrantService::new_with_api_key(&qdrant_url, &key).await
    } else {
        qdrant::QdrantService::new(&qdrant_url).await
    }
}

#[tokio::main]
async fn main() -> Result<()> {
    // Load .env file if it exists
    dotenvy::dotenv().ok();

    // Initialize tracing
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .init();

    run(Cli::parse().command).await
}

async fn run(command: Commands) -> Result<()> {
    match command {
        Commands::Process(args) => run_process(args).await,
        Commands::List => list_dialects(),
        Commands::Delete {
            dialect,
            url,
            api_key,
        } => run_delete(dialect, url, api_key).await,
        Commands::Upload {
            input,
            url,
            api_key,
        } => run_upload(input, url, api_key).await,
        Commands::Update(args) => run_update(args).await,
        Commands::Status { url, api_key } => run_status(url, api_key).await,
        Commands::ResetCollection {
            url,
            api_key,
            force,
        } => run_reset(url, api_key, force).await,
    }
}

fn print_process_header(args: &ProcessArgs) {
    println!("Processing corpus:");
    println!("  Language: {}", args.language);
    println!("  Dialect: {}", args.dialect);
    println!("  Input: {}", args.input);
    println!("  Output: {}", args.output);
    println!("  Chunk size: {}", args.chunk_size);
    println!("  Overlap: {}", args.overlap);
    if let Some(max) = args.max_chunks {
        println!("  Max chunks: {}", max);
    }
    println!();
}

fn default_concurrency(driver: ProviderDriver) -> NonZeroUsize {
    match driver {
        ProviderDriver::Ollama => NonZeroUsize::MIN,
        ProviderDriver::OpenAi | ProviderDriver::Anthropic => NonZeroUsize::new(10).unwrap(),
    }
}

async fn run_process(args: ProcessArgs) -> Result<()> {
    let dialect = parse_dialect(&args.language, &args.dialect)?;
    print_process_header(&args);

    let channel = llm::load_corpus_channel(&args.config, args.llm_base_url.as_deref())?;
    let concurrency = args
        .concurrency
        .unwrap_or_else(|| default_concurrency(channel.driver));

    let config = processor::ProcessorConfig {
        input_path: &args.input,
        output_path: &args.output,
        dialect,
        chunk_size: args.chunk_size,
        overlap: args.overlap,
        max_chunks: args.max_chunks,
        dry_run: args.dry_run,
        concurrency,
    };
    // Process the corpus
    processor::process_corpus(config, &channel).await?;

    println!("\n✓ Processing completed successfully");
    Ok(())
}

fn list_dialects() -> Result<()> {
    println!("Available languages and dialects:\n");

    for lang in Language::all() {
        println!("{} ({}):", lang.name(), language_id(lang));
        for dialect in Dialect::all_dialects_for_language(lang) {
            println!("  - {} ({})", dialect.name(), dialect.id());
        }
        println!();
    }
    Ok(())
}

async fn run_delete(dialect: String, url: Option<String>, api_key: Option<String>) -> Result<()> {
    println!("Deleting points from Qdrant:");
    println!("  Dialect: {}", dialect);
    let qdrant = get_qdrant_service(url, api_key).await?;
    qdrant.delete_points(&dialect).await
}

async fn run_upload(input: String, url: Option<String>, api_key: Option<String>) -> Result<()> {
    println!("Uploading documents to Qdrant (streaming):");
    println!("  Input: {}\n", input);

    let file =
        fs::File::open(&input).with_context(|| format!("Failed to open upload file {input}"))?;
    let qdrant = get_qdrant_service(url, api_key).await?;
    let uploaded = upload::upload_records(BufReader::new(file), &input, &qdrant).await?;
    println!("Upload complete: {uploaded} uploaded");
    Ok(())
}

async fn run_update(args: UpdateArgs) -> Result<()> {
    println!("Retrieving points to update");
    let qdrant = get_qdrant_service(args.url, args.api_key).await?;

    qdrant
        .update_points(&args.dialect_from, &args.dialect_to)
        .await
}

async fn run_status(url: Option<String>, api_key: Option<String>) -> Result<()> {
    println!("🔍 Checking Qdrant Status");
    println!("{}\n", "=".repeat(50));

    // Connect to Qdrant
    let qdrant = get_qdrant_service(url, api_key).await?;

    // Get detailed status
    qdrant.get_detailed_status().await
}

fn confirm_reset() -> Result<bool> {
    use std::io::Write;
    print!("⚠️  WARNING: This will DELETE existing collection 'dialect_documents_v2'. Type 'yes' to confirm: ");
    std::io::stdout().flush()?;
    let mut input = String::new();
    std::io::stdin().read_line(&mut input)?;
    Ok(input.trim() == "yes")
}

async fn run_reset(url: Option<String>, api_key: Option<String>, force: bool) -> Result<()> {
    let qdrant = get_qdrant_service(url, api_key).await?;

    if !force && !confirm_reset()? {
        println!("Aborted.");
        return Ok(());
    }

    qdrant.delete_collection().await?;
    println!("✅ Collection reset. It will be re-created with correct schema on next upload.");
    Ok(())
}

fn language_id(language: Language) -> String {
    let serde_json::Value::String(id) =
        serde_json::to_value(language).expect("Language serializes to its canonical ID")
    else {
        unreachable!("Language serializes as a string");
    };
    id
}

fn parse_language(requested_language: &str) -> Result<Language> {
    serde_json::from_value::<Language>(serde_json::Value::String(requested_language.into()))
        .map_err(|_| {
            let valid = Language::all()
                .into_iter()
                .map(language_id)
                .collect::<Vec<_>>()
                .join(", ");
            anyhow::anyhow!("Invalid language '{requested_language}'. Valid languages: {valid}")
        })
}

fn parse_dialect(requested_language: &str, dialect_id: &str) -> Result<Dialect> {
    let language = parse_language(requested_language)?;
    let dialect = Dialect::from_id(dialect_id);
    if let Some(dialect) = dialect.filter(|dialect| dialect.language() == language) {
        return Ok(dialect);
    }

    let valid = Dialect::all_dialects_for_language(language)
        .iter()
        .map(Dialect::id)
        .collect::<Vec<_>>()
        .join(", ");
    match dialect {
        Some(dialect) => anyhow::bail!(
            "Dialect '{dialect_id}' belongs to {}, not '{requested_language}'. Valid dialects for '{requested_language}': {valid}",
            language_id(dialect.language())
        ),
        None => anyhow::bail!(
            "Invalid dialect '{dialect_id}'. Valid dialects for '{requested_language}': {valid}"
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dialect_coach_shared::{Dialect, DialectDocument, Formality};
    use tempfile::tempdir;

    fn load_documents_from_jsonl(path: &str) -> Result<Vec<DialectDocument>> {
        let content =
            fs::read_to_string(path).context(format!("Failed to read JSONL file: {}", path))?;

        let mut documents = Vec::new();

        for (line_num, line) in content.lines().enumerate() {
            if line.trim().is_empty() {
                continue;
            }

            let doc: DialectDocument = serde_json::from_str(line)
                .context(format!("Failed to parse JSON at line {}", line_num + 1))?;

            documents.push(doc);
        }

        Ok(documents)
    }

    #[test]
    fn test_parse_dialect_valid() {
        for language in Language::all() {
            let language_id = language_id(language);
            for dialect in Dialect::all_dialects_for_language(language) {
                let cli = Cli::try_parse_from([
                    "corpus-processor",
                    "process",
                    "--language",
                    &language_id,
                    "--dialect",
                    dialect.id(),
                    "--input",
                    "example.txt",
                ])
                .unwrap();
                let Commands::Process(args) = cli.command else {
                    panic!("Expected process command");
                };
                assert_eq!(
                    parse_dialect(&args.language, &args.dialect).unwrap(),
                    dialect
                );
            }
        }
    }

    #[test]
    fn test_parse_dialect_invalid() {
        // Test invalid dialect IDs
        let result = parse_dialect("arabic", "nonexistent_dialect");
        assert!(result.is_err());
        let error = result.unwrap_err().to_string();
        assert!(error.contains("Invalid dialect"));
        assert!(error.contains("nonexistent_dialect"));
    }

    #[test]
    fn test_parse_dialect_case_sensitive() {
        // Dialect parsing should be case sensitive and exact
        let result = parse_dialect("arabic", "Arabic_Egyptian");
        assert!(result.is_err());

        let result = parse_dialect("arabic", "ARABIC_EGYPTIAN");
        assert!(result.is_err());
    }

    #[test]
    fn test_load_documents_from_jsonl_valid() {
        let temp_dir = tempdir().unwrap();
        let jsonl_path = temp_dir.path().join("test.jsonl");

        // Create test JSONL content
        let doc1 = DialectDocument::new(
            "Test content 1".to_string(),
            Dialect::ArabicEgyptian,
            Some(Formality::Formal),
        );
        let doc2 =
            DialectDocument::new("Test content 2".to_string(), Dialect::SpanishMexican, None);

        let json1 = serde_json::to_string(&doc1).unwrap();
        let json2 = serde_json::to_string(&doc2).unwrap();
        let content = format!("{}\n{}\n", json1, json2);

        fs::write(&jsonl_path, content).unwrap();

        // Test loading
        let docs = load_documents_from_jsonl(jsonl_path.to_str().unwrap()).unwrap();
        assert_eq!(docs.len(), 2);
        assert_eq!(docs[0].content, "Test content 1");
        assert_eq!(docs[0].dialect, Dialect::ArabicEgyptian);
        assert_eq!(docs[1].content, "Test content 2");
        assert_eq!(docs[1].dialect, Dialect::SpanishMexican);
    }

    #[test]
    fn test_load_documents_from_jsonl_with_empty_lines() {
        let temp_dir = tempdir().unwrap();
        let jsonl_path = temp_dir.path().join("test.jsonl");

        let doc = DialectDocument::new("Test content".to_string(), Dialect::ArabicEgyptian, None);
        let json = serde_json::to_string(&doc).unwrap();

        // Include empty lines and whitespace
        let content = format!("\n{}\n\n  \n{}\n\n", json, json);
        fs::write(&jsonl_path, content).unwrap();

        let docs = load_documents_from_jsonl(jsonl_path.to_str().unwrap()).unwrap();
        assert_eq!(docs.len(), 2); // Empty lines should be skipped
    }

    #[test]
    fn test_load_documents_from_jsonl_empty_file() {
        let temp_dir = tempdir().unwrap();
        let jsonl_path = temp_dir.path().join("empty.jsonl");

        fs::write(&jsonl_path, "").unwrap();

        let docs = load_documents_from_jsonl(jsonl_path.to_str().unwrap()).unwrap();
        assert!(docs.is_empty());
    }

    #[test]
    fn test_load_documents_from_jsonl_file_not_found() {
        let result = load_documents_from_jsonl("/nonexistent/path.jsonl");
        assert!(result.is_err());
        let error = result.unwrap_err().to_string();
        assert!(error.contains("Failed to read JSONL file"));
    }

    #[test]
    fn test_load_documents_from_jsonl_invalid_json() {
        let temp_dir = tempdir().unwrap();
        let jsonl_path = temp_dir.path().join("invalid.jsonl");

        let doc = DialectDocument::new("Valid content".to_string(), Dialect::ArabicEgyptian, None);
        let valid_json = serde_json::to_string(&doc).unwrap();

        // Mix valid and invalid JSON
        let content = format!("{}\n{{\"broken json\"\n{}", valid_json, valid_json);
        fs::write(&jsonl_path, content).unwrap();

        let result = load_documents_from_jsonl(jsonl_path.to_str().unwrap());
        assert!(result.is_err());
        let error = result.unwrap_err().to_string();
        assert!(error.contains("Failed to parse JSON at line 2"));
    }

    #[test]
    fn test_load_documents_from_jsonl_trailing_newline() {
        let temp_dir = tempdir().unwrap();
        let jsonl_path = temp_dir.path().join("test.jsonl");

        let doc = DialectDocument::new("Test content".to_string(), Dialect::ArabicEgyptian, None);
        let json = serde_json::to_string(&doc).unwrap();

        // Test with trailing newline
        fs::write(&jsonl_path, format!("{}\n", json)).unwrap();

        let docs = load_documents_from_jsonl(jsonl_path.to_str().unwrap()).unwrap();
        assert_eq!(docs.len(), 1);
        assert_eq!(docs[0].content, "Test content");
    }

    #[test]
    fn test_get_qdrant_url_cli_flag() {
        let result = get_qdrant_url(Some("http://localhost:6334".to_string()));
        assert_eq!(result, "http://localhost:6334");
    }

    #[test]
    fn test_get_qdrant_url_env_var() {
        std::env::set_var("QDRANT_URL", "http://env-qdrant:6334");
        let result = get_qdrant_url(None);
        assert_eq!(result, "http://env-qdrant:6334");
        std::env::remove_var("QDRANT_URL");
    }
}
