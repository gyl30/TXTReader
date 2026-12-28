use fltk::{
    app, draw,
    enums::{Color, Event, Font, Key},
    frame::Frame,
    prelude::*,
};
use std::{cell::RefCell, ops::Range, rc::Rc};
use txtreader_core::{Action, Screen, tracking::TrackedText};

use super::{EventMsg, Tx, key_event};

struct Row {
    range: Range<usize>,
    top: i32,
    heading: bool,
}

struct Page {
    tracked: TrackedText,
    rows: Vec<Row>,
    fonts: [Font; 2],
    selection: (usize, usize),
    screen: Screen,
}

impl Page {
    fn layout(s: &Screen, width: i32, height: i32) -> Self {
        let family = if s.font_family.is_empty() {
            [
                "Microsoft YaHei",
                "PingFang SC",
                "Noto Sans CJK SC",
                "Source Han Sans SC",
                "Noto Sans SC",
            ]
            .into_iter()
            .find(|name| app::font_index(name).is_some())
            .unwrap_or("Helvetica")
        } else {
            &s.font_family
        };
        let normal = Font::by_name(family);
        let light = app::font_index(&format!("{family} Light"))
            .map(Font::by_index)
            .unwrap_or(normal);
        let fonts = [light, normal];
        let tracked = TrackedText::for_screen(s);
        let mut rows = Vec::new();
        let mut top = s
            .heading_space()
            .min((height as f32 - s.line_height()).max(0.));
        let mut start = 0;
        let mut visible = None;
        'paragraphs: for paragraph in tracked.text.split_terminator('\n') {
            let end = start + paragraph.len();
            let source = tracked.source(start..start).start;
            let heading = s.headings.binary_search(&source).is_ok();
            draw::set_font(fonts[usize::from(heading)], s.font_size.round() as i32);
            while start < end {
                if !rows.is_empty() && top + s.line_height() > height as f32 && visible.is_none() {
                    visible = Some(tracked.source(start..start).start);
                }
                if top >= height as f32 + s.line_height() {
                    break 'paragraphs;
                }
                let stop = tracked.row_end(start..end, |text| draw::width(text) <= width as f64);
                rows.push(Row {
                    range: start..stop,
                    top: top.round() as i32,
                    heading,
                });
                start = stop;
                top += s.line_height();
            }
            start = end + 1;
            top += s.paragraph_gap();
        }
        s.report_visible(visible.unwrap_or(s.body.len()));
        Self {
            tracked,
            rows,
            fonts,
            selection: (0, 0),
            screen: s.clone(),
        }
    }

    fn row_at(&self, y: i32) -> Option<&Row> {
        let y = y + self.screen.scroll_y.round() as i32;
        self.rows
            .iter()
            .find(|row| (row.top..row.top + self.screen.line_height().round() as i32).contains(&y))
    }

    fn position(&self, x: i32, y: i32) -> usize {
        let y = y + self.screen.scroll_y.round() as i32;
        let Some(row) = self.rows.iter().rev().find(|r| r.top <= y) else {
            return 0;
        };
        draw::set_font(
            self.fonts[usize::from(row.heading)],
            self.screen.font_size.round() as i32,
        );
        let text = &self.tracked.text[row.range.clone()];
        let boundaries = text.char_indices().map(|(i, _)| i).collect::<Vec<_>>();
        let i = boundaries.partition_point(|&i| {
            let next = i + text[i..].chars().next().unwrap().len_utf8();
            (draw::width(&text[..i]) + draw::width(&text[..next])) * 0.5 <= x as f64
        });
        row.range.start + boundaries.get(i).copied().unwrap_or(text.len())
    }

    fn selected(&self) -> Range<usize> {
        let (a, b) = self.selection;
        a.min(b)..a.max(b)
    }

    fn draw(&self, frame: &Frame) {
        let s = &self.screen;
        draw::push_clip(frame.x(), frame.y(), frame.w(), frame.h());
        draw::draw_rect_fill(
            frame.x(),
            frame.y(),
            frame.w(),
            frame.h(),
            Color::from_hex(s.paper),
        );
        let hits = s
            .highlights
            .iter()
            .map(|hit| {
                (
                    self.tracked.display(hit.clone()),
                    Some(hit.start) == s.active_hit,
                )
            })
            .collect::<Vec<_>>();
        for row in &self.rows {
            draw::set_font(
                self.fonts[usize::from(row.heading)],
                s.font_size.round() as i32,
            );
            let text = &self.tracked.text[row.range.clone()];
            let y = frame.y() + row.top - s.scroll_y.round() as i32
                + ((s.line_height() - draw::height() as f32) * 0.5).round() as i32;
            let baseline = y + draw::height() - draw::descent();
            let (_, dy, _, glyph_height) = draw::text_extents(text);
            let highlight_height = s.text_height().round() as i32;
            let y = baseline + dy - (highlight_height - glyph_height) / 2;
            draw::set_draw_color(Color::from_hex(if row.heading {
                s.heading_ink
            } else {
                s.ink
            }));
            draw::draw_text(text, frame.x(), baseline);
            let first = hits.partition_point(|(hit, _)| hit.end <= row.range.start);
            let selection = self.selected();
            for (hit, active) in hits[first..]
                .iter()
                .take_while(|(hit, _)| hit.start < row.range.end)
                .map(|(hit, active)| (hit, *active))
                .chain([(&selection, true)])
            {
                let start = hit.start.max(row.range.start);
                let end = hit.end.min(row.range.end);
                if start >= end {
                    continue;
                }
                let x = |offset| {
                    frame.x()
                        + draw::width(&self.tracked.text[row.range.start..offset]).round() as i32
                };
                let (left, right) = (x(start), x(end));
                draw::push_clip(left, y, right - left, highlight_height);
                draw::draw_rect_fill(
                    left,
                    y,
                    right - left,
                    highlight_height,
                    Color::from_hex(if active { s.match_bg } else { s.match_tint }),
                );
                draw::set_draw_color(Color::from_hex(if active { s.match_fg } else { s.ink }));
                draw::draw_text(text, frame.x(), baseline);
                draw::pop_clip();
            }
        }
        draw::pop_clip();
    }
}

