use std::ops::Range;

#[derive(Default)]
pub struct Search {
    pub query: String,
    pub hits: Vec<usize>,
    pub selected: usize,
    pub truncated: bool,
}

impl Search {
    pub fn find(text: &str, query: &str) -> Self {
        const LIMIT: usize = 100_000;
        if query.is_empty() {
            return Self::default();
        }
        let mut matches = text.match_indices(query).map(|(offset, _)| offset);
        let hits = matches.by_ref().take(LIMIT).collect();
        Self {
            query: query.into(),
            hits,
            selected: 0,
            truncated: matches.next().is_some(),
        }
    }

    /// Return the visible part of each indexed hit in absolute UTF-8 byte offsets.
    /// Page boundaries must not change which occurrence a repeated pattern belongs to.
    pub fn visible(&self, page: Range<usize>) -> impl Iterator<Item = (Range<usize>, bool)> + '_ {
        let len = self.query.len();
        let first = self
            .hits
            .partition_point(|&start| start + len <= page.start);
        self.hits[first..]
            .iter()
            .take_while(move |&&start| start < page.end && page.start < page.end)
            .enumerate()
            .map(move |(index, &start)| {
                let bytes = start.max(page.start)..(start + len).min(page.end);
                (bytes, first + index == self.selected)
            })
    }

    pub fn position_label(&self) -> String {
        let current = if self.hits.is_empty() {
            0
        } else {
            self.selected + 1
        };
        format!(
            "{current} / {}{}",
            self.hits.len(),
            if self.truncated { "+" } else { "" }
        )
    }

    pub fn active(&self) -> Option<usize> {
        self.hits.get(self.selected).copied()
    }
}

pub fn excerpt(text: &str, offset: usize) -> String {
    let start = text[..offset]
        .char_indices()
        .rev()
        .take(8)
        .take_while(|(_, c)| *c != '\n')
        .last()
        .map_or(offset, |(i, _)| i);
    text[start..]
        .lines()
        .next()
        .unwrap_or_default()
        .trim()
        .chars()
        .take(45)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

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
