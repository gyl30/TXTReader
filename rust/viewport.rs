use std::{collections::VecDeque, ops::Range, sync::Arc};

use eframe::egui::{
    self, Color32, FontId, Painter, Pos2, Rect, Sense, Ui, pos2,
    text::{CharIndex, Galley, LayoutJob},
};

use crate::history::Preferences;
use txtreader_core::{
    Anchor, block_starts, book::Chapter, jobs::Document, paragraph_ranges, search::Search,
};

pub enum MenuAction {
    ToggleBookmark(Range<usize>),
    ShowBookmarks,
}

// Resolve keyboard distances only after the toolbar, search bar and body are laid out.
#[derive(Default, PartialEq)]
struct Scroll {
    pixels: f32,
    lines: f32,
    pages: f32,
}

impl Scroll {
    fn distance(&self, height: f32, row_step: f32) -> f32 {
        self.pixels + self.lines * row_step + (self.pages * height).round()
    }
}

pub struct Viewport {
    blocks: Vec<Range<usize>>,
    cache: BlockCache,
    anchor: Anchor,
    top: Range<usize>,
    // Keep the row offset exact when adding and subtracting egui's f32 layout coordinates.
    pixels: f64,
    pending: Scroll,
    pub scrolling: bool,
    at_end: bool,
    selection: Option<(usize, usize)>,
    menu_line: Range<usize>,
}

impl Viewport {
    pub fn new(text: &str, position: usize) -> Self {
        let mut starts = block_starts(text, 4096);
        starts.push(text.len());
        let blocks = starts
            .windows(2)
            .map(|pair| pair[0]..pair[1])
            .filter(|range| !text[range.clone()].trim().is_empty())
            .collect();
        let position = text.floor_char_boundary(position);
        Self {
            blocks,
            cache: BlockCache::default(),
            anchor: Anchor::Text(position),
            top: position..position,
            pixels: 0.,
            pending: Scroll::default(),
            scrolling: false,
            at_end: false,
            selection: None,
            menu_line: 0..0,
        }
    }

    pub fn position(&self) -> usize {
        self.anchor.saved_position(self.top.start)
    }

    pub fn progress(&self, book: &Document) -> f64 {
        match self.anchor {
            Anchor::End => 100.,
            _ => book.percent(self.position()),
        }
    }

    pub fn top_line(&self) -> Range<usize> {
        self.top.clone()
    }

    #[cfg(test)]
    pub fn at_end(&self) -> bool {
        self.at_end
    }

    pub fn jump(&mut self, offset: usize) {
        self.scrolling = false;
        self.anchor = Anchor::Text(offset);
        self.top = offset..offset;
        self.pixels = 0.;
        self.pending = Scroll::default();
        self.at_end = false;
        self.selection = None;
    }

    pub fn center_on(&mut self, offset: usize) {
        self.jump(offset);
        self.anchor = Anchor::Match(offset);
    }

    pub fn scroll(&mut self, pixels: f32) {
        if pixels != 0. {
            self.scrolling = false;
            self.pending.pixels += pixels;
        }
    }

    pub fn scroll_lines(&mut self, lines: f32) {
        self.scrolling = false;
        self.pending.lines += lines;
    }

    pub fn scroll_pages(&mut self, pages: f32) {
        self.scrolling = false;
        self.pending.pages += pages;
    }

