use corpus_processor::llm::{load_corpus_channel, EnrichedData, LlmClient};
use corpus_processor::processor::{process_corpus, ProcessorConfig};
use dialect_coach_shared::config::{ProviderDriver, ResolvedChannel};
use dialect_coach_shared::{Dialect, Language};
use serde_json::{json, Value};
use std::io::Write;
use std::num::NonZeroUsize;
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

fn provider_reply(driver: ProviderDriver, submission: Option<Value>) -> ResponseTemplate {
    // A successful HTTP reply with JSON in assistant text still lacks a submit call.
    let text = enrichment().to_string();
    let body = match driver {
        ProviderDriver::Ollama => {
            let message = match submission {
                Some(arguments) => json!({
                    "role": "assistant", "content": "", "thinking": "Not enrichment JSON",
                    "tool_calls": [{"function": {"name": "submit", "arguments": arguments}}]
                }),
                None => json!({"role": "assistant", "content": text}),
            };
            json!({
                "model": "configured-tagger", "created_at": "2026-01-01T00:00:00Z",
                "message": message, "done": true, "done_reason": "stop",
                "prompt_eval_count": 13, "eval_count": 9
            })
        }
        ProviderDriver::OpenAi => {
            let output = match submission {
                Some(arguments) => json!({
                    "type": "function_call", "id": "fc_test", "call_id": "call_test",
                    "name": "submit", "status": "completed", "arguments": arguments.to_string()
                }),
                None => json!({
                    "type": "message", "id": "msg_test", "role": "assistant",
                    "status": "completed",
                    "content": [{"type": "output_text", "text": text, "annotations": []}]
                }),
            };
            json!({
                "id": "resp_test", "object": "response", "created_at": 0,
                "status": "completed", "model": "configured-tagger", "tools": [],
                "usage": {"input_tokens": 3, "output_tokens": 1, "total_tokens": 4},
                "output": [output]
            })
        }
        ProviderDriver::Anthropic => {
            let (reason, content) = match submission {
                Some(input) => (
                    "tool_use",
                    json!({"type": "tool_use", "id": "tool_test", "name": "submit", "input": input}),
                ),
                None => ("end_turn", json!({"type": "text", "text": text})),
            };
            json!({
                "id": "msg_test", "type": "message", "model": "configured-tagger",
                "role": "assistant", "stop_reason": reason, "content": [content],
                "usage": {"input_tokens": 3, "output_tokens": 1}
            })
        }
    };
    ResponseTemplate::new(200).set_body_json(body)
}

fn ollama_reply(submission: Value) -> ResponseTemplate {
    provider_reply(ProviderDriver::Ollama, Some(submission))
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
async fn ollama_sends_submit_tool_with_no_cloud_key() {
    let server = MockServer::start().await;
    let channel = channel("ollama", &format!("{}/local", server.uri()), None);
    let client = LlmClient::new(&channel, |name| panic!("Local tagger read {name}")).unwrap();
    mock_reply(&server, "/local/api/chat", ollama_reply(enrichment())).await;

    assert_enrichment(enrich(&client).await.unwrap().unwrap());
    let request = only_request(&server).await;
    assert!(!request
        .headers
        .keys()
        .any(|name| name.as_str() == "authorization"));
    let body: Value = request.body_json().unwrap();
    assert_eq!(body["model"], "configured-tagger");
    assert!(body.get("format").is_none());
    assert_eq!(body["stream"], false);
    assert_eq!(body["think"], false);
    assert_eq!(body["options"]["temperature"], 0.0);
    assert_eq!(body["options"]["num_predict"], 4096);
    assert!(body["options"].get("use_mmap").is_none());
    assert!(body.get("reasoning").is_none());
    assert_eq!(body["tools"][0]["function"]["name"], "submit");
    assert_eq!(body["messages"][0]["role"], "system");
    assert_eq!(body["messages"][1]["role"], "user");
    assert!(body["messages"][1]["content"]
        .as_str()
        .unwrap()
        .contains("An example chunk."));
}

#[tokio::test]
async fn ollama_prompt_identifies_every_shared_dialect() {
    let server = MockServer::start().await;
    let channel = channel("ollama", &server.uri(), None);
    let client = LlmClient::new(&channel, |_| panic!("Unexpected credential lookup")).unwrap();
    mock_reply(&server, "/api/chat", ollama_reply(enrichment())).await;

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
        let prompt = body["messages"][1]["content"].as_str().unwrap();
        assert!(prompt.contains(&identity));
        assert!(prompt.contains(&format!("target language ({})", dialect.language().name())));
    }
}

