#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

mod editor;
mod reading;
#[cfg(all(feature = "tray", target_os = "linux"))]
mod tray;

use editor::Editor;
use gpui::{
    App, Bounds, ClipboardItem, Context, Div, ElementInputHandler, FocusHandle, HighlightStyle,
    KeyDownEvent, MouseButton, StyledText, Window, WindowBounds, WindowOptions, canvas, div,
    prelude::*, px, relative, rgb, size,
};
use std::{ops::Range, rc::Rc, sync::Arc, time::Duration};
use txtreader_core::tracking::TrackedText;
use txtreader_core::{Action, Desktop, Screen, Tab, commands, theme::Theme};

fn window_options(bounds: WindowBounds) -> WindowOptions {
    WindowOptions {
        window_bounds: Some(bounds),
        window_min_size: Some(size(px(820.), px(440.))),
        ..Default::default()
    }
}

fn main() {
    gpui_platform::application().run(|cx: &mut App| {
        #[cfg(not(all(feature = "tray", target_os = "linux")))]
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
        let bounds = Bounds::centered(None, size(px(1120.), px(780.)), cx);
        cx.open_window(
            window_options(WindowBounds::Windowed(bounds)),
            |window, cx| {
                let reader = cx.new(|cx| Reader::new(window, cx));
                #[cfg(all(feature = "tray", target_os = "linux"))]
                tray::install(window, reader.clone(), cx);
                reader
            },
        )
        .detach_and_log_err(cx);
        cx.activate(true);
    })
}

struct Reader {
    core: Desktop,
    icons: [Arc<gpui::Image>; 4],
    focus: FocusHandle,
    mark_focus: FocusHandle,
    editor: Editor,
    editing: Option<Field>,
    searching: bool,
    menu: Option<reading::Menu>,
    selection: Range<usize>,
    book_revision: u64,
    body_revision: u64,
    settings: bool,
    area: Option<(f32, f32)>,
    ticking: bool,
    scrolling: bool,
    fullscreen: bool,
}

#[derive(Clone, Copy)]
enum Field {
    Search,
    Rule,
    Font,
}

#[derive(Clone)]
enum Command {
    Settings,
    Pick,
    Edit(Field),
    Submit,
    Cancel,
    Copy,
    Send(Action),
}

