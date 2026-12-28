//! Keep highlight and selection coordinates in Makepad's laid-out text, including soft wraps.
use super::color;
use makepad_widgets::{
    makepad_draw::text::{
        color::Color,
        layouter::{LaidoutRow, LaidoutText},
        selection::{Cursor, CursorPosition, Selection},
    },
    *,
};
use std::{ops::Range, rc::Rc, sync::Arc};
use txtreader_core::{Screen, tracking::TrackedText};

#[derive(Live, LiveHook, Widget)]
pub struct ReadingText {
    #[walk]
    walk: Walk,
    #[redraw]
    #[live]
    draw_text: DrawText,
    #[live]
    mark: DrawColor,
    #[rust]
    area: Area,
    #[rust]
    text: Arc<str>,
    #[rust]
    tracked: TrackedText,
    #[rust]
    letter_spacing: f32,
    #[rust]
    line_height: f32,
    #[rust]
    scroll_y: f32,
    #[rust]
    font_family: String,
    #[rust]
    revision: u64,
    #[rust]
    visible: Option<txtreader_core::VisiblePage>,
    #[rust]
    max_width: f32,
    #[rust]
    hits: Arc<[Range<usize>]>,
    #[rust]
    active: Option<usize>,
    #[rust]
    ink: u32,
    #[rust]
    heading_ink: u32,
    #[rust]
    headings: Arc<[usize]>,
    #[rust]
    heading_space: f32,
    #[rust]
    paragraph_gap: f32,
    #[rust]
    foreground: u32,
    #[rust]
    background: u32,
    #[rust]
    tint: u32,
    #[rust]
    layout: Option<Rc<LaidoutText>>,
    #[rust]
    layout_width: f32,
    #[rust]
    selection: Selection,
}

fn glyph_color(value: u32) -> Color {
    let [_, r, g, b] = value.to_be_bytes();
    Color::new(r, g, b, 255)
}

impl ReadingText {
    pub fn update(&mut self, page: &Screen) {
        self.visible = Some(page.visible.clone());
        self.max_width = page.width;
        let size = page.font_size * 0.75;
        let line_height = page.line_height();
        self.scroll_y = page.scroll_y;
        let style = &mut self.draw_text.text_style;
        if self.revision != page.body_revision
            || !Arc::ptr_eq(&self.text, &page.body)
            || style.font_size != size
            || self.letter_spacing != page.letter_spacing
        {
            self.revision = page.body_revision;
            self.text.clone_from(&page.body);
            self.letter_spacing = page.letter_spacing;
            self.tracked = TrackedText::for_screen(page);
            self.headings.clone_from(&page.headings);
            self.selection = Selection::default();
            self.layout = None;
        }
        if style.font_size != size
            || self.font_family != page.font_family
            || self.line_height != line_height
            || self.ink != page.ink
            || self.heading_ink != page.heading_ink
            || self.heading_space != page.heading_space()
            || self.foreground != page.match_fg
            || self.active != page.active_hit
            || !Arc::ptr_eq(&self.hits, &page.highlights)
        {
            self.layout = None;
            self.font_family.clone_from(&page.font_family);
            self.hits.clone_from(&page.highlights);
            self.active = page.active_hit;
            self.ink = page.ink;
            self.heading_ink = page.heading_ink;
            self.heading_space = page.heading_space();
            self.paragraph_gap = page.paragraph_gap();
            self.foreground = page.match_fg;
            style.font_size = size;
            self.line_height = line_height;
        }
        self.background = page.match_bg;
        self.tint = page.match_tint;
    }

    pub fn selected_text(&self) -> Option<&str> {
        let range = self
            .tracked
            .source(self.selection.start().index..self.selection.end().index);
        self.text.get(range).filter(|text| !text.is_empty())
    }

    fn row_bottom(&self, row: &LaidoutRow) -> f32 {
        row.origin_in_lpxs.y
            + (self.line_height - row.ascender_in_lpxs - row.descender_in_lpxs) * 0.5
    }

    fn row_at(&self, layout: &LaidoutText, y: f32) -> usize {
        layout.rows.partition_point(|row| self.row_bottom(row) <= y)
    }

    pub fn line_at(&self, cx: &Cx, point: DVec2) -> Option<Range<usize>> {
        let layout = self.layout.as_ref()?;
        let area = self.area.rect(cx);
        if layout.rows.is_empty() || !area.contains(point) {
            return None;
        }
        let y = (point.y - area.pos.y) as f32;
        let row = layout.rows.get(self.row_at(layout, y))?;
        if y < self.row_bottom(row) - self.line_height {
            return None;
        }
        let line = self
            .tracked
            .source(row.text.start_in_parent()..row.text.end_in_parent());
        let text = self.text.get(line.clone())?.trim_end_matches('\n');
        (line.start < self.text.len()).then_some(line.start..line.start + text.len())
    }

