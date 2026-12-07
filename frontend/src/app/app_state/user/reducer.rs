use super::actions::SettingsAction::*;
use super::actions::{
    BranchAction, LearningAction, MessageAction, PlanAction, SettingsAction, UserStateAction,
};
use super::helpers::*;
use dialect_coach_shared::UserState;
use dialect_coach_shared::models::{
    BranchSettings, ConversationBranch, Dialect, Language, LanguageOptions,
};
use dialect_coach_shared::{AgentAnalysis, LearningGoal, LearningItem, LearningItemType};

pub(crate) fn reduce_message(next: &mut UserState, action: MessageAction) {
    use MessageAction::*;
    use std::sync::Arc;
    match action {
        Add(msg) => add_message(next, msg),
        Reply { message, origin } => apply_reply(next, message, origin),
        Delete(id) => {
            next.conversation_history =
                Arc::new(delete_message((*next.conversation_history).clone(), id));
            invalidate_message_activities(next, id);
            next.branches = Arc::new(remove_message_from_branches((*next.branches).clone(), id));
        }
        UndoDelete(deleted) => {
            restore_deleted_message(next, &deleted);
            invalidate_message_activities(next, deleted.message.id);
        }
    }
}

fn add_message(next: &mut UserState, msg: dialect_coach_shared::Message) {
    add_message_to_branch(next, msg, next.active_branch_id);
}

fn add_message_to_branch(
    next: &mut UserState,
    mut msg: dialect_coach_shared::Message,
    branch_id: uuid::Uuid,
) {
    use std::sync::Arc;
    let branch = Arc::make_mut(&mut next.branches)
        .iter_mut()
        .find(|b| b.id == branch_id);
    if branch.is_none() {
        return;
    }
    msg.activity_snapshot_id = branch
        .as_ref()
        .and_then(|b| b.activity_snapshots.last())
        .map(|s| s.snapshot_id);
    msg.parent_id = branch.as_ref().and_then(|b| b.leaf_message_id);
    let new_msg_id = msg.id;
    Arc::make_mut(&mut next.conversation_history).push(msg);
    if let Some(branch) = branch {
        branch.message_ids.push(new_msg_id);
        branch.leaf_message_id = Some(new_msg_id);
    }
}

fn restore_deleted_message(next: &mut UserState, deleted: &super::actions::DeletedMessage) {
    use std::sync::Arc;
    next.conversation_history = Arc::new(undo_delete_message(
        (*next.conversation_history).clone(),
        deleted,
    ));
    next.branches = Arc::new(restore_message_to_branch((*next.branches).clone(), deleted));
}

pub(crate) fn reduce_learning(next: &mut UserState, action: LearningAction) {
    reduce_learning_at(
        next,
        action,
        next.active_branch_dialect(),
        next.active_branch_plan_id(),
    );
}

fn reduce_learning_at(
    next: &mut UserState,
    action: LearningAction,
    dialect: dialect_coach_shared::Dialect,
    plan_id: Option<uuid::Uuid>,
) {
    use LearningAction::*;
    use std::sync::Arc;
    match action {
        AddItems(mistakes, explained, translated, exploratory) => {
            next.learning_items = Arc::new(add_learning_items_to_vec(
                (*next.learning_items).clone(),
                mistakes,
                explained,
                translated,
                exploratory,
                dialect,
            ));
        }
        UpdateScores(analysis) => {
            next.learning_items = Arc::new(apply_score_updates(
                (*next.learning_items).clone(),
                &analysis,
            ));
            promote_plan_items(next, &analysis, plan_id);
            check_step_completion(next, plan_id);
        }
        DeleteItem(id) => {
            next.learning_items =
                Arc::new(delete_learning_item((*next.learning_items).clone(), id));
        }
        UndoDeleteItem(item) => {
            next.learning_items = Arc::new(undo_delete_learning_item(
                (*next.learning_items).clone(),
                item,
            ));
        }
        AddGoal(target, text) => edit_goals(next, target, |goals, dialect| {
            *goals = add_learning_goal(
                std::mem::take(goals),
                LearningGoal {
                    goal: text,
                    dialect,
                    completed: None,
                },
            );
        }),
        DeleteGoal(target, index) => edit_goals(next, target, |goals, _| {
            if index < goals.len() {
                *goals = delete_learning_goal(std::mem::take(goals), index);
            }
        }),
        UpdateGoal(target, index, text) => edit_goals(next, target, |goals, _| {
            if let Some(goal) = goals.get_mut(index) {
                goal.goal = text;
            }
        }),
    }
}

