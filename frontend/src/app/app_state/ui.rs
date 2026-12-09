use super::user::DeletedMessage;
use dialect_coach_shared::LearningItem;
use std::collections::{HashMap, HashSet, VecDeque};
use std::rc::Rc;
use uuid::Uuid;
use yew::prelude::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ActivityOperation {
    Generate,
    Open,
    Check,
    Chat,
}

#[derive(Clone, PartialEq, Default)]
pub struct ActivityUi {
    pub busy: Option<ActivityOperation>,
    pub error: Option<ActivityOperation>,
    pub expanded: bool,
    pub initial_preview: bool,
    pub description: String,
    pub force_check: bool,
    pub pending_open: Option<Uuid>,
    pub attempted: Option<(Uuid, Option<Uuid>)>,
}

pub enum UIStateAction {
    SelectBranch(Uuid),
    ActivityBusy(Uuid, ActivityOperation),
    ActivityFinished(Uuid, Option<ActivityOperation>),
    ActivityDescription(Uuid, String),
    ActivityCreate(Uuid),
    ActivityExpanded(Uuid, bool),
    ActivityInstalled(Uuid, Uuid),
    ActivityOpeningTaken(Uuid),
    ActivityAttempted(Uuid, Uuid, Option<Uuid>),
    ActivityRetryCheck(Uuid),
    ActivitySent(Uuid),
    ActivityEnded(Uuid),
    ActivityEditor(Uuid, Uuid),
    ReplyEffects(Uuid, dialect_coach_shared::Message, Vec<LearningItem>),
    ClearReplyEffect,
    ClearActivityFocus,
    OpenPanel,
    ClosePanel,
    PushTranslatingButton(String),
    ClearTranslatingButton,
    OpenLearningPanel,
    CloseLearningPanel,
    ToggleDrawer,
    SetDrawerOpen(bool),
    ToggleLearningPanel,
    PushDeletedLearningItem(LearningItem),
    PopDeletedLearningItem,
    PushDeletedMessage(DeletedMessage),
    PopDeletedMessage,
    ShowUserCreationPage,
    HideUserCreationPage,
    SetExplainLoading { message_id: Uuid },
    ClearExplainLoading { message_id: Uuid },
    SetTranslateLoading { source_id: Uuid },
    ClearTranslateLoading { source_id: Uuid },
    SetSignInLoading(bool),
    QueueFlashItems(Vec<LearningItem>),
    DismissFlashItem(Uuid),
}

#[derive(Clone, PartialEq, Default)]
pub struct UIState {
    pub selected_branch: Option<Uuid>,
    pub activities: HashMap<Uuid, ActivityUi>,
    pub activity_editor: Option<(Uuid, Uuid)>,
    pub activity_creation: Option<Uuid>,
    pub reply_effect: Option<dialect_coach_shared::Message>,
    pub focus_activity_start: bool,
    pub panel_open: bool,
    pub translating_button: Option<String>,
    pub learning_panel_open: bool,
    pub drawer_open: bool,
    pub learning_panel_collapsed: bool,
    pub deleted_learning_items: VecDeque<LearningItem>,
    pub deleted_messages: VecDeque<DeletedMessage>,
    pub show_user_creation_page: bool,
    pub explain_loading: HashSet<Uuid>,
    pub translate_loading: HashSet<Uuid>,
    pub is_signing_in: bool,
    pub flashed_items: Vec<LearningItem>,
}

fn push_capped<T>(queue: &mut VecDeque<T>, item: T) {
    queue.push_back(item);
    if queue.len() > 10 {
        queue.pop_front();
    }
}

impl UIState {
    pub fn apply_action(&self, action: UIStateAction) -> Self {
        use UIStateAction as A;
        let mut next = self.clone();
        match action {
            a @ (A::ActivityBusy(..) | A::ActivityFinished(..)) => next.activity_run(a),
            a @ (A::ActivityDescription(..) | A::ActivityAttempted(..)) => next.activity_run(a),
            a @ (A::ActivityExpanded(..) | A::ActivityOpeningTaken(..)) => next.activity_view(a),
            a @ (A::ActivityRetryCheck(..) | A::ActivitySent(..)) => next.activity_view(a),
            a @ (A::SelectBranch(..) | A::ActivityCreate(..)) => next.activity_form(a),
            a @ (A::ActivityInstalled(..) | A::ActivityEnded(..)) => next.activity_form(a),
            a @ (A::ActivityEditor(..) | A::ReplyEffects(..)) => next.activity_form(a),
            a @ (A::ClearReplyEffect | A::ClearActivityFocus | A::OpenPanel) => next.panel(a),
            a @ (A::ClosePanel | A::PushTranslatingButton(..) | A::ToggleDrawer) => next.panel(a),
            a @ (A::ClearTranslatingButton | A::OpenLearningPanel) => next.panel(a),
            a @ (A::CloseLearningPanel | A::SetDrawerOpen(..)) => next.panel(a),
            a @ (A::ToggleLearningPanel | A::ShowUserCreationPage) => next.panel(a),
            a @ (A::HideUserCreationPage | A::SetSignInLoading(..)) => next.panel(a),
            a @ (A::PushDeletedLearningItem(..) | A::PopDeletedLearningItem) => next.history(a),
            a @ (A::PushDeletedMessage(..) | A::PopDeletedMessage) => next.history(a),
            a @ (A::SetExplainLoading { .. } | A::ClearExplainLoading { .. }) => next.history(a),
            a @ (A::SetTranslateLoading { .. } | A::ClearTranslateLoading { .. }) => {
                next.history(a)
            }
            a @ (A::QueueFlashItems(..) | A::DismissFlashItem(..)) => next.history(a),
        }
        next
    }

