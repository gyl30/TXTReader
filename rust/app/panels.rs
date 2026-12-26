use std::path::PathBuf;

use eframe::egui::{
    self, Button, Frame, Key, Label, Panel, RichText, ScrollArea, Slider, TextEdit, Ui, Window,
};

use super::{App, Tab};
use crate::{book, history::Preferences, reader::excerpt};
use txtreader_core::{commands, theme::Theme};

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
            ui.add_space(ui.available_height() * 0.14);
            ui.vertical_centered(|ui| {
                ui.set_max_width(420.);
                ui.label(
                    RichText::new("TXTReader")
                        .size(34.)
                        .strong()
                        .color(ui.visuals().hyperlink_color),
                );
                ui.add_space(8.);
                ui.label("将文本文件拖到窗口，或从本机选择");
                ui.add_space(12.);
                if ui
                    .add_sized([180., 42.], Button::new("打开文件   Ctrl+O"))
                    .clicked()
                {
                    self.choose(ui.ctx());
                }
                if ui
                    .button(format!(
                        "切换主题 · {}",
                        self.history.preferences.theme.name()
                    ))
                    .clicked()
                {
                    self.history.preferences.theme = self.history.preferences.theme.next();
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
    }

    pub(super) fn toolbar(&mut self, ui: &mut Ui) {
        if self.reader.is_none() {
            return;
        }
        Panel::top("tools")
            .frame(Frame::side_top_panel(ui.style()).inner_margin(8))
            .show(ui, |ui| {
                if !self.fullscreen {
                    ui.horizontal_wrapped(|ui| self.reading_tools(ui));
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
        ui.menu_button("打开", |ui| {
            ui.set_width(260.);
            if ui.button("打开文件    Ctrl+O").clicked() {
                ui.close();
                self.choose(ui.ctx());
            }
            ui.separator();
            ui.weak("最近阅读");
            ScrollArea::vertical().max_height(280.).show(ui, |ui| {
                if let Some(path) = self.recent(ui) {
                    self.open(ui.ctx(), path);
                    ui.close();
                }
            });
        });
        if ui
            .toggle_value(&mut self.history.preferences.sidebar, "侧栏")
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
            .selectable_label(marked, commands::mark_label(marked))
            .on_hover_text("切换书签  M")
            .clicked()
        {
            self.toggle_mark(line);
        }
        ui.separator();
        if ui
            .selectable_label(self.search_open, "查找")
            .on_hover_text("全文搜索  /")
            .clicked()
        {
            self.search_open = !self.search_open;
            self.focus_search = self.search_open;
        }
        if ui.button("排版").clicked() {
            self.settings = true;
        }
        let reader = self.reader.as_mut().unwrap();
        if reader.scrolling {
            if ui.button("暂停").on_hover_text("F5").clicked() {
                reader.scrolling = false;
            }
            ui.add(
                Slider::new(&mut self.history.preferences.speed, 1.0..=300.)
                    .integer()
                    .suffix(" px/s"),
            );
        }
        ui.menu_button("更多", |ui| {
            if !self.reader.as_ref().unwrap().scrolling && ui.button("自动滚动    F5").clicked()
            {
                self.reader.as_mut().unwrap().scrolling = true;
                ui.close();
            }
            if ui.button("章节规则    Ctrl+R").clicked() {
                self.rule_edit = Some(self.history.current().rule.clone());
                ui.close();
            }
            if ui.button("全屏    Ctrl+P").clicked() {
                self.fullscreen(ui.ctx());
                ui.close();
            }
        });
    }

    fn find_bar(&mut self, ui: &mut Ui) {
        ui.label("全文搜索");
        let mut field = TextEdit::singleline(&mut self.input)
            .desired_width((ui.available_width() - 375.).clamp(90., 440.))
            .hint_text("输入关键词，按回车查找")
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
        let submitted = response.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        if ui.button("查找").clicked() || submitted || (response.changed() && self.input.is_empty())
        {
            self.search();
        }
        let reader = self.reader.as_mut().unwrap();
        let search = &reader.search;
        if !search.query.is_empty() {
            if search.hits.is_empty() {
                ui.label("无结果");
            } else {
                ui.label(format!(
                    "{}/{}{}",
                    search.selected + 1,
                    search.hits.len(),
                    if search.truncated { "+" } else { "" }
                ));
                for cmd in commands::MATCHES {
                    if ui.button(cmd.label).on_hover_text(cmd.shortcut).clicked() {
                        reader.next_match(matches!(
                            cmd.action,
                            txtreader_core::Action::NextMatch(true)
                        ));
                        self.reveal = true;
                    }
                }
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
            ui.horizontal(|ui| {
                ui.strong(format!("{progress:.2}%"));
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
                ui.label(format!("{} / {} 章", index + 1, chapters.len()));
                ui.add(Label::new(&chapters[index].title).truncate());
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
                ui.horizontal(|ui| {
                    for (tab, title) in [
                        (Tab::Chapters, "目录"),
                        (Tab::Marks, "书签"),
                        (Tab::Matches, "结果"),
                    ] {
                        if ui.selectable_value(&mut self.tab, tab, title).clicked() {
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
                        "按 M 添加书签"
                    } else {
                        "暂无搜索结果"
                    });
                }
                let mut scroll = ScrollArea::vertical().id_salt(tab);
                let row_height = 30.;
                let focus_mark = self.reveal && tab == Tab::Marks;
                if self.reveal {
                    let y = selected.unwrap_or_default() as f32
                        * (row_height + ui.spacing().item_spacing.y);
                    scroll =
                        scroll.vertical_scroll_offset((y - ui.available_height() * 0.4).max(0.));
                    self.reveal = false;
                }
                scroll.show_rows(ui, row_height, count, |ui, rows| {
                    for i in rows {
                        let (offset, label) = match tab {
                            Tab::Chapters => {
                                let chapter = &reader.book.chapters[i];
                                (chapter.offset, chapter.title.clone())
                            }
                            Tab::Marks => (marks[i], excerpt(&reader.book.text, marks[i])),
                            Tab::Matches => {
                                let offset = reader.search.hits[i];
                                (offset, excerpt(&reader.book.text, offset))
                            }
                        };
                        let row = ui
                            .push_id((tab, offset), |ui| {
                                ui.add_sized(
                                    [ui.available_width(), row_height],
                                    Button::selectable(selected == Some(i), &label).truncate(),
                                )
                                .on_hover_text(&label)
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
        Slider::new(&mut prefs.font_size, 12.0..=48.)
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
        Slider::new(&mut prefs.width, 320.0..=1600.)
            .integer()
            .text("正文宽度"),
    );
}
