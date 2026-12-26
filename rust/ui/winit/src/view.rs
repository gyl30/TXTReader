use super::{Bounds, Control, Reader};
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
            Control::Rule | Control::Find => state.loaded,
            Control::Copy => self.canvas.selection.start != self.canvas.selection.end,
            _ => true,
        };
        let Bounds(x, y, w, h) = area;
        let p = self.theme.palette();
        self.canvas.fill(area, p.border);
        self.canvas.fill(
            Bounds(x + 1., y + 1., w - 2., h - 2.),
            if selected {
                p.accent
            } else if enabled && area.contains(self.pointer) {
                p.hover
            } else {
                p.base
            },
        );
        self.canvas.label(
            Bounds(x + 8., y, w - 12., h),
            label,
            if !enabled {
                p.muted
            } else if selected {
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
            ("最近", Panel::Recent),
            ("目录", Panel::Chapters),
            ("书签", Panel::Marks),
            ("结果", Panel::Matches),
        ]
        .into_iter()
        .enumerate()
        {
            self.button(
                state,
                Bounds(10. + i as f32 * 52., top, 48., 32.),
                name,
                Control::Run(Tab(tab)),
                state.tab == tab,
            );
        }
        let footer = state.paged() || matches!(state.tab, Panel::Recent | Panel::Marks);
        let count = ((h - if footer { 80. } else { 40. }) / 32.) as usize;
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
                    204.,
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
        use Control::{Find, Open as Browse, Rule as EditRule, Run, Settings};
        let width = self.canvas.pixels.width() as f32 / self.canvas.scale;
        let height = self.canvas.pixels.height() as f32 / self.canvas.scale;
        self.controls.clear();
        let prefs = self.desktop.preferences();
        self.theme = prefs.theme;
        let p = self.theme.palette();
        self.canvas.fill(Bounds(0., 0., width, height), p.window);
        let mut top = 8.;
        let tools = !self.desktop.fullscreen();
        let searching = self.editor.is_some() || (tools && self.searching);
        if tools {
            top += self.theme.caption(width).height + 38.;
            if self.settings {
                top += 38.;
            }
        }
        if searching {
            top += 40.;
        }
        self.sidebar = if self.desktop.sidebar_visible() {
            224.
        } else {
            0.
        };
        let h = height - top - 60.;
        let area = Bounds(self.sidebar, top, width - self.sidebar, h);
        let line_width = (area.2 - 48.).min(prefs.width);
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
                std::iter::once(("打开", Browse)).chain(reading).chain([
                    ("搜索", Find),
                    ("排版", Settings),
                    ("字体", Control::FontFamily),
                    ("章节规则", EditRule),
                ]),
            );
            if self.settings {
                self.toolbar(
                    &state,
                    12.,
                    y + 38.,
                    commands::APPEARANCE
                        .iter()
                        .map(|cmd| (cmd.label, Run(cmd.action.clone()))),
                );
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
                    "{}    {}▏",
                    match editor.field {
                        super::Field::Rule => "章节正则",
                        super::Field::Font => "字体（留空默认）",
                        super::Field::Find => "搜索正文",
                    },
                    editor.input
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
        self.canvas.fill(area, state.paper);
        let body = Bounds(
            area.0 + (area.2 - line_width) * 0.5,
            top + 18.,
            line_width,
            h - 36.,
        );
        self.canvas.text(
            body,
            &state.body,
            super::canvas::TextStyle {
                size: state.font_size,
                stride: state.font_size * state.line_spacing,
                tracking: state.letter_spacing,
                ink: state.ink,
            },
            Some(&state),
        );
        let bar = Bounds(0., height - 56., width, 6.);
        self.canvas.fill(bar, p.border);
        self.canvas
            .fill(Bounds(0., bar.1, state.progress * width, 6.), p.accent);
        self.controls.push((bar, Control::Progress(bar)));
        let mut x = self.toolbar(
            &state,
            12.,
            height - 40.,
            [
                ("卷首", Run(Home)),
                ("上页", Run(Page(-1))),
                (if state.scrolling { "暂停" } else { "滚动" }, Run(Auto)),
                ("下页", Run(Page(1))),
                ("卷尾", Run(End)),
                (
                    if state.fullscreen { "退出" } else { "全屏" },
                    Run(Fullscreen),
                ),
            ],
        );
        if state.scrolling {
            x = self.toolbar(
                &state,
                x,
                height - 40.,
                commands::SPEED
                    .iter()
                    .map(|c| (c.label, Run(c.action.clone()))),
            );
        }
        self.canvas.label(
            Bounds(x, height - 40., width - x - 12., 30.),
            &state.status,
            p.text,
        );
        if !state.fullscreen {
            self.frame_border(width, height);
        }
        self.draw_menu(&state, width, height);
        state
    }
}
