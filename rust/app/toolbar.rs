use super::{App, Notice};
use eframe::egui::{self, Button, Frame, Key, Panel, ScrollArea, TextEdit, Ui};
use txtreader_core::{
    Action,
    background::PAPERS,
    commands, history,
    toolbar::{self, Tool},
};

fn icon(ui: &Ui, tool: Tool, scrolling: bool, dynamic: bool) -> egui::Image<'static> {
    let id = egui::Id::new(("toolbar-icon", tool, tool == Tool::Scroll && scrolling));
    let texture = ui
        .ctx()
        .data(|data| data.get_temp::<egui::TextureHandle>(id))
        .unwrap_or_else(|| {
            let image = egui::ColorImage::from_rgba_unmultiplied(
                [36, 36],
                &tool.rgba(scrolling, 0xffffff, 36),
            );
            let texture = ui
                .ctx()
                .load_texture(tool.label(scrolling), image, Default::default());
            ui.ctx()
                .data_mut(|data| data.insert_temp(id, texture.clone()));
            texture
        });
    egui::Image::new((texture.id(), egui::Vec2::splat(18.)))
        .alt_text(tool.hint(scrolling, dynamic))
        .tint(ui.visuals().text_color())
}

impl App {
    pub(super) fn toolbar(&mut self, ui: &mut Ui) {
        Panel::top("tools")
            .frame(Frame::side_top_panel(ui.style()).inner_margin(6))
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.x = 0.;
                ui.visuals_mut().selection.bg_fill =
                    egui::Color32::from_rgba_unmultiplied(64, 134, 217, 42);
                ui.spacing_mut().button_padding.x = 2.;
                for font in ui.style_mut().text_styles.values_mut() {
                    font.size = 13.;
                }
                let scrolling = self.reader.as_ref().is_some_and(|r| r.view.scrolling);
                let widths = Tool::ALL.map(|tool| {
                    let label = ui.painter().layout_no_wrap(
                        tool.label(scrolling).into(),
                        egui::FontId::proportional(13.),
                        ui.visuals().text_color(),
                    );
                    (label.size().x.ceil() + 8.).max(toolbar::text_width(tool) as f32)
                });
                let available = ui.available_width() - 24.;
                let compact = available < widths.iter().sum::<f32>() + toolbar::SEARCH_MIN as f32;
                let cells = if compact {
                    [toolbar::ICON_WIDTH as f32; Tool::ALL.len()]
                } else {
                    widths
                };
                let search = (available - cells.iter().sum::<f32>())
                    .clamp(toolbar::SEARCH_MIN as f32, toolbar::SEARCH_MAX as f32);
                ui.horizontal(|ui| {
                    ui.set_height(toolbar::HEIGHT as f32 - 12.);
                    for (tool, width) in Tool::ALL.into_iter().zip(cells) {
                        if tool.separator_before() {
                            ui.add(egui::Separator::default().spacing(8.));
                        }
                        if tool == Tool::Previous {
                            self.search_open |= self.focus_search;
                            ui.add_enabled_ui(self.reader.is_some(), |ui| {
                                self.find_bar(ui, search)
                            });
                        }
                        let dynamic = self.history.preferences.dynamic;
                        let enabled = tool.enabled(
                            self.reader.is_some(),
                            dynamic,
                            self.reader
                                .as_ref()
                                .is_some_and(|r| !r.search.hits.is_empty()),
                        );
                        let button = if compact {
                            Button::image(icon(ui, tool, scrolling, dynamic))
                        } else {
                            Button::new(tool.label(scrolling))
                        };
                        let button = button
                            .min_size(egui::vec2(width, 28.))
                            .truncate()
                            .selected(tool.active(scrolling, dynamic))
                            .frame_when_inactive(tool.active(scrolling, dynamic));
                        let response = ui
                            .add_enabled(enabled, button)
                            .on_hover_text(tool.hint(scrolling, dynamic));
                        match tool {
                            Tool::Recent => {
                                egui::Popup::menu(&response).show(|ui| {
                                    ui.set_width(260.);
                                    ScrollArea::vertical().max_height(280.).show(ui, |ui| {
                                        if let Some(request) = self.recent(ui) {
                                            self.start_open(ui.ctx(), request);
                                            ui.close();
                                        }
                                    });
                                });
                            }
                            Tool::Font => {
                                egui::Popup::menu(&response)
                                    .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                                    .show(|ui| {
                                        ui.set_width(250.);
                                        self.font_picker.show(
                                            ui,
                                            &mut self.history.preferences,
                                            response.clicked(),
                                        );
                                    });
                            }
                            Tool::Open if response.clicked() => self.choose(ui.ctx()),
                            _ if response.clicked() => self.activate(tool.action().unwrap()),
                            _ => {}
                        }
                    }
                });
            });
    }

    pub(super) fn activate(&mut self, action: Action) {
        let prefs = &mut self.history.preferences;
        match action {
            Action::ToggleSidebar => {
                prefs.sidebar = !prefs.sidebar;
                self.reveal = true;
            }
            Action::Font(n) => prefs.font_size = history::FONT_SIZE.adjust(prefs.font_size, n),
            Action::Spacing(n) => {
                prefs.line_spacing = history::LINE_SPACING.adjust(prefs.line_spacing, n)
            }
            Action::LetterSpacing(n) => {
                prefs.letter_spacing = history::LETTER_SPACING.adjust(prefs.letter_spacing, n)
            }
            Action::Auto => {
                if let Some(r) = &mut self.reader {
                    r.view.scrolling = !r.view.scrolling;
                }
            }
            Action::Speed(n) => prefs.adjust_speed(n),
            Action::Dynamic => self.paper_cycle.toggle(prefs),
            Action::Background => {
                prefs.set_background((prefs.background() + 1) % PAPERS.len());
                self.feedback = Some(Notice::background(prefs.background()));
            }
            Action::Theme => {
                prefs.cycle_theme();
                self.feedback = Some(Notice::theme(prefs.theme));
            }
            Action::NextMatch(back) => {
                if let Some(r) = &mut self.reader {
                    r.next_match(back);
                    self.reveal = true;
                }
            }
            _ => unreachable!("toolbar action"),
        }
    }

    fn find_bar(&mut self, ui: &mut Ui, width: f32) {
        let clear = !self.input.is_empty();
        let mut field = TextEdit::singleline(&mut self.input)
            .desired_width(width - if clear { 30. } else { 10. })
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
        if clear
            && ui
                .add_sized([20., 22.], Button::new("×").frame(false))
                .on_hover_text("清除搜索")
                .clicked()
        {
            self.input.clear();
            self.search();
            response.request_focus();
        }
        let submitted = response.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        if submitted {
            self.search_open = commands::keep_search_open(self.fullscreen, &self.input);
        }
        if submitted || (response.changed() && self.input.is_empty()) {
            self.search();
        }
    }
}

