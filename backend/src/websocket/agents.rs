use rig::completion::{
    Message as RigMessage, message::AssistantContent, message::Text, message::UserContent,
};
use rig::one_or_many::OneOrMany;
use uuid::Uuid;

use dialect_coach_shared::config::TtsVoices;
use dialect_coach_shared::models::dialect::dialect_features;
use dialect_coach_shared::{
    AIActionRequest, AgentAnalysis, AgentResponse, AgentUsage, AgentUsageStats, ChatRequest,
    ConversationContext, Dialect, Gender, Message, MessageContent, MessageMetadata, UsageStats,
    UserGender, UserMessageWithContext,
};

use crate::rag_config::RAGConfig;

use super::{errors, user, user_state};
use crate::AppState;
use crate::agent_service::response::GenerateResponseParams;

pub fn convert_to_rig_message(message: &Message) -> RigMessage {
    match message.content.clone() {
        MessageContent::UserMessage { content } => RigMessage::User {
            content: OneOrMany::one(UserContent::Text(Text {
                text: content.clone(),
                additional_params: None,
            })),
        },
        MessageContent::AgentMessage { content } => RigMessage::Assistant {
            id: None,
            content: OneOrMany::one(AssistantContent::Text(Text {
                text: content.response.clone(),
                additional_params: None,
            })),
        },
    }
}

pub fn build_context_from_messages(messages: &[Message]) -> Vec<RigMessage> {
    messages.iter().map(convert_to_rig_message).collect()
}

pub fn create_agent_response_message(
    agent_response: AgentResponse,
    metadata: MessageMetadata,
    parent_id: Uuid,
) -> Message {
    Message::agent_message(agent_response, metadata, Some(parent_id))
}

pub fn handle_agent_success(parsed_msg: &Message, agent_response: AgentResponse) -> Message {
    create_agent_response_message(agent_response, parsed_msg.metadata.clone(), parsed_msg.id)
}

pub fn handle_agent_error(parsed_msg: &Message, error: anyhow::Error) -> Message {
    errors::create_error_message(
        format!("Error generating response: {}", error),
        parsed_msg.metadata.clone(),
    )
}

type AgentRun = (
    Result<AgentResponse, anyhow::Error>,
    Result<AgentAnalysis, anyhow::Error>,
    AgentUsageStats,
);

async fn handle_parallel_agents_success(
    state: &AppState,
    user_id: Uuid,
    usage_stats: UsageStats,
    response_result: Result<AgentResponse, anyhow::Error>,
    analysis_result: Result<AgentAnalysis, anyhow::Error>,
    agent_usage: &AgentUsageStats,
    now: i64,
) -> Result<AgentResponse, anyhow::Error> {
    match (response_result, analysis_result) {
        (Ok(mut agent_response), Ok(analysis)) => {
            agent_response.analysis = Some(analysis);
            user_state::update_and_save_usage(state, user_id, usage_stats, agent_usage, now).await;
            Ok(agent_response)
        }
        (Ok(agent_response), Err(e)) => {
            tracing::error!("Analysis agent failed: {}", e);
            user_state::update_and_save_usage(state, user_id, usage_stats, agent_usage, now).await;
            Ok(agent_response)
        }
        (Err(e), _) => {
            user_state::update_and_save_usage(state, user_id, usage_stats, agent_usage, now).await;
            Err(e)
        }
    }
}

fn has_learning_items(msg_with_context: &UserMessageWithContext) -> bool {
    !msg_with_context.past_mistakes.is_empty()
        || !msg_with_context.past_explained.is_empty()
        || !msg_with_context.past_translated.is_empty()
        || !msg_with_context.past_exploratory.is_empty()
}

fn build_response_params<'a>(
    user_text: &'a str,
    msg_with_context: &'a UserMessageWithContext,
    dialect: Dialect,
    history_vec: &'a [RigMessage],
    rag_config: &'a RAGConfig,
    voices: &TtsVoices,
) -> GenerateResponseParams<'a> {
    let formality = msg_with_context.message.metadata.formality;
    let teaching_mode = msg_with_context.message.metadata.teaching_mode;

    GenerateResponseParams {
        activity: crate::agent_service::response::PartnerActivity::from_context(
            msg_with_context.activity.as_ref(),
        ),
        user_message: user_text,
        dialect: dialect_features(dialect, voices),
        formality,
        teaching_mode,
        conversation_history: history_vec,
        learning_goals: &msg_with_context.learning_goals,
        rag_config,
        past_mistakes: &msg_with_context.past_mistakes,
        past_explained: &msg_with_context.past_explained,
        past_translated: &msg_with_context.past_translated,
        past_exploratory: &msg_with_context.past_exploratory,
        user_gender: msg_with_context.user_gender,
        language_option: &msg_with_context.language_option,
        active_plan: msg_with_context.active_plan.as_ref(),
        language_level: msg_with_context.language_level,
    }
}

