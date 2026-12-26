use super::*;
use gpui::{Pixels, Point, TextLayout};

pub(super) struct Menu {
    pub at: Point<Pixels>,
    pub line: Option<Range<usize>>,
    pub revision: u64,
}

// Wrap boundaries point to the first glyph on the following visual line.
// Physical lines in GPUI omit the '\n', so advance one extra byte for each.
pub(super) fn line_at(text: &TextLayout, y: Pixels) -> Option<Range<usize>> {
    let offset = y - text.bounds().top();
    if offset < px(0.) {
        return None;
    }
    let mut row = (f32::from(offset) / f32::from(text.line_height())) as usize;
    let mut start = 0;
    for line in text.line_layouts() {
        let breaks = line.wrap_boundaries();
        if row <= breaks.len() {
            let byte = |i: usize| {
                let b = breaks[i];
                line.runs()[b.run_ix].glyphs[b.glyph_ix].index
            };
            let from = if row == 0 { 0 } else { byte(row - 1) };
            let to = if row == breaks.len() {
                line.len()
            } else {
                byte(row)
            };
            return Some(start + from..start + to);
        }
        row -= breaks.len() + 1;
        start += line.len() + 1;
    }
    None
}

impl Menu {
    pub fn view(
        &self,
        s: &Screen,
        window: &Window,
        copy: bool,
        cx: &mut Context<Reader>,
    ) -> impl IntoElement + use<> {
        let p = s.theme.palette();
        let size = window.viewport_size();
        let popup = div()
            .id("reading-menu")
            .absolute()
            .occlude()
            .p_1()
            .gap_1()
            .top(self.at.y.min(size.height - px(128.)).max(px(0.)))
            .left(self.at.x.min(size.width - px(152.)).max(px(0.)))
            .flex()
            .flex_col()
            .w(px(136.))
            .bg(rgb(p.base))
            .border_1()
            .border_color(rgb(p.border))
            .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                this.menu = None;
                cx.notify();
            }));
        let mut items = div().flex().flex_col().gap_1();
        if let Some(line) = &self.line {
            let marked = txtreader_core::history::bookmark_slot(&s.bookmarks, line.clone()).is_ok();
            items = items.child(button(
                s,
                if marked {
                    "删除书签"
                } else {
                    "添加书签"
                },
                Command::Send(Action::ToggleMarkAt {
                    line: line.clone(),
                    revision: self.revision,
                }),
                cx,
            ));
        }
        items = items.child(button(
            s,
            "书签列表",
            Command::Send(Action::Tab(Tab::Marks)),
            cx,
        ));
        if copy {
            items = items.child(button(s, "复制", Command::Copy, cx));
        }
        popup.child(items)
    }
}
