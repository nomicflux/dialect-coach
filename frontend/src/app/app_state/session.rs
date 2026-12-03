use super::user::UserDomainAction;
use super::user::reducer::apply_user_state_action;
use dialect_coach_shared::UserState;
use std::rc::Rc;
use uuid::Uuid;
use yew::prelude::*;

#[derive(Clone, PartialEq)]
pub enum SessionAction {
    Login(UserState),
    Restored(Vec<Uuid>),
    Logout,
    Domain(UserDomainAction),
    Saved,
    MarkDirty,
    UpdateUsageStats(dialect_coach_shared::UsageStats),
    Revised(u64),
}

#[derive(Clone, PartialEq, Default)]
pub struct SessionState {
    pub user: Option<UserState>,
    pub needs_save: bool,
    pub restores: Vec<Uuid>,
}

impl SessionState {
    fn signed_in(user: UserState) -> Rc<Self> {
        SessionState {
            user: Some(user),
            needs_save: false,
            restores: Vec::new(),
        }
        .into()
    }

    fn restoring(&self, pages: Vec<Uuid>) -> Rc<Self> {
        SessionState {
            user: self.user.clone(),
            needs_save: self.user.is_some(),
            restores: pages,
        }
        .into()
    }

    fn revised(self: Rc<Self>, revision: u64) -> Rc<Self> {
        let Some(user) = &self.user else {
            return self;
        };
        let mut next = user.clone();
        next.revision = next.revision.max(revision);
        SessionState {
            user: Some(next),
            needs_save: self.needs_save,
            restores: Vec::new(),
        }
        .into()
    }

    fn with_needs_save(&self, needs_save: bool) -> Rc<Self> {
        SessionState {
            user: self.user.clone(),
            needs_save,
            restores: self.restores.clone(),
        }
        .into()
    }

    fn domain(self: Rc<Self>, domain_action: UserDomainAction) -> Rc<Self> {
        let Some(user) = &self.user else {
            return self;
        };
        // Convert strictly typed domain action to generic action for the reducer
        let new_user_state = apply_user_state_action(user, domain_action.into());
        SessionState {
            user: Some(new_user_state),
            needs_save: true,
            restores: self.restores.clone(),
        }
        .into()
    }

    fn edited(self: Rc<Self>, edit: impl FnOnce(&mut UserState)) -> Rc<Self> {
        let Some(user) = &self.user else {
            return self;
        };
        let mut next = user.clone();
        edit(&mut next);
        SessionState {
            user: Some(next),
            needs_save: self.needs_save,
            restores: self.restores.clone(),
        }
        .into()
    }
}

impl Reducible for SessionState {
    type Action = SessionAction;