#[tokio::test]
async fn ollama_tagging_request_preserves_target_and_input_script() {
    let server = MockServer::start().await;
    let channel = channel("ollama", &server.uri(), None);
    let client = LlmClient::new(&channel, |_| panic!("Unexpected credential lookup")).unwrap();

    for (dialect, source, triggers, keyword) in [
        (
            Dialect::EnglishGeneralAmerican,
            "Could you grab a cart at the grocery store? I'll wait by the elevator.",
            [
                "Can I help with anything?",
                "What should I do while you wait?",
                "Should I meet you here or get something first?",
            ],
            "grocery store",
        ),
        (
            Dialect::MandarinPutonghua,
            "我们坐地铁去吧。",
            ["怎么去？", "坐什么车？", "要打车吗？"],
            "地铁",
        ),
        (
            Dialect::MandarinTaiwanese,
            "我們搭捷運去吧。",
            ["怎麼去？", "搭什麼車？", "要坐計程車嗎？"],
            "捷運",
        ),
        (
            Dialect::PersianTehrani,
            "با مترو بریم.",
            ["چی کار کنیم؟", "چطوری بریم؟", "با ماشین بریم؟"],
            "مترو",
        ),
        (
            Dialect::PersianTajik,
            "Бо метро меравем.",
            ["Чӣ кор мекунем?", "Чӣ хел меравем?", "Бо мошин равем?"],
            "метро",
        ),
    ] {
        server.reset().await;
        let mut reply = enrichment();
        reply["context_triggers"] = json!(triggers);
        reply["keywords"] = json!([keyword]);
        mock_reply(&server, "/api/chat", ollama_reply(reply)).await;

        let result = client.enrich_chunk(source, dialect).await.unwrap().unwrap();
        assert_eq!(result.context_triggers, triggers);
        assert_eq!(result.keywords, [keyword]);
        let body: Value = only_request(&server).await.body_json().unwrap();
        let prompt = body["messages"][1]["content"].as_str().unwrap();
        assert!(prompt.contains(source));
        assert!(prompt.contains("Generate 3 distinct conversational turns"));
        assert!(prompt.contains("would ELICIT this text as a response"));
        assert!(prompt.contains("What did the OTHER person say immediately before this?"));
        assert!(prompt.contains("Code Switching if common"));
        assert!(prompt.contains("dialects of the same language"));
        assert!(prompt.contains("Allow natural code-switching when the target dialect is present"));
        assert!(prompt.contains("when the target is an English dialect"));
        assert!(prompt.contains("preserve the source writing system and script variant"));
    }
}

