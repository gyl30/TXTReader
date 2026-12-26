#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

mod skin;
use iced::{
    Color, Element, Event, Fill, Size, Subscription, Task, event, keyboard, mouse, time,
    widget::{
        button, column, container, mouse_area, operation, rich_text, row, scrollable, slider, span,
        text, text_editor, text_input,
    },
    window,
};
use skin::Skin;
use std::time::Duration;
use txtreader_core::{Action, Desktop, Screen, Tab, commands};

fn main() -> iced::Result {
    iced::application(Reader::new, Reader::update, Reader::view)
        .title(|r: &Reader| format!("{} · Iced · {}", r.screen.title, r.screen.theme.name()))
        .window(window::Settings {
            size: Size::new(1120., 780.),
            min_size: Some(Size::new(710., 440.)),
            ..Default::default()
        })
        .theme(|r: &Reader| Skin(r.screen.theme).theme())
        .subscription(Reader::subscription)
        .run()
}

struct Reader {
    desktop: Desktop,
    screen: Screen,
    page: text_editor::Content,
    size: Size,
    input: String,
    rule_mode: bool,
    editing: bool,
    settings: bool,
    searching: bool,
    area: Option<(f32, f32)>,
    icon: Option<txtreader_core::theme::Theme>,
}

#[derive(Debug, Clone)]
enum Message {
    Send(Action),
    Pick,
    Text(String),
    Select(text_editor::Action),
    Enter,
    Focus(bool),
    CloseSearch,
    Settings,
    Size(Size),
    Key(String, bool, bool),
}

impl Reader {
    fn new() -> Self {
        let desktop = Desktop::new();
        let screen = desktop.screen();
        Self {
            page: text_editor::Content::with_text(&screen.body),
            screen,
            desktop,
            size: Size::new(1120., 780.),
            input: String::new(),
            rule_mode: false,
            editing: false,
            settings: false,
            searching: false,
            area: None,
            icon: None,
        }
    }

    fn subscription(&self) -> Subscription<Message> {
        let events = event::listen_with(|event, status, _| match event {
            Event::Window(window::Event::Resized(size) | window::Event::Opened { size, .. }) => {
                Some(Message::Size(size))
            }
            Event::Window(window::Event::FileDropped(path)) => {
                Some(Message::Send(Action::Open(path)))
            }
            Event::Keyboard(keyboard::Event::KeyPressed { key, modifiers, .. })
                if status == event::Status::Ignored
                    || key == keyboard::Key::Named(keyboard::key::Named::Escape) =>
            {
                let key = match key {
                    keyboard::Key::Character(c) => c.to_lowercase(),
                    keyboard::Key::Named(keyboard::key::Named::ArrowDown) => "down".into(),
                    keyboard::Key::Named(keyboard::key::Named::ArrowUp) => "up".into(),
                    keyboard::Key::Named(keyboard::key::Named::Space) => " ".into(),
                    keyboard::Key::Named(n) => format!("{n:?}").to_lowercase(),
                    _ => return None,
                };
                Some(Message::Key(key, modifiers.command(), modifiers.shift()))
            }
            _ => None,
        });
        if self.screen.scrolling || self.screen.dynamic {
            Subscription::batch([
                events,
                time::every(Duration::from_millis(100)).map(|_| Message::Send(Action::Tick)),
            ])
        } else {
            events
        }
    }

