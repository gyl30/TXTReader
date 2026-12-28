use super::{Bounds, Control, Reader};
use txtreader_core::{
    Action::*,
    Screen, Tab as Panel,
    toolbar::{self, Tool},
};

impl Reader {
    pub(super) fn button(
        &mut self,
        state: &Screen,
        area: Bounds,
        label: &str,
        control: Control,
        selected: bool,
    ) {
        let enabled = match &control {
            Control::Run(action) => state.enabled(action),
            Control::Find => state.loaded,
            Control::Copy => self.canvas.selection.start != self.canvas.selection.end,
            _ => true,
        };
        let Bounds(x, y, w, h) = area;
        let p = self.theme.reader_palette(state.paper, state.ink);
        let flat = matches!(
            self.theme,
            txtreader_core::theme::Theme::Light | txtreader_core::theme::Theme::Dark
        ) && self.menu.is_none();
        let entry = matches!(control, Control::Run(Tab(_) | Item(_)));
        self.canvas
            .fill(area, if flat { p.window } else { p.border });
        self.canvas.fill(
            Bounds(x + 1., y + 1., w - 2., h - 2.),
            if flat && selected && entry {
                p.selected
            } else if selected {
                p.accent
            } else if enabled && area.contains(self.pointer) {
                p.hover
            } else if flat {
                if entry { p.sidebar } else { p.window }
            } else {
                p.base
            },
        );
        if flat && selected && entry {
            self.canvas.fill(
                if matches!(control, Control::Run(Tab(_))) {
                    Bounds(x, y + h - 2., w, 2.)
                } else {
                    Bounds(x, y, 3., h)
                },
                p.accent,
            );
        }
        let ink = if !enabled {
            p.muted
        } else if selected && !(flat && entry) {
            p.accent_text
        } else {
            p.text
        };
        if let Some((title, detail)) = label.split_once('\n') {
            self.canvas
                .label(Bounds(x + 4., y, w - 5., h / 2.), title, ink);
            self.canvas
                .label(Bounds(x + 4., y + h / 2., w - 5., h / 2.), detail, ink);
        } else {
            self.canvas.label(Bounds(x + 4., y, w - 5., h), label, ink);
        }
        if enabled {
            self.controls.push((area, control));
        }
    }

    fn toolbar<'a>(
        &mut self,
        state: &Screen,
        mut x: f32,
        y: f32,
        buttons: impl IntoIterator<Item = (&'a str, Control)>,
    ) -> f32 {
        for (text, cmd) in buttons {
            let w = text.chars().count() as f32 * 14. + 8.;
            self.button(state, Bounds(x, y, w, 30.), text, cmd, false);
            x += w + 2.;
        }
        x
    }

    fn sidebar(&mut self, state: &Screen, top: f32, h: f32) {
        if state.show_tabs() {
            for (i, (name, tab)) in [
                ("目录", Panel::Chapters),
                ("书签", Panel::Marks),
                ("搜索", Panel::Matches),
            ]
            .into_iter()
            .enumerate()
            {
                self.button(
                    state,
                    Bounds(i as f32 * self.sidebar / 3., top, self.sidebar / 3., 30.),
                    name,
                    Control::Run(Tab(tab)),
                    state.tab == tab,
                );
            }
        }
        let tab_height = if state.show_tabs() { 38. } else { 4. };
        let footer = state.paged() || matches!(state.tab, Panel::Recent | Panel::Marks);
        let row = if state.tab == Panel::Marks { 48. } else { 32. };
        let count = ((h - tab_height - if footer { 34. } else { 0. }) / row) as usize;
        if !state.empty_hint.is_empty() {
            for (i, line) in state.empty_hint.lines().enumerate() {
                self.canvas.label(
                    Bounds(
                        10.,
                        top + tab_height + i as f32 * 24.,
                        self.sidebar - 20.,
                        24.,
                    ),
                    line,
                    state.theme.palette().text,
                );
            }
        }
        self.list_extent = state.items.len().saturating_sub(count);
        self.list_offset = self.list_offset.min(self.list_extent);
        for (i, title) in state
            .items
            .iter()
            .enumerate()
            .skip(self.list_offset)
            .take(count)
        {
            self.button(
                state,
                Bounds(
                    10.,
                    top + tab_height + (i - self.list_offset) as f32 * row,
                    self.sidebar - 20.,
                    row - 2.,
                ),
                title,
                Control::Run(Item(i)),
                state.selected == Some(i),
            );
        }
        let y = top + h - 32.;
        let mut x = 12.;
        if state.paged() {
            x = self.toolbar(
                state,
                x,
                y,
                [
                    ("上组", Control::Run(ListPage(-1))),
                    ("下组", Control::Run(ListPage(1))),
                ],
            );
        }
        if state.tab == Panel::Marks {
            self.toolbar(state, x, y, [("删除书签", Control::Run(DeleteMark))]);
        } else if state.enabled(&ClearRecent) {
            self.toolbar(
                state,
                x,
                y,
                [(state.clear_label().as_str(), Control::Run(ClearRecent))],
            );
        }
    }

