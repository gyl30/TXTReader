#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

mod editor;

use editor::Editor;
use gpui::{
    App, Bounds, ClipboardItem, Context, Div, ElementInputHandler, FocusHandle, HighlightStyle,
    KeyDownEvent, MouseButton, StyledText, Window, WindowBounds, WindowOptions, canvas, div,
    prelude::*, px, relative, rgb, size,
};
use std::{ops::Range, sync::Arc, time::Duration};
use txtreader_core::{Action, Desktop, Screen, Tab, commands, theme::Theme};

fn main() {
    gpui_platform::application().run(|cx: &mut App| {
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
        let bounds = Bounds::centered(None, size(px(1120.), px(780.)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            window_min_size: Some(size(px(820.), px(440.))),
            ..Default::default()
        };
        cx.open_window(options, |window, cx| cx.new(|cx| Reader::new(window, cx)))
            .detach_and_log_err(cx);
        cx.activate(true);
    })
}

struct Reader {
    core: Desktop,
    icons: [Arc<gpui::Image>; 4],
    focus: FocusHandle,
    editor: Editor,
    editing: Option<Field>,
    selection: Range<usize>,
    settings: bool,
    area: Option<(f32, f32)>,
    ticking: bool,
    fullscreen: bool,
}

#[derive(Clone, Copy)]
enum Field {
    Search,
    Rule,
}

#[derive(Clone)]
enum Command {
    Settings,
    Pick,
    Edit(Field),
    Submit,
    Cancel,
    Send(Action),
}

impl Reader {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        cx.spawn(async move |reader, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(100))
                    .await;
                if reader
                    .update(cx, |this, cx| {
                        if this.ticking {
                            this.core.dispatch(Action::Tick);
                            cx.notify();
                        }
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
        Self {
            focus,
            editor: Editor::default(),
            editing: None,
            selection: 0..0,
            core: Desktop::new(),
            icons: Theme::ALL.map(|mode| {
                Arc::new(gpui::Image::from_bytes(
                    gpui::ImageFormat::Svg,
                    mode.app_icon_svg().into_bytes(),
                ))
            }),
            area: None,
            settings: false,
            ticking: false,
            fullscreen: false,
        }
    }

    fn run(&mut self, command: Command, cx: &mut Context<Self>) {
        self.selection = 0..0;
        match command {
            Command::Settings => {
                self.settings = !self.settings;
                cx.notify();
                return;
            }
            Command::Pick => {
                let paths = cx.prompt_for_paths(gpui::PathPromptOptions {
                    files: true,
                    directories: false,
                    multiple: false,
                    prompt: Some("打开文本文件".into()),
                });
                cx.spawn(async move |reader, cx| {
                    if let Ok(Ok(Some(mut paths))) = paths.await
                        && let Some(path) = paths.pop()
                    {
                        let _ = reader.update(cx, |this, cx| {
                            this.run(Command::Send(Action::Open(path)), cx)
                        });
                    }
                })
                .detach();
            }
            Command::Edit(field) => {
                self.editing = Some(field);
                let screen = self.core.screen();
                self.editor.start(match field {
                    Field::Search => screen.query,
                    Field::Rule => screen.rule,
                });
                cx.notify();
                return;
            }
            Command::Submit => {
                let text = self.editor.text.clone();
                if let Some(field) = self.editing {
                    self.core.dispatch(match field {
                        Field::Rule => Action::Rule(text),
                        Field::Search => Action::Search(text),
                    });
                }
            }
            Command::Cancel => {}
            Command::Send(action) => self.core.dispatch(action),
        }
        self.editing = None;
        cx.notify();
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let stroke = &event.keystroke;
        let key = match stroke.key.as_str() {
            "space" => " ",
            key => key,
        };
        let ctrl = stroke.modifiers.control || stroke.modifiers.platform;
        if self.editing.is_some() {
            match (ctrl, key) {
                (_, "enter") => self.run(Command::Submit, cx),
                (_, "escape") => self.run(Command::Cancel, cx),
                (true, "a") => self.editor.select_all(),
                (true, "v") => {
                    if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
                        self.editor.replace(None, &text);
                    }
                }
                (true, "c" | "x") => {
                    cx.write_to_clipboard(ClipboardItem::new_string(self.editor.selected()));
                    if key == "x" {
                        self.editor.replace(None, "");
                    }
                }
                (_, "left" | "right" | "delete" | "backspace") => self.editor.move_cursor(
                    matches!(key, "left" | "backspace"),
                    matches!(key, "delete" | "backspace"),
                ),
                _ => return,
            }
            window.notify_text_input_changed(&self.focus);
        } else {
            match (ctrl, key) {
                (_, "escape") if !self.core.screen().query.is_empty() => {
                    self.run(Command::Send(Action::Search(String::new())), cx)
                }
                (_, "tab") => {
                    if stroke.modifiers.shift {
                        window.focus_prev(cx);
                    } else {
                        window.focus_next(cx);
                    }
                }
                (false, " ") if !self.focus.is_focused(window) => return,
                (true, "o") => self.run(Command::Pick, cx),
                (true, "r") => self.run(Command::Edit(Field::Rule), cx),
                (false, "/") => self.run(Command::Edit(Field::Search), cx),
                (true, "c") => {
                    let range = self.selection.start.min(self.selection.end)
                        ..self.selection.start.max(self.selection.end);
                    if let Some(part) = self.core.screen().body.get(range)
                        && !part.is_empty()
                    {
                        cx.write_to_clipboard(ClipboardItem::new_string(part.to_string()));
                    }
                }
                _ => {
                    if !self.core.key(key, ctrl, stroke.modifiers.shift) {
                        return;
                    }
                    self.selection = 0..0;
                }
            }
        }
        cx.stop_propagation();
        cx.notify();
    }

    fn toolbar(&self, s: &Screen, cx: &mut Context<Self>) -> Div {
        row()
            .child(gpui::img(self.icons[s.theme as usize].clone()).size(px(26.)))
            .child(button(s, "打开", Command::Pick, cx))
            .child(button(
                s,
                "最近",
                Command::Send(Action::Tab(Tab::Recent)),
                cx,
            ))
            .children(controls(s, commands::READING, cx))
            .child(div().flex_1())
            .child(button(s, "查找 /", Command::Edit(Field::Search), cx))
            .child(button(
                s,
                if self.settings {
                    "收起排版"
                } else {
                    "排版"
                },
                Command::Settings,
                cx,
            ))
            .when(s.scrolling, |r| {
                r.children(controls(s, commands::SPEED, cx))
            })
            .child(button(
                s,
                if s.scrolling {
                    "暂停"
                } else {
                    "自动滚动"
                },
                Command::Send(Action::Auto),
                cx,
            ))
            .child(button(s, "全屏", Command::Send(Action::Fullscreen), cx))
    }

    fn search_bar(&self, s: &Screen, cx: &mut Context<Self>) -> Div {
        let editing = self.editing.is_some();
        let rule = matches!(self.editing, Some(Field::Rule));
        let p = s.theme.palette();
        let mut field = div()
            .id("query")
            .role(gpui::Role::TextInput)
            .aria_label(if rule { "章节正则" } else { "全文查找" })
            .relative()
            .flex_1()
            .px_2()
            .py_1()
            .rounded(px(match s.theme {
                Theme::MacOs => 15.,
                Theme::Xp => 0.,
                _ => 5.,
            }))
            .border_1()
            .border_color(rgb(if editing { p.accent } else { p.border }))
            .bg(rgb(p.base))
            .text_color(rgb(if !editing && s.query.is_empty() {
                p.muted
            } else {
                p.text
            }))
            .truncate()
            .cursor_text()
            .child(if editing {
                self.editor.display()
            } else if s.query.is_empty() {
                "搜索全文   /".to_string()
            } else {
                s.query.clone()
            })
            .on_click(cx.listener(|this, _, _, cx| {
                if this.editing.is_none() {
                    this.run(Command::Edit(Field::Search), cx)
                }
            }));
        if editing {
            let reader = cx.entity().clone();
            let focus = self.focus.clone();
            field = field.child(
                canvas(
                    |_, _, _| (),
                    move |bounds, _, window, cx| {
                        window.handle_input(&focus, ElementInputHandler::new(bounds, reader), cx)
                    },
                )
                .absolute()
                .inset_0(),
            );
        }
        row()
            .child(if rule { "章节正则" } else { "全文查找" })
            .child(field)
            .child(button(
                s,
                if rule { "应用" } else { "查找" },
                if editing {
                    Command::Submit
                } else {
                    Command::Edit(Field::Search)
                },
                cx,
            ))
            .when(!rule && !s.query.is_empty(), |r| {
                r.children(controls(s, commands::MATCHES, cx))
            })
            .child(button(
                s,
                if rule { "取消" } else { "关闭查找" },
                if rule {
                    Command::Cancel
                } else {
                    Command::Send(Action::Search(String::new()))
                },
                cx,
            ))
    }

    fn sidebar(&self, s: &Screen, cx: &mut Context<Self>) -> Div {
        let p = s.theme.palette();
        let mut list = div().id("list").flex_1().overflow_y_scroll();
        for (index, title) in s.items.iter().enumerate() {
            list = list.child(
                div()
                    .id(("item", index))
                    .role(gpui::Role::Button)
                    .aria_label(title.clone())
                    .aria_selected(s.selected == Some(index))
                    .tab_index(0)
                    .focus_visible(move |v| v.border_1().border_color(rgb(p.accent)))
                    .py_1()
                    .px_2()
                    .w_full()
                    .cursor_pointer()
                    .text_color(rgb(if s.theme == Theme::Xp {
                        0x1c4ba0
                    } else {
                        p.text
                    }))
                    .when(s.selected == Some(index), |v| {
                        v.bg(rgb(p.accent))
                            .text_color(rgb(p.accent_text))
                            .when(s.theme == Theme::MacOs, |v| {
                                v.bg(gradient(0x4a83cb, 0x2459a8))
                            })
                    })
                    .when(s.selected != Some(index), |v| {
                        v.hover(move |v| v.bg(rgb(p.hover)))
                    })
                    .child(title.clone())
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.focus.focus(window, cx);
                        this.run(Command::Send(Action::Item(index)), cx)
                    })),
            );
        }
        let mut side = div()
            .flex()
            .flex_col()
            .w(px(232.))
            .bg(rgb(p.sidebar))
            .flex_none()
            .gap_2()
            .child(row().children(controls(s, commands::TABS, cx)))
            .child(list)
            .when(s.paged(), |side| {
                side.child(
                    row()
                        .child(button(s, "上组", Command::Send(Action::ListPage(-1)), cx))
                        .child(button(s, "下组", Command::Send(Action::ListPage(1)), cx)),
                )
            });
        match s.tab {
            Tab::Recent if s.clear_count > 0 => {
                side = side.child(button(
                    s,
                    "清空最近记录",
                    Command::Send(Action::ClearRecent),
                    cx,
                ))
            }
            Tab::Marks => {
                side = side.child(button(s, "删除书签", Command::Send(Action::DeleteMark), cx))
            }
            _ => {}
        }
        side
    }

    fn page(&self, s: &Screen, cx: &mut Context<Self>) -> Div {
        let selected = self.selection.start.min(self.selection.end)
            ..self.selection.start.max(self.selection.end);
        let runs = if !selected.is_empty() && s.body.get(selected.clone()).is_some() {
            vec![(selected, highlight(s.match_bg, s.match_fg))]
        } else {
            s.highlights
                .iter()
                .map(|r| {
                    (
                        r.clone(),
                        if s.active_hit == Some(r.start) {
                            highlight(s.match_bg, s.match_fg)
                        } else {
                            highlight(s.match_tint, s.ink)
                        },
                    )
                })
                .collect()
        };
        let text = StyledText::new(s.body.clone()).with_highlights(runs);
        let down = text.layout().clone();
        let drag = down.clone();
        div()
            .flex()
            .flex_1()
            .min_w_0()
            .justify_center()
            .p_4()
            .bg(rgb(s.paper))
            .overflow_hidden()
            .child(
                div()
                    .w_full()
                    .max_w(px(s.width))
                    .text_color(rgb(s.ink))
                    .text_size(px(s.font_size))
                    .line_height(px(s.font_size * s.line_spacing))
                    .cursor_text()
                    .child(text),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, e: &gpui::MouseDownEvent, _, cx| {
                    this.run(Command::Cancel, cx);
                    let index = down.index_for_position(e.position).unwrap_or_else(|i| i);
                    this.selection = index..index;
                }),
            )
            .on_mouse_move(cx.listener(move |this, e: &gpui::MouseMoveEvent, _, cx| {
                if e.dragging() {
                    this.selection.end = drag.index_for_position(e.position).unwrap_or_else(|i| i);
                    cx.notify();
                }
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, _, _, cx| this.run(Command::Send(Action::ToggleMark), cx)),
            )
            .on_scroll(cx.listener(|this, e: &gpui::ScrollEvent, _, cx| {
                let delta = e.delta.pixel_delta(px(18.)).y;
                this.run(
                    Command::Send(Action::Lines(-3 * f32::from(delta).signum() as i32)),
                    cx,
                );
            }))
    }
}

