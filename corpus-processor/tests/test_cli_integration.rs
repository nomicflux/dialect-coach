use assert_cmd::cargo::cargo_bin_cmd;
use dialect_coach_shared::{Dialect, Language};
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

    let assertion = cmd.assert().success();
    let output = std::str::from_utf8(&assertion.get_output().stdout).unwrap();
    assert!(output.starts_with("Available languages and dialects:"));
    for language in Language::all() {
        let id = serde_json::to_value(language).unwrap();
        let heading = format!("{} ({}):", language.name(), id.as_str().unwrap());
        let (_, listed) = output.split_once(&heading).unwrap();
        let (listed, _) = listed.split_once("\n\n").unwrap();
        for dialect in Dialect::all_dialects_for_language(language) {
            let entry = format!("  - {} ({})", dialect.name(), dialect.id());
            assert!(listed.lines().any(|line| line == entry), "{entry}");
        }
    }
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

const INVALID_CASES: [(&str, &str, &str); 3] = [
    (
        "Kiswahili",
        "swahili_nairobi",
        "Invalid language 'Kiswahili'",
    ),
    (
        "arabic",
        "invalid_dialect",
        "Invalid dialect 'invalid_dialect'",
    ),
    (
        "arabic",
        "japanese_tokyo",
        "Dialect 'japanese_tokyo' belongs to japanese, not 'arabic'",
    ),
];

fn invalid_stderr(directory: &Path, language: &str, dialect: &str, error: &str) -> String {
    let assertion = cargo_bin_cmd!("corpus-processor")
        .current_dir(directory)
        .args([
            "process",
            "--language",
            language,
            "--dialect",
            dialect,
            "--input",
            "missing.txt",
            "--config",
            "missing.yaml",
        ])
        .assert()
        .failure()
        .stderr(predicate::str::contains(error));
    String::from_utf8(assertion.get_output().stderr.clone()).unwrap()
}

fn assert_valid_choices(language: &str, stderr: &str) {
    if language == "arabic" {
        assert!(stderr.contains("Valid dialects for 'arabic':"));
        for dialect in Dialect::all_dialects_for_language(Language::Arabic) {
            assert!(stderr.contains(dialect.id()));
        }
    } else {
        assert!(stderr.contains("Valid languages:"));
        for language in Language::all() {
            let id = serde_json::to_value(language).unwrap();
            assert!(stderr.contains(id.as_str().unwrap()));
        }
    }
}

#[test]
fn invalid_language_and_dialect_fail_before_configuration_or_input() {
    let directory = tempdir().unwrap();
    for (language, dialect, error) in INVALID_CASES {
        let stderr = invalid_stderr(directory.path(), language, dialect, error);
        assert_valid_choices(language, &stderr);
        assert!(!directory.path().join("output").exists());
    }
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

const LOCAL_CONFIG: &str = r#"llm:
  default_provider: local
  providers:
    local:
      driver: ollama
      model: test-tagger
"#;

#[test]
fn process_defaults_to_working_directory_configuration() {
    let directory = tempdir().unwrap();
    fs::create_dir(directory.path().join("config")).unwrap();
    fs::write(directory.path().join("config/config.yaml"), LOCAL_CONFIG).unwrap();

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
