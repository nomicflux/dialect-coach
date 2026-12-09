use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::{
    Router,
    body::{Body, Bytes},
    extract::State,
    response::Response,
    routing::post,
};
use dialect_coach_backend::agent_service::{
    AgentService,
    keyword_extraction::{ExtractedKeywords, KeywordExtractor},
    provider::{CompletionAgent, CompletionAgentError, CompletionOutcome, CompletionRequest},
    response::GenerateResponseParams,
};
use dialect_coach_backend::{
    embedding_service::TextEmbedder, qdrant_service::QdrantService, rag_config::RAGConfig,
};
use dialect_coach_shared::config::{ConfiguredVoice, DialectVoices, TtsVoices};
use dialect_coach_shared::{
    AgentResponse, AgentUsage, Dialect, Explained, Formality, Gender, LanguageOption, TeachingMode,
    UserGender, dialect_features,
};
use prost::Message;
use qdrant_client::qdrant::{
    HealthCheckReply, QueryPoints, QueryResponse, ScoredPoint, condition::ConditionOneOf,
    r#match::MatchValue, query, vector_input,
};
use rig::completion::Message as RigMessage;
use serde_json::{Value, json};
use tokio::net::TcpListener;
use tokio::sync::{Semaphore, watch};

const INPUT: &str = "¿Dónde está la bicicleta?";
const REPLY: &str = "Está a la vuelta.";
const PREVIOUS: &str = "¿Qué necesitas?";
const CORPUS_DIALECT: Dialect = Dialect::SpanishArgentinian;
const LEARNING: &str = r#"{"mistakes":[{"specific_mistake":"un bicicleta","correction":"una bicicleta","mistake_category":{"type":"grammar_error","context":"feminine noun"}}],"explained":[{"new_phrase":"vuelta","explanation":"turn"}],"exploratory":[{"point_to_try":"pretérito","instructions_for_use":"cuenta algo"}],"handled_errors":[{"error_form":"esta","correct_form":"está","handling":"corrected","error_category":{"type":"spelling_error","context":"accent"}}]}"#;
const TRANSLATION: &str =
    r#"{"translated":[{"translated_word":"bicycle","translated_to":"bicicleta"}]}"#;
const PRONUNCIATION: &str = r#"{"pronunciation_text":"ehtá a la vuelta"}"#;

/// Shared record of everything the fake services saw, plus gates that hold named work.
struct Lab {
    events: watch::Sender<Vec<String>>,
    gates: Mutex<HashMap<String, Arc<Semaphore>>>,
    requests: Mutex<Vec<Value>>,
    failing: Mutex<HashSet<String>>,
    malformed_replies: Mutex<usize>,
    keywords: Mutex<Vec<String>>,
    keyword_queries: Mutex<(usize, usize)>,
    echo: Mutex<bool>,
}

