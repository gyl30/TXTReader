use super::{Bounds, Control, Panel as Tools, Reader};
use txtreader_core::{Action::*, Screen, Tab as Panel, commands};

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
        let p = self.theme.palette();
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
        self.canvas.label(
            Bounds(x + 8., y, w - 12., h),
            label,
            if !enabled {
                p.muted
            } else if selected && !(flat && entry) {
                p.accent_text
            } else {
                p.text
            },
        );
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
            let w = text.chars().count() as f32 * 14. + 18.;
            self.button(state, Bounds(x, y, w, 30.), text, cmd, false);
            x += w + 5.;
        }
        x
    }

    fn sidebar(&mut self, state: &Screen, top: f32, h: f32) {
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
        let footer = state.paged() || matches!(state.tab, Panel::Recent | Panel::Marks);
        let count = ((h - if footer { 80. } else { 40. }) / 32.) as usize;
        if !state.empty_hint.is_empty() {
            for (i, line) in state.empty_hint.lines().enumerate() {
                self.canvas.label(
                    Bounds(10., top + 38. + i as f32 * 24., self.sidebar - 20., 24.),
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
                    top + 38. + (i - self.list_offset) as f32 * 32.,
                    self.sidebar - 20.,
                    30.,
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

    pub fn paint(&mut self) -> Screen {
        use Control::{Find, Open as Browse, Rule as EditRule, Run, Toggle};
        let width = self.canvas.pixels.width() as f32 / self.canvas.scale;
        let height = self.canvas.pixels.height() as f32 / self.canvas.scale;
        self.controls.clear();
        let prefs = self.desktop.preferences();
        self.theme = prefs.theme;
        let p = self.theme.palette();
        self.canvas.fill(Bounds(0., 0., width, height), p.window);
        let tools = !self.desktop.fullscreen();
        let mut top = if tools { 8. } else { 0. };
        let split = width < 850.;
        if !tools {
            self.panel = Tools::Reading;
            if self.editor.is_none() {
                self.searching = false;
            }
        }
        let searching = self.editor.is_some() || (tools && self.searching);
        if tools {
            top += self.theme.caption(width).height + 38.;
            if self.panel != Tools::Reading {
                top += if split && self.panel == Tools::Settings {
                    76.
                } else {
                    38.
                };
            }
        }
        if searching {
            top += 40.;
        }
        self.sidebar = if self.desktop.sidebar_visible() {
            prefs.sidebar_width.min(width * 0.5)
        } else {
            0.
        };
        let h = height - top - if tools { 42. } else { 0. };
        let area = Bounds(self.sidebar, top, width - self.sidebar, h);
        let margin = (prefs.font_size * 0.75).min(area.2 * 0.1);
        let line_width = (area.2 - 2. * margin).min(prefs.column_width());
        self.desktop.dispatch(Resize {
            width: line_width,
            height: h - 36.,
        });
        let state = self.desktop.screen();
        if tools {
            let y = 8. + self.caption(width, &state.title);
            let reading = commands::READING.into_iter().map(|cmd| {
                let label = if matches!(cmd.action, ToggleMark) {
                    state.mark_label()
                } else {
                    cmd.label
                };
                (label, Run(cmd.action))
            });
            self.toolbar(
                &state,
                12.,
                y,
                [("打开", Browse), ("最近", Run(Tab(Panel::Recent)))]
                    .into_iter()
                    .chain(reading),
            );
            let x = width - if state.scrolling { 316. } else { 214. };
            let mut x = self.toolbar(
                &state,
                x,
                y,
                [
                    ("搜索", Find),
                    ("排版", Toggle(Tools::Settings)),
                    (if state.scrolling { "暂停" } else { "滚动" }, Run(Auto)),
                ],
            );
            if state.scrolling {
                x = self.toolbar(
                    &state,
                    x,
                    y,
                    commands::SPEED
                        .into_iter()
                        .map(|cmd| (cmd.label, Run(cmd.action))),
                );
            }
            self.toolbar(&state, x, y, [("更多", Toggle(Tools::More))]);
            match self.panel {
                Tools::More => {
                    self.toolbar(
                        &state,
                        width - 298.,
                        y + 38.,
                        [
                            ("章节规则", EditRule),
                            ("卷首", Run(Home)),
                            ("卷尾", Run(End)),
                            ("全屏", Run(Fullscreen)),
                        ],
                    );
                }
                Tools::Settings => {
                    for (row, cmds) in commands::APPEARANCE
                        .chunks(if split { 6 } else { 11 })
                        .enumerate()
                    {
                        let y = y + 38. * (row + 1) as f32;
                        let x = self.toolbar(
                            &state,
                            12.,
                            y,
                            cmds.iter().map(|cmd| (cmd.label, Run(cmd.action.clone()))),
                        );
                        if !split || row == 1 {
                            self.toolbar(&state, x, y, [("字体", Control::FontFamily)]);
                        }
                    }
                }
                Tools::Reading => {}
            }
        }
        if searching {
            let y = top - 40.;
            let input = Bounds(12., y, width - 304., 32.);
            self.canvas.fill(
                input,
                if self.editor.is_some() {
                    p.accent
                } else {
                    p.border
                },
            );
            self.canvas.fill(
                Bounds(input.0 + 1., y + 1., input.2 - 2., input.3 - 2.),
                p.base,
            );
            let label = match &self.editor {
                Some(editor) => format!(
                    "{}    {}{}{}▏",
                    match editor.field {
                        super::Field::Rule => "章节正则",
                        super::Field::Font => "字体（留空默认）",
                        super::Field::Find => "搜索正文",
                    },
                    if editor.selected { "【" } else { "" },
                    editor.input,
                    if editor.selected { "】" } else { "" }
                ),
                None => format!("搜索正文    {}", state.query),
            };
            self.canvas
                .label(Bounds(20., y, input.2 - 16., 32.), &label, p.text);
            let mut x = width - 280.;
            let settings = self
                .editor
                .as_ref()
                .is_some_and(|e| e.field != super::Field::Find);
            if self.editor.is_some() {
                x = self.toolbar(
                    &state,
                    x,
                    y,
                    [(if settings { "应用" } else { "查找" }, Control::Submit)],
                );
            } else {
                self.controls.push((input, Find));
            }
            if !settings {
                x = self.toolbar(
                    &state,
                    x,
                    y,
                    commands::MATCHES
                        .into_iter()
                        .map(|c| (c.label, Run(c.action))),
                );
                self.toolbar(&state, x, y, [("关闭查找", Run(Search(String::new())))]);
            }
        }
        if self.sidebar > 0. {
            self.canvas
                .fill(Bounds(0., top, self.sidebar, h), p.sidebar);
            self.sidebar(&state, top, h);
        }
        if !state.loaded {
            self.canvas.page = None;
            let x = self.sidebar + ((area.2 - 420.) * 0.5).max(20.);
            let y = top + h * 0.5 - 65.;
            self.canvas.text(
                Bounds(x, y, 260., 48.),
                "开始阅读",
                super::canvas::TextStyle {
                    size: 30.,
                    stride: 48.,
                    tracking: 0.,
                    ink: p.text,
                },
                None,
            );
            self.canvas.label(
                Bounds(x, y + 50., area.2 - 36., 28.),
                "选择一本 txt 小说，或者把文件拖进窗口。",
                p.muted,
            );
            self.button(
                &state,
                Bounds(x, y + 94., 86., 34.),
                "打开文件",
                Browse,
                true,
            );
            self.canvas.label(
                Bounds(12., height - 40., width - 24., 30.),
                &state.status,
                p.text,
            );
            if tools {
                self.frame_border(width, height);
            }
            return state;
        }
        self.canvas.fill(area, state.paper);
        let inset = (state.heading_space() - (state.line_height() - state.text_height()) / 2.)
            .clamp(0., (h * 0.25).max(0.));
        let body = Bounds(
            area.0 + (area.2 - line_width) * 0.5,
            top + inset,
            line_width,
            h - inset,
        );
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
        if !tools {
            self.draw_menu(&state, width, height);
            return state;
        }
        let bar = Bounds(0., height - 42., width, 4.);
        self.canvas.fill(bar, p.border);
        self.canvas
            .fill(Bounds(0., bar.1, state.progress * width, 4.), p.accent);
        self.controls.push((bar, Control::Progress(bar)));
        self.canvas.label(
            Bounds(12., height - 36., (width - 330.).max(1.), 30.),
            &state.chapter_label,
            p.text,
        );
        self.canvas.label(
            Bounds(width - 200., height - 36., 72., 30.),
            &state.search_label,
            p.text,
        );
        self.canvas.label(
            Bounds(width - 120., height - 36., 110., 30.),
            &state.progress_label,
            p.text,
        );
        self.toolbar(
            &state,
            width - 318.,
            height - 36.,
            [("上页", Run(Page(-1))), ("下页", Run(Page(1)))],
        );
        self.frame_border(width, height);
        self.draw_menu(&state, width, height);
        state
    }
}
