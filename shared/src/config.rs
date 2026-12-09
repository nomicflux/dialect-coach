use crate::models::{Dialect, Gender};
use anyhow::{Context, Result, anyhow, ensure};
use serde::{Deserialize, Serialize};
use serde_yaml::Value;
use std::collections::{BTreeMap, HashMap};
use std::num::NonZeroU32;
use std::path::Path;
use std::time::Duration;

/// The committed configuration, relative to the repository root and the backend's working directory.
pub const CONFIG_PATH: &str = "config/config.yaml";

/// The uncommitted file, next to the configuration, whose values replace the configuration's.
const LOCAL_OVERRIDES: &str = "local.yaml";

#[derive(Deserialize, Clone, Debug)]
pub struct AppConfig {
    pub server: ServerConfig,
    pub persistence: PersistenceConfig,
    pub qdrant: QdrantConfig,
    pub llm: LlmConfig,
    pub tts: TtsConfig,
    pub rate_limits: RateLimitsConfig,
}

#[derive(Deserialize, Clone, Debug)]
pub struct QdrantConfig {
    /// When false, replies use no corpus examples and no Qdrant is needed.
    pub enabled: bool,
}

#[derive(Deserialize, Clone, Debug)]
pub struct ServerConfig {
    pub bind_address: String,
    pub backend_url: String,
}

#[derive(Deserialize, Clone, Debug)]
pub struct PersistenceConfig {
    pub db_path: String,
}

#[derive(Deserialize, Clone, Debug)]
#[serde(try_from = "LlmConfigFile")]
pub struct LlmConfig {
    default_provider: Option<String>,
    providers: BTreeMap<String, ProviderConfig>,
    channels: BTreeMap<String, ChannelConfig>,
}

#[derive(Deserialize)]
struct LlmConfigFile {
    default_provider: Option<String>,
    providers: Option<BTreeMap<String, ProviderConfig>>,
    anthropic: Option<LegacyAnthropicConfig>,
    openai: Option<LegacyOpenAiConfig>,
    #[serde(default)]
    channels: BTreeMap<String, ChannelConfig>,
}

#[derive(Deserialize)]
struct LegacyAnthropicConfig {
    model: String,
}

#[derive(Deserialize)]
struct LegacyOpenAiConfig {
    model: String,
    reasoning_budget: u32,
}

#[derive(Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ProviderDriver {
    Anthropic,
    #[serde(rename = "openai")]
    OpenAi,
    Ollama,
}

impl ProviderDriver {
    fn default_base_url(self) -> &'static str {
        match self {
            Self::Anthropic => "https://api.anthropic.com",
            Self::OpenAi => "https://api.openai.com/v1",
            Self::Ollama => "http://localhost:11434",
        }
    }

    fn cloud_key_env(self) -> Option<&'static str> {
        match self {
            Self::Anthropic => Some("ANTHROPIC_API_KEY"),
            Self::OpenAi => Some("OPENAI_API_KEY"),
            Self::Ollama => None,
        }
    }
}

#[derive(Deserialize, Clone, Debug)]
struct ProviderConfig {
    driver: ProviderDriver,
    model: String,
    base_url: Option<String>,
    api_key_env: Option<String>,
    reasoning_budget: Option<u32>,
    reasoning_effort: Option<String>,
    think: Option<bool>,
}