fn log_learning_item_counts(msg_with_context: &UserMessageWithContext) {
    tracing::info!(
        "Running agents in parallel: {} mistakes, {} explained, {} translated, {} exploratory items",
        msg_with_context.past_mistakes.len(),
        msg_with_context.past_explained.len(),
        msg_with_context.past_translated.len(),
        msg_with_context.past_exploratory.len()
    );
}

async fn analyze_message(
    state: &AppState,
    msg_with_context: &UserMessageWithContext,
    dialect: Dialect,
    usage_stats: &UsageStats,
) -> (Result<AgentAnalysis, anyhow::Error>, Vec<AgentUsage>) {
    let user_text = msg_with_context.message.get_content();
    let activity_context = message_analysis_context(msg_with_context);
    state
        .agent
        .generate_analysis(crate::agent_service::analysis::AnalysisRequestParams {
            allowed: super::activity::check_analysis_quota(state, usage_stats).is_ok(),
            activity: activity_context.as_ref(),
            dialect,
            msg: &user_text,
            mistakes: &msg_with_context.past_mistakes,
            explained: &msg_with_context.past_explained,
            translated: &msg_with_context.past_translated,
            exploratory: &msg_with_context.past_exploratory,
            language_option: &msg_with_context.language_option,
        })
        .await
}

async fn run_response_and_analysis(
    state: &AppState,
    params: &GenerateResponseParams<'_>,
    msg_with_context: &UserMessageWithContext,
    dialect: Dialect,
    usage_stats: &UsageStats,
) -> AgentRun {
    let ((response_result, response_usage, learning_usage), (analysis_result, analysis_usage)) = tokio::join!(
        state.agent.generate_response(params),
        analyze_message(state, msg_with_context, dialect, usage_stats)
    );
    let agent_usage = AgentUsageStats {
        response_usage,
        learning_usage,
        analysis_usage,
    };
    (response_result, analysis_result, agent_usage)
}

async fn run_agents_with_analysis(
    state: &AppState,
    params: &GenerateResponseParams<'_>,
    msg_with_context: &UserMessageWithContext,
    dialect: Dialect,
    user_id: Uuid,
    usage_stats: UsageStats,
    now: i64,
) -> Result<AgentResponse, anyhow::Error> {
    // Use learning items from msg_with_context - frontend has already filtered by dialect
    log_learning_item_counts(msg_with_context);
    let (response_result, analysis_result, agent_usage) =
        run_response_and_analysis(state, params, msg_with_context, dialect, &usage_stats).await;

    handle_parallel_agents_success(
        state,
        user_id,
        usage_stats,
        response_result,
        analysis_result,
        &agent_usage,
        now,
    )
    .await
}

fn has_active_activity(msg_with_context: &UserMessageWithContext) -> bool {
    msg_with_context
        .activity
        .as_ref()
        .is_some_and(|a| a.snapshot.is_active())
}

fn validate_message_activity(msg_with_context: &UserMessageWithContext) -> anyhow::Result<()> {
    if let Some(activity) = &msg_with_context.activity {
        anyhow::ensure!(
            activity.branch_id == msg_with_context.active_branch_id,
            "Activity branch identity mismatch"
        );
        if activity.snapshot.is_active() {
            activity
                .dialogue(&msg_with_context.context_messages)
                .map_err(|e| anyhow::anyhow!(e))?;
        }
    }
    Ok(())
}

async fn check_message_rate_limits(
    state: &AppState,
    msg_with_context: &UserMessageWithContext,
    has_learning_items: bool,
) -> Result<UsageStats, anyhow::Error> {
    let teaching_mode = msg_with_context.message.metadata.teaching_mode;
    tracing::info!(
        "run_agents_parallel: has_learning_items={}, teaching_mode={:?}, past_mistakes={}, past_explained={}, past_translated={}, past_exploratory={}",
        has_learning_items,
        teaching_mode,
        msg_with_context.past_mistakes.len(),
        msg_with_context.past_explained.len(),
        msg_with_context.past_translated.len(),
        msg_with_context.past_exploratory.len()
    );
    user_state::check_rate_limits(
        state,
        msg_with_context.user_id,
        teaching_mode,
        has_learning_items && !has_active_activity(msg_with_context),
    )
    .await
}

