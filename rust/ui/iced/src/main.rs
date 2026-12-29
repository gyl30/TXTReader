#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

mod chrome;
mod page;
mod skin;
mod toolbar;
use iced::{
    Color, Element, Event, Fill, Font, Point, Size, Subscription, Task, event, keyboard, mouse,
    time,
    widget::{button, column, container, mouse_area, operation, row, scrollable, stack, text},
    window,
};
use skin::Skin;
use std::{sync::OnceLock, time::Duration};
use txtreader_core::{Action, Desktop, Screen, Tab, commands};

fn main() -> iced::Result {
    iced::application(Reader::new, Reader::update, Reader::view)
        .title(|r: &Reader| r.screen.title.clone())
        .window(window::Settings {
            size: Size::new(1024., 768.),
            decorations: false,
            min_size: Some(Size::new(720., 430.)),
            exit_on_close_request: !cfg!(all(feature = "tray", target_os = "linux")),
            ..Default::default()
        })
        .theme(|r: &Reader| Skin::from(&r.screen).theme())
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
    sidebar_pointer: Point,
    mark_menu: Option<usize>,
    context: Option<(Point, Option<std::ops::Range<usize>>)>,
    input: String,
    rule_mode: bool,
    compact: bool,
    window_width: f32,
    dragging: bool,
    recent: bool,
    icons: toolbar::Icons,
    font_menu: bool,
    editing: bool,
    searching: bool,
    area: Option<(f32, f32)>,
    icon: Option<txtreader_core::theme::Theme>,
}

