use anyhow::{Context, Result};
use dialect_coach_shared::config::{LlmConfig, ProviderDriver, ResolvedChannel};
use dialect_coach_shared::Dialect;
use rig::client::completion::CompletionClient;
use rig::client::Nothing;
use rig::completion::message::AssistantContent;
use rig::completion::{CompletionModel, CompletionRequest, Message};
use rig::extractor::{Extractor, ExtractorBuilder};
use rig::http_client::ReqwestClient;
use rig::one_or_many::OneOrMany;
use rig::providers::{anthropic, ollama, openai};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::path::Path;

const ENRICHMENT_OUTPUT_TOKENS: u64 = 4096;

#[derive(Deserialize)]
struct CorpusConfigFile {
    llm: LlmConfig,
}

pub fn load_corpus_channel(path: &Path, base_url: Option<&str>) -> Result<ResolvedChannel> {
    let contents = std::fs::read_to_string(path)
        .with_context(|| format!("Cannot read LLM configuration at {}", path.display()))?;
    let config: CorpusConfigFile = serde_yaml::from_str(&contents)
        .with_context(|| format!("Invalid LLM configuration at {}", path.display()))?;
    let channel = config.llm.resolve_channel("corpus")?;
    match base_url {
        Some(base_url) => channel
            .with_base_url(base_url)
            .context("Invalid --llm-base-url override"),
        None => Ok(channel),
    }
}

#[derive(JsonSchema, Deserialize, Serialize, Debug, Clone)]
pub enum Intent {
    Inquiry,
    Statement,
    Greeting,
    Command,
    Expression,
}

#[derive(JsonSchema, Deserialize, Serialize, Debug, Clone)]
pub enum Emotion {
    Neutral,
    Happy,
    Sad,
    Angry,
    Excited,
    Confused,
}

#[derive(JsonSchema, Deserialize, Serialize, Debug, Clone)]
pub enum Formality {
    Formal,
    ProfessionalCasual,
    Informal,
    Slang,
}

#[derive(JsonSchema, Deserialize, Serialize, Debug, Clone)]
pub struct EnrichedData {
    pub formality: Option<Formality>,
    pub intent: Option<Intent>,
    pub emotion: Option<Emotion>,
    pub topics: Vec<String>,
    pub context_triggers: Vec<String>,
    pub keywords: Vec<String>,
    pub is_safe: bool,
    pub is_target_dialect: bool,
}

enum Tagger {
    OpenAi(Box<Extractor<openai::responses_api::ResponsesCompletionModel, EnrichedData>>),
    Anthropic(Box<Extractor<anthropic::completion::CompletionModel, EnrichedData>>),
    Ollama {
        model: ollama::CompletionModel,
        think: Option<bool>,
        use_mmap: Option<bool>,
    },
}

pub struct LlmClient {
    tagger: Tagger,
    model_name: String,
}

impl LlmClient {
    pub fn new(
        channel: &ResolvedChannel,
        read_env: impl Fn(&str) -> Option<String>,
    ) -> Result<Self> {
        let api_key = channel.api_key(read_env)?;
        let http_client = match channel.request_timeout {
            Some(timeout) => ReqwestClient::builder().timeout(timeout).build()?,
            None => ReqwestClient::default(),
        };

        let tagger = match channel.driver {
            ProviderDriver::OpenAi => {
                let client = openai::Client::builder()
                    .api_key(api_key.as_deref().context("OpenAI API key is required")?)
                    .base_url(&channel.base_url)
                    .http_client(http_client)
                    .build()?;
                let builder = ExtractorBuilder::new(client.completion_model(&channel.model));
                let builder = match &channel.reasoning {
                    Some(reasoning) => builder
                        .max_tokens(ENRICHMENT_OUTPUT_TOKENS + u64::from(reasoning.budget))
                        .additional_params(json!({"reasoning": {"effort": reasoning.effort}})),
                    None => builder.max_tokens(ENRICHMENT_OUTPUT_TOKENS),
                };
                Tagger::OpenAi(Box::new(builder.build()))
            }
            ProviderDriver::Anthropic => {
                let client = anthropic::Client::builder()
                    .api_key(
                        api_key
                            .as_deref()
                            .context("Anthropic API key is required")?,
                    )
                    .base_url(&channel.base_url)
                    .http_client(http_client)
                    .build()?;
                let extractor = ExtractorBuilder::new(client.completion_model(&channel.model))
                    .max_tokens(ENRICHMENT_OUTPUT_TOKENS)
                    .build();
                Tagger::Anthropic(Box::new(extractor))
            }
            ProviderDriver::Ollama => {
                let api_key = api_key.map_or_else(|| Nothing.into(), ollama::OllamaApiKey::from);
                let client = ollama::Client::builder()
                    .api_key(api_key)
                    .base_url(&channel.base_url)
                    .http_client(http_client)
                    .build()?;
                Tagger::Ollama {
                    model: client.completion_model(&channel.model),
                    think: channel.think,
                    use_mmap: channel.use_mmap,
                }
            }
        };

        Ok(Self {
            tagger,
            model_name: channel.model.clone(),
        })
    }

