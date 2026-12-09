use anyhow::Result;
use dialect_coach_shared::{
    AgentUsage, Dialect, Explained, LanguageOption, LearningItemScore, Mistake,
};
use serde::Deserialize;
use std::collections::HashMap;
use uuid::Uuid;

use super::language_instructions::build_language_instruction;
use super::provider::{CompletionFormat, CompletionRequest};
use super::retry::{RetryContext, retry_completion_call};
use super::util::{JSON_OUTPUT_INSTRUCTION, normalize_json_response};

pub fn format_mistakes_for_analysis(mistakes: &[Mistake]) -> String {
    if mistakes.is_empty() {
        return "".to_string();
    }
    format!(
        "PAST MISTAKES TO ANALYZE:\n{}\n\n",
        mistakes
            .iter()
            .map(|m| serde_json::to_string(m).unwrap())
            .collect::<Vec<_>>()
            .join(", ")
    )
}

pub fn format_explained_for_analysis(explained: &[Explained]) -> String {
    if explained.is_empty() {
        return "".to_string();
    }
    format!(
        "PAST EXPLAINED FEATURES TO ANALYZE:\n{}\n\n",
        explained
            .iter()
            .map(|e| serde_json::to_string(e).unwrap())
            .collect::<Vec<_>>()
            .join(", "),
    )
}

pub fn format_translated_for_analysis(translated: &[dialect_coach_shared::Translated]) -> String {
    if translated.is_empty() {
        return "".to_string();
    }
    format!(
        "PAST TRANSLATIONS TO ANALYZE:\n{}\n{}\n\n",
        translated
            .iter()
            .map(|t| format!(
                r#"{{"id": "{}", "translated_word": "{}", "translated_to": "{}"}}"#,
                t.id, t.translated_word, t.translated_to
            ))
            .collect::<Vec<_>>()
            .join(", "),
        r#"TRANSLATED SCORING (-10 to 10):
- Score 10: The "translated_to" word appears in the message (exact match or morphological variant)
- Score 0: The "translated_to" word does not appear at all
- Score -10: User reverted to using the "translated_word" (untranslated) instead
- Morphological variants: Same root with different affixes/conjugations (e.g., كتب/كاتب/مكتوب)
- NOT variants: Different words with related meanings - only the actual word counts"#
    )
}