#[derive(Debug, Clone)]
enum Message {
    #[cfg(all(feature = "tray", target_os = "linux"))]
    Tray(txtreader_core::tray::Event),
    Send(Action),
    Caption(txtreader_core::theme::CaptionButton),
    MoveWindow,
    ResizeWindow(window::Direction),
    Pick,
    Text(String),
    Press,
    Release,
    SelectLine,
    ClearFocus,
    Pointer(Point),
    Context,
    MarkMenu(usize),
    SidebarPointer(Point),
    Enter,
    Focus(bool),
    FontMenu,
    WindowWidth(f32),
    Drag(bool),
    DragTo(Point),
    Recent,
    DismissRecent,
    HideSearch,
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
        let (tx, events) = iced::futures::channel::mpsc::unbounded();
        desktop.on_theme_change(move || {
            let _ = tx.unbounded_send(());
        });
        let start = Task::batch([start, Task::run(events, |_| Message::Send(Action::Tick))]);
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
                mark_menu: None,
                sidebar_pointer: Point::ORIGIN,
                screen,
                desktop,
                input: String::new(),
                rule_mode: false,
                compact: false,
                window_width: 1024.,
                dragging: false,
                recent: false,
                icons: toolbar::Icons::default(),
                font_menu: false,
                editing: false,
                searching: false,
                area: None,
                icon: None,
            },
            start,
        )
    }

    fn subscription(&self) -> Subscription<Message> {
        let events = event::listen_with(|event, status, _| match event {
            Event::Window(window::Event::Resized(size)) => Some(Message::WindowWidth(size.width)),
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
        if !matches!(
            msg,
            Message::Send(Action::Tick) | Message::SidebarPointer(_) | Message::Key(..)
        ) {
            self.mark_menu = None;
        }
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
            Message::Caption(button) => {
                use txtreader_core::theme::CaptionButton::*;
                return match button {
                    Minimize => window::oldest().and_then(|id| window::minimize(id, true)),
                    Maximize => window::oldest().and_then(window::toggle_maximize),
                    Close => {
                        #[cfg(all(feature = "tray", target_os = "linux"))]
                        return self.update(Message::Tray(txtreader_core::tray::Event::Toggle));
                        #[cfg(not(all(feature = "tray", target_os = "linux")))]
                        iced::exit()
                    }
                };
            }
            Message::MoveWindow => return window::oldest().and_then(window::drag),
            Message::ResizeWindow(edge) => {
                return window::oldest().and_then(move |id| window::drag_resize(id, edge));
            }
            Message::SidebarPointer(point) => {
                if self.mark_menu.is_none() {
                    self.sidebar_pointer = point;
                }
                return Task::none();
            }
            Message::MarkMenu(i) => {
                self.context = None;
                self.mark_menu = Some(i);
                return Task::none();
            }
            Message::Context => {
                self.mark_focus = None;
                self.context = Some((self.pointer, self.page.line(self.page_point().y)));
                return Task::none();
            }
            Message::Drag(dragging) => {
                self.dragging = dragging;
                self.mark_focus = None;
            }
            Message::DragTo(point) => {
                if self.dragging {
                    self.desktop.dispatch(Action::SidebarWidth(
                        txtreader_core::history::sidebar_width(
                            point.x - 4.,
                            self.window_width - 8.,
                        ),
                    ));
                }
            }
            Message::Recent => {
                self.desktop.dispatch(Action::CancelClearRecent);
                self.context = None;
                self.recent = true;
                self.mark_focus = None;
                focus = operation::focus("reader");
            }
            Message::DismissRecent => {
                self.recent = false;
                self.desktop.dispatch(Action::CancelClearRecent);
                focus = operation::focus("reader");
            }
            Message::ClearFocus => {
                self.mark_menu = None;
                self.dragging = false;
                if self.recent {
                    return self.update(Message::DismissRecent);
                }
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
                if let Some(path) = rfd::FileDialog::new()
                    .set_title("打开小说")
                    .add_filter("文本文件", &["txt"])
                    .pick_file()
                {
                    return self.update(Message::Send(Action::Open(path)));
                }
            }
            Message::Send(action) => {
                if matches!(action, Action::FontFamily(_)) {
                    self.font_menu = false;
                    focus = operation::focus("reader");
                }
                if !matches!(action, Action::Tick) {
                    self.context = None;
                    self.mark_focus = match action {
                        Action::Item(i) if self.screen.tab == Tab::Marks => {
                            Some((self.screen.items_revision, i))
                        }
                        _ => None,
                    };
                }
                if matches!(action, Action::Open(_) | Action::OpenRecent(_))
                    || matches!(action, Action::Item(_)) && self.screen.tab == Tab::Recent
                {
                    self.recent = false;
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
            Message::WindowWidth(width) => {
                self.window_width = width;
                self.compact = width < txtreader_core::toolbar::TEXT_WIDTH as f32;
                return Task::none();
            }
            Message::FontMenu => {
                self.editing = false;
                self.rule_mode = false;
                self.font_menu = true;
            }
            Message::HideSearch => {
                self.font_menu = false;
                self.editing = false;
                self.searching = !self.screen.query.is_empty() && self.rule_mode;
                self.rule_mode = false;
                focus = operation::focus("reader");
            }
            Message::Focus(rule) => {
                self.font_menu = false;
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
            Message::Key(k, _, _) if self.recent => {
                if k == "escape" {
                    return self.update(Message::DismissRecent);
                }
                return Task::none();
            }
            Message::Key(k, ctrl, shift) => match (ctrl, k.as_str()) {
                (_, "escape") if self.mark_menu.take().is_some() => return Task::none(),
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
                (true, "z")
                    if !shift && !self.font_menu && (!self.screen.fullscreen || self.editing) =>
                {
                    return operation::is_focused("input").then(|focused| {
                        if focused {
                            Task::none()
                        } else {
                            Task::done(Message::Send(Action::UndoBookmark))
                        }
                    });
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
                (_, "escape")
                    if (self.searching || self.editing || self.font_menu)
                        && !self.screen.clear_pending =>
                {
                    return self.update(Message::HideSearch);
                }
                _ => {
                    self.mark_focus = None;
                    self.desktop.key(&k, ctrl, shift);
                }
            },
        }
        let next = self.desktop.screen();
        if next.items_revision != self.screen.items_revision || !next.sidebar || self.recent {
            self.mark_menu = None;
        }
        if next.clear_count == 0 && self.screen.clear_pending {
            self.recent = false;
        }
        if next.book_revision != self.screen.book_revision || next.fullscreen != old {
            self.recent = false;
            self.dragging = false;
            self.editing = false;
            self.searching = false;
            self.rule_mode = false;
            self.font_menu = false;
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
            || next.match_fg != self.screen.match_fg;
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
        let skin = Skin::from(s);
        let chrome = !s.fullscreen;
        let mut layout = column![];
        if chrome {
            layout = layout.push(self.caption());
        }
        let control = |label: &'static str, a| {
            let enabled = s.enabled(&a);
            button(text(label).size(13).wrapping(text::Wrapping::None))
                .padding([6, 3])
                .style(skin.button(false))
                .on_press_maybe(enabled.then_some(Message::Send(a)))
        };
        if chrome || self.editing {
            layout = layout.push(self.toolbar());
        }
        let mut center = row![].spacing(1).height(Fill);
        if s.sidebar {
            let mut list = column![].spacing(3);
            if !s.empty_hint.is_empty() {
                list = list.push(text(s.empty_hint).size(14));
            }
            for (i, label) in s.items.iter().enumerate() {
                let item = button(text(label).size(15))
                    .width(Fill)
                    .on_press(Message::Send(Action::Item(i)))
                    .style(skin.item(s.selected == Some(i)));
                let mut area = mouse_area(item);
                if s.tab == Tab::Marks {
                    area = area.on_right_press(Message::MarkMenu(i));
                }
                use iced::widget::tooltip;
                list = list.push(
                    tooltip(
                        area,
                        text(&s.item_hints[i]).size(13),
                        tooltip::Position::FollowCursor,
                    )
                    .delay(Duration::from_millis(400))
                    .style(move |_| skin.sidebar()),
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
            let mut side = column![]
                .extend(s.show_tabs().then(|| tabs.into()))
                .push(scrollable(list).height(Fill))
                .width(txtreader_core::history::sidebar_width(
                    s.sidebar_width,
                    self.window_width - 8.,
                ))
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

            if s.enabled(&Action::ClearRecent) {
                side = side.push(
                    button(text(s.clear_label()))
                        .style(skin.button(s.clear_pending))
                        .on_press(Message::Send(Action::ClearRecent)),
                );
            }
            let mut panel = stack![
                mouse_area(container(side).style(move |_| skin.sidebar()))
                    .on_move(Message::SidebarPointer)
            ];
            if let Some(i) = self.mark_menu {
                let mut padding = iced::Padding::ZERO;
                padding.left = self.sidebar_pointer.x.min((s.sidebar_width - 115.).max(0.));
                padding.top = self
                    .sidebar_pointer
                    .y
                    .min((self.area.unwrap_or_default().1 - 48.).max(0.));
                panel = panel.push(
                    container(iced::widget::opaque(
                        container(control("删除书签", Action::DeleteMarkAt(i)))
                            .padding(4)
                            .style(move |_| skin.sidebar()),
                    ))
                    .padding(padding),
                );
            }
            center = center.push(panel).push(
                mouse_area(iced::widget::Space::new().width(6).height(Fill))
                    .interaction(mouse::Interaction::ResizingHorizontally)
                    .on_press(Message::Drag(true)),
            );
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
            Message::Send(match delta {
                mouse::ScrollDelta::Lines { y, .. } if y.is_finite() => {
                    Action::Lines((-y * 3.).round() as i32)
                }
                mouse::ScrollDelta::Lines { .. } => Action::Lines(0),
                mouse::ScrollDelta::Pixels { y, .. } => Action::ScrollPixels(-f64::from(y)),
            })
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
        center = center.push(page);
        layout = layout.push(center);
        if chrome {
            let title = if !s.chapter_label.is_empty() {
                &s.chapter_label
            } else if !s.status.is_empty() {
                &s.status
            } else {
                "就绪"
            };
            let progress = if s.loaded {
                &s.progress_label
            } else {
                "进度: --%"
            };
            layout = layout.push(
                row![
                    container(text(title).size(13).wrapping(text::Wrapping::None))
                        .width(Fill)
                        .clip(true),
                    text(&s.search_label).size(13),
                    text(progress).size(13),
                ]
                .padding([4, 8])
                .spacing(10)
                .align_y(iced::Center),
            );
        }
        let main = container(layout)
            .style(move |_| {
                if chrome {
                    skin.frame()
                } else {
                    container::Style::default()
                }
            })
            .padding(if chrome {
                u16::from(skin.1.frame_width)
            } else {
                0
            });
        if self.dragging {
            return stack![
                main,
                mouse_area(iced::widget::Space::new().width(Fill).height(Fill))
                    .interaction(mouse::Interaction::ResizingHorizontally)
                    .on_move(Message::DragTo)
                    .on_release(Message::Drag(false))
                    .on_exit(Message::Drag(false))
            ]
            .into();
        }
        if !self.recent {
            return chrome::frame(main, s.fullscreen);
        }
        stack![
            main,
            mouse_area(iced::widget::Space::new().width(Fill).height(Fill))
                .interaction(mouse::Interaction::Idle)
                .on_press(Message::DismissRecent)
                .on_right_press(Message::DismissRecent)
                .on_scroll(|_| Message::DismissRecent),
            self.recent_menu(),
        ]
        .into()
    }

    fn recent_menu(&self) -> Element<'_, Message> {
        use iced::widget::{opaque, tooltip};
        let s = &self.screen;
        let skin = Skin::from(s);
        let mut menu = column![].spacing(1);
        if s.recent_files.is_empty() {
            menu = menu.push(text("（无最近文件）").size(13).color(rgb(skin.1.muted)));
        }
        for (i, file) in s.recent_files.iter().enumerate() {
            let item = button(
                container(text(&file.name).size(14).wrapping(text::Wrapping::None))
                    .width(Fill)
                    .clip(true),
            )
            .width(Fill)
            .style(skin.item(false))
            .on_press(Message::Send(Action::OpenRecent(i)));
            menu = menu.push(
                tooltip(item, text(&file.path).size(13), tooltip::Position::Bottom)
                    .style(container::rounded_box)
                    .delay(Duration::from_millis(400)),
            );
        }
        let clear = button(text(s.clear_label()).size(14))
            .width(Fill)
            .style(skin.button(s.clear_pending))
            .on_press_maybe((s.clear_count > 0).then_some(Message::Send(Action::ClearRecent)));
        let panel = container(menu.push(clear))
            .width(310)
            .padding(5)
            .style(move |_| container::Style {
                border: iced::Border::default().width(1).color(rgb(skin.1.border)),
                ..skin.sidebar()
            });
        container(opaque(panel))
            .padding(
                iced::Padding::ZERO
                    .top(if s.fullscreen {
                        41.
                    } else {
                        41. + s.theme.caption(self.window_width).height
                    })
                    .left(if self.compact { 33 } else { 45 }),
            )
            .into()
    }
}

fn rgb(value: u32) -> Color {
    Color::from_rgb8((value >> 16) as u8, (value >> 8) as u8, value as u8)
}