pub(crate) fn reduce_branch(next: &mut UserState, action: BranchAction) {
    use BranchAction::*;
    use std::sync::Arc;
    match action {
        ActivityGenerated {
            branch_id,
            expected_head,
            definition,
        } => {
            if let Some(branch) = Arc::make_mut(&mut next.branches)
                .iter_mut()
                .find(|b| b.id == branch_id)
                && branch.leaf_message_id == expected_head
                && !branch
                    .activity_snapshots
                    .last()
                    .is_some_and(|s| s.is_active())
            {
                branch
                    .activity_snapshots
                    .push(dialect_coach_shared::ActivitySnapshot::new(definition));
            }
        }
        ActivityChecked { origin, analysis } => {
            apply_activity_check(next, &origin, analysis.goal_completion.as_deref());
        }
        EndActivity {
            branch_id,
            activity_id,
        } => {
            if let Some(branch) = Arc::make_mut(&mut next.branches)
                .iter_mut()
                .find(|b| b.id == branch_id)
                && let Some(current) = branch.activity_snapshots.last()
                && current.is_active()
                && current.definition.activity_id == activity_id
            {
                let mut closed = current.clone();
                closed.snapshot_id = uuid::Uuid::new_v4();
                closed.lifecycle = dialect_coach_shared::ActivityLifecycle::Closed {
                    closed_at: chrono::Utc::now(),
                };
                branch.activity_snapshots.push(closed);
            }
        }
        Create(message_id) => {
            // Get parent branch settings before mutable borrow
            let parent_settings = next
                .branches
                .iter()
                .find(|b| b.id == next.active_branch_id)
                .map(|b| b.settings.clone())
                .unwrap_or_default();

            // Update the current branch's parent_message_id if it's None
            if let Some(current_branch) = Arc::make_mut(&mut next.branches)
                .iter_mut()
                .find(|b| b.id == next.active_branch_id)
                && current_branch.parent_message_id.is_none()
            {
                current_branch.parent_message_id = Some(message_id);
            }

            // Create new branch with dialect from the branching message
            let fallback_dialect = next.active_branch_dialect();
            let dialect = next
                .conversation_history
                .iter()
                .find(|m| m.id == message_id)
                .map(|m| m.metadata.dialect)
                .unwrap_or(fallback_dialect);
            let message_ids = next
                .get_path_to_message(Some(message_id))
                .into_iter()
                .map(|m| m.id)
                .collect();
            let plan_id = next.active_branch_plan_id();
            // Inherit settings from parent branch
            let mut new_branch = ConversationBranch::new(
                Some(message_id),
                None,
                Some(message_id),
                dialect,
                message_ids,
                plan_id,
                parent_settings,
            );
            if let Some(message) = next
                .conversation_history
                .iter()
                .find(|m| m.id == message_id)
                && let Some(snapshot_id) = message.activity_snapshot_id
                && let Some(parent) = next.branches.iter().find(|b| b.id == next.active_branch_id)
                && let Some(index) = parent
                    .activity_snapshots
                    .iter()
                    .position(|s| s.snapshot_id == snapshot_id)
            {
                new_branch.activity_snapshots = parent.activity_snapshots[..=index].to_vec();
            }
            let new_branch_id = new_branch.id;
            Arc::make_mut(&mut next.branches).push(new_branch);
            next.active_branch_id = new_branch_id;
        }
        CreateNew => {
            let (dialect, settings) = next
                .branches
                .iter()
                .find(|b| b.id == next.active_branch_id)
                .map(|b| (b.dialect, b.settings.clone()))
                .unwrap_or_else(|| (next.current_dialect(), BranchSettings::default()));

            let plan_id = next.active_branch_plan_id();
            let new_branch =
                ConversationBranch::new(None, None, None, dialect, vec![], plan_id, settings);
            let new_branch_id = new_branch.id;
            Arc::make_mut(&mut next.branches).push(new_branch);
            next.active_branch_id = new_branch_id;
        }
        Switch(branch_id) => {
            next.active_branch_id = branch_id;
            // Update selected_language to match the branch's dialect
            if let Some(branch) = next.branches.iter().find(|b| b.id == branch_id) {
                next.selected_language = branch.dialect.language();
            }
        }
        Delete(branch_id) => {
            Arc::make_mut(&mut next.branches).retain(|b| b.id != branch_id);

            if next.active_branch_id == branch_id {
                next.active_branch_id = next
                    .branches
                    .first()
                    .map(|b| b.id)
                    .unwrap_or(next.active_branch_id);
            }
        }
        Rename(branch_id, name) => {
            if let Some(branch) = Arc::make_mut(&mut next.branches)
                .iter_mut()
                .find(|b| b.id == branch_id)
            {
                branch.name = Some(name);
            }
        }
    }
}

