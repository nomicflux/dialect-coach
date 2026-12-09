use anyhow::{ensure, Context, Result};

use qdrant_client::qdrant::points_selector::PointsSelectorOneOf;

use crate::llm::EnrichedData;
use crate::processor::EnrichedCorpusTuple;
use dialect_coach_shared::DialectDocument;
use qdrant_client::qdrant::points_update_operation::{Operation, SetPayload};
use qdrant_client::qdrant::{
    Condition, CreateCollectionBuilder, CreateFieldIndexCollectionBuilder, DeletePointsBuilder,
    Distance, FieldType, Filter, PointId, PointStruct, PointsIdsList, PointsOperationResponse,
    PointsSelector, PointsUpdateOperation, RetrievedPoint, ScrollPointsBuilder,
    UpdateBatchPointsBuilder, UpdateStatus, UpsertPointsBuilder, VectorParams, VectorParamsBuilder,
    VectorParamsMap, VectorsConfig,
};
use qdrant_client::{Payload, Qdrant};
use std::collections::HashMap;
use uuid::Uuid;

const COLLECTION_NAME: &str = "dialect_documents_v2";

/// Qdrant client wrapper for uploading dialect documents
pub struct QdrantService {
    client: Qdrant,
}

impl QdrantService {
    /// Connect to Qdrant instance
    pub async fn new(url: &str) -> Result<Self> {
        let mut builder = Qdrant::from_url(url);

        // Check for API key in environment
        if let Ok(api_key) = std::env::var("QDRANT_API_KEY") {
            builder = builder.api_key(api_key);
        }

        let client = builder.build().context("Failed to connect to Qdrant")?;

        Ok(Self { client })
    }

    /// Connect to Qdrant instance with explicit API key
    pub async fn new_with_api_key(url: &str, api_key: &str) -> Result<Self> {
        let client = Qdrant::from_url(url)
            .api_key(api_key)
            .build()
            .context("Failed to connect to Qdrant")?;

        Ok(Self { client })
    }

    /// Initialize collection with Named Vectors
    pub async fn init_collection(&self, vector_size: u64) -> Result<()> {
        let collections = self
            .client
            .list_collections()
            .await
            .context("Failed to list collections")?;

        let exists = collections
            .collections
            .iter()
            .any(|c| c.name == COLLECTION_NAME);

        if !exists {
            self.create_collection(vector_size).await?;
        } else {
            println!("Collection '{}' already exists", COLLECTION_NAME);
        }

        // Ensure keyword index exists for "dialect" field (for both new and existing collections)
        // This enables filtering by dialect in delete_points and update_points operations
        self.ensure_dialect_index().await?;

        // Ensure keyword index exists for "formality" field (for both new and existing collections)
        // This enables filtering by formality in search operations
        self.ensure_formality_index().await?;

        Ok(())
    }

    async fn create_collection(&self, vector_size: u64) -> Result<()> {
        println!(
            "Creating collection '{}' with Named Vectors...",
            COLLECTION_NAME
        );

        let vector_params = named_vector_params(vector_size);

        use qdrant_client::qdrant::vectors_config::Config;

        // ...

        self.client
            .create_collection(
                CreateCollectionBuilder::new(COLLECTION_NAME).vectors_config(VectorsConfig {
                    config: Some(Config::ParamsMap(VectorParamsMap { map: vector_params })),
                }),
            )
            .await
            .context("Failed to create collection")?;

        println!("Collection created successfully");
        Ok(())
    }

    async fn ensure_dialect_index(&self) -> Result<()> {
        println!("Ensuring keyword index for 'dialect' field...");
        let builder =
            CreateFieldIndexCollectionBuilder::new(COLLECTION_NAME, "dialect", FieldType::Keyword);
        match self.client.create_field_index(builder.wait(true)).await {
            Ok(_) => println!("Keyword index created successfully"),
            Err(e) => {
                // Index might already exist - check if error is about duplicate
                let err_msg = e.to_string();
                if err_msg.contains("already exists") || err_msg.contains("duplicate") {
                    println!("Keyword index already exists");
                } else {
                    return Err(e).context("Failed to create keyword index for 'dialect' field");
                }
            }
        }
        Ok(())
    }

    async fn ensure_formality_index(&self) -> Result<()> {
        println!("Ensuring keyword index for 'formality' field...");
        let builder = CreateFieldIndexCollectionBuilder::new(
            COLLECTION_NAME,
            "formality",
            FieldType::Keyword,
        );
        match self.client.create_field_index(builder.wait(true)).await {
            Ok(_) => println!("Keyword index created successfully"),
            Err(e) => {
                // Index might already exist - check if error is about duplicate
                let err_msg = e.to_string();
                if err_msg.contains("already exists") || err_msg.contains("duplicate") {
                    println!("Keyword index already exists");
                } else {
                    return Err(e).context("Failed to create keyword index for 'formality' field");
                }
            }
        }
        Ok(())
    }

