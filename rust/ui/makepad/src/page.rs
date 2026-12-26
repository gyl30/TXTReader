//! Keep highlight and selection coordinates in Makepad's laid-out text, including soft wraps.
use super::color;
use makepad_widgets::{
    makepad_draw::text::{
        color::Color,
        geom::Point,
        layouter::LaidoutText,
        selection::{Cursor, Selection},
    },
    *,
};
use std::{ops::Range, rc::Rc};
use txtreader_core::Screen;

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
    text: String,
    #[rust]
    hits: Vec<Range<usize>>,
    #[rust]
    active: Option<usize>,
    #[rust]
    ink: u32,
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
        let size = page.font_size * 0.75;
        // The font's native ascent and descent total 1.2 em.
        let spacing = page.line_spacing / 1.2;
        let style = &mut self.draw_text.text_style;
        if self.text != page.body {
            self.text.clone_from(&page.body);
            self.selection = Selection::default();
            self.layout = None;
        }
        if style.font_size != size
            || style.line_spacing != spacing
            || self.ink != page.ink
            || self.foreground != page.match_fg
            || self.active != page.active_hit
            || self.hits != page.highlights
        {
            self.layout = None;
            self.hits.clone_from(&page.highlights);
            self.active = page.active_hit;
            self.ink = page.ink;
            self.foreground = page.match_fg;
            style.font_size = size;
            style.line_spacing = spacing;
        }
        self.background = page.match_bg;
        self.tint = page.match_tint;
    }

    fn layout(&mut self, cx: &mut Cx, width: f32) -> Rc<LaidoutText> {
        if width == self.layout_width
            && let Some(layout) = &self.layout
        {
            return layout.clone();
        }
        let mut layout =
            self.draw_text
                .layout(cx, 0., 0., Some(width), true, Align::default(), &self.text);
        if let Some(hit) = self.hits.iter().find(|r| Some(r.start) == self.active) {
            for row in &mut Rc::make_mut(&mut layout).rows {
                for glyph in &mut row.glyphs {
                    let byte = row.text.start_in_parent() + glyph.cluster;
                    glyph.color = Some(glyph_color(if hit.contains(&byte) {
                        self.foreground
                    } else {
                        self.ink
                    }));
                }
            }
        }
        self.layout_width = width;
        self.layout = Some(layout.clone());
        layout
    }
}

impl Widget for ReadingText {
    fn draw_walk(&mut self, cx: &mut Cx2d, _: &mut Scope, walk: Walk) -> DrawStep {
        cx.begin_turtle(walk, Layout::default());
        let width = cx.turtle().width_left().max(1.) as f32;
        let layout = self.layout(cx, width);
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
        for range in &self.hits {
            let bg = if Some(range.start) == self.active {
                self.background
            } else {
                self.tint
            };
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
        let origin = self.area.rect(cx).pos;
        let cursor = |abs: DVec2| {
            let p = abs - origin;
            layout.point_in_lpxs_to_cursor(Point::new(p.x as f32, p.y as f32))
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
                self.selection.cursor.index = self.text.len();
            }
            Hit::TextCopy(event) => {
                let range = self.selection.start().index..self.selection.end().index;
                if !range.is_empty() {
                    *event.response.borrow_mut() = self.text.get(range).map(str::to_owned);
                }
                return;
            }
            _ => return,
        }
        self.redraw(cx);
    }
}