async fn run_agents_parallel(
    state: &AppState,
    msg: &UserMessageWithContext,
    dialect: Dialect,
    history_vec: &[RigMessage],
) -> Result<AgentResponse, anyhow::Error> {
    let user_text = msg.message.get_content();
    user::validate_user_message(&user_text)?;
    validate_message_activity(msg)?;

    let has_learning_items = has_learning_items(msg) || has_active_activity(msg);
    let usage_stats = check_message_rate_limits(state, msg, has_learning_items).await?;
    let user_id = msg.user_id;

    let rag_config = RAGConfig::default_config();
    let now = chrono::Utc::now().timestamp();
    let params = build_response_params(
        &user_text,
        msg,
        dialect,
        history_vec,
        &rag_config,
        &state.voices,
    );

    if !has_learning_items {
        tracing::info!("Taking run_response_only path (no learning items)");
        run_response_only(state, &params, user_id, usage_stats, now).await
    } else {
        tracing::info!("Taking run_agents_with_analysis path (has learning items)");
        run_agents_with_analysis(state, &params, msg, dialect, user_id, usage_stats, now).await
    }
}

/// The reply to `prompt`: the agent's response, or an error message in its place.
fn respond(prompt: &Message, result: Result<AgentResponse, anyhow::Error>) -> Message {
    match result {
        Ok(agent_response) => {
            tracing::info!(
                "Agent generated response ({} chars)",
                agent_response.response.len()
            );
            handle_agent_success(prompt, agent_response)
        }
        Err(e) => {
            tracing::error!("Agent error: {}", e);
            handle_agent_error(prompt, e)
        }
    }
}

async fn simple_call_and_respond(state: &AppState, prompt: &Message) -> Message {
    let result = state
        .agent
        .generate_simple_response("", prompt.as_str())
        .await;
    respond(prompt, result)
}

async fn call_agent_and_respond(
    state: &AppState,
    msg_with_context: &UserMessageWithContext,
    dialect: Dialect,
    history_vec: &[RigMessage],
) -> Message {
    tracing::info!(
        "Calling agent for dialect {} ({:?}, {:?}) with {} history messages",
        dialect.name(),
        msg_with_context.message.metadata.formality,
        msg_with_context.message.metadata.teaching_mode,
        history_vec.len()
    );
    let result = run_agents_parallel(state, msg_with_context, dialect, history_vec).await;
    respond(&msg_with_context.message, result)
}

fn extract_agent_gender(dialect: Dialect, voices: &TtsVoices) -> Gender {
    use dialect_coach_shared::TTSProviderType;

    dialect_features(dialect, voices)
        .tts_voices
        .get(&TTSProviderType::ElevenLabs)
        .and_then(|voice| voice.as_ref().map(|v| v.gender))
        .unwrap_or(Gender::FemalePresenting)
}

fn format_gender_context(user_gender: UserGender, agent_gender: Gender) -> String {
    let user_gender_str = match user_gender {
        UserGender::Male => "male",
        UserGender::Female => "female",
        UserGender::NonBinary => "non-binary",
    };

    let agent_gender_str = match agent_gender {
        Gender::MalePresenting => "male",
        Gender::FemalePresenting => "female",
    };

    format!(
        "You are {} and the user is {}. Use appropriate gendered language.",
        agent_gender_str, user_gender_str
    )
}

fn build_conversation_instruction(
    action: &AIActionRequest,
    dialect: Dialect,
    formality: dialect_coach_shared::Formality,
    user_gender: UserGender,
    voices: &TtsVoices,
) -> String {
    let dialect_name = dialect.name();
    let formality_name = formality.name();
    let agent_gender = extract_agent_gender(dialect, voices);
    let gender_context = format_gender_context(user_gender, agent_gender);

    match action {
        AIActionRequest::StartActivity { .. } => "[System: Open the installed activity naturally in your partner role. Honor the private partner brief's opening and reveal conditions; do not volunteer answers it reserves for learner questions. Give the learner room to act.]".to_string(),
        AIActionRequest::StartConversation { .. } => {
            format!(
                "[System: Please greet the user in {} with {} formality level. {}]",
                dialect_name, formality_name, gender_context
            )
        }
        AIActionRequest::ContinueBranch { context, .. } => {
            let parent_text = context
                .context_messages
                .last()
                .map(|msg| msg.as_str())
                .unwrap_or("[Start with a simple greeting]");
            format!(
                "[System: Continue the conversation in {} with {} formality level. {}] {}",
                dialect_name, formality_name, gender_context, parent_text
            )
        }
        _ => unreachable!("Only conversation actions handled here"),
    }
}

