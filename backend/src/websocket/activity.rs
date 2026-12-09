use super::user_state;
use crate::{AppState, agent_service::analysis::AnalysisRequestParams};
use dialect_coach_shared::{
    ActivityDefinition, AgentAnalysis, AgentUsageStats, ConversationContext,
    EvaluateActivityRequest, GenerateActivityRequest, TeachingMode, UsageStats,
};

pub(super) fn check_analysis_quota(state: &AppState, usage: &UsageStats) -> anyhow::Result<()> {
    use crate::rate_limiter::service::RateLimiterService;
    anyhow::ensure!(
        state
            .rate_limiter
            .can_make_analysis_call(usage, &state.rate_limit_config),
        "Analysis agent rate limit exceeded"
    );
    Ok(())
}

pub async fn generate(
    state: &AppState,
    request: GenerateActivityRequest,
) -> Result<ActivityDefinition, String> {
    let usage =
        user_state::check_rate_limits(state, request.user_id, TeachingMode::Immersive, false)
            .await
            .map_err(|e| e.to_string())?;
    let (result, response_usage) = crate::agent_service::activity::generate(
        state.agent.planning_agent.as_ref(),
        &request,
        state.coach_gender(request.context.dialect),
    )
    .await;
    user_state::update_and_save_usage(
        state,
        request.user_id,
        usage,
        &AgentUsageStats {
            response_usage,
            learning_usage: vec![],
            analysis_usage: vec![],
        },
        chrono::Utc::now().timestamp(),
    )
    .await;
    result.map_err(|e| e.to_string())
}

async fn load_usage(state: &AppState, user_id: uuid::Uuid) -> Result<UsageStats, String> {
    let usage = state
        .user_persistence
        .load_usage_stats(user_id)
        .await
        .map_err(|e| e.to_string())?;
    Ok(usage.unwrap_or_default())
}

fn evaluation_params<'a>(
    context: &'a ConversationContext,
    empty: &'a String,
    allowed: bool,
) -> AnalysisRequestParams<'a> {
    AnalysisRequestParams {
        allowed,
        activity: Some(context),
        dialect: context.dialect,
        msg: empty,
        mistakes: &[],
        explained: &[],
        translated: &[],
        exploratory: &[],
        language_option: &context.language_option,
    }
}

pub async fn evaluate(
    state: &AppState,
    request: EvaluateActivityRequest,
) -> Result<AgentAnalysis, String> {
    let usage = load_usage(state, request.user_id).await?;
    let empty = String::new();
    let allowed = check_analysis_quota(state, &usage).is_ok();
    let params = evaluation_params(&request.context, &empty, allowed);
    let (result, analysis_usage) = state.agent.generate_analysis(params).await;
    user_state::update_and_save_usage(
        state,
        request.user_id,
        usage,
        &AgentUsageStats {
            response_usage: vec![],
            learning_usage: vec![],
            analysis_usage,
        },
        chrono::Utc::now().timestamp(),
    )
    .await;
    result.map_err(|e| e.to_string())
}
