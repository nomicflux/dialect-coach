use anyhow::{Context, Result};
use dialect_coach_shared::{Dialect, DialectDocument, Formality};
use std::fs;
use std::path::Path;
use walkdir::WalkDir;

/// Load corpus documents from a file or directory
pub fn load_corpus(input_path: &str, dialect: Dialect) -> Result<Vec<DialectDocument>> {
    let path = Path::new(input_path);

    let metadata = fs::metadata(path)
        .with_context(|| format!("Failed to inspect input {}", path.display()))?;
    if metadata.is_file() {
        load_single_file(path, dialect)
    } else if metadata.is_dir() {
        load_directory(path, dialect)
    } else {
        anyhow::bail!("Input must be a file or directory: {}", path.display());
    }
}

/// Load a single corpus file
fn load_single_file(path: &Path, dialect: Dialect) -> Result<Vec<DialectDocument>> {
    match extension(path) {
        "txt" => load_text_file(path, dialect),
        "csv" => load_csv_file(path, dialect),
        "tsv" => load_tsv_file(path, dialect),
        "json" => load_json_file(path, dialect),
        extension => Err(anyhow::anyhow!("Unsupported file format: {extension}")),
    }
    .with_context(|| format!("Failed to load input file {}", path.display()))
}

fn extension(path: &Path) -> &str {
    path.extension()
        .and_then(|value| value.to_str())
        .unwrap_or("")
}

/// Load all supported files from a directory
fn load_directory(path: &Path, dialect: Dialect) -> Result<Vec<DialectDocument>> {
    let mut documents = Vec::new();

    for entry in WalkDir::new(path).follow_links(true) {
        let entry = entry.with_context(|| format!("Failed to traverse {}", path.display()))?;
        if entry.file_type().is_file()
            && matches!(extension(entry.path()), "txt" | "csv" | "tsv" | "json")
        {
            let docs = load_single_file(entry.path(), dialect)?;
            println!(
                "  Loaded {} documents from {}",
                docs.len(),
                entry.path().display()
            );
            documents.extend(docs);
        }
    }

    Ok(documents)
}

/// Split text into documents - each non-empty line is a separate document
fn parse_lines(content: &str, dialect: Dialect) -> Vec<DialectDocument> {
    content
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(|line| DialectDocument::new(line.to_string(), dialect, None))
        .collect()
}
fn announce_large_load(path: &Path, file_size_mb: f64) {
    println!(
        "  📝 Loading large file: {} ({:.1}MB) - this may take a moment...",
        path.file_name().unwrap_or_default().to_string_lossy(),
        file_size_mb
    );
}

fn announce_large_read(file_size_mb: f64, characters: usize) {
    println!(
        "  ✅ File read successfully: {:.1}MB, {} characters",
        file_size_mb, characters
    );
    println!("  📝 Parsing lines into documents...");
}

/// Load plain text file - one document per line
fn load_text_file(path: &Path, dialect: Dialect) -> Result<Vec<DialectDocument>> {
    // Check file size first
    let metadata =
        fs::metadata(path).context(format!("Failed to get file metadata: {}", path.display()))?;
    let file_size_mb = metadata.len() as f64 / (1024.0 * 1024.0);
    let large = file_size_mb > 10.0;

    if large {
        announce_large_load(path, file_size_mb);
    }

    let content =
        fs::read_to_string(path).context(format!("Failed to read file: {}", path.display()))?;

    if content.trim().is_empty() {
        return Ok(Vec::new());
    }

    if large {
        announce_large_read(file_size_mb, content.len());
    }

    // Split by lines - each line is a separate document
    let documents = parse_lines(&content, dialect);

    if large {
        println!(
            "  ✅ Parsed {} documents from {} lines",
            documents.len(),
            content.lines().count()
        );
    }

    Ok(documents)
}