fn build_explain_instruction(message_content: &str, dialect: Dialect) -> String {
    let dialect_name = dialect.name();
    format!(
        r#"[System: You are rewording the following prompt in {} for a beginner.
Reword this response in simpler terms, using fewer and more basic words.
Focus on ease of understanding for a beginning learner; do not change words if they are already basic enough.]
{}"#,
        dialect_name, message_content
    )
}

fn explain_prompt(
    message_content: &str,
    dialect: Dialect,
    formality: dialect_coach_shared::Formality,
    session_id: Uuid,
) -> Message {
    let instruction = build_explain_instruction(message_content, dialect);
    let metadata = MessageMetadata::at_now(
        formality,
        dialect_coach_shared::TeachingMode::Immersive,
        dialect.language(),
        dialect,
        session_id,
    );
    Message::user_message(instruction, metadata, None)
}

async fn process_ai_action_request(
    state: &AppState,
    user_id: Uuid,
    session_id: Uuid,
    action: AIActionRequest,
) -> Message {
    tracing::info!(user_id = %user_id, "Processing AI action request: {:?}", action);
    match &action {
        AIActionRequest::StartActivity { context }
        | AIActionRequest::StartConversation { context }
        | AIActionRequest::ContinueBranch { context, .. } => {
            process_conversation_action(state, &action, context, user_id, session_id).await
        }
        AIActionRequest::ExplainMessage {
            message_content,
            dialect,
            formality,
        } => {
            let prompt = explain_prompt(message_content, *dialect, *formality, session_id);
            simple_call_and_respond(state, &prompt).await
        }
    }
}

fn conversation_prompt(
    action: &AIActionRequest,
    context: &dialect_coach_shared::ConversationContext,
    session_id: Uuid,
    voices: &TtsVoices,
) -> Message {
    let dialect = context.dialect;
    let instruction = build_conversation_instruction(
        action,
        dialect,
        context.formality,
        context.user_gender,
        voices,
    );
    let metadata = MessageMetadata::at_now(
        context.formality,
        context.teaching_mode,
        dialect.language(),
        dialect,
        session_id,
    );
    Message::user_message(instruction, metadata, None)
}

async fn process_conversation_action(
    state: &AppState,
    action: &AIActionRequest,
    context: &dialect_coach_shared::ConversationContext,
    user_id: Uuid,
    session_id: Uuid,
) -> Message {
    let prompt_message = conversation_prompt(action, context, session_id, &state.voices);
    let result = call_agent_for_conversation_action(state, action, user_id).await;
    respond(&prompt_message, result)
}

async fn run_response_only(
    state: &AppState,
    params: &GenerateResponseParams<'_>,
    user_id: Uuid,
    usage_stats: dialect_coach_shared::UsageStats,
    now: i64,
) -> Result<AgentResponse, anyhow::Error> {
    let (result, response_usage, learning_usage) = state.agent.generate_response(params).await;
    let agent_usage = AgentUsageStats {
        response_usage,
        learning_usage,
        analysis_usage: Vec::new(),
    };
    user_state::update_and_save_usage(state, user_id, usage_stats, &agent_usage, now).await;
    result
}

fn action_context(action: &AIActionRequest) -> &ConversationContext {
    match action {
        AIActionRequest::StartActivity { context }
        | AIActionRequest::StartConversation { context } => context,
        AIActionRequest::ContinueBranch { context, .. } => context,
        _ => unreachable!("Only conversation actions"),
    }
}

fn validate_action_activity(context: &ConversationContext) -> anyhow::Result<()> {
    if let Some(activity) = &context.activity {
        anyhow::ensure!(
            context.branch_id.is_none_or(|id| id == activity.branch_id),
            "Activity branch identity mismatch"
        );
        if activity.snapshot.is_active() {
            activity
                .dialogue(&context.context_messages)
                .map_err(|e| anyhow::anyhow!(e))?;
        }
    }
    Ok(())
}

