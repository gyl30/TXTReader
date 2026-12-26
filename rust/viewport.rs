use std::{collections::VecDeque, ops::Range, sync::Arc};

use eframe::egui::{
    self, Color32, FontId, Painter, Pos2, Rect, Sense, Ui, pos2,
    text::{CharIndex, Galley, LayoutJob},
};

use crate::history::Preferences;
use txtreader_core::search::Search;

pub enum MenuAction {
    ToggleBookmark(Range<usize>),
    ShowBookmarks,
}

pub struct Viewport {
    blocks: Vec<usize>,
    anchor: usize,
    top: Range<usize>,
    pixels: f32,
    delta: f32,
    center_pending: bool,
    at_end: bool,
    selection: Option<(usize, usize)>,
    menu_line: Range<usize>,
}

impl Viewport {
    pub fn new(text: &str, position: usize) -> Self {
        let mut blocks = vec![0];
        let mut start = 0;
        while start + 4096 < text.len() {
            let limit = text.floor_char_boundary(start + 4096);
            start = text[start..limit]
                .rfind('\n')
                .map_or(limit, |i| start + i + 1);
            blocks.push(start);
        }
        let position = text.floor_char_boundary(position);
        Self {
            blocks,
            anchor: position,
            top: position..position,
            pixels: 0.,
            delta: 0.,
            center_pending: false,
            at_end: false,
            selection: None,
            menu_line: 0..0,
        }
    }

    pub fn position(&self) -> usize {
        self.anchor
    }

    pub fn top_line(&self) -> Range<usize> {
        self.top.clone()
    }

    pub fn at_end(&self) -> bool {
        self.at_end
    }

    pub fn jump(&mut self, offset: usize) {
        self.center_pending = false;
        self.anchor = offset;
        self.top = offset..offset;
        self.pixels = 0.;
        self.delta = 0.;
        self.at_end = false;
        self.selection = None;
    }

    pub fn center_on(&mut self, offset: usize) {
        self.jump(offset);
        self.center_pending = true;
    }

    pub fn scroll(&mut self, pixels: f32) {
        if pixels < 0. || !self.at_end && pixels > 0. {
            self.delta += pixels;
        }
    }

    pub fn show(
        &mut self,
        ui: &mut Ui,
        text: &str,
        style: &Preferences,
        search: &Search,
        bookmarks: &[usize],
    ) -> Option<MenuAction> {
        let (id, area) = ui.allocate_space(ui.available_size());
        let mut body = area;
        body.max.x -= 16.;
        if !body.is_positive() {
            return None;
        }
        let response = ui
            .interact(body, id, Sense::click_and_drag())
            .on_hover_cursor(egui::CursorIcon::Text);
        if response.hovered() {
            self.scroll(-ui.input(|i| i.smooth_scroll_delta().y));
        }
        let touch = ui.input(|i| i.any_touches());
        if touch && response.dragged() {
            self.scroll(-response.drag_delta().y);
        }
        let track = Rect::from_min_max(body.right_top(), area.max);
        self.scrollbar(ui, track, text.len());
        let width = style.width.min((body.width() - 24.).max(1.));
        let page = Page {
            origin: pos2(body.center().x - width / 2., body.top()),
            body,
            blocks: self.layout(ui, text, style, width, body.height()),
        };
        if response.clicked() {
            self.selection = None;
        }
        if !touch && response.dragged_by(egui::PointerButton::Primary) {
            let offset = |p| page.hit(text, p).map_or(text.len(), |(_, i)| i);
            if response.drag_started()
                && let Some(pos) = ui.input(|i| i.pointer.press_origin())
            {
                let start = offset(pos);
                self.selection = Some((start, start));
            }
            if let Some((_, head)) = self.selection.as_mut()
                && let Some(pos) = response.interact_pointer_pos()
            {
                *head = offset(pos);
            }
        }
        let selected = self
            .selection
            .map(|(a, b)| a.min(b)..a.max(b))
            .filter(|r| !r.is_empty());
        if let Some(range) = &selected
            && !ui.ctx().text_edit_focused()
            && ui.input(|i| i.events.contains(&egui::Event::Copy))
        {
            ui.ctx().copy_text(text[range.clone()].to_owned());
        }
        let paper = ui.visuals().panel_fill;
        let paper = u32::from_be_bytes([0, paper.r(), paper.g(), paper.b()]);
        let colors = txtreader_core::background::highlights(style.background(), paper);
        page.paint(ui, text, search, selected.as_ref(), &colors);
        let mut action = None;
        if response.secondary_clicked() {
            self.menu_line = response
                .interact_pointer_pos()
                .and_then(|p| page.hit(text, p))
                .map_or_else(|| self.top_line(), |(line, _)| line);
        }
        response.context_menu(|ui| {
            if ui
                .add_enabled(selected.is_some(), egui::Button::new("复制"))
                .clicked()
                && let Some(range) = selected
            {
                ui.ctx().copy_text(text[range].to_owned());
                ui.close();
            }
            ui.separator();
            let marked = crate::history::bookmark_slot(bookmarks, self.menu_line.clone()).is_ok();
            if ui
                .button(if marked {
                    "删除书签"
                } else {
                    "添加书签"
                })
                .clicked()
            {
                action = Some(MenuAction::ToggleBookmark(self.menu_line.clone()));
                ui.close();
            }
            if ui.button("书签列表").clicked() {
                action = Some(MenuAction::ShowBookmarks);
                ui.close();
            }
        });
        action
    }

