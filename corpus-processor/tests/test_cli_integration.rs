use assert_cmd::cargo::cargo_bin_cmd;
use predicates::prelude::*;
use std::fs;
use std::path::Path;
use tempfile::tempdir;

// Note: Tests for "missing QDRANT_URL" scenarios were removed because
// config.yaml (now required for qdrant commands) always provides a URL fallback.

#[test]
fn test_cli_help() {
    let mut cmd = cargo_bin_cmd!("corpus-processor");
    cmd.arg("--help");

    cmd.assert()
        .success()
        .stdout(predicate::str::contains(
            "Process dialect corpus data for RAG",
        ))
        .stdout(predicate::str::contains("process"))
        .stdout(predicate::str::contains("upload"));
}

#[test]
fn test_cli_list_dialects() {
    let directory = tempdir().unwrap();
    let mut cmd = cargo_bin_cmd!("corpus-processor");
    cmd.current_dir(directory.path()).arg("list");

    cmd.assert()
        .success()
        .stdout(predicate::str::contains("Available languages and dialects"))
        .stdout(predicate::str::contains("Spanish"))
        .stdout(predicate::str::contains("Arabic"))
        .stdout(predicate::str::contains("French"));
}

#[test]
fn test_cli_process_missing_required_args() {
    let mut cmd = cargo_bin_cmd!("corpus-processor");
    cmd.arg("process");

    cmd.assert()
        .failure()
        .stderr(predicate::str::contains("required"));
}

#[test]
fn test_cli_process_missing_language() {
    let mut cmd = cargo_bin_cmd!("corpus-processor");
    cmd.args(["process", "--dialect", "egyptian", "--input", "./test"]);

    cmd.assert()
        .failure()
        .stderr(predicate::str::contains("language"));
}

#[test]
fn test_cli_process_missing_dialect() {
    let mut cmd = cargo_bin_cmd!("corpus-processor");
    cmd.args(["process", "--language", "arabic", "--input", "./test"]);

    cmd.assert()
        .failure()
        .stderr(predicate::str::contains("dialect"));
}

#[test]
fn test_cli_process_missing_input() {
    let mut cmd = cargo_bin_cmd!("corpus-processor");
    cmd.args(["process", "--language", "arabic", "--dialect", "egyptian"]);

    cmd.assert()
        .failure()
        .stderr(predicate::str::contains("input"));
}

#[test]
fn test_cli_process_invalid_dialect() {
    let temp_dir = tempdir().unwrap();
    let input_file = temp_dir.path().join("test.txt");
    fs::write(&input_file, "test content").unwrap();

    let mut cmd = cargo_bin_cmd!("corpus-processor");
    cmd.args([
        "process",
        "--language",
        "arabic",
        "--dialect",
        "invalid_dialect",
        "--input",
        input_file.to_str().unwrap(),
    ]);

    cmd.assert()
        .failure()
        .stderr(predicate::str::contains("Invalid dialect"));
}

#[test]
fn test_cli_process_nonexistent_input() {
    let config = Path::new(env!("CARGO_MANIFEST_DIR")).join("../config.ollama.yaml");
    let mut cmd = cargo_bin_cmd!("corpus-processor");
    let directory = tempdir().unwrap();
    cmd.current_dir(directory.path()).args([
        "process",
        "--language",
        "arabic",
        "--dialect",
        "arabic_egyptian",
        "--input",
        "./nonexistent_path",
        "--config",
        config.to_str().unwrap(),
    ]);

    cmd.assert().failure().stderr(predicate::str::contains(
        "Failed to inspect input ./nonexistent_path",
    ));
    assert!(!directory.path().join("output").exists());
}

#[test]
fn process_defaults_to_working_directory_configuration() {
    let directory = tempdir().unwrap();
    fs::write(
        directory.path().join("config.yaml"),
        r#"llm:
  default_provider: local
  providers:
    local:
      driver: ollama
      model: test-tagger
"#,
    )
    .unwrap();

    let mut cmd = cargo_bin_cmd!("corpus-processor");
    cmd.current_dir(directory.path()).args([
        "process",
        "--language",
        "arabic",
        "--dialect",
        "arabic_egyptian",
        "--input",
        "./test.txt",
        "--llm-base-url",
        "http://localhost?query",
    ]);
    cmd.assert()
        .failure()
        .stderr(predicate::str::contains("Invalid --llm-base-url override"));
    assert!(!directory.path().join("output").exists());
}

#[test]
fn test_cli_upload_missing_input() {
    let mut cmd = cargo_bin_cmd!("corpus-processor");
    cmd.arg("upload");

    cmd.assert()
        .failure()
        .stderr(predicate::str::contains("input"));
}