pub(crate) fn reduce_plan(next: &mut UserState, action: PlanAction) {
    use PlanAction::*;
    use std::sync::Arc;
    match action {
        Add(plan) => {
            Arc::make_mut(&mut next.language_plans).push(plan);
        }
        Delete(plan_id) => {
            Arc::make_mut(&mut next.language_plans).retain(|p| p.id != plan_id);
        }
        SetActive(plan_id) => {
            let active_branch_id = next.active_branch_id;
            if let Some(branch) = Arc::make_mut(&mut next.branches)
                .iter_mut()
                .find(|b| b.id == active_branch_id)
            {
                branch.active_plan_id = plan_id;
            }

            if let Some(pid) = plan_id {
                if let Some(plan) = Arc::make_mut(&mut next.language_plans)
                    .iter_mut()
                    .find(|p| p.id == pid)
                {
                    plan.start();
                }
                activate_step_items(next, pid);
            }
        }
        AdvanceStep(plan_id) => {
            if let Some(plan) = Arc::make_mut(&mut next.language_plans)
                .iter_mut()
                .find(|p| p.id == plan_id)
            {
                plan.advance_step();
            }
            // Activate the new step's items after advancing
            activate_step_items(next, plan_id);
        }
        ActivateStep(plan_id) => {
            activate_step_items(next, plan_id);
        }
        Update(updated_plan) => {
            if let Some(plan_idx) = next
                .language_plans
                .iter()
                .position(|p| p.id == updated_plan.id)
            {
                log::info!(
                    "Updating plan: {} ({})",
                    updated_plan.title,
                    updated_plan.id
                );
                Arc::make_mut(&mut next.language_plans)[plan_idx] = updated_plan;
            } else {
                log::error!(
                    "Failed to update plan: Plan not found with ID {}",
                    updated_plan.id
                );
            }
        }
    }
}

pub(crate) fn reduce_settings(next: &mut UserState, action: SettingsAction) {
    match action {
        ChangeDialect(dialect) => change_dialect(next, dialect),
        ChangeLanguage(language) => change_language(next, language),
        ChangeFormality(f) => update_active_branch(next, |b| b.settings.formality = f),
        ChangeTeachingMode(tm) => update_active_branch(next, |b| b.settings.teaching_mode = tm),
        UpdateGender(gender) => next.user_gender = gender,
        UpdateLevel(level) => update_active_branch(next, |b| b.settings.language_level = level),
        ToggleTTS | ToggleExperimentalDialects => toggle_settings(next, action),
        CycleDialect => cycle_active_dialect(next),
        CycleFormality => cycle_active_formality(next),
        CycleTeachingMode(is_admin) => cycle_active_teaching_mode(next, is_admin),
        SetArabicScript(s) => update_language_options(next, |o| o.arabic_script = s),
        SetJapaneseScript(s) => update_language_options(next, |o| o.japanese_script = s),
        SetPersianScript(s) => update_language_options(next, |o| o.persian_script = s),
        SetMandarinScript(s) => update_language_options(next, |o| o.mandarin_script = s),
        SetChineseCharacters(c) => update_language_options(next, |o| o.chinese_characters = c),
        SetThaiScript(s) => update_language_options(next, |o| o.thai_script = s),
    }
}

fn toggle_settings(next: &mut UserState, action: SettingsAction) {
    next.tts_enabled ^= action == ToggleTTS;
    next.show_experimental_dialects ^= action == ToggleExperimentalDialects;
}

fn update_language_options(next: &mut UserState, update: impl FnOnce(&mut LanguageOptions)) {
    update_active_branch(next, |b| update(&mut b.settings.language_options));
}