#[derive(Deserialize, Clone, Debug)]
struct ChannelConfig {
    provider: Option<String>,
    model: Option<String>,
    reasoning_budget: Option<u32>,
    reasoning_effort: Option<String>,
    request_timeout_seconds: Option<NonZeroU32>,
    use_mmap: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReasoningConfig {
    pub budget: u32,
    pub effort: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResolvedChannel {
    pub provider: String,
    pub driver: ProviderDriver,
    pub base_url: String,
    pub model: String,
    pub reasoning: Option<ReasoningConfig>,
    pub think: Option<bool>,
    pub request_timeout: Option<Duration>,
    pub use_mmap: Option<bool>,
    channel: String,
    channel_key_env: Option<String>,
    provider_key_env: Option<String>,
}

impl ResolvedChannel {
    pub fn with_base_url(mut self, base_url: &str) -> Result<Self> {
        validate_base_url(base_url, &self.channel)?;
        self.base_url = base_url.into();
        Ok(self)
    }

    pub fn api_key(&self, read_env: impl Fn(&str) -> Option<String>) -> Result<Option<String>> {
        let read_key = |name| read_env(name).filter(|key| !key.trim().is_empty());
        let key = self.channel_key_env.as_deref().and_then(read_key);
        if let (None, Some(name)) = (&key, self.provider_key_env.as_deref()) {
            return read_key(name).map(Some).ok_or_else(|| {
                anyhow!("Missing API key for {} channel (set {name})", self.channel)
            });
        }
        Ok(key)
    }
}

fn validate_base_url(base_url: &str, channel: &str) -> Result<()> {
    let valid = url::Url::parse(base_url).is_ok_and(|url| {
        matches!(url.scheme(), "http" | "https")
            && url.host().is_some()
            && url.username().is_empty()
            && url.password().is_none()
            && url.query().is_none()
            && url.fragment().is_none()
    });
    ensure!(valid, "Invalid base_url for {channel} channel");
    Ok(())
}

impl TryFrom<LlmConfigFile> for LlmConfig {
    type Error = anyhow::Error;

    fn try_from(file: LlmConfigFile) -> Result<Self> {
        let mut channels = file.channels;
        let providers = match file.providers {
            Some(providers) => {
                ensure!(
                    file.anthropic.is_none() && file.openai.is_none(),
                    "llm.providers cannot be combined with legacy llm.anthropic or llm.openai"
                );
                providers
            }
            None => {
                let anthropic = file
                    .anthropic
                    .ok_or_else(|| anyhow!("Missing llm.anthropic"))?;
                let openai = file.openai.ok_or_else(|| anyhow!("Missing llm.openai"))?;
                add_legacy_keywords_channel(&mut channels);
                legacy_providers(anthropic, openai)
            }
        };
        Ok(Self {
            default_provider: file.default_provider,
            providers,
            channels,
        })
    }
}

/// Legacy files predate the keywords channel, which ran on OpenAI's gpt-5-nano.
fn add_legacy_keywords_channel(channels: &mut BTreeMap<String, ChannelConfig>) {
    channels
        .entry("keywords".into())
        .or_insert_with(|| ChannelConfig {
            provider: Some("openai".into()),
            model: Some("gpt-5-nano".into()),
            reasoning_budget: None,
            reasoning_effort: Some("minimal".into()),
            request_timeout_seconds: None,
            use_mmap: None,
        });
}

fn legacy_providers(
    anthropic: LegacyAnthropicConfig,
    openai: LegacyOpenAiConfig,
) -> BTreeMap<String, ProviderConfig> {
    let budget = Some(openai.reasoning_budget);
    BTreeMap::from([
        (
            "anthropic".into(),
            hosted_provider(ProviderDriver::Anthropic, anthropic.model, None),
        ),
        (
            "openai".into(),
            hosted_provider(ProviderDriver::OpenAi, openai.model, budget),
        ),
    ])
}

fn hosted_provider(
    driver: ProviderDriver,
    model: String,
    reasoning_budget: Option<u32>,
) -> ProviderConfig {
    ProviderConfig {
        driver,
        model,
        base_url: None,
        api_key_env: None,
        reasoning_budget,
        reasoning_effort: None,
        think: None,
    }
}

/// A channel's own settings, then those of the channel it inherits from.
type ChannelOverrides<'a> = [Option<&'a ChannelConfig>; 2];

impl LlmConfig {
    pub fn resolve_channel(&self, name: &str) -> Result<ResolvedChannel> {
        let (inherited_channel, overrides) = self.channel_overrides(name);
        let provider_name = self.provider_name(name, &overrides)?;
        let provider = self.provider(name, provider_name)?;
        let model = channel_model(name, &overrides, provider)?;
        let base_url = provider_base_url(name, provider)?;
        let use_mmap = overrides[0].and_then(|channel| channel.use_mmap);
        validate_provider_options(name, provider, use_mmap)?;
        Ok(ResolvedChannel {
            provider: provider_name.into(),
            driver: provider.driver,
            base_url: base_url.into(),
            model: model.into(),
            reasoning: reasoning(name, &overrides, provider)?,
            think: provider.think,
            request_timeout: request_timeout(overrides[0]),
            use_mmap,
            channel: name.into(),
            channel_key_env: channel_key_env(provider.driver, inherited_channel),
            provider_key_env: provider_key_env(name, provider)?,
        })
    }