    /// Upload a single batch of enriched documents (for streaming)
    /// Caller is responsible for batching and progress reporting
    pub async fn upload_batch(
        &self,
        batch: &[crate::processor::EnrichedCorpusTuple],
    ) -> Result<()> {
        if batch.is_empty() {
            return Ok(());
        }

        let points: Vec<PointStruct> = batch.iter().map(point_for).collect();

        let response = self
            .client
            .upsert_points(UpsertPointsBuilder::new(COLLECTION_NAME, points).wait(true))
            .await?;
        check_upload(response)
    }

    /// Get detailed status with counts per dialect
    pub async fn get_detailed_status(&self) -> Result<()> {
        if self.report_collection().await {
            self.report_dialects().await;
        }

        println!(
            "\n💡 Tip: Use 'cargo run -p corpus-processor -- upload --input <file>' to add more dialects"
        );
        Ok(())
    }

    async fn report_collection(&self) -> bool {
        // Get basic collection info first
        match self.client.collection_info(COLLECTION_NAME).await {
            Ok(info) => {
                println!("\n✅ Collection Status:\n Name: {}", COLLECTION_NAME);
                if let Some(result) = info.result {
                    println!(
                        "  Points count: {}\nStatus: Available",
                        result.points_count.unwrap_or(0)
                    );
                } else {
                    println!("  Status: Collection found but no details available");
                }
                true
            }
            Err(e) => {
                println!(
                    "\n❌ Collection Status:\n Error: {}\n  Collection '{}' may not exist or connection failed",
                    e, COLLECTION_NAME
                );
                false
            }
        }
    }

    async fn report_dialects(&self) {
        // Try to get a sample of points to show what dialects exist
        println!("\n🔍 Checking for dialect data...");

        let scroll = ScrollPointsBuilder::new(COLLECTION_NAME)
            .limit(20000)
            .with_payload(true)
            .with_vectors(false);
        match self.client.scroll(scroll).await {
            Ok(result) => print_dialects(count_dialects(&result.result)),
            Err(e) => println!("  Could not sample points: {}", e),
        }
    }

    async fn points_to_delete(&self, dialect: &String) -> Result<Vec<PointId>> {
        let filter = Filter::must([Condition::matches("dialect", (*dialect).clone())]);
        let limit = 100000;
        let results = self
            .client
            .scroll(
                ScrollPointsBuilder::new(COLLECTION_NAME)
                    .limit(limit)
                    .filter(filter)
                    .with_payload(true),
            )
            .await
            .context("Failed to search Qdrant")?;

        let point_ids = results
            .result
            .iter()
            .map(|point| point.id.clone().unwrap())
            .collect();
        Ok(point_ids)
    }

    pub async fn delete_points(&self, dialect: &String) -> Result<()> {
        let point_ids = self.points_to_delete(dialect).await?;
        let point_selector = PointsSelectorOneOf::Points(PointsIdsList { ids: point_ids });
        let builder = DeletePointsBuilder::new(COLLECTION_NAME).points(point_selector);
        let res = self
            .client
            .delete_points(builder.wait(true))
            .await
            .context("Failed to delete points");
        match res {
            Ok(r) => println!("Returned result: {:?}", r),
            Err(e) => println!("Returned error: {:?}", e),
        }

        Ok(())
    }

    async fn points_to_update(&self, dialect_from: &str) -> Result<Vec<PointId>> {
        let filter = Filter::must([Condition::matches("dialect", dialect_from.to_owned())]);
        let results = self
            .client
            .scroll(
                ScrollPointsBuilder::new(COLLECTION_NAME)
                    .limit(100000)
                    .filter(filter)
                    .with_payload(true),
            )
            .await
            .context("Failed to search Qdrant")?;

        let point_ids: Vec<PointId> = results
            .result
            .iter()
            .map(|point| point.id.clone().unwrap())
            .collect();
        Ok(point_ids)
    }

    pub async fn update_points(&self, dialect_from: &String, dialect_to: &String) -> Result<()> {
        println!(
            "Updating points from '{}' to '{}'...",
            dialect_from, dialect_to
        );

        let point_ids = self.points_to_update(dialect_from).await?;

        if point_ids.is_empty() {
            println!("No points found with dialect '{}'", dialect_from);
            return Ok(());
        }

        println!("Found {} points to update", point_ids.len());

        let update_op = set_dialect_operation(point_ids, dialect_to);
        self.client
            .update_points_batch(
                UpdateBatchPointsBuilder::new(COLLECTION_NAME, vec![update_op]).wait(true),
            )
            .await
            .context("Failed to update points")?;

        println!("Successfully updated dialect field");
        Ok(())
    }

