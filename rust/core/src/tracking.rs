//! Layout fallback for controls without a letter-spacing property.
//! Only the display string contains extra spacing. Byte offsets in the book,
//! highlights, clipboard and saved positions always refer to the source.

use std::ops::Range;
use unicode_segmentation::UnicodeSegmentation;

#[derive(Default)]
pub struct TrackedText {
    pub text: String,
    // Original offset and display offset immediately after each inserted gap.
    gaps: Vec<(usize, usize)>,
}

impl TrackedText {
    pub fn new(body: &str, font_size: f32, letter_spacing: f32) -> Self {
        Self::layout(body, font_size, letter_spacing, None)
    }

    pub fn for_screen(screen: &crate::Screen) -> Self {
        Self::for_page(screen, screen.letter_spacing)
    }

    pub fn for_page(screen: &crate::Screen, letter_spacing: f32) -> Self {
        Self::layout(
            &screen.body,
            screen.font_size,
            letter_spacing,
            screen.loaded.then_some(screen),
        )
    }

    fn layout(
        body: &str,
        font_size: f32,
        letter_spacing: f32,
        page: Option<&crate::Screen>,
    ) -> Self {
        if (letter_spacing <= 0. && page.is_none()) || !font_size.is_normal() || font_size < 1. {
            return Self {
                text: body.to_owned(),
                gaps: Vec::new(),
            };
        }
        // A hair space is approximately 1/10 em. Carry the rounding error to
        // the next gap so fractional spacing also works at large font sizes.
        let advance = (10. * letter_spacing / font_size).clamp(0., 10.);
        let mut result = Self {
            text: String::with_capacity(body.len()),
            gaps: Vec::new(),
        };
        let mut start = 0;
        for paragraph in body.split_inclusive('\n') {
            if page.is_some_and(|s| start != 0 || s.indent)
                && !paragraph.starts_with(|c: char| c.is_whitespace() || c.is_control())
            {
                result.text.push_str("　　");
                result.gaps.push((start, result.text.len()));
            }
            if advance == 0. {
                result.text.push_str(paragraph);
            } else {
                result.append_spaced(paragraph, start, advance);
            }
            start += paragraph.len();
        }
        result
    }

    fn append_spaced(&mut self, paragraph: &str, start: usize, advance: f32) {
        let mut previous = false;
        let mut carry = 0.5;
        for (offset, cluster) in paragraph.grapheme_indices(true) {
            let visible = !cluster.chars().any(char::is_control);
            if previous && visible {
                carry += advance;
                let count = carry as usize;
                carry -= count as f32;
                if count > 0 {
                    self.text.extend(std::iter::repeat_n('\u{200a}', count));
                    self.gaps.push((start + offset, self.text.len()));
                }
            } else {
                carry = 0.5;
            }
            self.text.push_str(cluster);
            previous = visible;
        }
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

    /// Find the longest prefix that fits one row in a drawing API without
    /// hit testing. Work in graphemes so even a narrow page makes progress.
    pub fn row_end(&self, line: Range<usize>, mut fits: impl FnMut(&str) -> bool) -> usize {
        let Some(text) = self.text.get(line.clone()) else {
            return line.start;
        };
        if text.is_empty() {
            return line.start;
        }
        let mut ends = text
            .grapheme_indices(true)
            .filter_map(|(i, _)| {
                let at = line.start + i;
                let n = self.gaps.partition_point(|&(_, end)| end < at);
                let inserted = if n == 0 {
                    0
                } else {
                    self.gaps[n - 1].1 - self.gaps[n - 1].0
                };
                if i > 0
                    && self.gaps.get(n).is_none_or(|&(source, end)| {
                        let gap_start = source + inserted;
                        at < gap_start || (at == end && line.start < gap_start)
                    })
                {
                    Some(i)
                } else {
                    None
                }
            })
            .chain([text.len()]);
        let mut candidates = Vec::new();
        let mut tested = 0;
        loop {
            candidates.extend(ends.by_ref().take((tested * 2).max(64)));
            let end = *candidates.last().expect("nonempty row");
            if fits(&text[..end]) {
                if end == text.len() {
                    return line.end;
                }
                tested = candidates.len();
            } else {
                let n = tested + candidates[tested..].partition_point(|&end| fits(&text[..end]));
                return line.start + candidates[n.saturating_sub(1)];
            }
        }
    }

    /// Converts a logical line and UTF-8 column from a text editor to a
    /// display offset. Soft wraps do not increment the logical line.
    pub fn offset(&self, line: usize, column: usize) -> Option<usize> {
        let start = if line == 0 {
            0
        } else {
            self.text.match_indices('\n').nth(line - 1)?.0 + 1
        };
        let end = start.checked_add(column)?;
        self.text
            .get(start..end)
            .filter(|s| !s.contains('\n'))
            .map(|_| end)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offsets_round_trip_even_when_text_contains_real_hair_spaces() {
        let body = "A\u{200a}好\n\n👨‍👩‍👦e\u{301}z";
        for spacing in [0., 0.5, 3., 12.] {
            let page = TrackedText::new(body, 16., spacing);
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
            assert!(page.text.contains("好\n\n👨"));
            assert_eq!(page.offset(2, 0), page.text.find('👨'));
            assert_eq!(page.offset(3, 0), None);
        }
    }

    #[test]
    fn wrapping_observes_graphemes_and_progresses_past_wide_clusters() {
        let page = TrackedText::new("👨‍👩‍👦e\u{301}中", 16., 4.);
        let end = page.row_end(0..page.text.len(), |_| false);
        assert_eq!(page.source(0..end), 0.."👨‍👩‍👦".len());
        let last = page.row_end(end..page.text.len(), |_| true);
        assert_eq!(last, page.text.len());
        let long = TrackedText::new(&"a".repeat(200), 16., 0.);
        assert_eq!(long.row_end(0..200, |s| s.len() <= 111), 111);
    }

    #[test]
    fn a_partial_selection_in_a_synthetic_gap_copies_nothing() {
        let page = TrackedText::new("甲乙", 12., 6.);
        let end = page.text.find('乙').unwrap();
        assert_eq!(page.source(3..end - 3), 3..3);
        assert_eq!(page.source(6..page.text.len()), 3..6);
        assert_eq!(page.display(0..3), 0..3);
    }
}
