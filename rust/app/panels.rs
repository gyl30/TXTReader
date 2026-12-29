use eframe::egui::{self, Button, Frame, Key, Label, Panel, ScrollArea, TextEdit, Ui, Window};

use super::{App, Notice, OpenRequest, RuleChange, Tab};
use crate::{book, reader::excerpt};
use txtreader_core::commands;

// Bound show_rows coordinates so f32 rounding cannot hide the last matches.
const SEARCH_GROUP_SIZE: usize = 100_000;

#[cfg(test)]
mod chapters;

#[derive(Clone, Copy)]
struct ChapterWindow {
    selected: usize,
    viewport: egui::Rangef,
}

impl ChapterWindow {
    fn follow(self, ui: &Ui, current: usize, row: f32) -> Option<f32> {
        // Scrolling the selected chapter out of sight leaves the list in browsing mode.
        let center = (self.selected as f32 + 0.5) * row;
        let height = ui.available_height();
        if !self.viewport.contains(center)
            || (self.selected == current && height >= self.viewport.span())
        {
            return None;
        }
        if ui.rect_contains_pointer(ui.available_rect_before_wrap())
            && ui.input(|i| i.smooth_scroll_delta().y != 0. || i.pointer.any_down())
        {
            return None;
        }
        let top = current as f32 * row;
        let offset = self.viewport.min.clamp(top - (height - row).max(0.), top);
        (offset != self.viewport.min).then_some(offset)
    }
}

fn search_groups(ui: &mut Ui, group: &mut usize, count: usize) -> bool {
    let groups = count.div_ceil(SEARCH_GROUP_SIZE);
    let before = *group;
    ui.horizontal(|ui| {
        if ui.add_enabled(*group > 0, Button::new("上一组")).clicked() {
            *group -= 1;
        }
        ui.label(format!(" {} / {groups} ", *group + 1));
        if ui
            .add_enabled(*group + 1 < groups, Button::new("下一组"))
            .clicked()
        {
            *group += 1;
        }
    });
    *group != before
}

fn sidebar_row(ui: &mut Ui, selected: bool, label: &str, height: f32) -> egui::Response {
    let size = egui::vec2(ui.available_width(), height);
    let Some((title, excerpt)) = label.split_once('\n') else {
        return ui.add_sized(
            size,
            Button::selectable(selected, label)
                .right_text("")
                .truncate(),
        );
    };
    let response = ui.add_sized(size, Button::selectable(selected, ""));
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::Button, true, selected, label)
    });
    let color = ui
        .style()
        .interact_selectable(&response, selected)
        .text_color();
    let rect = response.rect.shrink2(egui::vec2(8., 4.));
    for (line, y) in [(title, 0.25), (excerpt, 0.75)] {
        let galley = egui::WidgetText::from(line).into_galley(
            ui,
            Some(egui::TextWrapMode::Truncate),
            rect.width(),
            egui::TextStyle::Button,
        );
        let point = egui::pos2(
            rect.left(),
            rect.top() + rect.height() * y - galley.size().y / 2.,
        );
        ui.painter().galley(point, galley, color);
    }
    response
}

impl App {
    pub(super) fn recent(&mut self, ui: &mut Ui) -> Option<OpenRequest> {
        let mut selected = None;
        if self.history.recent.is_empty() {
            ui.add_enabled(false, Button::new("（无最近文件）"));
        }
        for item in &self.history.recent {
            if ui
                .add_sized(
                    [ui.available_width(), 32.],
                    Button::new(item.display_name()).truncate(),
                )
                .on_hover_text(item.path().display().to_string())
                .clicked()
            {
                selected = Some(OpenRequest::recent(item));
            }
        }
        let count = self.history.recent.len();
        ui.separator();
        if ui
            .add_enabled(count > 0, Button::new("清空列表"))
            .on_hover_text("保留当前书籍和已保存的进度、书签")
            .clicked()
        {
            self.confirm_clear = true;
            ui.close();
        }
        selected
    }