impl Lab {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            events: watch::Sender::new(Vec::new()),
            gates: Mutex::default(),
            requests: Mutex::default(),
            failing: Mutex::default(),
            malformed_replies: Mutex::new(0),
            keywords: Mutex::new(vec!["alfa".into(), "beta".into(), "gamma".into()]),
            keyword_queries: Mutex::new((0, 0)),
            echo: Mutex::new(false),
        })
    }

    fn set_keywords(&self, keywords: &[&str]) {
        *self.keywords.lock().unwrap() = keywords.iter().map(|k| k.to_string()).collect();
    }

    fn hold(&self, name: &str) {
        let gate = Arc::new(Semaphore::new(0));
        self.gates.lock().unwrap().insert(name.into(), gate);
    }

    fn release(&self, name: &str) {
        self.gates.lock().unwrap()[name].add_permits(Semaphore::MAX_PERMITS >> 4);
    }

    fn fail(&self, name: &str) {
        self.failing.lock().unwrap().insert(name.into());
    }

    fn fails(&self, name: &str) -> bool {
        self.failing.lock().unwrap().contains(name)
    }

    fn note(&self, event: String) {
        self.events.send_modify(|events| events.push(event));
    }

    fn saw(&self, event: &str) -> bool {
        self.events.borrow().iter().any(|seen| seen == event)
    }

    async fn wait_until(&self, what: &str, check: impl Fn(&[String]) -> bool) {
        let mut events = self.events.subscribe();
        let seen = events.wait_for(|events| check(events));
        tokio::time::timeout(Duration::from_secs(10), seen)
            .await
            .unwrap_or_else(|_| panic!("timed out waiting for {what}"))
            .unwrap();
    }

    async fn wait_for(&self, event: &str) {
        self.wait_until(event, |events| events.iter().any(|seen| seen == event))
            .await;
    }

    /// Records the start of `names[0]`, then waits on every held gate among `names`.
    async fn pass(&self, names: &[&str]) {
        self.note(format!("start:{}", names[0]));
        let gates: Vec<_> = {
            let gates = self.gates.lock().unwrap();
            names
                .iter()
                .filter_map(|name| gates.get(*name).cloned())
                .collect()
        };
        for gate in gates {
            gate.acquire().await.unwrap().forget();
        }
        self.note(format!("end:{}", names[0]));
    }

    fn record(&self, request: Value) {
        self.requests.lock().unwrap().push(request);
    }

    fn requests(&self, task: &str) -> Vec<Value> {
        let requests = self.requests.lock().unwrap();
        requests
            .iter()
            .filter(|r| r["task"] == task)
            .cloned()
            .collect()
    }

    fn sorted_requests(&self) -> Vec<Value> {
        let mut requests = self.requests.lock().unwrap().clone();
        requests.sort_by_key(|request| request.to_string());
        requests
    }

    fn reply_text(&self) -> String {
        let mut malformed = self.malformed_replies.lock().unwrap();
        if *malformed > 0 {
            *malformed -= 1;
            return "malformed JSON".into();
        }
        json!({ "response": REPLY }).to_string()
    }

    fn output(&self, task: &str, prompt: &str) -> String {
        if *self.echo.lock().unwrap() {
            return echo_output(task, prompt);
        }
        match task {
            "response" => self.reply_text(),
            "learning" => LEARNING.into(),
            "translation" => TRANSLATION.into(),
            "pronunciation" => PRONUNCIATION.into(),
            _ => panic!("Unexpected task {task}"),
        }
    }

    fn keyword_query_started(&self) {
        let mut counts = self.keyword_queries.lock().unwrap();
        counts.0 += 1;
        counts.1 = counts.1.max(counts.0);
    }

    fn keyword_query_finished(&self) {
        self.keyword_queries.lock().unwrap().0 -= 1;
    }
}

/// Outputs derived from each request's own input, so results show which turn produced them.
fn echo_output(task: &str, prompt: &str) -> String {
    let message = prompt.lines().nth(1).unwrap_or_default();
    match task {
        "response" => json!({ "response": format!("reply to {prompt}") }).to_string(),
        "learning" => json!({"mistakes": [{"specific_mistake": message, "correction": "x",
            "mistake_category": {"type": "grammar_error", "context": ""}}]})
        .to_string(),
        "translation" => {
            json!({"translated": [{"translated_word": message, "translated_to": "x"}]}).to_string()
        }
        "pronunciation" => {
            json!({ "pronunciation_text": prompt.split_once("\n\n").unwrap().1 }).to_string()
        }
        _ => panic!("Unexpected task {task}"),
    }
}

struct FakeAgent {
    model: &'static str,
    lab: Arc<Lab>,
}

fn fake_failure(task: &str) -> CompletionAgentError {
    CompletionAgentError::fatal(anyhow::anyhow!("{task} failed"))
}

fn request_record(task: &str, request: &CompletionRequest<'_>) -> Value {
    json!({
        "task": task,
        "preamble": request.preamble,
        "prompt": request.prompt,
        "history": format!("{:?}", request.history),
        "format": format!("{:?}", request.format),
        "max_tokens": request.max_tokens,
        "temperature": request.temperature,
    })
}

fn task_name(model: &'static str, prompt: &str) -> &'static str {
    if model == "learning" && prompt.starts_with("USER MESSAGE:") {
        "translation"
    } else {
        model
    }
}

#[async_trait::async_trait]
impl CompletionAgent for FakeAgent {
    fn provider(&self) -> &str {
        "fake"
    }

    fn model(&self) -> &str {
        self.model
    }

    async fn completion(
        &self,
        request: &CompletionRequest<'_>,
    ) -> Result<CompletionOutcome, CompletionAgentError> {
        let task = task_name(self.model, request.prompt);
        self.lab.record(request_record(task, request));
        self.lab
            .pass(&[task, &format!("{task}@{}", request.prompt)])
            .await;
        if self.lab.fails(task) {
            return Err(fake_failure(task));
        }
        Ok(CompletionOutcome {
            text: self.lab.output(task, request.prompt),
            input_tokens: 10,
            output_tokens: 5,
        })
    }

    async fn extract_keywords(&self, prompt: &str) -> anyhow::Result<ExtractedKeywords> {
        self.lab
            .record(json!({ "task": "keywords", "prompt": prompt }));
        self.lab.pass(&["keywords"]).await;
        anyhow::ensure!(!self.lab.fails("keywords"), "keywords failed");
        let keywords = self.lab.keywords.lock().unwrap().clone();
        Ok(ExtractedKeywords { keywords })
    }
}

struct FakeEmbedder(Arc<Lab>);

fn embedding_task(lab: &Lab, texts: &[String]) -> &'static str {
    if texts == [INPUT] {
        "embed:content"
    } else if texts == lab.keywords.lock().unwrap().as_slice() {
        "embed:keywords"
    } else {
        "embed:context"
    }
}