    fn command_row(&mut self, state: &Screen, width: f32, y: f32) -> Option<(Bounds, Tool)> {
        let mut hint = None;
        let p = state.theme.reader_palette(state.paper, state.ink);
        let settings = self
            .editor
            .as_ref()
            .is_some_and(|e| e.field != super::Field::Find);
        if settings {
            self.editor_field(state, Bounds(8., y, width - 80., 30.));
            self.button(
                state,
                Bounds(width - 68., y, 60., 30.),
                "应用",
                Control::Submit,
                false,
            );
            return None;
        }
        let compact = width < toolbar::TEXT_WIDTH as f32;
        let mut x = 6.;
        for tool in Tool::ALL {
            if tool.separator_before() {
                x += 8.;
            }
            let w = if compact {
                toolbar::ICON_WIDTH
            } else {
                toolbar::text_width(tool)
            } as f32;
            if tool == Tool::Previous {
                let field = toolbar::search_width(width as u32) as f32;
                self.editor_field(state, Bounds(x, y, field, 30.));
                x += field;
            }
            let area = Bounds(x, y, w, 30.);
            let active = tool.active(state.scrolling, state.dynamic);
            let enabled = state.tool_enabled(tool);
            if active || (enabled && area.contains(self.pointer)) {
                self.canvas
                    .fill(area, if active { p.selected } else { p.hover });
            }
            let color = if enabled { p.text } else { p.muted };
            if area.contains(self.pointer) && (compact || tool == Tool::Dynamic) {
                hint = Some((area, tool));
            }
            if compact {
                self.canvas.icon(area, tool, state.scrolling, color);
            } else {
                self.canvas
                    .command_label(area, tool.label(state.scrolling), color);
            }
            if enabled {
                let control = match tool {
                    Tool::Recent => Control::Recent(area),
                    Tool::Open => Control::Open,
                    Tool::Font => Control::FontFamily,
                    _ => Control::Run(tool.action().unwrap()),
                };
                self.controls.push((area, control));
            }
            x += w;
        }
        hint
    }

    fn editor_field(&mut self, state: &Screen, area: Bounds) {
        let p = state.theme.reader_palette(state.paper, state.ink);
        let Bounds(x, y, w, h) = area;
        self.canvas.fill(
            area,
            if self.editor.is_some() {
                p.accent
            } else {
                p.border
            },
        );
        self.canvas
            .fill(Bounds(x + 1., y + 1., w - 2., h - 2.), p.base);
        let (label, clear) = match &self.editor {
            Some(edit) => {
                let prefix = match edit.field {
                    super::Field::Rule => "章节正则  ",
                    super::Field::Font => "字体（留空默认）  ",
                    super::Field::Find => "",
                };
                let text = if edit.selected {
                    format!("【{}】", edit.input)
                } else {
                    format!("{}▏", edit.input)
                };
                (
                    format!("{prefix}{text}"),
                    edit.field == super::Field::Find && !edit.input.is_empty(),
                )
            }
            None => {
                if state.loaded {
                    self.controls.push((
                        Bounds(x, y, if state.query.is_empty() { w } else { w - 21. }, h),
                        Control::Find,
                    ));
                }
                if state.query.is_empty() {
                    ("搜索…".to_owned(), false)
                } else {
                    (state.query.to_string(), true)
                }
            }
        };
        self.canvas.label(
            Bounds(x + 5., y, w - if clear { 28. } else { 10. }, h),
            &label,
            p.text,
        );
        if clear {
            self.button(
                state,
                Bounds(x + w - 21., y + 2., 20., h - 4.),
                "×",
                Control::Run(Search(String::new())),
                false,
            );
        }
    }