impl Reader {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        cx.spawn(async move |reader, cx| {
            let mut ms = 100;
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(ms))
                    .await;
                let Ok(next) = reader.update(cx, |this, cx| {
                    if this.ticking || this.core.busy() {
                        this.core.dispatch(Action::Tick);
                        cx.notify();
                    }
                    if this.scrolling { 25 } else { 100 }
                }) else {
                    break;
                };
                ms = next;
            }
        })
        .detach();
        Self {
            focus,
            mark_focus: cx.focus_handle(),
            editor: Editor::default(),
            editing: None,
            searching: false,
            menu: None,
            selection: 0..0,
            book_revision: 0,
            body_revision: 0,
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
            scrolling: false,
            fullscreen: false,
        }
    }

    fn run(&mut self, command: Command, cx: &mut Context<Self>) {
        self.menu = None;
        if !matches!(command, Command::Copy) {
            self.selection = 0..0;
        }
        match command {
            Command::Copy => {
                let range = self.selection.start.min(self.selection.end)
                    ..self.selection.start.max(self.selection.end);
                if let Some(part) = self.core.screen().body.get(range)
                    && !part.is_empty()
                {
                    cx.write_to_clipboard(ClipboardItem::new_string(part.to_string()));
                }
                cx.notify();
                return;
            }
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
                if matches!(field, Field::Search) {
                    self.searching = true;
                }
                self.editing = Some(field);
                let screen = self.core.screen();
                self.editor.start(match field {
                    Field::Search => screen.query,
                    Field::Rule => screen.rule,
                    Field::Font => screen.font_family,
                });
                cx.notify();
                return;
            }
            Command::Submit => {
                let text = self.editor.text.clone();
                if let Some(field) = self.editing {
                    self.core.dispatch(match field {
                        Field::Rule => Action::Rule(text),
                        Field::Font => Action::FontFamily(text.trim().to_owned()),
                        Field::Search => Action::Search(text),
                    });
                }
            }
            Command::Cancel => {
                if matches!(self.editing, Some(Field::Search)) {
                    self.searching = false;
                }
            }
            Command::Send(Action::Search(text)) => {
                self.searching = !text.is_empty();
                self.core.dispatch(Action::Search(text));
            }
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
        if self.menu.take().is_some() {
            cx.notify();
            if key == "escape" {
                cx.stop_propagation();
                return;
            }
        }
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
                (_, "escape") if self.searching && !self.core.fullscreen() => {
                    self.searching = false;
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
                (true, "c") => self.run(Command::Copy, cx),
                _ => {
                    if !self.core.key(key, ctrl, stroke.modifiers.shift) {
                        return;
                    }
                    if key == "'" && self.core.screen().selected.is_some() {
                        self.mark_focus.focus(window, cx);
                    } else if self.mark_focus.is_focused(window) {
                        self.focus.focus(window, cx);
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
        let settings = matches!(self.editing, Some(Field::Rule | Field::Font));
        let prompt = match self.editing {
            Some(Field::Rule) => "章节正则",
            Some(Field::Font) => "字体（留空默认）",
            _ => "全文查找",
        };
        let p = s.theme.palette();
        let mut field = div()
            .id("query")
            .role(gpui::Role::TextInput)
            .aria_label(prompt)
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
            .child(prompt)
            .child(field)
            .child(button(
                s,
                if settings { "应用" } else { "查找" },
                if editing {
                    Command::Submit
                } else {
                    Command::Edit(Field::Search)
                },
                cx,
            ))
            .when(!settings && !s.query.is_empty(), |r| {
                r.children(controls(s, commands::MATCHES, cx))
            })
            .child(button(
                s,
                if settings { "取消" } else { "关闭查找" },
                if settings {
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
                    .when(s.tab == Tab::Marks && s.selected == Some(index), |item| {
                        item.track_focus(&self.mark_focus).on_key_down(cx.listener(
                            |this, e: &KeyDownEvent, window, cx| {
                                if e.keystroke.key == "delete"
                                    && !e.is_held
                                    && !e.keystroke.modifiers.modified()
                                    && this.editing.is_none()
                                {
                                    this.focus.focus(window, cx);
                                    this.run(Command::Send(Action::DeleteMark), cx);
                                    cx.stop_propagation();
                                }
                            },
                        ))
                    })
                    .on_click(cx.listener(move |this, _, window, cx| {
                        if this.core.tab() == Tab::Marks {
                            this.mark_focus.focus(window, cx);
                        } else {
                            this.focus.focus(window, cx);
                        }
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
        let page = Rc::new(TrackedText::new(&s.body, s.font_size, s.letter_spacing));
        let selected = self.selection.start.min(self.selection.end)
            ..self.selection.start.max(self.selection.end);
        let runs = if !selected.is_empty() && s.body.get(selected.clone()).is_some() {
            vec![(page.display(selected), highlight(s.match_bg, s.match_fg))]
        } else {
            s.highlights
                .iter()
                .map(|r| {
                    (
                        page.display(r.clone()),
                        if s.active_hit == Some(r.start) {
                            highlight(s.match_bg, s.match_fg)
                        } else {
                            highlight(s.match_tint, s.ink)
                        },
                    )
                })
                .collect()
        };
        let text = StyledText::new(page.text.clone()).with_highlights(runs);
        let menu = text.layout().clone();
        let hit = {
            let layout = menu.clone();
            let page = page.clone();
            move |position| {
                let i = layout.index_for_position(position).unwrap_or_else(|i| i);
                page.source(i..i).start
            }
        };
        let drag = hit.clone();
        let loaded = s.loaded;
        let revision = s.body_revision;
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
                    .overflow_hidden()
                    .text_color(rgb(s.ink))
                    .text_size(px(s.font_size))
                    .when(!s.font_family.is_empty(), |v| {
                        v.font_family(s.font_family.clone())
                    })
                    .line_height(px(s.font_size * s.line_spacing))
                    .cursor_text()
                    .child(div().relative().top(px(-s.scroll_y)).w_full().child(text)),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, e: &gpui::MouseDownEvent, window, cx| {
                    this.focus.focus(window, cx);
                    this.run(Command::Cancel, cx);
                    let index = hit(e.position);
                    this.selection = index..index;
                }),
            )
            .on_mouse_move(cx.listener(move |this, e: &gpui::MouseMoveEvent, _, cx| {
                if e.dragging() {
                    this.selection.end = drag(e.position);
                    cx.notify();
                }
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, e: &gpui::MouseDownEvent, window, cx| {
                    if loaded {
                        this.focus.focus(window, cx);
                        this.menu = Some(reading::Menu {
                            at: e.position,
                            line: reading::line_at(&menu, e.position.y)
                                .map(|line| page.source(line)),
                            revision,
                        });
                        cx.notify();
                    }
                }),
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
        if self.book_revision != state.book_revision {
            self.book_revision = state.book_revision;
            self.editor = Editor::default();
            self.editing = None;
            self.searching = false;
            self.menu = None;
            self.focus.focus(window, cx);
        }
        let chrome = !state.fullscreen || self.editing.is_some();
        if self.fullscreen != state.fullscreen {
            self.fullscreen = state.fullscreen;
            window.toggle_fullscreen();
        }
        let width =
            f32::from(viewport.width) - 48. - if chrome && state.sidebar { 240. } else { 0. };
        let searching = self.editing.is_some() || self.searching;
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
        if self.body_revision != s.body_revision {
            self.selection = 0..0;
            self.body_revision = s.body_revision;
        }
        self.ticking = s.dynamic || s.scrolling;
        self.scrolling = s.scrolling;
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
                                .children(controls(&s, commands::APPEARANCE, cx))
                                .child(button(&s, "字体", Command::Edit(Field::Font), cx))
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
                .child(div().truncate().child(s.status.clone()));
        }
        if let Some(menu) = &self.menu {
            if menu.revision == s.body_revision && window.is_window_active() {
                ui =
                    ui.child(menu.view(&s, window, self.selection.start != self.selection.end, cx));
            } else {
                self.menu = None;
            }
        }
        ui
    }
}
