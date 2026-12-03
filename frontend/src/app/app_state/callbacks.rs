use crate::app::app_state::{AppState, AppStateAction, SessionAction, SessionState, is_signed_in};
use crate::services::connection::RequestError;
use crate::services::persistence;
use dialect_coach_shared::models::Message;
use dialect_coach_shared::{
    ClientEnvelope, ClientMessage, Reply, RequestId, SaveGuard, SaveOutcome, UserState,
};
use log::{error, info};
use std::cell::RefCell;
use std::future::Future;
use std::rc::Rc;
use uuid::Uuid;
use wasm_bindgen_futures::spawn_local;
use yew::prelude::*;

const UNKEPT: &str = "This browser couldn't keep your unsent changes.";

pub fn on_replay_message(app_state: UseReducerHandle<AppState>) -> Callback<Message> {
    let app_state = app_state.clone();

    Callback::from(move |msg: Message| {
        info!("Replaying message with TTS: {}", msg.get_content());
        app_state.dispatch(AppStateAction::Speak(msg));
    })
}

pub fn on_user_state_ws_open(session: UseReducerHandle<SessionState>) -> Callback<()> {
    Callback::from(move |_| {
        info!("Sign-in renewed; saving current state");
        session.dispatch(SessionAction::MarkDirty);
    })
}

/// A save's outcome; a lost save is redone when the connection reopens.
pub fn save_result(outcome: Result<Reply, RequestError>) -> Result<SaveOutcome, String> {
    match outcome {
        Ok(Reply::UserStateSaved(result)) => result,
        Ok(other) => unreachable!("a save is answered with UserStateSaved, got {:?}", other),
        Err(RequestError::Lost) => {
            Err("connection dropped before the save was acknowledged".into())
        }
        Err(RequestError::Failed(e)) => Err(e),
    }
}

/// The signed-in user and current revision, kept current on every render and
/// advanced when a save answer arrives before the next render.
pub type SignedIn = Rc<RefCell<Option<(Uuid, u64)>>>;

/// What the session and the app do with the server's answer to a save: record the
/// stored revision, or take the server's copy (and its text-to-speech flag) when
/// the save was out of date. Applied only after `classify_answer` found `user_id` signed in.
pub fn outcome_actions(
    outcome: SaveOutcome,
    user_id: Uuid,
) -> (SessionAction, Option<AppStateAction>) {
    match outcome {
        SaveOutcome::Saved { revision } => (SessionAction::Revised(revision), None),
        SaveOutcome::Stale(server) => {
            let tts = AppStateAction::NotifyTTSEnabled(user_id, server.tts_enabled);
            (SessionAction::Login(*server), Some(tts))
        }
    }
}

fn apply_outcome(
    outcome: SaveOutcome,
    user_id: Uuid,
    handles: (&UseReducerHandle<SessionState>, &UseReducerHandle<AppState>),
) {
    let (on_session, on_app) = outcome_actions(outcome, user_id);
    handles.0.dispatch(on_session);
    if let Some(action) = on_app {
        handles.1.dispatch(action);
    }
}

/// A save's answer, sorted by whether it is the signed-in user's.
pub enum Answered {
    ForUser(SaveOutcome),
    Ignored,
    Failed(String),
}

fn classify_own_answer(outcome: SaveOutcome, current: &mut u64) -> Answered {
    let revision = match &outcome {
        SaveOutcome::Saved { revision } => *revision,
        SaveOutcome::Stale(server) => server.revision,
    };
    if matches!(outcome, SaveOutcome::Stale(_)) && revision <= *current {
        return Answered::Ignored;
    }
    *current = (*current).max(revision);
    Answered::ForUser(outcome)
}

pub fn classify_answer(
    result: Result<SaveOutcome, String>,
    signed_in: &mut Option<(Uuid, u64)>,
    user_id: Uuid,
) -> Answered {
    match result {
        Ok(outcome) if is_signed_in(signed_in.as_ref().map(|(id, _)| *id), user_id) => {
            classify_own_answer(outcome, &mut signed_in.as_mut().unwrap().1)
        }
        Ok(_) => Answered::Ignored,
        Err(e) => Answered::Failed(e),
    }
}

/// Once save `id` is answered for the signed-in user, this browser no longer needs
/// the state it carried. An answer for anyone else touches nothing.
fn forget_kept(user_id: Uuid, ids: (RequestId, Uuid), outcome: &SaveOutcome) {
    if let Err(e) = persistence::clear_user_state_after(user_id, ids, outcome) {
        error!("Failed to forget the saved state: {}", e);
    }
}