#[async_trait::async_trait]
impl TextEmbedder for FakeEmbedder {
    async fn embed_batch(&self, texts: Vec<String>) -> anyhow::Result<Vec<Vec<f32>>> {
        let task = embedding_task(&self.0, &texts);
        self.0.record(json!({ "task": task, "texts": texts }));
        self.0.pass(&[task, "embeddings"]).await;
        anyhow::ensure!(!self.0.fails(task), "{task} failed");
        Ok((0..texts.len())
            .map(|index| match task {
                "embed:content" => vec![0.1, 0.0],
                "embed:context" => vec![0.2, 0.0],
                _ => vec![index as f32 + 1.0, 1.0],
            })
            .collect())
    }
}

async fn serve(router: Router) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async { axum::serve(listener, router).await.unwrap() });
    url
}

fn grpc(message: impl Message) -> Response {
    let encoded = message.encode_to_vec();
    let mut frame = vec![0];
    frame.extend_from_slice(&(encoded.len() as u32).to_be_bytes());
    frame.extend(encoded);
    Response::builder()
        .header("content-type", "application/grpc")
        .header("grpc-status", "0")
        .body(Body::from(frame))
        .unwrap()
}

fn grpc_failure() -> Response {
    Response::builder()
        .header("content-type", "application/grpc")
        // InvalidArgument: qdrant-client's channel pool resends Internal/Unavailable once itself.
        .header("grpc-status", "3")
        .header("grpc-message", "query failed")
        .body(Body::empty())
        .unwrap()
}

/// Names a query by vector, filter scope, and (for keywords) keyword position.
fn query_name(request: &QueryPoints) -> String {
    let using = request.using.as_deref().unwrap();
    let primary = request.filter.as_ref().unwrap().must.len() == 2;
    let scope = if primary { "primary" } else { "secondary" };
    let query::Variant::Nearest(vector) = request.query.as_ref().unwrap().variant.as_ref().unwrap()
    else {
        panic!("Expected a nearest-neighbor query");
    };
    let vector_input::Variant::Dense(vector) = vector.variant.as_ref().unwrap() else {
        panic!("Expected dense embeddings");
    };
    let label = match using {
        "keyword" => format!("keyword{}", vector.data[0] as usize),
        other => other.to_string(),
    };
    format!("query:{scope}:{label}:limit{}", request.limit.unwrap())
}

fn point(content: String) -> ScoredPoint {
    ScoredPoint {
        score: 0.5,
        payload: [
            ("content".into(), content.into()),
            ("dialect".into(), CORPUS_DIALECT.id().into()),
            ("formality".into(), "Informal".into()),
        ]
        .into(),
        ..Default::default()
    }
}

async fn query_corpus(State(lab): State<Arc<Lab>>, bytes: Bytes) -> Response {
    let request = QueryPoints::decode(&bytes[5..]).unwrap();
    let name = query_name(&request);
    lab.record(json!({ "task": "query", "name": name }));
    hold_query(&lab, &name).await;
    if lab.fails(&name) {
        return grpc_failure();
    }
    query_response(&name, requested_dialect(&request))
}

/// Waits on the query's own gate and its group gate, counting active keyword queries.
async fn hold_query(lab: &Lab, name: &str) {
    let keyword = name.contains(":keyword");
    let group = if keyword {
        "keyword-queries"
    } else {
        "queries"
    };
    if keyword {
        lab.keyword_query_started();
    }
    lab.pass(&[name, group]).await;
    if keyword {
        lab.keyword_query_finished();
    }
}

/// The dialect the request filters on, as the real service's `must` conditions put it first.
fn requested_dialect(request: &QueryPoints) -> String {
    let condition = &request.filter.as_ref().unwrap().must[0];
    let Some(ConditionOneOf::Field(field)) = &condition.condition_one_of else {
        panic!("Expected a field condition");
    };
    let Some(MatchValue::Keyword(dialect)) = field.r#match.as_ref().unwrap().match_value.clone()
    else {
        panic!("Expected a keyword match");
    };
    dialect
}