    /// OCR without a provider of its own inherits the planning channel.
    fn channel_overrides<'a>(&'a self, name: &'a str) -> (&'a str, ChannelOverrides<'a>) {
        let channel = self.channels.get(name);
        let selected = channel.and_then(|channel| channel.provider.as_deref());
        let inherited_channel = if name == "ocr" && selected.is_none() {
            "planning"
        } else {
            name
        };
        let inherited = if inherited_channel == name {
            None
        } else {
            self.channels.get(inherited_channel)
        };
        (inherited_channel, [channel, inherited])
    }

    fn provider_name<'a>(
        &'a self,
        name: &str,
        overrides: &ChannelOverrides<'a>,
    ) -> Result<&'a str> {
        overrides
            .iter()
            .flatten()
            .find_map(|channel| channel.provider.as_deref())
            .or(self.default_provider.as_deref())
            .ok_or_else(|| anyhow!("No provider configured for {name} channel"))
    }

    fn provider(&self, name: &str, provider_name: &str) -> Result<&ProviderConfig> {
        self.providers
            .get(provider_name)
            .ok_or_else(|| anyhow!("Unknown provider '{provider_name}' for {name} channel"))
    }
}

fn channel_model<'a>(
    name: &str,
    overrides: &ChannelOverrides<'a>,
    provider: &'a ProviderConfig,
) -> Result<&'a str> {
    let model = overrides
        .iter()
        .flatten()
        .find_map(|channel| channel.model.as_deref())
        .unwrap_or(&provider.model);
    ensure!(!model.trim().is_empty(), "Empty model for {name} channel");
    Ok(model)
}

fn provider_base_url<'a>(name: &str, provider: &'a ProviderConfig) -> Result<&'a str> {
    let base_url = provider
        .base_url
        .as_deref()
        .unwrap_or_else(|| provider.driver.default_base_url());
    validate_base_url(base_url, name)?;
    Ok(base_url)
}

fn validate_provider_options(
    name: &str,
    provider: &ProviderConfig,
    use_mmap: Option<bool>,
) -> Result<()> {
    ensure!(
        provider.think.is_none() || provider.driver == ProviderDriver::Ollama,
        "The think option requires an Ollama provider for {name} channel"
    );
    ensure!(
        use_mmap.is_none() || (name == "corpus" && provider.driver == ProviderDriver::Ollama),
        "The use_mmap option requires the corpus channel with an Ollama provider"
    );
    Ok(())
}

/// OpenAI channels carry a reasoning budget and effort; other drivers carry none.
fn reasoning(
    name: &str,
    overrides: &ChannelOverrides,
    provider: &ProviderConfig,
) -> Result<Option<ReasoningConfig>> {
    if provider.driver != ProviderDriver::OpenAi {
        return Ok(None);
    }
    let settings = || overrides.iter().flatten();
    let budget = settings()
        .find_map(|channel| channel.reasoning_budget)
        .or(provider.reasoning_budget)
        .unwrap_or_default();
    let effort = settings()
        .find_map(|channel| channel.reasoning_effort.as_deref())
        .or(provider.reasoning_effort.as_deref())
        .unwrap_or("low");
    ensure!(
        matches!(
            effort,
            "none" | "minimal" | "low" | "medium" | "high" | "xhigh" | "max"
        ),
        "Invalid reasoning_effort for {name} channel"
    );
    let effort = effort.into();
    Ok(Some(ReasoningConfig { budget, effort }))
}

fn request_timeout(channel: Option<&ChannelConfig>) -> Option<Duration> {
    channel
        .and_then(|channel| channel.request_timeout_seconds)
        .map(|seconds| Duration::from_secs(u64::from(seconds.get())))
}

/// Cloud channels accept a key of their own, named after the channel they resolve as.
fn channel_key_env(driver: ProviderDriver, inherited_channel: &str) -> Option<String> {
    driver
        .cloud_key_env()
        .map(|_| format!("{}_API_KEY", inherited_channel.to_ascii_uppercase()))
}

fn provider_key_env(name: &str, provider: &ProviderConfig) -> Result<Option<String>> {
    let key_env = provider
        .api_key_env
        .as_deref()
        .or(provider.driver.cloud_key_env());
    ensure!(
        key_env.is_none_or(|name| !name.trim().is_empty() && !name.contains(['=', '\0'])),
        "Invalid api_key_env for {name} channel"
    );
    Ok(key_env.map(str::to_owned))
}

#[derive(Deserialize, Clone, Debug)]
pub struct TtsConfig {
    pub eleven_labs: ElevenLabsTtsConfig,
    pub azure: AzureTtsConfig,
    pub voices: TtsVoices,
}

