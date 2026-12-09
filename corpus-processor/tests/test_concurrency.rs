use assert_cmd::cargo::cargo_bin_cmd;
use axum::{extract::State, routing::post, Json, Router};
use predicates::prelude::*;
use serde_json::{json, Value};
use std::fs;
use std::path::Path;
use std::sync::{
    atomic::{AtomicUsize, Ordering::SeqCst},
    Arc,
};
use std::time::Duration;
use tempfile::tempdir;
use tokio::net::TcpListener;

#[derive(Default)]
struct RequestCounts {
    current: AtomicUsize,
    peak: AtomicUsize,
    total: AtomicUsize,
}

async fn delayed_enrichment(State(counts): State<Arc<RequestCounts>>) -> Json<Value> {
    let current = counts.current.fetch_add(1, SeqCst) + 1;
    counts.peak.fetch_max(current, SeqCst);
    counts.total.fetch_add(1, SeqCst);
    tokio::time::sleep(Duration::from_millis(300)).await;
    counts.current.fetch_sub(1, SeqCst);

    let enrichment = json!({
        "formality": null, "intent": null, "emotion": null,
        "topics": [], "context_triggers": [], "keywords": [],
        "is_safe": true, "is_target_dialect": false
    });
    Json(json!({
        "model": "local-tagger", "created_at": "2026-01-01T00:00:00Z",
        "message": {
            "role": "assistant",
            "content": "",
            "tool_calls": [{"function": {"name": "submit", "arguments": enrichment}}]
        },
        "done": true, "done_reason": "stop"
    }))
}

async fn spawn_server(counts: &Arc<RequestCounts>) -> (String, tokio::task::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    let app = Router::new()
        .route("/api/chat", post(delayed_enrichment))
        .with_state(Arc::clone(counts));
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (endpoint, server)
}

fn process_command(
    input: &Path,
    output: &Path,
    endpoint: String,
    concurrency: Option<&str>,
    dry_run: bool,
) -> assert_cmd::Command {
    let config = Path::new(env!("CARGO_MANIFEST_DIR")).join("../config.ollama.yaml");
    let mut cmd = cargo_bin_cmd!("corpus-processor");
    cmd.args([
        "process",
        "--language",
        "japanese",
        "--dialect",
        "japanese_tokyo",
    ])
    .arg("--input")
    .arg(input)
    .arg("--output")
    .arg(output)
    .arg("--config")
    .arg(&config)
    .arg("--llm-base-url")
    .arg(endpoint)
    .timeout(Duration::from_secs(60));
    if let Some(limit) = concurrency {
        cmd.args(["--concurrency", limit]);
    }
    if dry_run {
        cmd.arg("--dry-run");
    }
    cmd
}

#[tokio::test(flavor = "multi_thread")]
async fn cli_honors_concurrency_in_dry_run_and_normal_processing() {
    for dry_run in [true, false] {
        for concurrency in [None, Some("2")] {
            let dir = tempdir().unwrap();
            let input = dir.path().join("sample.txt");
            fs::write(
                &input,
                "First chunk.\nSecond chunk.\nThird chunk.\nFourth chunk.",
            )
            .unwrap();
            let output = dir.path().join("output");
            let counts = Arc::new(RequestCounts::default());
            let (endpoint, server) = spawn_server(&counts).await;

            let mut cmd = process_command(&input, &output, endpoint, concurrency, dry_run);
            tokio::task::spawn_blocking(move || cmd.assert().success())
                .await
                .unwrap();

            server.abort();
            assert_eq!(counts.total.load(SeqCst), 4, "dry_run={dry_run}");
            let expected = if concurrency.is_none() { 1 } else { 2 };
            assert_eq!(counts.peak.load(SeqCst), expected, "dry_run={dry_run}");
        }
    }
}

#[test]
fn cli_rejects_zero_concurrency_before_config_loading() {
    let mut cmd = cargo_bin_cmd!("corpus-processor");
    cmd.args([
        "process",
        "--language",
        "japanese",
        "--dialect",
        "japanese_tokyo",
        "--input",
        "unused.txt",
        "--config",
        "unused.yaml",
        "--concurrency",
        "0",
    ])
    .assert()
    .failure()
    .stderr(predicate::str::contains("--concurrency"));
}