    async fn extract(&self, prompt: &str) -> Result<EnrichedData> {
        match &self.tagger {
            Tagger::OpenAi(extractor) => Ok(extractor.extract(prompt).await?),
            Tagger::Anthropic(extractor) => Ok(extractor.extract(prompt).await?),
            Tagger::Ollama {
                model,
                think,
                use_mmap,
            } => {
                let mut additional_params = serde_json::Map::new();
                if let Some(think) = think {
                    additional_params.insert("think".into(), json!(think));
                }
                if let Some(use_mmap) = use_mmap {
                    additional_params.insert("use_mmap".into(), json!(use_mmap));
                }
                let request = CompletionRequest {
                    preamble: None,
                    chat_history: OneOrMany::one(Message::user(prompt)),
                    documents: vec![],
                    tools: vec![],
                    temperature: Some(0.0),
                    max_tokens: Some(ENRICHMENT_OUTPUT_TOKENS),
                    tool_choice: None,
                    additional_params: (!additional_params.is_empty())
                        .then_some(additional_params.into()),
                    model: None,
                    output_schema: Some(schemars::schema_for!(EnrichedData)),
                    record_telemetry_content: false,
                };
                let response = model.completion(request).await?;
                let mut text = String::new();
                for part in response.choice.iter() {
                    if let AssistantContent::Text(part) = part {
                        text.push_str(&part.text);
                    }
                }
                serde_json::from_str(&text).context("Invalid corpus enrichment JSON from Ollama")
            }
        }
    }

    pub async fn enrich_chunk(
        &self,
        text_chunk: &str,
        dialect: Dialect,
    ) -> Result<Option<EnrichedData>> {
        let dialect_name = dialect.name();
        let dialect_id = dialect.id();

        let t_start = std::time::Instant::now();
        println!("  >> [LLM] Preparing request...");

        let prompt = format!(
            r#"Role: You are an expert linguist specializing in {dialect_name} ({dialect_id}).
Task: Analyze the provided text chunk for a RAG retrieval system.

1. Context Triggers: Generate 3 distinct conversational turns in {dialect_name} that would ELICIT this text as a response.
   - STRICTLY use {dialect_name} (with selected Code Switching if common in {dialect_name}).
   - DO NOT use English. The Context MUST be in {dialect_name}.
   - Focus on the conversational flow: What did the OTHER person say immediately before this?

2. Keywords: Extract ALL substantive vocabulary terms in their dictionary form (lemma).
   - Exclude: Articles, particles, conjunctions, prepositions, common adjectives/adverbs (e.g., "very", "too").
   - Include: Nouns (dictionary form), Verbs (dictionary form), uncommon adjectives/adverbs.
   - Include slang terms if present.

3. Filtration (CRITICAL):
   - If the text is ALL-ENGLISH (no target dialect present) and NO Code-switching, mark `is_target_dialect` as false.
   - If the text contains URIs or Banned Subjects (Hate speech/Explicit), mark `is_safe` as false.
   - NOTE: Use the structured output fields `is_safe` and `is_target_dialect`.

4. Metadata:
   - Classify Formality, Intent, Emotion, Topics.

Input Text: "{text_chunk}"
"#,
            dialect_name = dialect_name,
            dialect_id = dialect_id,
        );
        println!(
            "  >> [LLM] Prompt prepared in {:.2}ms",
            t_start.elapsed().as_millis()
        );

        println!(
            "  >> [LLM] Sending request to '{}' (Prompt len: {} chars)...",
            self.model_name,
            prompt.len()
        );
        let t_exec = std::time::Instant::now();

        let mut result = match self.extract(&prompt).await {
            Ok(data) => {
                println!(
                    "  >> [LLM] Network/Gen Success in {:.2}s. (Safe: {}, Target: {})",
                    t_exec.elapsed().as_secs_f64(),
                    data.is_safe,
                    data.is_target_dialect
                );
                data
            }
            Err(e) => {
                println!(
                    "  >> [LLM] Network/Gen FAILED in {:.2}s: {}",
                    t_exec.elapsed().as_secs_f64(),
                    e
                );
                return Err(e);
            }
        };

        // Sort keywords alphabetically for deterministic lookups (Unicode order)
        result.keywords.sort();
        // Lowercase topics for consistency
        result.topics = result
            .topics
            .into_iter()
            .map(|t| t.to_lowercase())
            .collect();

        // Filtration Logic
        if !result.is_safe || !result.is_target_dialect {
            return Ok(None);
        }

        Ok(Some(result))
    }
}
