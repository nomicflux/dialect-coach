pub mod prompt;

use crate::agent_service::retry;
use crate::agent_service::util::{GenerationConfig, normalize_yaml_response};
use anyhow::{Context, Result};
use dialect_coach_shared::Dialect;
use dialect_coach_shared::models::plan::import::SimpleImportLanguagePlan;

use crate::agent_service::ocr::OcrService;
use crate::agent_service::provider::{CompletionAgent, CompletionFormat, CompletionRequest};
use std::sync::Arc;

pub struct PlanGenerator {
    agent: Arc<dyn CompletionAgent>,
    ocr_agent: Arc<dyn CompletionAgent>,
}

impl PlanGenerator {
    pub fn new(agent: Arc<dyn CompletionAgent>, ocr_agent: Arc<dyn CompletionAgent>) -> Self {
        Self { agent, ocr_agent }
    }

    pub async fn generate_plan_from_images(
        &self,
        images: &[Vec<u8>],
        dialect: Dialect,
    ) -> Result<SimpleImportLanguagePlan> {
        let text = OcrService::transcribe_images(images, self.ocr_agent.as_ref())
            .await
            .context("Failed to transcribe images")?;
        self.generate_plan(&text, dialect).await
    }

    pub async fn generate_plan(
        &self,
        text: &str,
        dialect: Dialect,
    ) -> Result<SimpleImportLanguagePlan> {
        let system_prompt = prompt::build_planning_system_prompt_yaml(dialect);
        let user_prompt = prompt::build_planning_user_prompt_yaml(text);
        let request = CompletionRequest {
            format: plan_format(dialect),
            preamble: &system_prompt,
            prompt: &user_prompt,
            history: &[],
            max_tokens: PLAN_CONFIG.max_tokens,
            temperature: PLAN_CONFIG.temperature,
        };

        // Step 1: Initial (standard) completion call
        let response = self.initial_plan_response(&request).await?;

        // Step 2: Try parsing
        match try_parse_plan_output_yaml(&response) {
            Ok(plan) => {
                log_plan("Plan generation successful", &plan);
                Ok(plan)
            }
            // Step 3: On parse failure, enter tracked retry loop with feedback
            Err(e) => self.retry_plan(&e, &request).await,
        }
    }

    async fn initial_plan_response(&self, request: &CompletionRequest<'_>) -> Result<String> {
        let (result, _) = retry::retry_completion_call(self.agent.as_ref(), request, 3).await;
        result.context("Failed to generate plan after initial retries")
    }

    async fn retry_plan(
        &self,
        error: &anyhow::Error,
        request: &CompletionRequest<'_>,
    ) -> Result<SimpleImportLanguagePlan> {
        let error_msg = error.to_string();
        log_plan_parse_failure(&error_msg);
        let retry_ctx = retry::RetryContext {
            agent: self.agent.clone(),
        };
        let retry_params = retry::RetryPromptParams {
            format: request.format.clone(),
            original_preamble: request.preamble,
            error_message: &error_msg,
            prompt: request.prompt,
            preamble_builder: &build_retry_planning_preamble_yaml,
        };
        let (plan, _) = retry_ctx
            .retry_with_error_feedback_tracked(
                &retry_params,
                &[],
                &PLAN_CONFIG,
                &try_parse_plan_output_yaml,
                &|plan| log_plan("Retry plan generation successful", plan),
            )
            .await
            .inspect_err(|e| log_plan_failure(request.preamble, e))?;
        Ok(plan)
    }
}

const PLAN_CONFIG: GenerationConfig = GenerationConfig {
    max_tokens: 4096,
    temperature: 0.1,
};

fn log_plan(label: &str, plan: &SimpleImportLanguagePlan) {
    tracing::info!(
        "{}: '{}' ({} steps) for dialect {:?}",
        label,
        plan.title,
        plan.steps.len(),
        plan.dialect
    );
}

fn log_plan_parse_failure(error_msg: &str) {
    tracing::warn!(
        "Plan parsing failed, entering feedback loop. Error: {}",
        error_msg
    );
}

fn log_plan_failure(preamble: &str, error: &anyhow::Error) {
    tracing::error!(
        "Plan generation failed after feedback loop.\nPREAMBLE:\n{}\n\nERROR:\n{:?}",
        preamble,
        error
    );
}

fn plan_item_schema() -> schemars::Schema {
    schemars::json_schema!({
        "anyOf": [
            {
                "type": "object",
                "properties": {"vocab": {"type": "string"}, "translation": {"type": "string"}},
                "required": ["vocab", "translation"],
                "additionalProperties": false
            },
            {
                "type": "object",
                "properties": {"grammar": {"type": "string"}, "explanation": {"type": "string"}},
                "required": ["grammar", "explanation"],
                "additionalProperties": false
            }
        ]
    })
}

fn learning_step_schema() -> schemars::Schema {
    schemars::json_schema!({
        "type": "object",
        "properties": {
            "title": {"type": "string", "minLength": 1},
            "instructions": {"type": "string"},
            "learning_content": {"type": "array", "minItems": 1, "maxItems": 10, "items": plan_item_schema()}
        },
        "required": ["title", "instructions", "learning_content"],
        "additionalProperties": false
    })
}