fn row() -> Div {
    div().flex().items_center().flex_none().gap_1()
}
fn highlight(color: u32, ink: u32) -> HighlightStyle {
    HighlightStyle {
        color: Some(rgb(ink).into()),
        background_color: Some(rgb(color).into()),
        ..Default::default()
    }
}
fn gradient(top: u32, bottom: u32) -> gpui::Background {
    gpui::linear_gradient(
        180.,
        gpui::linear_color_stop(rgb(top), 0.),
        gpui::linear_color_stop(rgb(bottom), 1.),
    )
}
fn button(
    s: &Screen,
    label: &'static str,
    cmd: Command,
    cx: &mut Context<Reader>,
) -> impl IntoElement + use<> {
    let p = s.theme.palette();
    let primary = matches!(cmd, Command::Pick | Command::Send(Action::Theme))
        || matches!(cmd, Command::Send(Action::Tab(tab)) if tab == s.tab);
    let enabled = !matches!(&cmd,Command::Send(action) if !s.enabled(action));
    let (background, edge, text, radius) = match s.theme {
        Theme::Xp => (
            gradient(0xffffff, 0xe0dcd0),
            if primary { 0xe5971e } else { 0x003c74 },
            p.text,
            3.,
        ),
        Theme::MacOs if primary => (gradient(0xd3e6fa, 0x7fb4ee), 0x44679b, p.text, 5.),
        Theme::MacOs => (gradient(0xffffff, 0xe9e9e9), 0x8e8e8e, p.text, 5.),
        _ if primary => (rgb(p.accent).into(), p.accent, p.accent_text, 5.),
        _ => (rgb(p.base).into(), p.border, p.text, 5.),
    };
    let highlight = if s.theme == Theme::Xp {
        0xe5971e
    } else {
        p.accent
    };
    let caption = match cmd {
        Command::Send(Action::ToggleMark) => s.mark_label().to_owned(),
        Command::Send(Action::ClearRecent) => s.clear_label(),
        Command::Send(Action::Theme) => format!("主题 · {}", s.theme.name()),
        Command::Send(Action::Dynamic) if s.dynamic => "静态".to_owned(),
        _ => label.to_owned(),
    };
    div()
        .id(label)
        .role(gpui::Role::Button)
        .aria_label(caption.clone())
        .flex_none()
        .rounded(px(radius))
        .border_1()
        .border_color(rgb(edge))
        .bg(background)
        .text_color(rgb(text))
        .px_2()
        .py_1()
        .when(matches!(cmd, Command::Send(Action::Theme)), |v| {
            v.w(px(148.)).text_center()
        })
        .when(!enabled, |v| v.opacity(0.55))
        .when(enabled, |v| {
            v.cursor_pointer()
                .tab_index(0)
                .focus_visible(move |v| v.border_2().border_color(rgb(highlight)))
                .hover(move |v| {
                    v.bg(rgb(p.hover))
                        .text_color(rgb(p.text))
                        .border_color(rgb(highlight))
                })
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.focus.focus(window, cx);
                    this.run(cmd.clone(), cx);
                }))
        })
        .child(caption)
}
fn controls(
    screen: &Screen,
    tools: impl IntoIterator<Item = commands::Command>,
    cx: &mut Context<Reader>,
) -> Vec<gpui::AnyElement> {
    tools
        .into_iter()
        .map(|c| button(screen, c.label, Command::Send(c.action), cx).into_any_element())
        .collect()
}

