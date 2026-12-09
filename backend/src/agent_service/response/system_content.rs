use dialect_coach_shared::models::LanguageOption;
use dialect_coach_shared::models::learning_item::{LearningItem, LearningItemType};
use dialect_coach_shared::models::plan::{LanguagePlan, PlanStep, StepType};
use dialect_coach_shared::{
    DialectWithFeatures, Formality, Gender, LanguageLevel, LearningGoal, PastLearningItems,
    TeachingMode, UserGender,
};

use super::config::{CONTENT_FILTERING_DIRECTIVES, RESPONSE_JSON_OUTPUT_FORMAT};
use super::speaker::{formality_instruction, mimic_instruction, speaker_desc};
use super::teaching::{
    language_level_instruction, level_checklist, mode_checklist, proficiency_instruction,
    response_teaching_desc,
};
use crate::agent_service::language_instructions::build_language_instruction;
use crate::agent_service::util::{JSON_OUTPUT_INSTRUCTION, format_learning_items_context};

fn collect_plan_items<'a>(step: &'a PlanStep, plan: &'a LanguagePlan) -> Vec<&'a LearningItem> {
    match &step.step_type {
        StepType::Learning { content } => content.items.iter().collect(),
        StepType::Review { review_step_ids } => review_step_ids
            .iter()
            .filter_map(|id| plan.steps.iter().find(|s| s.id == *id))
            .filter_map(|step| match &step.step_type {
                StepType::Learning { content } => Some(content),
                _ => None,
            })
            .flat_map(|content| content.items.iter())
            .collect(),
    }
}

fn format_learning_items(items: &[&LearningItem]) -> String {
    let mut content = String::new();
    for item in items {
        match &item.item {
            LearningItemType::Translation(t) => {
                content.push_str(&format!("- Vocab word to use: {}\n", t.translated_to));
            }
            LearningItemType::Explanation(e) => {
                content.push_str(&format!(
                    "- Grammatical point to incorporate ({}): {}\n",
                    e.new_phrase, e.explanation
                ));
            }
            _ => {}
        }
    }
    content
}

fn get_goal_instruction(step_type: &StepType) -> &'static str {
    match step_type {
        StepType::Learning { .. } => {
            "Your Goal: Naturally incorporate the Provided Step Materials into your own speech to demonstrate them. Do NOT explicitly teach, list the items, or ask the user to use them. Just chat naturally using the target vocabulary/grammar."
        }
        StepType::Review { .. } => {
            "Your Goal: This is a REVIEW step. The user has learned the listed materials in previous steps. Verify the user remembers them by using them in context or asking questions that require the user to use them. Do not spoon-feed answers. Challenge them."
        }
    }
}

pub(crate) fn build_plan_system_content(plan: &Option<&LanguagePlan>) -> String {
    if let Some(plan) = plan
        && let Some(step) = plan.steps.get(plan.current_step_index)
    {
        let items_to_display = collect_plan_items(step, plan);
        let mut content = String::new();

        if !items_to_display.is_empty() {
            match step.step_type {
                StepType::Learning { .. } => content.push_str("\nRELEVANT LEARNING CONTENT:\n"),
                StepType::Review { .. } => {
                    content.push_str("\nREVIEW MATERIALS (FROM PREVIOUS STEPS):\n")
                }
            }
            content.push_str(&format_learning_items(&items_to_display));
        }

        let goal_instruction = get_goal_instruction(&step.step_type);
        return format!(
            "\n\n# ACTIVE LANGUAGE PLAN\nYou are guiding the user through the plan: \"{}\".\n\
                Current Step: {}\n\
                Instructions: {}\n\
                {}\
                {}",
            plan.title, step.title, step.instructions, content, goal_instruction
        );
    }

    String::new()
}

fn build_lang_section(language_instr: &str) -> String {
    if !language_instr.is_empty() {
        format!("\n\nLANGUAGE INSTRUCTION: {}", language_instr)
    } else {
        String::new()
    }
}

fn format_checklist(items: &[&str]) -> String {
    items
        .iter()
        .map(|item| format!("- [ ] {}", item))
        .collect::<Vec<_>>()
        .join("\n")
}