#[derive(Deserialize, Clone, Debug)]
pub struct ElevenLabsTtsConfig {
    /// When false, text-to-speech is off and no ElevenLabs key is needed.
    pub enabled: bool,
    pub url: String,
    pub model: String,
}

#[derive(Deserialize, Clone, Debug)]
pub struct AzureTtsConfig {
    pub region: String,
}

/// Each dialect's voices. A dialect speaks when any of its options is filled.
pub type TtsVoices = HashMap<Dialect, DialectVoices>;

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
pub struct DialectVoices {
    pub elevenlabs: Option<ConfiguredVoice>,
    pub azure: Option<ConfiguredVoice>,
}

/// An ElevenLabs voice ID or an Azure voice name, with the gender it presents.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ConfiguredVoice {
    pub name: String,
    pub gender: Gender,
}

#[derive(Deserialize, Clone, Debug)]
pub struct RateLimitsConfig {
    pub response_calls: u32,
    pub response_tokens: u64,
    pub analysis_calls: u32,
    pub analysis_tokens: u64,
    pub tts_calls: u32,
    pub tts_characters: u64,
    pub window_hours: u32,
}

/// The configuration at `path`, with the values of `local.yaml` in the same folder, when present,
/// replacing its own.
pub fn load_config(path: impl AsRef<Path>) -> Result<AppConfig> {
    let path = path.as_ref();
    serde_yaml::from_value(read_config_value(path)?).with_context(|| {
        format!(
            "Invalid configuration in {} or {}",
            path.display(),
            path.with_file_name(LOCAL_OVERRIDES).display()
        )
    })
}

/// The YAML of `load_config`, before it is read as an `AppConfig`.
pub fn read_config_value(path: &Path) -> Result<Value> {
    let base = read_yaml(path)?;
    let overrides = read_optional_yaml(&path.with_file_name(LOCAL_OVERRIDES))?;
    Ok(merge(base, overrides))
}

fn read_yaml(path: &Path) -> Result<Value> {
    let contents =
        std::fs::read_to_string(path).with_context(|| format!("Cannot read {}", path.display()))?;
    serde_yaml::from_str(&contents).with_context(|| format!("Invalid YAML in {}", path.display()))
}

/// The file's YAML, or null when there is no such file.
fn read_optional_yaml(path: &Path) -> Result<Value> {
    match path.try_exists() {
        Ok(true) => read_yaml(path),
        Ok(false) => Ok(Value::Null),
        Err(e) => Err(e).with_context(|| format!("Cannot check for {}", path.display())),
    }
}

