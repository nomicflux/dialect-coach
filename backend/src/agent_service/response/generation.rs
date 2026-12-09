use super::*;
use crate::agent_service::pronunciation::{
    PronunciationAgent, PronunciationAgentOutput, PronunciationAgentParams,
};
use crate::agent_service::translation::{
    TranslationAgent, TranslationAgentOutput, TranslationAgentParams,
};
use anyhow::{Context, Result};
use dialect_coach_shared::{AgentResponse, AgentUsage, PastLearningItems};
use rig::completion::Message as RigMessage;

use dialect_coach_shared::DialectDocument;

use super::config::{temperature_for_mode, tokens_per_mode};
use super::examples::build_conversation_history_with_examples;
use super::parsing::{
    apply_learning_output, build_simple_completion_request, log_response_success,
    sanitize_simple_json_response, try_parse_response,
};
use super::system_content::build_system_content;

use crate::agent_service::learning::{
    LearningAgent, LearningAgentOutput, LearningAgentParams, LearningTarget,
};
use crate::agent_service::provider::{CompletionFormat, CompletionRequest};
use crate::agent_service::retry::{
    RetryContext, RetryPromptParams, build_retry_response_preamble, retry_completion_call,
};
use crate::agent_service::util::{GenerationConfig, contains_illegal_characters};

/// A stage's outcome together with the usage its requests returned.
type Stage<T> = (Result<T>, Vec<AgentUsage>);

/// The turn result, its reply usage, and its learning/translation/pronunciation usage.
type TurnOutcome = (Result<AgentResponse>, Vec<AgentUsage>, Vec<AgentUsage>);

/// When this turn's learning request can start.
#[derive(Debug, PartialEq)]
enum LearningSchedule<'a> {
    Skip,
    Independent(LearningTarget<'a>),
    AfterReply,
}

impl<'a> LearningSchedule<'a> {
    fn independent_target(&self) -> Option<LearningTarget<'a>> {
        match self {
            Self::Independent(target) => Some(*target),
            Self::Skip | Self::AfterReply => None,
        }
    }

    /// Picks the learning result this schedule produced.
    fn applicable<T>(&self, early: T, late: T) -> T {
        match self {
            Self::AfterReply => late,
            Self::Skip | Self::Independent(_) => early,
        }
    }
}

#[derive(Debug, PartialEq)]
struct TurnSchedule<'a> {
    learning: LearningSchedule<'a>,
    attach_items: bool,
    translate: bool,
}

/// The accepted reply, then the reply-dependent learning and pronunciation stages.
struct ReplyBranch(
    Stage<AgentResponse>,
    Stage<LearningAgentOutput>,
    Stage<PronunciationAgentOutput>,
);

impl ReplyBranch {
    fn without_follow_up(reply: Stage<AgentResponse>) -> Self {
        Self(
            reply,
            (Ok(LearningAgentOutput::empty()), Vec::new()),
            (Ok(PronunciationAgentOutput::empty()), Vec::new()),
        )
    }
}

impl ResponseContext {
    async fn generate_pronunciation_content(
        &self,
        params: &GenerateResponseParams<'_>,
        response_text: &str,
    ) -> (Result<PronunciationAgentOutput>, Vec<AgentUsage>) {
        let agent = PronunciationAgent::new(self.pronunciation_agent.clone());
        let pron_params = PronunciationAgentParams {
            response_text,
            dialect: params.dialect.dialect,
            language_option: params.language_option,
        };
        agent.generate_pronunciation(&pron_params).await
    }

    async fn generate_learning_content(
        &self,
        params: &GenerateResponseParams<'_>,
        target: Option<LearningTarget<'_>>,
    ) -> (Result<LearningAgentOutput>, Vec<AgentUsage>) {
        let Some(target) = target else {
            return (Ok(LearningAgentOutput::empty()), Vec::new());
        };
        let learning_agent = LearningAgent::new(self.learning_agent.clone());
        let learning_params = build_learning_params(params, target);
        learning_agent
            .generate_learning_items(&learning_params)
            .await
    }

    async fn generate_translation_content(
        &self,
        params: &GenerateResponseParams<'_>,
        translate: bool,
    ) -> (Result<TranslationAgentOutput>, Vec<AgentUsage>) {
        if !translate {
            return (Ok(TranslationAgentOutput::empty()), Vec::new());
        }
        let translation_agent = TranslationAgent::new(self.learning_agent.clone());
        translation_agent
            .generate_translations(&build_translation_params(params))
            .await
    }