    fn scrollbar(&mut self, ui: &mut Ui, track: Rect, len: usize) {
        let bar = ui.interact(track, ui.id().with("progress"), Sense::click_and_drag());
        let half = (track.height() * 0.045).clamp(12., 32.);
        let span = track.height() - 2. * half;
        if span <= 0. || len == 0 {
            return;
        }
        if (bar.clicked() || bar.dragged())
            && let Some(p) = bar.interact_pointer_pos()
        {
            let fraction = ((p.y - track.top() - half) / span).clamp(0., 1.);
            self.jump((fraction * len as f32) as usize);
        }
        let fraction = if self.at_end {
            1.
        } else {
            self.anchor as f32 / len as f32
        };
        let center = pos2(track.center().x, track.top() + half + span * fraction);
        let rect = Rect::from_center_size(center, egui::vec2(7., 2. * half));
        ui.painter().rect_filled(
            rect,
            4.,
            ui.style()
                .interact(&bar)
                .fg_stroke
                .color
                .gamma_multiply(0.5),
        );
    }

    fn layout(
        &mut self,
        ui: &Ui,
        text: &str,
        style: &Preferences,
        width: f32,
        height: f32,
    ) -> VecDeque<Block> {
        let line = style.font_size * style.line_spacing;
        let layout = |index: usize| {
            let start = self.blocks[index];
            let end = self.blocks.get(index + 1).copied().unwrap_or(text.len());
            let source = text[start..end]
                .strip_suffix('\n')
                .unwrap_or(&text[start..end]);
            let mut job = LayoutJob::simple(
                source.to_owned(),
                if style.font_family.is_empty() {
                    FontId::proportional(style.font_size)
                } else {
                    FontId::new(style.font_size, egui::FontFamily::Name("Reading".into()))
                },
                ui.visuals().text_color(),
                width,
            );
            job.sections[0].format.line_height = Some(line);
            job.sections[0].format.extra_letter_spacing = style.letter_spacing;
            let galley = ui.painter().layout_job(job);
            Block::new(start, galley)
        };
        let delta = std::mem::take(&mut self.delta);
        if delta != 0. {
            self.anchor = self.top.start;
        }
        self.anchor = text.floor_char_boundary(self.anchor);
        let mut index = self.blocks.partition_point(|&start| start <= self.anchor) - 1;
        let mut current = layout(index);
        let row = current
            .lines
            .partition_point(|range| range.start <= self.anchor)
            - 1;
        let stride = current.galley.rows[row].height();
        let pixels = if self.anchor == self.top.start {
            self.pixels
        } else {
            0.
        };
        current.y = -current.galley.rows[row].min_y() - pixels - delta * (stride / line);
        let center = std::mem::take(&mut self.center_pending);
        if center {
            current.y += ((height - stride) * 0.5).max(0.);
        }
        if index == 0 {
            current.y = current.y.min(0.);
        }
        let mut page = VecDeque::from([current]);
        let mut next = index + 1;
        let mut bottom = page[0].bottom();
        while bottom < height && next < self.blocks.len() {
            let mut block = layout(next);
            block.y = bottom;
            bottom = block.bottom();
            page.push_back(block);
            next += 1;
        }
        self.at_end = next == self.blocks.len() && bottom <= height;
        let mut shift = (height - bottom).max(0.);
        while page[0].y + shift > 0. && index > 0 {
            index -= 1;
            let mut block = layout(index);
            block.y = page[0].y - block.galley.size().y;
            page.push_front(block);
        }
        shift = shift.min(-page[0].y);
        for block in &mut page {
            block.y += shift;
        }
        let block = page.iter().find(|b| b.bottom() > 0.).unwrap();
        let row = block.row_at(0.);
        self.top = block.lines[row].clone();
        if center || delta != 0. || self.anchor == text.len() {
            self.anchor = self.top.start;
        }
        self.pixels = -(block.y + block.galley.rows[row].min_y());
        page
    }
}