/// Load CSV file with columns: content, formality (optional)
fn load_csv_file(path: &Path, dialect: Dialect) -> Result<Vec<DialectDocument>> {
    let mut documents = Vec::new();
    let mut reader = csv::Reader::from_path(path)
        .context(format!("Failed to read CSV file: {}", path.display()))?;

    // Check headers
    let headers = reader.headers()?.clone();
    let content_col = headers
        .iter()
        .position(|h| h.eq_ignore_ascii_case("content") || h.eq_ignore_ascii_case("text"))
        .context("CSV must have 'content' or 'text' column")?;

    let formality_col = headers
        .iter()
        .position(|h| h.eq_ignore_ascii_case("formality"));

    for result in reader.records() {
        let record = result?;

        if let Some(content) = record.get(content_col) {
            if content.trim().is_empty() {
                continue;
            }

            let formality = formality_col
                .and_then(|col| record.get(col))
                .and_then(parse_formality);

            let doc = DialectDocument::new(content.trim().to_string(), dialect, formality);
            documents.push(doc);
        }
    }

    Ok(documents)
}

/// Load TSV file without headers (OpenSLR format: fileID<tab>transcription)
fn load_tsv_file(path: &Path, dialect: Dialect) -> Result<Vec<DialectDocument>> {
    let mut documents = Vec::new();
    let mut reader = csv::ReaderBuilder::new()
        .delimiter(b'\t')
        .has_headers(false)
        .from_path(path)
        .context(format!("Failed to read TSV file: {}", path.display()))?;

    for result in reader.records() {
        let record = result?;

        // Expect format: fileID<tab>transcription
        if record.len() >= 2 {
            let content = &record[1];

            if content.trim().is_empty() {
                continue;
            }

            let doc = DialectDocument::new(content.trim().to_string(), dialect, None);
            documents.push(doc);
        }
    }

    Ok(documents)
}

/// Load JSON file - array of objects with content and optional formality
fn load_json_file(path: &Path, dialect: Dialect) -> Result<Vec<DialectDocument>> {
    let content = fs::read_to_string(path)
        .context(format!("Failed to read JSON file: {}", path.display()))?;

    let json: serde_json::Value = serde_json::from_str(&content).context("Failed to parse JSON")?;

    // Handle both single object and array
    let items = match json {
        serde_json::Value::Array(arr) => arr,
        serde_json::Value::Object(_) => vec![json],
        _ => anyhow::bail!("JSON must be an object or array"),
    };

    let documents = items
        .iter()
        .map(|item| json_document(item, dialect))
        .collect::<Result<Vec<_>>>()?;
    Ok(documents.into_iter().flatten().collect())
}

/// Build a document from one JSON object, or None when its content is blank
fn json_document(item: &serde_json::Value, dialect: Dialect) -> Result<Option<DialectDocument>> {
    let obj = item
        .as_object()
        .context("JSON array entries must be objects")?;
    // Look for content field
    let content = obj
        .get("content")
        .or_else(|| obj.get("text"))
        .and_then(|v| v.as_str())
        .context("JSON object must have 'content' or 'text' field")?;

    if content.trim().is_empty() {
        return Ok(None);
    }

    // Parse formality if present
    let formality = obj
        .get("formality")
        .and_then(|v| v.as_str())
        .and_then(parse_formality);

    Ok(Some(DialectDocument::new(
        content.trim().to_string(),
        dialect,
        formality,
    )))
}

/// Parse formality string into enum
fn parse_formality(s: &str) -> Option<Formality> {
    match s.trim().to_lowercase().as_str() {
        "formal" => Some(Formality::Formal),
        "professional_casual" => Some(Formality::ProfessionalCasual),
        "informal" | "casual" => Some(Formality::Informal),
        "slang" => Some(Formality::Slang),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_formality() {
        assert!(matches!(parse_formality("formal"), Some(Formality::Formal)));
        assert!(matches!(
            parse_formality("professional_casual"),
            Some(Formality::ProfessionalCasual)
        ));
        assert!(matches!(
            parse_formality("informal"),
            Some(Formality::Informal)
        ));
        assert!(matches!(
            parse_formality("casual"),
            Some(Formality::Informal)
        ));
        assert!(matches!(parse_formality("SLANG"), Some(Formality::Slang)));
        assert!(parse_formality("unknown").is_none());
    }
}
