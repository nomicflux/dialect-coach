use std::io::BufRead;

use anyhow::{Context, Result};

use crate::processor::{EnrichedCorpusRecord, EnrichedCorpusTuple};
use crate::qdrant::QdrantService;

const BATCH_SIZE: usize = 100;

#[async_trait::async_trait]
pub(crate) trait UploadSink: Sync {
    async fn init_collection(&self, vector_size: u64) -> Result<()>;
    async fn upload_batch(&self, batch: &[EnrichedCorpusTuple]) -> Result<()>;
}

#[async_trait::async_trait]
impl UploadSink for QdrantService {
    async fn init_collection(&self, vector_size: u64) -> Result<()> {
        self.init_collection(vector_size).await
    }

    async fn upload_batch(&self, batch: &[EnrichedCorpusTuple]) -> Result<()> {
        self.upload_batch(batch).await
    }
}

pub(crate) async fn upload_records(
    reader: impl BufRead,
    source: &str,
    sink: &impl UploadSink,
) -> Result<usize> {
    let mut batch = Vec::with_capacity(BATCH_SIZE);
    let mut uploaded = 0;
    let result = async {
        for (index, line) in reader.lines().enumerate() {
            let number = index + 1;
            let line = line.with_context(|| format!("Failed to read line {number}"))?;
            if line.trim().is_empty() {
                continue;
            }
            let record: EnrichedCorpusRecord = serde_json::from_str(&line)
                .with_context(|| format!("Failed to parse line {number}"))?;
            if uploaded == 0 && batch.is_empty() {
                sink.init_collection(record.doc.embedding.len() as u64)
                    .await
                    .context("Failed to initialize collection")?;
            }
            batch.push((
                record.doc,
                record.context_emb,
                record.keyword_emb,
                record.enriched,
            ));
            if batch.len() == BATCH_SIZE {
                upload_batch(sink, &batch, &mut uploaded).await?;
                batch.clear();
                println!("Uploaded {uploaded} records");
            }
        }
        if !batch.is_empty() {
            upload_batch(sink, &batch, &mut uploaded).await?;
        }
        Ok::<(), anyhow::Error>(())
    }
    .await;

    result.with_context(|| {
        format!(
            "Upload incomplete for {source} ({uploaded} uploaded, {} unconfirmed in current batch)",
            batch.len()
        )
    })?;
    Ok(uploaded)
}

async fn upload_batch(
    sink: &impl UploadSink,
    batch: &[EnrichedCorpusTuple],
    uploaded: &mut usize,
) -> Result<()> {
    sink.upload_batch(batch)
        .await
        .with_context(|| format!("Failed to upload batch of {} records", batch.len()))?;
    *uploaded += batch.len();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::llm::EnrichedData;
    use dialect_coach_shared::{Dialect, DialectDocument};
    use std::io::Cursor;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[derive(Default)]
    struct TestSink {
        calls: AtomicUsize,
        uploaded: AtomicUsize,
        fail_call: Option<usize>,
    }

    #[async_trait::async_trait]
    impl UploadSink for TestSink {
        async fn init_collection(&self, vector_size: u64) -> Result<()> {
            assert_eq!(vector_size, 1);
            Ok(())
        }

        async fn upload_batch(&self, batch: &[EnrichedCorpusTuple]) -> Result<()> {
            let call = self.calls.fetch_add(1, Ordering::Relaxed) + 1;
            if self.fail_call == Some(call) {
                anyhow::bail!("injected upload failure");
            }
            self.uploaded.fetch_add(batch.len(), Ordering::Relaxed);
            Ok(())
        }
    }

    fn record() -> String {
        let mut doc = DialectDocument::new("Text".into(), Dialect::ArabicEgyptian, None);
        doc.embedding = vec![0.25];
        let record = EnrichedCorpusRecord {
            doc,
            context_emb: None,
            keyword_emb: None,
            enriched: EnrichedData {
                formality: None,
                intent: None,
                emotion: None,
                topics: vec![],
                context_triggers: vec![],
                keywords: vec![],
                is_safe: true,
                is_target_dialect: true,
            },
        };
        format!("{}\n", serde_json::to_string(&record).unwrap())
    }

    #[tokio::test]
    async fn parse_and_read_errors_report_completed_batches() {
        for (bad_line, expected) in [
            (b"{\n".as_slice(), "Failed to parse line 102"),
            (b"\xff\n".as_slice(), "Failed to read line 102"),
        ] {
            let sink = TestSink::default();
            let mut input = record().repeat(BATCH_SIZE + 1).into_bytes();
            input.extend_from_slice(bad_line);
            let error = upload_records(Cursor::new(input), "input.jsonl", &sink)
                .await
                .unwrap_err();
            let error = format!("{error:#}");
            assert!(error.contains("input.jsonl (100 uploaded, 1 unconfirmed"));
            assert!(error.contains(expected));
            assert_eq!(sink.uploaded.load(Ordering::Relaxed), BATCH_SIZE);
        }
    }

    #[tokio::test]
    async fn batch_failure_reports_only_acknowledged_records() {
        let sink = TestSink {
            fail_call: Some(2),
            ..Default::default()
        };
        let input = record().repeat(BATCH_SIZE + 2);
        let error = upload_records(Cursor::new(input), "input.jsonl", &sink)
            .await
            .unwrap_err();

        let error = format!("{error:#}");
        assert!(error.contains("100 uploaded, 2 unconfirmed"));
        assert!(error.contains("injected upload failure"));
        assert_eq!(sink.uploaded.load(Ordering::Relaxed), BATCH_SIZE);
    }
}
