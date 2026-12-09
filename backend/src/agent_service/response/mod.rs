use dialect_coach_shared::{
    DialectWithFeatures, Explained, Exploratory, Formality, Gender, LanguageLevel, LanguageOption,
    LearningGoal, Mistake, TeachingMode, Translated, UserGender,
};
use rig::completion::Message as RigMessage;
use std::sync::Arc;

use super::keyword_extraction::KeywordExtractor;
use super::provider::CompletionAgent;
use crate::embedding_service::TextEmbedder;
use crate::qdrant_service::QdrantService;
use crate::rag_config::RAGConfig;

// Module declarations
mod config;
mod examples;
mod generation;
mod parsing;
mod retrieval;
mod speaker;
mod system_content;
mod teaching;

pub(crate) use speaker::{formality_instruction, mimic_instruction, speaker_desc, voice_gender};
pub(crate) use teaching::language_level_instruction as activity_level_instruction;
pub(crate) use teaching::proficiency_instruction;

#[derive(Clone, Copy)]
pub enum PartnerActivity<'a> {
    Active {
        shared_context: &'a str,
        partner_brief: &'a str,
    },
    Closed,
}

impl<'a> PartnerActivity<'a> {
    pub fn is_active(self) -> bool {
        matches!(self, Self::Active { .. })
    }
    pub fn from_context(
        context: Option<&'a dialect_coach_shared::ActivityContext>,
    ) -> Option<Self> {
        let activity = context?;
        Some(if activity.snapshot.is_active() {
            Self::Active {
                shared_context: &activity.snapshot.definition.shared_context,
                partner_brief: &activity.snapshot.definition.partner_brief,
            }
        } else {
            Self::Closed
        })
    }
}

/// Parameters for generating a response
pub struct GenerateResponseParams<'a> {
    pub activity: Option<PartnerActivity<'a>>,
    pub user_message: &'a str,
    pub dialect: DialectWithFeatures,
    pub agent_gender: Gender,
    pub formality: Formality,
    pub teaching_mode: TeachingMode,
    pub conversation_history: &'a [RigMessage],
    pub learning_goals: &'a [LearningGoal],
    pub rag_config: &'a RAGConfig,
    pub past_mistakes: &'a [Mistake],
    pub past_explained: &'a [Explained],
    pub past_translated: &'a [Translated],
    pub past_exploratory: &'a [Exploratory],
    pub user_gender: UserGender,
    pub language_option: &'a Option<LanguageOption>,
    pub active_plan: Option<&'a dialect_coach_shared::LanguagePlan>,
    pub language_level: LanguageLevel,
}

pub struct ResponseContext {
    pub response_agent: Arc<dyn CompletionAgent>,
    pub learning_agent: Arc<dyn CompletionAgent>,
    pub pronunciation_agent: Arc<dyn CompletionAgent>,
    /// None when Qdrant is disabled: replies then use no corpus examples.
    pub qdrant: Option<Arc<QdrantService>>,
    pub embeddings: Arc<dyn TextEmbedder>,
    pub keyword_extractor: Arc<KeywordExtractor>,
}
