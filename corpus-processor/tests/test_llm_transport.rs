use corpus_processor::llm::{load_corpus_channel, EnrichedData, LlmClient};
use dialect_coach_shared::config::{ProviderDriver, ResolvedChannel};
use dialect_coach_shared::{Dialect, Language};
use serde_json::{json, Value};
use std::io::Write;
use std::path::Path;
use std::time::Duration;
use tempfile::NamedTempFile;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, Request, ResponseTemplate};

fn example_config(name: &str) -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join(name)
}

fn channel(driver: &str, endpoint: &str, use_mmap: Option<bool>) -> ResolvedChannel {
    let think = if driver == "ollama" {
        "think: false"
    } else {
        ""
    };
    let mmap_option = use_mmap.map_or_else(String::new, |value| format!("use_mmap: {value}"));
    let mut config = NamedTempFile::new().unwrap();
    write!(
        config,
        r#"llm:
  providers:
    other:
      driver: openai
      model: unused-model
      api_key_env: UNUSED_KEY
    selected:
      driver: {driver}
      model: provider-default
      base_url: http://unused.example
      {think}
  channels:
    corpus:
      provider: selected
      model: configured-tagger
      reasoning_effort: high
      reasoning_budget: 128
      request_timeout_seconds: 1
      {mmap_option}
"#
    )
    .unwrap();
    load_corpus_channel(config.path(), Some(endpoint)).unwrap()
}

fn enrichment() -> Value {
    json!({
        "formality": "ProfessionalCasual", "intent": "Statement", "emotion": "Neutral",
        "topics": ["Travel"], "context_triggers": ["First?", "Second?", "Third?"],
        "keywords": ["zebra", "apple"], "is_safe": true, "is_target_dialect": true
    })
}

fn ollama_reply(text: &str) -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_json(json!({
        "model": "configured-tagger",
        "created_at": "2026-01-01T00:00:00Z",
        "message": {"role": "assistant", "content": text, "thinking": "Not enrichment JSON"},
        "done": true, "done_reason": "stop", "prompt_eval_count": 13, "eval_count": 9
    }))
}

async fn mock_reply(server: &MockServer, endpoint: &str, response: ResponseTemplate) {
    Mock::given(method("POST"))
        .and(path(endpoint))
        .respond_with(response)
        .mount(server)
        .await;
}

async fn enrich(client: &LlmClient) -> anyhow::Result<Option<EnrichedData>> {
    client
        .enrich_chunk("An example chunk.", Dialect::ArabicEgyptian)
        .await
}

async fn only_request(server: &MockServer) -> Request {
    let requests = server.received_requests().await.unwrap();
    let [request]: [Request; 1] = requests.try_into().unwrap();
    request
}

fn assert_enrichment(data: EnrichedData) {
    let mut expected = enrichment();
    expected["topics"] = json!(["travel"]);
    expected["keywords"] = json!(["apple", "zebra"]);
    assert_eq!(serde_json::to_value(data).unwrap(), expected);
}

#[test]
fn actual_configs_resolve_corpus_with_selected_settings_and_credentials() {
    let hosted = load_corpus_channel(&example_config("config.yaml"), None).unwrap();
    assert_eq!(hosted.provider, "openai");
    assert_eq!(hosted.driver, ProviderDriver::OpenAi);
    assert_eq!(hosted.model, "gpt-5-nano");
    assert_eq!(hosted.base_url, "https://api.openai.com/v1");
    assert_eq!(hosted.request_timeout, None);
    let reasoning = hosted.reasoning.as_ref().unwrap();
    assert_eq!(reasoning.effort, "minimal");
    assert_eq!(reasoning.budget, 512);
    let result = LlmClient::new(&hosted, |name| {
        assert!(matches!(name, "CORPUS_API_KEY" | "OPENAI_API_KEY"));
        None
    });
    let Err(error) = result else {
        panic!("OpenAI credentials must be required");
    };
    assert_eq!(
        error.to_string(),
        "Missing API key for corpus channel (set OPENAI_API_KEY)"
    );

    let local = load_corpus_channel(&example_config("config.ollama.yaml"), None).unwrap();
    assert_eq!(local.provider, "local");
    assert_eq!(local.driver, ProviderDriver::Ollama);
    assert_eq!(local.base_url, "http://ollama:11434");
    assert!(!local.model.is_empty());
    assert_eq!(local.think, Some(false));
    assert_eq!(local.use_mmap, Some(true));
    assert_eq!(local.reasoning, None);
    assert_eq!(local.request_timeout, Some(Duration::from_secs(300)));
    LlmClient::new(&local, |name| panic!("Local tagger read {name}")).unwrap();
}