    fn activity(&mut self, id: Uuid) -> &mut ActivityUi {
        self.activities.entry(id).or_default()
    }

    fn select_branch(&mut self, id: Uuid) {
        if self.selected_branch == Some(id) {
            return;
        }
        self.selected_branch = Some(id);
        self.flashed_items.clear();
        self.reply_effect = None;
        if self.activity_editor.is_some() || self.activity_creation.is_some() {
            self.activity_editor = None;
            self.activity_creation = None;
            self.drawer_open = false;
        }
        for activity in self.activities.values_mut() {
            activity.expanded = false;
            activity.initial_preview = false;
        }
    }

    fn activity_installed(&mut self, id: Uuid, activity_id: Uuid) {
        if self.activity_creation == Some(id) {
            self.activity_creation = None;
            self.drawer_open = false;
        }
        let selected = self.selected_branch == Some(id);
        let state = self.activity(id);
        state.pending_open = Some(activity_id);
        if selected {
            state.expanded = true;
            state.initial_preview = true;
        }
    }

    fn activity_ended(&mut self, id: Uuid) {
        self.focus_activity_start = self.selected_branch == Some(id);
        let state = self.activity(id);
        state.expanded = false;
        state.error = None;
        state.pending_open = None;
        if self.activity_editor.is_some_and(|(branch, _)| branch == id) {
            self.activity_editor = None;
            self.drawer_open = false;
        }
    }

    fn set_drawer(&mut self, open: bool) {
        self.drawer_open = open;
        self.activity_editor = None;
        self.activity_creation = None;
    }

    fn activity_run(&mut self, action: UIStateAction) {
        match action {
            UIStateAction::ActivityBusy(id, operation) => {
                let state = self.activity(id);
                state.busy = Some(operation);
                state.error = None;
            }
            UIStateAction::ActivityFinished(id, error) => {
                let state = self.activity(id);
                state.busy = None;
                state.error = error;
            }
            UIStateAction::ActivityDescription(id, text) => self.activity(id).description = text,
            UIStateAction::ActivityAttempted(id, snapshot, user) => {
                let state = self.activity(id);
                state.attempted = Some((snapshot, user));
                state.force_check = false;
            }
            _ => unreachable!(),
        }
    }

    fn activity_view(&mut self, action: UIStateAction) {
        match action {
            UIStateAction::ActivityExpanded(id, open) => {
                let state = self.activity(id);
                state.expanded = open;
                state.initial_preview = false;
            }
            UIStateAction::ActivityOpeningTaken(id) => self.activity(id).pending_open = None,
            UIStateAction::ActivityRetryCheck(id) => {
                let state = self.activity(id);
                state.attempted = None;
                state.error = None;
                state.force_check = true;
            }
            UIStateAction::ActivitySent(id) => {
                let state = self.activity(id);
                if state.initial_preview {
                    state.expanded = false;
                    state.initial_preview = false;
                }
            }
            _ => unreachable!(),
        }
    }

    fn activity_form(&mut self, action: UIStateAction) {
        match action {
            UIStateAction::SelectBranch(id) => self.select_branch(id),
            UIStateAction::ActivityCreate(id) => {
                self.activity_creation = Some(id);
                self.activity_editor = None;
                self.drawer_open = true;
            }
            UIStateAction::ActivityInstalled(id, activity_id) => {
                self.activity_installed(id, activity_id)
            }
            UIStateAction::ActivityEnded(id) => self.activity_ended(id),
            UIStateAction::ActivityEditor(branch, activity) => {
                self.activity_creation = None;
                self.activity_editor = Some((branch, activity));
                self.drawer_open = true;
            }
            UIStateAction::ReplyEffects(branch, message, items) => {
                if self.selected_branch == Some(branch) {
                    self.reply_effect = Some(message);
                    self.flashed_items.extend(items);
                }
            }
            _ => unreachable!(),
        }
    }

