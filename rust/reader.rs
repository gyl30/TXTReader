#[cfg(test)]
use crate::book::Book;
use crate::viewport::Viewport;
use txtreader_core::jobs::Document;
pub use txtreader_core::search::{Search, excerpt};

pub struct Reader {
    pub book: Document,
    pub view: Viewport,
    pub search: Search,
    pub scrolling: bool,
}

impl Reader {
    #[cfg(test)]
    pub fn new(book: Book, position: usize) -> Self {
        let view = Viewport::new(&book.text, 0);
        Self::restore(book.into(), view, position)
    }

    pub fn restore(book: Document, mut view: Viewport, position: usize) -> Self {
        view.jump(book.text.floor_char_boundary(position));
        Self {
            view,
            book,
            search: Search::default(),
            scrolling: false,
        }
    }

    pub fn chapter(&self) -> usize {
        self.book.chapter_at(self.view.position())
    }

    pub fn change_chapter(&mut self, delta: isize) {
        if let Some(index) = txtreader_core::commands::chapter_target(
            self.chapter(),
            delta,
            self.book.chapters.len(),
        ) {
            self.view.jump(self.book.chapters[index].offset);
        }
    }

    pub fn select_match(&mut self, index: usize) {
        if let Some(offset) = self.search.hits.get(index) {
            self.search.selected = index;
            self.view.center_on(offset);
        }
    }

    pub fn next_match(&mut self, backwards: bool) {
        if !self.search.hits.is_empty() {
            let count = self.search.hits.len();
            let step = if backwards { count - 1 } else { 1 };
            self.select_match((self.search.selected + step) % count);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_wraps_in_both_directions_and_skips_empty_queries() {
        let text = "开头😀山水\n再见山水";
        let book = Book {
            text: text.into(),
            encoding: "UTF-8",
            chapters: crate::book::chapters(text, "").unwrap(),
        };
        let mut reader = Reader::new(book, 0);
        reader.search = Search::find(text, "山水");
        reader.next_match(true);
        assert_eq!(reader.search.active(), Some("开头😀山水\n再见".len()));
        reader.next_match(false);
        assert_eq!(reader.search.active(), Some("开头😀".len()));
        assert!(Search::find(text, "").hits.is_empty());
        assert_eq!(Search::find(text, "没有").active(), None);
    }
}