fn is_active_activity(context: &ConversationContext) -> bool {
    context
        .activity
        .as_ref()
        .is_some_and(|a| a.snapshot.is_active())
}

fn conversation_params<'a>(
    context: &'a ConversationContext,
    instruction: &'a str,
    history: &'a [RigMessage],
    rag_config: &'a RAGConfig,
    voices: &TtsVoices,
) -> GenerateResponseParams<'a> {
    GenerateResponseParams {
        activity: crate::agent_service::response::PartnerActivity::from_context(
            context.activity.as_ref(),
        ),
        user_message: instruction,
        dialect: dialect_features(context.dialect, voices),
        formality: context.formality,
        teaching_mode: context.teaching_mode,
        conversation_history: history,
        learning_goals: &context.learning_goals,
        rag_config,
        past_mistakes: &context.past_mistakes,
        past_explained: &context.past_explained,
        past_translated: &context.past_translated,
        past_exploratory: &context.past_exploratory,
        user_gender: context.user_gender,
        language_option: &context.language_option,
        active_plan: context.active_plan.as_ref(),
        language_level: context.language_level,
    }
}

fn action_analysis_allowed(
    state: &AppState,
    context: &ConversationContext,
    usage_stats: &UsageStats,
) -> bool {
    !is_active_activity(context)
        || super::activity::check_analysis_quota(state, usage_stats).is_ok()
}

fn action_analysis_params<'a>(
    context: &'a ConversationContext,
    empty: &'a String,
    allowed: bool,
) -> crate::agent_service::analysis::AnalysisRequestParams<'a> {
    crate::agent_service::analysis::AnalysisRequestParams {
        allowed,
        activity: context
            .activity
            .as_ref()
            .filter(|a| a.snapshot.is_active())
            .map(|_| context),
        dialect: context.dialect,
        msg: empty,
        mistakes: &[],
        explained: &[],
        translated: &[],
        exploratory: &[],
        language_option: &context.language_option,
    }
}

async fn run_action_agents(
    state: &AppState,
    action: &AIActionRequest,
    context: &ConversationContext,
    usage_stats: &UsageStats,
) -> AgentRun {
    let instruction = build_conversation_instruction(
        action,
        context.dialect,
        context.formality,
        context.user_gender,
        &state.voices,
    );
    let history = build_context_from_messages(&context.context_messages);
    let rag_config = RAGConfig::default_config();
    let params = conversation_params(context, &instruction, &history, &rag_config, &state.voices);
    let empty = String::new();
    let allowed = action_analysis_allowed(state, context, usage_stats);
    let analysis_params = action_analysis_params(context, &empty, allowed);
    let ((result, response_usage), (analysis_result, analysis_usage)) = tokio::join!(
        state.agent.generate_response_for_action(&params),
        state.agent.generate_analysis(analysis_params)
    );
    let agent_usage = AgentUsageStats {
        response_usage,
        learning_usage: vec![],
        analysis_usage,
    };
    (result, analysis_result, agent_usage)
}

async fn call_agent_for_conversation_action(
    state: &AppState,
    action: &AIActionRequest,
    user_id: Uuid,
) -> Result<AgentResponse, anyhow::Error> {
    let context = action_context(action);
    validate_action_activity(context)?;
    let teaching_mode = context.teaching_mode;
    let usage_stats = user_state::check_rate_limits(state, user_id, teaching_mode, false).await?;
    let (result, analysis_result, agent_usage) =
        run_action_agents(state, action, context, &usage_stats).await;
    handle_parallel_agents_success(
        state,
        user_id,
        usage_stats,
        result,
        analysis_result,
        &agent_usage,
        chrono::Utc::now().timestamp(),
    )
    .await
}

async fn start_activity(
    state: &AppState,
    session_id: Uuid,
    user_id: Uuid,
    action: &AIActionRequest,
    context: &ConversationContext,
) -> Result<Message, String> {
    if !is_active_activity(context) {
        return Err("No active activity".into());
    }
    let result = call_agent_for_conversation_action(state, action, user_id)
        .await
        .map_err(|e| e.to_string())?;
    Ok(handle_agent_success(
        &conversation_prompt(action, context, session_id, &state.voices),
        result,
    ))
}

