use std::path::PathBuf;

use eframe::egui::{
    self, Button, Frame, Key, Label, Panel, RichText, ScrollArea, Slider, TextEdit, Ui, Window,
};

use super::{App, Tab};
use crate::{book, history::Preferences, reader::excerpt};
use txtreader_core::{commands, theme::Theme};

// Bound show_rows coordinates so f32 rounding cannot hide the last matches.
const SEARCH_GROUP_SIZE: usize = 100_000;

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

impl App {
    fn recent(&mut self, ui: &mut Ui) -> Option<PathBuf> {
        let mut selected = None;
        if self.history.recent.is_empty() {
            ui.weak("暂无阅读记录");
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
                selected = Some(item.path().to_owned());
            }
        }
        let count = self.history.recent.len();
        if count > 0
            && ui
                .button(commands::clear_label(count, false))
                .on_hover_text("保留当前书籍和已保存的进度、书签")
                .clicked()
        {
            self.confirm_clear = true;
            if self.reader.is_some() {
                ui.close();
            }
        }
        selected
    }

    pub(super) fn welcome(&mut self, ui: &mut Ui) {
        ScrollArea::vertical().show(ui, |ui| {
            let empty = self.history.recent.is_empty();
            let height = ui.available_height();
            ui.add_space(if empty {
                (height * 0.5 - 86.).max(12.)
            } else {
                height * 0.12
            });
            ui.horizontal_top(|ui| {
                ui.add_space(((ui.available_width() - 440.) * 0.5).max(0.));
                ui.vertical(|ui| {
                    ui.set_max_width(440.);
                    ui.label(RichText::new("开始阅读").size(32.).strong());
                    ui.add_space(6.);
                    ui.label("选择一本 txt 小说，或者把文件拖进窗口。");
                    ui.add_space(6.);
                    let palette = self.history.preferences.theme.palette();
                    let open = Button::new(
                        RichText::new("打开文件")
                            .color(crate::appearance::rgb(palette.accent_text)),
                    )
                    .fill(crate::appearance::rgb(palette.accent));
                    if ui
                        .add_sized([96., 38.], open)
                        .on_hover_text("Ctrl+O")
                        .clicked()
                    {
                        self.choose(ui.ctx());
                    }
                    if !self.history.recent.is_empty() {
                        ui.add_space(32.);
                        ui.strong("最近阅读");
                        ui.add_space(6.);
                        if let Some(path) = self.recent(ui) {
                            self.open(ui.ctx(), path);
                        }
                    }
                });
            });
        });
    }

    pub(super) fn toolbar(&mut self, ui: &mut Ui) {
        Panel::top("tools")
            .frame(Frame::side_top_panel(ui.style()).inner_margin(8))
            .show(ui, |ui| {
                if !self.fullscreen {
                    ui.horizontal(|ui| self.reading_tools(ui));
                }
                if self.reader.is_none() {
                    return;
                }
                if self.focus_search {
                    self.search_open = true;
                }
                if self.search_open {
                    ui.horizontal(|ui| self.find_bar(ui));
                }
            });
    }

    fn reading_tools(&mut self, ui: &mut Ui) {
        if ui.button("打开").on_hover_text("Ctrl+O").clicked() {
            self.choose(ui.ctx());
        }
        ui.menu_button("最近", |ui| {
            ui.set_width(260.);
            ScrollArea::vertical().max_height(280.).show(ui, |ui| {
                if let Some(path) = self.recent(ui) {
                    self.open(ui.ctx(), path);
                    ui.close();
                }
            });
        });
        if self.reader.is_none() {
            for label in ["目录", "上章", "下章", "书签"] {
                ui.add_enabled(false, Button::new(label));
            }
            return;
        }
        if ui
            .toggle_value(&mut self.history.preferences.sidebar, "目录")
            .changed()
        {
            self.reveal = true;
        }
        let reader = self.reader.as_mut().unwrap();
        for (label, step) in [("上章", -1), ("下章", 1)] {
            if ui.button(label).clicked() {
                reader.change_chapter(step);
                self.tab = Tab::Chapters;
                self.reveal = true;
            }
        }
        let line = reader.view.top_line();
        let marked = self
            .history
            .current()
            .bookmark_on_line(line.clone())
            .is_some();
        if ui
            .selectable_label(marked, "书签")
            .on_hover_text(format!("{}  M", commands::mark_label(marked)))
            .clicked()
        {
            self.toggle_mark(line);
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.menu_button("更多", |ui| {
                if ui.button("章节规则    Ctrl+R").clicked() {
                    self.rule_edit = Some(self.history.current().rule.clone());
                    ui.close();
                }
                if ui.button("全屏    Ctrl+P").clicked() {
                    self.fullscreen(ui.ctx());
                    ui.close();
                }
            });
            let reader = self.reader.as_mut().unwrap();
            if reader.scrolling {
                let prefs = &mut self.history.preferences;
                for (name, delta) in [("加速", 1), ("减速", -1)] {
                    if ui
                        .button(name)
                        .on_hover_text(format!("每 {} 毫秒滚动 1 像素", prefs.scroll_interval_ms()))
                        .clicked()
                    {
                        prefs.adjust_speed(delta);
                    }
                }
            }
            if ui
                .selectable_label(
                    reader.scrolling,
                    if reader.scrolling { "暂停" } else { "滚动" },
                )
                .on_hover_text("自动滚动  F5")
                .clicked()
            {
                reader.scrolling = !reader.scrolling;
            }
            if ui.button("排版").clicked() {
                self.settings = true;
            }
            if ui
                .selectable_label(self.search_open, "搜索")
                .on_hover_text("全文搜索  /")
                .clicked()
            {
                self.search_open = !self.search_open;
                self.focus_search = self.search_open;
            }
        });
    }

    fn find_bar(&mut self, ui: &mut Ui) {
        let mut field = TextEdit::singleline(&mut self.input)
            .desired_width((ui.available_width() - 298.).max(90.))
            .hint_text("搜索…")
            .show(ui);
        let response = field.response;
        if std::mem::take(&mut self.focus_search) {
            response.request_focus();
            field
                .state
                .cursor
                .set_char_range(Some(egui::text::CCursorRange::select_all(&field.galley)));
            field.state.store(ui.ctx(), response.id);
        }
        let submitted = ui.button("查找").clicked()
            || (response.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)));
        if submitted {
            self.search_open = !self.fullscreen && !self.input.is_empty();
        }
        if submitted || (response.changed() && self.input.is_empty()) {
            self.search();
        }
        let reader = self.reader.as_mut().unwrap();
        for cmd in commands::MATCHES {
            if ui
                .add_enabled(!reader.search.hits.is_empty(), Button::new(cmd.label))
                .on_hover_text(cmd.shortcut)
                .clicked()
            {
                reader.next_match(matches!(
                    cmd.action,
                    txtreader_core::Action::NextMatch(true)
                ));
                self.reveal = true;
            }
        }
        if ui.button("关闭查找").clicked() {
            self.input.clear();
            self.search();
            self.search_open = false;
        }
    }

    pub(super) fn notifications(&mut self, ui: &mut Ui) {
        if self.notice.is_some() || (self.opening.busy() || self.searches.busy()) {
            Panel::top("notice").show(ui, |ui| {
                ui.horizontal(|ui| {
                    if self.opening.busy() || self.searches.busy() {
                        ui.spinner();
                        ui.label(if self.opening.busy() {
                            "正在读取…"
                        } else {
                            "正在查找…"
                        });
                    }
                    if let Some(message) = &self.notice {
                        if ui.button("关闭").clicked() {
                            self.notice = None;
                        } else {
                            ui.colored_label(ui.visuals().error_fg_color, message);
                        }
                    }
                });
            });
        }
    }

    pub(super) fn status(&mut self, ui: &mut Ui) {
        let reader = self.reader.as_ref().unwrap();
        let index = reader.chapter();
        let chapters = &reader.book.chapters;
        let progress = reader.book.percent(reader.view.top_line().start);
        let mut change = None;
        Panel::bottom("progress").show(ui, |ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(format!("进度: {progress:.2}%"));
                if !reader.search.hits.is_empty() {
                    ui.separator();
                    ui.label(reader.search.position_label());
                }
                ui.separator();
                ui.menu_button(reader.book.encoding, |ui| {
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
                })
                .response
                .on_hover_text("使用指定编码重新打开");
                ui.separator();
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    let empty_search = self.tab == Tab::Matches
                        && !reader.search.query.is_empty()
                        && reader.search.hits.is_empty();
                    let title = if empty_search {
                        commands::NO_RESULTS
                    } else {
                        &chapters[index].title
                    };
                    ui.add(Label::new(title).truncate());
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
        let max = (ui.available_width() - 320.).clamp(200., 600.);
        let sidebar = crate::appearance::rgb(self.history.preferences.theme.palette().sidebar);
        let panel = Panel::left("sidebar")
            .frame(Frame::side_top_panel(ui.style()).fill(sidebar))
            .resizable(true)
            .default_size(self.history.preferences.sidebar_width)
            .size_range(200.0..=max)
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing = egui::vec2(0., 0.);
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
                let row_height = 30.;
                let focus_mark = self.reveal && tab == Tab::Marks;
                if self.reveal {
                    let y = selected.unwrap_or_default().saturating_sub(start) as f32
                        * (row_height + ui.spacing().item_spacing.y);
                    scroll =
                        scroll.vertical_scroll_offset((y - ui.available_height() * 0.4).max(0.));
                    self.reveal = false;
                }
                scroll.show_rows(ui, row_height, rows, |ui, visible| {
                    for local in visible {
                        let i = start + local;
                        let (offset, label) = match tab {
                            Tab::Chapters => {
                                let chapter = &reader.book.chapters[i];
                                (chapter.offset, chapter.title.clone())
                            }
                            Tab::Marks => (marks[i], reader.book.bookmark_label(marks[i])),
                            Tab::Matches => {
                                let offset = reader.search.hits.get(i).unwrap();
                                (offset, excerpt(&reader.book.text, offset))
                            }
                        };
                        let row = ui
                            .push_id((tab, offset), |ui| {
                                ui.add_sized(
                                    [ui.available_width(), row_height],
                                    Button::selectable(selected == Some(i), &label)
                                        .right_text("")
                                        .truncate(),
                                )
                                .on_hover_ui(|ui| {
                                    if tab == Tab::Matches {
                                        ui.label(
                                            &reader.book.chapters[reader.book.chapter_at(offset)]
                                                .title,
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
                                && !self.fullscreen
                                && !self.confirm_clear
                                && self.rule_edit.is_none()
                                && !self.settings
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
                            } else {
                                reader.view.jump(offset);
                            }
                        }
                    }
                });
            });
        self.history.preferences.sidebar_width = panel.response.rect.width();
        if let Some(i) = remove {
            self.history.current_mut().bookmarks.remove(i);
            self.changed();
        }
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
        Window::new("阅读排版")
            .open(&mut self.settings)
            .resizable(false)
            .collapsible(false)
            .show(ctx, |ui| {
                preferences(ui, &mut self.history.preferences);
            });
        if let Some(mut rule) = self.rule_edit.take() {
            let mut applied = false;
            let mut open = true;
            Window::new("章节规则")
                .open(&mut open)
                .collapsible(false)
                .show(ctx, |ui| {
                    ui.label("匹配章节标题，留空使用默认规则");
                    ui.add(
                        TextEdit::singleline(&mut rule)
                            .desired_width(360.)
                            .hint_text("^第[0-9]+章"),
                    );
                    ui.horizontal(|ui| {
                        if ui.button("恢复默认").clicked() {
                            rule.clear();
                        }
                        if ui.button("应用").clicked() {
                            let reader = self.reader.as_mut().unwrap();
                            match book::chapters(&reader.book.text, &rule) {
                                Ok(chapters) => {
                                    reader.book.chapters = chapters;
                                    self.history.default_rule.clone_from(&rule);
                                    self.history.current_mut().rule = rule.clone();
                                    self.tab = Tab::Chapters;
                                    self.reveal = true;
                                    applied = true;
                                    self.changed();
                                }
                                Err(e) => self.notice = Some(e.to_string()),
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

fn preferences(ui: &mut Ui, prefs: &mut Preferences) {
    ui.horizontal(|ui| {
        ui.label("界面");
        for theme in Theme::ALL {
            ui.selectable_value(&mut prefs.theme, theme, theme.name());
        }
    });
    ui.horizontal(|ui| {
        use txtreader_core::background::PAPERS;
        ui.label("纸色");
        ui.add_enabled_ui(!prefs.dynamic, |ui| {
            egui::ComboBox::from_id_salt("paper")
                .selected_text(PAPERS[prefs.background()].0)
                .show_ui(ui, |ui| {
                    for (i, (name, _, _)) in PAPERS.iter().enumerate() {
                        if ui
                            .selectable_label(prefs.background() == i, *name)
                            .clicked()
                        {
                            prefs.set_background(i);
                        }
                    }
                });
        });
        ui.checkbox(&mut prefs.dynamic, "动态背景");
    });
    egui::ComboBox::from_label("正文字体")
        .selected_text(if prefs.font_family.is_empty() {
            "自动选择"
        } else {
            &prefs.font_family
        })
        .show_ui(ui, |ui| {
            ui.selectable_value(&mut prefs.font_family, String::new(), "自动选择");
            for name in crate::appearance::font_names() {
                ui.selectable_value(&mut prefs.font_family, name.clone(), name);
            }
        });
    ui.add(
        Slider::new(&mut prefs.font_size, 12.0..=96.)
            .integer()
            .text("字号"),
    );
    ui.add(Slider::new(&mut prefs.line_spacing, 1.0..=3.).text("行距"));
    ui.add(
        Slider::new(&mut prefs.letter_spacing, 0.0..=12.)
            .step_by(0.5)
            .text("字距"),
    );
    ui.add(
        Slider::new(&mut prefs.width, 320.0..=4096.)
            .integer()
            .text("正文宽度"),
    );
}
