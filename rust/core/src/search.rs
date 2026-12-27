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
        if query.is_empty() {
            return Self::default();
        }
        Self {
            query: query.into(),
            hits: Hits::find(text, query),
            selected: 0,
        }
    }

    /// Return the visible part of each indexed hit in absolute UTF-8 byte offsets.
    /// Page boundaries must not change which occurrence a repeated pattern belongs to.
    pub fn visible(&self, page: Range<usize>) -> impl Iterator<Item = (Range<usize>, bool)> + '_ {
        let len = self.query.len();
        let earliest = page.start.saturating_sub(len.saturating_sub(1));
        self.hits
            .iter_from(earliest)
            .take_while(move |&(_, start)| start < page.end && page.start < page.end)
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
        assert_eq!(book.bookmark_label(offset), "[全文] · 长剑");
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
}
