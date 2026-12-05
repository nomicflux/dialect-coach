mod chunking;
mod embeddings;
mod llm;
mod loaders;
mod processor;
mod qdrant;
mod upload;

use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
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

#[derive(Subcommand)]
enum Commands {
    /// Load corpus files and generate embeddings
    Process {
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

        /// Application YAML used to configure the corpus tagger
        #[arg(long, default_value = "config.yaml")]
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
    },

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

    Update {
        #[arg(short = 'f', long = "dialect-from")]
        dialect_from: String,
        #[arg(short = 't', long = "dialect-to")]
        dialect_to: String,
        #[arg(short = 'u', long = "url")]
        url: Option<String>,
        #[arg(short = 'k', long = "key")]
        api_key: Option<String>,
    },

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

    let cli = Cli::parse();

    match cli.command {
        Commands::Process {
            language,
            dialect,
            input,
            output,
            config,
            llm_base_url,
            chunk_size,
            overlap,
            max_chunks,
            concurrency,
            dry_run,
        } => {
            let parsed_dialect = parse_dialect(&language, &dialect)?;

            println!("Processing corpus:");
            println!("  Language: {}", language);
            println!("  Dialect: {}", dialect);
            println!("  Input: {}", input);
            println!("  Output: {}", output);
            println!("  Chunk size: {}", chunk_size);
            println!("  Overlap: {}", overlap);
            if let Some(max) = max_chunks {
                println!("  Max chunks: {}", max);
            }
            println!();

            let channel = llm::load_corpus_channel(&config, llm_base_url.as_deref())?;
            let concurrency = concurrency.unwrap_or_else(|| match channel.driver {
                ProviderDriver::Ollama => NonZeroUsize::MIN,
                ProviderDriver::OpenAi | ProviderDriver::Anthropic => {
                    NonZeroUsize::new(10).unwrap()
                }
            });

            // Process the corpus
            processor::process_corpus(
                processor::ProcessorConfig {
                    input_path: &input,
                    output_path: &output,
                    dialect: parsed_dialect,
                    chunk_size,
                    overlap,
                    max_chunks,
                    dry_run,
                    concurrency,
                },
                &channel,
            )
            .await?;

            println!("\n✓ Processing completed successfully");
        }
        Commands::List => {
            println!("Available languages and dialects:\n");

            for lang in Language::all() {
                println!("{} ({}):", lang.name(), language_id(lang));
                for dialect in Dialect::all_dialects_for_language(lang) {
                    println!("  - {} ({})", dialect.name(), dialect.id());
                }
                println!();
            }
        }
        Commands::Delete {
            dialect,
            url,
            api_key,
        } => {
            println!("Deleting points from Qdrant:");
            println!("  Dialect: {}", dialect);
            let qdrant = get_qdrant_service(url, api_key).await?;
            qdrant.delete_points(&dialect).await?;
        }
        Commands::Upload {
            input,
            url,
            api_key,
        } => {
            println!("Uploading documents to Qdrant (streaming):");
            println!("  Input: {}\n", input);

            let file = fs::File::open(&input)
                .with_context(|| format!("Failed to open upload file {input}"))?;
            let qdrant = get_qdrant_service(url, api_key).await?;
            let uploaded = upload::upload_records(BufReader::new(file), &input, &qdrant).await?;
            println!("Upload complete: {uploaded} uploaded");
        }
        Commands::Update {
            url,
            api_key,
            dialect_from,
            dialect_to,
        } => {
            println!("Retrieving points to update");
            let qdrant = get_qdrant_service(url, api_key).await?;

            qdrant.update_points(&dialect_from, &dialect_to).await?;
        }
        Commands::Status { url, api_key } => {
            println!("🔍 Checking Qdrant Status");
            println!("{}\n", "=".repeat(50));

            // Connect to Qdrant
            let qdrant = get_qdrant_service(url, api_key).await?;

            // Get detailed status
            qdrant.get_detailed_status().await?;
        }
        Commands::ResetCollection {
            url,
            api_key,
            force,
        } => {
            let qdrant = get_qdrant_service(url, api_key).await?;

            if !force {
                use std::io::Write;
                print!("⚠️  WARNING: This will DELETE existing collection 'dialect_documents_v2'. Type 'yes' to confirm: ");
                std::io::stdout().flush()?;
                let mut input = String::new();
                std::io::stdin().read_line(&mut input)?;
                if input.trim() != "yes" {
                    println!("Aborted.");
                    return Ok(());
                }
            }

            qdrant.delete_collection().await?;
            println!(
                "✅ Collection reset. It will be re-created with correct schema on next upload."
            );
        }
    }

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

fn parse_dialect(requested_language: &str, dialect_id: &str) -> Result<Dialect> {
    let language =
        serde_json::from_value::<Language>(serde_json::Value::String(requested_language.into()))
            .map_err(|_| {
                let valid = Language::all()
                    .into_iter()
                    .map(language_id)
                    .collect::<Vec<_>>()
                    .join(", ");
                anyhow::anyhow!("Invalid language '{requested_language}'. Valid languages: {valid}")
            })?;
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
                let Commands::Process {
                    language,
                    dialect: dialect_id,
                    ..
                } = cli.command
                else {
                    panic!("Expected process command");
                };
                assert_eq!(parse_dialect(&language, &dialect_id).unwrap(), dialect);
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
