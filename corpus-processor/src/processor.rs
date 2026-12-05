use anyhow::{ensure, Context, Result};
use dialect_coach_shared::config::ResolvedChannel;
use dialect_coach_shared::{Dialect, DialectDocument};
use futures::stream::{self, StreamExt};
use std::fs;
use std::io::Write;
use std::num::NonZeroUsize;
use std::path::Path;
use tokio::sync::mpsc;

use crate::chunking::{chunk_text, ChunkConfig};
use crate::embeddings::EmbeddingService;
use crate::llm::{EnrichedData, LlmClient};
use crate::loaders::load_corpus;

pub type EnrichedCorpusTuple = (
    DialectDocument,
    Option<Vec<f32>>,
    Option<Vec<f32>>,
    EnrichedData,
);

#[derive(Clone, Copy)]
pub struct ProcessorConfig<'a> {
    pub input_path: &'a str,
    pub output_path: &'a str,
    pub dialect: Dialect,
    pub chunk_size: usize,
    pub overlap: usize,
    pub max_chunks: Option<usize>,
    pub dry_run: bool,
    pub concurrency: NonZeroUsize,
}

#[async_trait::async_trait]
trait Tagger: Send + Sync + 'static {
    async fn enrich(&self, content: &str, dialect: Dialect) -> Result<Option<EnrichedData>>;
}

#[async_trait::async_trait]
impl Tagger for LlmClient {
    async fn enrich(&self, content: &str, dialect: Dialect) -> Result<Option<EnrichedData>> {
        self.enrich_chunk(content, dialect).await
    }
}

#[derive(Default)]
struct Counts {
    accepted: usize,
    filtered: usize,
    failed: usize,
}

impl Counts {
    fn summary(&self, dry_run: bool) -> String {
        let label = if dry_run { "accepted" } else { "written" };
        format!(
            "{} {}, {} filtered, {} failed",
            self.accepted, label, self.filtered, self.failed
        )
    }

    fn observe(
        &mut self,
        index: usize,
        result: Result<Option<EnrichedData>>,
    ) -> Option<EnrichedData> {
        match result {
            Ok(Some(data)) => Some(data),
            Ok(None) => {
                self.filtered += 1;
                None
            }
            Err(error) => {
                self.fail(index, error.context("Tagging"));
                None
            }
        }
    }

    fn fail(&mut self, index: usize, error: anyhow::Error) {
        self.failed += 1;
        eprintln!("[Chunk {}] {error:#}", index + 1);
    }
}

/// Process a corpus using the configured client and the normal JSONL destination.
pub async fn process_corpus(config: ProcessorConfig<'_>, channel: &ResolvedChannel) -> Result<()> {
    let output =
        Path::new(config.output_path).join(format!("{}_enriched.jsonl", config.dialect.id()));
    process_with(
        config,
        || {
            let client = LlmClient::new(channel, |name| std::env::var(name).ok())?;
            let timeout = channel.request_timeout.map_or_else(
                || "HTTP client default".to_owned(),
                |value| format!("{value:?}"),
            );
            println!(
                "Corpus tagger: {} ({:?}), model {}, endpoint {}, concurrency {}, timeout {}",
                channel.provider,
                channel.driver,
                channel.model,
                channel.base_url,
                config.concurrency,
                timeout,
            );
            Ok(client)
        },
        || {
            let service = EmbeddingService::new()?;
            Ok(move |text: String| service.embed_batch(vec![text]))
        },
        || {
            fs::create_dir_all(config.output_path).with_context(|| {
                format!("Failed to create output directory {}", config.output_path)
            })?;
            let file = fs::File::create(&output)
                .with_context(|| format!("Failed to create {}", output.display()))?;
            println!("Writing to {}", output.display());
            Ok(file)
        },
    )
    .await
}

