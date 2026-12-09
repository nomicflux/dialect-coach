use dialect_coach_shared::config::TtsVoices;
use dialect_coach_shared::models::dialect::dialect_features;
use dialect_coach_shared::models::{Message, User};
use log::error;
use std::rc::Rc;
use uuid::Uuid;
use yew::prelude::*;

use crate::services::connection::{Connection, ConnectionStatus};
use crate::services::enrichment_service::EnrichmentService;
use crate::services::grammar::GrammarService;
use crate::services::plan_service::PlanService;
use crate::services::speech::CloudTtsService;
use crate::services::translation::TranslationService;

use AppStateAction::*;
pub enum AppStateAction {
    SetLoading,
    LoadingComplete,
    SetError(String),
    ClearError,
    SetConnectionState(ConnectionStatus),
    Speak(Message),
    /// The signed-in user and their session token.
    SetUser(User, String),
    /// The voices the server is configured with.
    SetVoices(TtsVoices),
    ClearUser,
    CreateSession(Uuid),
    DestroySession,
    NotifyTTSEnabled(Uuid, bool),
    ProcessAgentMessage(Message),
    SetResponseRateLimited(bool),
    SetAnalysisRateLimited(bool),
    SetTtsRateLimited(bool),
    StorePendingInitialSettings(Option<dialect_coach_shared::InitialUserSettings>),
}

#[derive(Clone, Default, PartialEq)]
pub struct RateLimitState {
    pub response_limited: bool,
    pub analysis_limited: bool,
    pub tts_limited: bool,
}

impl RateLimitState {
    fn after(&self, action: &AppStateAction) -> Self {
        let mut next = self.clone();
        match action {
            AppStateAction::SetResponseRateLimited(limited) => next.response_limited = *limited,
            AppStateAction::SetAnalysisRateLimited(limited) => next.analysis_limited = *limited,
            AppStateAction::SetTtsRateLimited(limited) => next.tts_limited = *limited,
            _ => unreachable!("only rate-limit actions reach the rate-limit state"),
        }
        next
    }
}
#[derive(Clone)]
pub struct AppState {
    pub session_id: Option<Uuid>,
    pub connection_state: ConnectionStatus,
    pub is_loading: bool,
    pub error_message: Option<String>,
    pub current_user: Option<User>,
    /// Kept in memory so a tab can renew its sign-in after the cookie expires.
    pub session_token: Option<String>,
    pub voices: Rc<TtsVoices>,
    pub connection: Connection,
    pub tts_service: Option<Rc<CloudTtsService>>,
    pub translation_service: Rc<TranslationService>,
    pub grammar_service: Rc<GrammarService>,
    pub enrichment_service: Rc<EnrichmentService>,
    pub plan_service: Rc<PlanService>,
    pub autoplay_enabled: bool,
    pub rate_limit_state: RateLimitState,
    pub pending_initial_settings: Option<dialect_coach_shared::InitialUserSettings>,
}
pub fn is_signed_in(current: Option<Uuid>, user_id: Uuid) -> bool {
    current == Some(user_id)
}

impl PartialEq for AppState {
    fn eq(&self, other: &Self) -> bool {
        self.session_id == other.session_id
            && self.connection_state == other.connection_state
            && self.is_loading == other.is_loading
            && self.error_message == other.error_message
            && self.current_user == other.current_user
            && self.session_token == other.session_token
            && self.voices == other.voices
            && self.connection == other.connection
            && match (&self.tts_service, &other.tts_service) {
                (Some(a), Some(b)) => Rc::ptr_eq(a, b),
                (None, None) => true,
                _ => false,
            }
            && Rc::ptr_eq(&self.translation_service, &other.translation_service)
            && Rc::ptr_eq(&self.grammar_service, &other.grammar_service)
            && Rc::ptr_eq(&self.enrichment_service, &other.enrichment_service)
            && Rc::ptr_eq(&self.plan_service, &other.plan_service)
            && self.autoplay_enabled == other.autoplay_enabled
            && self.rate_limit_state == other.rate_limit_state
            && self.pending_initial_settings == other.pending_initial_settings
    }
}

impl Default for AppState {
    fn default() -> Self {
        let connection = Connection::new(&get_ws_url("/ws"));

        Self {
            session_id: None,
            connection_state: ConnectionStatus::Connecting,
            is_loading: false,
            error_message: None,
            current_user: None,
            session_token: None,
            voices: Rc::default(),
            tts_service: Some(Rc::new(CloudTtsService::new(connection.clone()))),
            translation_service: Rc::new(TranslationService::new(connection.clone())),
            grammar_service: Rc::new(GrammarService::new(connection.clone())),
            enrichment_service: Rc::new(EnrichmentService::new(connection.clone())),
            plan_service: Rc::new(PlanService::new(connection.clone())),
            connection,
            autoplay_enabled: false,
            rate_limit_state: RateLimitState::default(),
            pending_initial_settings: None,
        }
    }
}