    fn busy_label(&self) -> Option<&'static str> {
        if self.opening.busy() {
            Some("正在读取…")
        } else if self.searches.busy() {
            Some("正在查找…")
        } else {
            None
        }
    }

    pub(super) fn notifications(&mut self, ui: &mut Ui) {
        if self.fullscreen
            && let Some(label) = self.busy_label()
        {
            egui::Area::new("busy".into())
                .anchor(egui::Align2::RIGHT_BOTTOM, [-20., -12.])
                .interactable(false)
                .show(ui.ctx(), |ui| {
                    Frame::popup(ui.style()).show(ui, |ui| ui.label(label));
                });
        }
        if let Some(message) = &self.notice {
            let close = Panel::top("notice")
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let close = ui.button("关闭").clicked();
                        ui.colored_label(ui.visuals().error_fg_color, message);
                        close
                    })
                    .inner
                })
                .inner;
            if close {
                self.notice = None;
            }
        }
    }

    pub(super) fn status(&mut self, ui: &mut Ui) {
        if let Some(feedback) = &self.feedback {
            let remaining = feedback
                .until
                .saturating_duration_since(std::time::Instant::now());
            if remaining.is_zero() {
                self.feedback = None;
            } else {
                ui.ctx().request_repaint_after(remaining);
            }
        }
        let message = self
            .busy_label()
            .or_else(|| self.feedback.as_ref().map(|f| f.text.as_str()));
        let Some(reader) = &self.reader else {
            Panel::bottom("progress").show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(message.unwrap_or("就绪"));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label("进度: --%")
                    });
                });
            });
            return;
        };
        let index = reader.chapter();
        let chapters = &reader.book.chapters;
        let progress = reader.view.progress(&reader.book);
        let mut change = None;
        Panel::bottom("progress").show(ui, |ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(format!("进度: {progress:.2}%"));
                if !reader.search.hits.is_empty() {
                    ui.separator();
                    ui.label(reader.search.position_label());
                }
                ui.separator();
                let title = message.unwrap_or_else(|| chapters[index].label());
                let title = ui
                    .with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        ui.add(Label::new(title).truncate().sense(egui::Sense::click()))
                    })
                    .inner;
                title
                    .on_hover_text(format!("{} · 右键选择编码", reader.book.encoding))
                    .context_menu(|ui| {
                        for encoding in [
                            None,
                            Some(encoding_rs::GB18030),
                            Some(encoding_rs::BIG5),
                            Some(encoding_rs::UTF_8),
                            Some(encoding_rs::UTF_16LE),
                            Some(encoding_rs::UTF_16BE),
                        ] {
                            let label = encoding.map_or("自动检测", |enc| enc.name());
                            if ui.button(label).clicked() {
                                change = Some(encoding);
                                ui.close();
                            }
                        }
                    });
            });
        });
        if let Some(encoding) = change {
            self.load(ui.ctx(), self.history.current().path().to_owned(), encoding);
        }
    }

    pub(super) fn sidebar(&mut self, ui: &mut Ui) {
        let reader = self.reader.as_mut().unwrap();
        let marks = &self.history.current().bookmarks;
        let mut remove = None;
        use crate::history::{MIN_READING_WIDTH, MIN_SIDEBAR_WIDTH};
        let max = (ui.available_width() - MIN_READING_WIDTH).max(MIN_SIDEBAR_WIDTH);
        let (paper, ink) = self.paper_cycle.colors(&self.history.preferences);
        let sidebar = crate::appearance::rgb(
            self.history
                .preferences
                .theme
                .reader_palette(paper, ink)
                .sidebar,
        );
        let panel = Panel::left("sidebar")
            .frame(Frame::side_top_panel(ui.style()).fill(sidebar))
            .resizable(true)
            .default_size(self.history.preferences.sidebar_width)
            .size_range(MIN_SIDEBAR_WIDTH..=max)
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing = egui::vec2(0., 0.);
                if self.tab != Tab::Chapters || !reader.search.hits.is_empty() {
                    ui.horizontal(|ui| {
                        for (tab, title) in [
                            (Tab::Chapters, "目录"),
                            (Tab::Marks, "书签"),
                            (Tab::Matches, "搜索"),
                        ] {
                            if ui
                                .add_sized(
                                    [ui.max_rect().width() / 3., 28.],
                                    Button::selectable(self.tab == tab, title),
                                )
                                .clicked()
                            {
                                self.tab = tab;
                                self.reveal = true;
                            }
                        }
                    });
                    ui.separator();
                }
                let tab = self.tab;
                let (count, selected) = match tab {
                    Tab::Chapters => (reader.book.chapters.len(), Some(reader.chapter())),
                    Tab::Marks => (
                        marks.len(),
                        self.history
                            .current()
                            .bookmark_in_view(reader.view.top_line(), reader.view.position()),
                    ),
                    Tab::Matches => (
                        reader.search.hits.len(),
                        reader.search.active().map(|_| reader.search.selected),
                    ),
                };
                if count == 0 {
                    ui.weak(if tab == Tab::Marks {
                        commands::EMPTY_BOOKMARKS
                    } else {
                        commands::EMPTY_MATCHES
                    });
                }
                let mut scroll = ScrollArea::vertical().id_salt(tab);
                let mut start = 0;
                let mut rows = count;
                if tab == Tab::Matches && count > SEARCH_GROUP_SIZE {
                    if self.reveal {
                        self.search_group = selected.unwrap_or_default() / SEARCH_GROUP_SIZE;
                    }
                    if search_groups(ui, &mut self.search_group, count) {
                        scroll = scroll.vertical_scroll_offset(0.);
                    }
                    start = self.search_group * SEARCH_GROUP_SIZE;
                    rows = (count - start).min(SEARCH_GROUP_SIZE);
                }
                let row_height = if tab == Tab::Marks { 48. } else { 30. };
                let focus_mark = self.reveal && tab == Tab::Marks;
                let chapter_window = ui.id().with("chapter-window");
                if self.reveal {
                    let y = selected.unwrap_or_default().saturating_sub(start) as f32
                        * (row_height + ui.spacing().item_spacing.y);
                    scroll =
                        scroll.vertical_scroll_offset((y - ui.available_height() * 0.4).max(0.));
                    self.reveal = false;
                } else if let (Tab::Chapters, Some(current)) = (tab, selected)
                    && let Some(previous) = ui.data(|d| d.get_temp::<ChapterWindow>(chapter_window))
                    && let Some(offset) = previous.follow(ui, current, row_height)
                {
                    scroll = scroll.vertical_scroll_offset(offset);
                }
                let list = scroll.show_rows(ui, row_height, rows, |ui, visible| {
                    for local in visible {
                        let i = start + local;
                        let (offset, label) = match tab {
                            Tab::Chapters => {
                                let chapter = &reader.book.chapters[i];
                                (chapter.offset, chapter.label().to_owned())
                            }
                            Tab::Marks => (marks[i], reader.book.bookmark_label(marks[i])),
                            Tab::Matches => {
                                let offset = reader.search.hits.get(i).unwrap();
                                (offset, excerpt(&reader.book.text, offset))
                            }
                        };
                        let row = ui
                            .push_id((tab, offset), |ui| {
                                sidebar_row(ui, selected == Some(i), &label, row_height)
                                    .on_hover_ui(|ui| {
                                        if tab == Tab::Matches {
                                            ui.label(
                                                reader.book.chapters
                                                    [reader.book.chapter_at(offset)]
                                                .label(),
                                            );
                                        }
                                        ui.label(&label);
                                        if tab == Tab::Marks {
                                            ui.label(format!(
                                                "进度: {:.2}%",
                                                reader.book.percent(offset)
                                            ));
                                        }
                                    })
                            })
                            .inner;
                        if tab == Tab::Marks && ui.is_rect_visible(row.rect) {
                            if row.clicked() || (focus_mark && selected == Some(i)) {
                                row.request_focus();
                            }
                            if row.has_focus()
                                && selected == Some(i)
                                && !self.confirm_clear
                                && self.rule_edit.is_none()
                                && ui.input_mut(|input| {
                                    input.consume_key(egui::Modifiers::NONE, Key::Delete)
                                })
                            {
                                remove = Some(i);
                            }
                            row.context_menu(|ui| {
                                if ui.button("删除书签").clicked() {
                                    remove = Some(i);
                                    ui.close();
                                }
                            });
                        }
                        if row.clicked() {
                            if tab == Tab::Matches {
                                reader.select_match(i);
                            } else if tab != Tab::Chapters || selected != Some(i) {
                                reader.view.jump(offset);
                            }
                        }
                    }
                });
                if let (Tab::Chapters, Some(selected)) = (tab, selected) {
                    let top = list.state.offset.y;
                    let viewport = egui::Rangef::new(top, top + list.inner_rect.height());
                    ui.data_mut(|d| {
                        d.insert_temp(chapter_window, ChapterWindow { selected, viewport })
                    });
                }
            });
        self.history.preferences.sidebar_width = panel.response.rect.width();
        if let Some(i) = remove {
            self.history.remove_bookmark(i);
            self.feedback = Some(Notice::bookmark(false));
            self.changed();
        }
    }

    fn apply_rule(&mut self, ctx: &egui::Context, rule: &str) -> Result<(), book::BookError> {
        match RuleChange::prepare(&self.history, self.reader.is_some(), rule.to_owned())? {
            RuleChange::Unchanged => {}
            RuleChange::Default(rule) => {
                self.history.default_rule = rule;
                self.changed();
            }
            RuleChange::Reload(request) => self.start_open(ctx, request),
        }
        Ok(())
    }

    pub(super) fn dialogs(&mut self, ctx: &egui::Context) {
        if self.confirm_clear {
            let keep = self.reader.is_some();
            let count = self.history.recent.len();
            let dialog = egui::Modal::new(egui::Id::new("confirm_clear")).show(ctx, |ui| {
                ui.heading(format!("清空 {count} 条最近阅读记录？"));
                ui.label(if keep {
                    "保留当前书籍、原文件、阅读进度和书签。"
                } else {
                    "保留原文件、阅读进度和书签。"
                });
                ui.horizontal(|ui| {
                    if ui.button("取消").clicked() {
                        ui.close();
                    }
                    if ui.button("清空记录").clicked() {
                        self.history.clear_recent(keep);
                        self.changed();
                        ui.close();
                    }
                });
            });
            if dialog.should_close() {
                self.confirm_clear = false;
            }
        }
        if let Some(mut rule) = self.rule_edit.take() {
            let mut applied = false;
            let mut open = true;
            Window::new("章节规则")
                .open(&mut open)
                .collapsible(false)
                .show(ctx, |ui| {
                    ui.label("匹配章节标题，留空保持不变");
                    let mut edit = TextEdit::singleline(&mut rule)
                        .desired_width(360.)
                        .hint_text("^第[0-9]+章")
                        .show(ui);
                    let field = edit.response;
                    if !ui.memory(|m| m.areas().visible_last_frame(&ui.layer_id())) {
                        field.request_focus();
                        if rule == book::DEFAULT_CHAPTER_RULE {
                            edit.state.cursor.set_char_range(Some(
                                egui::text::CCursorRange::select_all(&edit.galley),
                            ));
                            edit.state.store(ctx, field.id);
                        }
                    }
                    ui.horizontal(|ui| {
                        if ui.button("恢复默认").clicked() {
                            rule = book::DEFAULT_CHAPTER_RULE.to_owned();
                            field.request_focus();
                        }
                        if ui.button("应用").clicked()
                            || field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter))
                        {
                            match self.apply_rule(ctx, &rule) {
                                Ok(()) => applied = true,
                                Err(e) => {
                                    self.notice = Some(e.to_string());
                                    field.request_focus();
                                }
                            }
                        }
                    });
                });
            if open && !applied {
                self.rule_edit = Some(rule);
            }
        }
    }
}
