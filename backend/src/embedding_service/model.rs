use anyhow::{Context, Result};
use bzip2::read::BzDecoder;
use fastembed::{TextEmbedding, TokenizerFiles, UserDefinedEmbeddingModel};
use std::fs::{self, File};
use std::io;
use std::path::Path;

pub(crate) fn load(vendor_dir: &Path) -> Result<TextEmbedding> {
    let onnx_bytes = load_model_onnx(vendor_dir).context("Failed to load model.onnx")?;
    let tokenizer_files =
        load_tokenizer_files(vendor_dir).context("Failed to load tokenizer files")?;
    let model = UserDefinedEmbeddingModel::new(onnx_bytes, tokenizer_files);
    TextEmbedding::try_new_from_user_defined(model, Default::default())
        .context("Failed to initialize embedding model")
}

fn load_model_onnx(vendor_dir: &Path) -> Result<Vec<u8>> {
    let path = vendor_dir.join("model.onnx.bz2");
    let file =
        File::open(&path).with_context(|| format!("Model file not found at {}", path.display()))?;
    let mut decoder = BzDecoder::new(file);
    let mut onnx_bytes = Vec::new();
    io::copy(&mut decoder, &mut onnx_bytes).context("Failed to decompress model")?;
    Ok(onnx_bytes)
}

fn load_tokenizer_files(vendor_dir: &Path) -> Result<TokenizerFiles> {
    Ok(TokenizerFiles {
        tokenizer_file: fs::read(vendor_dir.join("tokenizer.json"))?,
        config_file: fs::read(vendor_dir.join("config.json"))?,
        special_tokens_map_file: fs::read(vendor_dir.join("special_tokens_map.json"))?,
        tokenizer_config_file: fs::read(vendor_dir.join("tokenizer_config.json"))?,
    })
}