    async fn handle_successful_completion(
        &self,
        response: String,
        usage: Vec<AgentUsage>,
        params: &GenerateResponseParams<'_>,
        request: &CompletionRequest<'_>,
    ) -> Stage<AgentResponse> {
        let parsed = self
            .handle_response_parsing(response, params, request)
            .await;
        accepted_reply(parsed, usage)
    }

    async fn handle_response_parsing(
        &self,
        response: String,
        params: &GenerateResponseParams<'_>,
        request: &CompletionRequest<'_>,
    ) -> Result<(AgentResponse, Vec<AgentUsage>)> {
        log_raw_response(params, &response);
        match try_parse_response(&response, params.dialect.dialect) {
            Ok(parsed) => handle_parse_success(params, parsed).map(|reply| (reply, Vec::new())),
            Err(e) => {
                self.handle_parse_failure_with_retry(params, request, &e.to_string())
                    .await
            }
        }
    }

    /// Repeats only the reply request, with the original request's settings and history.
    async fn handle_parse_failure_with_retry(
        &self,
        params: &GenerateResponseParams<'_>,
        request: &CompletionRequest<'_>,
        initial_error: &str,
    ) -> Result<(AgentResponse, Vec<AgentUsage>)> {
        let agent = self.response_agent.clone();
        RetryContext { agent }
            .retry_with_error_feedback_tracked(
                &reply_retry_prompt(request, initial_error),
                request.history,
                &reply_retry_config(request),
                &|response: &str| try_parse_response(response, params.dialect.dialect),
                &|parsed: &AgentResponse| log_response_success(params.dialect.dialect, parsed),
            )
            .await
    }

    pub async fn generate_response(
        &self,
        params: &GenerateResponseParams<'_>,
        skip_learning: bool,
    ) -> TurnOutcome {
        if let Err(e) = validate_user_message(params.user_message, params.dialect.dialect) {
            return (Err(e), Vec::new(), Vec::new());
        }
        let previous = previous_assistant_message(params.conversation_history);
        let schedule = turn_schedule(params.teaching_mode, skip_learning, previous.as_deref());
        let (reply, early_learning, translation) = tokio::join!(
            self.generate_reply_branch(params, &schedule.learning),
            self.generate_learning_content(params, schedule.learning.independent_target()),
            self.generate_translation_content(params, schedule.translate),
        );
        assemble_turn(&schedule, reply, early_learning, translation)
    }

    async fn generate_reply_branch(
        &self,
        params: &GenerateResponseParams<'_>,
        learning: &LearningSchedule<'_>,
    ) -> ReplyBranch {
        let reply = self.generate_reply(params).await;
        let text = match &reply.0 {
            Ok(response) => response.response.clone(),
            Err(_) => return ReplyBranch::without_follow_up(reply),
        };
        let target = (*learning == LearningSchedule::AfterReply)
            .then_some(LearningTarget::CurrentAssistant(&text));
        let (learning, pronunciation) = tokio::join!(
            self.generate_learning_content(params, target),
            self.generate_pronunciation_content(params, &text),
        );
        ReplyBranch(reply, learning, pronunciation)
    }

    async fn generate_reply(&self, params: &GenerateResponseParams<'_>) -> Stage<AgentResponse> {
        let (system_content, history_with_examples, _primary_examples, _secondary_examples) =
            match prepare_generation_context(self, params).await {
                Ok(context) => context,
                Err(e) => return (Err(e), Vec::new()),
            };
        let request = build_completion_request(params, &system_content, &history_with_examples);
        let (result, usage) = execute_provider_completion(self, &request).await;
        match result {
            Ok(response) => {
                self.handle_successful_completion(response, usage, params, &request)
                    .await
            }
            Err(e) => (Err(provider_failure(self, e)), usage),
        }
    }

    pub async fn generate_simple_response(
        &self,
        system_preamble: &str,
        prompt: &str,
        history: Vec<RigMessage>,
    ) -> Result<dialect_coach_shared::AgentResponse> {
        let request = build_simple_completion_request(system_preamble, prompt, &history);
        let (result, _) = retry_completion_call(self.response_agent.as_ref(), &request, 1).await;
        let text = result.context(format!(
            "Failed to get translation from provider {} model {}",
            self.response_agent.provider(),
            self.response_agent.model()
        ))?;
        let sanitized = sanitize_simple_json_response(&text)?;
        Ok(dialect_coach_shared::AgentResponse::from(sanitized))
    }
}