pub fn on_user_state_save_response(
    (user_id, id, tab): (Uuid, RequestId, Uuid),
    handles: (UseReducerHandle<SessionState>, UseReducerHandle<AppState>),
    signed_in: SignedIn,
) -> Callback<Result<SaveOutcome, String>> {
    Callback::from(move |result: Result<SaveOutcome, String>| {
        match classify_answer(result, &mut signed_in.borrow_mut(), user_id) {
            Answered::ForUser(outcome) => {
                info!("User state save answered by the server");
                forget_kept(user_id, (id, tab), &outcome);
                apply_outcome(outcome, user_id, (&handles.0, &handles.1));
            }
            Answered::Ignored => info!("Ignored an unrelated or outdated save answer"),
            Answered::Failed(e) => error!("Failed to save user state to backend: {}", e),
        }
    })
}

/// A failed write to browser storage means a refresh could lose unsent work.
pub fn report_unkept(app_state: &UseReducerHandle<AppState>, kept: Result<(), String>) {
    if let Err(e) = kept {
        error!("{}", e);
        app_state.dispatch(AppStateAction::SetError(UNKEPT.to_string()));
    }
}

/// The pages a kept copy is recorded under: the pages whose saves of it may have
/// landed unseen, ending with this page. A save names the same list.
pub fn with_page(restores: &[Uuid], tab: Uuid) -> Vec<Uuid> {
    let mut pages = restores.to_vec();
    if !pages.contains(&tab) {
        pages.push(tab);
    }
    pages
}

/// Keep each unsaved change in this browser at once, so a refresh cannot lose it.
pub fn keep_user_state(
    app_state: &UseReducerHandle<AppState>,
) -> impl Fn(&UserState, &[Uuid]) + 'static {
    let app_state = app_state.clone();
    move |state, restores| {
        let pages = with_page(restores, app_state.connection.tab());
        let kept = persistence::save_user_state(state.user_id, state, None, &pages);
        report_unkept(&app_state, kept);
    }
}

fn save_envelope(id: RequestId, state: &UserState, guard: SaveGuard) -> ClientEnvelope {
    let body = ClientMessage::SaveUserState {
        state: Box::new(state.clone()),
        guard,
    };
    ClientEnvelope { id, body }
}

fn send_save(
    app_state: &UseReducerHandle<AppState>,
    state: &UserState,
    (id, pages): (RequestId, Vec<Uuid>),
) -> impl Future<Output = Result<Reply, RequestError>> + use<> {
    let tab = app_state.connection.tab();
    let seq = app_state.connection.next_seq();
    let guard = SaveGuard {
        tab,
        restores: pages,
        seq,
    };
    let envelope = save_envelope(id, state, guard);
    app_state.connection.submit(envelope)
}

fn submit_save(
    handles: (&UseReducerHandle<AppState>, &UseReducerHandle<SessionState>),
    signed_in: &SignedIn,
    state: &UserState,
    restores: &[Uuid],
) {
    let (app_state, session) = handles;
    let (id, tab) = (Uuid::new_v4(), app_state.connection.tab());
    let pages = with_page(restores, tab);
    let kept = persistence::save_user_state(state.user_id, state, Some(id), &pages);
    report_unkept(app_state, kept);
    let saved = send_save(app_state, state, (id, pages));
    info!("UserState save request submitted");
    session.dispatch(SessionAction::Saved);
    let answered = (session.clone(), app_state.clone());
    let on_saved =
        on_user_state_save_response((state.user_id, id, tab), answered, signed_in.clone());
    spawn_local(async move { on_saved.emit(save_result(saved.await)) });
}

/// Send the state to the server. It counts as saved once submitted; a save lost to a
/// dropped connection is redone when the connection reopens.
pub fn save_user_state(
    app_state: &UseReducerHandle<AppState>,
    session: &UseReducerHandle<SessionState>,
    signed_in: &SignedIn,
) -> impl Fn(&UserState, &[Uuid]) + 'static {
    let (app_state, session, signed_in) = (app_state.clone(), session.clone(), signed_in.clone());
    move |state, restores| submit_save((&app_state, &session), &signed_in, state, restores)
}