    pub fn show(
        &mut self,
        ui: &mut Ui,
        book: &Document,
        style: &Preferences,
        search: &Search,
        bookmarks: &[usize],
    ) -> Option<MenuAction> {
        let text = book.text.as_str();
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
        if matches!(self.anchor, Anchor::Match(_)) && search.active().is_none() {
            self.anchor = Anchor::Text(self.top.start);
        }
        let track = Rect::from_min_max(body.right_top(), area.max);
        self.scrollbar(ui, track, book);
        if self.scrolling {
            self.pending.pixels += style.speed * ui.input(|i| i.stable_dt.min(0.1));
            ui.ctx().request_repaint();
        }
        let margin = if style.fixed_width.is_some() {
            (style.font_size * 0.75).min(body.width() * 0.1)
        } else {
            0.
        };
        let width = style
            .column_width()
            .min((body.width() - 2. * margin).max(1.));
        let page = Page {
            origin: pos2(body.center().x - width / 2., body.top()),
            body,
            blocks: self.layout(ui, text, &book.chapters, style, width, body.height()),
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
        let selected_text = |range| {
            let mut value = String::new();
            for paragraph in paragraph_ranges(text, range) {
                if !value.is_empty() {
                    value.push('\n');
                }
                value.push_str(&text[paragraph]);
            }
            value
        };
        if let Some(range) = &selected
            && !ui.ctx().text_edit_focused()
            && ui.input(|i| i.events.contains(&egui::Event::Copy))
        {
            ui.ctx().copy_text(selected_text(range.clone()));
        }
        let paper = ui.visuals().panel_fill;
        let paper = u32::from_be_bytes([0, paper.r(), paper.g(), paper.b()]);
        let colors = txtreader_core::background::highlights(style, paper);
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
                ui.ctx().copy_text(selected_text(range));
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

    fn scrollbar(&mut self, ui: &mut Ui, track: Rect, book: &Document) {
        let bar = ui.interact(track, ui.id().with("progress"), Sense::click_and_drag());
        let half = (track.height() * 0.045).clamp(12., 32.);
        let span = track.height() - 2. * half;
        if span <= 0. || book.text.is_empty() {
            return;
        }
        let Some(pointer) = bar.interact_pointer_pos().or_else(|| bar.hover_pos()) else {
            return;
        };
        let fraction = ((pointer.y - track.top() - half) / span).clamp(0., 1.);
        let offset = if fraction == 1. {
            book.text.len()
        } else {
            book.offset_at(fraction)
        };
        if bar.clicked() || bar.dragged() {
            self.jump(offset);
        }
        let title = book.chapters[book.chapter_at(offset)].label();
        let preview = format!(
            "{:.2}%  {}",
            book.percent(offset),
            title.lines().next().unwrap_or_default()
        );
        egui::Tooltip::for_widget(&bar)
            .at_pointer()
            .gap(12.)
            .show(|ui| {
                // A moving tooltip otherwise keeps the previous chapter’s shorter width.
                ui.set_max_width(ui.spacing().tooltip_width);
                ui.add(egui::Label::new(preview).truncate());
            });
        let fraction = self.progress(book) as f32 / 100.;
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
        chapters: &[Chapter],
        style: &Preferences,
        width: f32,
        height: f32,
    ) -> VecDeque<Block> {
        let families = ui.fonts(|fonts| fonts.families());
        let font = |name: &'static str| {
            let family = egui::FontFamily::Name(name.into());
            if families.contains(&family) {
                FontId::new(style.font_size, family)
            } else {
                FontId::proportional(style.font_size)
            }
        };
        let font_id = font("Reading");
        let line = style.line_height();
        let paragraph_gap = crate::history::paragraph_gap(style.font_size).round();
        let format = egui::TextFormat {
            font_id,
            line_height: Some(line),
            extra_letter_spacing: style.letter_spacing,
            color: ui.visuals().text_color(),
            ..Default::default()
        };
        let heading_color = crate::appearance::rgb(txtreader_core::background::heading_ink(style));
        self.cache.prepare(ui, width, &format, heading_color);
        let mut layout = |index: usize| {
            if let Some(block) = self.cache.get(index) {
                return block;
            }
            let block = self.blocks[index].clone();
            let mut job = LayoutJob::default();
            job.wrap.max_width = width;
            let mut starts = Vec::new();

            for range in paragraph_ranges(text, block.clone()) {
                let first = starts.is_empty();
                if !first {
                    job.append("\n", 0., format.clone());
                }
                let chapter = chapters.partition_point(|c| c.offset <= range.start);
                let heading = chapter > 0 && chapters[chapter - 1].is_heading_at(text, range.start);
                let continued =
                    first && block.start > 0 && text.as_bytes()[block.start - 1] != b'\n';
                let indent = if !continued {
                    (style.font_size * 2.).min((width - style.font_size).max(0.))
                } else {
                    0.
                };
                starts.push(range.start);
                let mut paragraph = format.clone();
                if heading {
                    paragraph.font_id = font("Heading");
                    paragraph.color = heading_color;
                }
                job.append(&text[range], indent, paragraph);
            }
            let mut galley = ui.painter().layout_job(job);
            let rows = Arc::make_mut(&mut galley);
            let mut gap = 0.;
            for row in &mut rows.rows {
                row.pos.y += gap;
                if row.ends_with_newline {
                    gap += paragraph_gap;
                }
            }
            if index + 1 < self.blocks.len() && text.as_bytes()[block.end - 1] == b'\n' {
                gap += paragraph_gap;
            }
            rows.rect.max.y += gap;
            rows.mesh_bounds.max.y += gap;
            let block = Block::new(starts, galley, paragraph_gap);
            self.cache.insert(index, block.clone());
            block
        };
        let pending = std::mem::take(&mut self.pending);
        let moving =
            pending != Scroll::default() && (!self.at_end || pending.distance(height, line) < 0.);
        if moving {
            self.anchor = Anchor::Text(self.top.start);
        }
        if let Anchor::Text(offset) = self.anchor {
            self.anchor = if offset >= text.len() {
                Anchor::End
            } else {
                Anchor::Text(text.floor_char_boundary(offset))
            };
        }
        let offset = match self.anchor {
            Anchor::Text(pos) | Anchor::Match(pos) => pos,
            Anchor::End => text.len(),
        };
        let mut index = self
            .blocks
            .partition_point(|block| block.end <= offset)
            .min(self.blocks.len() - 1);
        let mut current = layout(index);
        let row = current
            .lines
            .partition_point(|range| range.end <= offset)
            .min(current.lines.len() - 1);
        let placed = &current.galley.rows[row];
        let stride = placed.height();
        let extent = current.row_top(row + 1) - current.row_top(row);
        let mut previous = (pending.lines < 0. && row == 0 && index > 0).then(|| layout(index - 1));
        let row_step = if let Some(prev) = &previous {
            prev.galley.size().y - prev.row_top(prev.lines.len() - 1)
        } else if pending.lines < 0. && row > 0 {
            current.row_top(row) - current.row_top(row - 1)
        } else {
            extent
        };
        let pixels =
            if self.anchor == Anchor::Text(self.top.start) && self.pixels < f64::from(extent) {
                self.pixels
            } else {
                0.
            };
        let delta = if moving {
            pending.distance(height, row_step)
        } else {
            0.
        };
        current.y = -f64::from(current.row_top(row)) - pixels - f64::from(delta);
        if matches!(self.anchor, Anchor::Match(_)) {
            current.y = f64::from(((height - stride) * 0.5).max(0.) - placed.min_y());
        }
        if index == 0 {
            current.y = current.y.min(0.);
        }
        let mut page = VecDeque::from([current]);
        let mut next = index + 1;
        let height = f64::from(height);
        let mut bottom = page[0].bottom();
        while bottom < height && next < self.blocks.len() {
            let mut block = layout(next);
            block.y = bottom;
            bottom = block.bottom();
            page.push_back(block);
            next += 1;
        }
        self.at_end = next == self.blocks.len() && bottom <= height;
        if self.at_end {
            self.scrolling = false;
        }
        let mut shift = (height - bottom).max(0.);
        while page[0].y + shift > 0. && index > 0 {
            index -= 1;
            let mut block = previous.take().unwrap_or_else(|| layout(index));
            block.y = page[0].y - f64::from(block.galley.size().y);
            page.push_front(block);
        }
        shift = shift.min(-page[0].y);
        for block in &mut page {
            block.y += shift;
        }
        let block = page.iter().find(|b| b.bottom() > 0.).unwrap();
        let row = block.row_at(0.);
        self.top = block.lines[row].clone();
        if moving {
            self.anchor = Anchor::Text(self.top.start);
        }
        self.pixels = -(block.y + f64::from(block.row_top(row)));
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
        let local = self.body.clamp(point) - self.origin;
        let y = f64::from(local.y.min(self.body.height() - 0.5));
        let block = self.blocks.iter().find(|b| b.bottom() > y)?;
        let index = block.row_at(y);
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
            let start = self.origin + egui::vec2(0., block.y as f32);
            let draw_text =
                || painter.galley(start, Arc::clone(&block.galley), ui.visuals().text_color());
            if search.hits.is_empty() && selected.is_none() {
                draw_text();
                continue;
            }
            // Ink can extend into the viewport from an adjacent row.
            let first = block.row_at(0.).saturating_sub(1);
            let last = (block.row_at(f64::from(self.body.height())) + 1).min(block.lines.len() - 1);
            let visible = block.lines[first].start..block.lines[last].end;
            let selection = selected
                .map(|r| visible.start.max(r.start)..visible.end.min(r.end))
                .filter(|r| !r.is_empty());
            let mut current = None;
            for (range, active) in search.highlights(text, visible) {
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
            draw_text();
            for range in current.into_iter().chain(selection) {
                block.mark(
                    &painter,
                    start,
                    text,
                    range,
                    crate::appearance::rgb(colors.background),
                    Some(crate::appearance::rgb(colors.foreground)),
                );
            }
        }
    }
}

// Each viewport belongs to one immutable document and chapter index.
#[derive(Default)]
struct BlockCache {
    atlas: Option<Arc<Galley>>,
    width: f32,
    body: egui::TextFormat,
    heading_color: Color32,
    recent: VecDeque<(usize, Block)>,
}

impl BlockCache {
    fn prepare(&mut self, ui: &Ui, width: f32, body: &egui::TextFormat, heading_color: Color32) {
        // egui drops its memoized galleys when it replaces the font atlas.
        // An empty job detects that change without reshaping the book.
        let atlas = ui.painter().layout_job(LayoutJob::default());
        if self
            .atlas
            .as_ref()
            .is_some_and(|last| Arc::ptr_eq(last, &atlas))
            && self.width == width
            && self.body == *body
            && self.heading_color == heading_color
        {
            return;
        }
        self.recent.clear();
        self.atlas = Some(atlas);
        self.width = width;
        self.body.clone_from(body);
        self.heading_color = heading_color;
    }

