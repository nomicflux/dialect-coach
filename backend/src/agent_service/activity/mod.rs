use super::{
    provider::{CompletionAgent, CompletionFormat, CompletionRequest},
    response::{
        activity_level_instruction, extract_gender_from_dialect, formality_instruction,
        mimic_instruction, proficiency_instruction, speaker_desc,
    },
    retry::retry_completion_call,
    util::normalize_json_response,
};
use anyhow::{Result, ensure};
use dialect_coach_shared::config::TtsVoices;
use dialect_coach_shared::{
    ActivityDefinition, AgentUsage, ConversationContext, GenerateActivityRequest, LearningGoal,
};

#[derive(serde::Deserialize, schemars::JsonSchema)]
struct AuthoredActivity {
    title: String,
    shared_context: String,
    learner_brief: String,
    partner_brief: String,
    goals: Vec<String>,
}

fn validate(authored: &AuthoredActivity) -> Result<()> {
    ensure!(
        [
            &authored.title,
            &authored.shared_context,
            &authored.learner_brief,
            &authored.partner_brief
        ]
        .iter()
        .all(|s| !s.trim().is_empty()),
        "Activity text must not be empty"
    );
    ensure!(
        !authored.goals.is_empty() && authored.goals.iter().all(|g| !g.trim().is_empty()),
        "Activity needs nonempty goals"
    );
    Ok(())
}

fn parse(text: &str, request: &GenerateActivityRequest) -> Result<ActivityDefinition> {
    let authored: AuthoredActivity = serde_json::from_str(&normalize_json_response(text))?;
    validate(&authored)?;
    Ok(ActivityDefinition {
        activity_id: uuid::Uuid::new_v4(),
        title: authored.title,
        shared_context: authored.shared_context,
        learner_brief: authored.learner_brief,
        partner_brief: authored.partner_brief,
        goals: authored
            .goals
            .into_iter()
            .map(|goal| LearningGoal {
                goal,
                dialect: request.context.dialect,
                completed: None,
            })
            .collect(),
    })
}

fn precondition_error(
    agent: &dyn CompletionAgent,
    request: &GenerateActivityRequest,
) -> Option<anyhow::Error> {
    let mismatch = request
        .context
        .branch_id
        .is_some_and(|id| id != request.branch_id)
        || request
            .context
            .activity
            .as_ref()
            .is_some_and(|a| a.branch_id != request.branch_id);
    if mismatch {
        return Some(anyhow::anyhow!("Activity branch identity mismatch"));
    }
    (!agent.supports_temperature()).then(|| {
        anyhow::anyhow!(
            "Activity creation requires a planning integration that can transmit temperature 0.7"
        )
    })
}

fn authoring_prompt(request: &GenerateActivityRequest) -> String {
    let context = &request.context;
    serde_json::json!({
        "description": request.description, "dialect": context.dialect,
        "script": context.language_option, "formality": context.formality,
        "teaching_mode": context.teaching_mode, "proficiency": context.language_level,
        "plan": context.active_plan, "learning_goals": context.learning_goals,
        "user_gender": context.user_gender,
        "previous_activity": context.activity.as_ref().map(|activity| serde_json::json!({
            "definition": activity.snapshot.definition,
            "lifecycle": activity.snapshot.lifecycle,
        })),
        "learning_context": { "mistakes": context.past_mistakes, "explained": context.past_explained, "translated": context.past_translated, "exploratory": context.past_exploratory },
        "dialogue": context.context_messages.iter().map(|m| serde_json::json!({"speaker": if m.is_agent() { "partner" } else { "learner" }, "text": m.as_str()})).collect::<Vec<_>>()
    }).to_string()
}