async fn process_with<T, E, W>(
    config: ProcessorConfig<'_>,
    make_tagger: impl FnOnce() -> Result<T>,
    make_embedder: impl FnOnce() -> Result<E>,
    make_writer: impl FnOnce() -> Result<W>,
) -> Result<()>
where
    T: Tagger,
    E: Fn(String) -> Result<Vec<Vec<f32>>>,
    W: Write,
{
    let chunk_config = ChunkConfig {
        max_chunk_size: config.chunk_size,
        overlap: config.overlap,
    };
    chunk_config.validate()?;
    let documents = load_corpus(config.input_path, config.dialect)?;
    let mut documents = chunk_documents(documents, &chunk_config)?;
    if let Some(maximum) = config.max_chunks {
        documents.truncate(maximum);
    }
    let total = documents.len();
    if total == 0 {
        println!("No chunks to process");
        return Ok(());
    }

    let tagger = make_tagger()?;
    let mut counts = Counts::default();
    let concurrency = config.concurrency.get();
    let dialect = config.dialect;
    println!("Processing {total} chunks (concurrency: {concurrency})");

    if config.dry_run {
        let mut tagged = stream::iter(documents.into_iter().enumerate())
            .map(|(index, doc)| {
                let tagger = &tagger;
                async move { (index, tagger.enrich(&doc.content, dialect).await) }
            })
            .buffer_unordered(concurrency);
        while let Some((index, result)) = tagged.next().await {
            if let Some(data) = counts.observe(index, result) {
                counts.accepted += 1;
                println!("[Chunk {}] {data:?}", index + 1);
            }
        }
    } else {
        let embed = make_embedder()?;
        let mut writer = make_writer()?;
        let channel_capacity = concurrency.saturating_mul(2).min(total);
        let (sender, mut receiver) = mpsc::channel(channel_capacity);
        let producer = tokio::spawn(async move {
            let mut tagged = stream::iter(documents.into_iter().enumerate())
                .map(|(index, doc)| {
                    let tagger = &tagger;
                    async move {
                        let result = tagger.enrich(&doc.content, dialect).await;
                        (index, doc, result)
                    }
                })
                .buffer_unordered(concurrency);
            while let Some(chunk) = tagged.next().await {
                sender.send(chunk).await.map_err(|_| {
                    anyhow::anyhow!("Processing consumer closed before receiving tagged chunks")
                })?;
            }
            Ok::<(), anyhow::Error>(())
        });

        let write_result = async {
            while let Some((index, doc, result)) = receiver.recv().await {
                let Some(enriched) = counts.observe(index, result) else {
                    continue;
                };
                let record = match embed_record(doc, enriched, &embed) {
                    Ok(record) => record,
                    Err(error) => {
                        counts.fail(index, error);
                        continue;
                    }
                };
                if let Err(error) = write_record(&mut writer, &record) {
                    counts.failed += 1;
                    return Err(error.context(format!("Failed to save chunk {}", index + 1)));
                }
                counts.accepted += 1;
                if counts.accepted == 1 || counts.accepted.is_multiple_of(10) {
                    println!("[{}/{total}] Written", counts.accepted);
                }
            }
            Ok::<(), anyhow::Error>(())
        }
        .await;

        if let Err(error) = write_result {
            producer.abort();
            let _ = producer.await; // Observe termination before reporting the writer failure.
            let summary = counts.summary(false);
            let remaining = total - counts.accepted - counts.filtered - counts.failed;
            return Err(error.context(format!(
                "Processing incomplete ({summary}, {remaining} unfinished)"
            )));
        }

        let summary = counts.summary(false);
        producer
            .await
            .context("Tagging producer task failed")
            .and_then(|result| result)
            .with_context(|| {
                let remaining = total - counts.accepted - counts.filtered - counts.failed;
                format!("Processing incomplete ({summary}, {remaining} unfinished)")
            })?;
    }

    let summary = counts.summary(config.dry_run);
    ensure!(counts.failed == 0, "Processing incomplete ({summary})");
    println!("Processing totals: {summary}");
    Ok(())
}

