use anyhow::Result;
use dialect_coach_shared::{Dialect, DialectDocument, DialectWithFeatures, Formality};
use rig::completion::Message as RigMessage;
use tokio::sync::Semaphore;

use super::super::util::get_message_text;
use super::ResponseContext;
use super::examples::{deduplicate_excluding, merge_search_results};
use crate::rag_config::RAGConfig;

/// Maximum keyword query attempts one retrieval runs at once, across both search groups.
const KEYWORD_QUERY_PERMITS: usize = 4;

type SearchResults = Vec<(DialectDocument, f32)>;

struct QueryVectors {
    content: Vec<f32>,
    context: Vec<f32>,
    keywords: Vec<Vec<f32>>,
}

/// One filter scope's searches and their per-source limits.
#[derive(Debug, PartialEq)]
struct SearchGroup<'a> {
    dialect: &'a Dialect,
    formality: Option<&'a Formality>,
    content: usize,
    context: usize,
    keyword: usize,
}

/// The primary (formality-filtered) search group.
fn primary_group<'a>(
    dialect: &'a Dialect,
    formality: &'a Formality,
    rag_config: &RAGConfig,
) -> SearchGroup<'a> {
    SearchGroup {
        dialect,
        formality: Some(formality),
        content: rag_config.content_with_formality_limit,
        context: rag_config.context_with_formality_limit,
        keyword: rag_config.keyword_with_formality_limit,
    }
}

/// The secondary (unfiltered) search group for the same dialect.
fn secondary_group<'a>(primary: &SearchGroup<'a>, rag_config: &RAGConfig) -> SearchGroup<'a> {
    SearchGroup {
        formality: None,
        content: rag_config.content_without_formality_limit,
        context: rag_config.context_without_formality_limit,
        keyword: rag_config.keyword_without_formality_limit,
        ..*primary
    }
}

impl ResponseContext {
    fn build_context_string(conversation_history: &[RigMessage]) -> String {
        conversation_history
            .iter()
            .take(3)
            .map(get_message_text)
            .collect::<Vec<_>>()
            .join(" ")
    }

    pub(super) async fn collect_examples(
        &self,
        user_message: &str,
        conversation_history: &[RigMessage],
        dialect: DialectWithFeatures,
        formality: Formality,
        rag_config: &RAGConfig,
    ) -> Result<(Vec<DialectDocument>, Vec<DialectDocument>)> {
        if !dialect.has_corpus {
            return Ok((Vec::new(), Vec::new()));
        }
        let vectors = self.embed_queries(user_message, conversation_history, dialect.dialect);
        let vectors = vectors.await?;
        let budget = Semaphore::new(KEYWORD_QUERY_PERMITS);
        let primary = primary_group(&dialect.dialect, &formality, rag_config);
        let secondary = secondary_group(&primary, rag_config);
        self.search_examples(&vectors, primary, secondary, &budget)
            .await
    }

    /// Embeds the message and context while keyword extraction runs, then embeds the keywords.
    async fn embed_queries(
        &self,
        user_message: &str,
        conversation_history: &[RigMessage],
        dialect: Dialect,
    ) -> Result<QueryVectors> {
        let context_text = Self::build_context_string(conversation_history);
        let (embedded, keywords) = tokio::join!(
            self.embed_message_and_context(user_message, &context_text),
            self.keyword_extractor.extract(user_message, dialect),
        );
        let (content, context) = embedded?;
        let keywords = self.embed_keywords(keywords.unwrap_or_default()).await?;
        Ok(QueryVectors {
            content,
            context,
            keywords,
        })
    }

    async fn embed_message_and_context(
        &self,
        user_message: &str,
        context_text: &str,
    ) -> Result<(Vec<f32>, Vec<f32>)> {
        let content = self.embeddings.embed_text(user_message).await?;
        let context = self.embeddings.embed_text(context_text).await?;
        Ok((content, context))
    }

    async fn embed_keywords(&self, keywords: Vec<String>) -> Result<Vec<Vec<f32>>> {
        if keywords.is_empty() {
            return Ok(Vec::new());
        }
        self.embeddings.embed_batch(keywords).await
    }

    /// Runs both groups together on one keyword budget, then merges primary before secondary.
    async fn search_examples(
        &self,
        vectors: &QueryVectors,
        primary: SearchGroup<'_>,
        secondary: SearchGroup<'_>,
        budget: &Semaphore,
    ) -> Result<(Vec<DialectDocument>, Vec<DialectDocument>)> {
        let (primary, secondary) = tokio::join!(
            self.search_group(vectors, primary, budget),
            self.search_group(vectors, secondary, budget),
        );
        let primary = merge_search_results(primary?);
        let secondary = deduplicate_excluding(secondary?, &primary);
        Ok((primary, secondary))
    }

    /// Runs one group's content, context, and keyword searches, returned in that order.
    async fn search_group(
        &self,
        vectors: &QueryVectors,
        group: SearchGroup<'_>,
        budget: &Semaphore,
    ) -> Result<Vec<SearchResults>> {
        let SearchGroup {
            dialect, formality, ..
        } = group;
        let db = &self.qdrant;
        let (content, context, keywords) = tokio::join!(
            db.search_by_content(&vectors.content, dialect, formality, group.content),
            db.search_by_context(&vectors.context, dialect, formality, group.context),
            db.search_by_keywords(&vectors.keywords, dialect, formality, group.keyword, budget),
        );
        Ok(vec![content?, context?, keywords?])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_search_groups_use_filtered_then_unfiltered_limits() {
        let rag = RAGConfig::new(5, 3, 6, 2, 4, 1);
        let dialect = Dialect::SpanishArgentinian;
        let primary = primary_group(&dialect, &Formality::Informal, &rag);
        let secondary = secondary_group(&primary, &rag);
        assert_eq!(primary.formality, Some(&Formality::Informal));
        assert_eq!(
            (primary.content, primary.context, primary.keyword),
            (5, 6, 4)
        );
        assert_eq!(secondary.formality, None);
        assert_eq!(
            (secondary.content, secondary.context, secondary.keyword),
            (3, 2, 1)
        );
        assert_eq!(secondary.dialect, &dialect);
    }
}