fn authoring_preamble(context: &ConversationContext, voices: &TtsVoices) -> String {
    let language_instruction =
        super::language_instructions::build_language_instruction(&context.language_option);
    let dialect = dialect_coach_shared::dialect_features(context.dialect, voices);
    let speaker = speaker_desc(
        &context.dialect,
        &context.formality,
        &extract_gender_from_dialect(&dialect),
    );
    // Authoring has conversation context, but no retrieved dialect examples.
    let dialect_rule = mimic_instruction(false);
    let formality_rule = formality_instruction(context.formality, false);
    let proficiency_rule = proficiency_instruction(context.language_level);
    let mut preamble = format!(
        "{speaker}\n\n{language_instruction}\n\n{dialect_rule}\n{formality_rule}\n{proficiency_rule}\n\nAuthor a short communicative activity for this conversation. Follow the optional description. When none is supplied, choose a new communicative task that fits the conversation's current situation and established facts. Use what has already happened as the starting point. Do not recreate the previous activity or ask the learner to repeat work already accomplished in the dialogue. Give the learner a meaningfully different purpose; changing only names, objects, or wording does not make a new activity. Related topics and useful language may recur. Preserve established outcomes rather than resetting the situation. If the conversation is empty, choose from the settings. Use prose, not a fixed recipe catalogue. Normally give one to three concrete observable goals, allowing different successful approaches, without a turn deadline. Distinguish shared context, private learner brief, and hidden partner facts/constraints; partner facts must be usable without the learner's private brief. Keep partner-only facts, values and reasons solely in partner_brief: never reveal them in title, shared_context, learner_brief or goals. Public goals must describe observable learner work, not disclose answers the learner must discover. The app automatically requests a partner opening before the learner sends a message; make both briefs fit that opening. When the task involves discovering information, make partner_brief self-contained about what may be volunteered in the opening and which facts to reveal only in response to relevant learner questions; do not volunteer the answers the learner is meant to discover. State these reveal conditions in ordinary prose without scripting an exchange. Before returning JSON, check each public field for hidden-answer leakage. The learner brief must stand alone and include the shared context needed to begin. Preserve known facts, dialect, script, formality and story continuity. Proficiency is not age. Write learner_brief and every goals string in the target dialect and script at the learner's stated proficiency, or only slightly above it, using the same proficiency guidance below. Use familiar vocabulary, short direct sentences and clear action verbs; allow only occasional unfamiliar language whose meaning is supported by context. Keep the concrete task and outcomes intact: simplify the wording rather than making the activity childish or removing its purpose. Write these as instructions addressed directly to the learner, using language they can already understand, rather than abstract descriptions of learning outcomes. At beginner levels, give one simple action per sentence and split multi-step goals into short sentences. Before returning, read each instruction as the learner and rewrite wording that requires more proficiency than the task itself. Apply the requested script to the instructions themselves as well as to any examples; check every learner-facing field against the script setting. Make the information demands manageable and a successful route feasible under these exact response limits: {}. Internally work through a short successful exchange, but do not output that exchange or prescribe dialogue. Return only JSON with nonempty string fields title, shared_context, learner_brief, partner_brief, and goals as a nonempty array of strings.",
        activity_level_instruction(context.language_level)
    );
    preamble.push_str(&format!(
        "\nWrite learner_brief and every goal in {}.",
        context.dialect.name()
    ));
    preamble
}

async fn complete(
    agent: &dyn CompletionAgent,
    preamble: &str,
    prompt: &str,
) -> (Result<String>, Vec<AgentUsage>) {
    let completion = CompletionRequest {
        format: CompletionFormat::Structured(schemars::schema_for!(AuthoredActivity)),
        preamble,
        prompt,
        history: &[],
        max_tokens: 4096,
        temperature: 0.7,
    };
    retry_completion_call(agent, &completion, 3).await
}

