#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]
mod chrome;
mod events;
mod page;
mod toolbar;
use std::time::Duration;
use txtreader_core::{Action, Desktop, Screen, Tab, commands, theme::Theme};
use xilem::{
    Color, EventLoop, WidgetView, WindowOptions, Xilem,
    core::{fork, one_of::OneOf4},
    dpi::LogicalSize,
    masonry::properties::{
        LineBreaking, Padding, PlaceholderColor, SelectionColor,
        types::{AsUnit, CrossAxisAlignment, UnitPoint},
    },
    style::Style,
    view::{
        FlexExt, button, flex_col, flex_row, label, portal, sized_box, task, text_input, zstack,
    },
};

struct State {
    desktop: Desktop,
    icons: toolbar::Icons,
    hint: Option<toolbar::Hover>,
    mark_menu: Option<(u64, usize, f64)>,
    query: String,
    rule: String,
    family: String,
    book_revision: u64,
    menu: Option<(u64, std::ops::Range<usize>, bool)>,
    recent: bool,
    copy: bool,
    mark_focus: bool,
    editor: Option<Editor>,
    searching: bool,
    size: (f32, f32),
    events: events::Events,
}

impl State {
    fn dismiss_recent(&mut self) {
        self.mark_menu = None;
        if self.recent {
            self.desktop.dispatch(Action::CancelClearRecent);
            self.recent = false;
        }
    }
    fn toggle_recent(&mut self) {
        if self.recent {
            self.dismiss_recent();
        } else {
            self.menu = None;
            self.mark_focus = false;
            self.hint = None;
            self.desktop.dispatch(Action::CancelClearRecent);
            self.recent = true;
        }
    }
    fn submit_search(&mut self) {
        self.searching = commands::keep_search_open(self.desktop.fullscreen(), &self.query);
        self.desktop.dispatch(Action::Search(self.query.clone()));
    }

    fn edit(&mut self, mode: Editor) {
        self.searching = false;
        self.editor = Some(mode);
        self.hint = None;
        let screen = self.desktop.screen();
        self.family = screen.font_family;
        self.rule = screen.rule;
        self.events.focus_field();
    }

    fn apply(&mut self) {
        match self.editor.take() {
            Some(Editor::Rule) => self.desktop.dispatch(Action::Rule(self.rule.clone())),
            Some(Editor::Font) => self
                .desktop
                .dispatch(Action::FontFamily(self.family.trim().to_owned())),
            None => {}
        }
    }

    fn choose(&mut self) {
        if let Some(path) = rfd::FileDialog::new()
            .set_title("打开小说")
            .add_filter("文本文件", &["txt"])
            .pick_file()
        {
            self.open(path);
        }
    }
    fn open(&mut self, path: std::path::PathBuf) {
        self.desktop.dispatch(Action::Open(path));
    }
}

#[derive(Clone, Copy)]
struct Controls(Theme, txtreader_core::theme::Palette);

impl Controls {
    fn button(
        self,
        title: impl Into<String>,
        selected: bool,
        enabled: bool,
        callback: impl Fn(&mut State) + Send + Sync + 'static,
    ) -> impl WidgetView<State> {
        let p = self.1;
        let text = if selected { p.accent_text } else { p.text };
        let fill = if selected { p.accent } else { p.base };
        let radius = match self.0 {
            Theme::MacOs => 8.,
            Theme::Xp => 2.,
            _ => 4.,
        };
        button(
            label(title.into())
                .text_size(13.)
                .prop(LineBreaking::WordWrap)
                .color(color(text)),
            callback,
        )
        .disabled(!enabled)
        .padding(3.)
        .background_color(color(fill))
        .disabled_background_color(color(p.window))
        .active_background_color(color(if selected { p.accent } else { p.selected }))
        .border_color(color(p.border))
        .hovered_border_color(color(p.accent))
        .corner_radius(radius)
    }

    fn input(self, field: xilem::view::TextInput<State, ()>) -> impl WidgetView<State> {
        let p = self.1;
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
        let selected = matches!(action, Action::Tab(tab) if tab == screen.tab);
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
                .map(|cmd| self.command(screen, cmd.label, cmd.action.clone()))
                .collect::<Vec<_>>(),
        )
        .gap(2.px())
    }
}

