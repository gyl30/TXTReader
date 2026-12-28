use super::*;
use gpui::{Pixels, Point, TextLayout};

pub(super) enum Target {
    Body(Option<Range<usize>>),
    Bookmark(usize),
}

pub(super) struct Menu {
    pub at: Point<Pixels>,
    pub target: Target,
    pub revision: u64,
}

// Wrap boundaries point to the first glyph on the following visual line.
// Physical lines in GPUI omit the '\n', so advance one extra byte for each.
fn line_at(text: &TextLayout, y: Pixels) -> Option<Range<usize>> {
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

pub(super) struct Paragraphs {
    text: TrackedText,
    lines: Vec<(usize, TextLayout)>,
}

impl Paragraphs {
    pub fn layout(
        page: TrackedText,
        runs: Vec<(Range<usize>, HighlightStyle)>,
        screen: &Screen,
    ) -> (Rc<Self>, Div) {
        let mut column = div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(screen.paragraph_gap()));
        let mut lines = Vec::new();
        let mut start = 0;
        for part in page.text.split_inclusive('\n') {
            let paragraph = part.strip_suffix('\n').unwrap_or(part);
            let end = start + paragraph.len();
            let first = runs.partition_point(|(r, _)| r.end <= start);
            let highlights = runs[first..]
                .iter()
                .take_while(|(r, _)| r.start < end)
                .filter_map(|(r, style)| {
                    let range = r.start.max(start)..r.end.min(end);
                    (!range.is_empty()).then(|| (range.start - start..range.end - start, *style))
                });
            let text = StyledText::new(paragraph.to_owned()).with_highlights(highlights);
            lines.push((start, text.layout().clone()));
            column = column.child(
                div()
                    .w_full()
                    .flex_none()
                    .font_weight(gpui::FontWeight::LIGHT)
                    .when(
                        screen
                            .headings
                            .binary_search(&page.source(start..start).start)
                            .is_ok(),
                        |div| {
                            div.text_color(rgb(screen.heading_ink))
                                .font_weight(gpui::FontWeight::NORMAL)
                        },
                    )
                    .min_h(px(screen.line_height()))
                    .child(text),
            );
            start += part.len();
        }
        (Rc::new(Self { text: page, lines }), column)
    }

    pub fn visible_end(&self, bottom: Pixels) -> usize {
        for (offset, layout) in &self.lines {
            let available = bottom - layout.bounds().top();
            let count = (f32::from(available) / f32::from(layout.line_height()))
                .floor()
                .max(if *offset == 0 { 1. } else { 0. });
            let beyond = layout.bounds().top() + layout.line_height() * (count + 0.5);
            if let Some(line) = line_at(layout, beyond) {
                let end = offset + line.start;
                return self.text.source(end..end).start;
            }
        }
        let end = self.text.text.len();
        self.text.source(end..end).start
    }

    pub fn hit(&self, position: Point<Pixels>) -> usize {
        let i = self
            .lines
            .iter()
            .find(|(_, layout)| position.y < layout.bounds().bottom())
            .map_or(self.text.text.len(), |(offset, layout)| {
                offset + layout.index_for_position(position).unwrap_or_else(|i| i)
            });
        self.text.source(i..i).start
    }

    pub fn line(&self, y: Pixels) -> Option<Range<usize>> {
        let (offset, layout) = self
            .lines
            .iter()
            .find(|(_, layout)| y < layout.bounds().bottom())?;
        let range = line_at(layout, y)?;
        Some(self.text.source(offset + range.start..offset + range.end))
    }
}

impl Menu {
    pub fn view(
        &self,
        s: &Screen,
        window: &Window,
        copy: bool,
        cx: &mut Context<Reader>,
    ) -> impl IntoElement + use<> {
        let p = s.theme.reader_palette(s.paper, s.ink);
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
        if let Target::Bookmark(index) = self.target {
            return popup.child(button(
                s,
                "删除书签",
                Command::Send(Action::DeleteMarkAt(index)),
                cx,
            ));
        }
        if let Target::Body(Some(line)) = &self.target {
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
