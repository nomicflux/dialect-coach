use super::{
    AgentResponse, CefrLevel, Dialect, Explained, Formality, Language, LanguageLevel,
    LanguageOption, LearningGoal, Mistake, TeachingMode, UserGender,
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Initial settings for new user registration
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InitialUserSettings {
    pub language: Language,
    pub dialect: Dialect,
    pub level: LanguageLevel,
    pub gender: UserGender,
    pub show_experimental_dialects: bool,
}

impl Default for InitialUserSettings {
    fn default() -> Self {
        Self {
            language: Language::Spanish,
            dialect: Dialect::SpanishArgentinian,
            level: LanguageLevel::Cefr(CefrLevel::B1),
            gender: UserGender::NonBinary,
            show_experimental_dialects: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum MessageContent {
    UserMessage { content: String },
    AgentMessage { content: Box<AgentResponse> },
}

impl MessageContent {
    pub fn as_str(&self) -> &str {
        match self {
            Self::UserMessage { content } => content.as_str(),
            Self::AgentMessage { content } => (*content).as_str(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ConversationContext {
    #[serde(default)]
    pub branch_id: Option<Uuid>,
    #[serde(default)]
    pub activity: Option<super::ActivityContext>,
    pub active_plan: Option<super::LanguagePlan>,
    pub learning_goals: Vec<super::LearningGoal>,
    pub past_mistakes: Vec<super::Mistake>,
    pub past_explained: Vec<super::Explained>,
    pub past_translated: Vec<crate::models::agent::Translated>,
    pub past_exploratory: Vec<crate::models::agent::Exploratory>,
    pub user_gender: UserGender,
    pub language_option: Option<LanguageOption>,
    pub dialect: Dialect,
    pub formality: Formality,
    pub teaching_mode: TeachingMode,
    pub language_level: super::LanguageLevel,
    pub context_messages: Vec<Message>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum AIActionRequest {
    StartActivity {
        context: Box<ConversationContext>,
    },
    StartConversation {
        context: Box<ConversationContext>,
    },
    ContinueBranch {
        parent_message_id: Uuid,
        context: Box<ConversationContext>,
    },
    ExplainMessage {
        message_content: String,
        dialect: Dialect,
        formality: Formality,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PhraseTranslation {
    pub target_text: String,
    pub english: String,
}

/// Request to translate a phrase to a dialect
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TranslateRequest {
    pub phrase: String,
    pub context: String,
    pub dialect: String,
    pub formality: Option<String>,
}

/// Response from translation endpoint
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TranslateResponse {
    pub original_sentence: String,
    pub segmented_phrases: Vec<PhraseTranslation>,
    pub success: bool,
    pub error: Option<String>,
}

/// Request to explain grammar of a phrase
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GrammarRequest {
    pub phrase: String,
    pub context: String,
    pub dialect: String,
}

/// Response from grammar explanation endpoint
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GrammarResponse {
    pub original_phrase: String,
    pub explanations: Vec<GrammarExplanation>,
    pub success: bool,
    pub error: Option<String>,
}

/// Single grammar explanation element
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct GrammarExplanation {
    pub element: String,
    pub explanation: String,
}

/// A message in a chat session
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Message {
    #[serde(default)]
    pub activity_snapshot_id: Option<Uuid>,
    pub id: Uuid,
    pub parent_id: Option<Uuid>,
    pub metadata: MessageMetadata,
    pub content: MessageContent,
}

impl Message {
    pub fn as_str(&self) -> &str {
        self.content.as_str()
    }
}

/// Metadata associated with a message
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MessageMetadata {
    pub formality: Formality,
    pub teaching_mode: TeachingMode,
    pub language: Language,
    pub dialect: Dialect,
    pub timestamp: DateTime<Utc>,
    pub session_id: Uuid,
}

impl MessageMetadata {
    pub fn new(
        formality: Formality,
        teaching_mode: TeachingMode,
        language: Language,
        dialect: Dialect,
        timestamp: DateTime<Utc>,
        session_id: Uuid,
    ) -> Self {
        Self {
            formality,
            teaching_mode,
            language,
            dialect,
            timestamp,
            session_id,
        }
    }

    pub fn at_now(
        formality: Formality,
        teaching_mode: TeachingMode,
        language: Language,
        dialect: Dialect,
        session_id: Uuid,
    ) -> Self {
        Self::new(
            formality,
            teaching_mode,
            language,
            dialect,
            Utc::now(),
            session_id,
        )
    }
}

impl Message {
    pub fn user_message(
        content: String,
        metadata: MessageMetadata,
        parent_id: Option<Uuid>,
    ) -> Self {
        Self {
            activity_snapshot_id: None,
            id: Uuid::new_v4(),
            content: MessageContent::UserMessage { content },
            metadata,
            parent_id,
        }
    }

    pub fn agent_message(
        content: AgentResponse,
        metadata: MessageMetadata,
        parent_id: Option<Uuid>,
    ) -> Self {
        Self {
            activity_snapshot_id: None,
            id: Uuid::new_v4(),
            content: MessageContent::AgentMessage {
                content: Box::new(content),
            },
            metadata,
            parent_id,
        }
    }

    pub fn get_content(&self) -> String {
        match self.content.clone() {
            MessageContent::UserMessage { content } => content,
            MessageContent::AgentMessage { content } => content.response,
        }
    }

    pub fn get_tts_content(&self) -> String {
        match &self.content {
            MessageContent::UserMessage { content } => content.clone(),
            MessageContent::AgentMessage { content } => content.get_tts_text().to_string(),
        }
    }

    pub fn is_agent(&self) -> bool {
        matches!(self.content, MessageContent::AgentMessage { .. })
    }
}

/// Past learning items grouped together
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct PastLearningItems {
    pub mistakes: Vec<Mistake>,
    pub explained: Vec<Explained>,
    pub translated: Vec<crate::models::agent::Translated>,
    pub exploratory: Vec<crate::models::agent::Exploratory>,
}

use super::LanguagePlan;

/// User message with past learning items for context
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UserMessageWithContext {
    #[serde(default)]
    pub activity: Option<super::ActivityContext>,
    pub user_id: Uuid,
    pub message: Message,
    pub past_mistakes: Vec<Mistake>,
    pub past_explained: Vec<Explained>,
    pub past_translated: Vec<crate::models::agent::Translated>,
    pub past_exploratory: Vec<crate::models::agent::Exploratory>,
    pub active_branch_id: Uuid,
    pub active_plan: Option<LanguagePlan>,
    pub context_messages: Vec<Message>,
    pub learning_goals: Vec<LearningGoal>,
    pub user_gender: UserGender,
    pub language_option: Option<LanguageOption>,
    pub language_level: super::LanguageLevel,
}

pub struct UserMessageWithContextBuilder {
    activity: Option<super::ActivityContext>,
    user_id: Uuid,
    message: Message,
    past_learning_items: PastLearningItems,
    active_branch_id: Uuid,
    active_plan: Option<LanguagePlan>,
    context_messages: Vec<Message>,
    learning_goals: Vec<LearningGoal>,
    user_gender: UserGender,
    language_option: Option<LanguageOption>,
    language_level: super::LanguageLevel,
}

impl UserMessageWithContextBuilder {
    pub fn new(user_id: Uuid, message: Message) -> Self {
        Self {
            user_id,
            message,
            activity: None,
            past_learning_items: PastLearningItems::default(),
            active_branch_id: Uuid::nil(),
            active_plan: None,
            context_messages: Vec::new(),
            learning_goals: Vec::new(),
            user_gender: UserGender::NonBinary,
            language_option: None,
            language_level: super::LanguageLevel::default(),
        }
    }

    pub fn activity(mut self, activity: Option<super::ActivityContext>) -> Self {
        self.activity = activity;
        self
    }

    pub fn past_learning_items(mut self, items: PastLearningItems) -> Self {
        self.past_learning_items = items;
        self
    }

    pub fn active_branch_id(mut self, id: Uuid) -> Self {
        self.active_branch_id = id;
        self
    }

    pub fn active_plan(mut self, plan: Option<LanguagePlan>) -> Self {
        self.active_plan = plan;
        self
    }

    pub fn context_messages(mut self, messages: Vec<Message>) -> Self {
        self.context_messages = messages;
        self
    }

    pub fn learning_goals(mut self, goals: Vec<LearningGoal>) -> Self {
        self.learning_goals = goals;
        self
    }

    pub fn user_gender(mut self, gender: UserGender) -> Self {
        self.user_gender = gender;
        self
    }

    pub fn language_option(mut self, option: Option<LanguageOption>) -> Self {
        self.language_option = option;
        self
    }

    pub fn language_level(mut self, level: super::LanguageLevel) -> Self {
        self.language_level = level;
        self
    }

    pub fn build(self) -> UserMessageWithContext {
        UserMessageWithContext {
            activity: self.activity,
            user_id: self.user_id,
            message: self.message,
            past_mistakes: self.past_learning_items.mistakes,
            past_explained: self.past_learning_items.explained,
            past_translated: self.past_learning_items.translated,
            past_exploratory: self.past_learning_items.exploratory,
            active_branch_id: self.active_branch_id,
            active_plan: self.active_plan,
            context_messages: self.context_messages,
            learning_goals: self.learning_goals,
            user_gender: self.user_gender,
            language_option: self.language_option,
            language_level: self.language_level,
        }
    }
}

impl UserMessageWithContext {
    pub fn builder(user_id: Uuid, message: Message) -> UserMessageWithContextBuilder {
        UserMessageWithContextBuilder::new(user_id, message)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_initial_user_settings_default() {
        let settings = InitialUserSettings::default();
        assert_eq!(settings.language, Language::Spanish);
        assert_eq!(settings.dialect, Dialect::SpanishArgentinian);
        assert_eq!(settings.level, LanguageLevel::Cefr(CefrLevel::B1));
        assert_eq!(settings.gender, UserGender::NonBinary);
        assert!(!settings.show_experimental_dialects);
    }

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
    fn test_new_message() {
        let session_id = Uuid::new_v4();
        let msg = Message::user_message("Hello".to_string(), test_metadata(session_id), None);

        assert_eq!(msg.metadata.session_id, session_id);
        assert_eq!(msg.get_content(), "Hello");
        assert_eq!(msg.metadata.formality, Formality::Informal);
        assert_eq!(msg.metadata.teaching_mode, TeachingMode::Immersive);
    }

    #[test]
    fn test_metadata_serialization() {
        let msg = Message::user_message("Hola".to_string(), test_metadata(Uuid::new_v4()), None);

        let json = serde_json::to_string(&msg).unwrap();
        assert!(json.contains("\"formality\":\"informal\""));
        assert!(json.contains("\"teaching_mode\":\"immersive\""));

        // Verify metadata fields are not null
        assert!(!json.contains("\"formality\":null"));
        assert!(!json.contains("\"teaching_mode\":null"));
    }

    #[test]
    fn test_user_message_with_context_basic() {
        let msg = Message::user_message("Hola".to_string(), test_metadata(Uuid::new_v4()), None);

        let user_id = Uuid::new_v4();
        let branch_id = Uuid::new_v4();
        let context = UserMessageWithContext::builder(user_id, msg.clone())
            .past_learning_items(PastLearningItems::default())
            .active_branch_id(branch_id)
            .user_gender(UserGender::NonBinary)
            .build();

        assert_eq!(context.message.id, msg.id);
        assert_eq!(context.past_mistakes.len(), 0);
        assert_eq!(context.past_explained.len(), 0);
        assert_eq!(context.past_translated.len(), 0);
        assert_eq!(context.past_exploratory.len(), 0);
        assert_eq!(context.active_branch_id, branch_id);
        assert_eq!(context.context_messages.len(), 0);
    }

    #[test]
    fn test_user_message_with_context_with_learning_items() {
        use crate::models::agent::{Explained, Mistake, MistakeCategory};

        let msg = Message::user_message("Hola".to_string(), test_metadata(Uuid::new_v4()), None);

        let mistake = Mistake::new(
            "hablar".to_string(),
            "habla".to_string(),
            MistakeCategory::SpellingError {
                context: "habla".to_string(),
            },
        );

        let explained = Explained::new("órale".to_string(), "Mexican slang".to_string());

        let user_id = Uuid::new_v4();
        let branch_id = Uuid::new_v4();
        let context = UserMessageWithContext::builder(user_id, msg.clone())
            .past_learning_items(PastLearningItems {
                mistakes: vec![mistake.clone()],
                explained: vec![explained.clone()],
                translated: vec![],
                exploratory: vec![],
            })
            .active_branch_id(branch_id)
            .user_gender(UserGender::NonBinary)
            .build();

        assert_eq!(context.past_mistakes.len(), 1);
        assert_eq!(context.past_mistakes[0].id, mistake.id);
        assert_eq!(context.past_explained.len(), 1);
        assert_eq!(context.past_explained[0].id, explained.id);
        assert_eq!(context.past_translated.len(), 0);
        assert_eq!(context.past_exploratory.len(), 0);
    }

    #[test]
    fn test_user_message_with_context_serialization() {
        use crate::models::agent::{Mistake, MistakeCategory};

        let msg = Message::user_message("Hola".to_string(), test_metadata(Uuid::new_v4()), None);

        let mistake = Mistake::new(
            "hablar".to_string(),
            "habla".to_string(),
            MistakeCategory::SpellingError {
                context: "habla".to_string(),
            },
        );

        let user_id = Uuid::new_v4();
        let branch_id = Uuid::new_v4();
        let context = UserMessageWithContext::builder(user_id, msg)
            .past_learning_items(PastLearningItems {
                mistakes: vec![mistake],
                explained: vec![],
                translated: vec![],
                exploratory: vec![],
            })
            .active_branch_id(branch_id)
            .user_gender(UserGender::NonBinary)
            .build();

        let json = serde_json::to_string(&context).unwrap();
        assert!(json.contains("\"message\""));
        assert!(json.contains("\"past_mistakes\""));
        assert!(json.contains("\"past_explained\""));
        assert!(json.contains("\"past_translated\""));
        assert!(json.contains("\"past_exploratory\""));
        assert!(json.contains("\"active_branch_id\""));
        assert!(json.contains("\"context_messages\""));
        assert!(json.contains("hablar"));

        let deserialized: UserMessageWithContext = serde_json::from_str(&json).unwrap();
        assert_eq!(deserialized.past_mistakes.len(), 1);
        assert_eq!(deserialized.past_translated.len(), 0);
        assert_eq!(deserialized.past_exploratory.len(), 0);
    }

    #[test]
    fn test_user_message_with_context_with_translated() {
        use crate::models::agent::Translated;

        let msg = Message::user_message("Hola".to_string(), test_metadata(Uuid::new_v4()), None);

        let translated = Translated::new("hello".to_string(), "hola".to_string(), None);

        let user_id = Uuid::new_v4();
        let branch_id = Uuid::new_v4();
        let context = UserMessageWithContext::builder(user_id, msg.clone())
            .past_learning_items(PastLearningItems {
                mistakes: vec![],
                explained: vec![],
                translated: vec![translated.clone()],
                exploratory: vec![],
            })
            .active_branch_id(branch_id)
            .user_gender(UserGender::NonBinary)
            .build();

        assert_eq!(context.past_translated.len(), 1);
        assert_eq!(context.past_translated[0].id, translated.id);
    }

    #[test]
    fn test_user_message_with_context_with_exploratory() {
        use crate::models::agent::Exploratory;

        let msg =
            Message::user_message("Try this".to_string(), test_metadata(Uuid::new_v4()), None);

        let exploratory =
            Exploratory::new("Use subjunctive".to_string(), "Try 'Si fuera'".to_string());

        let user_id = Uuid::new_v4();
        let branch_id = Uuid::new_v4();
        let context = UserMessageWithContext::builder(user_id, msg.clone())
            .past_learning_items(PastLearningItems {
                mistakes: vec![],
                explained: vec![],
                translated: vec![],
                exploratory: vec![exploratory.clone()],
            })
            .active_branch_id(branch_id)
            .user_gender(UserGender::NonBinary)
            .build();

        assert_eq!(context.past_exploratory.len(), 1);
        assert_eq!(context.past_exploratory[0].id, exploratory.id);
    }

    #[test]
    fn test_user_message_with_context_all_four_types() {
        use crate::models::agent::{Explained, Exploratory, Mistake, MistakeCategory, Translated};

        let msg = Message::user_message("Test".to_string(), test_metadata(Uuid::new_v4()), None);

        let mistake = Mistake::new(
            "hablar".to_string(),
            "habla".to_string(),
            MistakeCategory::SpellingError {
                context: "habla".to_string(),
            },
        );

        let explained = Explained::new("órale".to_string(), "Mexican slang".to_string());

        let translated = Translated::new("hello".to_string(), "hola".to_string(), None);

        let exploratory =
            Exploratory::new("Use subjunctive".to_string(), "Try 'Si fuera'".to_string());

        let user_id = Uuid::new_v4();
        let branch_id = Uuid::new_v4();
        let context = UserMessageWithContext::builder(user_id, msg.clone())
            .past_learning_items(PastLearningItems {
                mistakes: vec![mistake.clone()],
                explained: vec![explained.clone()],
                translated: vec![translated.clone()],
                exploratory: vec![exploratory.clone()],
            })
            .active_branch_id(branch_id)
            .user_gender(UserGender::NonBinary)
            .build();

        assert_eq!(context.past_mistakes.len(), 1);
        assert_eq!(context.past_explained.len(), 1);
        assert_eq!(context.past_translated.len(), 1);
        assert_eq!(context.past_exploratory.len(), 1);

        let json = serde_json::to_string(&context).unwrap();
        let deserialized: UserMessageWithContext = serde_json::from_str(&json).unwrap();
        assert_eq!(deserialized.past_mistakes.len(), 1);
        assert_eq!(deserialized.past_explained.len(), 1);
        assert_eq!(deserialized.past_translated.len(), 1);
        assert_eq!(deserialized.past_exploratory.len(), 1);
    }

    #[test]
    fn test_ai_action_request_serialization() {
        let context = ConversationContext {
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
            formality: Formality::Informal,
            teaching_mode: TeachingMode::Immersive,
            language_level: LanguageLevel::Cefr(CefrLevel::B1),
            context_messages: vec![],
        };
        let action = AIActionRequest::StartConversation {
            context: Box::new(context),
        };
        let json = serde_json::to_string(&action).unwrap();
        assert!(json.contains("StartConversation"));

        let action = AIActionRequest::ExplainMessage {
            message_content: "Hola, ¿cómo estás?".to_string(),
            dialect: Dialect::SpanishArgentinian,
            formality: Formality::Informal,
        };
        let json = serde_json::to_string(&action).unwrap();
        assert!(json.contains("ExplainMessage"));
    }
}