fn previous_assistant_message(conversation_history: &[RigMessage]) -> Option<String> {
    conversation_history
        .iter()
        .rev()
        .find(|m| matches!(m, RigMessage::Assistant { .. }))
        .map(crate::agent_service::util::get_message_text)
}

fn turn_schedule(
    mode: TeachingMode,
    skip_learning: bool,
    previous: Option<&str>,
) -> TurnSchedule<'_> {
    let attach_items = !skip_learning && (mode != TeachingMode::ErrorFinding || previous.is_some());
    TurnSchedule {
        learning: if attach_items {
            learning_schedule(mode, previous)
        } else {
            LearningSchedule::Skip
        },
        attach_items,
        translate: attach_items && mode != TeachingMode::Debug,
    }
}

fn learning_schedule(mode: TeachingMode, previous: Option<&str>) -> LearningSchedule<'_> {
    match (mode, previous) {
        (TeachingMode::Corrective, _) => {
            LearningSchedule::Independent(LearningTarget::LearnerMessage)
        }
        (TeachingMode::ErrorFinding, Some(previous)) => {
            LearningSchedule::Independent(LearningTarget::PreviousAssistant(previous))
        }
        (TeachingMode::Explanatory | TeachingMode::StoryTeller, _) => LearningSchedule::AfterReply,
        (TeachingMode::ErrorFinding | TeachingMode::Immersive | TeachingMode::Debug, _) => {
            LearningSchedule::Skip
        }
    }
}

fn assemble_turn(
    schedule: &TurnSchedule<'_>,
    ReplyBranch(reply, late_learning, pronunciation): ReplyBranch,
    early_learning: Stage<LearningAgentOutput>,
    (translation, translation_usage): Stage<TranslationAgentOutput>,
) -> TurnOutcome {
    let (reply, response_usage) = reply;
    let (pronunciation, pronunciation_usage) = pronunciation;
    let (learning, learning_usage) = schedule.learning.applicable(early_learning, late_learning);
    let usage = [learning_usage, translation_usage, pronunciation_usage].concat();
    let items = schedule
        .attach_items
        .then(|| merge_learning_results(learning, translation));
    let result = finish_turn(reply, items, pronunciation);
    (result, response_usage, usage)
}

fn finish_turn(
    reply: Result<AgentResponse>,
    items: Option<Result<LearningAgentOutput>>,
    pronunciation: Result<PronunciationAgentOutput>,
) -> Result<AgentResponse> {
    let mut response = reply?;
    if let Some(items) = items {
        let items =
            items.inspect_err(|e| tracing::error!(error = %e, "Post-response agents failed"))?;
        response = apply_learning_output(response, items);
    }
    apply_pronunciation_result(&mut response, pronunciation);
    Ok(response)
}

fn merge_learning_results(
    learning: Result<LearningAgentOutput>,
    translation: Result<TranslationAgentOutput>,
) -> Result<LearningAgentOutput> {
    Ok(merge_learning_outputs(learning?, translation?))
}

fn build_learning_params<'a>(
    params: &'a GenerateResponseParams<'_>,
    target: LearningTarget<'a>,
) -> LearningAgentParams<'a> {
    LearningAgentParams {
        user_message: params.user_message,
        target,
        dialect: params.dialect.dialect,
        formality: params.formality,
        teaching_mode: params.teaching_mode,
        past_mistakes: params.past_mistakes,
        past_explained: params.past_explained,
        past_translated: params.past_translated,
        past_exploratory: params.past_exploratory,
        language_option: params.language_option,
    }
}

fn build_translation_params<'a>(
    params: &'a GenerateResponseParams<'_>,
) -> TranslationAgentParams<'a> {
    TranslationAgentParams {
        user_message: params.user_message,
        dialect: params.dialect.dialect,
        formality: params.formality,
        past_translated: params.past_translated,
        language_option: params.language_option,
    }
}

fn accepted_reply(
    parsed: Result<(AgentResponse, Vec<AgentUsage>)>,
    usage: Vec<AgentUsage>,
) -> Stage<AgentResponse> {
    match parsed {
        Ok((reply, retry_usage)) => (Ok(reply), [usage, retry_usage].concat()),
        Err(e) => {
            log_processing_error(&e);
            (Err(e), usage)
        }
    }
}