/// The Argentinian Spanish coach is male-presenting, as the baseline expects.
fn voices() -> TtsVoices {
    TtsVoices::from([(
        Dialect::SpanishArgentinian,
        DialectVoices {
            elevenlabs: Some(ConfiguredVoice {
                name: "test-voice".into(),
                gender: Gender::MalePresenting,
            }),
            azure: None,
        },
    )])
}

fn query_response(name: &str, dialect: String) -> Response {
    let unique = name.replace("query:", "").replace(":limit", "-");
    let result = if dialect == CORPUS_DIALECT.id() {
        vec![point(unique), point("shared example".into())]
    } else {
        vec![]
    };
    grpc(QueryResponse {
        result,
        ..Default::default()
    })
}

async fn health() -> Response {
    grpc(HealthCheckReply {
        title: "fixture".into(),
        version: "1.19.0".into(),
        commit: None,
    })
}

async fn qdrant_fixture(lab: &Arc<Lab>) -> String {
    serve(
        Router::new()
            .route("/qdrant.Qdrant/HealthCheck", post(health))
            .route("/qdrant.Points/Query", post(query_corpus))
            .with_state(lab.clone()),
    )
    .await
}

fn fake_agent(lab: &Arc<Lab>, model: &'static str) -> Arc<dyn CompletionAgent> {
    let lab = lab.clone();
    Arc::new(FakeAgent { model, lab })
}

async fn service(lab: &Arc<Lab>) -> AgentService {
    let qdrant_url = qdrant_fixture(lab).await;
    let agent = |model| fake_agent(lab, model);
    AgentService {
        response_agent: agent("response"),
        learning_agent: agent("learning"),
        analysis_agent: agent("analysis"),
        planning_agent: agent("planning"),
        ocr_agent: agent("ocr"),
        pronunciation_agent: agent("pronunciation"),
        qdrant: Some(Arc::new(QdrantService::new(&qdrant_url, "").await.unwrap())),
        embeddings: Arc::new(FakeEmbedder(lab.clone())),
        keyword_extractor: Arc::new(KeywordExtractor::new(agent("keywords"))),
    }
}

struct Turn {
    mode: TeachingMode,
    input: &'static str,
    dialect: Dialect,
    history: Vec<RigMessage>,
    explained: Vec<Explained>,
    language_option: Option<LanguageOption>,
    rag: RAGConfig,
}

impl Turn {
    fn new(mode: TeachingMode) -> Self {
        Self {
            mode,
            input: INPUT,
            dialect: CORPUS_DIALECT,
            history: vec![RigMessage::user("Hola"), RigMessage::assistant(PREVIOUS)],
            explained: Vec::new(),
            language_option: None,
            rag: RAGConfig::default_config(),
        }
    }

    fn without_previous_reply(mut self) -> Self {
        self.history.pop();
        self
    }

    fn without_corpus(mut self, input: &'static str) -> Self {
        self.dialect = Dialect::SpanishMexican;
        self.input = input;
        self
    }

    fn at_item_threshold(mut self) -> Self {
        self.explained = (0..100)
            .map(|i| Explained::new(format!("item{i}"), "known".into()))
            .collect();
        self
    }

    fn params(&self) -> GenerateResponseParams<'_> {
        GenerateResponseParams {
            activity: None,
            user_message: self.input,
            dialect: dialect_features(self.dialect, &voices()),
            formality: Formality::Informal,
            teaching_mode: self.mode,
            conversation_history: &self.history,
            learning_goals: &[],
            rag_config: &self.rag,
            past_mistakes: &[],
            past_explained: &self.explained,
            past_translated: &[],
            past_exploratory: &[],
            user_gender: UserGender::NonBinary,
            language_option: &self.language_option,
            active_plan: None,
            language_level: Default::default(),
        }
    }
}

type TurnResult = (
    anyhow::Result<AgentResponse>,
    Vec<AgentUsage>,
    Vec<AgentUsage>,
);

async fn run(service: &AgentService, turn: &Turn, action: bool) -> TurnResult {
    // Boxed so test threads do not hold the whole turn future on their stack.
    if action {
        let (result, usage) = Box::pin(service.generate_response_for_action(&turn.params())).await;
        return (result, usage, Vec::new());
    }
    Box::pin(service.generate_response(&turn.params())).await
}

fn without_ids(value: Value) -> Value {
    match value {
        Value::Object(map) => map
            .into_iter()
            .filter(|(key, _)| key != "id")
            .map(|(key, value)| (key, without_ids(value)))
            .collect(),
        Value::Array(items) => items.into_iter().map(without_ids).collect(),
        other => other,
    }
}