    pub async fn delete_collection(&self) -> Result<()> {
        println!("Deleting collection '{}'...", COLLECTION_NAME);
        self.client.delete_collection(COLLECTION_NAME).await?;
        println!("Collection '{}' deleted successfully", COLLECTION_NAME);
        Ok(())
    }
}

fn named_vector_params(vector_size: u64) -> HashMap<String, VectorParams> {
    // Define named vector configurations
    let mut vector_params = HashMap::new();
    vector_params.insert(
        "content".to_string(),
        VectorParamsBuilder::new(vector_size, Distance::Cosine).build(),
    );
    vector_params.insert(
        "context".to_string(),
        VectorParamsBuilder::new(vector_size, Distance::Cosine).build(),
    );
    vector_params.insert(
        "keyword".to_string(),
        VectorParamsBuilder::new(vector_size, Distance::Cosine).build(),
    );
    vector_params
}

fn payload_for(doc: &DialectDocument, data: &EnrichedData) -> Payload {
    // Payload
    let mut payload = Payload::new();
    payload.insert("content", doc.content.clone());
    payload.insert("dialect", doc.dialect.id());

    // Add Enriched Metadata
    if let Some(f) = &data.formality {
        payload.insert("formality", format!("{:?}", f));
    }
    if let Some(i) = &data.intent {
        payload.insert("intent", format!("{:?}", i));
    }
    if let Some(e) = &data.emotion {
        payload.insert("emotion", format!("{:?}", e));
    }
    payload.insert("topics", data.topics.clone());
    payload.insert("context_triggers", data.context_triggers.clone());
    payload.insert("keywords", data.keywords.clone());
    payload
}

fn vectors_for(
    doc: &DialectDocument,
    context_emb: &Option<Vec<f32>>,
    keyword_emb: &Option<Vec<f32>>,
) -> HashMap<String, Vec<f32>> {
    // Named Vectors
    let mut vectors = HashMap::new();
    vectors.insert("content".to_string(), doc.embedding.clone());

    if let Some(emb) = context_emb {
        vectors.insert("context".to_string(), emb.clone());
    }
    if let Some(emb) = keyword_emb {
        vectors.insert("keyword".to_string(), emb.clone());
    }
    vectors
}

fn point_for(item: &EnrichedCorpusTuple) -> PointStruct {
    let (doc, context_emb, keyword_emb, data) = item;
    let name = format!("{}:{}", doc.dialect.name(), doc.content);
    let uuid = Uuid::new_v5(&Uuid::NAMESPACE_OID, name.as_bytes());
    let point_id = PointId::from(uuid.to_string());

    let vectors = vectors_for(doc, context_emb, keyword_emb);
    PointStruct::new(point_id, vectors, payload_for(doc, data))
}

fn check_upload(response: PointsOperationResponse) -> Result<()> {
    let result = response
        .result
        .context("Qdrant did not return an upload result")?;
    let status = UpdateStatus::try_from(result.status)
        .with_context(|| format!("Unknown Qdrant upload status: {}", result.status))?;
    ensure!(
        status == UpdateStatus::Completed,
        "Qdrant upload did not complete: {status:?}"
    );
    Ok(())
}

fn count_dialects(points: &[RetrievedPoint]) -> HashMap<String, usize> {
    let mut dialect_samples = HashMap::new();

    for point in points {
        if let Some(qdrant_client::qdrant::Value {
            kind: Some(qdrant_client::qdrant::value::Kind::StringValue(dialect)),
        }) = point.payload.get("dialect")
        {
            dialect_samples
                .entry(dialect.clone())
                .and_modify(|e| *e += 1)
                .or_insert(1);
        }
    }
    dialect_samples
}

fn print_dialects(dialect_samples: HashMap<String, usize>) {
    if dialect_samples.is_empty() {
        println!("  No dialect data found in sample");
    } else {
        println!("  Dialects found:");
        for (dialect, count) in dialect_samples {
            println!("    - {}: {} points", dialect, count);
        }
    }
}

fn set_dialect_operation(point_ids: Vec<PointId>, dialect_to: &str) -> PointsUpdateOperation {
    let mut payload = Payload::new();
    payload.insert("dialect", dialect_to.to_owned());

    let points_selector = PointsSelector {
        points_selector_one_of: Some(PointsSelectorOneOf::Points(PointsIdsList {
            ids: point_ids,
        })),
    };
    PointsUpdateOperation {
        operation: Some(Operation::SetPayload(SetPayload {
            payload: payload.into(),
            points_selector: Some(points_selector),
            ..Default::default()
        })),
    }
}
