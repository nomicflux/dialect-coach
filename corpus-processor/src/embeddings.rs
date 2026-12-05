use anyhow::{Context, Result};
use fastembed::TextEmbedding;
use std::path::Path;

#[path = "../../backend/src/embedding_service/model.rs"]
mod model;

/// Wrapper for Fastembed embedding model
pub struct EmbeddingService {
    model: TextEmbedding,
}

impl EmbeddingService {
    /// Initialize the embedding service with a multilingual model
    pub fn new() -> Result<Self> {
        println!("Loading bundled multilingual embedding model...");
        let vendor_dir = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../backend/vendor"));
        let model = model::load(vendor_dir)?;

        println!("Embedding model loaded successfully");

        Ok(Self { model })
    }

    /// Generate embeddings for a batch of texts
    pub fn embed_batch(&self, texts: Vec<String>) -> Result<Vec<Vec<f32>>> {
        let embeddings = self
            .model
            .embed(texts, None)
            .context("Failed to generate embeddings")?;

        Ok(embeddings)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_embed_batch() {
        let service = EmbeddingService::new().unwrap();
        let texts = vec!["First text".to_string(), "Second text".to_string()];
        let embeddings = service.embed_batch(texts).unwrap();

        assert_eq!(embeddings.len(), 2);
        for embedding in embeddings {
            assert_eq!(embedding.len(), 768);
            assert!(embedding.iter().all(|value| value.is_finite()));
            assert!(embedding.iter().any(|&value| value != 0.0));
        }
    }
}