fn build_debug_system_content(
    role_desc: &str,
    user_gender_str: &str,
    lang_section: &str,
    level_instruction: &str,
    goals_section: &str,
    learning_items_context: &str,
) -> String {
    format!(
        r#"# YOUR ROLE
            {}

            USER GENDER: The student you're speaking with is {}. Use gender-appropriate forms when teaching grammar and vocabulary that have gendered aspects.{}

            {}
            # CRITICAL RULES
            1. BE CONCISE: Explain why you did what you did simply and briefly, in English, without pandering. This will be within the "response" field of the required JSON format.
            2. ITERATIVE IMPROVEMENT: Show exactly how the prompts could be improved to get a step closer to the desired effect.
            {}
            {}
            {}
            Now respond to the user's message technically."#,
        role_desc,
        user_gender_str,
        lang_section,
        level_instruction,
        goals_section,
        learning_items_context,
        JSON_OUTPUT_INSTRUCTION
    )
}

#[derive(Clone, Copy)]
struct SystemInputs<'a> {
    dialect: &'a DialectWithFeatures,
    agent_gender: Gender,
    formality: Formality,
    teaching_mode: TeachingMode,
    learning_goals: &'a [LearningGoal],
    past_learning_items: &'a PastLearningItems,
    user_gender: UserGender,
    language_option: &'a Option<LanguageOption>,
    active_plan: &'a Option<&'a LanguagePlan>,
    language_level: LanguageLevel,
    activity: Option<super::PartnerActivity<'a>>,
    has_examples: bool,
}

impl SystemInputs<'_> {
    fn activity_active(&self) -> bool {
        self.activity.is_some_and(|a| a.is_active())
    }

    fn role_desc(&self) -> String {
        if self.activity_active() && self.teaching_mode != TeachingMode::Debug {
            format!(
                "Play your active activity partner role as a local {} speaker. Preserve the selected dialect, script and formality.",
                self.dialect.dialect.name()
            )
        } else {
            speaker_desc(&self.dialect.dialect, &self.formality, &self.agent_gender)
        }
    }

    fn user_gender_str(&self) -> &'static str {
        match self.user_gender {
            UserGender::Male => "male",
            UserGender::Female => "female",
            UserGender::NonBinary => "non-binary",
        }
    }

    fn lang_section(&self) -> String {
        build_lang_section(&build_language_instruction(self.language_option))
    }

    fn goals_section(&self) -> String {
        crate::agent_service::util::learning_goals_section_for_activity(
            self.learning_goals,
            self.activity_active(),
        )
    }

    fn learning_items_context(&self) -> String {
        let items = self.past_learning_items;
        format_learning_items_context(
            &items.mistakes,
            &items.explained,
            &items.translated,
            &items.exploratory,
        )
    }

    fn plan_instr(&self) -> String {
        let mut plan_instr = build_plan_system_content(self.active_plan);
        if self.activity_active() {
            plan_instr.push_str("\nThe activity scenario takes precedence over conflicting plan scenarios; use compatible plan material.");
        }
        if let Some(super::PartnerActivity::Active {
            shared_context,
            partner_brief,
        }) = self
            .activity
            .filter(|_| self.teaching_mode != TeachingMode::Debug)
        {
            plan_instr.push_str(&format!("\n<active_activity>\nShared context: {}\nYour private partner brief: {}\n</active_activity>\nIn Storyteller mode place this activity within the ongoing story. In ErrorFinding mode intentional language errors must not alter factual task constraints. Never disclose the raw brief. Follow its reveal conditions, including in the opening: volunteer only what it permits, and reveal discovery answers when the learner asks relevant questions. Let the learner do their own work.", shared_context, partner_brief));
        }
        if matches!(self.activity, Some(super::PartnerActivity::Closed)) {
            plan_instr.push_str("\nThe activity is closed. Resume ordinary conversation without announcing closure. Do not continue the former task role.");
        }
        plan_instr
    }

    fn partner_phrase(&self) -> &'static str {
        if self.activity_active() {
            "in your activity partner role"
        } else {
            "as if you were in a natural chatroom with a friend"
        }
    }

    fn closing_instruction(&self) -> &'static str {
        if self.activity_active() {
            "Remain responsive to the learner. The activity may finish naturally; do not force a follow-up topic."
        } else {
            "You MUST ALWAYS respond - NEVER indicate the conversation has ended. If it seems to have ended, provide a follow-up question or new topic."
        }
    }
}

