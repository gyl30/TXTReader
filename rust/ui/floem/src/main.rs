#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

mod skin;
use floem::{
    Application, ViewId, action,
    event::{Event, EventListener, EventPropagation},
    keyboard::{Key, KeyEventExtModifierSupplement, NamedKey},
    menu::{Menu, MenuItem},
    prelude::*,
    text::{Attrs, AttrsList, Cursor, FamilyOwned, LineHeightValue, TextLayout},
    window::WindowConfig,
};
use std::{ops::Range, rc::Rc, time::Duration};
use txtreader_core::tracking::TrackedText;
use txtreader_core::{Action, Desktop, Screen, Tab, commands};

fn main() {
    let core = Desktop::new();
    let mut config = WindowConfig::default().size((1120., 780.));
    if let Ok(icon) =
        floem::window::Icon::from_rgba(core.screen().theme.app_icon().to_vec(), 32, 32)
    {
        config = config.window_icon(icon);
    }
    Application::new()
        .window(move |_| reader(core), Some(config))
        .run();
}

#[derive(Clone, Copy)]
struct Model {
    core: RwSignal<Desktop>,
    screen: RwSignal<Screen>,
    input: RwSignal<String>,
    selected_input: RwSignal<Option<String>>,
    rule: RwSignal<bool>,
    typing: RwSignal<bool>,
    settings: RwSignal<bool>,
    searching: RwSignal<bool>,
    page: ViewId,
    list: RwSignal<Option<ViewId>>,
    edit: ViewId,
}

impl Model {
    fn dispatch(self, action: Action) {
        let show_marks = matches!(action, Action::Tab(Tab::Marks));
        if matches!(action, Action::Open(_))
            || matches!(action, Action::Item(_))
                && self.screen.with_untracked(|s| s.tab == Tab::Recent)
        {
            self.input.set(String::new());
            self.searching.set(false);
            self.rule.set(false);
        }
        self.core.update(|d| d.dispatch(action));
        self.refresh();
        if show_marks && let Some(list) = self.list.get_untracked() {
            action::exec_after(Duration::ZERO, move |_| list.request_focus());
        }
    }
    fn refresh(self) {
        let s = self.core.with_untracked(Desktop::screen);
        if self
            .screen
            .with_untracked(|prev| prev.fullscreen != s.fullscreen)
        {
            action::set_window_maximized(s.fullscreen);
        }
        if self
            .screen
            .with_untracked(|prev| prev.book_revision != s.book_revision)
        {
            self.rule.set(false);
            self.searching.set(false);
            self.input.set(s.query.clone());
            self.page.request_focus();
        }
        self.screen.set(s);
    }
    fn open(self) {
        if let Some(path) = rfd::FileDialog::new().pick_file() {
            self.dispatch(Action::Open(path));
        }
    }
    fn focus(self, rule: bool) {
        self.rule.set(rule);
        self.searching.set(true);
        let text = self.screen.with_untracked(|s| {
            if rule {
                s.rule.clone()
            } else {
                s.query.clone()
            }
        });
        self.input.set(String::new());
        self.selected_input.set((!text.is_empty()).then_some(text));
        action::exec_after(Duration::ZERO, move |_| self.edit.request_focus());
    }
    fn restore_selection(self) {
        if let Some(text) = self.selected_input.get_untracked() {
            self.selected_input.set(None);
            self.input.set(text);
        }
    }
    fn submit(self) {
        self.restore_selection();
        let s = self.input.get_untracked();
        self.dispatch(if self.rule.get_untracked() {
            Action::Rule(s)
        } else {
            Action::Search(s)
        });
        self.searching
            .set(self.screen.with_untracked(|s| !s.query.is_empty()));
        self.rule.set(false);
        self.input
            .set(self.screen.with_untracked(|s| s.query.clone()));
        self.page.request_focus();
    }
    fn close_search(self) {
        if !self.rule.get_untracked() {
            self.dispatch(Action::Search(String::new()));
        }
        self.hide_search();
    }
    fn hide_search(self) {
        self.selected_input.set(None);
        self.searching
            .set(self.rule.get_untracked() && self.screen.with_untracked(|s| !s.query.is_empty()));
        self.rule.set(false);
        self.input
            .set(self.screen.with_untracked(|s| s.query.clone()));
        self.page.request_focus();
    }
    fn key(self, event: &Event) -> EventPropagation {
        let Event::KeyDown(key) = event else {
            return EventPropagation::Continue;
        };
        // On X11 the first modifiers-changed event may arrive after the letter.
        // The platform's text still carries the corresponding Ctrl+A..Z code.
        let control_letter = matches!(&key.key.logical_key, Key::Character(c) if c.len()==1 && c.as_bytes()[0].is_ascii_alphabetic() &&
            key.key.text_with_all_modifiers().is_some_and(|s|s.as_bytes()==[c.as_bytes()[0] & 0x1f]));
        let ctrl = key.modifiers.control() || key.modifiers.meta() || control_letter;
        let text = match &key.key.logical_key {
            Key::Character(c) => c.to_lowercase(),
            Key::Named(NamedKey::ArrowDown) => "down".into(),
            Key::Named(NamedKey::ArrowUp) => "up".into(),
            Key::Named(NamedKey::Space) => " ".into(),
            Key::Named(n) => format!("{n:?}").to_lowercase(),
            _ => return EventPropagation::Continue,
        };
        if self.typing.get_untracked() {
            return EventPropagation::Continue;
        }
        match (ctrl, text.as_str()) {
            (_, "escape")
                if self.searching.get_untracked()
                    && !self.screen.with_untracked(|s| s.clear_pending) =>
            {
                self.hide_search()
            }
            (true, "o") => self.open(),
            (true, "r") => self.focus(true),
            (false, "/") => self.focus(false),
            (false, "'") => self.dispatch(Action::Tab(Tab::Marks)),
            _ => {
                let mut handled = false;
                self.core
                    .update(|d| handled = d.key(&text, ctrl, key.modifiers.shift()));
                if !handled {
                    return EventPropagation::Continue;
                }
                self.refresh();
            }
        }
        EventPropagation::Stop
    }