async fn author(
    agent: &dyn CompletionAgent,
    request: &GenerateActivityRequest,
    prompt: &str,
    mut preamble: String,
) -> (Result<ActivityDefinition>, Vec<AgentUsage>) {
    let mut usage = vec![];
    for attempt in 0..2 {
        let (result, calls) = complete(agent, &preamble, prompt).await;
        usage.extend(calls);
        let text = match result {
            Ok(text) => text,
            Err(error) => return (Err(error), usage),
        };
        match parse(&text, request) {
            Ok(activity) => return (Ok(activity), usage),
            Err(error) if attempt == 0 => preamble.push_str(&format!(
                "\nPrevious attempt failed: {error}. Return the required JSON."
            )),
            Err(error) => return (Err(error), usage),
        }
    }
    unreachable!()
}

pub async fn generate(
    agent: &dyn CompletionAgent,
    request: &GenerateActivityRequest,
    voices: &TtsVoices,
) -> (Result<ActivityDefinition>, Vec<AgentUsage>) {
    if let Some(error) = precondition_error(agent, request) {
        return (Err(error), vec![]);
    }
    let prompt = authoring_prompt(request);
    author(
        agent,
        request,
        &prompt,
        authoring_preamble(&request.context, voices),
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent_service::provider::{CompletionAgentError, CompletionOutcome};
    use std::sync::Mutex;
    struct Author {
        calls: Mutex<Vec<(f64, String, String)>>,
    }
    #[async_trait::async_trait]
    impl CompletionAgent for Author {
        fn provider(&self) -> &str {
            "test"
        }
        fn model(&self) -> &str {
            "test-author"
        }
        fn supports_temperature(&self) -> bool {
            true
        }
        async fn completion(
            &self,
            request: &CompletionRequest<'_>,
        ) -> Result<CompletionOutcome, CompletionAgentError> {
            assert!(request.history.is_empty());
            assert_eq!(request.max_tokens, 4096);
            let mut calls = self.calls.lock().unwrap();
            calls.push((
                request.temperature,
                request.prompt.to_string(),
                request.preamble.to_string(),
            ));
            Ok(CompletionOutcome {
                text: if calls.len() == 1 {
                    "bad JSON".into()
                } else {
                    r#"{"title":"Choose dinner","shared_context":"Dinner together","learner_brief":"Find a meal","partner_brief":"Only rice and beans remain","goals":["Agree on a meal"]}"#.into()
                },
                input_tokens: 10,
                output_tokens: 5,
            })
        }
    }
    type Case = (
        dialect_coach_shared::Dialect,
        Option<dialect_coach_shared::LanguageOption>,
        dialect_coach_shared::Formality,
        dialect_coach_shared::LanguageLevel,
    );
    fn cases() -> [Case; 3] {
        use dialect_coach_shared::{
            ArabicScript, CefrLevel, Dialect, Formality, JapaneseScript, JlptLevel, LanguageLevel,
            LanguageOption,
        };
        [
            (
                Dialect::JapaneseTokyo,
                Some(LanguageOption::Japanese(JapaneseScript::KanjiWithRuby)),
                Formality::Informal,
                LanguageLevel::Jlpt(JlptLevel::N4),
            ),
            (
                Dialect::ArabicLevantine,
                Some(LanguageOption::Arabic(ArabicScript::Naskh)),
                Formality::Slang,
                LanguageLevel::Cefr(CefrLevel::A2),
            ),
            (
                Dialect::SpanishArgentinian,
                None,
                Formality::ProfessionalCasual,
                LanguageLevel::Cefr(CefrLevel::B2),
            ),
        ]
    }
    fn request_for((dialect, script, formality, level): Case) -> GenerateActivityRequest {
        let state = dialect_coach_shared::UserState::new(uuid::Uuid::new_v4());
        let mut context = state.build_action_context(vec![]);
        context.dialect = dialect;
        context.language_option = script;
        context.formality = formality;
        context.language_level = level;
        GenerateActivityRequest {
            user_id: state.user_id,
            branch_id: state.active_branch_id,
            description: None,
            context,
        }
    }
    fn assert_payload(prompt: &str, (dialect, script, formality, level): Case) {
        let payload: serde_json::Value = serde_json::from_str(prompt).unwrap();
        assert_eq!(payload["dialect"], serde_json::json!(dialect));
        assert_eq!(payload["script"], serde_json::json!(script));
        assert_eq!(payload["formality"], serde_json::json!(formality));
        assert_eq!(payload["proficiency"], serde_json::json!(level));
    }
    fn assert_speaker_and_script(preamble: &str, (dialect, script, formality, _): Case) {
        let features = dialect_coach_shared::dialect_features(dialect, &TtsVoices::default());
        assert!(preamble.contains(&speaker_desc(
            &dialect,
            &formality,
            &extract_gender_from_dialect(&features)
        )));
        assert!(
            preamble.contains(
                &super::super::language_instructions::build_language_instruction(&script)
            )
        );
    }
    fn assert_rules(preamble: &str, (_, _, formality, level): Case) {
        assert!(preamble.contains(mimic_instruction(false)));
        assert!(preamble.contains(&formality_instruction(formality, false)));
        assert_eq!(
            preamble.matches(activity_level_instruction(level)).count(),
            1
        );
        assert!(preamble.contains(&proficiency_instruction(level)));
        assert!(!preamble.contains("shown in the examples"));
        assert!(!preamble.contains("\"response\""));
        assert!(preamble.contains("Return only JSON with nonempty string fields title, shared_context, learner_brief, partner_brief, and goals as a nonempty array of strings."));
    }
    #[tokio::test]
    async fn shared_language_instructions_reach_authoring_request() {
        for case in cases() {
            let author = Author {
                calls: Mutex::new(vec![]),
            };
            let (result, _) = generate(&author, &request_for(case), &TtsVoices::default()).await;
            assert!(result.is_ok());
            for (temperature, prompt, preamble) in author.calls.lock().unwrap().iter() {
                assert_payload(prompt, case);
                assert_eq!(*temperature, 0.7);
                assert_speaker_and_script(preamble, case);
                assert_rules(preamble, case);
            }
        }
    }
    fn assert_retry_call(
        (temperature, prompt, preamble): &(f64, String, String),
        level: dialect_coach_shared::LanguageLevel,
    ) {
        assert!(*temperature == 0.7 && prompt.contains("Cook something"));
        assert!(preamble.contains("Write learner_brief and every goals string"));
        assert!(preamble.contains(super::super::response::activity_level_instruction(level)));
        assert!(
            preamble
                .contains("Keep partner-only facts, values and reasons solely in partner_brief")
        );
        assert!(
            preamble.contains("never reveal them in title, shared_context, learner_brief or goals")
        );
        assert!(preamble.contains("Public goals must describe observable learner work, not disclose answers the learner must discover"));
        assert!(preamble.contains(
            "automatically requests a partner opening before the learner sends a message"
        ));
        assert!(preamble.contains(
            "make partner_brief self-contained about what may be volunteered in the opening"
        ));
        assert!(preamble.contains("reveal only in response to relevant learner questions"));
    }
    #[tokio::test]
    async fn author_preserves_temperature_description_and_retry_usage() {
        let state = dialect_coach_shared::UserState::new(uuid::Uuid::new_v4());
        let request = GenerateActivityRequest {
            user_id: state.user_id,
            branch_id: state.active_branch_id,
            description: Some("Cook something".into()),
            context: state.build_action_context(vec![]),
        };
        let author = Author {
            calls: Mutex::new(vec![]),
        };
        let (result, usage) = generate(&author, &request, &TtsVoices::default()).await;
        let activity = result.unwrap();
        assert_eq!(activity.goals[0].dialect, request.context.dialect);
        assert_eq!(activity.goals[0].completed, None);
        assert_eq!(usage.len(), 2);
        for call in author.calls.lock().unwrap().iter() {
            assert_retry_call(call, request.context.language_level);
        }
    }
}
