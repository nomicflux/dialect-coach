use anyhow::{Context, Result};
use fastembed::TextEmbedding;
use std::path::Path;
use std::sync::Arc;

mod model;

#[async_trait::async_trait]
pub trait TextEmbedder: Send + Sync {
    async fn embed_batch(&self, texts: Vec<String>) -> Result<Vec<Vec<f32>>>;

    async fn embed_text(&self, text: &str) -> Result<Vec<f32>> {
        self.embed_batch(vec![text.to_owned()])
            .await?
            .into_iter()
            .next()
            .context("No embedding generated")
    }
}

/// Embedding service using Fastembed
pub struct EmbeddingService {
    model: Arc<TextEmbedding>,
}

impl EmbeddingService {
    /// Initialize embedding service with local bundled model
    pub fn new() -> Result<Self> {
        tracing::info!("Loading embedding model from bundled files...");

        let model = model::load(Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/vendor")))?;

        tracing::info!("Embedding model loaded successfully");

        Ok(Self {
            model: Arc::new(model),
        })
    }

    /// Generate embedding for a single text
    pub async fn embed_text(&self, text: &str) -> Result<Vec<f32>> {
        TextEmbedder::embed_text(self, text).await
    }

    /// Generate embeddings for multiple texts
    pub async fn embed_batch(&self, texts: Vec<String>) -> Result<Vec<Vec<f32>>> {
        let model = Arc::clone(&self.model);
        tokio::task::spawn_blocking(move || {
            model
                .embed(texts, None)
                .context("Failed to generate batch embeddings")
        })
        .await
        .context("Embedding task failed")?
    }

    /// Get the dimensionality of embeddings
    pub fn dimension(&self) -> usize {
        768 // MultilingualE5Base produces 768-dimensional embeddings
    }
}

#[async_trait::async_trait]
impl TextEmbedder for EmbeddingService {
    async fn embed_batch(&self, texts: Vec<String>) -> Result<Vec<Vec<f32>>> {
        Self::embed_batch(self, texts).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_embedding_dimension() {
        let service = EmbeddingService::new().unwrap();
        assert_eq!(service.dimension(), 768);
    }

    #[tokio::test]
    async fn test_embed_text() {
        let service = EmbeddingService::new().unwrap();
        let embedding = service.embed_text("Hola, ¿cómo estás?").await.unwrap();

        assert_eq!(embedding.len(), 768);
        // Check that embedding is not all zeros
        assert!(embedding.iter().any(|&x| x != 0.0));
    }

    #[tokio::test]
    async fn test_embed_batch() {
        let service = EmbeddingService::new().unwrap();
        let texts = vec![
            "Hola".to_string(),
            "Buenos días".to_string(),
            "¿Qué tal?".to_string(),
        ];

        let embeddings = service.embed_batch(texts).await.unwrap();

        assert_eq!(embeddings.len(), 3);
        for embedding in embeddings {
            assert_eq!(embedding.len(), 768);
            assert!(embedding.iter().any(|&x| x != 0.0));
        }
    }
}
