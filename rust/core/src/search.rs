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
        .trim_start()
        .chars()
        .take(45)
        .map(|c| if c == '\n' { ' ' } else { c })
        .collect()
}
