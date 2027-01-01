use crate::history::Preferences;
use std::ops::Range;
use unicode_segmentation::{GraphemeCursor, UnicodeSegmentation};
use unicode_width::UnicodeWidthStr;

/// Preserve the original target across repeated width changes. The current
/// visual row can start before it and must not become the next resize target.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Anchor {
    Text(usize),
    Match(usize),
    End,
}

impl Anchor {
    pub fn saved_position(self, top: usize) -> usize {
        match self {
            Anchor::Text(offset) => offset,
            _ => top,
        }
    }
}

/// Stable UTF-8 boundaries for bounded layout work in either direction.
/// Prefer paragraph ends, splitting only paragraphs longer than a block.
pub fn block_starts(text: &str, limit: usize) -> Vec<usize> {
    let limit = limit.max(char::MAX_LEN_UTF8);
    let mut blocks = vec![0];
    let mut start = 0;
    while text.len() - start > limit {
        let end = text.floor_char_boundary(start + limit);
        start = if let Some(i) = text[start..end].rfind('\n') {
            start + i + 1
        } else {
            // Cap lookbehind even for a paragraph of unbroken combining marks.
            let chunk = &text[start..];
            let mut cursor = GraphemeCursor::new(end - start, chunk.len(), true);
            if cursor.is_boundary(chunk, 0).unwrap() {
                end
            } else {
                cursor
                    .prev_boundary(chunk, 0)
                    .unwrap()
                    .filter(|&i| i > 0)
                    .map_or(end, |i| start + i)
            }
        };
        blocks.push(start);
    }
    blocks
}

pub(crate) fn paragraph_start(text: &str, at: usize) -> Option<usize> {
    let base = text[..at]
        .trim_end_matches(|c: char| c != '\n' && c.is_whitespace())
        .len();
    (base == 0 || text.as_bytes()[base - 1] == b'\n').then_some(base)
}

/// Nonempty paragraphs as absolute UTF-8 ranges. Preserve internal spaces
/// where a block boundary divides a long paragraph.
pub fn paragraph_ranges(
    text: &str,
    block: Range<usize>,
) -> impl Iterator<Item = Range<usize>> + '_ {
    let mut offset = block.start;
    let trim_first = paragraph_start(text, offset).is_some();
    let trim_last = text[block.end..].trim_start_matches(|c: char| c != '\n' && c.is_whitespace());
    let trim_last = trim_last.is_empty() || trim_last.starts_with('\n');
    text[block.clone()]
        .split_inclusive('\n')
        .filter_map(move |line| {
            let base = offset;
            offset += line.len();
            let start = if trim_first || base > block.start {
                offset - line.trim_start().len()
            } else {
                base
            };
            let end = if trim_last || line.ends_with('\n') {
                base + line.trim_end().len()
            } else {
                offset
            };
            (start < end).then_some(start..end)
        })
}

#[derive(PartialEq, Eq)]
pub struct Layout {
    pub rows: usize,
    pub columns: usize,
}

impl Layout {
    pub fn new(size: (f32, f32), prefs: &Preferences) -> Self {
        let width = size.0.min(prefs.column_width());
        Self {
            rows: ((size.1 / (prefs.line_spacing * prefs.font_size)).floor() as usize)
                .clamp(1, 250),
            columns: ((width * 2. / (prefs.font_size + prefs.letter_spacing)).floor() as usize)
                .clamp(2, 512),
        }
    }