fn log_raw_response(params: &GenerateResponseParams<'_>, response: &str) {
    tracing::debug!(
        dialect = %params.dialect.dialect.name(),
        "Raw provider response: {}",
        response
    );
}

fn log_processing_error(e: &anyhow::Error) {
    tracing::error!(
        error = %e,
        "Response processing failed after provider completion"
    );
}

fn handle_parse_success(
    params: &GenerateResponseParams<'_>,
    parsed_response: AgentResponse,
) -> Result<AgentResponse> {
    if contains_illegal_characters(&parsed_response.response) {
        tracing::error!(
            "Claude response contains illegal characters (null bytes or control chars)"
        );
        return Err(anyhow::anyhow!("Response contains illegal characters"));
    }
    log_response_success(params.dialect.dialect, &parsed_response);
    Ok(parsed_response)
}

/// The retry prompt, built from the original reply request.
fn reply_retry_prompt<'a>(
    request: &CompletionRequest<'a>,
    initial_error: &'a str,
) -> RetryPromptParams<'a, impl Fn(&str, &str) -> String> {
    RetryPromptParams {
        format: request.format.clone(),
        original_preamble: request.preamble,
        error_message: initial_error,
        prompt: request.prompt,
        preamble_builder: &build_retry_response_preamble,
    }
}

/// The retry generation settings, copied from the original reply request.
fn reply_retry_config(request: &CompletionRequest<'_>) -> GenerationConfig {
    GenerationConfig {
        max_tokens: request.max_tokens,
        temperature: request.temperature,
    }
}

fn apply_pronunciation_result(
    response: &mut dialect_coach_shared::AgentResponse,
    result: Result<PronunciationAgentOutput>,
) {
    match result {
        Ok(output) => response.pronunciation_text = output.pronunciation_text,
        Err(e) => tracing::error!(error = %e, "Pronunciation agent failed"),
    }
}

fn validate_user_message(message: &str, dialect: dialect_coach_shared::Dialect) -> Result<()> {
    if contains_illegal_characters(message) {
        tracing::error!(
            dialect = %dialect.name(),
            "User message contains illegal control characters; aborting response generation"
        );
        return Err(anyhow::anyhow!("User message contains illegal characters"));
    }
    Ok(())
}

type DocumentPair = (Vec<DialectDocument>, Vec<DialectDocument>);

async fn collect_logged_examples(
    ctx: &ResponseContext,
    params: &GenerateResponseParams<'_>,
) -> Result<DocumentPair> {
    ctx.collect_examples(
        params.user_message,
        params.conversation_history,
        params.dialect.clone(),
        params.formality,
        params.rag_config,
    )
    .await
    .map_err(|e| {
        tracing::error!(
            dialect = %params.dialect.dialect.name(),
            error = %e,
            "Failed to collect RAG examples for response generation"
        );
        e
    })
}

fn system_content_for(params: &GenerateResponseParams<'_>, has_examples: bool) -> String {
    let past_learning_items = PastLearningItems {
        mistakes: params.past_mistakes.to_vec(),
        explained: params.past_explained.to_vec(),
        translated: params.past_translated.to_vec(),
        exploratory: params.past_exploratory.to_vec(),
    };
    build_system_content(
        params.dialect.clone(),
        params.agent_gender,
        params.formality,
        params.teaching_mode,
        params.learning_goals,
        &past_learning_items,
        params.user_gender,
        params.language_option,
        &params.active_plan,
        params.language_level,
        params.activity,
        has_examples,
    )
}

async fn prepare_generation_context(
    ctx: &ResponseContext,
    params: &GenerateResponseParams<'_>,
) -> Result<(
    String,
    Vec<RigMessage>,
    Vec<DialectDocument>,
    Vec<DialectDocument>,
)> {
    let (primary_examples, secondary_examples) = collect_logged_examples(ctx, params).await?;
    let has_examples = !primary_examples.is_empty() || !secondary_examples.is_empty();
    let system_content = system_content_for(params, has_examples);
    tracing::debug!("System content sent to Claude:\n{}", system_content);
    let history_with_examples = build_conversation_history_with_examples(
        params.conversation_history,
        &primary_examples,
        &secondary_examples,
    );
    Ok((
        system_content,
        history_with_examples,
        primary_examples,
        secondary_examples,
    ))
}

