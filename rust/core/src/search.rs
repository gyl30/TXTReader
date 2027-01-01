mod hits;

pub use hits::Hits;
use std::ops::Range;

#[derive(Default)]
pub struct Search {
    pub query: String,
    pub hits: Hits,
    pub selected: usize,
}

impl Search {
    pub fn find(text: &str, query: &str) -> Self {
        Self::find_while(text, query, |_, _| true).unwrap()
    }

    pub(crate) fn find_while(
        text: &str,
        query: &str,
        keep_searching: impl FnMut(&Hits, usize) -> bool,
    ) -> Option<Self> {
        let hits = Hits::find(text, query, keep_searching)?;
        Some(Self {
            query: query.into(),
            hits,
            selected: 0,
        })
    }

    /// Return the visible part of each indexed hit in absolute UTF-8 byte offsets.
    /// Page boundaries must not change which occurrence a repeated pattern belongs to.
    pub fn visible(&self, page: Range<usize>) -> impl Iterator<Item = (Range<usize>, bool)> + '_ {
        self.visible_where(page, |_| true)
    }

    /// Qt searches the original text but paints only complete matches in trimmed paragraphs.
    pub fn highlights<'a>(
        &'a self,
        text: &'a str,
        page: Range<usize>,
    ) -> impl Iterator<Item = (Range<usize>, bool)> + 'a {
        let page = if self.query.contains('\n') {
            0..0
        } else {
            page
        };
        let mut paragraphs = (!page.is_empty() && self.query.trim().len() != self.query.len())
            .then(|| {
                let reach = self.query.len().saturating_sub(1);
                let start = text.floor_char_boundary(page.start.saturating_sub(reach));
                let end = text.ceil_char_boundary(page.end.saturating_add(reach));
                crate::paragraph_ranges(text, start..end).peekable()
            });
        self.visible_where(page, move |hit| {
            let Some(lines) = &mut paragraphs else {
                return true;
            };
            while lines.next_if(|line| line.end <= hit.start).is_some() {}
            lines
                .peek()
                .is_some_and(|line| line.start <= hit.start && hit.end <= line.end)
        })
    }

    fn visible_where<'a>(
        &'a self,
        page: Range<usize>,
        mut include: impl FnMut(Range<usize>) -> bool + 'a,
    ) -> impl Iterator<Item = (Range<usize>, bool)> + 'a {
        let len = self.query.len();
        let earliest = page.start.saturating_sub(len.saturating_sub(1));
        self.hits
            .iter_from(earliest)
            .take_while(move |&(_, start)| start < page.end && page.start < page.end)
            .filter(move |&(_, start)| include(start..start + len))
            .map(move |(index, start)| {
                let bytes = start.max(page.start)..(start + len).min(page.end);
                (bytes, index == self.selected)
            })
    }

    pub fn position_label(&self) -> String {
        if self.hits.is_empty() {
            return String::new();
        }
        format!("{} / {}", self.selected + 1, self.hits.len())
    }

    pub fn active(&self) -> Option<usize> {
        self.hits.get(self.selected)
    }
}

pub fn excerpt(text: &str, offset: usize) -> String {
    excerpt_with_context(text, offset, 6).to_owned()
}

