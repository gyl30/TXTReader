use super::Reader;
use gpui::{Bounds, Context, EntityInputHandler, Pixels, Point, UTF16Selection, Window};
use std::ops::Range;

// GPUI's IME protocol uses UTF-16 offsets. Only convert at the String boundary.
#[derive(Default)]
pub(super) struct Editor {
    pub text: String,
    selection: Range<usize>,
    marked: Option<Range<usize>>,
}

impl Editor {
    pub fn start(&mut self, text: String) {
        self.text = text;
        self.marked = None;
        self.select_all();
    }
    pub fn composing(&self) -> bool {
        self.marked.is_some()
    }
    pub fn select_all(&mut self) {
        self.selection = 0..self.text.encode_utf16().count();
    }
    fn byte(&self, offset: usize) -> usize {
        let mut units = 0;
        for (index, c) in self.text.char_indices() {
            units += c.len_utf16();
            if units > offset {
                return index;
            }
        }
        self.text.len()
    }
    fn bytes(&self, range: Range<usize>) -> Range<usize> {
        self.byte(range.start)..self.byte(range.end.max(range.start))
    }
    pub fn selected(&self) -> String {
        self.text[self.bytes(self.selection.clone())].to_owned()
    }
    pub fn replace(&mut self, range: Option<Range<usize>>, s: &str) -> Range<usize> {
        let range = range
            .or(self.marked.take())
            .unwrap_or_else(|| self.selection.clone());
        let bytes = self.bytes(range);
        let start = self.text[..bytes.start].encode_utf16().count();
        let plain = s.replace(['\r', '\n'], " ");
        let end = start + plain.encode_utf16().count();
        self.text.replace_range(bytes, &plain);
        self.selection = end..end;
        start..end
    }
    pub fn move_cursor(&mut self, left: bool, delete: bool) {
        if !delete || self.selection.is_empty() {
            let bytes = self.bytes(self.selection.clone());
            if left {
                if let Some(c) = self.text[..bytes.start].chars().next_back() {
                    self.selection.start = self.selection.start.saturating_sub(c.len_utf16());
                }
                if !delete {
                    self.selection.end = self.selection.start;
                }
            } else {
                if let Some(c) = self.text[bytes.end..].chars().next() {
                    self.selection.end += c.len_utf16();
                }
                if !delete {
                    self.selection.start = self.selection.end;
                }
            }
        }
        if delete {
            self.replace(None, "");
        }
    }
    pub fn display(&self) -> String {
        let range = self.bytes(self.selection.clone());
        let mut displayed = self.text.clone();
        if range.is_empty() {
            displayed.insert(range.start, '│');
        } else {
            displayed.insert(range.end, '】');
            displayed.insert(range.start, '【');
        }
        displayed
    }
}

impl EntityInputHandler for Reader {
    fn text_for_range(
        &mut self,
        range: Range<usize>,
        adjusted: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let bytes = self.editor.bytes(range);
        let start = self.editor.text[..bytes.start].encode_utf16().count();
        let text = self.editor.text[bytes].to_owned();
        *adjusted = Some(start..start + text.encode_utf16().count());
        Some(text)
    }
    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: self.editor.selection.clone(),
            reversed: false,
        })
    }
    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.editor.marked.clone()
    }
    fn unmark_text(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.editor.marked = None;
        cx.notify();
    }
    fn replace_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let had_input = !self.editor.text.is_empty();
        self.editor.replace(range, text);
        self.clear_empty_query(had_input);
        cx.notify();
    }
    fn replace_and_mark_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        selection: Option<Range<usize>>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mark = self.editor.replace(range, text);
        if let Some(s) = selection {
            self.editor.selection =
                (mark.start + s.start).min(mark.end)..(mark.start + s.end).min(mark.end);
        }
        self.editor.marked = Some(mark);
        cx.notify();
    }
    fn bounds_for_range(
        &mut self,
        _: Range<usize>,
        bounds: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        Some(bounds)
    }
    fn character_index_for_point(
        &mut self,
        _: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        Some(self.editor.selection.end)
    }
}

#[cfg(test)]
mod tests {
    use super::Editor;

    #[test]
    fn ime_replaces_marked_utf16_range_including_supplementary_characters() {
        let mut edit = Editor::default();
        edit.start("远📚山".into());
        let range = edit.replace(Some(1..3), "ji");
        edit.marked = Some(range);
        assert_eq!(edit.replace(None, "集"), 1..2);
        assert_eq!(edit.text, "远集山");
        assert_eq!(edit.selection, 2..2);
    }

    #[test]
    fn backspace_and_delete_leave_utf8_boundaries_intact() {
        let mut edit = Editor::default();
        edit.replace(None, "汉📚文");
        edit.move_cursor(true, false);
        edit.move_cursor(true, true);
        assert_eq!(edit.text, "汉文");
        edit.move_cursor(false, true);
        assert_eq!(edit.text, "汉");
    }
}