    fn get(&self, index: usize) -> Option<Block> {
        self.recent
            .iter()
            .find(|(i, _)| *i == index)
            .map(|(_, block)| block.clone())
    }

    fn insert(&mut self, index: usize, block: Block) {
        self.recent.push_front((index, block));
        self.recent.truncate(4);
    }
}

#[derive(Clone)]
struct Block {
    y: f64,
    galley: Arc<Galley>,
    paragraph_gap: f32,
    lines: Arc<[Range<usize>]>,
}

impl Block {
    fn bottom(&self) -> f64 {
        self.y + f64::from(self.galley.size().y)
    }

    // Qt assigns each paragraph gap to the preceding line and the space
    // above a chapter heading to the heading itself.
    fn row_top(&self, row: usize) -> f32 {
        if row == 0 {
            return 0.;
        }
        if row == self.lines.len() {
            return self.galley.size().y;
        }
        self.row_bottom(&self.galley.rows[row - 1])
    }

    fn row_bottom(&self, row: &egui::epaint::text::PlacedRow) -> f32 {
        if row.ends_with_newline {
            row.max_y() + self.paragraph_gap
        } else {
            row.max_y()
        }
    }

    fn row_at(&self, y: f64) -> usize {
        self.galley
            .rows
            .partition_point(|r| self.y + f64::from(self.row_bottom(r)) <= y)
            .min(self.lines.len() - 1)
    }