    fn row_end(&self, text: &str) -> usize {
        // Bound pathological clusters without cutting ordinary graphemes at the row limit.
        const LIMIT: usize = 4096;
        let sample = &text[..text.floor_char_boundary((LIMIT * 2).min(text.len()))];
        let mut used = 0;
        let mut last_break = 0;
        let mut opening = false;
        for (i, cluster) in sample.grapheme_indices(true) {
            if cluster.ends_with('\n') {
                return i + cluster.len();
            }
            if i >= LIMIT {
                return i;
            }
            if cluster.len() > LIMIT {
                return if i == 0 {
                    text.floor_char_boundary(LIMIT)
                } else {
                    i
                };
            }
            if !opening
                && !cluster.starts_with([
                    '，', '。', '、', '！', '？', '：', '；', '…', '）', '》', '」', '』', '】',
                    '”', '’',
                ])
            {
                last_break = i;
            }
            let width = if cluster == "\t" { 4 } else { cluster.width() };
            if used > 0 && used + width > self.columns {
                return if last_break > 0 { last_break } else { i };
            }
            opening = cluster.starts_with(['（', '《', '「', '『', '【', '“', '‘']);
            used += width;
        }
        text.len()
    }
}

/// Both directions start from the same block boundaries, including in long
/// paragraphs. No per-line index is needed for the entire book.
pub struct Lines<'a> {
    pub text: &'a str,
    pub blocks: &'a [usize],
    pub layout: &'a Layout,
}

