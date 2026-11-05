use anyhow::{anyhow, Result};
use fastembed::{EmbeddingModel, TextEmbedding, TextInitOptions};

pub struct Embedder {
    model: TextEmbedding,
}

impl Embedder {
    pub fn new() -> Result<Self> {
        let options = TextInitOptions::new(EmbeddingModel::ParaphraseMLMiniLML12V2Q)
            .with_show_download_progress(false);

        let model = TextEmbedding::try_new(options)
            .map_err(|e| anyhow!("Model initialization failed: {e}"))?;

        Ok(Self { model })
    }

    pub fn embed_record(&mut self, text: &str) -> Result<Vec<f32>> {
        let embeddings = self
            .model
            .embed(vec![text], None)
            .map_err(|e| anyhow!("Inference error: {e}"))?;

        embeddings
            .into_iter()
            .next()
            .ok_or_else(|| anyhow!("Empty embedding vector produced"))
    }
}