    pub fn paint(&mut self) -> Screen {
        let width = self.canvas.pixels.width() as f32 / self.canvas.scale;
        let height = self.canvas.pixels.height() as f32 / self.canvas.scale;
        self.controls.clear();
        let prefs = self.desktop.preferences();
        self.theme = prefs.theme;

        let tools = !self.desktop.fullscreen();
        let mut top = 0.;
        if tools {
            top += self.theme.caption(width).height + toolbar::HEIGHT as f32;
        } else if self.editor.is_some() {
            top += 40.;
        }
        self.sidebar = if self.desktop.sidebar_visible() {
            txtreader_core::history::sidebar_width(prefs.sidebar_width, width)
        } else {
            0.
        };
        let h = height - top - if tools { 30. } else { 0. };
        let area = Bounds(self.sidebar, top, width - self.sidebar, h);
        let line_width = area.2.min(prefs.column_width());
        self.desktop.dispatch(Resize {
            width: line_width,
            height: h,
        });
        let state = self.desktop.screen();
        let p = self.theme.reader_palette(state.paper, state.ink);
        self.canvas.fill(Bounds(0., 0., width, height), p.window);
        if tools {
            let title = state
                .title
                .strip_suffix(" · TXTReader")
                .unwrap_or(&state.title);
            self.caption(width, title.trim_end_matches(".txt"), &p);
        }
        let hint = if tools || self.editor.is_some() {
            self.command_row(&state, width, top - 35.)
        } else {
            None
        };
        if self.sidebar > 0. {
            self.canvas
                .fill(Bounds(0., top, self.sidebar, h), p.sidebar);
            self.sidebar(&state, top, h);
        }
        self.canvas.fill(area, state.paper);
        if state.loaded {
            let body = Bounds(area.0 + (area.2 - line_width) * 0.5, top, line_width, h);
            self.canvas.text(
                body,
                &state.body,
                super::canvas::TextStyle {
                    size: state.font_size,
                    stride: state.line_height(),
                    tracking: state.letter_spacing,
                    ink: state.ink,
                },
                Some(&state),
            );
        } else {
            self.canvas.page = None;
        }
        self.splitter = (self.sidebar > 0.).then_some(Bounds(self.sidebar - 4., top, 8., h));
        if self.splitter.is_some() {
            self.canvas.fill(
                Bounds(self.sidebar - 1., top, 2., h),
                if self.resizing || self.on_splitter() {
                    p.accent
                } else {
                    p.border
                },
            );
        }
        if self.menu.is_none()
            && let Some((bounds, tool)) = hint
        {
            let label = tool.hint(state.scrolling, state.dynamic);
            let w = label.chars().count() as f32 * 14. + 12.;
            let x = bounds.0.min(width - w - 4.);
            self.canvas.fill(Bounds(x, top, w, 26.), p.border);
            self.canvas
                .fill(Bounds(x + 1., top + 1., w - 2., 24.), p.base);
            self.canvas
                .label(Bounds(x + 6., top, w - 8., 26.), label, p.text);
        }
        if !tools {
            self.draw_menu(&state, width, height);
            return state;
        }
        self.canvas.label(
            Bounds(12., height - 30., (width - 222.).max(1.), 30.),
            &state.chapter_label,
            p.text,
        );
        self.canvas.label(
            Bounds(width - 200., height - 30., 72., 30.),
            &state.search_label,
            p.text,
        );
        self.canvas.label(
            Bounds(width - 120., height - 30., 110., 30.),
            &state.progress_label,
            p.text,
        );
        self.frame_border(width, height);
        self.draw_menu(&state, width, height);
        state
    }
}