fn review_step_schema() -> schemars::Schema {
    schemars::json_schema!({
        "type": "object",
        "properties": {
            "title": {"type": "string", "minLength": 1},
            "instructions": {"type": "string"},
            "review_steps": {"type": "array", "minItems": 1, "items": {"type": "string"}}
        },
        "required": ["title", "instructions", "review_steps"],
        "additionalProperties": false
    })
}

fn plan_format(dialect: Dialect) -> CompletionFormat {
    // JSON is a YAML subset, so structured completions use the same import parser.
    CompletionFormat::Structured(schemars::json_schema!({
        "type": "object",
        "properties": {
            "title": {"type": "string", "minLength": 1},
            "dialect": {"const": dialect.id()},
            "description": {"type": "string"},
            "steps": {
                "type": "array", "minItems": 1,
                "items": {"anyOf": [learning_step_schema(), review_step_schema()]}
            }
        },
        "required": ["title", "dialect", "steps"],
        "additionalProperties": false
    }))
}
pub fn try_parse_plan_output_yaml(response: &str) -> Result<SimpleImportLanguagePlan> {
    let normalized = normalize_yaml_response(response);
    serde_yaml::from_str(&normalized).context("Failed to parse generated plan YAML")
}

pub fn build_retry_planning_preamble_yaml(original: &str, error: &str) -> String {
    retry::build_retry_preamble(
        original,
        error,
        "return valid YAML with correct indentation and no markdown fencing.",
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent_service::provider::{CompletionAgent, CompletionRequest};
    use async_trait::async_trait;
    use dialect_coach_shared::Dialect;
    use std::sync::Arc;

    struct MockAgent;

    use crate::agent_service::provider::{CompletionAgentError, CompletionOutcome};

    #[async_trait]
    impl CompletionAgent for MockAgent {
        fn provider(&self) -> &'static str {
            "mock"
        }
        fn model(&self) -> &'static str {
            "mock-model"
        }
        async fn completion(
            &self,
            _request: &CompletionRequest<'_>,
        ) -> Result<CompletionOutcome, CompletionAgentError> {
            Ok(CompletionOutcome {
                text: r#"
title: "Test Plan"
dialect: "spanish_mexican"
steps:
  - title: "Step 1"
    instructions: "Learn vocab"
    learning_content:
      - vocab: "hola"
        translation: "hello"
"#
                .to_string(),
                input_tokens: 10,
                output_tokens: 10,
            })
        }
    }

    #[tokio::test]
    async fn test_generator_flow() {
        // Create a mock agent that returns a valid JSON plan
        let mock_agent = Arc::new(MockAgent);
        let generator = PlanGenerator::new(mock_agent.clone(), mock_agent);

        // Verify public API
        let plan = generator
            .generate_plan("some text", Dialect::SpanishMexican)
            .await
            .unwrap();

        // Asset plan content from mock
        assert_eq!(plan.title, "Test Plan");
        assert_eq!(plan.dialect, Dialect::SpanishMexican);
        assert_eq!(plan.steps.len(), 1);

        let step = &plan.steps[0];
        if let Some(items) = &step.learning_content {
            let item = &items[0];
            assert_eq!(item.vocab.as_deref(), Some("hola"));
            assert_eq!(item.translation.as_deref(), Some("hello"));
        } else {
            panic!("Expected learning content");
        }

        // Verify prompt logic
        let sys = prompt::build_planning_system_prompt_yaml(Dialect::SpanishMexican);
        assert!(sys.contains("CURRICULUM DESIGNER"));

        let usr = prompt::build_planning_user_prompt_yaml("input text");
        assert!(usr.contains("input text"));
    }

    #[test]
    fn test_try_parse_plan_output_yaml_valid() {
        let yaml = r#"
title: "Test Plan"
dialect: "spanish_mexican"
steps:
  - title: "Step 1"
    instructions: "Do this"
    learning_content:
      - vocab: "hola"
        translation: "hello"
"#;
        let plan = try_parse_plan_output_yaml(yaml).unwrap();
        assert_eq!(plan.title, "Test Plan");
        assert_eq!(plan.steps.len(), 1);
    }

    #[test]
    fn test_try_parse_plan_output_yaml_fenced() {
        let yaml = r#"
```yaml
title: "Test Plan"
dialect: "spanish_mexican"
steps: []
```
"#;
        let plan = try_parse_plan_output_yaml(yaml).unwrap();
        assert_eq!(plan.title, "Test Plan");
    }

    #[test]
    fn test_try_parse_plan_output_yaml_invalid() {
        let yaml = "invalid: : yaml";
        assert!(try_parse_plan_output_yaml(yaml).is_err());
    }

    #[test]
    fn test_build_retry_planning_preamble_yaml() {
        let original = "Original Preamble";
        let error = "some error";
        let preamble = build_retry_planning_preamble_yaml(original, error);
        assert!(preamble.contains(original));
        assert!(preamble.contains("YOUR PREVIOUS OUTPUT FAILED"));
        assert!(preamble.contains("valid YAML"));
    }
}