    fn reduce(self: Rc<Self>, action: Self::Action) -> Rc<Self> {
        match action {
            SessionAction::Login(user) => SessionState::signed_in(user),
            SessionAction::Restored(pages) => self.restoring(pages),
            SessionAction::Logout => SessionState::default().into(),
            SessionAction::Domain(domain_action) => self.domain(domain_action),
            SessionAction::Saved => self.with_needs_save(false),
            SessionAction::MarkDirty => self.with_needs_save(self.user.is_some()),
            SessionAction::UpdateUsageStats(stats) => self.edited(|user| user.usage_stats = stats),
            SessionAction::Revised(revision) => self.revised(revision),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::app_state::user::SettingsAction;

    fn signed_in(needs_save: bool) -> Rc<SessionState> {
        let user = UserState::new(Uuid::new_v4());
        SessionState {
            user: Some(user),
            needs_save,
            restores: Vec::new(),
        }
        .into()
    }

    fn reduced(state: &Rc<SessionState>, action: SessionAction) -> Rc<SessionState> {
        state.clone().reduce(action)
    }

    fn revised(state: &Rc<SessionState>, revision: u64) -> Rc<SessionState> {
        reduced(state, SessionAction::Revised(revision))
    }

    #[test]
    fn test_revised_sets_the_revision_without_marking_the_state_dirty() {
        let next = revised(&signed_in(false), 4);
        let user = next.user.as_ref().unwrap();
        assert_eq!((user.revision, user.revised_by), (4, None));
        assert!(!next.needs_save);
    }

    #[test]
    fn test_revised_never_lowers_the_revision() {
        let higher = revised(&signed_in(false), 6);
        let after_late_reply = revised(&higher, 4);
        assert_eq!(after_late_reply.user.as_ref().unwrap().revision, 6);
        assert_eq!(
            revised(&after_late_reply, 9)
                .user
                .as_ref()
                .unwrap()
                .revision,
            9
        );
    }
    #[test]
    fn test_revised_keeps_a_pending_save_pending() {
        let next = revised(&signed_in(true), 2);
        assert!(next.needs_save);
    }

    #[test]
    fn test_revised_without_a_user_changes_nothing() {
        let signed_out = Rc::new(SessionState::default());
        let action = SessionAction::Revised(1);
        assert!(Rc::ptr_eq(&signed_out, &reduced(&signed_out, action)));
    }

    #[test]
    fn test_answers_retire_the_restored_page_and_a_submitted_save_does_not() {
        let restored = reduced(
            &signed_in(false),
            SessionAction::Restored(vec![Uuid::new_v4()]),
        );
        assert!(!reduced(&restored, SessionAction::Saved).restores.is_empty());
        assert!(revised(&restored, 2).restores.is_empty());
        let server = restored.user.clone().unwrap();
        assert!(
            reduced(&restored, SessionAction::Login(server))
                .restores
                .is_empty()
        );
    }

    #[test]
    fn test_login_with_the_server_copy_replaces_unsent_changes() {
        let dirty = signed_in(true);
        let mut server = dirty.user.clone().unwrap();
        server.revision = 9;
        let next = reduced(&dirty, SessionAction::Login(server.clone()));
        assert_eq!(next.user, Some(server));
        assert!(!next.needs_save);
    }

    #[test]
    fn test_domain_action_marks_the_state_dirty() {
        let toggle = UserDomainAction::Settings(SettingsAction::ToggleTTS);
        let next = reduced(&signed_in(false), SessionAction::Domain(toggle));
        assert!(next.needs_save);
        assert!(next.user.as_ref().unwrap().tts_enabled);
    }

    #[test]
    fn test_saved_and_mark_dirty_set_the_save_flag() {
        let dirty = reduced(&signed_in(false), SessionAction::MarkDirty);
        assert!(dirty.needs_save);
        assert!(!reduced(&dirty, SessionAction::Saved).needs_save);
        let signed_out = Rc::new(SessionState::default());
        assert!(!reduced(&signed_out, SessionAction::MarkDirty).needs_save);
    }

    #[test]
    fn test_logout_clears_the_user_and_the_save_flag() {
        let next = reduced(&signed_in(true), SessionAction::Logout);
        assert!(*next == SessionState::default());
    }

    #[test]
    fn test_usage_stats_update_keeps_the_save_flag() {
        let stats = dialect_coach_shared::UsageStats::default();
        let next = reduced(&signed_in(true), SessionAction::UpdateUsageStats(stats));
        assert!(next.needs_save);
    }

    #[test]
    fn test_restored_remembers_the_page_and_asks_for_a_save() {
        let page = Uuid::new_v4();
        let next = reduced(&signed_in(false), SessionAction::Restored(vec![page]));
        assert_eq!(next.restores, vec![page]);
        assert!(next.needs_save);
    }

    #[test]
    fn test_a_submitted_save_keeps_the_restored_page_for_a_redo() {
        let page = Uuid::new_v4();
        let restored = reduced(&signed_in(false), SessionAction::Restored(vec![page]));
        let submitted = reduced(&restored, SessionAction::Saved);
        let kept = reduced(&submitted, SessionAction::MarkDirty);
        assert_eq!(kept.restores, vec![page]);
        assert!(kept.needs_save);
    }

    #[test]
    fn test_login_and_logout_forget_the_restored_page() {
        let restored = reduced(
            &signed_in(false),
            SessionAction::Restored(vec![Uuid::new_v4()]),
        );
        let user = restored.user.clone().unwrap();
        assert_eq!(
            reduced(&restored, SessionAction::Login(user)).restores,
            Vec::<Uuid>::new()
        );
        assert!(
            reduced(&restored, SessionAction::Logout)
                .restores
                .is_empty()
        );
    }

    #[test]
    fn test_edits_keep_the_restored_page_until_the_save() {
        let page = Uuid::new_v4();
        let restored = reduced(&signed_in(false), SessionAction::Restored(vec![page]));
        let usage = dialect_coach_shared::UsageStats::default();
        let revised = reduced(&restored, SessionAction::UpdateUsageStats(usage));
        let toggle = UserDomainAction::Settings(SettingsAction::ToggleTTS);
        let edited = reduced(&restored, SessionAction::Domain(toggle));
        assert_eq!(
            (revised.restores.clone(), edited.restores.clone()),
            (vec![page], vec![page])
        );
    }

    #[test]
    fn test_restored_without_a_user_asks_for_nothing() {
        let signed_out = Rc::new(SessionState::default());
        let next = reduced(&signed_out, SessionAction::Restored(vec![Uuid::new_v4()]));
        assert!(!next.needs_save);
    }
}