// Qt measures both the leading context and the full excerpt in UTF-16 units.
pub(crate) fn excerpt_with_context(text: &str, offset: usize, leading: usize) -> &str {
    const LENGTH: usize = 60;
    let offset = text.floor_char_boundary(offset);
    let mut start = offset;
    let mut units = 0;
    for (i, ch) in text[..offset].char_indices().rev() {
        if ch == '\n' || units == leading {
            break;
        }
        units += ch.len_utf16();
        if units > leading {
            // A split surrogate still occupies one slot in Qt's original window.
            units = leading;
            break;
        }
        start = i;
    }
    let mut end = offset;
    for ch in text[offset..].chars() {
        units += ch.len_utf16();
        if ch == '\n' || units > LENGTH {
            break;
        }
        end += ch.len_utf8();
    }
    text[start..end].trim()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_and_bookmark_excerpts_use_different_context() {
        let text = "第一行\n他握紧了手中的长剑　\n第三行";
        let offset = text.find("长剑").unwrap();
        let book = crate::jobs::Document::from(crate::book::Book {
            text: text.into(),
            encoding: "UTF-8",
            chapters: crate::book::chapters(text, "").unwrap(),
        });
        assert_eq!(book.bookmark_label(offset), "[全文]\n长剑");
        assert_eq!(excerpt(text, offset), "握紧了手中的长剑");
        assert_eq!(excerpt(text, "第一行\n".len()), "他握紧了手中的长剑");
    }

    #[test]
    fn excerpts_clip_to_the_qt_utf16_window_before_trimming() {
        let text = format!("　{}🌊尾", "甲".repeat(58));
        assert_eq!(excerpt(&text, 0), "甲".repeat(58));
        let text = format!("🌊甲乙丙丁戊{}", "月".repeat(60));
        assert_eq!(
            excerpt(&text, text.find('月').unwrap()),
            format!("甲乙丙丁戊{}", "月".repeat(54))
        );
        assert_eq!(excerpt(&(" ".repeat(60) + "尾"), 0), "");
    }

    #[test]
    fn excerpts_bound_stale_byte_offsets_before_reading_context() {
        let text = "第一行\n月光照到窗台🌙";
        assert_eq!(excerpt(text, usize::MAX), "照到窗台🌙");
        assert_eq!(
            excerpt(text, text.find('🌙').unwrap() + 1),
            "月光照到窗台🌙"
        );
        assert_eq!(excerpt("", 1), "");
    }

    #[test]
    fn highlights_only_include_matches_inside_trimmed_paragraphs() {
        let text = "　月亮\n天　月亮\n月亮 \n月亮 星\n\n月亮";
        let mut search = Search::find(text, "　月亮");
        assert_eq!(search.hits.len(), 2);
        search.selected = 1;
        let at = text.rfind("　月亮").unwrap();
        let end = at + "　月亮".len();
        assert_eq!(
            search.highlights(text, "　".len()..end).collect::<Vec<_>>(),
            [(at..end, true)]
        );
        assert_eq!(
            search
                .highlights(text, at + "　".len()..end - "亮".len())
                .collect::<Vec<_>>(),
            [(at + "　".len()..end - "亮".len(), true)]
        );

        let search = Search::find(text, "月亮 ");
        let at = text.rfind("月亮 ").unwrap();
        assert_eq!(
            search
                .highlights(text, 0..at + "月亮".len())
                .collect::<Vec<_>>(),
            [(at..at + "月亮".len(), false)]
        );
        for query in ["亮\n天", "星\n\n月", "\n", "　月亮\n"] {
            let search = Search::find(text, query);
            assert!(!search.hits.is_empty());
            assert_eq!(
                search.highlights(text, 0..text.len()).count(),
                0,
                "{query:?}"
            );
        }
    }

    #[test]
    fn page_edges_clip_utf8_hits_without_restarting_the_search() {
        let mut search = Search::find("月月月月月", "月月");
        search.selected = 1;
        assert_eq!(
            search.visible(3..9).collect::<Vec<_>>(),
            [(3..6, false), (6..9, true)]
        );
        assert_eq!(search.visible(9..15).collect::<Vec<_>>(), [(9..12, true)]);
        assert_eq!(search.visible(0..6).collect::<Vec<_>>(), [(0..6, false)]);
        assert_eq!(search.visible(3..3).count(), 0);
        assert_eq!(search.visible(12..15).count(), 0);
    }

    #[test]
    fn cancelled_search_discards_dense_and_empty_partial_results() {
        let text = "月".repeat(100_000);
        assert!(Search::find_while("短文", &text, |_, _| false).is_none());
        for query in ["月", "无"] {
            let mut active = true;
            let search = Search::find_while(&text, query, |_, _| std::mem::take(&mut active));
            assert!(search.is_none());
        }
    }

    #[test]
    fn dense_hits_keep_utf8_offsets_across_chunk_boundaries() {
        for query in ["a", "é", "山", "𠮷", "aa", "aba", "🌙🌙"] {
            let text = query.repeat(150_000) + "河" + &query.repeat(100);
            let search = Search::find(&text, query);
            let expected = text.match_indices(query).map(|(offset, _)| offset);
            assert!(search.hits.iter_from(0).map(|(_, at)| at).eq(expected));
            assert_eq!(search.hits.get(search.hits.len() - 1), text.rfind(query));
        }
    }

    #[test]
    fn dense_short_queries_keep_non_overlapping_offsets_across_runs_and_gaps() {
        let mut text = "aabaaé".repeat(12_000);
        for run in 1..=130 {
            text.extend(std::iter::repeat_n('a', run));
            text.push_str("b🌊é");
        }
        text.push_str(&"abé".repeat(20_000));
        text.push_str(&"河".repeat(30_000));
        text.push_str(&"aaabé".repeat(16_385));
        for query in ["a", "aa", "ab", "ba", "é"] {
            let search = Search::find(&text, query);
            let expected: Vec<_> = text.match_indices(query).map(|(at, _)| at).collect();
            assert_eq!(search.hits.len(), expected.len());
            assert!(
                search
                    .hits
                    .iter_from(0)
                    .eq(expected.iter().copied().enumerate())
            );
            for (i, &at) in expected.iter().enumerate().step_by(97) {
                assert_eq!(search.hits.get(i), Some(at));
                assert_eq!(search.hits.iter_from(at).next(), Some((i, at)));
            }
        }
    }

    #[test]
    fn navigation_and_highlights_follow_changes_in_hit_density() {
        let text =
            "河".repeat(30_000) + "月" + &"江月".repeat(40_000) + &"山".repeat(30_000) + "月🌊月";
        let search = Search::find(&text, "月");
        let expected: Vec<_> = text.match_indices('月').map(|(i, _)| i).collect();
        assert_eq!(search.hits.len(), expected.len());
        for (i, &offset) in expected.iter().enumerate().rev() {
            assert_eq!(search.hits.get(i), Some(offset));
        }
        for &start in expected.iter().step_by(127) {
            let end = (start + 91).min(text.len());
            let first = expected.partition_point(|&i| i < start);
            assert!(
                search
                    .visible(start..end)
                    .map(|(r, _)| r.start)
                    .eq(expected[first..].iter().copied().take_while(|&i| i < end))
            );
        }
    }

    #[test]
    fn large_search_preserves_non_overlapping_utf8_matches() {
        let text = "月".repeat(21_847)
            + "🌊沿岸"
            + &"月".repeat(100_001)
            + "🌙月亮"
            + &"山".repeat(48_000)
            + "月月🌊沿岸月月月";
        for query in [
            "🌊沿岸",
            "月月",
            "月月月",
            "月🌙",
            "🌙月亮",
            &"月".repeat(32_769),
            &"月".repeat(200_000),
        ] {
            let search = Search::find(&text, query);
            let expected = text.match_indices(query).map(|(i, _)| i);
            assert!(
                search
                    .visible(0..text.len())
                    .map(|(range, _)| range.start)
                    .eq(expected)
            );
        }
    }
}