fn usage_labels(usage: &[AgentUsage]) -> Vec<String> {
    usage
        .iter()
        .map(|u| format!("{}{}", u.model, if u.is_retry { " retry" } else { "" }))
        .collect()
}

async fn snapshot(case: &str, turn: Turn, action: bool, malformed: usize) -> Value {
    let lab = Lab::new();
    *lab.malformed_replies.lock().unwrap() = malformed;
    let service = service(&lab).await;
    let (result, response_usage, learning_usage) = run(&service, &turn, action).await;
    let result = match result {
        Ok(response) => without_ids(serde_json::to_value(response).unwrap()),
        Err(error) => format!("{error:#}").into(),
    };
    json!({
        "case": case,
        "result": result,
        "response_usage": usage_labels(&response_usage),
        "learning_usage": usage_labels(&learning_usage),
        "requests": lab.sorted_requests(),
    })
}

/// (case, turn, action reply, malformed replies) in the baseline fixture's order.
type BaselineCase = (&'static str, Turn, bool, usize);

fn baseline_cases() -> Vec<BaselineCase> {
    learning_mode_cases()
        .into_iter()
        .chain(guarded_cases())
        .collect()
}

fn learning_mode_cases() -> Vec<BaselineCase> {
    use TeachingMode::*;
    let case = |name, turn| (name, turn, false, 0);
    let threshold = |mode| Turn::new(mode).at_item_threshold();
    vec![
        case("corrective", Turn::new(Corrective)),
        ("corrective_retry", Turn::new(Corrective), false, 1),
        case("corrective_threshold", threshold(Corrective)),
        case("error_finding", Turn::new(ErrorFinding)),
    ]
}

fn guarded_cases() -> Vec<BaselineCase> {
    use TeachingMode::*;
    let case = |name, turn| (name, turn, false, 0);
    let no_previous = Turn::new(ErrorFinding).without_previous_reply();
    vec![
        case("error_finding_no_previous", no_previous),
        case("explanatory", Turn::new(Explanatory)),
        case(
            "explanatory_threshold",
            Turn::new(Explanatory).at_item_threshold(),
        ),
        case("story_teller", Turn::new(StoryTeller)),
        case("immersive", Turn::new(Immersive)),
        case("debug", Turn::new(Debug)),
        ("action", Turn::new(Corrective), true, 0),
        case("no_corpus", Turn::new(Corrective).without_corpus(INPUT)),
    ]
}

async fn all_snapshots() -> Value {
    let mut snapshots = Vec::new();
    for (case, turn, action, malformed) in baseline_cases() {
        snapshots.push(snapshot(case, turn, action, malformed).await);
    }
    Value::Array(snapshots)
}

/// The baseline was captured from the sequential implementation with these same fakes.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn completed_turns_match_the_sequential_baseline() {
    let expected: Value =
        serde_json::from_str(include_str!("fixtures/turn_baseline.json")).unwrap();
    let expected = expected.as_array().unwrap();
    let actual = all_snapshots().await;
    let actual = actual.as_array().unwrap();
    assert_eq!(actual.len(), expected.len());
    for (actual, expected) in actual.iter().zip(expected) {
        assert_eq!(actual, expected, "{}", expected["case"]);
    }
}

fn spawn_turn(service: &AgentService, turn: Turn) -> tokio::task::JoinHandle<TurnResult> {
    let service = service.clone();
    tokio::spawn(async move { run(&service, &turn, false).await })
}

async fn finish(turn: tokio::task::JoinHandle<TurnResult>) -> TurnResult {
    tokio::time::timeout(Duration::from_secs(10), turn)
        .await
        .expect("turn timed out")
        .unwrap()
}

async fn held_service(held: &[&str]) -> (Arc<Lab>, AgentService) {
    let lab = Lab::new();
    for name in held {
        lab.hold(name);
    }
    let service = service(&lab).await;
    (lab, service)
}

