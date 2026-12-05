use anyhow::{ensure, Result};

/// Configuration for text chunking
#[derive(Debug, Clone)]
pub struct ChunkConfig {
    /// Maximum chunk size in Unicode scalar values
    pub max_chunk_size: usize,
    /// Overlap between chunks in Unicode scalar values
    pub overlap: usize,
}

impl Default for ChunkConfig {
    fn default() -> Self {
        Self {
            max_chunk_size: 512,
            overlap: 50,
        }
    }
}

impl ChunkConfig {
    pub(crate) fn validate(&self) -> Result<()> {
        ensure!(
            self.max_chunk_size > 0,
            "Chunk size must be greater than zero"
        );
        ensure!(
            self.overlap < self.max_chunk_size,
            "Overlap must be smaller than chunk size"
        );
        Ok(())
    }
}

/// Chunk text into overlapping segments, preferring sentence and word boundaries.
pub fn chunk_text(text: &str, config: &ChunkConfig) -> Result<Vec<String>> {
    config.validate()?;
    let text = text.trim();
    let chars: Vec<_> = text.char_indices().collect();
    let byte_at = |index: usize| chars.get(index).map_or(text.len(), |&(byte, _)| byte);
    let sentence_boundary = |end: usize| {
        let (_, c) = chars[end - 1];
        matches!(c, '。' | '！' | '？')
            || (matches!(c, '.' | '!' | '?' | '؟')
                && chars.get(end).is_none_or(|&(_, next)| next.is_whitespace()))
    };
    let word_boundary = |end: usize| {
        !chars[end - 1].1.is_whitespace()
            && chars
                .get(end)
                .is_some_and(|&(_, next)| next.is_whitespace())
    };

    let align_overlap_start = |start: usize, next: usize| {
        // Keep scalar overlap if there is no boundary before the next new text.
        let is_boundary = |index| sentence_boundary(index) || chars[index - 1].1.is_whitespace();
        let start = if start > 0 && !is_boundary(start) {
            ((start + 1)..=next)
                .find(|&index| is_boundary(index))
                .unwrap_or(start)
        } else {
            start
        };
        (start..next)
            .find(|&index| !chars[index].1.is_whitespace())
            .unwrap_or(next)
    };

    let mut chunks = Vec::new();
    let mut next = 0;
    let mut previous_end: usize = 0;
    while next < chars.len() {
        let limit = next.saturating_add(config.max_chunk_size).min(chars.len());
        // Include the original separator in the budget and leave room for new text.
        let overlap_start = previous_end.saturating_sub(config.overlap);
        let earliest_start = (next + 1).saturating_sub(config.max_chunk_size);
        let start = align_overlap_start(overlap_start.max(earliest_start), next);
        let available = start.saturating_add(config.max_chunk_size).min(limit);

        let end = if available == chars.len() {
            available
        } else {
            // Try to keep overlap, then shorten it if that keeps the new text intact.
            let mut with_overlap = (next + 1)..=available;
            let mut after_overlap = (available + 1)..=limit;
            with_overlap
                .clone()
                .rfind(|&end| sentence_boundary(end))
                .or_else(|| after_overlap.clone().find(|&end| sentence_boundary(end)))
                .or_else(|| with_overlap.rfind(|&end| word_boundary(end)))
                .or_else(|| {
                    after_overlap.find(|&end| {
                        word_boundary(end) || (end == chars.len() && next > previous_end)
                    })
                })
                .unwrap_or(available)
        };
        let start = align_overlap_start(start.max(end.saturating_sub(config.max_chunk_size)), next);
        let chunk = text[byte_at(start)..byte_at(end)].trim();
        chunks.push(chunk.to_owned());

        previous_end = end;
        while previous_end > next && chars[previous_end - 1].1.is_whitespace() {
            previous_end -= 1;
        }
        next = end;
        while next < chars.len() && chars[next].1.is_whitespace() {
            next += 1;
        }
    }
    Ok(chunks)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chunks(text: &str, max_chunk_size: usize, overlap: usize) -> Vec<String> {
        let config = ChunkConfig {
            max_chunk_size,
            overlap,
        };
        let result = chunk_text(text, &config).unwrap();
        assert!(result
            .iter()
            .all(|chunk| { !chunk.is_empty() && chunk.chars().count() <= max_chunk_size }));
        result
    }

    #[test]
    fn trims_edges_and_keeps_short_text() {
        assert!(chunks("", 512, 50).is_empty());
        assert!(chunks(" \t\n　", 512, 50).is_empty());
        assert_eq!(
            chunks("  One.  Two!\tThree?  ", 512, 50),
            ["One.  Two!\tThree?"]
        );
    }

    #[test]
    fn prefers_sentence_boundaries_and_retains_overlap() {
        assert_eq!(chunks("One. Two! Three?", 10, 3), ["One. Two!", "Three?"]);
        assert_eq!(
            chunks("第一句。第二句！第三句？", 6, 2),
            ["第一句。", "第二句！", "第三句？"]
        );
        assert_eq!(chunks("甲。乙。丙。", 4, 2), ["甲。乙。", "乙。丙。"]);
        assert_eq!(
            chunks("كيف؟ نعم. Хорошо!", 7, 0),
            ["كيف؟", "نعم.", "Хорошо!"]
        );
        assert_eq!(
            chunks("one two three four", 10, 2),
            ["one two", "three four"]
        );
    }

    #[test]
    fn splits_unspaced_mixed_and_multibyte_text_at_scalar_boundaries() {
        for source in [
            "日本語漢字ひらがな",
            "简体中文繁體中文",
            "العربيةفارسیтоҷикӣ",
            "a語é👋ب",
        ] {
            let result = chunks(source, 4, 0);
            assert_eq!(result.concat(), source);
            assert_eq!(chunks(source, 1, 0).concat(), source);
        }
        assert_eq!(
            chunks("漢字かな中文", 4, 3),
            ["漢字かな", "字かな中", "かな中文"]
        );
        assert_eq!(
            chunks("日本語Englishفارسی", 4, 0),
            ["日本語E", "ngli", "shفا", "رسی"]
        );
        assert_eq!(chunks("A؟ B", 1, 0), ["A", "؟", "B"]);
    }

    #[test]
    fn shortens_overlap_to_fit_new_content_and_its_separator() {
        assert_eq!(chunks("A. Long.", 6, 5), ["A.", "Long."]);
        assert_eq!(chunks("AB. CD.", 5, 4), ["AB.", "CD."]);
        assert_eq!(chunks("In. abcdefg", 7, 3), ["In.", "abcdefg"]);
        assert_eq!(
            chunks("one two three four", 10, 5),
            ["one two", "two three", "three four"]
        );
    }

    #[test]
    fn rejects_invalid_limits_even_without_text() {
        for text in ["", " ", "sample"] {
            for (max_chunk_size, overlap) in [(0, 0), (3, 3), (3, 4)] {
                assert!(chunk_text(
                    text,
                    &ChunkConfig {
                        max_chunk_size,
                        overlap
                    }
                )
                .is_err());
            }
        }
    }
}
