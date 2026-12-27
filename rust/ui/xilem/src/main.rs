#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]
mod events;
mod page;
use std::time::Duration;
use txtreader_core::{Action, Desktop, Screen, Tab, commands, theme::Theme};
use xilem::{
    Color, EventLoop, WidgetView, WindowOptions, Xilem,
    core::{fork, one_of::OneOf4},
    dpi::LogicalSize,
    masonry::properties::{
        LineBreaking, Padding, PlaceholderColor, SelectionColor,
        types::{AsUnit, CrossAxisAlignment, MainAxisAlignment},
    },
    style::Style,
    view::{FlexExt, button, flex_col, flex_row, label, portal, sized_box, task, text_input},
};

struct State {
    desktop: Desktop,
    query: String,
    rule: String,
    family: String,
    book_revision: u64,
    menu: Option<(u64, std::ops::Range<usize>, bool)>,
    copy: bool,
    mark_focus: bool,
    settings: bool,
    searching: bool,
    size: (f32, f32),
    events: events::Events,
}

impl State {
    fn submit_search(&mut self) {
        self.searching = commands::keep_search_open(self.desktop.fullscreen(), &self.query);
        self.desktop.dispatch(Action::Search(self.query.clone()));
    }

    fn close_search(&mut self) {
        self.searching = false;
        self.query.clear();
        self.desktop.dispatch(Action::Search(String::new()));
    }

    fn choose(&mut self) {
        if let Some(path) = rfd::FileDialog::new().pick_file() {
            self.open(path);
        }
    }
    fn open(&mut self, path: std::path::PathBuf) {
        self.desktop.dispatch(Action::Open(path));
    }
}

#[derive(Clone, Copy)]
struct Controls(Theme);

impl Controls {
    fn button(
        self,
        title: impl Into<String>,
        selected: bool,
        enabled: bool,
        callback: impl Fn(&mut State) + Send + Sync + 'static,
    ) -> impl WidgetView<State> {
        let p = self.0.palette();
        let text = if selected { p.accent_text } else { p.text };
        let fill = if selected { p.accent } else { p.base };
        let radius = match self.0 {
            Theme::MacOs => 8.,
            Theme::Xp => 2.,
            _ => 4.,
        };
        button(
            label(title.into())
                .prop(LineBreaking::WordWrap)
                .color(color(text)),
            callback,
        )
        .disabled(!enabled)
        .padding(6.)
        .background_color(color(fill))
        .disabled_background_color(color(p.window))
        .active_background_color(color(if selected { p.accent } else { p.selected }))
        .border_color(color(p.border))
        .hovered_border_color(color(p.accent))
        .corner_radius(radius)
    }

    fn input(self, field: xilem::view::TextInput<State, ()>) -> impl WidgetView<State> {
        let p = self.0.palette();
        let input = field
            .text_color(color(p.text))
            .caret_color(color(p.text))
            .prop(PlaceholderColor::new(color(p.muted)))
            .prop(SelectionColor {
                color: color(p.selected),
            })
            .background_color(color(p.base))
            .border_color(color(p.border));
        // Xilem 0.4 only applies ContentColor to the inner TextArea at build time.
        // Rebuild the field on theme changes, keeping the edited string in State.
        match self.0 {
            Theme::Light => OneOf4::A(input),
            Theme::Dark => OneOf4::B(input),
            Theme::Xp => OneOf4::C(input),
            Theme::MacOs => OneOf4::D(input),
        }
    }

    fn command<T: Into<String>>(
        self,
        screen: &Screen,
        title: T,
        action: Action,
    ) -> impl WidgetView<State> + use<T> {
        let selected = matches!(action, Action::Tab(tab) if tab == screen.tab)
            || matches!(action, Action::Dynamic) && screen.dynamic;
        self.button(title, selected, screen.enabled(&action), move |s| {
            s.desktop.dispatch(action.clone())
        })
    }

