//! Map paragraph indents to source bytes. Slint handles letter spacing natively.

use std::ops::Range;
use unicode_segmentation::UnicodeSegmentation;

#[derive(Default)]
pub struct TrackedText {
    pub text: String,
    // Original offset and display offset immediately after each inserted gap.
    gaps: Vec<(usize, usize)>,
}

impl TrackedText {
    pub fn for_screen(screen: &crate::Screen) -> Self {
        if !screen.loaded {
            return Self {
                text: screen.body.to_string(),
                ..Self::default()
            };
        }
        Self::indented(&screen.body, screen.indent)
    }

    fn indented(body: &str, indent_first: bool) -> Self {
        let mut result = Self {
            text: String::with_capacity(body.len()),
            gaps: Vec::new(),
        };
        let mut start = 0;
        for paragraph in body.split_inclusive('\n') {
            if (start != 0 || indent_first)
                && !paragraph.starts_with(|c: char| c.is_whitespace() || c.is_control())
            {
                result.text.push_str("　　");
                result.gaps.push((start, result.text.len()));
            }
            result.text.push_str(paragraph);
            start += paragraph.len();
        }
        result
    }

    pub fn cursor_offsets(&self) -> impl Iterator<Item = usize> + '_ {
        self.text
            .grapheme_indices(true)
            .map(|(i, _)| i)
            .chain([self.text.len()])
    }

    pub fn display(&self, range: Range<usize>) -> Range<usize> {
        let to_display = |i, include_gap| {
            let n = self
                .gaps
                .partition_point(|&(at, _)| at < i || (include_gap && at == i));
            if n == 0 {
                return i;
            }
            let (at, end) = self.gaps[n - 1];
            end + (i - at)
        };
        let start = to_display(range.start, true);
        start..to_display(range.end, false).max(start)
    }

    pub fn source(&self, range: Range<usize>) -> Range<usize> {
        let to_source = |i| {
            let n = self.gaps.partition_point(|&(_, end)| end <= i);
            let offset = if n == 0 {
                i
            } else {
                let (at, end) = self.gaps[n - 1];
                at + (i - end)
            };
            self.gaps.get(n).map_or(offset, |&(at, _)| offset.min(at))
        };
        to_source(range.start)..to_source(range.end)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offsets_round_trip_even_when_text_contains_real_hair_spaces() {
        let body = "A\u{200a}好\n\n👨‍👩‍👦e\u{301}z";
        for indent_first in [false, true] {
            let page = TrackedText::indented(body, indent_first);
            for start in body.char_indices().map(|(i, _)| i) {
                for end in body
                    .char_indices()
                    .map(|(i, _)| i)
                    .chain([body.len()])
                    .filter(|&i| i >= start)
                {
                    let range = start..end;
                    let shown = page.display(range.clone());
                    assert!(page.text.get(shown.clone()).is_some());
                    assert_eq!(page.source(shown), range);
                }
            }
            assert!(page.text.contains("👨‍👩‍👦"));
            assert!(page.text.contains("e\u{301}"));
            assert!(page.text.contains("好\n\n　　👨"));
        }
    }

    #[test]
    fn cursors_skip_cluster_interiors_and_indents_copy_nothing() {
        let page = TrackedText::indented("👨‍👩‍👦e\u{301}中", true);
        let offsets: Vec<_> = page.cursor_offsets().collect();
        let parts: Vec<_> = offsets.windows(2).map(|p| &page.text[p[0]..p[1]]).collect();
        assert_eq!(parts, ["　", "　", "👨‍👩‍👦", "e\u{301}", "中"]);
        assert_eq!(page.source(0..offsets[2]), 0..0);
        assert_eq!(page.source(offsets[1]..offsets[3]), 0.."👨‍👩‍👦".len());
    }
}