    fn new(starts: Vec<usize>, galley: Arc<Galley>, paragraph_gap: f32) -> Self {
        let mut paragraphs = starts.into_iter();
        let mut start = paragraphs.next().unwrap();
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
                    chars.next();
                    end = paragraphs.next().unwrap();
                }
                start = end;
                range
            })
            .collect();
        Self {
            y: 0.,
            galley,
            paragraph_gap,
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
            let glyphs = row.visuals.mesh_bounds;
            let height = row
                .glyphs
                .iter()
                .map(|glyph| glyph.font_height)
                .fold(0., f32::max)
                .max(glyphs.height())
                .min(row.height());
            let top = origin.y
                + row.pos.y
                + if glyphs.is_positive() {
                    glyphs.center().y - height * 0.5
                } else {
                    0.
                };
            let rect =
                Rect::from_min_max(pos2(x(range.start), top), pos2(x(range.end), top + height));
            if painter.clip_rect().intersects(rect) {
                painter.rect_filled(rect, 0., color);
                if let Some(ink) = foreground {
                    painter
                        .with_clip_rect(rect)
                        .galley_with_override_text_color(origin, Arc::clone(&self.galley), ink);
                }
            }
            i += 1;
        }
    }
}

#[cfg(test)]
fn document(text: &str) -> Document {
    crate::book::Book {
        text: text.to_owned(),
        chapters: crate::book::chapters(text, "").unwrap(),
        encoding: "UTF-8",
    }
    .into()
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
            view.show(ui, &document(text), prefs, &Search::find(text, "句"), &[]);
        });
    }

    #[test]
    fn blank_paragraphs_never_become_scroll_targets() {
        let text = format!(
            "  序言　\n{}　第二句😀  \n{}",
            "　\t\n\n".repeat(3000),
            "末尾\n".repeat(20)
        );
        let mut view = Viewport::new(&text, 0);
        let mut prefs = Preferences::default();
        prefs.font_size = 21.;
        draw(&mut view, &text, &prefs);
        assert_eq!(&text[view.top_line()], "序言");
        view.scroll_lines(1.);
        draw(&mut view, &text, &prefs);
        assert_eq!(&text[view.top_line()], "第二句😀");
        view.scroll_lines(-1.);
        draw(&mut view, &text, &prefs);
        assert_eq!(&text[view.top_line()], "序言");
        view.jump(8192);
        draw(&mut view, &text, &prefs);
        assert_eq!(&text[view.top_line()], "第二句😀");
    }

    #[test]
    fn line_scroll_round_trip_at_a_wrapped_paragraph_boundary() {
        let text = "A".repeat(4096) + "乙乙乙乙乙乙\n" + &"丙\n丁\n".repeat(50);
        let mut prefs = Preferences::default();
        prefs.font_size = 31.;
        prefs.line_spacing = 1.1;
        let mut view = Viewport::new(&text, 4096);
        let _ = egui::Context::default().run_ui(egui::RawInput::default(), |ui| {
            let frame = |view: &mut Viewport| {
                view.layout(ui, &text, &[], &prefs, 350., 280.);
            };
            frame(&mut view);
            let first = view.top_line();
            view.scroll_lines(-1.);
            frame(&mut view);
            assert_eq!(view.top_line().end, first.start);
            view.scroll_lines(1.);
            frame(&mut view);
            assert_eq!(view.top_line(), first);
        });
    }

    #[test]
    fn heading_starts_on_the_first_line_and_scrolls_with_the_body() {
        let text = "第1章 夜航\n".to_owned() + &"句\n".repeat(40);
        let chapters = crate::book::chapters(&text, "").unwrap();
        let prefs = Preferences::default();
        let _ = egui::Context::default().run_ui(egui::RawInput::default(), |ui| {
            let mut view = Viewport::new(&text, 0);
            let frame = |view: &mut Viewport| {
                let page = view.layout(ui, &text, &chapters, &prefs, 550., 500.);
                let first = &page[0];
                first.y as f32 + first.galley.rows[0].min_y()
            };
            let initial = frame(&mut view);
            assert!(initial.abs() < 1.);
            for step in 1..=18 {
                view.scroll(10.);
                assert!((frame(&mut view) - (initial - 10. * step as f32)).abs() < 0.1);
            }
            view.jump(0);
            assert_eq!(frame(&mut view), initial);
        });
    }

    #[test]
    fn pixel_scroll_crosses_the_paragraph_gap_at_a_block_boundary() {
        let text = "句\n".repeat(2100);
        let mut view = Viewport::new(&text, 4092);
        let prefs = Preferences::default();
        let ctx = egui::Context::default();
        let _ = ctx.run_ui(egui::RawInput::default(), |ui| {
            for _ in 0..16 {
                view.scroll(10.);
                view.layout(ui, &text, &[], &prefs, 350., 280.);
            }
            assert_eq!(view.position(), 4096);
            assert!((view.pixels - 11.).abs() < 1.);
        });
    }

    #[test]
    fn scroll_one_line_across_a_block_boundary() {
        let text = "句\n".repeat(2100);
        let mut view = Viewport::new(&text, 4092);
        let prefs = Preferences::default();
        draw(&mut view, &text, &prefs);
        view.scroll_lines(1.);
        draw(&mut view, &text, &prefs);
        assert_eq!(view.position(), 4096);
        view.scroll_lines(-1.);
        draw(&mut view, &text, &prefs);
        assert_eq!(view.position(), 4092);
    }

    #[test]
    fn reflow_and_last_page_keep_the_jump_target() {
        let text = "句😀文".repeat(2903) + "\n尾声\n最后一句";
        let mut view = Viewport::new(&text, 0);
        let mut prefs = Preferences::default();
        prefs.font_size = 18.;
        view.jump(8200);
        draw(&mut view, &text, &prefs);
        assert_eq!(view.position(), 8200);
        prefs.font_size += 6.;
        prefs.fixed_width = Some(160.);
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
    fn pages_use_the_measured_body_and_pixels_are_not_scaled() {
        let text = "句\n".repeat(2200);
        let mut prefs = Preferences::default();
        prefs.font_size = 13.;
        let mut view = Viewport::new(&text, 4092);
        let _ = egui::Context::default().run_ui(egui::RawInput::default(), |ui| {
            // The next paragraph stays in the layout on both sides of the block boundary.
            let frame = |view: &mut Viewport, height| {
                let page = view.layout(ui, &text, &[], &prefs, 350., height);
                page.iter().find(|b| b.lines[0].start == 4096).unwrap().y
            };
            let origin = frame(&mut view, 300.);
            let distances = [1., 0.5].map(|pages| {
                view.scroll_pages(pages);
                let distance = origin - frame(&mut view, 201.);
                view.scroll_pages(-pages);
                assert_eq!(frame(&mut view, 201.), origin);
                assert_eq!(view.position(), 4092);
                distance
            });
            assert_eq!(distances, [201., 101.]);
            view.scroll(13.);
            assert_eq!(origin - frame(&mut view, 201.), 13.);
        });
    }

    #[test]
    fn centered_match_follows_resize_until_the_next_scroll() {
        let text = "行\n".repeat(2100);
        let target = 4096;
        let ctx = egui::Context::default();
        let mut view = Viewport::new(&text, 0);
        view.center_on(target);
        for height in [500., 130., 270.] {
            let _ = ctx.run_ui(egui::RawInput::default(), |ui| {
                let page = view.layout(ui, &text, &[], &Preferences::default(), 350., height);
                let block = page.iter().find(|b| b.lines[0].start == target).unwrap();
                let center = block.y as f32 + block.galley.rows[0].height() / 2.;
                assert!((center - height / 2.).abs() < 0.1);
            });
        }
        view.scroll_lines(1.);
        draw(&mut view, &text, &Preferences::default());
        let pos = view.position();
        draw(&mut view, &text, &Preferences::default());
        assert_eq!(view.position(), pos);
        assert_eq!(view.anchor, Anchor::Text(pos));
    }

    #[test]
    fn end_follows_window_resizes_until_scrolling_back() {
        let text = "序言\n正文\n".repeat(100);
        let mut view = Viewport::new(&text, 0);
        let ctx = egui::Context::default();
        let frame = |view: &mut Viewport, height| {
            let _ = ctx.run_ui(egui::RawInput::default(), |ui| {
                view.layout(ui, &text, &[], &Preferences::default(), 350., height);
            });
        };
        view.scroll_pages(-0.5);
        frame(&mut view, 201.);
        assert_eq!(view.position(), 0);
        assert_eq!(view.pixels, 0.);
        view.jump(text.len());
        frame(&mut view, 500.);
        let old = view.position();
        view.scroll_pages(1.);
        frame(&mut view, 500.);
        assert_eq!(view.position(), old);
        frame(&mut view, 130.);
        assert!(view.at_end());
        assert!(view.position() > old && view.position() < text.len());
        view.scroll_pages(-1.);
        frame(&mut view, 130.);
        frame(&mut view, 100.);
        assert!(!view.at_end());
    }

    #[test]
    fn drag_and_copy_preserve_original_line_breaks() {
        check_drag_copy("消夏\n临江仙😀\n晚风");
    }

    #[test]
    fn copying_across_hidden_paragraphs_matches_the_visible_selection() {
        check_drag_copy("消夏　  \n\n 　\t\n　 临江仙😀\n晚风");
    }

    fn check_drag_copy(text: &str) {
        let book = document(text);
        let mut view = Viewport::new(text, 0);
        let mut prefs = Preferences::default();
        prefs.font_size = 14.;
        let ctx = egui::Context::default();
        let mut frame = |events| {
            let raw = egui::RawInput {
                events,
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(350., 200.))),
                ..Default::default()
            };
            ctx.run_ui(raw, |ui| {
                view.show(ui, &book, &prefs, &Search::find(text, "江"), &[]);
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

#[cfg(test)]
#[path = "tests/viewport.rs"]
mod fuzz;

#[cfg(test)]
mod bench;

#[cfg(test)]
mod redraw;

#[cfg(test)]
mod progress;