impl AppState {
    pub fn session_id(&self) -> Option<Uuid> {
        self.session_id
    }

    fn speak(&self, msg: &Message) {
        let dialect = msg.metadata.dialect;
        if !dialect_features(dialect, &self.voices).has_tts() {
            return;
        }
        let tts_service = self.tts_service.clone();
        let user_id = self.current_user.as_ref().map(|u| u.id);
        let text = msg.get_tts_content();
        wasm_bindgen_futures::spawn_local(async move {
            if let Some(tts) = tts_service
                && let Some(uid) = user_id
                && let Err(e) = tts.speak(uid, &text, dialect).await
            {
                error!("Failed to replay message with TTS: {}", e);
            }
        });
    }

    fn autoplay(&self, msg: &Message) {
        // Read autoplay_enabled from AppState's own state (not from UserState handle)
        if self.autoplay_enabled {
            self.speak(msg);
        }
    }

    fn signed_in(&mut self, session: Option<(User, String)>) {
        let (user, token) = session.unzip();
        self.current_user = user;
        self.session_token = token;
    }

    fn limit(&mut self, action: &AppStateAction) {
        self.rate_limit_state = self.rate_limit_state.after(action);
    }
    fn notify_tts(&mut self, user_id: Uuid, enabled: bool) {
        if is_signed_in(self.current_user.as_ref().map(|user| user.id), user_id) {
            self.autoplay_enabled = enabled;
        }
    }

    fn apply(&mut self, action: AppStateAction) {
        match action {
            l @ (SetLoading | LoadingComplete) => self.is_loading = matches!(l, SetLoading),
            SetError(msg) => self.error_message = Some(msg),
            ClearError => self.error_message = None,
            SetConnectionState(state) => self.connection_state = state,
            Speak(msg) => self.speak(&msg),
            SetUser(user, token) => self.signed_in(Some((user, token))),
            SetVoices(voices) => self.voices = Rc::new(voices),
            ClearUser => self.signed_in(None),
            CreateSession(uuid) => self.session_id = Some(uuid),
            DestroySession => self.session_id = None,
            NotifyTTSEnabled(id, on) => self.notify_tts(id, on),
            ProcessAgentMessage(msg) => self.autoplay(&msg),
            StorePendingInitialSettings(s) => self.pending_initial_settings = s,
            l @ (SetResponseRateLimited(_) | SetAnalysisRateLimited(_) | SetTtsRateLimited(_)) => {
                self.limit(&l)
            }
        }
    }

    pub fn apply_action(&self, action: AppStateAction) -> Self {
        let mut next = self.clone();
        next.apply(action);
        next
    }
}

impl Reducible for AppState {
    type Action = AppStateAction;

    fn reduce(self: Rc<Self>, action: Self::Action) -> Rc<Self> {
        self.apply_action(action).into()
    }
}

fn get_base_url() -> String {
    web_sys::window()
        .and_then(|w| w.location().origin().ok())
        .unwrap_or_else(|| "http://localhost:3000".to_string())
}

fn get_ws_url(path: &str) -> String {
    let base = get_base_url();
    let ws_protocol = if base.starts_with("https") {
        "wss"
    } else {
        "ws"
    };
    let host = base
        .trim_start_matches("http://")
        .trim_start_matches("https://");
    format!("{}://{}{}", ws_protocol, host, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_is_signed_in_matches_only_the_current_user() {
        let user = User::new(
            Uuid::new_v4(),
            "ana".to_string(),
            "a@example.com".to_string(),
        );
        assert!(is_signed_in(Some(user.id), user.id));
        assert!(!is_signed_in(Some(user.id), Uuid::new_v4()));
        assert!(!is_signed_in(None, user.id));
    }

    #[test]
    fn test_rate_limit_state_after_sets_only_the_named_limit() {
        let limits = RateLimitState::default();
        let response = limits.after(&AppStateAction::SetResponseRateLimited(true));
        let analysis = response.after(&AppStateAction::SetAnalysisRateLimited(true));
        let tts = analysis.after(&AppStateAction::SetTtsRateLimited(true));
        assert_eq!(
            (response.response_limited, response.analysis_limited),
            (true, false)
        );
        assert_eq!(
            (analysis.analysis_limited, analysis.tts_limited),
            (true, false)
        );
        assert!(tts.response_limited && tts.analysis_limited && tts.tts_limited);
    }
}