struct Page {
    origin: Pos2,
    body: Rect,
    blocks: VecDeque<Block>,
}

impl Page {
    fn hit(&self, text: &str, point: Pos2) -> Option<(Range<usize>, usize)> {
        let mut local = self.body.clamp(point) - self.origin;
        local.y = local.y.min(self.body.height() - 0.5);
        let block = self.blocks.iter().find(|b| b.bottom() > local.y)?;
        let index = block.row_at(local.y);
        let row = block.galley.rows.get(index)?;
        let range = &block.lines[index];
        let column = row.char_at(local.x - row.pos.x).0;
        let offset = text[range.clone()]
            .char_indices()
            .nth(column)
            .map_or(range.end, |(i, _)| range.start + i);
        Some((range.clone(), offset))
    }
    fn paint(
        &self,
        ui: &Ui,
        text: &str,
        search: &Search,
        selected: Option<&Range<usize>>,
        colors: &txtreader_core::background::Highlights,
    ) {
        let painter = ui.painter_at(self.body);
        for block in &self.blocks {
            let start = self.origin + egui::vec2(0., block.y);
            let visible = block.lines[0].start..block.lines.last().unwrap().end;
            let mut current = None;
            for (range, active) in search.visible(visible) {
                if active {
                    current = Some(range);
                } else {
                    block.mark(
                        &painter,
                        start,
                        text,
                        range,
                        crate::appearance::rgb(colors.tint),
                        None,
                    );
                }
            }
            painter.galley(start, Arc::clone(&block.galley), ui.visuals().text_color());
            if let Some(range) = current {
                block.mark(
                    &painter,
                    start,
                    text,
                    range,
                    crate::appearance::rgb(colors.background),
                    Some(crate::appearance::rgb(colors.foreground)),
                );
            }
            if let Some(range) = selected {
                block.mark(
                    &painter,
                    start,
                    text,
                    range.clone(),
                    ui.visuals().selection.bg_fill,
                    Some(ui.visuals().widgets.noninteractive.fg_stroke.color),
                );
            }
        }
    }
}

struct Block {
    y: f32,
    galley: Arc<Galley>,
    lines: Vec<Range<usize>>,
}

impl Block {
    fn bottom(&self) -> f32 {
        self.y + self.galley.rows.last().unwrap().max_y()
    }

    fn row_at(&self, y: f32) -> usize {
        self.galley
            .rows
            .partition_point(|r| self.y + r.max_y() <= y)
    }

    fn new(mut start: usize, galley: Arc<Galley>) -> Self {
        let mut chars = galley.text().chars();
        let mut end = start;
        let lines = galley
            .rows
            .iter()
            .map(|row| {
                end += chars
                    .by_ref()
                    .take(row.glyphs.len())
                    .map(char::len_utf8)
                    .sum::<usize>();
                let range = start..end;
                if row.ends_with_newline {
                    end += chars.next().map_or(0, char::len_utf8);
                }
                start = end;
                range
            })
            .collect();
        Self {
            y: 0.,
            galley,
            lines,
        }
    }