/// `overrides` laid over `base`: mappings merge key by key, any other value replaces. A null
/// (absent or empty) override changes nothing.
fn merge(base: Value, overrides: Value) -> Value {
    match (base, overrides) {
        (base, Value::Null) => base,
        (Value::Mapping(mut base), Value::Mapping(overrides)) => {
            for (key, value) in overrides {
                let merged = match base.remove(&key) {
                    Some(existing) => merge(existing, value),
                    None => value,
                };
                base.insert(key, merged);
            }
            Value::Mapping(base)
        }
        (_, overrides) => overrides,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEST_YAML: &str = r#"
server:
  bind_address: "0.0.0.0:3000"
  backend_url: "http://localhost:3000"

persistence:
  db_path: "data/dialect-coach.db"

qdrant:
  enabled: true

llm:
  anthropic:
    model: "claude-haiku-4-5"
    org_id: ~
  openai:
    model: "gpt-4o"
    reasoning_budget: 512
  channels:
    response:
      provider: "anthropic"
    learning:
      provider: "anthropic"
    analysis:
      provider: "anthropic"
    pronunciation:
      provider: "anthropic"
    planning:
      provider: "anthropic"

tts:
  eleven_labs:
    enabled: true
    url: "https://api.elevenlabs.io/v1/"
    model: "eleven_multilingual_v2"
  azure:
    region: "eastus"
  voices:
    spanish_mexican:
      elevenlabs: { name: "el-voice", gender: female_presenting }
      azure: ~
    arabic_gulf:
      elevenlabs: ~
      azure: { name: "az-voice", gender: male_presenting }
    thai_isan: { elevenlabs: ~, azure: ~ }

rate_limits:
  response_calls: 100
  response_tokens: 100000
  analysis_calls: 100
  analysis_tokens: 50000
  tts_calls: 200
  tts_characters: 50000
  window_hours: 24
"#;

    #[test]
    fn test_deserialize_full_config() {
        let config: AppConfig = serde_yaml::from_str(TEST_YAML).unwrap();
        assert_eq!(config.server.bind_address, "0.0.0.0:3000");
        assert_eq!(config.server.backend_url, "http://localhost:3000");
        assert_eq!(config.persistence.db_path, "data/dialect-coach.db");
        assert!(config.qdrant.enabled);
        assert_eq!(
            config.llm.resolve_channel("response").unwrap().driver,
            ProviderDriver::Anthropic
        );
        assert!(config.tts.eleven_labs.enabled);
        assert_eq!(config.tts.eleven_labs.model, "eleven_multilingual_v2");
        assert_eq!(config.rate_limits.response_calls, 100);
        assert_eq!(config.rate_limits.window_hours, 24);
    }

    #[test]
    fn test_deserialize_voices() {
        let config: AppConfig = serde_yaml::from_str(TEST_YAML).unwrap();
        let mexican = &config.tts.voices[&Dialect::SpanishMexican];
        assert_eq!(
            mexican.elevenlabs,
            Some(ConfiguredVoice {
                name: "el-voice".into(),
                gender: Gender::FemalePresenting
            })
        );
        assert_eq!(mexican.azure, None);
        assert_eq!(
            config.tts.voices[&Dialect::ThaiIsan],
            DialectVoices::default()
        );
    }

    /// A fresh folder holding `config.yaml` (TEST_YAML) and, when given, `local.yaml`.
    fn config_folder(local: Option<&str>) -> std::path::PathBuf {
        let folder =
            std::env::temp_dir().join(format!("dialect-coach-config-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&folder).unwrap();
        std::fs::write(folder.join("config.yaml"), TEST_YAML).unwrap();
        if let Some(local) = local {
            std::fs::write(folder.join(LOCAL_OVERRIDES), local).unwrap();
        }
        folder.join("config.yaml")
    }

    #[test]
    fn local_overrides_replace_only_the_values_they_name() {
        let local = "qdrant:\n  enabled: false\ntts:\n  eleven_labs:\n    enabled: false\n";
        let config = load_config(config_folder(Some(local))).unwrap();
        assert!(!config.qdrant.enabled);
        assert!(!config.tts.eleven_labs.enabled);
        assert_eq!(config.tts.eleven_labs.url, "https://api.elevenlabs.io/v1/");
        assert_eq!(config.server.bind_address, "0.0.0.0:3000");
    }

    #[test]
    fn local_overrides_fill_a_dialects_voice() {
        let local = "tts:\n  voices:\n    thai_isan:\n      elevenlabs: { name: \"local-voice\", gender: male_presenting }\n";
        let config = load_config(config_folder(Some(local))).unwrap();
        let isan = &config.tts.voices[&Dialect::ThaiIsan];
        assert_eq!(
            isan.elevenlabs,
            Some(ConfiguredVoice {
                name: "local-voice".into(),
                gender: Gender::MalePresenting
            })
        );
        assert_eq!(isan.azure, None);
        assert_eq!(
            config.tts.voices[&Dialect::ArabicGulf].azure,
            Some(ConfiguredVoice {
                name: "az-voice".into(),
                gender: Gender::MalePresenting
            })
        );
    }

    #[test]
    fn an_unknown_dialect_in_voices_fails_to_load() {
        let local = "tts:\n  voices:\n    spanish_mexicano: { elevenlabs: ~, azure: ~ }\n";
        let path = config_folder(Some(local));
        let error = format!("{:#}", load_config(&path).unwrap_err());
        assert!(error.contains("Invalid configuration in"));
        assert!(error.contains("spanish_mexicano"));
    }

    #[test]
    fn missing_or_empty_local_overrides_change_nothing() {
        for local in [None, Some("")] {
            let config = load_config(config_folder(local)).unwrap();
            assert!(config.qdrant.enabled);
            assert!(config.tts.eleven_labs.enabled);
        }
    }

    #[test]
    fn errors_name_the_file_that_failed() {
        let missing = std::env::temp_dir().join("dialect-coach-no-such-folder/config.yaml");
        let error = format!("{:#}", load_config(&missing).unwrap_err());
        assert!(error.contains(&format!("Cannot read {}", missing.display())));

        let path = config_folder(Some("qdrant: [unclosed"));
        let local = path.with_file_name(LOCAL_OVERRIDES);
        let error = format!("{:#}", load_config(&path).unwrap_err());
        assert!(error.contains(&format!("Invalid YAML in {}", local.display())));

        let path = config_folder(Some("qdrant:\n  enabled: maybe\n"));
        let error = format!("{:#}", load_config(&path).unwrap_err());
        assert!(error.contains(&format!(
            "Invalid configuration in {} or {}",
            path.display(),
            path.with_file_name(LOCAL_OVERRIDES).display()
        )));
    }

    #[test]
    fn merge_replaces_non_mapping_values_and_keeps_unnamed_keys() {
        let base: Value = serde_yaml::from_str("a: 1\nb: [1, 2]\nc: {d: 1, e: 2}").unwrap();
        let overrides: Value = serde_yaml::from_str("b: [3]\nc: {e: 5}\nf: 6").unwrap();
        let expected: Value = serde_yaml::from_str("a: 1\nb: [3]\nc: {d: 1, e: 5}\nf: 6").unwrap();
        assert_eq!(merge(base, overrides), expected);
    }

    const LEGACY_HOSTED: &str = r#"
anthropic:
  model: claude-haiku-4-5
openai:
  model: gpt-5.4
  reasoning_budget: 512
channels:
  response: { provider: openai, model: gpt-5.4 }
  learning: { provider: anthropic, model: claude-sonnet-4-6 }
  analysis: { provider: anthropic, model: claude-haiku-4-5 }
  pronunciation: { provider: openai, model: gpt-5.4, reasoning_effort: none }
  planning: { provider: anthropic, model: claude-sonnet-4-6 }
"#;

    const LOCAL: &str = r#"
default_provider: local
providers:
  local:
    driver: ollama
    base_url: http://localhost:11434
    model: qwen3:8b
channels:
  ocr:
    model: qwen3-vl:8b
"#;

    /// The committed configuration, without this machine's local overrides.
    fn committed_config() -> AppConfig {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../config/config.yaml");
        serde_yaml::from_value(read_yaml(Path::new(path)).unwrap()).unwrap()
    }

    #[test]
    fn committed_config_lists_every_dialect() {
        let voices = committed_config().tts.voices;
        assert_eq!(voices.len(), Dialect::all().len());
        for dialect in Dialect::all() {
            assert!(voices.contains_key(&dialect), "{}", dialect.id());
        }
    }

    /// Every voice the app held in code before voices moved to configuration.
    type MovedVoice = Option<(&'static str, Gender)>;
    const MOVED_VOICES: [(Dialect, MovedVoice, MovedVoice); 13] = {
        use Dialect::*;
        use Gender::{FemalePresenting as F, MalePresenting as M};
        [
            (SpanishMexican, Some(("hHjbwzYZW17oh0p05AKv", F)), None),
            (
                SpanishArgentinian,
                Some(("XmoCtjPCefjeLDu0eMSl", M)),
                Some(("es-AR-ElenaNeural", F)),
            ),
            (
                SpanishCuban,
                Some(("1hB7zCGWj11SeMuBseeI", M)),
                Some(("es-CU-BelkysNeural", F)),
            ),
            (
                SpanishColombian,
                Some(("86V9x9hrQds83qf7zaGn", F)),
                Some(("es-CO-SalomeNeural", F)),
            ),
            (
                ArabicEgyptian,
                Some(("LXrTqFIgiubkrMkwvOUr", M)),
                Some(("ar-EG-SalmaNeural", F)),
            ),
            (
                ArabicLevantine,
                Some(("4wf10lgibMnboGJGCLrP", F)),
                Some(("ar-LB-LaylaNeural", F)),
            ),
            (ArabicGulf, None, Some(("ar-SA-ZariyahNeural", F))),
            (
                FrenchQuebecois,
                Some(("j9RedbMRSNQ74PyikQwD", F)),
                Some(("fr-CA-SylvieNeural", F)),
            ),
            (FrenchAfrican, Some(("FgHDn7bpgpKqz7QttoyC", M)), None),
            (JapaneseTokyo, Some(("Mv8AjrYZCBkdsmDHNwcB", M)), None),
            (JapaneseKansai, Some(("nHEVPT3LS1V37bXZNr82", M)), None),
            (SpanishCastilian, None, None),
            (EnglishRP, None, None),
        ]
    };

    #[test]
    fn committed_config_holds_the_voices_that_were_in_code() {
        let voices = committed_config().tts.voices;
        let configured = |voice: MovedVoice| {
            voice.map(|(name, gender)| ConfiguredVoice {
                name: name.into(),
                gender,
            })
        };
        for (dialect, elevenlabs, azure) in MOVED_VOICES {
            let expected = DialectVoices {
                elevenlabs: configured(elevenlabs),
                azure: configured(azure),
            };
            assert_eq!(voices[&dialect], expected, "{}", dialect.id());
        }
        let filled = voices
            .values()
            .map(|v| usize::from(v.elevenlabs.is_some()) + usize::from(v.azure.is_some()))
            .sum::<usize>();
        let moved = MOVED_VOICES
            .iter()
            .map(|(_, e, a)| usize::from(e.is_some()) + usize::from(a.is_some()))
            .sum::<usize>();
        assert_eq!(filled, moved);
    }

    #[test]
    fn committed_config_switches_optional_services_off() {
        let config = committed_config();
        assert!(!config.qdrant.enabled);
        assert!(!config.tts.eleven_labs.enabled);
        assert_eq!(config.server.bind_address, "0.0.0.0:3000");
        assert_eq!(config.rate_limits.window_hours, 24);
    }

    #[test]
    fn use_mmap_is_validated_for_the_selected_channel() {
        let config: LlmConfig = serde_yaml::from_str(
            r#"
default_provider: local
providers:
  local: { driver: ollama, model: local-model }
  hosted: { driver: openai, model: hosted-model }
channels:
  corpus: { provider: hosted, use_mmap: false }
  learning: { use_mmap: true }
"#,
        )
        .unwrap();
        for invalid in ["corpus", "learning"] {
            let error = config.resolve_channel(invalid).unwrap_err();
            assert_eq!(
                error.to_string(),
                "The use_mmap option requires the corpus channel with an Ollama provider"
            );
        }
        assert_eq!(config.resolve_channel("response").unwrap().use_mmap, None);
    }

    /// Each channel's driver, model and reasoning effort in the committed configuration.
    const HOSTED_CHANNELS: [(&str, ProviderDriver, &str, Option<&str>); 7] = [
        ("response", ProviderDriver::OpenAi, "gpt-5.4", Some("low")),
        (
            "learning",
            ProviderDriver::Anthropic,
            "claude-sonnet-4-6",
            None,
        ),
        (
            "analysis",
            ProviderDriver::Anthropic,
            "claude-haiku-4-5",
            None,
        ),
        (
            "pronunciation",
            ProviderDriver::OpenAi,
            "gpt-5.4",
            Some("none"),
        ),
        (
            "planning",
            ProviderDriver::Anthropic,
            "claude-sonnet-4-6",
            None,
        ),
        (
            "keywords",
            ProviderDriver::OpenAi,
            "gpt-5-nano",
            Some("minimal"),
        ),
        ("ocr", ProviderDriver::Anthropic, "claude-sonnet-4-6", None),
    ];

    #[test]
    fn hosted_migration_preserves_effective_channel_settings() {
        let old: LlmConfig = serde_yaml::from_str(LEGACY_HOSTED).unwrap();
        let migrated = committed_config();
        for (name, driver, model, effort) in HOSTED_CHANNELS {
            let channel = migrated.llm.resolve_channel(name).unwrap();
            assert_eq!(old.resolve_channel(name).unwrap(), channel, "{name}");
            assert_eq!(channel.driver, driver, "{name}");
            assert_eq!(channel.model, model, "{name}");
            let expected = effort.map(|effort| ReasoningConfig {
                budget: 512,
                effort: effort.into(),
            });
            assert_eq!(channel.reasoning, expected, "{name}");
        }
    }

    fn no_key_lookup(key: &str) -> Option<String> {
        panic!("unexpected lookup of {key}")
    }

    #[test]
    fn local_channels_inherit_ollama_without_reading_credentials() {
        let config: LlmConfig = serde_yaml::from_str(LOCAL).unwrap();
        for (name, ..) in HOSTED_CHANNELS {
            let channel = config.resolve_channel(name).unwrap();
            assert_eq!(channel.provider, "local");
            assert_eq!(channel.driver, ProviderDriver::Ollama);
            assert_eq!(channel.base_url, "http://localhost:11434");
            let model = if name == "ocr" {
                "qwen3-vl:8b"
            } else {
                "qwen3:8b"
            };
            assert_eq!(channel.model, model);
            assert_eq!(channel.reasoning, None);
            assert_eq!(channel.api_key(no_key_lookup).unwrap(), None);
        }
    }

    const MIXED: &str = r#"
default_provider: local
providers:
  local: { driver: ollama, model: local-default }
  hosted: { driver: openai, model: hosted-default, reasoning_budget: 512 }
channels:
  planning: { provider: hosted, model: planning-override, reasoning_budget: 256 }
"#;

    fn planning_key(name: &str) -> Option<String> {
        (name == "PLANNING_API_KEY").then(|| "planning-key".into())
    }

    /// OCR resolves exactly as planning does, including planning's channel key.
    fn assert_ocr_inherits_planning(config: &LlmConfig) -> ResolvedChannel {
        let planning = config.resolve_channel("planning").unwrap();
        assert_eq!(planning.model, "planning-override");
        assert_eq!(planning.reasoning.as_ref().unwrap().budget, 256);
        let inherited = config.resolve_channel("ocr").unwrap();
        assert_eq!(inherited.driver, planning.driver);
        assert_eq!(inherited.base_url, planning.base_url);
        assert_eq!(inherited.model, planning.model);
        assert_eq!(inherited.reasoning, planning.reasoning);
        let key = inherited.api_key(planning_key).unwrap();
        assert_eq!(key.as_deref(), Some("planning-key"));
        inherited
    }

    #[test]
    fn mixed_ocr_inherits_resolved_planning_until_its_provider_is_explicit() {
        let mut config: LlmConfig = serde_yaml::from_str(MIXED).unwrap();
        let inherited = assert_ocr_inherits_planning(&config);

        let ocr_model = serde_yaml::from_str("model: vision-override").unwrap();
        config.channels.insert("ocr".into(), ocr_model);
        let mut expected = inherited;
        expected.model = "vision-override".into();
        assert_eq!(config.resolve_channel("ocr").unwrap(), expected);

        let ocr_provider = serde_yaml::from_str("provider: local").unwrap();
        config.channels.insert("ocr".into(), ocr_provider);
        let explicit = config.resolve_channel("ocr").unwrap();
        assert_eq!(explicit.driver, ProviderDriver::Ollama);
        assert_eq!(explicit.model, "local-default");
        assert_eq!(explicit.api_key(no_key_lookup).unwrap(), None);
    }

    #[test]
    fn cloud_key_precedence_names_the_channel() {
        let config: LlmConfig = serde_yaml::from_str(LEGACY_HOSTED).unwrap();
        let response = config.resolve_channel("response").unwrap();
        let provider_key = |name: &str| (name == "OPENAI_API_KEY").then(|| "provider-key".into());
        let channel_key = |name: &str| match name {
            "RESPONSE_API_KEY" => Some("channel-key".into()),
            name => provider_key(name),
        };
        let key = response.api_key(channel_key).unwrap();
        assert_eq!(key.as_deref(), Some("channel-key"));
        let key = response.api_key(provider_key).unwrap();
        assert_eq!(key.as_deref(), Some("provider-key"));
        let error = response.api_key(|_| None).unwrap_err().to_string();
        assert!(error.contains("response channel") && error.contains("OPENAI_API_KEY"));
    }

    #[test]
    fn configuration_errors_name_the_channel() {
        let unknown = LEGACY_HOSTED.replace(
            "provider: openai, model: gpt-5.4",
            "provider: missing, model: gpt-5.4",
        );
        let config: LlmConfig = serde_yaml::from_str(&unknown).unwrap();
        let error = config.resolve_channel("response").unwrap_err().to_string();
        assert!(error.contains("response channel") && error.contains("'missing'"));

        let invalid = LOCAL.replace("http://localhost:11434", "file:///tmp/models");
        let config: LlmConfig = serde_yaml::from_str(&invalid).unwrap();
        assert_eq!(
            config.resolve_channel("response").unwrap_err().to_string(),
            "Invalid base_url for response channel"
        );
    }

    #[test]
    fn ollama_uses_an_explicit_credential_reference() {
        let secured = LOCAL.replace(
            "    model: qwen3:8b",
            "    model: qwen3:8b\n    api_key_env: LOCAL_TOKEN",
        );
        let config: LlmConfig = serde_yaml::from_str(&secured).unwrap();
        let response = config.resolve_channel("response").unwrap();
        assert_eq!(
            response
                .api_key(|name| {
                    assert_eq!(name, "LOCAL_TOKEN");
                    Some("local-test-token".into())
                })
                .unwrap()
                .as_deref(),
            Some("local-test-token")
        );
        assert!(
            response
                .api_key(|_| None)
                .unwrap_err()
                .to_string()
                .contains("response channel")
        );
    }
}