    fn update(&mut self, msg: Message) -> Task<Message> {
        let old = self.screen.fullscreen;
        let mut focus = Task::none();
        match msg {
            Message::Pick => {
                if let Some(path) = rfd::FileDialog::new().pick_file() {
                    return self.update(Message::Send(Action::Open(path)));
                }
            }
            Message::Send(action) => {
                if matches!(action, Action::Open(_))
                    || matches!(action, Action::Item(_)) && self.screen.tab == Tab::Recent
                {
                    self.searching = false;
                    self.editing = false;
                    self.input.clear();
                    self.rule_mode = false;
                }
                self.desktop.dispatch(action)
            }
            Message::Select(action) => {
                if let text_editor::Action::Scroll { lines } = action {
                    return self.update(Message::Send(Action::Lines(lines)));
                }
                if !action.is_edit() {
                    self.page.perform(action);
                }
                return Task::none();
            }
            Message::Text(s) => {
                self.input = s;
                self.editing = true;
                return Task::none();
            }
            Message::Size(size) => self.size = size,
            Message::Settings => self.settings = !self.settings,
            Message::CloseSearch => {
                if !self.rule_mode {
                    self.input.clear();
                    self.desktop.dispatch(Action::Search(String::new()));
                }
                self.editing = false;
                self.searching = !self.screen.query.is_empty() && self.rule_mode;
                self.rule_mode = false;
                focus = operation::focus("reader");
            }
            Message::Focus(rule) => {
                self.searching = true;
                self.rule_mode = rule;
                self.editing = true;
                self.input = if rule {
                    self.screen.rule.clone()
                } else {
                    self.screen.query.clone()
                };
                focus = operation::focus("input").chain(operation::select_all("input"));
            }
            Message::Enter => {
                self.desktop.dispatch(if self.rule_mode {
                    Action::Rule(self.input.clone())
                } else {
                    Action::Search(self.input.clone())
                });
                self.editing = false;
                self.searching = if self.rule_mode {
                    !self.screen.query.is_empty()
                } else {
                    !self.input.is_empty()
                };
                self.rule_mode = false;
                focus = operation::focus("reader");
            }
            Message::Key(k, ctrl, shift) => match (ctrl, k.as_str()) {
                (true, "o") => return self.update(Message::Pick),
                (true, "r") => return self.update(Message::Focus(true)),
                (false, "/") => return self.update(Message::Focus(false)),
                (_, "escape") if self.searching => return self.update(Message::CloseSearch),
                _ => {
                    self.desktop.key(&k, ctrl, shift);
                }
            },
        }
        let mut next = self.desktop.screen();
        if !self.editing {
            self.input.clone_from(&next.query);
        }
        let s = &next;
        let chrome = !s.fullscreen || self.editing;
        let width = self.size.width - 56. - if chrome && s.sidebar { 240. } else { 0. };
        let height = self.size.height
            - if chrome {
                166. + if self.settings { 80. } else { 0. } + if self.searching { 40. } else { 0. }
            } else {
                50.
            };
        if self.area != Some((width, height)) {
            self.area = Some((width, height));
            self.desktop.dispatch(Action::Resize { width, height });
            next = self.desktop.screen();
        }
        if next.body_revision != self.screen.body_revision {
            self.page = text_editor::Content::with_text(&next.body);
        }
        self.screen = next;
        if self.icon != Some(self.screen.theme) {
            self.icon = Some(self.screen.theme);
            let pixels = self.screen.theme.app_icon();
            if let Ok(icon) = window::icon::from_rgba(pixels.to_vec(), 32, 32) {
                focus = focus
                    .chain(window::oldest().and_then(move |id| window::set_icon(id, icon.clone())));
            }
        }
        if old != self.screen.fullscreen {
            let mode = if old {
                window::Mode::Windowed
            } else {
                window::Mode::Fullscreen
            };
            return window::oldest().and_then(move |id| window::set_mode(id, mode));
        }
        focus
    }