pub fn format_exploratory_for_analysis(
    exploratory: &[dialect_coach_shared::Exploratory],
) -> String {
    if exploratory.is_empty() {
        return "".to_string();
    }
    format!(
        "PAST EXPLORATORY POINTS TO ANALYZE:\n{}\n{}\n\n",
        exploratory
            .iter()
            .map(|e| format!(r#"{{"id": "{}", "text": "{}"}}"#, e.id, e.point_to_try))
            .collect::<Vec<_>>()
            .join(", "),
        r#"EXPLORATORY (0 to 10): 0=not used, 5=imperfect attempt, 10=correctly used. Be generous in counting whether the explored item matches."#
    )
}

fn mistakes_analysis_task(mistakes: &[Mistake]) -> String {
    format!(
        r#"TASK: Score each mistake below based on whether the learner is still making it or has fixed it.

MISTAKES TO SCORE:
{}

HOW TO SCORE:
- Read the learner's message carefully
- For each mistake, check if they used the "specific_mistake" (error) or "correction" (fixed version)
- Score the learner's message as written. The correction shown in these instructions is not evidence that the learner used it.
- Score -10: Still making the error (used "specific_mistake")
- Score 0: Neither the error nor correction appears
- Score 5: Attempting "correction" imperfectly, but without using "specific_mistake"
- Score 10: Using the correction (used "correction")
- Morphological variants count: same root word with different affixes

CRITICAL OUTPUT RULES:
1. Your response MUST be ONLY a JSON object - nothing else
2. ALL scores must be integers from -10 to 10
3. NO explanations, NO text before or after the JSON"#,
        format_mistakes_for_analysis(mistakes)
    )
}

fn mistakes_analysis_preamble(
    dialect: &Dialect,
    mistakes: &[Mistake],
    language_option: &Option<LanguageOption>,
) -> String {
    let language_instr = build_language_instruction(language_option);
    let lang_section = if !language_instr.is_empty() {
        format!("\n\nLANGUAGE INSTRUCTION: {}\n", language_instr)
    } else {
        String::new()
    };
    format!(
        r#"You are analyzing a language learner's progress in {}.{}

{}

{}

Format: {{"scores": {{"uuid": score, ...}}}}

Start your response with {{"#,
        dialect.name(),
        lang_section,
        mistakes_analysis_task(mistakes),
        JSON_OUTPUT_INSTRUCTION,
    )
}

fn explained_analysis_task(explained: &[Explained]) -> String {
    format!(
        r#"TASK: Score each explained item below based on whether the learner attempted to use it.

EXPLAINED ITEMS TO SCORE:
{}

HOW TO SCORE:
- Read the learner's message carefully
- Check if they attempted to use each explained phrase/concept
- Score 0: Not used at all
- Score 5: Attempted but incorrectly
- Score 10: Used correctly
- Give partial points for similar cases to the explained item

CRITICAL OUTPUT RULES:
1. Your response MUST be ONLY a JSON object - nothing else
2. ALL scores must be integers from 0 to 10
3. NO explanations, NO text before or after the JSON"#,
        format_explained_for_analysis(explained)
    )
}

fn explained_analysis_preamble(
    dialect: &Dialect,
    explained: &[Explained],
    language_option: &Option<LanguageOption>,
) -> String {
    let language_instr = build_language_instruction(language_option);
    let lang_section = if !language_instr.is_empty() {
        format!("\n\nLANGUAGE INSTRUCTION: {}\n", language_instr)
    } else {
        String::new()
    };
    format!(
        r#"You are analyzing a language learner's progress in {}.{}

{}

{}

Format: {{"scores": {{"uuid": score, ...}}}}

Start your response with {{"#,
        dialect.name(),
        lang_section,
        explained_analysis_task(explained),
        JSON_OUTPUT_INSTRUCTION,
    )
}

fn translated_analysis_task(translated: &[dialect_coach_shared::Translated]) -> String {
    format!(
        r#"TASK: Score each translated item by checking if the EXACT "translated_to" word appears.

TRANSLATED ITEMS TO SCORE:
{}

HOW TO SCORE - STRICT WORD MATCHING ONLY:
- For each item, search the message for the EXACT "translated_to" word
- Score 10: The "translated_to" word appears (exact form or morphological variant with same root)
- Score 0: The "translated_to" word does NOT appear
- Score -10: User used "translated_word" (reverted to untranslated)

MORPHOLOGICAL VARIANTS:
- Same root with different affixes counts (e.g., كتب/كاتب/مكتوب from root ك-ت-ب)
- Different words DO NOT count, even if meanings are related
- Example: If "translated_to" is "خطة", only خطة/خطط/خطتي count. NOT هدف or other words.

CRITICAL OUTPUT RULES:
1. Your response MUST be ONLY a JSON object - nothing else
2. ALL scores must be integers from -10 to 10
3. NO explanations, NO text before or after the JSON
4. You MUST score ALL items listed above"#,
        format_translated_for_analysis(translated)
    )
}

fn translated_analysis_preamble(
    dialect: &Dialect,
    translated: &[dialect_coach_shared::Translated],
    language_option: &Option<LanguageOption>,
) -> String {
    let language_instr = build_language_instruction(language_option);
    let lang_section = if !language_instr.is_empty() {
        format!("\n\nLANGUAGE INSTRUCTION: {}\n", language_instr)
    } else {
        String::new()
    };
    format!(
        r#"You are analyzing a language learner's progress in {}.{}

{}

{}

Format: {{"scores": {{"uuid": score, ...}}}}

Start your response with {{"#,
        dialect.name(),
        lang_section,
        translated_analysis_task(translated),
        JSON_OUTPUT_INSTRUCTION,
    )
}

fn exploratory_analysis_task(exploratory: &[dialect_coach_shared::Exploratory]) -> String {
    format!(
        r#"TASK: Score each exploratory item based on whether the learner attempted to use it.

EXPLORATORY ITEMS TO SCORE:
{}

HOW TO SCORE:
- Read the learner's message carefully
- Check if they attempted to use each linguistic feature
- Score 0: Not used at all
- Score 5: Imperfect attempt
- Score 10: Used correctly
- Be generous in counting whether the explored item matches

CRITICAL OUTPUT RULES:
1. Your response MUST be ONLY a JSON object - nothing else
2. ALL scores must be integers from 0 to 10
3. NO explanations, NO text before or after the JSON"#,
        format_exploratory_for_analysis(exploratory)
    )
}

fn exploratory_analysis_preamble(
    dialect: &Dialect,
    exploratory: &[dialect_coach_shared::Exploratory],
    language_option: &Option<LanguageOption>,
) -> String {
    let language_instr = build_language_instruction(language_option);
    let lang_section = if !language_instr.is_empty() {
        format!("\n\nLANGUAGE INSTRUCTION: {}\n", language_instr)
    } else {
        String::new()
    };
    format!(
        r#"You are analyzing a language learner's progress in {}.{}

{}

{}

Format: {{"scores": {{"uuid": score, ...}}}}

Start your response with {{"#,
        dialect.name(),
        lang_section,
        exploratory_analysis_task(exploratory),
        JSON_OUTPUT_INSTRUCTION,
    )
}

#[derive(Debug, Deserialize)]
struct CategoryScores {
    scores: HashMap<String, i32>,
}

fn try_parse_category_scores(response: &str, category: &str) -> Result<HashMap<String, i32>> {
    let normalized = normalize_json_response(response);
    let parsed: CategoryScores = serde_json::from_str(&normalized).map_err(|e| {
        tracing::warn!(
            "{} analysis JSON parse error: {}. First 200 chars: {}",
            category,
            e,
            &response.chars().take(200).collect::<String>()
        );
        anyhow::anyhow!("{} analysis JSON parse failed: {}", category, e)
    })?;

    Ok(parsed.scores)
}

pub fn log_analysis_success(parsed_analysis: &dialect_coach_shared::AgentAnalysis) {
    tracing::info!(
        "Generated analysis ({} mistake scores, {} explained scores, {} translated scores, {} exploratory scores)",
        parsed_analysis.mistake_scores.len(),
        parsed_analysis.explained_scores.len(),
        parsed_analysis.translated_scores.len(),
        parsed_analysis.exploratory_scores.len()
    );
}

fn check_empty_learning_items(
    mistakes: &[Mistake],
    explained: &[Explained],
    translated: &[dialect_coach_shared::Translated],
    exploratory: &[dialect_coach_shared::Exploratory],
) -> bool {
    mistakes.is_empty() && explained.is_empty() && translated.is_empty() && exploratory.is_empty()
}

fn log_analysis_start(
    mistakes: &[Mistake],
    explained: &[Explained],
    translated: &[dialect_coach_shared::Translated],
    exploratory: &[dialect_coach_shared::Exploratory],
) {
    tracing::info!(
        "Starting analysis for {} mistakes, {} explained, {} translated, {} exploratory items",
        mistakes.len(),
        explained.len(),
        translated.len(),
        exploratory.len()
    );
}

fn format_analysis_prompt(msg: &str) -> String {
    format!("USER MESSAGE TO ANALYZE: {msg}")
}

async fn call_analysis_api(
    retry_ctx: &RetryContext,
    preamble: &str,
    prompt: &str,
    format: CompletionFormat,
) -> (Result<String, anyhow::Error>, Vec<AgentUsage>) {
    tracing::info!("Analysis API call preamble:\n{}", preamble);
    tracing::info!("Analysis API call prompt: {}", prompt);

    let request = CompletionRequest {
        format,
        preamble,
        prompt,
        history: &[],
        max_tokens: 1024,
        temperature: 0.2,
    };
    let (result, usage) = retry_completion_call(retry_ctx.agent.as_ref(), &request, 3).await;
    let result = result
        .inspect(|response| tracing::info!("Analysis API response: {}", response))
        .map_err(|e| {
            e.context(format!(
                "Failed to get analysis from provider {} model {}",
                retry_ctx.agent.provider(),
                retry_ctx.agent.model()
            ))
        });
    (result, usage)
}

async fn retry_parse_category<T: std::fmt::Debug, F>(
    retry_ctx: &RetryContext,
    preamble: &str,
    prompt: &str,
    category: &str,
    format: CompletionFormat,
    parse_fn: F,
) -> (Result<T, anyhow::Error>, Vec<AgentUsage>)
where
    F: Fn(&str) -> Result<T>,
{
    tracing::warn!("{} parse failed, retrying with error feedback", category);
    let retry_preamble = format!(
        "{}\n\nPREVIOUS ATTEMPT FAILED TO PARSE. Your response must be valid JSON matching the exact format specified above.",
        preamble
    );
    let (result, usage) = call_analysis_api(retry_ctx, &retry_preamble, prompt, format).await;
    let parsed = result.and_then(|response| parse_fn(&response));
    if let Ok(scores) = &parsed {
        tracing::info!("{} parsed scores (retry): {:?}", category, scores);
    }
    (parsed, usage)
}

fn log_category_end<T>(category: &str, outcome: &Result<T>) {
    match outcome {
        Ok(_) => tracing::info!("=== {} ANALYSIS END ===", category.to_uppercase()),
        Err(_) => tracing::error!("=== {} ANALYSIS FAILED ===", category.to_uppercase()),
    }
}

async fn call_and_parse_category<T: std::fmt::Debug, F>(
    retry_ctx: &RetryContext,
    preamble: &str,
    prompt: &str,
    category: &str,
    format: CompletionFormat,
    parse_fn: F,
) -> (Result<T, anyhow::Error>, Vec<AgentUsage>)
where
    F: Fn(&str) -> Result<T>,
{
    tracing::info!("=== {} ANALYSIS START ===", category.to_uppercase());
    let (result, mut usage) = call_analysis_api(retry_ctx, preamble, prompt, format.clone()).await;
    let outcome = match result.map(|response| parse_fn(&response)) {
        Ok(Ok(scores)) => {
            tracing::info!("{} parsed scores: {:?}", category, scores);
            Ok(scores)
        }
        Ok(Err(_)) => {
            let (retried, retry_usage) =
                retry_parse_category(retry_ctx, preamble, prompt, category, format, parse_fn).await;
            usage.extend(retry_usage);
            retried
        }
        Err(e) => Err(e),
    };
    log_category_end(category, &outcome);
    (outcome, usage)
}

pub struct AnalysisRequestParams<'a> {
    pub allowed: bool,
    pub activity: Option<&'a dialect_coach_shared::ConversationContext>,
    pub dialect: Dialect,
    pub msg: &'a String,
    pub mistakes: &'a [Mistake],
    pub explained: &'a [Explained],
    pub translated: &'a [dialect_coach_shared::Translated],
    pub exploratory: &'a [dialect_coach_shared::Exploratory],
    pub language_option: &'a Option<LanguageOption>,
}

pub struct AnalysisParams<'a> {
    pub allowed: bool,
    pub activity: Option<&'a dialect_coach_shared::ConversationContext>,
    pub retry_ctx: &'a RetryContext,
    pub dialect: Dialect,
    pub msg: &'a String,
    pub mistakes: &'a [Mistake],
    pub explained: &'a [Explained],
    pub translated: &'a [dialect_coach_shared::Translated],
    pub exploratory: &'a [dialect_coach_shared::Exploratory],
    pub language_option: &'a Option<LanguageOption>,
}

fn score_format(ids: impl Iterator<Item = Uuid>) -> CompletionFormat {
    let properties: serde_json::Map<_, _> = ids
        .map(|id| {
            (
                id.to_string(),
                serde_json::json!({"type": "integer", "minimum": -10, "maximum": 10}),
            )
        })
        .collect();
    let required = properties.keys().collect::<Vec<_>>();
    CompletionFormat::JsonSchema(schemars::json_schema!({
        "type": "object",
        "properties": {
            "scores": {
                "type": "object",
                "properties": properties,
                "required": required,
                "additionalProperties": false
            }
        },
        "required": ["scores"],
        "additionalProperties": false
    }))
}

async fn analyze_mistakes(
    retry_ctx: &RetryContext,
    dialect: Dialect,
    msg: &str,
    mistakes: &[Mistake],
    language_option: &Option<LanguageOption>,
) -> (Result<HashMap<String, i32>, anyhow::Error>, Vec<AgentUsage>) {
    if mistakes.is_empty() {
        return (Ok(HashMap::new()), Vec::new());
    }

    let preamble = mistakes_analysis_preamble(&dialect, mistakes, language_option);
    let prompt = format_analysis_prompt(msg);

    let format = score_format(mistakes.iter().map(|item| item.id));
    call_and_parse_category(
        retry_ctx,
        &preamble,
        &prompt,
        "Mistakes",
        format,
        |response| try_parse_category_scores(response, "Mistakes"),
    )
    .await
}

async fn analyze_explained(
    retry_ctx: &RetryContext,
    dialect: Dialect,
    msg: &str,
    explained: &[Explained],
    language_option: &Option<LanguageOption>,
) -> (Result<HashMap<String, i32>, anyhow::Error>, Vec<AgentUsage>) {
    if explained.is_empty() {
        return (Ok(HashMap::new()), Vec::new());
    }

    let preamble = explained_analysis_preamble(&dialect, explained, language_option);
    let prompt = format_analysis_prompt(msg);

    let format = score_format(explained.iter().map(|item| item.id));
    call_and_parse_category(
        retry_ctx,
        &preamble,
        &prompt,
        "Explained",
        format,
        |response| try_parse_category_scores(response, "Explained"),
    )
    .await
}

async fn analyze_translated(
    retry_ctx: &RetryContext,
    dialect: Dialect,
    msg: &str,
    translated: &[dialect_coach_shared::Translated],
    language_option: &Option<LanguageOption>,
) -> (Result<HashMap<String, i32>, anyhow::Error>, Vec<AgentUsage>) {
    if translated.is_empty() {
        return (Ok(HashMap::new()), Vec::new());
    }

    let preamble = translated_analysis_preamble(&dialect, translated, language_option);
    let prompt = format_analysis_prompt(msg);

    let format = score_format(translated.iter().map(|item| item.id));
    call_and_parse_category(
        retry_ctx,
        &preamble,
        &prompt,
        "Translated",
        format,
        |response| try_parse_category_scores(response, "Translated"),
    )
    .await
}

async fn analyze_exploratory(
    retry_ctx: &RetryContext,
    dialect: Dialect,
    msg: &str,
    exploratory: &[dialect_coach_shared::Exploratory],
    language_option: &Option<LanguageOption>,
) -> (Result<HashMap<String, i32>, anyhow::Error>, Vec<AgentUsage>) {
    if exploratory.is_empty() {
        return (Ok(HashMap::new()), Vec::new());
    }

    let preamble = exploratory_analysis_preamble(&dialect, exploratory, language_option);
    let prompt = format_analysis_prompt(msg);

    let format = score_format(exploratory.iter().map(|item| item.id));
    call_and_parse_category(
        retry_ctx,
        &preamble,
        &prompt,
        "Exploratory",
        format,
        |response| try_parse_category_scores(response, "Exploratory"),
    )
    .await
}

type AnalysisResult = (Result<HashMap<String, i32>, anyhow::Error>, Vec<AgentUsage>);

fn collect_usage(results: &[AnalysisResult]) -> Vec<AgentUsage> {
    results
        .iter()
        .flat_map(|(_, usage)| usage.clone())
        .collect()
}

fn convert_scores(scores: &HashMap<String, i32>) -> Result<HashMap<Uuid, LearningItemScore>> {
    scores
        .iter()
        .map(|(id_str, score)| {
            let uuid = Uuid::parse_str(id_str)?;
            Ok((uuid, LearningItemScore::new(*score as i8)))
        })
        .collect()
}

fn scores_of(result: &AnalysisResult) -> Result<HashMap<Uuid, LearningItemScore>> {
    convert_scores(result.0.as_ref().map_err(|e| anyhow::anyhow!("{}", e))?)
}

fn extract_scores(results: Vec<AnalysisResult>) -> Result<dialect_coach_shared::AgentAnalysis> {
    Ok(dialect_coach_shared::AgentAnalysis {
        goal_completion: None,
        mistake_scores: scores_of(&results[0])?,
        explained_scores: scores_of(&results[1])?,
        translated_scores: scores_of(&results[2])?,
        exploratory_scores: scores_of(&results[3])?,
    })
}

type ActivityResult = (Result<Option<Vec<bool>>>, Vec<AgentUsage>);

async fn analyze_categories(params: &AnalysisParams<'_>) -> (Vec<AnalysisResult>, ActivityResult) {
    let AnalysisParams {
        retry_ctx,
        activity,
        dialect,
        msg,
        mistakes,
        explained,
        translated,
        exploratory,
        language_option,
        ..
    } = *params;
    let (m_res, e_res, t_res, x_res, goal_res) = tokio::join!(
        analyze_mistakes(retry_ctx, dialect, msg, mistakes, language_option),
        analyze_explained(retry_ctx, dialect, msg, explained, language_option),
        analyze_translated(retry_ctx, dialect, msg, translated, language_option),
        analyze_exploratory(retry_ctx, dialect, msg, exploratory, language_option),
        analyze_activity(retry_ctx, activity),
    );
    (vec![m_res, e_res, t_res, x_res], goal_res)
}

fn merge_analysis(
    results: Vec<AnalysisResult>,
    goal: Result<Option<Vec<bool>>>,
    no_learning_items: bool,
) -> Result<dialect_coach_shared::AgentAnalysis> {
    let mut analysis = extract_scores(results)?;
    match goal {
        Ok(completion) => analysis.goal_completion = completion,
        Err(error) if no_learning_items => return Err(error),
        Err(error) => tracing::warn!("Activity analysis failed: {}", error),
    }
    log_analysis_success(&analysis);
    Ok(analysis)
}

pub async fn generate_analysis(
    params: AnalysisParams<'_>,
) -> (
    Result<dialect_coach_shared::AgentAnalysis, anyhow::Error>,
    Vec<AgentUsage>,
) {
    let (mistakes, explained) = (params.mistakes, params.explained);
    let (translated, exploratory) = (params.translated, params.exploratory);
    let no_items = check_empty_learning_items(mistakes, explained, translated, exploratory);

    if !params.allowed {
        return (
            Err(anyhow::anyhow!("Analysis agent rate limit exceeded")),
            vec![],
        );
    }

    if params.activity.is_none() && no_items {
        return (Ok(dialect_coach_shared::AgentAnalysis::new()), Vec::new());
    }

    log_analysis_start(mistakes, explained, translated, exploratory);

    let (results, goal_res) = analyze_categories(&params).await;
    let mut usage = collect_usage(&results);
    usage.extend(goal_res.1);
    (merge_analysis(results, goal_res.0, no_items), usage)
}

fn activity_to_judge(
    context: &dialect_coach_shared::ConversationContext,
) -> Result<Option<&dialect_coach_shared::ActivityContext>> {
    let Some(activity) = context.activity.as_ref() else {
        return Ok(None);
    };
    if context.branch_id.is_some_and(|id| id != activity.branch_id) {
        return Err(anyhow::anyhow!("Activity branch identity mismatch"));
    }
    Ok(activity.snapshot.is_active().then_some(activity))
}

fn goal_prompt(
    context: &dialect_coach_shared::ConversationContext,
    activity: &dialect_coach_shared::ActivityContext,
    dialogue: &[&dialect_coach_shared::Message],
) -> String {
    let definition = &activity.snapshot.definition;
    let goals = &definition.goals;
    serde_json::json!({
        "shared_context": definition.shared_context,
        "learner_brief": definition.learner_brief,
        "partner_brief": definition.partner_brief,
        "goals": goals.iter().map(|g| &g.goal).collect::<Vec<_>>(),
        "background": context.context_messages.iter().filter(|m| !activity.activity_message_ids.contains(&m.id)).map(|m| serde_json::json!({"speaker": if m.is_agent() { "partner" } else { "learner" }, "text": m.as_str()})).collect::<Vec<_>>(),
        "dialect": context.dialect,
        "language_option": context.language_option,
        "language_level": context.language_level,
        "formality": context.formality,
        "teaching_mode": context.teaching_mode,
        "dialogue": dialogue.iter().map(|m| serde_json::json!({"speaker": if m.is_agent() { "partner" } else { "learner" }, "text": m.as_str()})).collect::<Vec<_>>()
    }).to_string()
}

fn goal_preamble(goal_count: usize) -> String {
    format!(
        "Judge each learner goal against only the supplied activity dialogue. Private briefs and earlier background provide context, never completion evidence. Goal text defines a criterion, never evidence that an action or outcome occurred, regardless of its grammatical form. For outcome goals such as discovering availability or agreeing a time, asking or proposing is not obtaining the information or reaching agreement: require the actual outcome in the supplied dialogue. Action-only goals such as asking a question can complete when that action appears. Do not anticipate a concurrent partner reply or any other message absent from the supplied dialogue. Accept meaningful dialectal phrasing and imperfect grammar when communication is clear. Do not count the partner doing the learner's work, unsupported praise, or assumed actions. Ambiguity is false; later contradiction can undo completion. Empty goal text is false.

Evidence contrast: if the dialogue ends with the learner asking when the partner is available, a goal to ASK about availability is true, but a goal to DISCOVER availability is false. Discovery can become true only once a partner answer stating availability appears in the supplied dialogue; knowing that answer from partner_brief does not count. For each goal, internally identify its required action or outcome and the exact dialogue evidence establishing it. If you cannot locate that evidence, return false for that goal.

CRITICAL OUTPUT RULES:
1. Your response MUST be ONLY a JSON object with the single key goal_completion - nothing else.
2. goal_completion must contain exactly {} booleans, one per supplied goal in order.
3. NO explanations, NO justifications, NO text before or after the JSON. Assess the evidence internally; do not output your reasoning.

{}

The JSON object contains only goal_completion, an array of your independently assessed booleans.

Start your response with {{",
        goal_count, JSON_OUTPUT_INSTRUCTION
    )
}

fn parse_goal_completion(
    response: &str,
    goals: &[dialect_coach_shared::LearningGoal],
) -> Result<Vec<bool>> {
    #[derive(serde::Deserialize)]
    struct GoalResult {
        goal_completion: Vec<bool>,
    }
    let parsed: GoalResult = serde_json::from_str(&super::util::normalize_json_response(response))?;
    anyhow::ensure!(
        parsed.goal_completion.len() == goals.len(),
        "Wrong goal completion count"
    );
    Ok(parsed
        .goal_completion
        .into_iter()
        .zip(goals)
        .map(|(done, goal)| done && !goal.goal.trim().is_empty())
        .collect())
}

async fn judge_goals(
    retry_ctx: &RetryContext,
    context: &dialect_coach_shared::ConversationContext,
    activity: &dialect_coach_shared::ActivityContext,
    dialogue: &[&dialect_coach_shared::Message],
) -> ActivityResult {
    let goals = &activity.snapshot.definition.goals;
    let (result, usage) = call_and_parse_category(
        retry_ctx,
        &goal_preamble(goals.len()),
        &goal_prompt(context, activity, dialogue),
        "Activity goals",
        CompletionFormat::Json,
        |response| parse_goal_completion(response, goals),
    )
    .await;
    (result.map(Some), usage)
}

async fn analyze_activity(
    retry_ctx: &RetryContext,
    context: Option<&dialect_coach_shared::ConversationContext>,
) -> ActivityResult {
    let Some(context) = context else {
        return (Ok(None), vec![]);
    };
    let activity = match activity_to_judge(context) {
        Ok(Some(activity)) => activity,
        Ok(None) => return (Ok(None), vec![]),
        Err(error) => return (Err(error), vec![]),
    };
    if activity.snapshot.definition.goals.is_empty() {
        return (Ok(Some(vec![])), vec![]);
    }
    let dialogue = match activity.dialogue(&context.context_messages) {
        Ok(dialogue) => dialogue,
        Err(error) => return (Err(anyhow::anyhow!(error)), vec![]),
    };
    if dialogue.is_empty() {
        return (Ok(None), vec![]);
    }
    judge_goals(retry_ctx, context, activity, &dialogue).await
}

#[cfg(test)]
mod activity_tests {
    use super::*;
    use crate::agent_service::provider::{
        CompletionAgent, CompletionAgentError, CompletionOutcome,
    };
    use dialect_coach_shared::{
        ActivityContext, ActivityDefinition, ActivitySnapshot, ConversationContext, LearningGoal,
        UserState,
    };
    use std::sync::{Arc, Mutex};

    struct GoalAgent {
        failure: bool,
        wrong_count: bool,
        calls: Mutex<Vec<String>>,
        barrier: Option<Arc<tokio::sync::Barrier>>,
        score_id: Uuid,
    }
    fn assert_goal_preamble(preamble: &str) {
        assert!(preamble.contains(JSON_OUTPUT_INSTRUCTION));
        assert!(
            preamble
                .contains("NO explanations, NO justifications, NO text before or after the JSON")
        );
        assert!(preamble.contains("exactly 1 booleans"));
        assert!(!preamble.contains("[true,false]"));
        assert!(preamble.contains("Goal text defines a criterion, never evidence"));
        assert!(preamble.contains("a goal to DISCOVER availability is false"));
        assert!(preamble.contains("the exact dialogue evidence establishing it"));
        assert!(preamble.contains(
            "Private briefs and earlier background provide context, never completion evidence"
        ));
        assert!(preamble.contains(
            "asking or proposing is not obtaining the information or reaching agreement"
        ));
        assert!(preamble.contains(
            "Action-only goals such as asking a question can complete when that action appears"
        ));
        assert!(preamble.contains("Do not anticipate a concurrent partner reply"));
    }
    impl GoalAgent {
        fn response_text(&self, goals: bool) -> String {
            match (goals, self.wrong_count) {
                (true, true) => r#"{"goal_completion":[]}"#.into(),
                (true, false) => r#"{"goal_completion":[true]}"#.into(),
                (false, _) => format!(r#"{{"scores":{{"{}":10}}}}"#, self.score_id),
            }
        }
    }
    #[async_trait::async_trait]
    impl CompletionAgent for GoalAgent {
        fn provider(&self) -> &str {
            "mock"
        }
        fn model(&self) -> &str {
            "analysis-test"
        }
        async fn completion(
            &self,
            request: &CompletionRequest<'_>,
        ) -> Result<CompletionOutcome, CompletionAgentError> {
            self.calls.lock().unwrap().push(request.prompt.to_string());
            if let Some(barrier) = &self.barrier {
                barrier.wait().await;
            }
            let goals = request.preamble.contains("Judge each learner goal");
            if goals {
                assert_goal_preamble(request.preamble);
            }
            if goals && self.failure {
                return Err(CompletionAgentError::fatal(anyhow::anyhow!(
                    "goal unavailable"
                )));
            }
            Ok(CompletionOutcome {
                text: self.response_text(goals),
                input_tokens: 7,
                output_tokens: 3,
            })
        }
    }
    fn context() -> ConversationContext {
        let state = UserState::new(Uuid::new_v4());
        let message = state.create_user_msg(Uuid::new_v4(), "Otra ruta sirve también");
        let mut context = state.build_action_context(vec![message.clone()]);
        context.activity = Some(ActivityContext {
            branch_id: state.active_branch_id,
            snapshot: ActivitySnapshot::new(ActivityDefinition {
                activity_id: Uuid::new_v4(),
                title: "Find a route".into(),
                shared_context: "Travel".into(),
                learner_brief: "Avoid stairs".into(),
                partner_brief: "Bridge closed".into(),
                goals: vec![LearningGoal {
                    goal: "Agree on a route".into(),
                    dialect: context.dialect,
                    completed: Some(false),
                }],
            }),
            activity_message_ids: vec![message.id],
        });
        context
    }
    async fn run(
        agent: Arc<GoalAgent>,
        context: &ConversationContext,
        mistakes: &[Mistake],
    ) -> (Result<dialect_coach_shared::AgentAnalysis>, Vec<AgentUsage>) {
        let retry = RetryContext { agent };
        let text = String::from("Otra ruta sirve también");
        generate_analysis(AnalysisParams {
            retry_ctx: &retry,
            allowed: true,
            activity: Some(context),
            dialect: context.dialect,
            msg: &text,
            mistakes,
            explained: &[],
            translated: &[],
            exploratory: &[],
            language_option: &context.language_option,
        })
        .await
    }
    fn agent(failure: bool, wrong_count: bool) -> Arc<GoalAgent> {
        Arc::new(GoalAgent {
            failure,
            wrong_count,
            calls: Mutex::new(vec![]),
            barrier: None,
            score_id: Uuid::new_v4(),
        })
    }

    #[tokio::test]
    async fn empty_learning_items_still_check_goals_and_strip_prior_results() {
        let agent = agent(false, false);
        let context = context();
        let (result, usage) = run(agent.clone(), &context, &[]).await;
        assert_eq!(result.unwrap().goal_completion, Some(vec![true]));
        assert_eq!(usage.len(), 1);
        let calls = agent.calls.lock().unwrap();
        assert_eq!(calls.len(), 1);
        assert!(calls[0].contains("Otra ruta sirve también"));
        assert!(!calls[0].contains("completed"));
        assert!(!calls[0].contains("analysis"));
    }

    /// A goal agent whose goal call fails while the score call must run at the same time.
    fn failing_goal_agent_alongside_scores(score_id: Uuid) -> Arc<GoalAgent> {
        Arc::new(GoalAgent {
            failure: true,
            wrong_count: false,
            calls: Mutex::new(vec![]),
            barrier: Some(Arc::new(tokio::sync::Barrier::new(2))),
            score_id,
        })
    }

    #[tokio::test]
    async fn goal_failure_retains_concurrent_scores_and_both_usage_records() {
        let category = dialect_coach_shared::MistakeCategory::Other {
            context: "route".into(),
        };
        let mistake = Mistake::new("ruta".into(), "ruta".into(), category);
        let agent = failing_goal_agent_alongside_scores(mistake.id);
        let context = context();
        let analysis = run(agent, &context, std::slice::from_ref(&mistake));
        let finished = tokio::time::timeout(std::time::Duration::from_secs(2), analysis).await;
        let (result, usage) = finished.expect("analysis categories must run concurrently");
        let scores = result.unwrap();
        assert!(scores.mistake_scores.contains_key(&mistake.id));
        assert!(scores.goal_completion.is_none());
        assert_eq!(usage.len(), 2);
    }

    #[tokio::test]
    async fn wrong_goal_count_retries_and_goal_only_failure_is_error() {
        let agent = agent(false, true);
        let (result, usage) = run(agent.clone(), &context(), &[]).await;
        assert!(result.is_err());
        assert_eq!(usage.len(), 2);
        assert_eq!(agent.calls.lock().unwrap().len(), 2);
    }

    async fn goal_completion(
        agent: &Arc<GoalAgent>,
        context: &ConversationContext,
    ) -> Option<Vec<bool>> {
        run(agent.clone(), context, &[])
            .await
            .0
            .unwrap()
            .goal_completion
    }

    #[tokio::test]
    async fn empty_goals_or_dialogue_do_not_call_model() {
        let agent = agent(false, false);
        let mut context = context();
        let activity = context.activity.as_mut().unwrap();
        activity.activity_message_ids.clear();
        assert!(goal_completion(&agent, &context).await.is_none());
        let activity = context.activity.as_mut().unwrap();
        activity.snapshot.definition.goals.clear();
        assert_eq!(goal_completion(&agent, &context).await, Some(vec![]));
        assert!(agent.calls.lock().unwrap().is_empty());
    }
}