    fn panel(&mut self, action: UIStateAction) {
        match action {
            UIStateAction::ClearReplyEffect => self.reply_effect = None,
            UIStateAction::ClearActivityFocus => self.focus_activity_start = false,
            UIStateAction::OpenPanel => self.panel_open = true,
            UIStateAction::ClosePanel => self.panel_open = false,
            UIStateAction::PushTranslatingButton(msg) => self.translating_button = Some(msg),
            UIStateAction::ClearTranslatingButton => self.translating_button = None,
            UIStateAction::OpenLearningPanel => self.learning_panel_open = true,
            UIStateAction::CloseLearningPanel => self.learning_panel_open = false,
            UIStateAction::ToggleDrawer => self.set_drawer(!self.drawer_open),
            UIStateAction::SetDrawerOpen(open) => self.set_drawer(open),
            UIStateAction::ToggleLearningPanel => {
                self.learning_panel_collapsed = !self.learning_panel_collapsed
            }
            UIStateAction::ShowUserCreationPage => self.show_user_creation_page = true,
            UIStateAction::HideUserCreationPage => self.show_user_creation_page = false,
            UIStateAction::SetSignInLoading(loading) => self.is_signing_in = loading,
            _ => unreachable!(),
        }
    }

    fn history(&mut self, action: UIStateAction) {
        match action {
            UIStateAction::PushDeletedLearningItem(item) => {
                push_capped(&mut self.deleted_learning_items, item)
            }
            UIStateAction::PopDeletedLearningItem => drop(self.deleted_learning_items.pop_back()),
            UIStateAction::PushDeletedMessage(msg) => push_capped(&mut self.deleted_messages, msg),
            UIStateAction::PopDeletedMessage => drop(self.deleted_messages.pop_back()),
            UIStateAction::SetExplainLoading { message_id } => {
                self.explain_loading.insert(message_id);
            }
            UIStateAction::ClearExplainLoading { message_id } => {
                self.explain_loading.remove(&message_id);
            }
            UIStateAction::SetTranslateLoading { source_id } => {
                self.translate_loading.insert(source_id);
            }
            UIStateAction::ClearTranslateLoading { source_id } => {
                self.translate_loading.remove(&source_id);
            }
            UIStateAction::QueueFlashItems(items) => self.flashed_items.extend(items),
            UIStateAction::DismissFlashItem(id) => self.flashed_items.retain(|i| i.id() != id),
            _ => unreachable!(),
        }
    }
}

impl Reducible for UIState {
    type Action = UIStateAction;

    fn reduce(self: Rc<Self>, action: Self::Action) -> Rc<Self> {
        self.apply_action(action).into()
    }
}

#[cfg(test)]
mod activity_tests {
    use super::*;
    #[test]
    fn reply_effects_use_current_selection_and_opening_is_consumed_once() {
        let first = Uuid::new_v4();
        let second = Uuid::new_v4();
        let activity = Uuid::new_v4();
        let state = UIState::default().apply_action(UIStateAction::SelectBranch(first));
        let state = state.apply_action(UIStateAction::ActivityInstalled(first, activity));
        assert_eq!(state.activities[&first].pending_open, Some(activity));
        let state = state.apply_action(UIStateAction::ActivityOpeningTaken(first));
        assert!(state.activities[&first].pending_open.is_none());
        let state = state.apply_action(UIStateAction::SelectBranch(second));
        let user = dialect_coach_shared::UserState::new(Uuid::new_v4());
        let message = user.create_user_msg(Uuid::new_v4(), "late");
        let state = state.apply_action(UIStateAction::ReplyEffects(first, message, vec![]));
        assert!(state.reply_effect.is_none());
        assert!(!state.activities[&first].expanded);
    }
    #[test]
    fn generation_failure_keeps_form_and_description_for_retry() {
        let id = Uuid::new_v4();
        let state = UIState::default()
            .apply_action(UIStateAction::ActivityDescription(id, "Dinner".into()))
            .apply_action(UIStateAction::ActivityCreate(id))
            .apply_action(UIStateAction::ActivityBusy(id, ActivityOperation::Generate))
            .apply_action(UIStateAction::ActivityFinished(
                id,
                Some(ActivityOperation::Generate),
            ));
        assert_eq!(state.activities[&id].description, "Dinner");
        assert_eq!(state.activity_creation, Some(id));
        assert!(state.drawer_open);
        let state =
            state.apply_action(UIStateAction::ActivityBusy(id, ActivityOperation::Generate));
        assert_eq!(state.activities[&id].description, "Dinner");
        let state = state.apply_action(UIStateAction::ActivityInstalled(id, Uuid::new_v4()));
        assert!(state.activity_creation.is_none());
        assert!(!state.drawer_open);
    }

    #[test]
    fn late_generation_leaves_another_branch_creation_form_open() {
        let first = Uuid::new_v4();
        let second = Uuid::new_v4();
        let state = UIState::default()
            .apply_action(UIStateAction::SelectBranch(first))
            .apply_action(UIStateAction::ActivityCreate(first))
            .apply_action(UIStateAction::ActivityDescription(first, "Dinner".into()))
            .apply_action(UIStateAction::ActivityBusy(
                first,
                ActivityOperation::Generate,
            ))
            .apply_action(UIStateAction::SelectBranch(second));
        assert!(state.activity_creation.is_none());
        assert!(!state.drawer_open);
        let state = state
            .apply_action(UIStateAction::ActivityCreate(second))
            .apply_action(UIStateAction::ActivityInstalled(first, Uuid::new_v4()));
        assert_eq!(state.activity_creation, Some(second));
        assert!(state.drawer_open);
        assert_eq!(state.activities[&first].description, "Dinner");
    }
}
