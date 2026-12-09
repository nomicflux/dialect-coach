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

struct Scan<'a> {
    text: &'a str,
    chars: Vec<(usize, char)>,
}

impl<'a> Scan<'a> {
    fn new(text: &'a str) -> Self {
        Self {
            text,
            chars: text.char_indices().collect(),
        }
    }

    fn len(&self) -> usize {
        self.chars.len()
    }

    fn is_space(&self, index: usize) -> bool {
        self.chars[index].1.is_whitespace()
    }

    fn byte_at(&self, index: usize) -> usize {
        self.chars
            .get(index)
            .map_or(self.text.len(), |&(byte, _)| byte)
    }

    fn slice(&self, start: usize, end: usize) -> String {
        self.text[self.byte_at(start)..self.byte_at(end)]
            .trim()
            .to_owned()
    }

    fn sentence_boundary(&self, end: usize) -> bool {
        let (_, c) = self.chars[end - 1];
        matches!(c, '。' | '！' | '？')
            || (matches!(c, '.' | '!' | '?' | '؟')
                && self
                    .chars
                    .get(end)
                    .is_none_or(|&(_, next)| next.is_whitespace()))
    }

    fn word_boundary(&self, end: usize) -> bool {
        !self.is_space(end - 1)
            && self
                .chars
                .get(end)
                .is_some_and(|&(_, next)| next.is_whitespace())
    }

    fn align_overlap_start(&self, start: usize, next: usize) -> usize {
        // Keep scalar overlap if there is no boundary before the next new text.
        let is_boundary = |index| self.sentence_boundary(index) || self.is_space(index - 1);
        let start = if start > 0 && !is_boundary(start) {
            ((start + 1)..=next)
                .find(|&index| is_boundary(index))
                .unwrap_or(start)
        } else {
            start
        };
        (start..next)
            .find(|&index| !self.is_space(index))
            .unwrap_or(next)
    }

    fn find_end(&self, next: usize, previous_end: usize, available: usize, limit: usize) -> usize {
        // Try to keep overlap, then shorten it if that keeps the new text intact.
        let mut with_overlap = (next + 1)..=available;
        let mut after_overlap = (available + 1)..=limit;
        with_overlap
            .clone()
            .rfind(|&end| self.sentence_boundary(end))
            .or_else(|| {
                after_overlap
                    .clone()
                    .find(|&end| self.sentence_boundary(end))
            })
            .or_else(|| with_overlap.rfind(|&end| self.word_boundary(end)))
            .or_else(|| {
                after_overlap.find(|&end| {
                    self.word_boundary(end) || (end == self.len() && next > previous_end)
                })
            })
            .unwrap_or(available)
    }

    fn span(&self, next: usize, previous_end: usize, config: &ChunkConfig) -> (usize, usize) {
        let max = config.max_chunk_size;
        let limit = next.saturating_add(max).min(self.len());
        // Include the original separator in the budget and leave room for new text.
        let overlap_start = previous_end.saturating_sub(config.overlap);
        let earliest_start = (next + 1).saturating_sub(max);
        let start = self.align_overlap_start(overlap_start.max(earliest_start), next);
        let available = start.saturating_add(max).min(limit);
        let end = if available == self.len() {
            available
        } else {
            self.find_end(next, previous_end, available, limit)
        };
        let start = self.align_overlap_start(start.max(end.saturating_sub(max)), next);
        (start, end)
    }

    fn trim_back(&self, mut end: usize, floor: usize) -> usize {
        while end > floor && self.is_space(end - 1) {
            end -= 1;
        }
        end
    }

    fn skip_space(&self, mut index: usize) -> usize {
        while index < self.len() && self.is_space(index) {
            index += 1;
        }
        index
    }
}

/// Chunk text into overlapping segments, preferring sentence and word boundaries.
pub fn chunk_text(text: &str, config: &ChunkConfig) -> Result<Vec<String>> {
    config.validate()?;
    let scan = Scan::new(text.trim());
    let mut chunks = Vec::new();
    let mut next = 0;
    let mut previous_end = 0;
    while next < scan.len() {
        let (start, end) = scan.span(next, previous_end, config);
        chunks.push(scan.slice(start, end));
        previous_end = scan.trim_back(end, next);
        next = scan.skip_space(end);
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