fn update_active_branch(next: &mut UserState, update: impl FnOnce(&mut ConversationBranch)) {
    if let Some(branch) = std::sync::Arc::make_mut(&mut next.branches)
        .iter_mut()
        .find(|b| b.id == next.active_branch_id)
    {
        update(branch);
    }
}

fn change_dialect(next: &mut UserState, dialect: Dialect) {
    if next.active_branch_dialect() != dialect {
        next.selected_language = dialect.language();
        find_or_create_branch_for_dialect(next, dialect);
    }
}

fn change_language(next: &mut UserState, language: Language) {
    if next.selected_language == language {
        return;
    }
    next.selected_language = language;
    match preferred_dialect_for_language(next, language) {
        Some(dialect) => find_or_create_branch_for_dialect(next, dialect),
        None => log::warn!("No dialect found for language: {:?}", language),
    }
}

fn preferred_dialect_for_language(next: &UserState, language: Language) -> Option<Dialect> {
    next.branches
        .iter()
        .filter(|b| b.dialect.language() == language)
        .max_by_key(|b| b.created_at)
        .map(|b| b.dialect)
        .or_else(|| {
            UserState::default_dialect_for_language(language, next.show_experimental_dialects)
        })
}

fn cycle_active_dialect(next: &mut UserState) {
    let old_dialect = next.active_branch_dialect();
    let new_dialect = cycle_dialect(next);
    if old_dialect == new_dialect {
        return;
    }
    if old_dialect.language() != new_dialect.language() {
        create_new_branch_for_language(next, new_dialect);
    } else {
        update_active_branch(next, |b| b.dialect = new_dialect);
    }
}

fn cycle_active_formality(next: &mut UserState) {
    let new_formality = cycle_formality(next.active_branch_settings().formality);
    update_active_branch(next, |b| b.settings.formality = new_formality);
}

fn cycle_active_teaching_mode(next: &mut UserState, is_admin: bool) {
    let new_mode = cycle_teaching_mode(next.active_branch_settings().teaching_mode, is_admin);
    update_active_branch(next, |b| b.settings.teaching_mode = new_mode);
}

pub(crate) fn apply_user_state_action(state: &UserState, action: UserStateAction) -> UserState {
    let mut next = state.clone();
    match action {
        UserStateAction::Message(a) => reduce_message(&mut next, a),
        UserStateAction::Learning(a) => reduce_learning(&mut next, a),
        UserStateAction::Branch(a) => reduce_branch(&mut next, a),
        UserStateAction::Plan(a) => reduce_plan(&mut next, a),
        UserStateAction::Settings(a) => reduce_settings(&mut next, a),
        UserStateAction::UpdateUsageStats(stats) => {
            next.usage_stats = stats;
        }
        _ => {} // Replace/Clear handled by wrapper
    }
    next
}

fn promote_plan_items(
    state: &mut UserState,
    analysis: &AgentAnalysis,
    plan_id: Option<uuid::Uuid>,
) {
    use std::sync::Arc;
    if let Some(plan) = state.language_plans.iter().find(|p| Some(p.id) == plan_id)
        && let Some(step) = plan.steps.get(plan.current_step_index)
        && let dialect_coach_shared::StepType::Learning { content } = &step.step_type
    {
        for item in &content.items {
            let id = get_learning_item_id(item);
            if !state
                .learning_items
                .iter()
                .any(|i| get_learning_item_id(i) == id)
                && item_has_score(item, analysis)
            {
                Arc::make_mut(&mut state.learning_items).push(item.clone());
            }
        }
    }
}

fn check_step_completion(state: &mut UserState, plan_id: Option<uuid::Uuid>) {
    use std::sync::Arc;
    if let Some(plan) = Arc::make_mut(&mut state.language_plans)
        .iter_mut()
        .find(|p| Some(p.id) == plan_id)
        && let Some(step) = plan.steps.get(plan.current_step_index)
        && let dialect_coach_shared::StepType::Learning { content } = &step.step_type
    {
        let all_passed = content.items.iter().all(|plan_item| {
            state.learning_items.iter().any(|item| {
                get_learning_item_id(item) == get_learning_item_id(plan_item) && item.score >= 50
            })
        });

        if all_passed {
            plan.advance_step();
        }
    }
}