#[tokio::test]
async fn ollama_sends_explicit_mmap_setting_in_native_options() {
    let server = MockServer::start().await;
    for use_mmap in [true, false] {
        server.reset().await;
        let channel = channel("ollama", &server.uri(), Some(use_mmap));
        let client = LlmClient::new(&channel, |_| panic!("Unexpected credential lookup")).unwrap();
        mock_reply(&server, "/api/chat", ollama_reply(enrichment())).await;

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
    mock_reply(
        &server,
        "/v1/responses",
        provider_reply(channel.driver, Some(enrichment())),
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
    mock_reply(
        &server,
        "/v1/messages",
        provider_reply(channel.driver, Some(enrichment())),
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
async fn all_providers_send_the_same_extraction_task_and_parse_submissions() {
    let mut expected_task = None;
    for (driver, base_path, endpoint) in [
        ("ollama", "", "/api/chat"),
        ("openai", "/v1", "/v1/responses"),
        ("anthropic", "", "/v1/messages"),
    ] {
        let server = MockServer::start().await;
        let channel = channel(driver, &format!("{}{base_path}", server.uri()), None);
        let client = LlmClient::new(&channel, |_| {
            assert_ne!(driver, "ollama");
            Some("test-key".into())
        })
        .unwrap();
        mock_reply(
            &server,
            endpoint,
            provider_reply(channel.driver, Some(enrichment())),
        )
        .await;

        assert_enrichment(enrich(&client).await.unwrap().unwrap());
        let body: Value = only_request(&server).await.body_json().unwrap();
        let (preamble, prompt, tool, schema) = match channel.driver {
            ProviderDriver::Ollama => {
                let tool = &body["tools"][0]["function"];
                (
                    &body["messages"][0]["content"],
                    &body["messages"][1]["content"],
                    tool,
                    &tool["parameters"],
                )
            }
            ProviderDriver::OpenAi => {
                let tool = &body["tools"][0];
                (
                    &body["instructions"],
                    &body["input"][0]["content"][0]["text"],
                    tool,
                    &tool["parameters"],
                )
            }
            ProviderDriver::Anthropic => {
                let tool = &body["tools"][0];
                (
                    &body["system"][0]["text"],
                    &body["messages"][0]["content"][0]["text"],
                    tool,
                    &tool["input_schema"],
                )
            }
        };
        assert_eq!(tool["name"], "submit");
        assert_eq!(
            tool["description"],
            "Submit the structured data you extracted from the provided text."
        );
        // Rig trims surrounding whitespace when lifting OpenAI Responses instructions.
        let preamble = preamble.as_str().unwrap().trim();
        assert!(preamble.contains("ALWAYS CALL THE `submit` function"));
        assert!(prompt.as_str().unwrap().contains("An example chunk."));
        let task = (preamble.to_owned(), prompt.clone(), schema.clone());
        if let Some(expected) = &expected_task {
            assert_eq!(&task, expected, "{driver} extraction task");
        } else {
            expected_task = Some(task);
        }

        for field in ["is_safe", "is_target_dialect"] {
            server.reset().await;
            let mut reply = enrichment();
            reply[field] = json!(false);
            mock_reply(
                &server,
                endpoint,
                provider_reply(channel.driver, Some(reply)),
            )
            .await;
            assert!(enrich(&client).await.unwrap().is_none(), "{driver} {field}");
        }

        let mut missing_field = enrichment();
        missing_field.as_object_mut().unwrap().remove("is_safe");
        let mut invalid_enum = enrichment();
        invalid_enum["formality"] = json!("professional_casual");
        for (submission, expected_error) in [
            (Some(missing_field), "missing field"),
            (Some(invalid_enum), "unknown variant"),
            (None, "No data extracted"),
        ] {
            server.reset().await;
            mock_reply(
                &server,
                endpoint,
                provider_reply(channel.driver, submission),
            )
            .await;
            let error = enrich(&client).await.unwrap_err();
            assert!(
                format!("{error:#}").contains(expected_error),
                "{driver}: {error:#}"
            );
            only_request(&server).await;
        }
    }
}

#[tokio::test]
async fn tagged_chunks_keep_complete_words_and_sentences() {
    let server = MockServer::start().await;
    let channel = channel("ollama", &server.uri(), None);
    mock_reply(&server, "/api/chat", ollama_reply(enrichment())).await;

    let directory = tempfile::tempdir().unwrap();
    let input = directory.path().join("input.txt");
    std::fs::write(&input, "One. Two! Three?\nGood. Are you set?").unwrap();
    let output = directory.path().join("output");
    process_corpus(
        ProcessorConfig {
            input_path: input.to_str().unwrap(),
            output_path: output.to_str().unwrap(),
            dialect: Dialect::EnglishGeneralAmerican,
            chunk_size: 12,
            overlap: 3,
            max_chunks: None,
            dry_run: true,
            concurrency: NonZeroUsize::MIN,
        },
        &channel,
    )
    .await
    .unwrap();

    let requests = server.received_requests().await.unwrap();
    let expected = ["One. Two!", "Three?", "Good.", "Are you set?"];
    assert_eq!(requests.len(), expected.len());
    for (request, chunk) in requests.iter().zip(expected) {
        let body: Value = request.body_json().unwrap();
        let prompt = body["messages"][1]["content"].as_str().unwrap();
        assert!(prompt.ends_with(&format!("Input Text: \"{chunk}\"\n")));
    }
}

#[tokio::test]
async fn ollama_provider_failure_is_an_error() {
    let server = MockServer::start().await;
    let channel = channel("ollama", &server.uri(), None);
    let client = LlmClient::new(&channel, |_| panic!("Unexpected credential lookup")).unwrap();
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
        ollama_reply(enrichment()).set_delay(Duration::from_secs(3)),
    )
    .await;

    let error = enrich(&client).await.unwrap_err();
    let causes = format!("{error:#}");
    assert!(causes.contains("timed out"), "{causes}");
    only_request(&server).await;
}
