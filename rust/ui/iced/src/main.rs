#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

mod page;
mod skin;
use iced::{
    Color, Element, Event, Fill, Font, Point, Size, Subscription, Task, event, keyboard, mouse,
    time,
    widget::{
        button, column, container, mouse_area, operation, pick_list, row, scrollable, slider,
        stack, text, text_input,
    },
    window,
};
use skin::Skin;
use std::{sync::OnceLock, time::Duration};
use txtreader_core::{Action, Desktop, Screen, Tab, commands};

fn main() -> iced::Result {
    iced::application(Reader::new, Reader::update, Reader::view)
        .title(|r: &Reader| format!("{} · Iced · {}", r.screen.title, r.screen.theme.name()))
        .window(window::Settings {
            size: Size::new(1120., 780.),
            min_size: Some(Size::new(710., 440.)),
            exit_on_close_request: !cfg!(all(feature = "tray", target_os = "linux")),
            ..Default::default()
        })
        .theme(|r: &Reader| Skin(r.screen.theme).theme())
        .subscription(Reader::subscription)
        .run()
}

// Iced Font stores a static family name. Keep one immutable set of installed
// families for the process instead of leaking strings on every selection.
fn families() -> &'static [String] {
    static FONTS: OnceLock<Vec<String>> = OnceLock::new();
    FONTS.get_or_init(|| {
        let mut system = iced::advanced::graphics::text::font_system()
            .write()
            .unwrap_or_else(|e| e.into_inner());
        let mut names: Vec<_> = system
            .raw()
            .db()
            .faces()
            .filter_map(|face| face.families.first().map(|(name, _)| name.clone()))
            .collect();
        names.sort();
        names.dedup();
        names.insert(0, "默认字体".to_owned());
        names
    })
}

fn font(s: &Screen) -> Font {
    families()
        .iter()
        .find(|name| **name == s.font_family)
        .map_or(Font::DEFAULT, |name| Font::with_name(name))
}

struct Reader {
    #[cfg(all(feature = "tray", target_os = "linux"))]
    tray: Option<txtreader_core::tray::Indicator>,
    #[cfg(all(feature = "tray", target_os = "linux"))]
    hidden: bool,
    desktop: Desktop,
    screen: Screen,
    page: page::Page,
    anchor: Option<usize>,
    mark_focus: Option<(u64, usize)>,
    pointer: Point,
    context: Option<(Point, Option<std::ops::Range<usize>>)>,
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
    #[cfg(all(feature = "tray", target_os = "linux"))]
    Tray(txtreader_core::tray::Event),
    Send(Action),
    Pick,
    Text(String),
    Press,
    Release,
    SelectLine,
    ClearFocus,
    Pointer(Point),
    Context,
    Enter,
    Focus(bool),
    CloseSearch,
    HideSearch,
    Settings,
    Size(Size),
    Key(String, bool, bool),
}

impl Reader {
    fn new() -> (Self, Task<Message>) {
        let desktop = Desktop::new();
        let screen = desktop.screen();
        #[cfg(all(feature = "tray", target_os = "linux"))]
        let (tray, start) = {
            let (sender, events) = iced::futures::channel::mpsc::unbounded();
            let tray = txtreader_core::tray::Indicator::connect_winit(screen.theme, move |event| {
                let _ = sender.unbounded_send(event);
            });
            (tray, Task::run(events, Message::Tray))
        };
        #[cfg(not(all(feature = "tray", target_os = "linux")))]
        let start = Task::none();
        (
            Self {
                #[cfg(all(feature = "tray", target_os = "linux"))]
                tray,
                #[cfg(all(feature = "tray", target_os = "linux"))]
                hidden: false,
                page: page::Page::default(),
                anchor: None,
                mark_focus: None,
                pointer: Point::ORIGIN,
                context: None,
                screen,
                desktop,
                input: String::new(),
                rule_mode: false,
                editing: false,
                settings: false,
                searching: false,
                area: None,
                icon: None,
            },
            start,
        )
    }