    fn mark(
        &self,
        painter: &Painter,
        origin: Pos2,
        text: &str,
        range: Range<usize>,
        color: Color32,
        foreground: Option<Color32>,
    ) {
        let mut i = self.lines.partition_point(|r| r.end <= range.start);
        while let Some(line) = self.lines.get(i)
            && line.start < range.end
        {
            let row = &self.galley.rows[i];
            let x = |byte: usize| {
                let col = text[line.start..byte.clamp(line.start, line.end)]
                    .chars()
                    .count();
                origin.x + row.pos.x + row.x_offset(CharIndex(col))
            };
            let rect = Rect::from_min_max(
                pos2(x(range.start), origin.y + row.min_y()),
                pos2(x(range.end), origin.y + row.max_y()),
            );
            painter.rect_filled(rect, 2., color);
            if let Some(ink) = foreground {
                painter
                    .with_clip_rect(rect)
                    .galley_with_override_text_color(origin, Arc::clone(&self.galley), ink);
            }
            i += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn draw(view: &mut Viewport, text: &str, prefs: &Preferences) {
        let ctx = egui::Context::default();
        let raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(350., 200.))),
            ..Default::default()
        };
        let _ = ctx.run_ui(raw, |ui| {
            view.show(ui, text, prefs, &Search::find(text, "句"), &[]);
        });
    }

    #[test]
    fn scroll_one_line_across_a_block_boundary() {
        let text = "句\n".repeat(2100);
        let mut view = Viewport::new(&text, 4092);
        let prefs = Preferences::default();
        let line = prefs.font_size * prefs.line_spacing;
        draw(&mut view, &text, &prefs);
        view.scroll(line);
        draw(&mut view, &text, &prefs);
        assert_eq!(view.position(), 4096);
        view.scroll(-line);
        draw(&mut view, &text, &prefs);
        assert_eq!(view.position(), 4092);
    }

    #[test]
    fn reflow_and_last_page_keep_the_jump_target() {
        let text = "句😀文".repeat(2903) + "\n尾声\n最后一句";
        let mut view = Viewport::new(&text, 0);
        let mut prefs = Preferences::default();
        view.jump(8200);
        draw(&mut view, &text, &prefs);
        assert_eq!(view.position(), 8200);
        prefs.font_size += 6.;
        prefs.width = 160.;
        draw(&mut view, &text, &prefs);
        assert!(!view.at_end());
        assert_eq!(view.position(), 8200);
        let end = text.find("尾声").unwrap();
        view.jump(end);
        for _ in 0..3 {
            draw(&mut view, &text, &prefs);
            assert!(view.at_end());
            assert_eq!(view.position(), end);
        }
        view.scroll(-200.);
        draw(&mut view, &text, &prefs);
        assert!(!view.at_end());
        assert!(view.position() < end);
    }

    #[test]
    fn end_jump_yields_a_bookmark_inside_the_text() {
        let text = "序言\n正文\n".repeat(100);
        let mut view = Viewport::new(&text, 0);
        view.jump(text.len());
        draw(&mut view, &text, &Preferences::default());
        assert!(view.at_end());
        assert!(view.position() < text.len());
        assert!(text.is_char_boundary(view.position()));
    }

    #[test]
    fn drag_and_copy_preserve_original_line_breaks() {
        let text = "消夏\n临江仙😀\n晚风";
        let mut view = Viewport::new(text, 0);
        let prefs = Preferences::default();
        let ctx = egui::Context::default();
        let mut frame = |events| {
            let raw = egui::RawInput {
                events,
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(350., 200.))),
                ..Default::default()
            };
            ctx.run_ui(raw, |ui| {
                view.show(ui, text, &prefs, &Search::find(text, "江"), &[]);
            })
        };
        let press = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        let from = pos2(6., 14.);
        let to = pos2(300., 52.);
        frame(vec![]);
        frame(vec![egui::Event::PointerMoved(from), press(from, true)]);
        frame(vec![egui::Event::PointerMoved(to)]);
        frame(vec![press(to, false)]);
        let out = frame(vec![egui::Event::Copy]);
        assert!(out.platform_output.commands.iter().any(
            |cmd| matches!(cmd, egui::OutputCommand::CopyText(value) if value == "消夏\n临江仙😀")
        ));
    }
}