pub struct Body {
    pub frame: Frame,
    page: Rc<RefCell<Option<Page>>>,
}

impl Body {
    pub fn new(query: fltk::input::Input, tx: Tx) -> Self {
        let mut frame = Frame::default();
        let page = Rc::new(RefCell::new(None::<Page>));
        let paint = page.clone();
        frame.draw(move |frame| {
            if let Some(page) = paint.borrow().as_ref() {
                page.draw(frame);
            }
        });
        let events = page.clone();
        let mut accept = super::file_receiver(tx);
        frame.handle(move |frame, event| {
            if accept(event) {
                return true;
            }
            if matches!(event, Event::Focus | Event::Unfocus) {
                return true;
            }
            let mut state = events.borrow_mut();
            let Some(page) = state.as_mut() else {
                return false;
            };
            let (x, y) = (app::event_x() - frame.x(), app::event_y() - frame.y());
            match event {
                Event::KeyDown
                    if app::is_event_command() && app::event_key() == Key::from_char('c') =>
                {
                    let range = page.tracked.source(page.selected());
                    if !range.is_empty() {
                        app::copy(&page.screen.body[range]);
                    }
                }
                Event::KeyDown => return key_event(&query, tx),
                Event::MouseWheel => {
                    tx.send(EventMsg::Send(Action::Lines(app::event_dy_value() * 3)))
                }
                Event::Push if app::event_button() == 3 => {
                    let line = page
                        .row_at(y)
                        .map(|row| page.tracked.source(row.range.clone()))
                        .unwrap_or(page.screen.body.len()..page.screen.body.len());
                    tx.send(EventMsg::Context(line, app::event_x(), app::event_y()));
                }
                Event::Push => {
                    app::set_focus(frame);
                    let start = page.position(x, y);
                    page.selection = (start, start);
                    frame.redraw();
                }
                Event::Drag => {
                    page.selection.1 = page.position(x, y);
                    frame.redraw();
                }
                _ => return false,
            }
            true
        });
        Self { frame, page }
    }

    pub fn update(&mut self, state: &Screen, bounds: (i32, i32, i32, i32)) {
        let (x, y, w, h) = bounds;
        let resized = self.frame.w() != w || self.frame.h() != h;
        if resized || self.frame.x() != x || self.frame.y() != y {
            self.frame.resize(x, y, w, h);
        }
        let mut cached = self.page.borrow_mut();
        if let Some(page) = cached
            .as_mut()
            .filter(|p| !resized && p.screen.body_revision == state.body_revision)
        {
            page.screen.scroll_y = state.scroll_y;
            page.screen.paper = state.paper;
            page.screen.ink = state.ink;
            page.screen.heading_ink = state.heading_ink;
            page.screen.match_bg = state.match_bg;
            page.screen.match_fg = state.match_fg;
            page.screen.match_tint = state.match_tint;
        } else {
            *cached = Some(Page::layout(state, w, h));
        }
        self.frame.redraw();
    }
}