#[derive(Default)]
pub(super) struct FontPicker {
    query: String,
    rows: Vec<&'static str>,
}

impl FontPicker {
    fn show(&mut self, ui: &mut Ui, prefs: &mut history::Preferences, opened: bool) {
        use history::{FONT_SIZE, PX_PER_POINT};
        ui.horizontal(|ui| {
            let label = ui.label("字号");
            let mut points = prefs.font_size / PX_PER_POINT;
            let size = egui::DragValue::new(&mut points)
                .range(FONT_SIZE.min / PX_PER_POINT..=FONT_SIZE.max / PX_PER_POINT)
                .speed(0.25)
                .suffix(" 磅");
            if ui.add(size).labelled_by(label.id).changed() {
                prefs.font_size = points * PX_PER_POINT;
            }
        });
        ui.separator();
        if opened {
            self.query.clear();
        }
        let input = ui.add(TextEdit::singleline(&mut self.query).hint_text("查找字体…"));
        if opened {
            input.request_focus();
        }

        let height = 24.;
        let mut list = ScrollArea::vertical().max_height(250.);
        if opened || input.changed() {
            let query = self.query.trim().to_lowercase();
            self.rows.clear();
            if query.is_empty() {
                self.rows.push("");
            }
            self.rows.extend(
                crate::appearance::font_names()
                    .iter()
                    .map(String::as_str)
                    .filter(|name| query.is_empty() || name.to_lowercase().contains(&query)),
            );
            let row = self
                .rows
                .iter()
                .position(|&name| query.is_empty() && name == prefs.font_family)
                .unwrap_or(0);
            let offset = row as f32 * (height + ui.spacing().item_spacing.y);
            list = list.vertical_scroll_offset((offset - 100.).max(0.));
        }
        let Some(&first) = self.rows.first() else {
            ui.weak("未找到字体");
            return;
        };
        if input.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) && !first.is_empty() {
            first.clone_into(&mut prefs.font_family);
            ui.close();
        }
        list.show_rows(ui, height, self.rows.len(), |ui, visible| {
            for &name in &self.rows[visible] {
                let label = if name.is_empty() {
                    "自动选择"
                } else {
                    name
                };
                let button = Button::selectable(name == prefs.font_family, label).truncate();
                if ui
                    .add_sized([ui.available_width(), height], button)
                    .on_hover_text(label)
                    .clicked()
                {
                    name.clone_into(&mut prefs.font_family);
                    ui.close();
                }
            }
        });
    }
}