fn build_completion_request<'a>(
    params: &'a GenerateResponseParams<'_>,
    system_content: &'a str,
    history_with_examples: &'a [RigMessage],
) -> CompletionRequest<'a> {
    CompletionRequest {
        format: response_format(),
        preamble: system_content,
        prompt: params.user_message,
        history: history_with_examples,
        max_tokens: tokens_per_mode(&params.teaching_mode),
        temperature: temperature_for_mode(&params.teaching_mode),
    }
}

fn response_format() -> CompletionFormat {
    CompletionFormat::JsonSchema(schemars::json_schema!({
        "type": "object",
        "properties": { "response": { "type": "string", "minLength": 1 } },
        "required": ["response"],
        "additionalProperties": false
    }))
}

async fn execute_provider_completion(
    ctx: &ResponseContext,
    request: &CompletionRequest<'_>,
) -> (Result<String>, Vec<AgentUsage>) {
    retry_completion_call(ctx.response_agent.as_ref(), request, 3).await
}

fn provider_failure(ctx: &ResponseContext, e: anyhow::Error) -> anyhow::Error {
    log_provider_error(ctx, &e);
    e.context(format!(
        "Failed to get completion from provider {} model {}",
        ctx.response_agent.provider(),
        ctx.response_agent.model()
    ))
}

fn log_provider_error(ctx: &ResponseContext, e: &anyhow::Error) {
    let provider = ctx.response_agent.provider();
    let model = ctx.response_agent.model();
    let error_text = format!("{}", e);
    tracing::error!(
        provider = %provider,
        model = %model,
        error = %error_text,
        "Provider completion failed before response parsing"
    );
}