/// The coach's reply to a chat request.
pub async fn answer(state: &AppState, request: ChatRequest) -> Result<Message, String> {
    if let ChatRequest::Action {
        session_id,
        user_id,
        action,
    } = &request
        && let AIActionRequest::StartActivity { context } = action.as_ref()
    {
        return start_activity(state, *session_id, *user_id, action, context).await;
    }
    Ok(match request {
        ChatRequest::Message(message) => process_user_message(state, *message).await,
        ChatRequest::Action {
            session_id,
            user_id,
            action,
        } => process_ai_action_request(state, user_id, session_id, *action).await,
    })
}

async fn process_user_message(
    state: &AppState,
    msg_with_context: UserMessageWithContext,
) -> Message {
    let dialect = msg_with_context.message.metadata.dialect;
    tracing::info!("Processing message for dialect: {}", dialect.name());

    let context_vec = build_context_from_messages(&msg_with_context.context_messages);

    call_agent_and_respond(state, &msg_with_context, dialect, &context_vec).await
}

fn message_analysis_context(
    request: &UserMessageWithContext,
) -> Option<dialect_coach_shared::ConversationContext> {
    let mut activity = request
        .activity
        .clone()
        .filter(|a| a.snapshot.is_active())?;
    let mut messages = request.context_messages.clone();
    messages.push(request.message.clone());
    activity.activity_message_ids.push(request.message.id);
    Some(dialect_coach_shared::ConversationContext {
        branch_id: Some(request.active_branch_id),
        activity: Some(activity),
        active_plan: request.active_plan.clone(),
        learning_goals: vec![],
        past_mistakes: vec![],
        past_explained: vec![],
        past_translated: vec![],
        past_exploratory: vec![],
        user_gender: request.user_gender,
        language_option: request.language_option,
        dialect: request.message.metadata.dialect,
        formality: request.message.metadata.formality,
        teaching_mode: request.message.metadata.teaching_mode,
        language_level: request.language_level,
        context_messages: messages,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use dialect_coach_shared::MessageMetadata;
    use dialect_coach_shared::models::{Dialect, Formality, Language, TeachingMode};
    use uuid::Uuid;

    fn test_metadata(session_id: Uuid) -> MessageMetadata {
        MessageMetadata::at_now(
            Formality::Informal,
            TeachingMode::Immersive,
            Language::Spanish,
            Dialect::SpanishArgentinian,
            session_id,
        )
    }

    #[test]
    fn test_build_context_from_messages() {
        let session_id = Uuid::new_v4();

        let msg1 = Message::user_message("Hello".to_string(), test_metadata(session_id), None);

        let msg2 = Message::agent_message(
            AgentResponse::from("Hola"),
            test_metadata(session_id),
            Some(msg1.id),
        );

        let messages = vec![msg1.clone(), msg2.clone()];
        let context = build_context_from_messages(&messages);

        assert_eq!(context.len(), 2);
        assert_eq!(context[0], convert_to_rig_message(&msg1));
        assert_eq!(context[1], convert_to_rig_message(&msg2));
    }

    #[test]
    fn test_create_agent_response_message() {
        let session_id = Uuid::new_v4();
        let parent_id = Uuid::new_v4();
        let agent_response = AgentResponse::from("Test response");

        let msg = create_agent_response_message(
            agent_response.clone(),
            test_metadata(session_id),
            parent_id,
        );

        assert_eq!(msg.get_content(), "Test response");
        assert_eq!(msg.metadata.session_id, session_id);
        assert_eq!(msg.metadata.formality, Formality::Informal);
        assert_eq!(msg.metadata.teaching_mode, TeachingMode::Immersive);
        assert_eq!(msg.parent_id, Some(parent_id));
    }

    #[tokio::test]
    async fn test_message_parsing() {
        let content = AgentResponse::from("Hello");
        let message = Message::agent_message(content, test_metadata(Uuid::new_v4()), None);

        let json = serde_json::to_string(&message).unwrap();
        let parsed: Message = serde_json::from_str(&json).unwrap();

        assert_eq!(message.content, parsed.content);
    }

    #[test]
    fn test_dialect_from_message_metadata() {
        let msg = Message::agent_message(
            AgentResponse::from("Hola"),
            test_metadata(Uuid::new_v4()),
            None,
        );

        let dialect = msg.metadata.dialect;
        assert_eq!(dialect, Dialect::SpanishArgentinian);
    }

    #[test]
    fn test_respond_wraps_success_as_reply_to_prompt() {
        let prompt = Message::user_message("Hola".to_string(), test_metadata(Uuid::new_v4()), None);
        let reply = respond(&prompt, Ok(AgentResponse::from("¡Buenas!")));
        assert_eq!(reply.get_content(), "¡Buenas!");
        assert_eq!(reply.parent_id, Some(prompt.id));
    }

    #[test]
    fn test_respond_turns_error_into_agent_message() {
        let prompt = Message::user_message("Hola".to_string(), test_metadata(Uuid::new_v4()), None);
        let reply = respond(&prompt, Err(anyhow::anyhow!("rate limit exceeded")));
        assert!(reply.is_agent());
        assert_eq!(
            reply.get_content(),
            "Error generating response: rate limit exceeded"
        );
    }

    #[test]
    fn test_explain_prompt_is_immersive_instruction_for_message() {
        let session_id = Uuid::new_v4();
        let prompt = explain_prompt(
            "Che, ¿qué onda?",
            Dialect::SpanishArgentinian,
            Formality::Informal,
            session_id,
        );
        assert!(prompt.get_content().ends_with("Che, ¿qué onda?"));
        assert_eq!(prompt.metadata.teaching_mode, TeachingMode::Immersive);
        assert_eq!(prompt.metadata.session_id, session_id);
    }

    fn argentinian_formal_context() -> dialect_coach_shared::ConversationContext {
        dialect_coach_shared::ConversationContext {
            branch_id: None,
            activity: None,
            active_plan: None,
            learning_goals: vec![],
            past_mistakes: vec![],
            past_explained: vec![],
            past_translated: vec![],
            past_exploratory: vec![],
            user_gender: UserGender::NonBinary,
            language_option: None,
            dialect: Dialect::SpanishArgentinian,
            formality: Formality::Formal,
            teaching_mode: TeachingMode::Immersive,
            language_level: dialect_coach_shared::LanguageLevel::default(),
            context_messages: vec![],
        }
    }

    #[test]
    fn test_conversation_prompt_uses_context_settings() {
        let context = argentinian_formal_context();
        let action = AIActionRequest::StartConversation {
            context: Box::new(context.clone()),
        };
        let prompt = conversation_prompt(&action, &context, Uuid::new_v4(), &TtsVoices::default());
        assert!(
            prompt
                .get_content()
                .starts_with("[System: Please greet the user")
        );
        assert_eq!(prompt.metadata.formality, Formality::Formal);
        assert_eq!(prompt.metadata.dialect, Dialect::SpanishArgentinian);
    }
}

#[cfg(test)]
mod activity_context_tests {
    use super::*;
    use dialect_coach_shared::{
        ActivityContext, ActivityDefinition, ActivitySnapshot, LearningGoal, UserState,
    };
    fn request_in_active_activity(
        user: &UserState,
        prior: &Message,
        incoming: &Message,
    ) -> UserMessageWithContext {
        let snapshot = ActivitySnapshot::new(ActivityDefinition {
            activity_id: Uuid::new_v4(),
            title: "Meet".into(),
            shared_context: "Meet later".into(),
            learner_brief: "Choose a time".into(),
            partner_brief: "After five".into(),
            goals: vec![LearningGoal {
                goal: "Agree a time".into(),
                dialect: user.current_dialect(),
                completed: None,
            }],
        });
        UserMessageWithContext::builder(user.user_id, incoming.clone())
            .active_branch_id(user.active_branch_id)
            .context_messages(vec![prior.clone()])
            .activity(Some(ActivityContext {
                branch_id: user.active_branch_id,
                snapshot,
                activity_message_ids: vec![prior.id],
            }))
            .build()
    }

    #[test]
    fn ordinary_check_includes_submitted_user_and_not_future_reply() {
        let user = UserState::new(Uuid::new_v4());
        let prior = user.create_user_msg(Uuid::new_v4(), "Earlier");
        let incoming = user.create_user_msg(Uuid::new_v4(), "A las seis");
        let request = request_in_active_activity(&user, &prior, &incoming);
        let check = message_analysis_context(&request).unwrap();
        assert_eq!(check.context_messages.last().unwrap().id, incoming.id);
        assert_eq!(
            check.activity.as_ref().unwrap().activity_message_ids,
            vec![prior.id, incoming.id]
        );
        assert_eq!(check.context_messages.len(), 2);
    }
}