#[test]
fn endpoint_override_obeys_shared_url_validation() {
    let config = example_config("config.ollama.yaml");
    for invalid in [
        "ftp://host",
        "http://",
        "host:11434",
        "https://user@host",
        "https://user:pass@host",
        "http://host?query",
        "http://host#fragment",
    ] {
        let error = load_corpus_channel(&config, Some(invalid)).unwrap_err();
        assert_eq!(error.to_string(), "Invalid --llm-base-url override");
    }
    let base_url = "https://localhost:11434/local";
    assert_eq!(
        load_corpus_channel(&config, Some(base_url))
            .unwrap()
            .base_url,
        base_url
    );
    assert_eq!(
        load_corpus_channel(&config, None).unwrap().base_url,
        "http://ollama:11434"
    );
}

#[tokio::test]
async fn ollama_sends_native_schema_with_no_cloud_key() {
    let server = MockServer::start().await;
    let channel = channel("ollama", &format!("{}/local", server.uri()), None);
    let client = LlmClient::new(&channel, |name| panic!("Local tagger read {name}")).unwrap();
    mock_reply(
        &server,
        "/local/api/chat",
        ollama_reply(&enrichment().to_string()),
    )
    .await;

    assert_enrichment(enrich(&client).await.unwrap().unwrap());
    let request = only_request(&server).await;
    assert!(!request
        .headers
        .keys()
        .any(|name| name.as_str() == "authorization"));
    let body: Value = request.body_json().unwrap();
    assert_eq!(body["model"], "configured-tagger");
    assert_eq!(
        body["format"],
        serde_json::to_value(schemars::schema_for!(EnrichedData)).unwrap()
    );
    assert_eq!(body["stream"], false);
    assert_eq!(body["think"], false);
    assert_eq!(body["options"]["temperature"], 0.0);
    assert_eq!(body["options"]["num_predict"], 4096);
    assert!(body["options"].get("use_mmap").is_none());
    assert!(body.get("reasoning").is_none());
    assert!(body.get("tools").is_none());
    assert_eq!(body["messages"][0]["role"], "user");
    assert!(body["messages"][0]["content"]
        .as_str()
        .unwrap()
        .contains("An example chunk."));
}

#[tokio::test]
async fn ollama_prompt_identifies_every_shared_dialect() {
    let server = MockServer::start().await;
    let channel = channel("ollama", &server.uri(), None);
    let client = LlmClient::new(&channel, |_| panic!("Unexpected credential lookup")).unwrap();
    mock_reply(
        &server,
        "/api/chat",
        ollama_reply(&enrichment().to_string()),
    )
    .await;

    let dialects: Vec<_> = Language::all()
        .into_iter()
        .flat_map(Dialect::all_dialects_for_language)
        .collect();
    for dialect in &dialects {
        assert_enrichment(
            client
                .enrich_chunk("Example", *dialect)
                .await
                .unwrap()
                .unwrap(),
        );
    }
    let requests = server.received_requests().await.unwrap();
    assert_eq!(requests.len(), dialects.len());
    for (request, dialect) in requests.iter().zip(dialects) {
        let body: Value = request.body_json().unwrap();
        let identity = format!("{} ({})", dialect.name(), dialect.id());
        assert!(body["messages"][0]["content"]
            .as_str()
            .unwrap()
            .contains(&identity));
    }
}

#[tokio::test]
async fn ollama_sends_explicit_mmap_setting_in_native_options() {
    let server = MockServer::start().await;
    for use_mmap in [true, false] {
        server.reset().await;
        let channel = channel("ollama", &server.uri(), Some(use_mmap));
        let client = LlmClient::new(&channel, |_| panic!("Unexpected credential lookup")).unwrap();
        mock_reply(
            &server,
            "/api/chat",
            ollama_reply(&enrichment().to_string()),
        )
        .await;

        assert_enrichment(enrich(&client).await.unwrap().unwrap());
        let body: Value = only_request(&server).await.body_json().unwrap();
        assert_eq!(
            body["options"],
            json!({
                "temperature": 0.0, "num_predict": 4096, "use_mmap": use_mmap
            })
        );
        assert_eq!(body["think"], false);
        assert!(body.get("use_mmap").is_none());
    }
}