fn write_record(writer: &mut impl Write, record: &EnrichedCorpusRecord) -> Result<()> {
    let mut line = serde_json::to_vec(record).context("Failed to serialize enriched record")?;
    line.push(b'\n');
    writer
        .write_all(&line)
        .context("Failed to write enriched record")?;
    writer.flush().context("Failed to flush enriched record")?;
    Ok(())
}

fn embed_record(
    mut doc: DialectDocument,
    enriched: EnrichedData,
    embed: &impl Fn(String) -> Result<Vec<Vec<f32>>>,
) -> Result<EnrichedCorpusRecord> {
    let context = enriched.context_triggers.join("\n");
    let keywords = enriched.keywords.join(" ");
    doc.embedding = embed_one(embed, doc.content.clone()).context("Content embedding")?;
    let context_emb = (!context.trim().is_empty())
        .then(|| embed_one(embed, context))
        .transpose()
        .context("Context embedding")?;
    let keyword_emb = (!keywords.trim().is_empty())
        .then(|| embed_one(embed, keywords))
        .transpose()
        .context("Keyword embedding")?;
    Ok(EnrichedCorpusRecord {
        doc,
        context_emb,
        keyword_emb,
        enriched,
    })
}

fn embed_one(embed: &impl Fn(String) -> Result<Vec<Vec<f32>>>, text: String) -> Result<Vec<f32>> {
    let vectors = embed(text)?;
    let vector = vectors
        .into_iter()
        .next()
        .context("Embedding service returned no vector")?;
    ensure!(
        !vector.is_empty(),
        "Embedding service returned an empty vector"
    );
    Ok(vector)
}

/// Record format for enriched corpus data.
#[derive(serde::Serialize, serde::Deserialize)]
pub struct EnrichedCorpusRecord {
    pub doc: DialectDocument,
    pub context_emb: Option<Vec<f32>>,
    pub keyword_emb: Option<Vec<f32>>,
    pub enriched: EnrichedData,
}