impl Lines<'_> {
    pub fn row_end(&self, start: usize) -> usize {
        let block = self.blocks.partition_point(|&at| at <= start);
        let end = self.blocks.get(block).copied().unwrap_or(self.text.len());
        start + self.layout.row_end(&self.text[start..end])
    }

    pub fn forward(&self, mut at: usize, rows: usize) -> usize {
        let text = self.text;
        if rows > 0 && (at == 0 || text.as_bytes()[at - 1] == b'\n') {
            at = text.len() - text[at..].trim_start().len();
        }
        let mut next_non_whitespace = at;
        for _ in 0..rows {
            if at == text.len() {
                break;
            }
            at = self.row_end(at);
            if at >= next_non_whitespace {
                next_non_whitespace = text.len() - text[at..].trim_start().len();
                if next_non_whitespace == text.len()
                    || text.as_bytes()[at - 1] == b'\n'
                    || text[at..next_non_whitespace].contains('\n')
                {
                    at = next_non_whitespace;
                }
            }
        }
        at
    }

    pub fn line_start(&self, offset: usize) -> usize {
        if offset == 0 {
            return 0;
        }
        let end = self.text.ceil_char_boundary(offset + 1);
        let rest = &self.text[end..];
        let after = self.text.len() - rest.trim_start().len();
        if (after == self.text.len() || self.text[end..after].contains('\n'))
            && self.text[offset..end].trim().is_empty()
        {
            return self.backward(self.text[..end].trim_end().len(), 1);
        }
        self.backward(end, 1)
    }

    /// Include the target's own line before counting back towards the top of the page.
    pub fn centered(&self, offset: usize) -> usize {
        let rows = self.layout.rows;
        let after = self.text.ceil_char_boundary(offset + 1);
        let before = (rows as f32 * 0.5 / crate::history::FONT_LINE_RATIO).round() as usize;
        let start = self.backward(after, before + 1);
        if self.forward(start, rows) == self.text.len() {
            self.backward(self.text.len(), rows).min(start)
        } else {
            start
        }
    }

    pub fn backward(&self, mut at: usize, mut rows: usize) -> usize {
        let text = self.text;
        let mut starts = std::collections::VecDeque::with_capacity(rows);
        while rows > 0 && at > 0 {
            let trimmed = text[..at].trim_end().len();
            if trimmed == 0 {
                return 0;
            }
            if at == text.len() || text[trimmed..at].contains('\n') {
                at = trimmed;
            }
            let block = self.blocks.partition_point(|&start| start < at);
            let bound = self.blocks[block - 1];
            let end = self.blocks.get(block).copied().unwrap_or(text.len());
            let mut i = text[bound..at].rfind('\n').map_or(bound, |n| bound + n + 1);
            if paragraph_start(text, i).is_some() {
                i = at - text[i..at].trim_start().len();
            }
            starts.clear();
            while i < at {
                if starts.len() == rows {
                    starts.pop_front();
                }
                starts.push_back(i);
                // Wrapping at the target can depend on punctuation just beyond it.
                i += self.layout.row_end(&text[i..end]);
            }
            at = starts.front().copied().unwrap_or(bound);
            if text[..at].trim_end().is_empty() {
                return 0;
            }
            rows -= starts.len();
        }
        at
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mixed_prose_keeps_punctuation_and_clusters_with_their_neighbors() {
        let layout = Layout {
            rows: 1,
            columns: 4,
        };
        for (text, expected) in [
            ("甲乙，丙", "甲"),
            ("风《山海》", "风"),
            ("甲乙。”丙", "甲"),
            ("甲e\u{301}乙", "甲e\u{301}"),
            ("甲👨‍👩‍👦乙", "甲👨‍👩‍👦"),
        ] {
            let blocks = block_starts(text, 64 * 1024);
            let lines = Lines {
                text,
                blocks: &blocks,
                layout: &layout,
            };
            let next = lines.forward(0, 1);
            assert_eq!(&text[..next], expected);
            assert_eq!(lines.line_start(next), next);
            assert_eq!(lines.backward(next, 1), 0);
        }
    }

    #[test]
    fn a_block_cut_through_a_joined_emoji_moves_before_it() {
        let text = "序章👨‍👩‍👦开场";
        let blocks = block_starts(text, "序章👨".len());
        assert_eq!(blocks[1], "序章".len());
    }

    #[test]
    fn split_paragraphs_keep_internal_spaces_and_discard_only_padding() {
        let text = "  \n\t　 甲    乙  \n\n丙　";
        for limit in 4..=text.len() {
            let mut blocks = block_starts(text, limit);
            blocks.push(text.len());
            let seen = blocks
                .windows(2)
                .flat_map(|pair| paragraph_ranges(text, pair[0]..pair[1]))
                .map(|range| &text[range])
                .collect::<String>();
            assert_eq!(seen, "甲    乙丙");
        }
    }

    #[test]
    fn short_last_row_and_blank_lines_reverse_to_the_same_offsets() {
        let layout = Layout {
            rows: 3,
            columns: 5,
        };
        let text = "ab中文\n\n甲乙丙丁戊\n🙂\t\nend";
        let blocks = block_starts(text, 12);
        let lines = Lines {
            text,
            blocks: &blocks,
            layout: &layout,
        };
        let mut at = 0;
        while at < text.len() {
            let next = lines.forward(at, 1);
            assert!(next > at);
            assert_eq!(lines.backward(next, 1), at);
            at = next;
        }
        assert_eq!(lines.backward(text.len(), 99), 0);
    }

    #[test]
    fn long_paragraphs_are_bounded_and_stay_on_utf8_boundaries() {
        let layout = Layout {
            rows: 2,
            columns: 4,
        };
        let text = "书".repeat(100_000);
        let blocks = block_starts(&text, 64 * 1024);
        let lines = Lines {
            text: &text,
            blocks: &blocks,
            layout: &layout,
        };
        let at = lines.backward(text.len(), 2);
        assert!(text.is_char_boundary(at));
        assert_eq!(lines.forward(at, 2), text.len());
        let marks = "\u{0300}".repeat(100_000);
        let blocks = block_starts(&marks, 64 * 1024);
        let lines = Lines {
            text: &marks,
            blocks: &blocks,
            layout: &layout,
        };
        assert_eq!(lines.forward(0, 2), 8192);
    }

    #[test]
    fn paging_both_ways_uses_the_same_rows_across_long_paragraphs() {
        let layout = Layout {
            rows: 23,
            columns: 51,
        };
        let text = "江 abc😀山\t路e\u{301}风雨".repeat(8000);
        let blocks = block_starts(&text, 64 * 1024);
        let lines = Lines {
            text: &text,
            blocks: &blocks,
            layout: &layout,
        };
        let mut at = 0;
        while at < text.len() {
            let next = lines.forward(at, layout.rows);
            assert!(next > at);
            if next < text.len() {
                assert_eq!(lines.backward(next, layout.rows), at);
                assert_eq!(lines.line_start(next), next);
            }
            at = next;
        }
    }
}