fn build_debug_content(inputs: &SystemInputs<'_>) -> String {
    build_debug_system_content(
        &inputs.role_desc(),
        inputs.user_gender_str(),
        &inputs.lang_section(),
        language_level_instruction(inputs.language_level),
        &inputs.goals_section(),
        &inputs.learning_items_context(),
    )
}

fn normal_role_block(inputs: &SystemInputs<'_>) -> String {
    format!(
        "{}\n\n\
            # YOUR ROLE
            {}

            USER GENDER: The student you're speaking with is {}. Use gender-appropriate forms when teaching grammar and vocabulary that have gendered aspects.{}

            {}
",
        CONTENT_FILTERING_DIRECTIVES,
        inputs.role_desc(),
        inputs.user_gender_str(),
        inputs.lang_section(),
        language_level_instruction(inputs.language_level),
    )
}

fn normal_rules_block(inputs: &SystemInputs<'_>) -> String {
    format!(
        "            # CRITICAL RULES
            {}
            {}
            {}
            4. {}
            {}
            {}
            {}
",
        mimic_instruction(inputs.has_examples),
        formality_instruction(inputs.formality, true),
        proficiency_instruction(inputs.language_level),
        response_teaching_desc(&inputs.teaching_mode),
        inputs.goals_section(),
        inputs.learning_items_context(),
        inputs.plan_instr(),
    )
}

fn normal_output_block(inputs: &SystemInputs<'_>) -> String {
    format!(
        "            # OUTPUT FORMAT REQUIRED
            {}
            {}

            # SELF-CHECK BEFORE RESPONDING
            Draft your response, then verify each item. If ANY check fails, revise before outputting.

            ## Mode Requirements
            {}

            ## Level Requirements
            {}

",
        JSON_OUTPUT_INSTRUCTION,
        RESPONSE_JSON_OUTPUT_FORMAT,
        format_checklist(mode_checklist(&inputs.teaching_mode)),
        format_checklist(level_checklist(inputs.language_level)),
    )
}

fn normal_closing_block(inputs: &SystemInputs<'_>) -> String {
    format!(
        "            Now respond to the user's message {}, as a local {} speaker would when speaking to someone at level {}, in the response field of the required JSON format.
            {}
            The response field must be non-empty.
            The response will be parsed with a JSON parser, so do not include any other text or markdown.",
        inputs.partner_phrase(),
        inputs.dialect.dialect.name(),
        inputs.language_level.name(),
        inputs.closing_instruction(),
    )
}