fn color(rgb: u32) -> Color {
    Color::from_rgb8((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)
}

#[derive(Clone, Copy, PartialEq)]
enum Editor {
    Rule,
    Font,
}

fn editor(s: &State, mode: Editor, c: Controls) -> impl WidgetView<State> + use<> {
    let (name, value, hint) = match mode {
        Editor::Font => ("设置字体", s.family.clone(), "系统字体名称，留空恢复默认"),
        Editor::Rule => ("章节规则", s.rule.clone(), "章节正则，留空保持不变"),
    };
    let field = text_input(value, move |s: &mut State, v| match mode {
        Editor::Font => s.family = v,
        Editor::Rule => s.rule = v,
    })
    .placeholder(hint)
    .on_enter(|s: &mut State, _| s.apply());
    sized_box(flex_row((
        label(name).text_size(13.).color(color(c.1.text)),
        sized_box(c.input(field)).expand_width().flex(1.),
        c.button("应用", false, true, State::apply),
        c.button("取消", false, true, |s| s.editor = None),
    )))
    .height(41.px())
}

fn view(state: &mut State) -> impl WidgetView<State> + use<> {
    let margin = (state.desktop.preferences().font_size * 0.8).min(40.);
    let side = if state.desktop.sidebar_visible() {
        txtreader_core::history::sidebar_width(
            state.desktop.preferences().sidebar_width,
            state.size.0 - 24.,
        ) + 8.
    } else {
        0.
    };
    let bars = if state.desktop.fullscreen() {
        0.
    } else {
        71. + state.desktop.preferences().theme.caption(0.).height
    } + if state.desktop.fullscreen() && (state.searching || state.editor.is_some()) {
        42.
    } else {
        0.
    };
    state.desktop.dispatch(Action::Resize {
        width: state.size.0 - side - 30. - 2. * margin,
        height: state.size.1 - bars,
    });
    let mut screen = state.desktop.screen();
    if !screen.enabled(&Action::DeleteMark) {
        state.mark_focus = false;
    }
    if state.book_revision != screen.book_revision {
        state.dismiss_recent();
        state.book_revision = screen.book_revision;
        state.events.title(&screen.title);
        state.editor = None;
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
    let p = screen.theme.reader_palette(screen.paper, screen.ink);
    let c = Controls(screen.theme, p);
    let items = screen
        .items
        .iter()
        .enumerate()
        .map(|(i, title)| {
            let selected = screen.selected == Some(i);
            let ink = if selected {
                p.accent_text
            } else if screen.theme == Theme::Xp {
                0x1c4ba0
            } else {
                p.text
            };
            xilem::view::button_any_pointer(
                sized_box(
                    label(title.clone())
                        .text_size(14.)
                        .color(color(ink))
                        .prop(LineBreaking::WordWrap),
                )
                .expand_width(),
                move |s: &mut State, pointer| {
                    use xilem::masonry::core::PointerButton;
                    match pointer {
                        Some(PointerButton::Secondary) if s.desktop.tab() == Tab::Marks => {
                            let y = s.hint.map_or(120., |(_, _, y)| y);
                            s.mark_menu = Some((s.desktop.screen().items_revision, i, y));
                        }
                        None | Some(PointerButton::Primary) => {
                            s.desktop.dispatch(Action::Item(i));
                            s.mark_focus = s.desktop.tab() == Tab::Marks;
                        }
                        _ => {}
                    }
                },
            )
            .prop(toolbar::Hint(Some(toolbar::Target::Item(i))))
            .padding(Padding::from_vh(5., 8.))
            .border_width(0.)
            .active_background_color(color(p.selected))
            .background_color(color(if selected { p.accent } else { p.sidebar }))
        })
        .collect::<Vec<_>>();
    let sidebar = screen.sidebar.then(|| {
        sized_box(flex_col((
            screen
                .show_tabs()
                .then(|| c.group(&screen, &commands::TABS)),
            (!screen.empty_hint.is_empty()).then(|| label(screen.empty_hint).color(color(p.muted))),
            portal(
                flex_col(items)
                    .gap(0.px())
                    .cross_axis_alignment(CrossAxisAlignment::Fill),
            )
            .flex(1.),
            screen.paged().then(|| {
                flex_row((
                    c.command(&screen, "上组", Action::ListPage(-1)),
                    c.command(&screen, "下组", Action::ListPage(1)),
                ))
            }),
            screen
                .enabled(&Action::ClearRecent)
                .then(|| c.command(&screen, screen.clear_label(), Action::ClearRecent)),
        )))
        .prop(events::Sidebar)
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
    // Parley uses a synthetic one-byte line for empty text. Keep the empty
    // paper free of text layout, selection and accessibility ranges.
    let body =
        (!screen.body.is_empty()).then(|| page::Page::take(&mut screen, state.events.clone()));
    let width = screen
        .width
        .min((state.size.0 - side - 30. - 2. * margin).max(32.));
    let surface = zstack((body,)).alignment(UnitPoint::TOP_LEFT);
    let paper = sized_box(sized_box(surface).width(f64::from(width).px()))
        .expand()
        .padding(Padding::from_vh(0., f64::from(margin)))
        .background_color(color(screen.paper));
    let content = if let Some(sidebar) = sidebar {
        let available = (state.size.0 - 16. - 2. * f32::from(p.frame_width)).max(1.);
        let fraction = ((side - 8. + 0.5) / available).clamp(0., 1.);
        xilem::core::one_of::OneOf2::A(
            xilem::view::split(sidebar, paper)
                .split_point(f64::from(fraction))
                .bar_size(1.px())
                .min_bar_area(8.px())
                .min_size(
                    f64::from(txtreader_core::history::MIN_SIDEBAR_WIDTH).px(),
                    f64::from(txtreader_core::history::MIN_READING_WIDTH).px(),
                ),
        )
    } else {
        xilem::core::one_of::OneOf2::B(paper)
    };
    let main = flex_col((
        (!screen.fullscreen).then(|| chrome::caption(&screen, c)),
        (state.editor.is_none() && (!screen.fullscreen || state.searching))
            .then(|| toolbar::view(state, &screen, c)),
        state.editor.map(|mode| editor(state, mode, c)),
        menu,
        content.flex(1.),
        (!screen.fullscreen).then(|| {
            let title = if screen.chapter_label.is_empty() {
                "就绪".to_owned()
            } else {
                screen.chapter_label.clone()
            };
            let progress = if screen.loaded {
                screen.progress_label.clone()
            } else {
                "进度: --%".to_owned()
            };
            flex_row((
                sized_box(
                    label(title)
                        .text_size(13.)
                        .color(color(p.muted))
                        .prop(LineBreaking::Clip),
                )
                .expand_width()
                .flex(1.),
                label(screen.search_label.clone())
                    .text_size(13.)
                    .color(color(p.muted)),
                label(progress).text_size(13.).color(color(p.muted)),
            ))
            .gap(12.px())
            .padding(Padding::from_vh(4., 8.))
        }),
    ))
    .gap(0.px())
    .cross_axis_alignment(CrossAxisAlignment::Fill)
    .padding(Padding::horizontal(4.));
    if state
        .mark_menu
        .is_some_and(|(rev, _, _)| !screen.sidebar || rev != screen.items_revision)
    {
        state.mark_menu = None;
    }
    let anchor = |x: f64, y: f64| {
        UnitPoint::new(
            (x / f64::from(state.size.0).max(1.)).clamp(0., 1.),
            (y / (f64::from(state.size.1) - 64.).max(1.)).clamp(0., 1.),
        )
    };
    let hint = state
        .hint
        .filter(|_| !state.recent && state.mark_menu.is_none())
        .and_then(|(target, x, y)| {
            let (text, x) = match target {
                toolbar::Target::Tool(tool) => {
                    (tool.hint(screen.scrolling, screen.dynamic).to_owned(), x)
                }
                toolbar::Target::Item(i) => {
                    (screen.item_hints.get(i)?.clone(), f64::from(side) + 10.)
                }
            };
            let tip = sized_box(
                label(text)
                    .text_size(13.)
                    .color(color(p.text))
                    .prop(LineBreaking::WordWrap),
            )
            .padding(5.)
            .background_color(color(p.base))
            .border_color(color(p.border))
            .border_width(1.);
            Some(xilem::view::zstack_item(tip, anchor(x, y + 6.)))
        });
    let mark_menu = state.mark_menu.map(|(_, i, y)| {
        xilem::view::zstack_item(
            c.button("删除书签", false, true, move |s| {
                s.mark_menu = None;
                s.desktop.dispatch(Action::DeleteMarkAt(i));
            }),
            anchor(60., y),
        )
    });
    let dismiss = (state.recent || state.mark_menu.is_some()).then(|| {
        button(sized_box(label("")).expand(), State::dismiss_recent)
            .padding(0.)
            .border_width(0.)
            .background_color(Color::TRANSPARENT)
            .active_background_color(Color::TRANSPARENT)
    });
    let recent = state
        .recent
        .then(|| toolbar::recent_menu(&screen, c, state.size.0));
    let main = zstack((main, hint, dismiss, recent, mark_menu)).alignment(UnitPoint::TOP_LEFT);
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
    let wake = events.clone();
    desktop.on_theme_change(move || wake.send(events::Input::SystemTheme));
    let theme = desktop.screen().theme;
    let state = State {
        size: (1024., 768.),
        icons: toolbar::Icons::default(),
        hint: None,
        mark_menu: None,
        events: events.clone(),
        rule: desktop.screen().rule,
        family: desktop.screen().font_family,
        book_revision: 0,
        menu: None,
        recent: false,
        copy: false,
        mark_focus: false,
        desktop,
        query: String::new(),
        editor: None,
        searching: false,
    };
    let window = WindowOptions::new(txtreader_core::APPLICATION_TITLE)
        .with_decorations(false)
        .with_initial_window_icon(events::icon(theme))
        .with_initial_inner_size(LogicalSize::new(1024., 768.))
        .with_min_inner_size(LogicalSize::new(720., 430.));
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
        hover: None,
        pointer: (0., 0.),
        edge: None,
        last_press: None,
    })
}