#[tokio::test]
async fn openai_sends_configured_model_reasoning_and_submit_tool() {
    let server = MockServer::start().await;
    let channel = channel("openai", &format!("{}/v1", server.uri()), None);
    let client = LlmClient::new(&channel, |name| {
        assert_eq!(name, "CORPUS_API_KEY");
        Some("corpus-key".into())
    })
    .unwrap();
    let response = json!({
        "id": "resp_test", "object": "response", "created_at": 0,
        "status": "completed", "model": channel.model, "tools": [],
        "usage": {"input_tokens": 3, "output_tokens": 1, "total_tokens": 4},
        "output": [{
            "type": "function_call", "id": "fc_test", "call_id": "call_test",
            "name": "submit", "status": "completed", "arguments": enrichment().to_string()
        }]
    });
    mock_reply(
        &server,
        "/v1/responses",
        ResponseTemplate::new(200).set_body_json(response),
    )
    .await;

    assert_enrichment(enrich(&client).await.unwrap().unwrap());
    let request = only_request(&server).await;
    assert!(request
        .headers
        .iter()
        .any(|(name, values)| name.as_str() == "authorization"
            && values.as_str() == "Bearer corpus-key"));
    let body: Value = request.body_json().unwrap();
    assert_eq!(body["model"], "configured-tagger");
    assert_eq!(body["reasoning"]["effort"], "high");
    assert_eq!(body["max_output_tokens"], 4224);
    assert!(body.get("think").is_none());
    assert_eq!(body["tool_choice"], "required");
    assert_eq!(body["tools"][0]["name"], "submit");
    assert_eq!(
        body["tools"][0]["parameters"]["properties"]["is_safe"]["type"],
        "boolean"
    );
}

#[tokio::test]
async fn anthropic_sends_configured_model_and_submit_tool() {
    let server = MockServer::start().await;
    let channel = channel("anthropic", &server.uri(), None);
    let client = LlmClient::new(&channel, |name| match name {
        "CORPUS_API_KEY" => None,
        "ANTHROPIC_API_KEY" => Some("anthropic-key".into()),
        _ => panic!("Anthropic tagger read {name}"),
    })
    .unwrap();
    let response = json!({
        "id": "msg_test", "type": "message", "model": channel.model,
        "role": "assistant", "stop_reason": "tool_use",
        "content": [{
            "type": "tool_use", "id": "tool_test", "name": "submit", "input": enrichment()
        }],
        "usage": {"input_tokens": 3, "output_tokens": 1}
    });
    mock_reply(
        &server,
        "/v1/messages",
        ResponseTemplate::new(200).set_body_json(response),
    )
    .await;

    assert_enrichment(enrich(&client).await.unwrap().unwrap());
    let request = only_request(&server).await;
    assert!(request
        .headers
        .iter()
        .any(|(name, values)| name.as_str() == "x-api-key" && values.as_str() == "anthropic-key"));
    let body: Value = request.body_json().unwrap();
    assert_eq!(body["model"], "configured-tagger");
    assert_eq!(body["max_tokens"], 4096);
    assert!(body.get("reasoning").is_none());
    assert!(body.get("think").is_none());
    assert_eq!(body["tool_choice"]["type"], "any");
    assert_eq!(body["tools"][0]["name"], "submit");
    assert_eq!(
        body["tools"][0]["input_schema"]["properties"]["is_safe"]["type"],
        "boolean"
    );
}

#[tokio::test]
async fn ollama_malformed_replies_and_provider_failure_are_errors() {
    let server = MockServer::start().await;
    let channel = channel("ollama", &server.uri(), None);
    let client = LlmClient::new(&channel, |_| panic!("Unexpected credential lookup")).unwrap();
    let mut missing_field = enrichment();
    missing_field.as_object_mut().unwrap().remove("is_safe");
    let mut invalid_enum = enrichment();
    invalid_enum["formality"] = json!("professional_casual");
    for text in [
        String::new(),
        "{not JSON".into(),
        missing_field.to_string(),
        invalid_enum.to_string(),
    ] {
        server.reset().await;
        mock_reply(&server, "/api/chat", ollama_reply(&text)).await;
        let error = enrich(&client).await.unwrap_err();
        assert_eq!(
            error.to_string(),
            "Invalid corpus enrichment JSON from Ollama"
        );
        only_request(&server).await;
    }

    server.reset().await;
    mock_reply(
        &server,
        "/api/chat",
        ResponseTemplate::new(500).set_body_string("local failure"),
    )
    .await;
    assert!(enrich(&client)
        .await
        .unwrap_err()
        .to_string()
        .contains("local failure"));
    only_request(&server).await;
}

#[tokio::test]
async fn ollama_obeys_configured_http_request_timeout() {
    let server = MockServer::start().await;
    let channel = channel("ollama", &server.uri(), None);
    let client = LlmClient::new(&channel, |_| panic!("Unexpected credential lookup")).unwrap();
    mock_reply(
        &server,
        "/api/chat",
        ollama_reply(&enrichment().to_string()).set_delay(Duration::from_secs(3)),
    )
    .await;

    let error = enrich(&client).await.unwrap_err();
    let causes = format!("{error:#}");
    assert!(causes.contains("timed out"), "{causes}");
    only_request(&server).await;
}