fn merge_learning_outputs(
    learning: LearningAgentOutput,
    translation: TranslationAgentOutput,
) -> LearningAgentOutput {
    LearningAgentOutput {
        mistakes: learning.mistakes,
        explained: learning.explained,
        translated: translation.translated,
        exploratory: learning.exploratory,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use LearningSchedule::{AfterReply, Independent, Skip};
    use dialect_coach_shared::{Explained, Translated};

    fn schedule(learning: LearningSchedule<'_>, attach: bool, translate: bool) -> TurnSchedule<'_> {
        TurnSchedule {
            learning,
            attach_items: attach,
            translate,
        }
    }

    fn check(mode: TeachingMode, skip: bool, previous: Option<&str>, expected: TurnSchedule) {
        assert_eq!(turn_schedule(mode, skip, previous), expected, "{mode:?}");
    }

    #[test]
    fn test_turn_schedule_guards() {
        use TeachingMode::*;
        let previous = Some("antes");
        check(Corrective, true, previous, schedule(Skip, false, false));
        check(Debug, false, previous, schedule(Skip, true, false));
        check(Immersive, false, previous, schedule(Skip, true, true));
        check(ErrorFinding, false, None, schedule(Skip, false, false));
    }

    #[test]
    fn test_turn_schedule_learning_targets() {
        use LearningTarget::*;
        use TeachingMode::*;
        let learner = schedule(Independent(LearnerMessage), true, true);
        check(Corrective, false, None, learner);
        let previous = schedule(Independent(PreviousAssistant("antes")), true, true);
        check(ErrorFinding, false, Some("antes"), previous);
        let after_reply = || schedule(AfterReply, true, true);
        check(Explanatory, false, Some("antes"), after_reply());
        check(StoryTeller, false, None, after_reply());
    }

    #[test]
    fn test_applicable_learning_follows_schedule() {
        assert_eq!(AfterReply.applicable("early", "late"), "late");
        assert_eq!(Skip.applicable("early", "late"), "early");
        let learner = Independent(LearningTarget::LearnerMessage);
        assert_eq!(learner.applicable("early", "late"), "early");
    }

    fn usage(model: &str) -> AgentUsage {
        AgentUsage {
            timestamp: 0,
            input_tokens: 1,
            output_tokens: 1,
            is_retry: false,
            is_estimate: false,
            provider: "stub".into(),
            model: model.into(),
        }
    }

    #[test]
    fn test_accepted_reply_appends_retry_usage_or_keeps_initial_usage() {
        let reply = AgentResponse::from("Está".to_string());
        let accepted = accepted_reply(Ok((reply, vec![usage("retry")])), vec![usage("first")]);
        let models: Vec<_> = accepted.1.iter().map(|u| u.model.as_str()).collect();
        assert_eq!(models, ["first", "retry"]);
        let rejected = accepted_reply(Err(anyhow::anyhow!("bad")), vec![usage("first")]);
        assert!(rejected.0.is_err());
        assert_eq!(rejected.1.len(), 1);
    }

    fn reply_request() -> CompletionRequest<'static> {
        CompletionRequest {
            format: response_format(),
            preamble: "system",
            prompt: "hola",
            history: &[],
            max_tokens: 256,
            temperature: 0.7,
        }
    }

    #[test]
    fn test_reply_retry_prompt_copies_the_reply_request() {
        let request = reply_request();
        let prompt = reply_retry_prompt(&request, "bad");
        let copied = (
            prompt.original_preamble,
            prompt.prompt,
            prompt.error_message,
        );
        assert_eq!(copied, ("system", "hola", "bad"));
        let retry_preamble = (prompt.preamble_builder)("system", "bad");
        assert_eq!(
            retry_preamble,
            build_retry_response_preamble("system", "bad")
        );
    }

    #[test]
    fn test_reply_retry_config_copies_the_reply_request() {
        let config = reply_retry_config(&reply_request());
        assert_eq!((config.max_tokens, config.temperature), (256, 0.7));
    }

    #[test]
    fn test_previous_assistant_message_finds_latest_reply() {
        let history = [
            RigMessage::assistant("primero"),
            RigMessage::user("hola"),
            RigMessage::assistant("segundo"),
            RigMessage::user("otra vez"),
        ];
        assert_eq!(
            previous_assistant_message(&history).as_deref(),
            Some("segundo")
        );
        assert_eq!(previous_assistant_message(&history[1..2]), None);
    }

    fn learning() -> LearningAgentOutput {
        LearningAgentOutput {
            explained: vec![(Explained::new("vuelta".into(), "turn".into()), 0)],
            ..LearningAgentOutput::empty()
        }
    }

    fn translation() -> TranslationAgentOutput {
        TranslationAgentOutput {
            translated: vec![(Translated::new("bike".into(), "bici".into(), None), 0)],
        }
    }

    fn pronounced() -> Result<PronunciationAgentOutput> {
        Ok(PronunciationAgentOutput {
            pronunciation_text: Some("ehtá".into()),
        })
    }

    #[test]
    fn test_finish_turn_merges_items_and_pronunciation() {
        let items = merge_learning_results(Ok(learning()), Ok(translation()));
        let response =
            finish_turn(Ok("Está".to_string().into()), Some(items), pronounced()).unwrap();
        assert_eq!(response.explained.unwrap().len(), 1);
        assert_eq!(response.translated.unwrap()[0].0.translated_to, "bici");
        assert_eq!(response.pronunciation_text.as_deref(), Some("ehtá"));
    }

    #[test]
    fn test_finish_turn_without_items_leaves_them_unset() {
        let response = finish_turn(Ok("Está".to_string().into()), None, pronounced()).unwrap();
        assert!(response.mistakes.is_none() && response.translated.is_none());
    }

    #[test]
    fn test_finish_turn_error_precedence() {
        let failed = |name: &str| anyhow::anyhow!("{name} failed");
        let both = merge_learning_results(Err(failed("learning")), Err(failed("translation")));
        let reply_error = finish_turn(Err(failed("reply")), Some(both), pronounced());
        assert_eq!(reply_error.unwrap_err().to_string(), "reply failed");
        let both = merge_learning_results(Err(failed("learning")), Err(failed("translation")));
        let learning_error = finish_turn(Ok("Está".to_string().into()), Some(both), pronounced());
        assert_eq!(learning_error.unwrap_err().to_string(), "learning failed");
        let translation = merge_learning_results(Ok(learning()), Err(failed("translation")));
        let translation_error = finish_turn(
            Ok("Está".to_string().into()),
            Some(translation),
            pronounced(),
        );
        assert_eq!(
            translation_error.unwrap_err().to_string(),
            "translation failed"
        );
    }

    #[test]
    fn test_finish_turn_tolerates_pronunciation_failure() {
        let response = finish_turn(
            Ok("Está".to_string().into()),
            None,
            Err(anyhow::anyhow!("down")),
        );
        assert_eq!(response.unwrap().pronunciation_text, None);
    }
}