    fn layout(&mut self, cx: &mut Cx, width: f32) -> Rc<LaidoutText> {
        if width == self.layout_width
            && let Some(layout) = &self.layout
        {
            return layout.clone();
        }
        let mut layout = super::fonts::layout(
            cx,
            &self.draw_text,
            &self.font_family,
            &self.tracked,
            &self.headings,
            width,
        );
        let placed = Rc::make_mut(&mut layout);
        let mut top = self.heading_space;
        for row in &mut placed.rows {
            row.origin_in_lpxs.y =
                top + (self.line_height + row.ascender_in_lpxs + row.descender_in_lpxs) * 0.5;
            top += self.line_height;
            if row.newline {
                top += self.paragraph_gap;
            }
        }
        placed.size_in_lpxs.height = top;
        let hit = self
            .hits
            .iter()
            .find(|r| Some(r.start) == self.active)
            .map(|hit| self.tracked.display(hit.clone()));
        if hit.is_some() || self.ink != self.heading_ink {
            let mut heading = false;
            for row in &mut placed.rows {
                let at = row.text.start_in_parent();
                if at == 0 || self.tracked.text.as_bytes()[at - 1] == b'\n' {
                    heading = self
                        .headings
                        .binary_search(&self.tracked.source(at..at).start)
                        .is_ok();
                }
                for glyph in &mut row.glyphs {
                    let byte = row.text.start_in_parent() + glyph.cluster;
                    glyph.color = Some(glyph_color(
                        if hit.as_ref().is_some_and(|h| h.contains(&byte)) {
                            self.foreground
                        } else if heading {
                            self.heading_ink
                        } else {
                            self.ink
                        },
                    ));
                }
            }
        }
        self.layout_width = width;
        self.layout = Some(layout.clone());
        layout
    }
}

impl Widget for ReadingText {
    fn draw_walk(&mut self, cx: &mut Cx2d, _: &mut Scope, mut walk: Walk) -> DrawStep {
        let viewport_height = cx.turtle().height_left() as f32;
        walk.width = Size::Fixed(cx.turtle().width_left().min(f64::from(self.max_width)));
        walk.margin.top -= f64::from(self.scroll_y);
        cx.begin_turtle(walk, Layout::default());
        let width = cx.turtle().width_left().max(1.) as f32;
        let layout = self.layout(cx, width);
        if let Some(visible) = &self.visible
            && viewport_height > 0.
        {
            let count = self.row_at(&layout, viewport_height).max(1);
            let end = layout.rows.get(count).map_or(self.text.len(), |row| {
                let start = row.text.start_in_parent();
                self.tracked.source(start..start).start
            });
            visible.report(end);
        }
        let origin = cx.turtle().pos();
        let mut fill = |selection, bg| {
            self.mark.color = bg;
            for area in layout.selection_rects_in_lpxs(selection) {
                self.mark.draw_abs(
                    cx,
                    Rect {
                        pos: origin + dvec2(area.origin.x as f64, area.origin.y as f64),
                        size: dvec2(area.size.width as f64, area.size.height as f64),
                    },
                );
            }
        };
        for range in self.hits.iter() {
            let bg = if Some(range.start) == self.active {
                self.background
            } else {
                self.tint
            };
            let range = self.tracked.display(range.clone());
            fill(
                Selection {
                    anchor: Cursor {
                        index: range.start,
                        prefer_next_row: true,
                    },
                    cursor: Cursor {
                        index: range.end,
                        prefer_next_row: false,
                    },
                },
                color(bg),
            );
        }
        if self.selection.start().index != self.selection.end().index {
            let mut bg = color(self.background);
            bg.w = 0.35;
            fill(self.selection, bg);
        }
        self.draw_text.color = color(self.ink);
        self.draw_text.draw_walk_laidout(cx, Walk::fit(), &layout);
        cx.end_turtle_with_area(&mut self.area);
        DrawStep::done()
    }

    fn handle_event(&mut self, cx: &mut Cx, event: &Event, _: &mut Scope) {
        let Some(layout) = &self.layout else { return };
        if layout.rows.is_empty() {
            return;
        }
        let origin = self.area.rect(cx).pos;
        let cursor = |abs: DVec2| {
            let p = abs - origin;
            layout.position_to_cursor(CursorPosition {
                row_index: self.row_at(layout, p.y as f32).min(layout.rows.len() - 1),
                x_in_lpxs: p.x as f32,
            })
        };
        match event.hits(cx, self.area) {
            Hit::FingerDown(e) if e.device.is_primary_hit() => {
                cx.set_key_focus(self.area);
                let anchor = cursor(e.abs);
                self.selection = Selection {
                    anchor,
                    cursor: anchor,
                };
            }
            Hit::FingerMove(e) if e.device.is_primary_hit() => {
                self.selection.cursor = cursor(e.abs)
            }
            Hit::KeyDown(e) if e.key_code == KeyCode::KeyA && e.modifiers.is_primary() => {
                self.selection = Selection::default();
                self.selection.cursor.index = self.tracked.text.len();
            }
            Hit::TextCopy(event) => {
                if let Some(text) = self.selected_text() {
                    *event.response.borrow_mut() = Some(text.to_owned());
                }
                return;
            }
            _ => return,
        }
        self.redraw(cx);
    }
}