    fn view(&self) -> Element<'_, Message> {
        let s = &self.screen;
        let skin = Skin(s.theme);
        let chrome = !s.fullscreen || self.editing;
        let mut layout = column![].spacing(8);
        let control = |label: &'static str, a| {
            let enabled = s.enabled(&a);
            button(label)
                .style(skin.button(false))
                .on_press_maybe(enabled.then_some(Message::Send(a)))
        };
        if chrome {
            let mut top = row![
                button("打开")
                    .style(skin.button(true))
                    .on_press(Message::Pick),
                button("最近")
                    .style(skin.button(s.tab == Tab::Recent))
                    .on_press(Message::Send(Action::Tab(Tab::Recent))),
            ]
            .spacing(4);
            for c in commands::READING {
                let label = if matches!(c.action, Action::ToggleMark) {
                    s.mark_label()
                } else {
                    c.label
                };
                top = top.push(control(label, c.action));
            }
            top = top
                .push(
                    button("查找 /")
                        .style(skin.button(self.searching))
                        .on_press(Message::Focus(false)),
                )
                .push(
                    button("排版")
                        .style(skin.button(self.settings))
                        .on_press(Message::Settings),
                )
                .push(control(
                    if s.scrolling {
                        "暂停"
                    } else {
                        "自动滚动"
                    },
                    Action::Auto,
                ))
                .push(control("全屏", Action::Fullscreen));
            let mut bars = column![top.wrap()].spacing(5);
            if self.searching {
                let mut search = row![
                    text_input(
                        if self.rule_mode {
                            "章节正则，留空恢复默认"
                        } else {
                            "搜索全文"
                        },
                        &self.input
                    )
                    .id("input")
                    .style(move |_, state| skin.input(state))
                    .on_input(Message::Text)
                    .on_submit(Message::Enter),
                    button(if self.rule_mode { "应用" } else { "查找" })
                        .style(skin.button(true))
                        .on_press(Message::Enter)
                ]
                .spacing(5);
                if !self.rule_mode && !s.query.is_empty() {
                    for c in commands::MATCHES {
                        search = search.push(control(c.label, c.action));
                    }
                }
                bars = bars.push(
                    search.push(
                        button(if self.rule_mode {
                            "取消"
                        } else {
                            "关闭查找"
                        })
                        .style(skin.button(false))
                        .on_press(Message::CloseSearch),
                    ),
                );
            }
            if self.settings {
                let mut settings = row![].spacing(5);
                for c in commands::APPEARANCE {
                    match c.action {
                        Action::LetterSpacing(_) => continue,
                        Action::Theme => {
                            settings = settings.push(
                                button(
                                    text(format!("主题 · {}", s.theme.name()))
                                        .center()
                                        .width(155),
                                )
                                .style(skin.button(true))
                                .on_press(Message::Send(c.action)),
                            )
                        }
                        Action::Dynamic if s.dynamic => {
                            settings = settings.push(control("关闭动态背景", c.action))
                        }
                        _ => settings = settings.push(control(c.label, c.action)),
                    }
                }
                bars = bars.push(
                    settings
                        .push(
                            button("章节规则")
                                .style(skin.button(false))
                                .on_press(Message::Focus(true)),
                        )
                        .wrap(),
                );
            }
            layout = layout.push(
                container(bars)
                    .width(Fill)
                    .padding(4)
                    .style(move |_| skin.toolbar()),
            );
        }
        let mut center = row![].spacing(8).height(Fill);
        if chrome && s.sidebar {
            let mut list = column![].spacing(3);
            for (i, label) in s.items.iter().enumerate() {
                list = list.push(
                    button(text(label).size(15))
                        .width(Fill)
                        .on_press(Message::Send(Action::Item(i)))
                        .style(skin.item(s.selected == Some(i))),
                );
            }
            let mut tabs = row![].spacing(5);
            for c in commands::TABS {
                tabs = tabs.push(
                    button(c.label)
                        .style(skin.button(matches!(c.action,Action::Tab(t) if t == s.tab)))
                        .on_press(Message::Send(c.action)),
                );
            }
            let mut side = column![tabs, scrollable(list).height(Fill)]
                .width(232)
                .spacing(6);
            if s.paged() {
                side = side.push(
                    row![
                        control("上一组", Action::ListPage(-1)),
                        control("下一组", Action::ListPage(1))
                    ]
                    .spacing(5),
                );
            }
            if s.tab == Tab::Marks {
                side = side.push(control("删除书签", Action::DeleteMark));
            }
            if s.enabled(&Action::ClearRecent) {
                side = side.push(
                    button(text(s.clear_label()))
                        .style(skin.button(s.clear_pending))
                        .on_press(Message::Send(Action::ClearRecent)),
                );
            }
            center = center.push(container(side).style(move |_| skin.sidebar()));
        }
        let body: Element<'_, Message> = if s.highlights.is_empty() {
            text_editor(&self.page)
                .height(Fill)
                .padding(0)
                .size(s.font_size)
                .line_height(text::LineHeight::Relative(s.line_spacing))
                .style(move |_, _| text_editor::Style {
                    background: rgb(s.paper).into(),
                    value: rgb(s.ink),
                    border: Default::default(),
                    placeholder: Color::TRANSPARENT,
                    selection: rgb(s.match_tint),
                })
                .key_binding(|k| {
                    text_editor::Binding::from_key_press(k).filter(|b| {
                        matches!(
                            b,
                            text_editor::Binding::Copy
                                | text_editor::Binding::SelectAll
                                | text_editor::Binding::Select(_)
                        )
                    })
                })
                .on_action(Message::Select)
                .into()
        } else {
            let mut runs = Vec::new();
            let mut pos = 0;
            for r in &s.highlights {
                runs.push(span(&s.body[pos..r.start]));
                let current = s.active_hit == Some(r.start);
                runs.push(
                    span(&s.body[r.clone()])
                        .background(rgb(if current { s.match_bg } else { s.match_tint }))
                        .color(rgb(if current { s.match_fg } else { s.ink })),
                );
                pos = r.end;
            }
            runs.push(span(&s.body[pos..]));
            rich_text::<(), _, _, _>(runs)
                .width(Fill)
                .size(s.font_size)
                .line_height(text::LineHeight::Relative(s.line_spacing))
                .color(rgb(s.ink))
                .into()
        };
        let page = container(container(body).max_width(s.width))
            .padding(18)
            .center_x(Fill)
            .height(Fill)
            .clip(true)
            .style(move |_| container::background(rgb(s.paper)));
        center = center.push(
            mouse_area(page)
                .on_right_press(Message::Send(Action::ToggleMark))
                .on_scroll(|delta| {
                    let lines = match delta {
                        mouse::ScrollDelta::Lines { y, .. } => y * 3.,
                        mouse::ScrollDelta::Pixels { y, .. } => y.signum(),
                    };
                    Message::Send(Action::Lines(-lines.round() as i32))
                }),
        );
        layout = layout.push(center);
        if chrome {
            let mut footer = row![control("上页", Action::Page(-1))]
                .align_y(iced::Center)
                .spacing(10);
            if s.scrolling {
                for c in commands::SPEED {
                    footer = footer.push(control(c.label, c.action));
                }
            }
            layout = layout
                .push(
                    footer
                        .push(
                            slider(0.0..=1., s.progress, |f| Message::Send(Action::Jump(f)))
                                .step(0.001_f32),
                        )
                        .push(control("下页", Action::Page(1))),
                )
                .push(text(&s.status).size(14));
        }
        container(layout)
            .style(move |_| {
                if chrome {
                    skin.frame()
                } else {
                    container::Style::default()
                }
            })
            .padding(if chrome { 8 } else { 0 })
            .into()
    }
}

fn rgb(value: u32) -> Color {
    Color::from_rgb8((value >> 16) as u8, (value >> 8) as u8, value as u8)
}