fn prompt_of(lab: &Lab, task: &str) -> String {
    lab.requests(task)[0]["prompt"]
        .as_str()
        .unwrap()
        .to_string()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn corrective_learning_and_translation_start_before_the_reply() {
    let held = ["response", "learning", "translation"];
    let (lab, service) = held_service(&held).await;
    let turn = spawn_turn(&service, Turn::new(TeachingMode::Corrective));
    wait_started(&lab, &held).await;
    lab.release("response");
    lab.wait_for("end:pronunciation").await;
    assert!(!turn.is_finished());
    lab.release("learning");
    lab.wait_for("end:learning").await;
    assert!(!turn.is_finished());
    lab.release("translation");
    let response = finish(turn).await.0.unwrap();
    assert_eq!(response.response, REPLY);
    assert_eq!(response.mistakes.unwrap()[0].0.correction, "una bicicleta");
    assert_eq!(response.translated.unwrap()[0].0.translated_to, "bicicleta");
    let pronunciation = response.pronunciation_text.unwrap();
    assert_eq!(pronunciation, "ehtá a la vuelta");
}

async fn wait_started(lab: &Lab, tasks: &[&str]) {
    for task in tasks {
        lab.wait_for(&format!("start:{task}")).await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn error_finding_learning_reads_the_previous_reply_while_the_new_one_is_pending() {
    let (lab, service) = held_service(&["response"]).await;
    let turn = spawn_turn(&service, Turn::new(TeachingMode::ErrorFinding));
    lab.wait_for("end:learning").await;
    assert!(!lab.saw("end:response"));
    let expected = format!("PREVIOUS ASSISTANT MESSAGE:\n{PREVIOUS}\n\n");
    assert!(prompt_of(&lab, "learning").starts_with(&expected));
    lab.release("response");
    let response = finish(turn).await.0.unwrap();
    assert_eq!(response.mistakes.unwrap()[0].0.correction, "está");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn error_finding_without_a_previous_reply_runs_no_learning_or_translation() {
    let (lab, service) = held_service(&[]).await;
    let turn = Turn::new(TeachingMode::ErrorFinding).without_previous_reply();
    let response = run(&service, &turn, false).await.0.unwrap();
    assert!(lab.requests("learning").is_empty());
    assert!(lab.requests("translation").is_empty());
    assert_eq!(lab.requests("pronunciation").len(), 1);
    assert!(response.mistakes.is_none());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn translation_starts_while_the_reply_is_pending() {
    use TeachingMode::*;
    for mode in [Corrective, Immersive, Explanatory, StoryTeller] {
        let (lab, service) = held_service(&["response"]).await;
        let turn = spawn_turn(&service, Turn::new(mode));
        lab.wait_for("end:translation").await;
        assert!(!lab.saw("end:response"), "{mode:?}");
        lab.release("response");
        assert!(finish(turn).await.0.is_ok(), "{mode:?}");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn reply_dependent_learning_starts_with_pronunciation_after_the_reply() {
    for mode in [TeachingMode::Explanatory, TeachingMode::StoryTeller] {
        let held = ["response", "learning", "pronunciation"];
        let (lab, service) = held_service(&held).await;
        let turn = spawn_turn(&service, Turn::new(mode));
        lab.wait_for("end:translation").await;
        lab.wait_for("start:response").await;
        assert!(!lab.saw("start:learning"), "{mode:?}");
        lab.release("response");
        lab.wait_for("start:learning").await;
        lab.wait_for("start:pronunciation").await;
        lab.release("learning");
        lab.release("pronunciation");
        assert!(finish(turn).await.0.is_ok(), "{mode:?}");
        let learning = prompt_of(&lab, "learning");
        assert!(learning.starts_with(&format!("ASSISTANT RESPONSE:\n{REPLY}\n\n")));
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn reply_parse_retry_repeats_only_the_reply() {
    for mode in [TeachingMode::Corrective, TeachingMode::Explanatory] {
        let (lab, service) = held_service(&[]).await;
        *lab.malformed_replies.lock().unwrap() = 1;
        let (result, response_usage, _) = run(&service, &Turn::new(mode), false).await;
        assert_eq!(result.unwrap().response, REPLY);
        assert_eq!(usage_labels(&response_usage), ["response", "response"]);
        assert_eq!(lab.requests("response").len(), 2);
        for task in ["learning", "translation", "pronunciation"] {
            assert_eq!(lab.requests(task).len(), 1, "{mode:?} {task}");
        }
        assert!(!prompt_of(&lab, "learning").contains("malformed JSON"));
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn reply_failure_wins_and_keeps_early_usage() {
    let (lab, service) = held_service(&[]).await;
    for task in ["response", "learning", "translation"] {
        lab.fail(task);
    }
    let turn = Turn::new(TeachingMode::Corrective);
    let (result, response_usage, learning_usage) = run(&service, &turn, false).await;
    assert!(format!("{:#}", result.unwrap_err()).contains("response failed"));
    assert_eq!(usage_labels(&response_usage), ["response"]);
    assert_eq!(usage_labels(&learning_usage), ["learning", "learning"]);
    assert!(lab.requests("pronunciation").is_empty());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn learning_failure_wins_over_translation_failure() {
    let (lab, service) = held_service(&[]).await;
    lab.fail("learning");
    lab.fail("translation");
    let turn = Turn::new(TeachingMode::Corrective);
    let (result, response_usage, learning_usage) = run(&service, &turn, false).await;
    assert!(format!("{:#}", result.unwrap_err()).contains("Failed to get learning items"));
    assert_eq!(usage_labels(&response_usage), ["response"]);
    let expected = ["learning", "learning", "pronunciation"];
    assert_eq!(usage_labels(&learning_usage), expected);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn pronunciation_failure_keeps_the_turn() {
    let (lab, service) = held_service(&[]).await;
    lab.fail("pronunciation");
    let turn = Turn::new(TeachingMode::Corrective);
    let response = run(&service, &turn, false).await.0.unwrap();
    assert_eq!(response.pronunciation_text, None);
    assert_eq!(response.mistakes.unwrap().len(), 1);
}

fn assert_own_result(result: TurnResult, input: &str) {
    let response = result.0.unwrap();
    assert_eq!(response.response, format!("reply to {input}"));
    assert_eq!(response.mistakes.unwrap()[0].0.specific_mistake, input);
    assert_eq!(response.translated.unwrap()[0].0.translated_word, input);
    let pronunciation = response.pronunciation_text.unwrap();
    assert_eq!(pronunciation, format!("reply to {input}"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn concurrent_turns_keep_their_own_results() {
    let (lab, service) = held_service(&["response@uno"]).await;
    *lab.echo.lock().unwrap() = true;
    let started =
        |n| move |events: &[String]| events.iter().filter(|e| *e == "start:response").count() == n;
    let first = spawn_turn(
        &service,
        Turn::new(TeachingMode::Corrective).without_corpus("uno"),
    );
    lab.wait_until("first reply", started(1)).await;
    let second = spawn_turn(
        &service,
        Turn::new(TeachingMode::Corrective).without_corpus("dos"),
    );
    assert_own_result(finish(second).await, "dos");
    assert!(!first.is_finished());
    lab.release("response@uno");
    assert_own_result(finish(first).await, "uno");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn dropping_a_turn_leaves_no_detached_work() {
    let held = ["response", "learning", "translation"];
    let (lab, service) = held_service(&held).await;
    let turn = spawn_turn(&service, Turn::new(TeachingMode::Corrective));
    wait_started(&lab, &held).await;
    turn.abort();
    assert!(turn.await.unwrap_err().is_cancelled());
    held.iter().for_each(|task| lab.release(task));
    for _ in 0..20 {
        tokio::task::yield_now().await;
    }
    for task in held {
        assert!(!lab.saw(&format!("end:{task}")), "{task}");
    }
    assert!(!lab.saw("start:pronunciation"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn keyword_extraction_and_embeddings_start_independently() {
    let (lab, service) = held_service(&["embed:content"]).await;
    let turn = spawn_turn(&service, Turn::new(TeachingMode::Corrective));
    lab.wait_for("end:keywords").await;
    assert!(!lab.saw("end:embed:content"));
    lab.release("embed:content");
    assert!(finish(turn).await.0.is_ok());

    let (lab, service) = held_service(&["keywords"]).await;
    let turn = spawn_turn(&service, Turn::new(TeachingMode::Corrective));
    lab.wait_for("end:embed:context").await;
    assert!(!lab.saw("start:embed:keywords"));
    lab.release("keywords");
    assert!(finish(turn).await.0.is_ok());
    assert_eq!(
        lab.requests("embed:keywords")[0]["texts"],
        json!(["alfa", "beta", "gamma"])
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn empty_or_failed_extraction_skips_keyword_work() {
    for failed in [false, true] {
        let (lab, service) = held_service(&[]).await;
        if failed {
            lab.fail("keywords");
        } else {
            lab.set_keywords(&[]);
        }
        let turn = Turn::new(TeachingMode::Corrective);
        assert!(run(&service, &turn, false).await.0.is_ok());
        assert!(lab.requests("embed:keywords").is_empty());
        assert_eq!(lab.requests("query").len(), 4);
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn disabled_qdrant_answers_without_retrieval() {
    let lab = Lab::new();
    let service = AgentService {
        qdrant: None,
        ..service(&lab).await
    };
    let turn = Turn::new(TeachingMode::Corrective);
    assert!(run(&service, &turn, false).await.0.is_ok());
    assert!(lab.requests("query").is_empty());
    assert!(lab.requests("embed:keywords").is_empty());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn secondary_queries_start_while_a_primary_query_is_pending() {
    let primary = "query:primary:content:limit5";
    let (lab, service) = held_service(&[primary]).await;
    let turn = spawn_turn(&service, Turn::new(TeachingMode::Corrective));
    for name in ["content:limit3", "context:limit3", "keyword1:limit3"] {
        lab.wait_for(&format!("end:query:secondary:{name}")).await;
    }
    assert!(!lab.saw(&format!("end:{primary}")));
    lab.release(primary);
    assert!(finish(turn).await.0.is_ok());
}

fn keyword_query_events(events: &[String], phase: &str) -> usize {
    let prefix = format!("{phase}:query:");
    events
        .iter()
        .filter(|event| event.starts_with(&prefix) && event.contains(":keyword"))
        .count()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn keyword_queries_overlap_within_the_request_budget() {
    let (lab, service) = held_service(&["keyword-queries"]).await;
    lab.set_keywords(&["alfa", "beta", "delta", "epsilon", "gamma"]);
    let turn = spawn_turn(&service, Turn::new(TeachingMode::Corrective));
    let four_started = |events: &[String]| keyword_query_events(events, "start") >= 4;
    lab.wait_until("four keyword queries", four_started).await;
    assert_eq!(keyword_query_events(&lab.events.borrow(), "start"), 4);
    assert_eq!(keyword_query_events(&lab.events.borrow(), "end"), 0);
    lab.release("keyword-queries");
    assert!(finish(turn).await.0.is_ok());
    assert_eq!(lab.keyword_queries.lock().unwrap().1, 4);
    let names: HashSet<_> = lab
        .requests("query")
        .into_iter()
        .map(|q| q["name"].clone())
        .collect();
    assert_eq!((lab.requests("query").len(), names.len()), (14, 14));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn reverse_completion_keeps_the_sequential_example_order() {
    let names = two_keyword_query_names();
    let held: Vec<_> = names.iter().map(String::as_str).collect();
    let (lab, service) = held_service(&held).await;
    lab.set_keywords(&["alfa", "beta"]);
    let turn = spawn_turn(&service, Turn::new(TeachingMode::Corrective));
    for name in &names {
        lab.wait_for(&format!("start:{name}")).await;
    }
    for name in names.iter().rev() {
        lab.release(name);
        lab.wait_for(&format!("end:{name}")).await;
    }
    assert!(finish(turn).await.0.is_ok());
    assert_sequential_example_order(lab.requests("response")[0]["history"].as_str().unwrap());
}

/// Every query of a two-keyword retrieval, in the sequential merge order.
fn two_keyword_query_names() -> Vec<String> {
    let sources = ["content", "context", "keyword1", "keyword2"];
    let scopes = [("primary", 5), ("secondary", 3)];
    let name = |(scope, limit), source| format!("query:{scope}:{source}:limit{limit}");
    scopes
        .iter()
        .flat_map(|scope| sources.map(|source| name(*scope, source)))
        .collect()
}

/// Asserts the reply history lists examples as the sequential merge did, deduplicated.
fn assert_sequential_example_order(history: &str) {
    let sources = ["content", "context", "keyword1", "keyword2"];
    let primary = sources.map(|source| format!("primary:{source}-5"));
    let secondary = sources.map(|source| format!("secondary:{source}-3"));
    let mut expected: Vec<String> = primary.into();
    expected.insert(1, "shared example".into());
    expected.extend(secondary);
    let positions: Vec<_> = expected
        .iter()
        .map(|doc| history.find(doc).unwrap())
        .collect();
    assert!(positions.is_sorted(), "{history}");
    assert_eq!(history.matches("shared example").count(), 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_failed_query_returns_its_error_without_repeating_other_queries() {
    let (lab, service) = held_service(&[]).await;
    lab.fail("query:primary:keyword2:limit5");
    let (result, _, _) = run(&service, &Turn::new(TeachingMode::Corrective), false).await;
    let error = format!("{:#}", result.unwrap_err());
    assert!(error.contains("Failed to search keyword vector") && error.contains("(limit: 5)"));
    let names: HashSet<_> = lab
        .requests("query")
        .into_iter()
        .map(|q| q["name"].clone())
        .collect();
    assert_eq!((lab.requests("query").len(), names.len()), (10, 10));
    assert!(lab.requests("response").is_empty());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn primary_query_errors_win_regardless_of_completion_order() {
    let primary = "query:primary:content:limit5";
    let (lab, service) = held_service(&[primary]).await;
    lab.fail(primary);
    lab.fail("query:secondary:content:limit3");
    let turn = spawn_turn(&service, Turn::new(TeachingMode::Corrective));
    lab.wait_for("end:query:secondary:content:limit3").await;
    lab.release(primary);
    let error = format!("{:#}", finish(turn).await.0.unwrap_err());
    assert!(error.contains("Failed to search content vector") && error.contains("(limit: 5)"));
    assert!(lab.requests("response").is_empty());
}