    fn commands(self, commands: impl IntoIterator<Item = commands::Command>) -> impl View {
        self.controls(commands.into_iter().map(|c| (c.label, c.action)).collect())
    }
    fn controls(self, tools: Vec<(&'static str, Action)>) -> impl View {
        h_stack_from_iter(tools.into_iter().map(move |(name, a)| {
            let is_theme = matches!(a, Action::Theme);
            let tab = if let Action::Tab(tab) = a {
                Some(tab)
            } else {
                None
            };
            let caption = a.clone();
            let state = a.clone();
            button(label(move || {
                self.screen.with(|s| match caption {
                    Action::Theme => format!("主题 · {}", s.theme.name()),
                    Action::Dynamic if s.dynamic => "静态".to_owned(),
                    Action::ToggleMark => s.mark_label().to_owned(),
                    Action::Auto if s.scrolling => "暂停".to_owned(),
                    _ => name.to_owned(),
                })
            }))
            .style(move |st| {
                let active = tab.is_some_and(|t| self.screen.with(|s| s.tab == t));
                st.apply_if(is_theme || active, |st| {
                    skin::button(st, self.screen.with(|s| s.theme), true)
                })
                .apply_if(is_theme, |st| st.width(150).justify_center())
            })
            .disabled(move || self.screen.with(|s| !s.enabled(&state)))
            .action(move || {
                self.dispatch(a.clone());
                self.page.request_focus();
            })
        }))
        .style(|s| s.gap(6).flex_wrap(floem::taffy::style::FlexWrap::Wrap))
    }
    fn chrome(self) -> bool {
        !self.screen.with(|s| s.fullscreen) || self.typing.get()
    }

    fn sidebar(self) -> impl View {
        let s = self.screen;
        let revision = floem::reactive::create_memo(move |_| s.with(|a| a.items_revision));
        let list = dyn_stack(
            move || {
                revision.get();
                s.with_untracked(|a| a.items.iter().cloned().enumerate().collect::<Vec<_>>())
            },
            |item| item.clone(),
            move |(i, title)| {
                text(title)
                    .style(move |st| {
                        s.with(|a| {
                            skin::item(
                                st.width_full().padding(7).line_height(1.4),
                                a.theme,
                                a.selected == Some(i),
                            )
                            .focus(|st| st.border(1).border_color(color(a.theme.palette().accent)))
                        })
                    })
                    .keyboard_navigable()
                    .on_key_down(
                        Key::Named(NamedKey::Delete),
                        |m| m.is_empty(),
                        move |_| {
                            if s.with_untracked(|a| {
                                a.sidebar
                                    && !a.fullscreen
                                    && a.selected == Some(i)
                                    && a.enabled(&Action::DeleteMark)
                            }) {
                                self.dispatch(Action::DeleteMark);
                            }
                        },
                    )
                    .on_click_stop(move |_| {
                        self.dispatch(Action::Item(i));
                        if !s.with_untracked(|a| a.tab == Tab::Marks) {
                            self.page.request_focus();
                        }
                    })
            },
        )
        .style(|s| s.flex_col().width_full());
        let list = scroll(list)
            .style(|s| s.width_full().min_height(0).flex_grow(1_f32))
            .keyboard_navigable()
            .on_key_down(
                Key::Named(NamedKey::Delete),
                |m| m.is_empty(),
                move |_| {
                    if s.with_untracked(|a| a.enabled(&Action::DeleteMark)) {
                        self.dispatch(Action::DeleteMark);
                    }
                },
            );
        self.list.set(Some(list.id()));
        v_stack((
            self.commands(commands::TABS),
            list,
            self.controls(vec![
                ("上组", Action::ListPage(-1)),
                ("下组", Action::ListPage(1)),
            ])
            .style(move |st| st.apply_if(!s.with(Screen::paged), |st| st.hide())),
            button("删除书签")
                .disabled(move || !s.with(|s| s.enabled(&Action::DeleteMark)))
                .action(move || self.dispatch(Action::DeleteMark))
                .style(move |st| st.apply_if(s.with(|s| s.tab != Tab::Marks), |st| st.hide())),
            button(label(move || s.with(Screen::clear_label)))
                .action(move || self.dispatch(Action::ClearRecent))
                .style(move |st| {
                    st.apply_if(!s.with(|s| s.enabled(&Action::ClearRecent)), |st| st.hide())
                }),
        ))
        .style(move |st| {
            st.width(232)
                .background(color(s.with(|a| a.theme.palette().sidebar)))
                .height_full()
                .gap(7)
                .apply_if(!self.chrome() || !s.with(|s| s.sidebar), |st| st.hide())
        })
    }
}

fn tick(model: Model) {
    let interval = if model.screen.with_untracked(|s| s.scrolling) {
        24
    } else {
        100
    };
    action::exec_after(Duration::from_millis(interval), move |_| {
        let Some(active) = model
            .screen
            .try_with_untracked(|s| s.map(|s| s.dynamic || s.scrolling || s.busy))
        else {
            return;
        };
        if active {
            model.dispatch(Action::Tick);
        }
        tick(model);
    });
}

fn color(rgb: u32) -> Color {
    Color::rgb8((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)
}

type Rows = RwSignal<Vec<(Range<f32>, Range<usize>)>>;

fn highlight(
    layout: &TextLayout,
    range: Range<usize>,
    color: floem::peniko::Color,
) -> impl View + use<> {
    let mut fills = Vec::new();
    for run in layout.layout_runs() {
        let line = &layout.lines_range()[run.line_i];
        if line.start >= range.end {
            break;
        }
        if line.end <= range.start {
            continue;
        }
        let cursor = |i: usize| Cursor::new(run.line_i, i.clamp(line.start, line.end) - line.start);
        if let Some((x, w)) = run.highlight(cursor(range.start), cursor(range.end))
            && w > 0.
        {
            let (y, h) = (run.line_top, run.line_height);
            fills.push(empty().style(move |st| {
                st.absolute()
                    .inset_left(x)
                    .inset_top(y)
                    .width(w)
                    .height(h)
                    .background(color)
            }));
        }
    }
    stack_from_iter(fills).style(|st| st.absolute().size_full())
}

fn reading_text(s: &Screen, width: f32, rows: Rows) -> impl View + use<> {
    let tracked = TrackedText::new(&s.body, s.font_size, s.letter_spacing);
    let family = FamilyOwned::parse_list(&s.font_family).collect::<Vec<_>>();
    let normal = Attrs::new()
        .family(&family)
        .font_size(s.font_size)
        .line_height(LineHeightValue::Normal(s.line_spacing))
        .color(color(s.ink));
    let mut spans = AttrsList::new(normal);
    if let Some(hit) = s
        .highlights
        .iter()
        .find(|hit| Some(hit.start) == s.active_hit)
    {
        spans.add_span(
            tracked.display(hit.clone()),
            normal.color(color(s.match_fg)),
        );
    }
    let mut layout = TextLayout::new();
    layout.set_text(&tracked.text, spans);
    layout.set_size(width, f32::MAX);
    rows.set(
        layout
            .layout_runs()
            .map(|run| {
                let start = layout.lines_range()[run.line_i].start;
                let lo = run.glyphs.iter().map(|g| g.start).min().unwrap_or(0);
                let hi = run.glyphs.iter().map(|g| g.end).max().unwrap_or(0);
                (
                    run.line_top..run.line_top + run.line_height,
                    tracked.source(start + lo..start + hi),
                )
            })
            .collect(),
    );
    let fills = s
        .highlights
        .iter()
        .map(|hit| {
            let bg = if Some(hit.start) == s.active_hit {
                s.match_bg
            } else {
                s.match_tint
            };
            highlight(&layout, tracked.display(hit.clone()), color(bg))
        })
        .collect::<Vec<_>>();
    let layout = Rc::new(layout);
    let selection = RwSignal::new(0..0);
    let anchor = RwSignal::new(None);
    let hit_test = {
        let layout = layout.clone();
        move |e: &Event| {
            let cursor = layout.hit_point(e.point()?);
            Some(layout.lines_range().get(cursor.line)?.start + cursor.index)
        }
    };
    let down = hit_test.clone();
    let source = s.body.clone();
    let select = layout.clone();
    let bg = color(s.theme.palette().selected);
    stack((
        stack_from_iter(fills).style(|st| st.absolute().size_full()),
        dyn_container(
            move || selection.get(),
            move |range| highlight(&select, range, bg),
        )
        .style(|st| st.absolute().size_full()),
        rich_text(move || (*layout).clone()).style(|st| st.width_full()),
    ))
    .style(|st| st.width_full())
    .keyboard_navigable()
    .on_event_cont(EventListener::PointerDown, move |e| {
        anchor.set(down(e));
        selection.set(0..0);
    })
    .on_event_cont(EventListener::PointerMove, move |e| {
        if let Some(a) = anchor.get_untracked()
            && let Some(b) = hit_test(e)
        {
            selection.set(a.min(b)..a.max(b));
        }
    })
    .on_event_cont(EventListener::PointerUp, move |_| anchor.set(None))
    .on_event_cont(EventListener::PointerLeave, move |_| anchor.set(None))
    .on_key_down(
        Key::Character("c".into()),
        |m| m.control() || m.meta(),
        move |_| {
            if let Some(text) = source.get(tracked.source(selection.get_untracked()))
                && !text.is_empty()
            {
                let _ = floem::Clipboard::set_contents(text.to_owned());
            }
        },
    )
}

fn reader(core: Desktop) -> impl IntoView {
    let s = RwSignal::new(core.screen());
    let input = RwSignal::new(String::new());
    let search = text_input(input);
    let width = RwSignal::new(s.with_untracked(|a| a.width));
    let rows = Rows::new(Vec::new());
    let key = floem::reactive::create_memo(move |_| {
        s.with(|a| {
            (
                a.body_revision,
                a.match_bg,
                a.match_fg,
                a.match_tint,
                a.ink,
                width.get(),
            )
        })
    });
    let text = dyn_container(
        move || key.get(),
        move |(_, _, _, _, _, w)| s.with_untracked(|a| reading_text(a, w, rows)),
    )
    .style(move |st| s.with(|a| st.width_full().max_width(a.width).inset_top(-a.scroll_y)))
    .on_resize(move |r| width.set(r.width() as f32));
    let page = container(text).keyboard_navigable();
    let model = Model {
        core: RwSignal::new(core),
        screen: s,
        input,
        selected_input: RwSignal::new(None),
        rule: RwSignal::new(false),
        typing: RwSignal::new(false),
        settings: RwSignal::new(false),
        searching: RwSignal::new(false),
        page: page.id(),
        list: RwSignal::new(None),
        edit: search.id(),
    };
    // Floem 0.2 exposes no programmatic TextInput selection. Preserve the
    // original value for Enter and replace it on the first edit after '/'.
    let selected = model.selected_input;
    floem::reactive::create_updater(
        move || input.with(|s| !s.is_empty()),
        move |typed| {
            if typed {
                selected.set(None);
            }
        },
    );
    let search = search
        .on_event_cont(EventListener::FocusGained, move |_| model.typing.set(true))
        .on_event_cont(EventListener::FocusLost, move |_| {
            model.typing.set(false);
            model.restore_selection();
        })
        .on_event_cont(EventListener::PointerDown, move |_| {
            model.restore_selection()
        })
        .on_event_cont(EventListener::KeyDown, move |e| {
            let Event::KeyDown(event) = e else { return };
            if let Some(value) = selected.get_untracked() {
                match &event.key.logical_key {
                    Key::Named(NamedKey::Delete | NamedKey::Backspace) => {
                        selected.set(None);
                        input.set(String::new());
                    }
                    Key::Named(
                        NamedKey::ArrowLeft | NamedKey::ArrowRight | NamedKey::Home | NamedKey::End,
                    ) => model.restore_selection(),
                    Key::Character(c)
                        if (event.modifiers.control() || event.modifiers.meta())
                            && (c == "c" || c == "x") =>
                    {
                        let _ = floem::Clipboard::set_contents(value);
                        if c == "x" {
                            selected.set(None);
                            input.set(String::new());
                        }
                    }
                    _ => {}
                }
            }
        })
        .on_key_down(
            Key::Named(NamedKey::Enter),
            |_| true,
            move |_| model.submit(),
        )
        .on_key_down(
            Key::Named(NamedKey::Escape),
            |_| true,
            move |_| model.hide_search(),
        )
        .style(|st| st.width_full());
    let search = stack((
        search,
        label(move || selected.get().unwrap_or_default())
            .style(move |st| {
                let p = s.with(|a| a.theme.palette());
                st.absolute()
                    .inset_left(6)
                    .inset_top(4)
                    .background(color(p.accent))
                    .color(color(p.accent_text))
                    .max_width(100.pct())
                    .text_ellipsis()
                    .apply_if(selected.with(Option::is_none), |st| st.hide())
            })
            .on_click_stop(move |_| {
                model.restore_selection();
                model.edit.request_focus();
            }),
    ))
    .style(|st| st.flex_grow(1_f32).min_width(100));
    let toolbar = h_stack((
        button("打开")
            .style(move |st| skin::button(st, s.with(|s| s.theme), true))
            .action(move || model.open()),
        model.controls(vec![("最近", Action::Tab(Tab::Recent))]),
        model.commands(commands::READING),
        empty().style(|st| st.flex_grow(1_f32)),
        button("查找 /").action(move || model.focus(false)),
        button(label(move || {
            if model.settings.get() {
                "收起排版"
            } else {
                "排版"
            }
        }))
        .action(move || model.settings.update(|v| *v = !*v)),
        model.controls(vec![
            ("自动滚动", Action::Auto),
            ("全屏", Action::Fullscreen),
        ]),
    ))
    .style(move |st| {
        skin::toolbar(st, s.with(|s| s.theme))
            .gap(6)
            .flex_wrap(floem::taffy::style::FlexWrap::Wrap)
            .items_center()
            .apply_if(!model.chrome(), |st| st.hide())
    });
    let family = RwSignal::new(s.with_untracked(|a| a.font_family.clone()));
    let apply_family = move || {
        model.dispatch(Action::FontFamily(family.get_untracked().trim().to_owned()));
        model.page.request_focus();
    };
    let tools = h_stack((
        model.commands(commands::APPEARANCE),
        text_input(family)
            .placeholder("默认字体")
            .on_event_cont(EventListener::FocusGained, move |_| model.typing.set(true))
            .on_event_cont(EventListener::FocusLost, move |_| model.typing.set(false))
            .on_key_down(
                Key::Named(NamedKey::Enter),
                |_| true,
                move |_| apply_family(),
            )
            .style(|st| st.width(146)),
        button("应用字体").action(apply_family),
        button("规则").action(move || model.focus(true)),
    ))
    .style(move |st| {
        skin::toolbar(st, s.with(|a| a.theme))
            .gap(6)
            .flex_wrap(floem::taffy::style::FlexWrap::Wrap)
            .apply_if(!model.settings.get() || !model.chrome(), |st| st.hide())
    });
    let searchbar = h_stack((
        label(move || {
            if model.rule.get() {
                "章节正则"
            } else {
                "全文查找"
            }
        }),
        search,
        button(label(
            move || if model.rule.get() { "应用" } else { "查找" },
        ))
        .action(move || model.submit()),
        model.commands(commands::MATCHES).style(move |st| {
            st.apply_if(model.rule.get() || s.with(|a| a.query.is_empty()), |st| {
                st.hide()
            })
        }),
        button(label(move || {
            if model.rule.get() {
                "取消"
            } else {
                "关闭查找"
            }
        }))
        .action(move || model.close_search()),
    ))
    .style(move |st| {
        skin::toolbar(st, s.with(|a| a.theme))
            .gap(6)
            .items_center()
            .apply_if(!model.searching.get() || !model.chrome(), |st| st.hide())
    });
    let page = page
        .style(move |st| {
            st.flex_grow(1_f32)
                .min_width(0)
                .flex_basis(0)
                .height_full()
                .justify_center()
                .padding(16)
                .background(color(s.with(|a| a.paper)))
        })
        .on_resize(move |rect| {
            if rect.width() > 100. && rect.height() > 100. {
                model.dispatch(Action::Resize {
                    width: rect.width() as f32 - 32.,
                    height: rect.height() as f32 - 32.,
                })
            }
        })
        .on_event_stop(EventListener::PointerWheel, move |e| {
            if let Event::PointerWheel(e) = e {
                model.dispatch(Action::Lines(3 * e.delta.y.signum() as i32))
            }
        })
        .on_event_stop(EventListener::SecondaryClick, move |e| {
            let mut menu = Menu::new("");
            if let Some(point) = e.point()
                && let Some(line) = rows.with_untracked(|rows| {
                    let y = point.y as f32 - 16. + s.with_untracked(|a| a.scroll_y);
                    rows.iter()
                        .find(|(ys, _)| ys.contains(&y))
                        .map(|(_, line)| line.clone())
                })
                && s.with_untracked(|a| a.loaded && line.start < a.body.len())
            {
                let (revision, marked) = s.with_untracked(|a| {
                    (
                        a.body_revision,
                        txtreader_core::history::bookmark_slot(&a.bookmarks, line.clone()).is_ok(),
                    )
                });
                menu = menu.entry(MenuItem::new(commands::mark_label(marked)).action(move || {
                    model.dispatch(Action::ToggleMarkAt {
                        line: line.clone(),
                        revision,
                    });
                }));
            }
            menu = menu.entry(
                MenuItem::new("书签列表").action(move || model.dispatch(Action::Tab(Tab::Marks))),
            );
            action::show_context_menu(menu, None);
        })
        .on_click_cont(move |_| model.page.request_focus());
    let bottom = h_stack((
        model.controls(vec![("上页", Action::Page(-1))]),
        slider::slider(move || (s.with(|a| a.progress) as f64 * 100.).pct())
            .slider_style(move |st| {
                s.with(|s| {
                    let p = s.theme.palette();
                    st.handle_color(floem::peniko::Brush::Solid(color(p.accent)))
                        .bar_color(color(p.selected))
                        .accent_bar_color(color(p.accent))
                })
            })
            .on_change_pct(move |p| model.dispatch(Action::Jump(p.0 as f32 / 100.)))
            .style(|st| st.flex_grow(1_f32)),
        model.controls(vec![("下页", Action::Page(1))]),
        model
            .commands(commands::SPEED)
            .style(move |st| st.apply_if(!s.with(|a| a.scrolling), |st| st.hide())),
    ))
    .style(move |st| {
        st.width_full()
            .gap(12)
            .items_center()
            .apply_if(!model.chrome(), |st| st.hide())
    });
    tick(model);
    model.page.request_focus();
    v_stack((
        toolbar,
        tools,
        searchbar,
        h_stack((model.sidebar(), page)).style(|st| {
            st.width_full()
                .gap(8)
                .flex_grow(1_f32)
                .flex_basis(0)
                .min_height(0)
        }),
        bottom,
        label(move || s.with(|a| a.status.clone())).style(move |st| {
            st.width_full()
                .text_ellipsis()
                .apply_if(!model.chrome(), |st| st.hide())
        }),
    ))
    .style(move |st| {
        skin::window(st, s.with(|s| s.theme), model.chrome())
            .size_full()
            .font_size(15.)
            .padding(if model.chrome() { 8 } else { 0 })
            .gap(6)
    })
    .window_title(move || format!("{} · Floem", s.with(|a| a.title.clone())))
    .on_event(EventListener::KeyDown, move |e| model.key(e))
}