pub fn on_user_state_usage_stats_update(
    session: UseReducerHandle<SessionState>,
) -> Callback<dialect_coach_shared::UsageStats> {
    Callback::from(move |usage_stats: dialect_coach_shared::UsageStats| {
        info!("Received usage stats update");
        session.dispatch(SessionAction::UpdateUsageStats(usage_stats));
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::app_state::user::{SettingsAction, UserDomainAction};

    fn saved(revision: u64) -> SaveOutcome {
        SaveOutcome::Saved { revision }
    }

    #[test]
    fn test_save_result() {
        let accepted = Ok(Reply::UserStateSaved(Ok(saved(3))));
        assert_eq!(save_result(accepted), Ok(saved(3)));
        let refused = Ok(Reply::UserStateSaved(Err("db down".to_string())));
        assert_eq!(save_result(refused), Err("db down".to_string()));
        assert!(save_result(Err(RequestError::Lost)).is_err());
        let failed = Err(RequestError::Failed("internal error".to_string()));
        assert_eq!(save_result(failed), Err("internal error".to_string()));
    }

    #[test]
    fn test_save_result_carries_the_stored_copy_of_a_stale_save() {
        let server = UserState::new(Uuid::new_v4());
        let stale = SaveOutcome::Stale(Box::new(server));
        let reply = Ok(Reply::UserStateSaved(Ok(stale.clone())));
        assert_eq!(save_result(reply), Ok(stale));
    }

    #[test]
    fn test_outcome_actions_record_the_stored_revision_for_the_user() {
        let user_id = Uuid::new_v4();
        let (on_session, on_app) = outcome_actions(saved(5), user_id);
        assert!(on_session == SessionAction::Revised(5));
        assert!(on_app.is_none());
    }

    #[test]
    fn test_outcome_actions_take_the_server_copy_and_its_tts_flag_of_a_stale_save() {
        let mut server = UserState::new(Uuid::new_v4());
        server.tts_enabled = true;
        let stale = SaveOutcome::Stale(Box::new(server.clone()));
        let (on_session, on_app) = outcome_actions(stale, server.user_id);
        assert!(on_session == SessionAction::Login(server.clone()));
        assert!(matches!(
            on_app,
            Some(AppStateAction::NotifyTTSEnabled(id, true)) if id == server.user_id
        ));
    }

    #[test]
    fn test_answer_for_the_signed_in_user_is_applied() {
        let user_id = Uuid::new_v4();
        let mut current = Some((user_id, 1));
        let answered = classify_answer(Ok(saved(2)), &mut current, user_id);
        assert!(matches!(
            answered,
            Answered::ForUser(SaveOutcome::Saved { revision: 2 })
        ));
        assert_eq!(current, Some((user_id, 2)));
    }

    #[test]
    fn test_repeated_refusal_preserves_edits_against_the_first_server_copy() {
        let mut server = UserState::new(Uuid::new_v4());
        server.revision = 5;
        let mut current = Some((server.user_id, 3));
        let stale = SaveOutcome::Stale(Box::new(server.clone()));
        let first = classify_answer(Ok(stale.clone()), &mut current, server.user_id);
        assert!(matches!(first, Answered::ForUser(_)));
        let user_id = server.user_id;
        let session = Rc::new(SessionState::default()).reduce(SessionAction::Login(server));
        let edit = UserDomainAction::Settings(SettingsAction::ToggleTTS);
        let edited = session.reduce(SessionAction::Domain(edit));
        let second = classify_answer(Ok(stale), &mut current, user_id);
        assert!(matches!(second, Answered::Ignored));
        assert!(edited.needs_save);
        assert!(edited.user.as_ref().unwrap().tts_enabled);
        assert_eq!(current.unwrap().1, 5);
    }

    #[test]
    fn test_late_refusal_after_a_newer_save_is_ignored() {
        let mut server = UserState::new(Uuid::new_v4());
        server.revision = 4;
        let mut current = Some((server.user_id, 3));
        let accepted = classify_answer(Ok(saved(6)), &mut current, server.user_id);
        let user_id = server.user_id;
        let late = classify_answer(
            Ok(SaveOutcome::Stale(Box::new(server))),
            &mut current,
            user_id,
        );
        assert!(matches!(accepted, Answered::ForUser(_)));
        assert!(matches!(late, Answered::Ignored));
        assert_eq!(current.unwrap().1, 6);
    }

    #[test]
    fn test_answer_for_another_user_or_after_sign_out_is_ignored_before_anything_is_cleared() {
        let user_id = Uuid::new_v4();
        let other = classify_answer(Ok(saved(2)), &mut Some((Uuid::new_v4(), 1)), user_id);
        let signed_out = classify_answer(Ok(saved(2)), &mut None, user_id);
        assert!(matches!(other, Answered::Ignored));
        assert!(matches!(signed_out, Answered::Ignored));
    }

    #[test]
    fn test_failed_save_is_reported_whoever_is_signed_in() {
        let failed = classify_answer(Err("db down".to_string()), &mut None, Uuid::new_v4());
        assert!(matches!(failed, Answered::Failed(e) if e == "db down"));
    }

    #[test]
    fn test_with_page_appends_this_page_once() {
        let (first, tab) = (Uuid::new_v4(), Uuid::new_v4());
        assert_eq!(with_page(&[], tab), vec![tab]);
        assert_eq!(with_page(&[first], tab), vec![first, tab]);
        assert_eq!(with_page(&[first, tab], tab), vec![first, tab]);
    }

    #[test]
    fn test_save_envelope_carries_the_state_and_the_guard() {
        let (id, tab, page) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
        let state = UserState::new(Uuid::new_v4());
        let guard = SaveGuard {
            tab,
            restores: vec![page, tab],
            seq: 4,
        };
        let envelope = save_envelope(id, &state, guard.clone());
        assert_eq!(envelope.id, id);
        let ClientMessage::SaveUserState {
            state: sent,
            guard: sent_guard,
        } = envelope.body
        else {
            panic!("a save is a SaveUserState request");
        };
        assert_eq!((*sent, sent_guard), (state, guard));
    }
}
