use anyhow::{Context, Result};
use dialect_coach_shared::config::{LlmConfig, ProviderDriver, ResolvedChannel};
use dialect_coach_shared::Dialect;
use rig::client::completion::CompletionClient;
use rig::client::Nothing;
use rig::completion::CompletionModel;
use rig::extractor::{Extractor, ExtractorBuilder};
use rig::http_client::ReqwestClient;
use rig::providers::{anthropic, ollama, openai};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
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
    Ollama(Box<Extractor<ollama::CompletionModel, EnrichedData>>),
}

fn corpus_extractor<M: CompletionModel>(
    model: M,
    max_tokens: u64,
    additional_params: Option<Value>,
) -> Box<Extractor<M, EnrichedData>> {
    let builder = ExtractorBuilder::new(model).max_tokens(max_tokens);
    let builder = match additional_params {
        Some(params) => builder.additional_params(params),
        None => builder,
    };
    Box::new(builder.build())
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
                let (reasoning_budget, params) = match &channel.reasoning {
                    Some(reasoning) => (
                        u64::from(reasoning.budget),
                        Some(json!({"reasoning": {"effort": reasoning.effort}})),
                    ),
                    None => (0, None),
                };
                Tagger::OpenAi(corpus_extractor(
                    client.completion_model(&channel.model),
                    ENRICHMENT_OUTPUT_TOKENS + reasoning_budget,
                    params,
                ))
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
                Tagger::Anthropic(corpus_extractor(
                    client.completion_model(&channel.model),
                    ENRICHMENT_OUTPUT_TOKENS,
                    None,
                ))
            }
            ProviderDriver::Ollama => {
                let api_key = api_key.map_or_else(|| Nothing.into(), ollama::OllamaApiKey::from);
                let client = ollama::Client::builder()
                    .api_key(api_key)
                    .base_url(&channel.base_url)
                    .http_client(http_client)
                    .build()?;
                let mut params = json!({"temperature": 0.0});
                if let Some(think) = channel.think {
                    params["think"] = json!(think);
                }
                if let Some(use_mmap) = channel.use_mmap {
                    params["use_mmap"] = json!(use_mmap);
                }
                Tagger::Ollama(corpus_extractor(
                    client.completion_model(&channel.model),
                    ENRICHMENT_OUTPUT_TOKENS,
                    Some(params),
                ))
            }
        };

        Ok(Self {
            tagger,
            model_name: channel.model.clone(),
        })
    }

    async fn extract(&self, prompt: &str) -> Result<EnrichedData> {
        let result = match &self.tagger {
            Tagger::OpenAi(extractor) => extractor.extract(prompt).await,
            Tagger::Anthropic(extractor) => extractor.extract(prompt).await,
            Tagger::Ollama(extractor) => extractor.extract(prompt).await,
        };
        Ok(result?)
    }

    pub async fn enrich_chunk(
        &self,
        text_chunk: &str,
        dialect: Dialect,
    ) -> Result<Option<EnrichedData>> {
        let language_name = dialect.language().name();
        let dialect_name = dialect.name();
        let dialect_id = dialect.id();

        let t_start = std::time::Instant::now();
        println!("  >> [LLM] Preparing request...");

        let prompt = format!(
            r#"Role: You are an expert linguist specializing in {language_name}. The target dialect is {dialect_name} ({dialect_id}).
Task: Analyze the provided text chunk for a RAG retrieval system.

1. Context Triggers: Generate 3 distinct conversational turns in {dialect_name} that would ELICIT this text as a response.
   - STRICTLY use {dialect_name} (with selected Code Switching if common in {dialect_name}).
   - Focus on the conversational flow: What did the OTHER person say immediately before this?

2. Keywords: Extract ALL substantive vocabulary terms in their dictionary form (lemma).
   - Exclude: Articles, particles, conjunctions, prepositions, common adjectives/adverbs (e.g., "very", "too").
   - Include: Nouns (dictionary form), Verbs (dictionary form), uncommon adjectives/adverbs.
   - Include slang terms if present.
   - For context triggers and keywords, preserve the source writing system and script variant.
     Keep Simplified or Traditional Chinese as used in the input, and preserve Persian script or
     Tajik Cyrillic as used in the input. Do not transliterate or translate these fields.

3. Filtration (CRITICAL):
   - Check both the target language ({language_name}) and dialect ({dialect_name}). Use vocabulary,
     grammar, and usage to distinguish dialects of the same language.
   - Mark `is_target_dialect` as false if the text is in a different language or dialect.
     Allow natural code-switching when the target dialect is present. All-English text is valid
     when the target is an English dialect and the usage fits that dialect.
   - If the text contains URIs or Banned Subjects (Hate speech/Explicit), mark `is_safe` as false.
   - NOTE: Use the structured output fields `is_safe` and `is_target_dialect`.

4. Metadata:
   - Classify Formality, Intent, Emotion, Topics.

Input Text: "{text_chunk}"
"#,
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