impl Render for Reader {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let viewport = window.viewport_size();
        let state = self.core.screen();
        let chrome = !state.fullscreen || self.editing.is_some();
        if self.fullscreen != state.fullscreen {
            self.fullscreen = state.fullscreen;
            window.toggle_fullscreen();
        }
        let width =
            f32::from(viewport.width) - 48. - if chrome && state.sidebar { 240. } else { 0. };
        let searching = self.editing.is_some() || !state.query.is_empty();
        let height = f32::from(viewport.height)
            - if chrome {
                166. + if self.settings { 40. } else { 0. } + if searching { 40. } else { 0. }
            } else {
                32.
            };
        let s = if self.area != Some((width, height)) {
            self.area = Some((width, height));
            self.core.dispatch(Action::Resize { width, height });
            self.core.screen()
        } else {
            state
        };
        self.ticking = s.dynamic || s.scrolling;
        window.set_window_title(&format!("{} · GPUI", s.title));
        let p = s.theme.palette();
        let mut ui = div()
            .track_focus(&self.focus)
            .tab_group()
            .tab_stop(false)
            .on_key_down(cx.listener(Self::key))
            .flex()
            .flex_col()
            .size_full()
            .gap_2()
            .text_size(px(15.))
            .line_height(px(22.))
            .bg(rgb(p.window))
            .text_color(rgb(p.text))
            .when(chrome, |v| {
                v.border(px(p.frame_width as f32))
                    .border_color(rgb(if window.is_window_active() {
                        p.frame
                    } else {
                        p.frame_inactive
                    }))
            });
        let mut center = div().flex().flex_1().gap_2().min_h_0();
        if chrome {
            ui = ui.p_2().child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .p_1()
                    .when(s.theme == Theme::Xp, |v| v.bg(gradient(0xfaf9f5, 0xe3dfcb)))
                    .when(s.theme == Theme::MacOs, |v| {
                        v.bg(gradient(0xcdcdcd, 0xb4b4b4))
                    })
                    .child(self.toolbar(&s, cx))
                    .when(self.settings, |v| {
                        v.child(
                            row()
                                .children(controls(
                                    &s,
                                    commands::APPEARANCE
                                        .into_iter()
                                        .filter(|c| !matches!(c.action, Action::LetterSpacing(_))),
                                    cx,
                                ))
                                .child(button(&s, "规则", Command::Edit(Field::Rule), cx)),
                        )
                    })
                    .when(searching, |v| v.child(self.search_bar(&s, cx))),
            );
            if s.sidebar {
                center = center.child(self.sidebar(&s, cx));
            }
        }
        ui = ui.child(center.child(self.page(&s, cx)));
        if chrome {
            let track = div()
                .id("progress")
                .role(gpui::Role::Slider)
                .aria_label("阅读进度")
                .aria_numeric_value(f64::from(s.progress) * 100.)
                .flex_1()
                .h(px(12.))
                .rounded_md()
                .bg(rgb(p.selected))
                .cursor_pointer()
                .child(
                    div()
                        .h_full()
                        .rounded_md()
                        .w(relative(s.progress))
                        .bg(rgb(p.accent)),
                )
                .on_click(cx.listener(|this, e: &gpui::ClickEvent, window, cx| {
                    let pos = (f32::from(e.position().x) - 58.)
                        / (f32::from(window.viewport_size().width) - 116.);
                    this.run(Command::Send(Action::Jump(pos.clamp(0., 1.))), cx);
                }));
            ui = ui
                .child(
                    row()
                        .child(button(&s, "上页", Command::Send(Action::Page(-1)), cx))
                        .child(track)
                        .child(button(&s, "下页", Command::Send(Action::Page(1)), cx)),
                )
                .child(div().truncate().child(s.status));
        }
        ui
    }
}