fn item_has_score(item: &LearningItem, analysis: &AgentAnalysis) -> bool {
    match &item.item {
        LearningItemType::Mistake(m) => analysis.mistake_scores.contains_key(&m.id),
        LearningItemType::Explanation(e) => analysis.explained_scores.contains_key(&e.id),
        LearningItemType::Translation(t) => analysis.translated_scores.contains_key(&t.id),
        LearningItemType::Exploration(e) => analysis.exploratory_scores.contains_key(&e.id),
    }
}

fn activate_step_items(state: &mut UserState, plan_id: uuid::Uuid) {
    use std::sync::Arc;
    if let Some(plan) = Arc::make_mut(&mut state.language_plans)
        .iter_mut()
        .find(|p| p.id == plan_id)
        && let Some(step) = plan.steps.get(plan.current_step_index)
        && let dialect_coach_shared::StepType::Learning { content } = &step.step_type
    {
        // Add items to learning list (idempotent due to helper)
        state.learning_items = Arc::new(merge_learning_items(
            (*state.learning_items).clone(),
            content.items.clone(),
        ));

        // Update plan status
        if plan.status == dialect_coach_shared::models::PlanStatus::NotStarted {
            plan.start();
        }
    }
}

fn edit_goals(
    next: &mut UserState,
    target: super::actions::GoalTarget,
    edit: impl FnOnce(&mut Vec<LearningGoal>, dialect_coach_shared::Dialect),
) {
    use super::actions::GoalTarget;
    use std::sync::Arc;
    match target {
        GoalTarget::Dialect => {
            let dialect = next.active_branch_dialect();
            edit(Arc::make_mut(&mut next.learning_goals), dialect);
        }
        GoalTarget::Activity {
            branch_id,
            activity_id,
        } => {
            if let Some(branch) = Arc::make_mut(&mut next.branches)
                .iter_mut()
                .find(|b| b.id == branch_id)
                && let Some(current) = branch.activity_snapshots.last()
                && current.is_active()
                && current.definition.activity_id == activity_id
            {
                let mut snapshot = current.unchecked();
                edit(&mut snapshot.definition.goals, branch.dialect);
                branch.activity_snapshots.push(snapshot);
            }
        }
    }
}

fn apply_activity_check(
    next: &mut UserState,
    origin: &super::actions::ReplyOrigin,
    completion: Option<&[bool]>,
) {
    use std::sync::Arc;
    let (Some(expected), Some(completion)) = (&origin.activity, completion) else {
        return;
    };
    let Some(branch) = Arc::make_mut(&mut next.branches)
        .iter_mut()
        .find(|b| b.id == origin.branch_id)
    else {
        return;
    };
    let Some(current) = branch.activity_snapshots.last() else {
        return;
    };
    if !current.is_active()
        || current.snapshot_id != expected.snapshot.snapshot_id
        || current.definition.goals.len() != completion.len()
        || origin
            .checked_head
            .is_some_and(|id| !branch.message_ids.contains(&id))
    {
        return;
    }
    let mut snapshot = current.clone();
    snapshot.snapshot_id = uuid::Uuid::new_v4();
    snapshot.last_checked_message_id = origin.checked_head;
    for (goal, done) in snapshot.definition.goals.iter_mut().zip(completion) {
        goal.completed = Some(*done && !goal.goal.trim().is_empty());
    }
    branch.activity_snapshots.push(snapshot);
}

fn apply_reply(
    next: &mut UserState,
    message: dialect_coach_shared::Message,
    origin: super::actions::ReplyOrigin,
) {
    if !next.branches.iter().any(|b| b.id == origin.branch_id) {
        return;
    }
    if let dialect_coach_shared::MessageContent::AgentMessage { content } = &message.content {
        reduce_learning_at(
            next,
            LearningAction::AddItems(
                content.mistakes.clone().unwrap_or_default(),
                content.explained.clone().unwrap_or_default(),
                content.translated.clone().unwrap_or_default(),
                content.exploratory.clone().unwrap_or_default(),
            ),
            origin.dialect,
            origin.plan_id,
        );
        if let Some(analysis) = &content.analysis {
            if !analysis.mistake_scores.is_empty()
                || !analysis.explained_scores.is_empty()
                || !analysis.translated_scores.is_empty()
                || !analysis.exploratory_scores.is_empty()
            {
                reduce_learning_at(
                    next,
                    LearningAction::UpdateScores(analysis.clone()),
                    origin.dialect,
                    origin.plan_id,
                );
            }
            apply_activity_check(next, &origin, analysis.goal_completion.as_deref());
        }
    }
    add_message_to_branch(next, message, origin.branch_id);
}