/// Chunk documents into smaller pieces
pub fn chunk_documents(
    documents: Vec<DialectDocument>,
    config: &ChunkConfig,
) -> Result<Vec<DialectDocument>> {
    config.validate()?;
    let mut chunked = Vec::new();

    for doc in documents {
        let chunks = chunk_text(&doc.content, config)?;

        for chunk_content in chunks {
            let chunk_doc = DialectDocument::new(chunk_content, doc.dialect, doc.formality);
            chunked.push(chunk_doc);
        }
    }

    Ok(chunked)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    fn data(context: &str, keyword: &str) -> EnrichedData {
        EnrichedData {
            formality: None,
            intent: None,
            emotion: None,
            topics: vec![],
            context_triggers: vec![context.into()],
            keywords: vec![keyword.into()],
            is_safe: true,
            is_target_dialect: true,
        }
    }

    #[derive(Clone, Default)]
    struct TestTagger(Arc<AtomicUsize>);

    #[async_trait::async_trait]
    impl Tagger for TestTagger {
        async fn enrich(&self, content: &str, _: Dialect) -> Result<Option<EnrichedData>> {
            self.0.fetch_add(1, Ordering::Relaxed);
            match content {
                "Tag failure" => anyhow::bail!("Malformed model reply"),
                "Tag panic" => panic!("injected task failure"),
                "Filtered" => Ok(None),
                "Context failure" => Ok(Some(data("Embedding failure", "keyword"))),
                "Keyword failure" => Ok(Some(data("context", "Embedding failure"))),
                _ => Ok(Some(data("context", "keyword"))),
            }
        }
    }

    fn config<'a>(input_path: &'a str, output_path: &'a str) -> ProcessorConfig<'a> {
        ProcessorConfig {
            input_path,
            output_path,
            dialect: Dialect::ArabicEgyptian,
            chunk_size: 512,
            overlap: 50,
            max_chunks: None,
            dry_run: false,
            concurrency: NonZeroUsize::MIN,
        }
    }

    type TestEmbedder = fn(String) -> Result<Vec<Vec<f32>>>;

    fn good_embed(_: String) -> Result<Vec<Vec<f32>>> {
        Ok(vec![vec![0.25]])
    }

    #[tokio::test]
    async fn exports_every_shared_dialect_under_its_canonical_id() {
        use dialect_coach_shared::Language;

        let directory = tempfile::tempdir().unwrap();
        let input = directory.path().join("example.txt");
        let output = directory.path().join("output.jsonl");

        for language in Language::all() {
            for dialect in Dialect::all_dialects_for_language(language) {
                let (sentences, separator) = match (language, dialect) {
                    (_, Dialect::PersianTajik) => (["Хуб шуд.", "Кай меравем?"], " "),
                    (_, Dialect::MandarinTaiwanese) => (["我們到了。", "你在哪裡？"], ""),
                    (Language::Arabic, _) => (["وصلنا.", "وين أنت؟"], " "),
                    (Language::Persian, _) => (["رسیدیم.", "کجایی؟"], " "),
                    (Language::Mandarin, _) => (["我们到了。", "你在哪里？"], ""),
                    (Language::Japanese, _) => (["着きました。", "どこですか？"], ""),
                    _ => (["We arrived.", "Where are you?"], " "),
                };
                fs::write(&input, sentences.join(separator)).unwrap();

                let config = ProcessorConfig {
                    dialect,
                    chunk_size: sentences
                        .iter()
                        .map(|text| text.chars().count())
                        .max()
                        .unwrap(),
                    overlap: 0,
                    ..config(input.to_str().unwrap(), output.to_str().unwrap())
                };
                process_with(
                    config,
                    || Ok(TestTagger::default()),
                    || Ok(good_embed),
                    || fs::File::create(&output).map_err(Into::into),
                )
                .await
                .unwrap();

                let jsonl = fs::read_to_string(&output).unwrap();
                let records: Vec<serde_json::Value> = jsonl
                    .lines()
                    .map(|line| serde_json::from_str(line).unwrap())
                    .collect();
                assert_eq!(records.len(), sentences.len(), "{}", dialect.id());
                for (record, sentence) in records.iter().zip(sentences) {
                    assert_eq!(record["doc"]["dialect"], dialect.id());
                    assert_eq!(record["doc"]["content"], sentence);
                }
            }
        }
    }

    #[tokio::test]
    async fn invalid_or_empty_work_never_initializes_services_or_output() {
        let dir = tempfile::tempdir().unwrap();
        let input = dir.path().join("input.txt");
        let output = dir.path().join("output");
        let mut config = config(input.to_str().unwrap(), output.to_str().unwrap());
        let run = |config| {
            process_with(
                config,
                || -> Result<TestTagger> { panic!("unexpected tagger initialization") },
                || -> Result<TestEmbedder> { panic!("unexpected embedder initialization") },
                || -> Result<fs::File> { panic!("unexpected output creation") },
            )
        };

        assert!(run(config)
            .await
            .unwrap_err()
            .to_string()
            .contains("inspect input"));
        fs::write(&input, "").unwrap();
        config.chunk_size = 0;
        assert!(run(config)
            .await
            .unwrap_err()
            .to_string()
            .contains("Chunk size"));
        config.chunk_size = config.overlap;
        assert!(run(config)
            .await
            .unwrap_err()
            .to_string()
            .contains("Overlap"));
        config.chunk_size = config.overlap + 1;
        run(config).await.unwrap();
        fs::write(&input, "Text").unwrap();
        config.max_chunks = Some(0);
        run(config).await.unwrap();
        assert!(!output.exists());
    }

    #[tokio::test]
    async fn failed_tagger_initialization_never_initializes_embedder_or_output() {
        let dir = tempfile::tempdir().unwrap();
        let input = dir.path().join("input.txt");
        let output = dir.path().join("output");
        fs::write(&input, "Text").unwrap();

        let error = process_with(
            config(input.to_str().unwrap(), output.to_str().unwrap()),
            || -> Result<TestTagger> { anyhow::bail!("Invalid selected tagger configuration") },
            || -> Result<TestEmbedder> { panic!("unexpected embedder initialization") },
            || -> Result<fs::File> { panic!("unexpected output creation") },
        )
        .await
        .unwrap_err();

        assert!(error
            .to_string()
            .contains("Invalid selected tagger configuration"));
        assert!(!output.exists());
    }

    #[tokio::test]
    async fn dry_run_calls_tagger_without_embedder_or_output_and_reports_failure() {
        let dir = tempfile::tempdir().unwrap();
        let input = dir.path().join("input.txt");
        let output = dir.path().join("output");
        fs::write(&input, "Accepted\nTag failure\nFiltered").unwrap();
        let mut config = config(input.to_str().unwrap(), output.to_str().unwrap());
        config.dry_run = true;
        let tagger = TestTagger::default();
        let error = process_with(
            config,
            || Ok(tagger.clone()),
            || -> Result<TestEmbedder> { panic!("unexpected embedder initialization") },
            || -> Result<fs::File> { panic!("unexpected output creation") },
        )
        .await
        .unwrap_err();

        assert!(error
            .to_string()
            .contains("1 accepted, 1 filtered, 1 failed"));
        assert_eq!(tagger.0.load(Ordering::Relaxed), 3);
        assert!(!output.exists());
    }

    #[tokio::test]
    async fn embedding_and_tagging_failures_keep_completed_jsonl_records() {
        let dir = tempfile::tempdir().unwrap();
        let input = dir.path().join("input.txt");
        let output = dir.path().join("output.jsonl");
        fs::write(
            &input,
            "First\nTag failure\nFiltered\nContent failure\nContext failure\nKeyword failure\nEmpty embedding\n繁體中文沒有轉寫。Тоҷикӣ"
        )
        .unwrap();

        let error = process_with(
            config(input.to_str().unwrap(), output.to_str().unwrap()),
            || Ok(TestTagger::default()),
            || {
                Ok(|text: String| match text.as_str() {
                    "Content failure" | "Embedding failure" => anyhow::bail!("Embed failed"),
                    "Empty embedding" => Ok(vec![]),
                    _ => good_embed(text),
                })
            },
            || Ok(fs::File::create(&output)?),
        )
        .await
        .unwrap_err();

        assert!(error
            .to_string()
            .contains("2 written, 1 filtered, 5 failed"));
        let records: Vec<EnrichedCorpusRecord> = fs::read_to_string(&output)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        assert_eq!(records.len(), 2);
        assert_eq!(records[0].doc.content, "First");
        assert_eq!(records[1].doc.content, "繁體中文沒有轉寫。Тоҷикӣ");
        for record in records {
            assert_eq!(record.doc.embedding, vec![0.25]);
            assert_eq!(record.context_emb, Some(vec![0.25]));
            assert_eq!(record.keyword_emb, Some(vec![0.25]));
        }
    }

    #[tokio::test]
    async fn all_filtered_succeeds_and_all_failed_does_not() {
        let dir = tempfile::tempdir().unwrap();
        let input = dir.path().join("input.txt");
        let output = dir.path().join("output.jsonl");

        let run = || {
            process_with(
                config(input.to_str().unwrap(), output.to_str().unwrap()),
                || Ok(TestTagger::default()),
                || Ok(|_: String| -> Result<Vec<Vec<f32>>> { panic!("unexpected embedding") }),
                || Ok(fs::File::create(&output)?),
            )
        };
        fs::write(&input, "Filtered").unwrap();
        run().await.unwrap();
        assert_eq!(fs::metadata(&output).unwrap().len(), 0);

        fs::write(&input, "Tag failure").unwrap();
        let error = run().await.unwrap_err();
        assert!(error
            .to_string()
            .contains("0 written, 0 filtered, 1 failed"));
        assert_eq!(fs::metadata(&output).unwrap().len(), 0);
    }

    #[tokio::test]
    async fn producer_task_failure_is_reported_after_preserving_prior_records() {
        let dir = tempfile::tempdir().unwrap();
        let input = dir.path().join("input.txt");
        let output = dir.path().join("output.jsonl");
        fs::write(&input, "First\nTag panic").unwrap();

        let error = process_with(
            config(input.to_str().unwrap(), output.to_str().unwrap()),
            || Ok(TestTagger::default()),
            || Ok(good_embed),
            || Ok(fs::File::create(&output)?),
        )
        .await
        .unwrap_err();

        assert!(error
            .to_string()
            .contains("1 written, 0 filtered, 0 failed, 1 unfinished"));
        assert!(format!("{error:#}").contains("Tagging producer task failed"));
        let record: EnrichedCorpusRecord =
            serde_json::from_str(&fs::read_to_string(&output).unwrap()).unwrap();
        assert_eq!(record.doc.content, "First");
    }

    struct FallibleWriter {
        file: fs::File,
        fail_flush: bool,
        flushed: usize,
    }

    impl Write for FallibleWriter {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            if self.flushed == 1 && !self.fail_flush {
                return Err(io::Error::other("injected write failure"));
            }
            self.file.write(bytes)
        }

        fn flush(&mut self) -> io::Result<()> {
            if self.flushed == 1 && self.fail_flush {
                return Err(io::Error::other("injected flush failure"));
            }
            self.flushed += 1;
            self.file.flush()
        }
    }

    #[derive(Default)]
    struct WaitingTagger {
        pending: Arc<()>,
    }

    #[async_trait::async_trait]
    impl Tagger for WaitingTagger {
        async fn enrich(&self, text: &str, _: Dialect) -> Result<Option<EnrichedData>> {
            if text == "Unfinished" {
                let _pending = Arc::clone(&self.pending);
                std::future::pending::<()>().await;
            }
            Ok(Some(data("", "")))
        }
    }

    #[tokio::test]
    async fn writer_errors_stop_and_join_producer_after_preserving_prior_records() {
        let dir = tempfile::tempdir().unwrap();
        let input = dir.path().join("input.txt");
        let output = dir.path().join("output.jsonl");
        fs::write(&input, "First\nSecond\nUnfinished").unwrap();
        for fail_flush in [false, true] {
            let pending = Arc::new(());
            let error = tokio::time::timeout(
                std::time::Duration::from_secs(2),
                process_with(
                    config(input.to_str().unwrap(), output.to_str().unwrap()),
                    || {
                        Ok(WaitingTagger {
                            pending: Arc::clone(&pending),
                        })
                    },
                    || Ok(good_embed),
                    || {
                        Ok(FallibleWriter {
                            file: fs::File::create(&output)?,
                            fail_flush,
                            flushed: 0,
                        })
                    },
                ),
            )
            .await
            .expect("producer was left waiting")
            .unwrap_err();

            assert!(error
                .to_string()
                .contains("1 written, 0 filtered, 1 failed, 1 unfinished"));
            let operation = if fail_flush { "flush" } else { "write" };
            assert!(format!("{error:#}").contains(&format!("injected {operation} failure")));
            assert_eq!(Arc::strong_count(&pending), 1);
            let content = fs::read_to_string(&output).unwrap();
            let first: EnrichedCorpusRecord =
                serde_json::from_str(content.lines().next().unwrap()).unwrap();
            assert_eq!(first.doc.content, "First");
            assert!(first.context_emb.is_none());
            assert!(first.keyword_emb.is_none());
        }
    }
}