    fn subscription(&self) -> Subscription<Message> {
        let events = event::listen_with(|event, status, _| match event {
            Event::Window(window::Event::FileDropped(path)) => {
                Some(Message::Send(Action::DropFile(path)))
            }
            #[cfg(all(feature = "tray", target_os = "linux"))]
            Event::Window(window::Event::CloseRequested) => {
                Some(Message::Tray(txtreader_core::tray::Event::Toggle))
            }
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left))
                if status == event::Status::Ignored =>
            {
                Some(Message::ClearFocus)
            }
            Event::Window(window::Event::Unfocused) => Some(Message::ClearFocus),
            Event::Keyboard(keyboard::Event::KeyPressed {
                key,
                modifiers,
                repeat,
                ..
            }) => {
                let key = match key {
                    keyboard::Key::Character(c) => c.to_lowercase(),
                    keyboard::Key::Named(keyboard::key::Named::ArrowDown) => "down".into(),
                    keyboard::Key::Named(keyboard::key::Named::ArrowUp) => "up".into(),
                    keyboard::Key::Named(keyboard::key::Named::Space) => " ".into(),
                    keyboard::Key::Named(n) => format!("{n:?}").to_lowercase(),
                    _ => return None,
                };
                if status != event::Status::Ignored
                    && key != "escape"
                    && !commands::window_shortcut(&key, modifiers.command())
                {
                    return None;
                }
                if repeat && commands::toggle_shortcut(&key, modifiers.command()) {
                    return None;
                }
                Some(Message::Key(key, modifiers.command(), modifiers.shift()))
            }
            _ => None,
        });
        if self.screen.scrolling || self.screen.dynamic || self.desktop.busy() {
            Subscription::batch([
                events,
                time::every(Duration::from_millis(if self.screen.scrolling {
                    24
                } else {
                    100
                }))
                .map(|_| Message::Send(Action::Tick)),
            ])
        } else {
            events
        }
    }

    fn page_point(&self) -> Point {
        Point::new(self.pointer.x, self.pointer.y + self.screen.scroll_y)
    }

    fn update(&mut self, msg: Message) -> Task<Message> {
        let focus_marks = matches!(&msg, Message::Key(key,false,_) if key == "'")
            || matches!(msg, Message::Send(Action::Tab(Tab::Marks)));
        let old = self.screen.fullscreen;
        let resized = matches!(&msg, Message::Size(_));
        let mut focus = Task::none();
        match msg {
            #[cfg(all(feature = "tray", target_os = "linux"))]
            Message::Tray(event) => {
                use txtreader_core::tray::Event;
                if matches!(event, Event::Quit)
                    || (matches!(event, Event::Toggle)
                        && !self.hidden
                        && !self.tray.as_ref().is_some_and(|t| t.available()))
                {
                    self.desktop.flush();
                    return iced::exit();
                }
                if matches!(event, Event::Restore) && !self.hidden {
                    return Task::none();
                }
                self.hidden = !self.hidden;
                let mode = if self.hidden {
                    self.desktop.flush();
                    window::Mode::Hidden
                } else if self.screen.fullscreen {
                    window::Mode::Fullscreen
                } else {
                    window::Mode::Windowed
                };
                return window::oldest().and_then(move |id| window::set_mode(id, mode));
            }
            Message::Pointer(point) => {
                self.pointer = point;
                if let Some(anchor) = self.anchor
                    && let Some(at) = self.page.hit(self.page_point())
                {
                    self.page.selection = anchor.min(at)..anchor.max(at);
                }
                return Task::none();
            }
            Message::Context => {
                self.mark_focus = None;
                self.context = Some((self.pointer, self.page.line(self.page_point().y)));
                return Task::none();
            }
            Message::ClearFocus => {
                self.mark_focus = None;
                return Task::none();
            }
            Message::Press => {
                self.mark_focus = None;
                self.context = None;
                self.anchor = self.page.hit(self.page_point());
                self.page.selection = 0..0;
                return Task::none();
            }
            Message::Release => {
                self.anchor = None;
                return Task::none();
            }
            Message::SelectLine => {
                self.page.selection = self.page.line(self.page_point().y).unwrap_or_default();
                return Task::none();
            }
            Message::Pick => {
                if let Some(path) = rfd::FileDialog::new().pick_file() {
                    return self.update(Message::Send(Action::Open(path)));
                }
            }
            Message::Send(action) => {
                if !matches!(action, Action::Tick) {
                    self.context = None;
                    self.mark_focus = match action {
                        Action::Item(i) if self.screen.tab == Tab::Marks => {
                            Some((self.screen.items_revision, i))
                        }
                        _ => None,
                    };
                }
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
            Message::Text(s) => {
                self.input = s;
                self.editing = true;
                if self.rule_mode || !self.input.is_empty() {
                    return Task::none();
                }
                self.desktop.dispatch(Action::Search(String::new()));
            }
            Message::Size(size) => {
                let width = size.width.max(1.);
                let height = size.height.max(1.);
                self.area = Some((width, height));
                self.desktop.dispatch(Action::Resize { width, height });
            }
            Message::Settings => {
                self.mark_focus = None;
                self.settings = !self.settings;
            }
            Message::CloseSearch | Message::HideSearch => {
                if matches!(msg, Message::CloseSearch) && !self.rule_mode {
                    self.input.clear();
                    self.desktop.dispatch(Action::Search(String::new()));
                }
                self.editing = false;
                self.searching = !self.screen.query.is_empty() && self.rule_mode;
                self.rule_mode = false;
                focus = operation::focus("reader");
            }
            Message::Focus(rule) => {
                self.context = None;
                self.mark_focus = None;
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
                let query = if self.rule_mode {
                    &self.screen.query
                } else {
                    &self.input
                };
                self.searching = commands::keep_search_open(self.screen.fullscreen, query);
                self.rule_mode = false;
                focus = operation::focus("reader");
            }
            Message::Key(k, ctrl, shift) => match (ctrl, k.as_str()) {
                (_, "escape") if self.context.take().is_some() => return Task::none(),
                (false, "delete")
                    if !shift
                        && self.screen.enabled(&Action::DeleteMark)
                        && self.mark_focus
                            == self
                                .screen
                                .selected
                                .map(|i| (self.screen.items_revision, i)) =>
                {
                    return self.update(Message::Send(Action::DeleteMark));
                }
                (true, "c") if !self.editing && !self.page.selection.is_empty() => {
                    return iced::clipboard::write(
                        self.screen.body[self.page.selection.clone()].to_owned(),
                    );
                }
                (true, "a") if !self.editing && self.screen.loaded => {
                    self.page.selection = 0..self.screen.body.len();
                    return Task::none();
                }
                (true, "o") => return self.update(Message::Pick),
                (true, "r") => return self.update(Message::Focus(true)),
                (false, "/") => return self.update(Message::Focus(false)),
                (_, "escape") if self.searching && !self.screen.clear_pending => {
                    return self.update(Message::HideSearch);
                }
                _ => {
                    self.mark_focus = None;
                    self.desktop.key(&k, ctrl, shift);
                }
            },
        }
        let next = self.desktop.screen();
        if next.book_revision != self.screen.book_revision || next.fullscreen != old {
            self.editing = false;
            self.searching = false;
            self.rule_mode = false;
            self.mark_focus = None;
            self.context = None;
            focus = operation::focus("reader");
        }
        if !self.editing {
            self.input.clone_from(&next.query);
        }
        if next.body_revision != self.screen.body_revision {
            self.context = None;
            self.anchor = None;
            self.page = page::Page::default();
        }
        if focus_marks && next.enabled(&Action::DeleteMark) {
            self.mark_focus = next.selected.map(|i| (next.items_revision, i));
        } else if old != next.fullscreen || !next.enabled(&Action::DeleteMark) {
            self.mark_focus = None;
        }
        let measure = resized
            || next.body_revision != self.screen.body_revision
            || next.ink != self.screen.ink
            || next.heading_ink != self.screen.heading_ink
            || next.match_bg != self.screen.match_bg;
        self.screen = next;
        if measure
            && self.screen.loaded
            && let Some((width, height)) = self.area
        {
            self.page = page::Page::layout(&self.screen, width, height);
        }
        if self.icon != Some(self.screen.theme) {
            #[cfg(all(feature = "tray", target_os = "linux"))]
            if let Some(tray) = &self.tray {
                tray.set_theme(self.screen.theme);
            }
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
        let chrome = !s.fullscreen;
        let mut layout = column![].spacing(8);
        let control = |label: &'static str, a| {
            let enabled = s.enabled(&a);
            button(label)
                .style(skin.button(false))
                .on_press_maybe(enabled.then_some(Message::Send(a)))
        };
        if chrome || self.editing {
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
                .push(iced::widget::space().width(Fill))
                .push(
                    button("搜索")
                        .style(skin.button(self.searching))
                        .on_press(Message::Focus(false)),
                )
                .push(
                    button("排版")
                        .style(skin.button(self.settings))
                        .on_press(Message::Settings),
                )
                .push(control(
                    if s.scrolling { "暂停" } else { "滚动" },
                    Action::Auto,
                ))
                .push(control("全屏", Action::Fullscreen));
            let mut bars = column![].spacing(5);
            if chrome {
                bars = bars.push(top);
            }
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
            if chrome && self.settings {
                let mut settings = row![].spacing(5);
                for c in commands::APPEARANCE {
                    match c.action {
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
                            pick_list(
                                families(),
                                families().iter().find(|name| **name == s.font_family),
                                |name: String| {
                                    Message::Send(Action::FontFamily(if name == "默认字体" {
                                        String::new()
                                    } else {
                                        name
                                    }))
                                },
                            )
                            .width(180)
                            .placeholder("默认字体"),
                        )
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
        let mut center = row![].spacing(1).height(Fill);
        if s.sidebar {
            let mut list = column![].spacing(3);
            if !s.empty_hint.is_empty() {
                list = list.push(text(s.empty_hint).size(14));
            }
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
                .width(s.sidebar_width.min(340.))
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
        let body = Element::new(page::Surface(&self.page, s));
        let viewport = container(
            mouse_area(body)
                .on_press(Message::Press)
                .on_double_click(Message::SelectLine)
                .on_release(Message::Release)
                .on_exit(Message::Release)
                .on_move(Message::Pointer)
                .on_right_press(Message::Context),
        )
        .width(Fill)
        .height(Fill)
        .max_width(s.width);
        let page = container(
            iced::widget::sensor(viewport)
                .on_show(Message::Size)
                .on_resize(Message::Size),
        )
        .padding([0., (s.font_size * 0.9).min(46.)])
        .center_x(Fill)
        .height(Fill)
        .style(move |_| container::background(rgb(s.paper)));
        let mut page = stack![mouse_area(page).on_scroll(|delta| {
            let lines = match delta {
                mouse::ScrollDelta::Lines { y, .. } => y * 3.,
                mouse::ScrollDelta::Pixels { y, .. } => y.signum(),
            };
            Message::Send(Action::Lines(-lines.round() as i32))
        }),];
        if let Some((point, line)) = &self.context {
            let mut menu = column![].spacing(3);
            if let Some(line) = line {
                let marked =
                    txtreader_core::history::bookmark_slot(&s.bookmarks, line.clone()).is_ok();
                menu = menu.push(control(
                    commands::mark_label(marked),
                    Action::ToggleMarkAt {
                        line: line.clone(),
                        revision: s.body_revision,
                    },
                ));
            }
            let menu = menu.push(control("书签列表", Action::Tab(Tab::Marks)));
            let (w, h) = self.area.unwrap_or_default();
            let mut padding = iced::Padding::ZERO;
            padding.left = point.x.min((w - 110.).max(0.));
            padding.top = point.y.min((h - 90.).max(0.));
            page = page.push(
                container(container(menu).padding(5).style(move |_| skin.sidebar()))
                    .padding(padding),
            );
        }
        if s.loaded {
            center = center.push(page);
        } else {
            let welcome = column![
                text("开始阅读").size(32),
                text("选择一本 txt 小说，或者把文件拖进窗口。").size(15),
                button("打开文件")
                    .style(skin.button(true))
                    .on_press(Message::Pick),
            ]
            .spacing(12)
            .width(440);
            center = center.push(container(welcome).center(Fill));
        }
        layout = layout.push(center);
        if chrome && s.loaded {
            let mut footer = row![
                container(
                    text(&s.chapter_label)
                        .size(14)
                        .wrapping(text::Wrapping::None)
                )
                .width(Fill)
                .clip(true),
                control("上页", Action::Page(-1))
            ]
            .align_y(iced::Center)
            .spacing(10);
            if s.scrolling {
                for c in commands::SPEED {
                    footer = footer.push(control(c.label, c.action));
                }
            }
            layout = layout.push(
                footer
                    .push(
                        slider(0.0..=1., s.progress, |f| Message::Send(Action::Jump(f)))
                            .step(0.001_f32)
                            .width(125),
                    )
                    .push(control("下页", Action::Page(1)))
                    .push(text(&s.search_label).size(14))
                    .push(text(&s.progress_label).size(14)),
            );
        }
        if !s.loaded && !s.status.is_empty() {
            layout = layout.push(text(&s.status).size(14));
        }
        container(layout)
            .style(move |_| {
                if chrome {
                    skin.frame()
                } else {
                    container::Style::default()
                }
            })
            .padding(if chrome { 4 } else { 0 })
            .into()
    }
}

fn rgb(value: u32) -> Color {
    Color::from_rgb8((value >> 16) as u8, (value >> 8) as u8, value as u8)
}
