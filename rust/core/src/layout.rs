use crate::history::Preferences;
use unicode_width::UnicodeWidthChar;

#[derive(PartialEq, Eq)]
pub struct Layout {
    pub rows: usize,
    columns: usize,
}

impl Layout {
    pub fn new(size: (f32, f32), prefs: &Preferences) -> Self {
        let width = size.0.min(prefs.width);
        Self {
            rows: ((size.1 / (prefs.line_spacing * prefs.font_size)).floor() as usize)
                .clamp(1, 250),
            columns: ((width * 1.85 / (prefs.font_size + prefs.letter_spacing)).floor() as usize)
                .clamp(2, 512),
        }
    }

    fn row_end(&self, text: &str) -> usize {
        let mut used = 0;
        for (i, c) in text.char_indices() {
            if c == '\n' {
                return i + 1;
            }
            let width = if c == '\t' { 4 } else { c.width().unwrap_or(0) };
            // Keep a single row bounded even for input consisting of combining marks.
            if i >= 4096 || (used > 0 && used + width > self.columns) {
                return i;
            }
            used += width;
        }
        text.len()
    }

    pub fn forward(&self, text: &str, mut at: usize, rows: usize) -> usize {
        for _ in 0..rows {
            if at == text.len() {
                break;
            }
            at += self.row_end(&text[at..]);
        }
        at
    }

    /// Include the target's own line before counting back towards the top of the page.
    pub fn centered(&self, text: &str, offset: usize) -> usize {
        let after = text.ceil_char_boundary(offset + 1);
        let start = self.backward(text, after, (self.rows - 1) / 2 + 1);
        if self.forward(text, start, self.rows) == text.len() {
            self.backward(text, text.len(), self.rows).min(start)
        } else {
            start
        }
    }

    pub fn backward(&self, text: &str, mut at: usize, mut rows: usize) -> usize {
        // Reflow from the paragraph start so a short final row doesn't shift all preceding rows.
        // Limit rescanning for books without paragraph breaks.
        let mut starts = std::collections::VecDeque::with_capacity(rows);
        while rows > 0 && at > 0 {
            let end = if text.as_bytes()[at - 1] == b'\n' {
                at - 1
            } else {
                at
            };
            let bound = text.ceil_char_boundary(end.saturating_sub(64 * 1024));
            let mut i = text[bound..end]
                .rfind('\n')
                .map_or(bound, |n| bound + n + 1);
            starts.clear();
            while i < at {
                if starts.len() == rows {
                    starts.pop_front();
                }
                starts.push_back(i);
                i += self.row_end(&text[i..at]);
            }
            at = starts[0];
            rows -= starts.len();
        }
        at
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_last_row_and_blank_lines_reverse_to_the_same_offsets() {
        let layout = Layout {
            rows: 3,
            columns: 5,
        };
        let text = "ab中文\n\n甲乙丙丁戊\n🙂\t\nend";
        let mut at = 0;
        while at < text.len() {
            let next = layout.forward(text, at, 1);
            assert!(next > at);
            assert_eq!(layout.backward(text, next, 1), at);
            at = next;
        }
        assert_eq!(layout.backward(text, text.len(), 99), 0);
    }

    #[test]
    fn long_paragraphs_are_bounded_and_stay_on_utf8_boundaries() {
        let layout = Layout {
            rows: 2,
            columns: 4,
        };
        let text = "书".repeat(100_000);
        let at = layout.backward(&text, text.len(), 2);
        assert!(text.is_char_boundary(at));
        assert_eq!(layout.forward(&text, at, 2), text.len());
        let marks = "\u{0300}".repeat(100_000);
        assert_eq!(layout.forward(&marks, 0, 2), 8192);
    }
}