fn invalidate_message_activities(next: &mut UserState, id: uuid::Uuid) {
    for branch in std::sync::Arc::make_mut(&mut next.branches)
        .iter_mut()
        .filter(|b| b.message_ids.contains(&id))
    {
        if let Some(current) = branch.activity_snapshots.last().filter(|s| s.is_active()) {
            branch.activity_snapshots.push(current.unchecked());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dialect_coach_shared::models::{Formality, LearningItemScore, MistakeCategory};
    use dialect_coach_shared::{LanguagePlan, Mistake, PlanContent, PlanStep, StepType};
    use std::sync::Arc;
    use uuid::Uuid;

    #[test]
    fn toggle_settings_changes_only_the_selected_flag() {
        let mut state = UserState::new(Uuid::new_v4());
        let (tts, experimental) = (state.tts_enabled, state.show_experimental_dialects);
        toggle_settings(&mut state, ToggleTTS);
        assert_eq!(
            (state.tts_enabled, state.show_experimental_dialects),
            (!tts, experimental)
        );
        toggle_settings(&mut state, ToggleExperimentalDialects);
        assert_eq!(
            (state.tts_enabled, state.show_experimental_dialects),
            (!tts, !experimental)
        );
    }

    #[test]
    fn mandarin_settings_actions_update_only_active_branch() {
        use SettingsAction::*;
        use dialect_coach_shared::models::{ChineseCharacters, MandarinScript};
        let mut state = UserState::new(Uuid::new_v4());
        reduce_settings(&mut state, ChangeLanguage(Language::Mandarin));
        reduce_settings(&mut state, SetMandarinScript(MandarinScript::Hanzi));
        reduce_settings(
            &mut state,
            SetChineseCharacters(ChineseCharacters::Traditional),
        );
        let options = &state.active_branch_settings().language_options;
        assert_eq!(
            (options.mandarin_script, options.chinese_characters),
            (MandarinScript::Hanzi, ChineseCharacters::Traditional)
        );
        let previous = &state.branches[0].settings.language_options;
        assert_eq!(previous.chinese_characters, ChineseCharacters::Simplified);
    }

    #[test]
    fn thai_script_action_updates_only_active_branch() {
        use SettingsAction::*;
        use dialect_coach_shared::models::ThaiScript;
        let mut state = UserState::new(Uuid::new_v4());
        reduce_settings(&mut state, ChangeLanguage(Language::Thai));
        reduce_settings(&mut state, SetThaiScript(ThaiScript::Rtgs));
        let options = &state.active_branch_settings().language_options;
        assert_eq!(options.thai_script, ThaiScript::Rtgs);
        let previous = &state.branches[0].settings.language_options;
        assert_eq!(previous.thai_script, ThaiScript::Thai);
    }

    #[test]
    fn thai_switching_and_reload_preserve_separate_branches() {
        let mut state = UserState::new(Uuid::new_v4());
        state.show_experimental_dialects = true;
        let spanish_branch = state.active_branch_id;
        change_language(&mut state, Language::Thai);
        let thai_branch = state.active_branch_id;
        assert_ne!(spanish_branch, thai_branch);
        assert_eq!(state.current_dialect(), Dialect::ThaiCentral);
        reduce_settings(&mut state, ChangeFormality(Formality::Formal));
        change_language(&mut state, Language::Spanish);
        assert_eq!(state.active_branch_id, spanish_branch);
        let mut loaded: UserState =
            serde_json::from_value(serde_json::to_value(&state).unwrap()).unwrap();
        assert_eq!(loaded, state);
        change_language(&mut loaded, Language::Thai);
        assert_eq!(loaded.active_branch_id, thai_branch);
        assert_eq!(loaded.active_branch_settings().formality, Formality::Formal);
    }

    #[test]
    fn test_preferred_dialect_prefers_existing_branch_then_default() {
        let state = UserState::new(Uuid::new_v4());
        let existing = state.active_branch_dialect();
        assert_eq!(
            preferred_dialect_for_language(&state, existing.language()),
            Some(existing)
        );
        assert_eq!(
            preferred_dialect_for_language(&state, Language::Persian),
            Some(Dialect::PersianTehrani)
        );
    }

    #[test]
    fn zulu_xhosa_switching_and_reload_preserve_separate_branches() {
        let mut state = UserState::new(Uuid::new_v4());
        state.show_experimental_dialects = true;
        change_language(&mut state, Language::Zulu);
        let zulu_branch = state.active_branch_id;
        assert_eq!(state.current_dialect(), Dialect::ZuluStandard);
        reduce_settings(&mut state, ChangeFormality(Formality::Formal));
        change_language(&mut state, Language::Xhosa);
        let xhosa_branch = state.active_branch_id;
        assert_ne!(zulu_branch, xhosa_branch);
        assert_eq!(state.current_dialect(), Dialect::XhosaStandard);
        reduce_settings(&mut state, ChangeFormality(Formality::Slang));
        let mut loaded: UserState =
            serde_json::from_value(serde_json::to_value(&state).unwrap()).unwrap();
        assert_eq!(loaded, state);
        change_language(&mut loaded, Language::Zulu);
        assert_eq!(loaded.active_branch_id, zulu_branch);
        assert_eq!(loaded.active_branch_settings().formality, Formality::Formal);
        change_language(&mut loaded, Language::Xhosa);
        assert_eq!(loaded.active_branch_id, xhosa_branch);
        assert_eq!(loaded.active_branch_settings().formality, Formality::Slang);
    }

    #[test]
    fn vietnamese_switching_and_reload_preserve_separate_branches() {
        let mut state = UserState::new(Uuid::new_v4());
        state.show_experimental_dialects = true;
        let spanish_branch = state.active_branch_id;
        change_language(&mut state, Language::Vietnamese);
        let vietnamese_branch = state.active_branch_id;
        assert_ne!(spanish_branch, vietnamese_branch);
        assert_eq!(state.current_dialect(), Dialect::VietnameseNorthern);
        reduce_settings(&mut state, ChangeFormality(Formality::Formal));
        change_language(&mut state, Language::Spanish);
        assert_eq!(state.active_branch_id, spanish_branch);
        let mut loaded: UserState =
            serde_json::from_value(serde_json::to_value(&state).unwrap()).unwrap();
        assert_eq!(loaded, state);
        change_language(&mut loaded, Language::Vietnamese);
        assert_eq!(loaded.active_branch_id, vietnamese_branch);
        assert_eq!(loaded.active_branch_settings().formality, Formality::Formal);
    }

    #[test]
    fn test_promote_plan_items() {
        let mut state = UserState::new(Uuid::new_v4());
        let dialect = state.active_branch_dialect();
        let mut plan = LanguagePlan::new(
            "Test Plan".to_string(),
            dialect,
            Some("Beginner".to_string()),
            vec![],
        );

        let mistake = Mistake::new(
            "mistake".to_string(),
            "correction".to_string(),
            MistakeCategory::SpellingError {
                context: "ctx".to_string(),
            },
        );
        let plan_item = LearningItem::new(LearningItemType::Mistake(mistake.clone()), dialect);

        plan.steps.push(PlanStep::new(
            1,
            "Step 1".to_string(),
            StepType::Learning {
                content: PlanContent {
                    items: vec![plan_item.clone()],
                },
            },
            "Learn this".to_string(),
        ));

        Arc::make_mut(&mut state.language_plans).push(plan.clone());
        if let Some(branch) = Arc::make_mut(&mut state.branches)
            .iter_mut()
            .find(|b| b.id == state.active_branch_id)
        {
            branch.active_plan_id = Some(plan.id);
        }

        let mut analysis = AgentAnalysis::default();
        analysis
            .mistake_scores
            .insert(mistake.id, LearningItemScore { score: 10 });

        let action = LearningAction::UpdateScores(analysis);
        reduce_learning(&mut state, action);

        assert_eq!(state.learning_items.len(), 1);
        assert_eq!(get_learning_item_id(&state.learning_items[0]), mistake.id);
    }

    #[test]
    fn test_check_step_completion() {
        let mut state = UserState::new(Uuid::new_v4());
        let dialect = state.active_branch_dialect();
        let mut plan = LanguagePlan::new(
            "Test Plan".to_string(),
            dialect,
            Some("Beginner".to_string()),
            vec![],
        );

        let mistake = Mistake::new(
            "mistake".to_string(),
            "correction".to_string(),
            MistakeCategory::SpellingError {
                context: "ctx".to_string(),
            },
        );
        let plan_item = LearningItem::new(LearningItemType::Mistake(mistake.clone()), dialect);
        let mut active_item = plan_item.clone();
        active_item.score = 50;

        plan.steps.push(PlanStep::new(
            1,
            "Step 1".to_string(),
            StepType::Learning {
                content: PlanContent {
                    items: vec![plan_item.clone()],
                },
            },
            "Learn this".to_string(),
        ));
        plan.steps.push(PlanStep::new(
            2,
            "Step 2".to_string(),
            StepType::Learning {
                content: PlanContent { items: vec![] },
            },
            "Next Step".to_string(),
        ));

        Arc::make_mut(&mut state.language_plans).push(plan.clone());
        if let Some(branch) = Arc::make_mut(&mut state.branches)
            .iter_mut()
            .find(|b| b.id == state.active_branch_id)
        {
            branch.active_plan_id = Some(plan.id);
        }
        Arc::make_mut(&mut state.learning_items).push(active_item);

        // Verification: current index should be 0
        assert_eq!(state.language_plans[0].current_step_index, 0);

        // Trigger logic manually via helper or action?
        // Action is easier to check integration.
        let analysis = AgentAnalysis::default();
        let action = LearningAction::UpdateScores(analysis);
        reduce_learning(&mut state, action);

        // Should have advanced
        assert_eq!(state.language_plans[0].current_step_index, 1);
    }

    #[test]
    fn test_activate_step_promotion() {
        let mut state = UserState::new(Uuid::new_v4());
        let dialect = state.active_branch_dialect();
        let mut plan = LanguagePlan::new(
            "Test Plan".to_string(),
            dialect,
            Some("Beginner".to_string()),
            vec![],
        );

        let mistake = Mistake::new(
            "mistake".to_string(),
            "correction".to_string(),
            MistakeCategory::SpellingError {
                context: "ctx".to_string(),
            },
        );
        let plan_item = LearningItem::new(LearningItemType::Mistake(mistake.clone()), dialect);

        plan.steps.push(PlanStep::new(
            1,
            "Step 1".to_string(),
            StepType::Learning {
                content: PlanContent {
                    items: vec![plan_item.clone()],
                },
            },
            "Learn this".to_string(),
        ));

        Arc::make_mut(&mut state.language_plans).push(plan.clone());
        if let Some(branch) = Arc::make_mut(&mut state.branches)
            .iter_mut()
            .find(|b| b.id == state.active_branch_id)
        {
            branch.active_plan_id = Some(plan.id);
        }

        // Initially no items
        assert!(state.learning_items.is_empty());

        // Activate
        let action = PlanAction::ActivateStep(plan.id);
        reduce_plan(&mut state, action);

        // Verify items moved to learning_items and plan status updated
        assert_eq!(state.learning_items.len(), 1);
        assert_eq!(get_learning_item_id(&state.learning_items[0]), mistake.id);

        let updated_plan = state.language_plans.first().unwrap();
        assert_eq!(
            updated_plan.status,
            dialect_coach_shared::models::PlanStatus::InProgress
        );
    }

    #[test]
    fn test_create_new_branch_action() {
        let mut state = UserState::new(Uuid::new_v4());
        let current_branch_id = state.active_branch_id;
        let original_dialect = state.active_branch_dialect();
        let original_settings = state.active_branch_settings().clone();

        // Dispatch CreateNew action
        let action = BranchAction::CreateNew;
        reduce_branch(&mut state, action);

        // Verify a new branch was created
        assert_eq!(state.branches.len(), 2);
        // Verify we switched to the new branch
        assert_ne!(state.active_branch_id, current_branch_id);

        // Verify new branch has no parent message
        let new_branch = state
            .branches
            .iter()
            .find(|b| b.id == state.active_branch_id)
            .unwrap();
        assert_eq!(new_branch.parent_message_id, None);
        assert_eq!(new_branch.leaf_message_id, None);
        assert_eq!(new_branch.message_ids.len(), 0);

        // Verify dialect and settings were copied from current branch
        assert_eq!(new_branch.dialect, original_dialect);
        assert_eq!(new_branch.settings, original_settings);
    }
}