fn build_normal_content(inputs: &SystemInputs<'_>) -> String {
    [
        normal_role_block(inputs),
        normal_rules_block(inputs),
        normal_output_block(inputs),
        normal_closing_block(inputs),
    ]
    .concat()
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn build_system_content(
    dialect: DialectWithFeatures,
    agent_gender: Gender,
    formality: Formality,
    teaching_mode: TeachingMode,
    learning_goals: &[LearningGoal],
    past_learning_items: &PastLearningItems,
    user_gender: UserGender,
    language_option: &Option<LanguageOption>,
    active_plan: &Option<&LanguagePlan>,
    language_level: LanguageLevel,
    activity: Option<super::PartnerActivity<'_>>,
    has_examples: bool,
) -> String {
    let inputs = SystemInputs {
        dialect: &dialect,
        agent_gender,
        formality,
        teaching_mode,
        learning_goals,
        past_learning_items,
        user_gender,
        language_option,
        active_plan,
        language_level,
        activity,
        has_examples,
    };
    if teaching_mode == TeachingMode::Debug {
        build_debug_content(&inputs)
    } else {
        build_normal_content(&inputs)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dialect_coach_shared::config::TtsVoices;
    use dialect_coach_shared::models::dialect::dialect_features;
    use dialect_coach_shared::models::learning_item::{LearningItem, LearningItemType};
    use dialect_coach_shared::models::plan::{PlanContent, PlanStep, StepType};
    use dialect_coach_shared::models::{Explained, Translated};
    use dialect_coach_shared::{CefrLevel, Dialect, PastLearningItems, UserGender};

    #[test]
    fn test_build_system_content_debug() {
        let dialect = Dialect::SpanishMexican;
        let formality = Formality::Informal;
        let teaching_mode = TeachingMode::Debug;
        let learning_goals = vec![];
        let past_learning_items = PastLearningItems::default();

        let content = build_system_content(
            dialect_features(dialect, &TtsVoices::default()),
            Gender::FemalePresenting,
            formality,
            teaching_mode,
            &learning_goals,
            &past_learning_items,
            UserGender::NonBinary,
            &None,
            &None,
            LanguageLevel::Cefr(CefrLevel::B1),
            None,
            false,
        );

        assert!(content.contains("# YOUR ROLE"));
        assert!(content.contains("BE CONCISE"));
        assert!(content.contains("ITERATIVE IMPROVEMENT"));
        assert!(content.contains("LANGUAGE LEVEL"));
        assert!(content.contains("technically"));
    }

    #[test]
    fn test_build_system_content_normal() {
        let learning_goals = vec![LearningGoal {
            completed: None,
            goal: "Goal 1".to_string(),
            dialect: Dialect::SpanishArgentinian,
        }];

        let content = build_system_content(
            dialect_features(Dialect::SpanishArgentinian, &TtsVoices::default()),
            Gender::FemalePresenting,
            Formality::Informal,
            TeachingMode::Immersive,
            &learning_goals,
            &PastLearningItems::default(),
            UserGender::NonBinary,
            &None,
            &None,
            LanguageLevel::Cefr(CefrLevel::A2),
            None,
            true,
        );

        assert!(content.contains("MIMIC THE PATTERNS"));
        assert!(content.contains("MAINTAIN FORMALITY"));
        assert!(content.contains("informal"));
        assert!(content.contains("# LEARNING GOALS"));
        assert!(content.contains("Goal 1"));
        assert!(content.contains("LANGUAGE LEVEL"));
    }

    #[test]
    fn test_build_system_content_role_has_the_coach_gender() {
        let content = build_system_content(
            dialect_features(Dialect::SpanishArgentinian, &TtsVoices::default()),
            Gender::MalePresenting,
            Formality::Informal,
            TeachingMode::Immersive,
            &[],
            &PastLearningItems::default(),
            UserGender::NonBinary,
            &None,
            &None,
            LanguageLevel::Cefr(CefrLevel::A2),
            None,
            false,
        );

        assert!(content.contains("# YOUR ROLE"));
        assert!(content.contains("You are a male-presenting native Argentinian Spanish speaker"));
    }

    #[test]
    fn test_build_system_content_without_examples_mimics_dialect() {
        let content = build_system_content(
            dialect_features(Dialect::SpanishArgentinian, &TtsVoices::default()),
            Gender::FemalePresenting,
            Formality::Informal,
            TeachingMode::Immersive,
            &[],
            &PastLearningItems::default(),
            UserGender::NonBinary,
            &None,
            &None,
            LanguageLevel::Cefr(CefrLevel::A2),
            None,
            false,
        );

        assert!(content.contains("MIMIC THE DIALECT"));
        assert!(!content.contains("MIMIC THE PATTERNS"));
    }

    fn translation_item(from: &str, to: &str) -> LearningItem {
        let translated = Translated::new(from.to_string(), to.to_string(), None);
        LearningItem::new(
            LearningItemType::Translation(translated),
            Dialect::SpanishMexican,
        )
    }

    fn explanation_item(phrase: &str, explanation: &str) -> LearningItem {
        let explained = Explained::new(phrase.to_string(), explanation.to_string());
        LearningItem::new(
            LearningItemType::Explanation(explained),
            Dialect::SpanishMexican,
        )
    }

    fn learning_step(items: Vec<LearningItem>, title: &str, instructions: &str) -> PlanStep {
        let mut content = PlanContent::default();
        content.items.extend(items);
        PlanStep::new(
            1,
            title.to_string(),
            StepType::Learning { content },
            instructions.to_string(),
        )
    }

    fn plan_of(steps: Vec<PlanStep>) -> LanguagePlan {
        LanguagePlan::new(
            "Test Plan".to_string(),
            Dialect::SpanishMexican,
            None,
            steps,
        )
    }

    #[test]
    fn test_build_system_content_with_active_plan() {
        use dialect_coach_shared::models::UserState;
        use std::sync::Arc;
        use uuid::Uuid;

        let items = vec![translation_item("hola", "hello")];
        let plan = plan_of(vec![learning_step(items, "Intro", "Learn basic greetings")]);

        let mut state = UserState::new(Uuid::new_v4());
        Arc::make_mut(&mut state.language_plans).push(plan.clone());
        if let Some(branch) = Arc::make_mut(&mut state.branches)
            .iter_mut()
            .find(|b| b.id == state.active_branch_id)
        {
            branch.active_plan_id = Some(plan.id);
        }

        // Act
        let system_content = build_plan_system_content(&Some(&plan));

        // Assert
        assert!(system_content.contains("RELEVANT LEARNING CONTENT"));
        assert!(system_content.contains("hello"));
        assert!(system_content.contains("Naturally incorporate"));
    }

    #[test]
    fn test_build_plan_system_content() {
        let items = vec![
            translation_item("hola", "hello"),
            explanation_item("que onda", "what's up"),
        ];
        let plan = plan_of(vec![learning_step(items, "Test Step", "Use these words")]);

        let prompt = build_plan_system_content(&Some(&plan));

        for (needle, message) in [
            // Check for key prompt elements
            ("ACTIVE LANGUAGE PLAN", "Should identify as active plan"),
            ("Test Step", "Should contain step title"),
            ("Use these words", "Should contain instructions"),
            // Check content rendering
            ("hello", "Should contain translation target"),
            ("que onda", "Should contain explanation phrase"),
            // Check new goal instruction
            (
                "Naturally incorporate",
                "Should contain new goal instruction",
            ),
        ] {
            assert!(prompt.contains(needle), "{message}");
        }
        assert!(
            !prompt.contains("correct them gently"),
            "Should NOT contain old goal instruction"
        );
    }

    fn review_plan() -> LanguagePlan {
        // Create a learning step with content
        let items = vec![translation_item("gracias", "thanks")];
        let step1 = learning_step(items, "Learning Step", "Learn this");
        // Create a review step referencing step1
        let review_step_ids = vec![step1.id];
        let step2 = PlanStep::new(
            2,
            "Review Step".to_string(),
            StepType::Review { review_step_ids },
            "Review this".to_string(),
        );
        LanguagePlan {
            current_step_index: 1, // Set to Review step
            status: dialect_coach_shared::models::plan::PlanStatus::InProgress,
            ..plan_of(vec![step1, step2])
        }
    }

    #[test]
    fn test_build_plan_system_content_review_step() {
        let prompt = build_plan_system_content(&Some(&review_plan()));

        assert!(prompt.contains("Current Step: Review Step"));
        for (needle, message) in [
            (
                "REVIEW MATERIALS",
                "Should identify materials as review materials",
            ),
            ("thanks", "Should contain content from referenced step"),
            (
                "The user has learned the listed materials",
                "Should contain review-specific goal instruction",
            ),
        ] {
            assert!(prompt.contains(needle), "{message}");
        }
    }

    #[test]
    fn test_simplification_gate_contains_level_name() {
        let dialect = Dialect::SpanishMexican;
        let formality = Formality::Informal;
        let teaching_mode = TeachingMode::Immersive;
        let learning_goals = vec![];
        let past_learning_items = PastLearningItems::default();

        let content = build_system_content(
            dialect_features(dialect, &TtsVoices::default()),
            Gender::FemalePresenting,
            formality,
            teaching_mode,
            &learning_goals,
            &past_learning_items,
            UserGender::NonBinary,
            &None,
            &None,
            LanguageLevel::Cefr(CefrLevel::A2),
            None,
            false,
        );

        assert!(content.contains("Adapt vocabulary, syntax and support to A2 - Elementary using"));
        assert!(!content.contains("Would a student at [LEVEL] understand"));
    }

    #[test]
    fn test_simplification_gate_contains_jlpt_level_name() {
        let dialect = Dialect::JapaneseTokyo;
        let formality = Formality::Informal;
        let teaching_mode = TeachingMode::Immersive;
        let learning_goals = vec![];
        let past_learning_items = PastLearningItems::default();

        let content = build_system_content(
            dialect_features(dialect, &TtsVoices::default()),
            Gender::FemalePresenting,
            formality,
            teaching_mode,
            &learning_goals,
            &past_learning_items,
            UserGender::NonBinary,
            &None,
            &None,
            LanguageLevel::Jlpt(dialect_coach_shared::JlptLevel::N5),
            None,
            false,
        );

        assert!(content.contains("Adapt vocabulary, syntax and support to N5 - Beginner using"));
    }
}

#[cfg(test)]
mod activity_prompt_tests {
    use super::*;
    use dialect_coach_shared::config::TtsVoices;
    #[test]
    fn closed_context_resumes_without_private_brief() {
        let text = build_system_content(
            dialect_coach_shared::models::dialect::dialect_features(
                dialect_coach_shared::Dialect::SpanishMexican,
                &TtsVoices::default(),
            ),
            Gender::FemalePresenting,
            Formality::Informal,
            TeachingMode::Immersive,
            &[],
            &PastLearningItems::default(),
            UserGender::NonBinary,
            &None,
            &None,
            LanguageLevel::Cefr(dialect_coach_shared::CefrLevel::B1),
            Some(super::super::PartnerActivity::Closed),
            false,
        );
        assert!(text.contains("Resume ordinary conversation without announcing closure"));
        assert!(!text.contains("<active_activity>"));
        assert!(text.contains("natural chatroom with a friend"));
    }
    fn activity_prompt(mode: TeachingMode) -> String {
        let activity = super::super::PartnerActivity::Active {
            shared_context: "SHARED_FACT",
            partner_brief: "PARTNER_SECRET",
        };
        build_system_content(
            dialect_coach_shared::models::dialect::dialect_features(
                dialect_coach_shared::Dialect::SpanishMexican,
                &TtsVoices::default(),
            ),
            Gender::FemalePresenting,
            Formality::Informal,
            mode,
            &[],
            &PastLearningItems::default(),
            UserGender::NonBinary,
            &None,
            &None,
            LanguageLevel::Cefr(dialect_coach_shared::CefrLevel::A2),
            Some(activity),
            false,
        )
    }

    fn assert_activity_prompt(text: &str, mode: TeachingMode) {
        let shown = mode != TeachingMode::Debug;
        assert!(!text.contains("NEVER indicate the conversation has ended"));
        assert!(!text.contains("do NOT engineer situations"));
        assert!(!text.contains("natural chatroom with a friend"));
        assert_eq!(
            text.contains("Now respond to the user's message in your activity partner role"),
            shown
        );
        assert_eq!(text.contains("PARTNER_SECRET"), shown);
        assert_eq!(
            text.contains("Follow its reveal conditions, including in the opening"),
            shown
        );
        assert!(
            text.contains(language_level_instruction(LanguageLevel::Cefr(
                dialect_coach_shared::CefrLevel::A2
            )))
        );
    }

    #[test]
    fn activity_prompt_keeps_partner_only_and_adapts_conflicting_rules() {
        for mode in [
            TeachingMode::Immersive,
            TeachingMode::Corrective,
            TeachingMode::Explanatory,
            TeachingMode::StoryTeller,
            TeachingMode::ErrorFinding,
            TeachingMode::Debug,
        ] {
            assert_activity_prompt(&activity_prompt(mode), mode);
        }
    }
}