    fn group(
        self,
        screen: &Screen,
        commands: &[commands::Command],
    ) -> impl WidgetView<State> + use<> {
        flex_row(
            commands
                .iter()
                .map(|cmd| {
                    let label = if matches!(cmd.action, Action::ToggleMark) {
                        screen.mark_label()
                    } else {
                        cmd.label
                    };
                    self.command(screen, label, cmd.action.clone())
                })
                .collect::<Vec<_>>(),
        )
    }
}

fn color(rgb: u32) -> Color {
    Color::from_rgb8((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)
}

fn controls(s: &State, screen: &Screen, c: Controls) -> impl WidgetView<State> + use<> {
    flex_row((
        c.button("打开", false, true, State::choose),
        c.command(screen, "最近", Action::Tab(Tab::Recent)),
        c.group(screen, &commands::READING),
        sized_box(label("")).flex(1.),
        c.button("搜索", s.searching, screen.loaded, |s| {
            events::handle(s, events::Input::Search)
        }),
        c.button("排版", s.settings, true, |s| s.settings = !s.settings),
        c.command(
            screen,
            if screen.scrolling { "暂停" } else { "滚动" },
            Action::Auto,
        ),
        c.command(screen, "全屏", Action::Fullscreen),
    ))
    .gap(3.px())
}

fn search_bar(s: &State, screen: &Screen, c: Controls) -> impl WidgetView<State> + use<> {
    flex_row((
        c.input(
            text_input(s.query.clone(), |s: &mut State, v| {
                if v.is_empty() && !s.query.is_empty() {
                    s.desktop.dispatch(Action::Search(String::new()));
                }
                s.query = v;
            })
            .placeholder("搜索正文")
            .on_enter(|s: &mut State, _| s.submit_search()),
        )
        .flex(1.),
        c.button("查找", false, true, State::submit_search),
        c.group(screen, &commands::MATCHES),
        c.button("关闭", false, true, State::close_search),
    ))
}

fn options(s: &State, screen: &Screen, c: Controls) -> impl WidgetView<State> + use<> {
    flex_col((
        flex_row((
            c.group(screen, &commands::APPEARANCE[..4]),
            c.group(screen, &commands::APPEARANCE[4..8]),
        ))
        .gap(3.px()),
        flex_row((
            c.group(screen, &commands::APPEARANCE[8..]),
            c.input(
                text_input(s.rule.clone(), |s: &mut State, v| s.rule = v)
                    .placeholder("章节正则，留空恢复默认")
                    .on_enter(|s: &mut State, v| s.desktop.dispatch(Action::Rule(v))),
            )
            .flex(1.),
            c.button("应用规则", false, true, |s| {
                s.desktop.dispatch(Action::Rule(s.rule.clone()))
            }),
        )),
        flex_row((
            c.input(
                text_input(s.family.clone(), |s: &mut State, v| s.family = v)
                    .placeholder("系统字体名称")
                    .on_enter(|s: &mut State, v| {
                        s.desktop.dispatch(Action::FontFamily(v.trim().to_owned()))
                    }),
            )
            .flex(1.),
            c.button("应用字体", false, true, |s| {
                s.desktop
                    .dispatch(Action::FontFamily(s.family.trim().to_owned()))
            }),
            c.button("自动选择", false, true, |s| {
                s.family.clear();
                s.desktop.dispatch(Action::FontFamily(String::new()));
            }),
        )),
    ))
}

fn view(state: &mut State) -> impl WidgetView<State> + use<> {
    let margin = (state.desktop.preferences().font_size * 0.8).min(40.);
    let side = if state.desktop.sidebar_visible() {
        state
            .desktop
            .preferences()
            .sidebar_width
            .min(state.size.0 / 2.)
            + 8.
    } else {
        0.
    };
    let bars = if state.desktop.fullscreen() { 20. } else { 90. }
        + if state.settings { 123. } else { 0. }
        + if state.searching { 42. } else { 0. };
    state.desktop.dispatch(Action::Resize {
        width: state.size.0 - side - 30. - 2. * margin,
        height: state.size.1 - bars,
    });
    let mut screen = state.desktop.screen();
    if !screen.enabled(&Action::DeleteMark) {
        state.mark_focus = false;
    }
    if state.book_revision != screen.book_revision {
        state.book_revision = screen.book_revision;
        state.query.clear();
        state.searching = false;
        state.rule.clone_from(&screen.rule);
    }
    if state
        .menu
        .as_ref()
        .is_some_and(|m| m.0 != screen.body_revision)
    {
        state.menu = None;
    }
    state.events.fullscreen(screen.fullscreen);
    state.events.theme(screen.theme);
    let c = Controls(screen.theme);
    let p = screen.theme.palette();
    let items = screen
        .items
        .iter()
        .enumerate()
        .map(|(i, title)| {
            c.button(
                title.clone(),
                screen.selected == Some(i),
                true,
                move |s: &mut State| {
                    s.desktop.dispatch(Action::Item(i));
                    s.mark_focus = s.desktop.tab() == Tab::Marks;
                },
            )
        })
        .collect::<Vec<_>>();
    let sidebar = screen.sidebar.then(|| {
        sized_box(flex_col((
            c.group(&screen, &commands::TABS),
            (!screen.empty_hint.is_empty()).then(|| label(screen.empty_hint).color(color(p.muted))),
            portal(flex_col(items).cross_axis_alignment(CrossAxisAlignment::Fill)).flex(1.),
            screen.paged().then(|| {
                flex_row((
                    c.command(&screen, "上组", Action::ListPage(-1)),
                    c.command(&screen, "下组", Action::ListPage(1)),
                ))
            }),
            (screen.tab == Tab::Marks).then(|| c.command(&screen, "删除书签", Action::DeleteMark)),
            screen
                .enabled(&Action::ClearRecent)
                .then(|| c.command(&screen, screen.clear_label(), Action::ClearRecent)),
        )))
        .width(f64::from(side - 8.).px())
        .background_color(color(p.sidebar))
    });
    let menu = state.menu.clone().map(|(revision, line, selected)| {
        let marked =
            txtreader_core::history::bookmark_slot(&screen.bookmarks, line.clone()).is_ok();
        flex_row((
            c.button("复制", false, selected, |s| {
                s.copy = true;
                s.menu = None;
            }),
            c.button(commands::mark_label(marked), false, true, move |s| {
                s.desktop.dispatch(Action::ToggleMarkAt {
                    line: line.clone(),
                    revision,
                });
                s.menu = None;
            }),
            c.button("书签列表", false, true, |s| {
                s.desktop.dispatch(Action::Tab(Tab::Marks));
                s.menu = None;
            }),
            c.button("取消", false, true, |s| s.menu = None),
        ))
    });
    let body = page::Page::take(&mut screen, state.events.clone());
    let width = screen
        .width
        .min((state.size.0 - side - 30. - 2. * margin).max(32.));
    let paper = sized_box(sized_box(body).width(f64::from(width).px()))
        .expand()
        .padding(Padding::from_vh(0., f64::from(margin)))
        .background_color(color(screen.paper));
    let welcome = sized_box(
        flex_col((
            label("开始阅读").text_size(32.).color(color(p.text)),
            label("选择一本 txt 小说，或者把文件拖进窗口。").color(color(p.muted)),
            c.button("打开文件", true, true, State::choose),
        ))
        .cross_axis_alignment(CrossAxisAlignment::Start)
        .gap(12.px()),
    )
    .width(440.px());
    let content = flex_row((
        sidebar,
        screen.loaded.then(|| paper.flex(1.)),
        (!screen.loaded).then(|| {
            flex_col((flex_row((welcome,))
                .main_axis_alignment(MainAxisAlignment::Center)
                .must_fill_major_axis(true),))
            .main_axis_alignment(MainAxisAlignment::Center)
            .must_fill_major_axis(true)
            .flex(1.)
        }),
    ))
    .cross_axis_alignment(CrossAxisAlignment::Fill);
    let line_buttons = state.size.0 >= if screen.scrolling { 820. } else { 690. };
    let main = flex_col((
        (!screen.fullscreen).then(|| controls(state, &screen, c)),
        state.searching.then(|| search_bar(state, &screen, c)),
        state.settings.then(|| options(state, &screen, c)),
        menu,
        content.flex(1.),
        (!screen.fullscreen && !screen.loaded && !screen.status.is_empty())
            .then(|| label(screen.status.clone()).color(color(p.muted))),
        (!screen.fullscreen && screen.loaded).then(|| {
            flex_row((
                label(screen.chapter_label.clone())
                    .text_size(13.)
                    .color(color(p.muted))
                    .prop(LineBreaking::Clip)
                    .flex(1.),
                line_buttons.then(|| c.command(&screen, "卷首", Action::Home)),
                c.command(&screen, "上页", Action::Page(-1)),
                line_buttons.then(|| c.command(&screen, "上行", Action::Lines(-1))),
                screen.scrolling.then(|| c.group(&screen, &commands::SPEED)),
                line_buttons.then(|| c.command(&screen, "下行", Action::Lines(1))),
                c.command(&screen, "下页", Action::Page(1)),
                line_buttons.then(|| c.command(&screen, "卷尾", Action::End)),
                label(format!(
                    "{}    {}",
                    screen.search_label, screen.progress_label
                ))
                .text_size(13.)
                .color(color(p.muted)),
            ))
            .gap(4.px())
        }),
    ))
    .cross_axis_alignment(CrossAxisAlignment::Fill)
    .padding(4.);
    let main = sized_box(main)
        .expand()
        .background_color(color(p.window))
        .border_color(color(p.frame))
        .border_width(f64::from(p.frame_width));
    let target = state.events.clone();
    let input = xilem::view::task_raw(
        move |proxy| {
            target.bind(proxy);
            std::future::ready(())
        },
        events::handle,
    );
    fork(
        fork(main, input),
        (screen.dynamic || screen.scrolling || screen.busy).then(|| {
            task(
                |proxy| async move {
                    let mut interval = xilem::tokio::time::interval(Duration::from_millis(32));
                    loop {
                        interval.tick().await;
                        if proxy.message(()).is_err() {
                            break;
                        }
                    }
                },
                |s: &mut State, ()| s.desktop.dispatch(Action::Tick),
            )
        }),
    )
}

fn main() -> Result<(), xilem::winit::error::EventLoopError> {
    let desktop = Desktop::new();
    let events = events::Events::default();
    let theme = desktop.screen().theme;
    let state = State {
        size: (1100., 780.),
        events: events.clone(),
        rule: desktop.screen().rule,
        family: desktop.screen().font_family,
        book_revision: 0,
        menu: None,
        copy: false,
        mark_focus: false,
        desktop,
        query: String::new(),
        settings: false,
        searching: false,
    };
    let window = WindowOptions::new("TXTReader · Xilem")
        .with_initial_window_icon(events::icon(theme))
        .with_initial_inner_size(LogicalSize::new(1100., 780.));
    let event_loop = EventLoop::with_user_event().build()?;
    let proxy = event_loop.create_proxy();
    let (inner, windows) = Xilem::new_simple(state, view, window)
        .into_driver_and_windows(move |e| proxy.send_event(e).map_err(|e| e.0));
    let masonry = masonry_winit::app::MasonryState::new(
        event_loop.create_proxy(),
        windows,
        xilem::masonry::theme::default_property_set(),
    );
    event_loop.run_app(&mut events::Window {
        masonry,
        driver: events::Driver {
            inner,
            #[cfg(all(feature = "tray", target_os = "linux"))]
            tray: events.tray(theme),
            events,
            theme,
        },
        mods: Default::default(),
        scale: 1.,
    })
}
