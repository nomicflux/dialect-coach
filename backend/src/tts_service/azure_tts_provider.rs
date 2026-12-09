#![allow(dead_code)]

use dialect_coach_shared::config::TtsVoices;
use dialect_coach_shared::models::TTSProviderType;
use dialect_coach_shared::models::dialect::dialect_features;
use dialect_coach_shared::tts::{
    AudioFormat, TextToSpeechProvider, TtsError, TtsRequest, TtsResponse,
};
use reqwest::Client;
use std::sync::Arc;

pub struct AzureTtsProvider {
    client: Client,
    subscription_key: String,
    endpoint: String,
    voices: Arc<TtsVoices>,
}

impl AzureTtsProvider {
    pub fn new(subscription_key: String, region: String, voices: Arc<TtsVoices>) -> Self {
        let endpoint = format!(
            "https://{}.tts.speech.microsoft.com/cognitiveservices/v1",
            region
        );
        Self {
            client: Client::new(),
            subscription_key,
            endpoint,
            voices,
        }
    }

    pub fn from_config(
        config: &dialect_coach_shared::config::AzureTtsConfig,
        voices: Arc<TtsVoices>,
    ) -> Result<Self, TtsError> {
        let key = std::env::var("AZURE_SPEECH_KEY").map_err(|_| TtsError::AuthenticationFailed)?;
        if key.is_empty() {
            return Err(TtsError::AuthenticationFailed);
        }
        Ok(Self::new(key, config.region.clone(), voices))
    }

    fn get_voice_id(
        dialect_features: &dialect_coach_shared::models::DialectWithFeatures,
    ) -> Result<String, TtsError> {
        dialect_features
            .tts_voices
            .get(&TTSProviderType::Azure)
            .and_then(|voice| voice.as_ref().map(|v| v.voice_name.clone()))
            .ok_or_else(|| {
                TtsError::VoiceNotFound(format!(
                    "No Azure voice available for dialect {}",
                    dialect_features.dialect.name()
                ))
            })
    }

    async fn post_ssml(&self, ssml: String) -> Result<reqwest::Response, TtsError> {
        self.client
            .post(&self.endpoint)
            .header("Ocp-Apim-Subscription-Key", &self.subscription_key)
            .header("Content-Type", "application/ssml+xml")
            .header(
                "X-Microsoft-OutputFormat",
                "audio-24khz-48kbitrate-mono-mp3",
            )
            .header("User-Agent", "dialect-coach")
            .body(ssml)
            .send()
            .await
            .map_err(|e| TtsError::NetworkError(format!("Request failed: {}", e)))
    }

    fn build_ssml(&self, request: &TtsRequest, voice_name: &str) -> String {
        let rate_str = request
            .rate
            .map(|r| format!(" rate='{}'", r))
            .unwrap_or_default();
        let lang_code = request.dialect.language().code();

        format!(
            "<speak version='1.0' xmlns='http://www.w3.org/2001/10/synthesis' xml:lang='{}'>\n\
                <voice name='{}'>\n\
                    <prosody{}{}>{}</prosody>\n\
                </voice>\n\
            </speak>",
            lang_code, voice_name, rate_str, "0.0Hz", request.text
        )
    }
}

async fn ensure_success(response: reqwest::Response) -> Result<reqwest::Response, TtsError> {
    if response.status().is_success() {
        return Ok(response);
    }
    let status = response.status();
    let error_body = response
        .text()
        .await
        .unwrap_or_else(|_| "Unknown error".to_string());
    Err(match status.as_u16() {
        401 | 403 => TtsError::AuthenticationFailed,
        429 => TtsError::QuotaExceeded,
        400 => TtsError::InvalidRequest(error_body),
        _ => TtsError::NetworkError(format!("HTTP {}: {}", status, error_body)),
    })
}

#[async_trait::async_trait]
impl TextToSpeechProvider for AzureTtsProvider {
    async fn synthesize(&self, request: TtsRequest) -> Result<TtsResponse, TtsError> {
        let features = dialect_features(request.dialect, &self.voices);
        let voice_name = Self::get_voice_id(&features)?;
        let ssml = self.build_ssml(&request, &voice_name);

        let response = ensure_success(self.post_ssml(ssml).await?).await?;

        let audio_data = response
            .bytes()
            .await
            .map_err(|e| TtsError::Unknown(format!("Failed to read response: {}", e)))?
            .to_vec();

        let estimated_duration_ms =
            (request.text.len() as f32 / 5.0 / 150.0 * 60.0 * 1000.0) as u32;

        Ok(TtsResponse {
            audio_data,
            audio_format: AudioFormat::Mp3,
            duration_ms: estimated_duration_ms,
            cache_key: dialect_coach_shared::tts::generate_cache_key(&request),
        })
    }

    fn provider_name(&self) -> &'static str {
        "Azure Neural"
    }

    fn provider_type(&self) -> TTSProviderType {
        TTSProviderType::Azure
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_azure_provider_type() {
        use dialect_coach_shared::tts::TextToSpeechProvider;
        let provider =
            AzureTtsProvider::new("test_key".to_string(), "eastus".to_string(), Arc::default());
        assert_eq!(provider.provider_type(), TTSProviderType::Azure);
    }
}
