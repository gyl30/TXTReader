#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

mod chrome;
mod field;
mod skin;
mod toolbar;
use floem::{
    Application, ViewId, WindowIdExt, action,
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

fn main() -> std::process::ExitCode {
    #[cfg(all(target_os = "linux", feature = "tray"))]
    if let Some(status) = txtreader_core::tray::host::run_if_available() {
        return status;
    }
    let core = Desktop::new();
    let mut config = WindowConfig::default()
        .undecorated(true)
        .size((1024., 768.));
    if let Ok(icon) =
        floem::window::Icon::from_rgba(core.screen().theme.app_icon().to_vec(), 32, 32)
    {
        config = config.window_icon(icon);
    }
    Application::new()
        .window(move |id| reader(core, id), Some(config))
        .run();
    std::process::ExitCode::SUCCESS
}

#[derive(Clone, Copy)]
struct Model {
    core: RwSignal<Desktop>,
    screen: RwSignal<Screen>,
    input: RwSignal<String>,
    selected_input: RwSignal<Option<String>>,
    selection: RwSignal<Range<usize>>,
    rule: RwSignal<bool>,
    font: RwSignal<bool>,
    typing: RwSignal<bool>,
    searching: RwSignal<bool>,
    was_maximized: RwSignal<bool>,
    window_width: RwSignal<f32>,
    page: ViewId,
    list: RwSignal<Option<ViewId>>,
    edit: ViewId,
}

impl Model {
    fn dispatch(self, action: Action) {
        let show_marks = matches!(action, Action::Tab(Tab::Marks));
        if matches!(action, Action::Open(_) | Action::OpenRecent(_))
            || matches!(action, Action::Item(_))
                && self.screen.with_untracked(|s| s.tab == Tab::Recent)
        {
            self.searching.set(false);
            self.rule.set(false);
            self.font.set(false);
            self.input.set(String::new());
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
            self.page.request_focus();
            self.searching.set(false);
            self.rule.set(false);
            self.font.set(false);
            self.set_fullscreen(s.fullscreen);
        }
        if self
            .screen
            .with_untracked(|prev| prev.book_revision != s.book_revision)
        {
            self.rule.set(false);
            self.font.set(false);
            self.searching.set(false);
            self.input.set(s.query.clone());
            self.page.request_focus();
        }
        self.screen.set(s);
    }
    fn set_fullscreen(self, enabled: bool) {
        let Some(window) = self.page.window_id() else {
            return;
        };
        #[cfg(target_os = "linux")]
        if let Some(xid) = chrome::xid(window) {
            if let Err(error) = txtreader_core::x11::set_fullscreen(xid, enabled) {
                eprintln!("切换全屏失败，{error}");
            }
            return;
        }
        if enabled {
            self.was_maximized.set(window.is_maximized());
        }
        window.maximized(enabled || self.was_maximized.get_untracked());
    }
    fn open(self) {
        if let Some(path) = rfd::FileDialog::new()
            .set_title("打开小说")
            .add_filter("文本文件", &["txt"])
            .pick_file()
        {
            self.dispatch(Action::Open(path));
        }
    }
    fn focus(self, rule: bool) {
        self.font.set(false);
        self.rule.set(rule);
        self.searching.set(true);
        let text = self.screen.with_untracked(|s| {
            if rule {
                s.rule.clone()
            } else {
                s.query.clone()
            }
        });
        self.selected_input.set((!text.is_empty()).then_some(text));
        self.input.set(String::new());
        action::exec_after(Duration::ZERO, move |_| self.edit.request_focus());
    }
    fn focus_font(self) {
        self.rule.set(false);
        self.font.set(true);
        self.searching.set(true);
        self.selected_input.set(None);
        self.input
            .set(self.screen.with_untracked(|s| s.font_family.clone()));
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
        self.dispatch(if self.font.get_untracked() {
            Action::FontFamily(s.trim().to_owned())
        } else if self.rule.get_untracked() {
            Action::Rule(s)
        } else {
            Action::Search(s)
        });
        self.searching.set(
            self.screen
                .with_untracked(|s| commands::keep_search_open(s.fullscreen, &s.query)),
        );
        self.rule.set(false);
        self.font.set(false);
        self.input
            .set(self.screen.with_untracked(|s| s.query.clone()));
        self.page.request_focus();
    }
    fn hide_search(self) {
        self.selected_input.set(None);
        self.searching.set(
            self.rule.get_untracked()
                && self
                    .screen
                    .with_untracked(|s| commands::keep_search_open(s.fullscreen, &s.query)),
        );
        self.rule.set(false);
        self.font.set(false);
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
        if key.key.repeat && txtreader_core::commands::toggle_shortcut(&text, ctrl) {
            return EventPropagation::Stop;
        }
        if self.typing.get_untracked()
            && (!self.searching.get_untracked()
                || self.rule.get_untracked()
                || self.font.get_untracked()
                || !commands::window_shortcut(&text, ctrl))
        {
            return EventPropagation::Continue;
        }
        match (ctrl, text.as_str()) {
            (_, "escape") if self.searching.get_untracked() => return EventPropagation::Stop,
            (true, "a") => self
                .selection
                .set(0..self.screen.with_untracked(|s| s.body.len())),
            (true, "c") => self.screen.with_untracked(|s| {
                if let Some(text) = s.body.get(self.selection.get_untracked())
                    && !text.is_empty()
                {
                    let _ = floem::Clipboard::set_contents(text.to_owned());
                }
            }),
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
            let tab = if let Action::Tab(tab) = a {
                Some(tab)
            } else {
                None
            };

            let state = a.clone();
            button(name)
                .style(move |st| {
                    let active = tab.is_some_and(|t| self.screen.with(|s| s.tab == t));
                    st.apply_if(active, |st| self.screen.with(|s| skin::button(st, s, true)))
                })
                .disabled(move || self.screen.with(|s| !s.enabled(&state)))
                .action(move || {
                    self.dispatch(a.clone());
                    self.page.request_focus();
                })
        }))
        .style(|s| s.gap(2))
    }
    fn chrome(self) -> bool {
        !self.screen.with(|s| s.fullscreen)
    }

    fn recent(self, compact: bool) {
        let files = self.screen.with_untracked(|s| s.recent_files.clone());
        let mut menu = Menu::new("");
        if files.is_empty() {
            menu = menu.entry(MenuItem::new("（无最近文件）").enabled(false));
        }
        for (index, file) in files.iter().enumerate() {
            menu = menu.entry(MenuItem::new(&file.name).action(move || {
                self.dispatch(Action::OpenRecent(index));
                self.page.request_focus();
            }));
        }
        let clear = MenuItem::new("清空列表")
            .enabled(!files.is_empty())
            .action(move || {
                let confirmed = rfd::MessageDialog::new()
                    .set_title("清空最近阅读")
                    .set_description(txtreader_core::commands::clear_confirmation(files.len()))
                    .set_buttons(rfd::MessageButtons::OkCancel)
                    .show();
                if confirmed == rfd::MessageDialogResult::Ok {
                    self.core.update(Desktop::clear_recent_confirmed);
                    self.refresh();
                }
            });
        let left = if compact { 33. } else { 45. };
        let top = f64::from(txtreader_core::toolbar::HEIGHT)
            + self
                .screen
                .with_untracked(|a| f64::from(a.theme.caption(0.).height));
        action::show_context_menu(menu.separator().entry(clear), Some((left, top).into()));
    }

    fn splitter(self) -> impl View {
        let handle = empty();
        let id = handle.id();
        let start = RwSignal::new(None);
        handle
            .style(move |st| {
                st.width(6)
                    .height_full()
                    .flex_shrink(0_f32)
                    .cursor(floem::style::CursorStyle::ColResize)
                    .hover(|st| {
                        st.background(color(self.screen.with(|s| s.theme.palette().border)))
                    })
                    .apply_if(!self.screen.with(|s| s.sidebar), |st| st.hide())
            })
            .on_event_stop(EventListener::PointerDown, move |event| {
                if let Some(point) = event.point() {
                    id.request_active();
                    start.set(Some(point.x as f32));
                }
            })
            .on_event_stop(EventListener::PointerMove, move |event| {
                if let Some(offset) = start.get_untracked()
                    && let Some(point) = event.point()
                    && let Some(layout) = id.get_layout()
                {
                    self.dispatch(Action::SidebarWidth(
                        txtreader_core::history::sidebar_width(
                            layout.location.x + point.x as f32 - offset - 1.,
                            self.window_width.get_untracked() - 12.,
                        ),
                    ));
                }
            })
            .on_event_stop(EventListener::PointerUp, move |_| start.set(None))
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
                let row = text(title)
                    .style(move |st| {
                        s.with(|a| {
                            skin::item(
                                st.width_full().padding(7).line_height(1.4),
                                a,
                                a.selected == Some(i),
                            )
                            .focus(|st| {
                                st.border(1).border_color(color(
                                    a.theme.reader_palette(a.paper, a.ink).accent,
                                ))
                            })
                        })
                    })
                    .keyboard_navigable()
                    .on_key_down(
                        Key::Named(NamedKey::Delete),
                        |m| m.is_empty(),
                        move |_| {
                            if s.with_untracked(|a| {
                                a.sidebar && a.selected == Some(i) && a.enabled(&Action::DeleteMark)
                            }) {
                                self.dispatch(Action::DeleteMark);
                            }
                        },
                    )
                    .on_event_stop(EventListener::SecondaryClick, move |_| {
                        if s.with_untracked(|a| a.tab == Tab::Marks) {
                            let revision = s.with_untracked(|a| a.items_revision);
                            let delete = MenuItem::new("删除书签").action(move || {
                                if s.with_untracked(|a| a.items_revision == revision) {
                                    self.dispatch(Action::DeleteMarkAt(i));
                                }
                            });
                            action::show_context_menu(Menu::new("").entry(delete), None);
                        }
                    })
                    .on_click_stop(move |_| {
                        self.dispatch(Action::Item(i));
                        if !s.with_untracked(|a| a.tab == Tab::Marks) {
                            self.page.request_focus();
                        }
                    });
                floem::views::tooltip(row, move || {
                    text(s.with_untracked(|a| a.item_hints.get(i).cloned().unwrap_or_default()))
                })
                .style(|st| st.width_full())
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
            self.commands(commands::TABS)
                .style(move |st| st.apply_if(!s.with(Screen::show_tabs), |st| st.hide())),
            label(move || s.with(|a| a.empty_hint)).style(move |st| {
                st.padding(7)
                    .width_full()
                    .apply_if(s.with(|a| a.empty_hint.is_empty()), |st| st.hide())
            }),
            list,
            self.controls(vec![
                ("上组", Action::ListPage(-1)),
                ("下组", Action::ListPage(1)),
            ])
            .style(move |st| st.apply_if(!s.with(Screen::paged), |st| st.hide())),
            button(label(move || s.with(Screen::clear_label)))
                .action(move || self.dispatch(Action::ClearRecent))
                .style(move |st| {
                    st.apply_if(!s.with(|s| s.enabled(&Action::ClearRecent)), |st| st.hide())
                }),
        ))
        .style(move |st| {
            st.width(txtreader_core::history::sidebar_width(
                s.with(|s| s.sidebar_width),
                self.window_width.get() - 12.,
            ))
            .flex_shrink(0_f32)
            .background(color(
                s.with(|a| a.theme.reader_palette(a.paper, a.ink).sidebar),
            ))
            .height_full()
            .gap(7)
            .apply_if(!s.with(|s| s.sidebar), |st| st.hide())
        })
    }
}

fn install_updates(model: Model, rows: Rows) {
    let appearance = floem::reactive::Trigger::new();
    model.core.with_untracked(|core| {
        core.on_theme_change(move || floem::ext_event::register_ext_trigger(appearance));
    });
    let scheduled = Rc::new(std::cell::Cell::new(false));
    floem::reactive::create_effect(move |_| {
        appearance.track();
        // The measured last row can require a second layout after rendering.
        rows.track();
        let (scrolling, active) = model.screen.with(|s| (s.scrolling, s.dynamic || s.busy));
        if scheduled.get() || !(scrolling || active || model.core.with_untracked(Desktop::busy)) {
            return;
        }
        scheduled.set(true);
        let scheduled = scheduled.clone();
        let interval = if scrolling { 24 } else { 100 };
        action::exec_after(Duration::from_millis(interval), move |_| {
            scheduled.set(false);
            if model.screen.try_with_untracked(|s| s.is_some()) {
                model.dispatch(Action::Tick);
            }
        });
    });
}

fn color(rgb: u32) -> Color {
    Color::rgb8((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)
}

type Rows = RwSignal<Vec<(Range<f32>, Range<usize>)>>;

struct Paragraph {
    layout: TextLayout,
    start: usize,
    top: f32,
}

fn highlight(
    paragraphs: &[Paragraph],
    text_height: f32,
    range: Range<usize>,
    color: floem::peniko::Color,
) -> impl View + use<> {
    let mut fills = Vec::new();
    for Paragraph { layout, start, top } in paragraphs {
        if *start >= range.end {
            break;
        }
        for run in layout.layout_runs() {
            let line = &layout.lines_range()[run.line_i];
            let line = start + line.start..start + line.end;
            if line.start >= range.end {
                break;
            }
            if line.end <= range.start {
                continue;
            }
            let cursor =
                |i: usize| Cursor::new(run.line_i, i.clamp(line.start, line.end) - line.start);
            if let Some((x, w)) = run.highlight(cursor(range.start), cursor(range.end))
                && w > 0.
            {
                let h = text_height.min(run.line_height);
                let y = top + run.line_top + (run.line_height - h) * 0.5;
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
    }
    stack_from_iter(fills).style(|st| st.absolute().size_full())
}

fn reading_text(
    s: &Screen,
    width: f32,
    height: f32,
    rows: Rows,
    selection: RwSignal<Range<usize>>,
) -> impl View + use<> {
    let tracked = TrackedText::for_screen(s);
    let family = FamilyOwned::parse_list(&s.font_family).collect::<Vec<_>>();
    let normal = Attrs::new()
        .family(&family)
        .font_size(s.font_size)
        .line_height(LineHeightValue::Px(s.line_height()))
        .color(color(s.ink));
    let active = s
        .highlights
        .iter()
        .find(|hit| Some(hit.start) == s.active_hit)
        .map(|hit| tracked.display(hit.clone()));
    let mut lines = Vec::new();
    let mut paragraphs = Vec::new();
    let mut top = s.heading_space();
    let mut start = 0;
    for content in tracked.text.split('\n') {
        let offset = tracked.source(start..start).start;
        let heading = s.headings.binary_search(&offset).is_ok();
        let normal = normal.weight(if heading {
            floem::text::Weight::NORMAL
        } else {
            floem::text::Weight::LIGHT
        });
        let ink = if heading { s.heading_ink } else { s.ink };
        let mut spans = AttrsList::new(normal.color(color(ink)));
        if let Some(range) = &active {
            let from = range.start.saturating_sub(start);
            let to = range.end.saturating_sub(start).min(content.len());
            if from < to {
                spans.add_span(from..to, normal.color(color(s.match_fg)));
            }
        }
        let mut layout = TextLayout::new();
        layout.set_text(content, spans);
        layout.set_size(width, f32::MAX);
        for run in layout.layout_runs() {
            let lo = run.glyphs.iter().map(|g| g.start).min().unwrap_or(0);
            let hi = run.glyphs.iter().map(|g| g.end).max().unwrap_or(0);
            let y = top + run.line_top;
            lines.push((
                y..y + run.line_height,
                tracked.source(start + lo..start + hi),
            ));
        }
        let advance = layout.size().height as f32 + s.paragraph_gap();
        paragraphs.push(Paragraph { layout, start, top });
        top += advance;
        start += content.len() + 1;
        if top > height + s.line_height() && height > 0. {
            break;
        }
    }
    if height > 0. {
        let end = lines
            .iter()
            .skip(1)
            .find(|(y, _)| y.end > height)
            .map_or(s.body.len(), |(_, line)| line.start);
        s.report_visible(end);
    }
    rows.set(lines);
    let fills = s
        .highlights
        .iter()
        .map(|hit| {
            let bg = if Some(hit.start) == s.active_hit {
                s.match_bg
            } else {
                s.match_tint
            };
            highlight(
                &paragraphs,
                s.text_height(),
                tracked.display(hit.clone()),
                color(bg),
            )
        })
        .collect::<Vec<_>>();
    let layout = Rc::new(paragraphs);
    let text = stack_from_iter((0..layout.len()).map(|index| {
        let paragraphs = layout.clone();
        let top = layout[index].top;
        rich_text(move || paragraphs[index].layout.clone())
            .style(move |st| st.absolute().inset_top(top).width_full())
    }))
    .style(|st| st.absolute().size_full());
    selection.set(0..0);
    let tracked = Rc::new(tracked);
    let anchor = RwSignal::new(None);
    let hit_test = {
        let layout = layout.clone();
        let tracked = tracked.clone();
        move |e: &Event| {
            let mut point = e.point()?;
            let index = layout
                .partition_point(|p| f64::from(p.top) <= point.y)
                .saturating_sub(1);
            let paragraph = layout.get(index)?;
            point.y -= f64::from(paragraph.top);
            let cursor = paragraph.layout.hit_point(point);
            let at = paragraph.start + cursor.index;
            Some(tracked.source(at..at).start)
        }
    };
    let down = hit_test.clone();
    let text_height = s.text_height();
    let select = layout.clone();
    let bg = color(s.theme.reader_palette(s.paper, s.ink).selected);
    stack((
        stack_from_iter(fills).style(|st| st.absolute().size_full()),
        dyn_container(
            move || selection.get(),
            move |range| highlight(&select, text_height, tracked.display(range), bg),
        )
        .style(|st| st.absolute().size_full()),
        text,
    ))
    .style(move |st| st.width_full().height(top))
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
}

fn reader(core: Desktop, _id: floem::window::WindowId) -> impl IntoView {
    let s = RwSignal::new(core.screen());
    let input = RwSignal::new(String::new());
    let search = text_input(input);
    let width = RwSignal::new(s.with_untracked(|a| a.width));
    let height = RwSignal::new(0.);
    let rows = Rows::new(Vec::new());
    let selection = RwSignal::new(0..0);
    let key = floem::reactive::create_memo(move |_| {
        s.with(|a| {
            (
                a.body_revision,
                a.match_bg,
                a.match_fg,
                a.match_tint,
                (a.ink, a.heading_ink),
                width.get(),
                height.get(),
            )
        })
    });
    let reading = dyn_container(
        move || key.get(),
        move |(_, _, _, _, _, w, h)| s.with_untracked(|a| reading_text(a, w, h, rows, selection)),
    )
    .style(move |st| s.with(|a| st.width_full().max_width(a.width).inset_top(-a.scroll_y)))
    .on_resize(move |r| width.set(r.width() as f32));
    let page = container(floem::views::clip(reading).style(|st| st.size_full().justify_center()))
        .keyboard_navigable();
    let model = Model {
        window_width: RwSignal::new(1024.),
        core: RwSignal::new(core),
        screen: s,
        input,
        selected_input: RwSignal::new(None),
        selection,
        rule: RwSignal::new(false),
        font: RwSignal::new(false),
        typing: RwSignal::new(false),
        searching: RwSignal::new(false),
        was_maximized: RwSignal::new(false),
        page: page.id(),
        list: RwSignal::new(None),
        edit: search.id(),
    };
    #[cfg(all(target_os = "linux", feature = "tray"))]
    if let Ok(id) = u32::try_from(u64::from(_id)) {
        floem::reactive::create_effect(
            move |reporter: Option<txtreader_core::tray::host::Reporter>| {
                let mut reporter = reporter.unwrap_or_default();
                s.with(|screen| {
                    model
                        .core
                        .with_untracked(|d| reporter.update(id, d, screen))
                });
                reporter
            },
        );
    }
    // Floem 0.2 exposes no programmatic TextInput selection. Preserve the
    // original value for Enter and replace it on the first edit after '/'.
    let selected = model.selected_input;
    floem::reactive::create_updater(
        move || {
            (
                input.with(|s| !s.is_empty()),
                selected.with(Option::is_some),
            )
        },
        move |(typed, pending)| {
            if typed && pending {
                selected.set(None);
            } else if !typed
                && !pending
                && model.typing.get_untracked()
                && model.searching.get_untracked()
                && !model.rule.get_untracked()
                && !model.font.get_untracked()
            {
                model.dispatch(Action::Search(String::new()));
            }
        },
    );
    let search = search
        .on_event_cont(EventListener::FocusGained, move |_| {
            model.typing.set(true);
            model.searching.set(true);
        })
        .on_event_cont(EventListener::FocusLost, move |_| {
            model.typing.set(false);
            model.restore_selection();
        })
        .on_event_cont(EventListener::PointerDown, move |_| {
            model.restore_selection()
        })
        .on_event_cont(EventListener::KeyUp, move |e| {
            let Event::KeyUp(event) = e else { return };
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
        .style(|st| st.width_full());
    let search = stack((
        field::InputField(search),
        // Floem 0.2 caches the placeholder's initial color, even on theme changes.
        label(move || {
            if input.with(|v| !v.is_empty()) {
                input.get()
            } else if model.font.get() {
                "系统字体名称，留空恢复默认".into()
            } else if model.rule.get() {
                "章节正则，留空保持不变".into()
            } else {
                "搜索...".into()
            }
        })
        .pointer_events(|| false)
        .style(move |st| {
            let p = s.with(|a| a.theme.reader_palette(a.paper, a.ink));
            let placeholder = input.with(String::is_empty);
            st.absolute()
                .inset_left(6)
                .inset_top(if placeholder { 5 } else { 6 })
                .inset_right(6)
                .text_ellipsis()
                .color(color(if placeholder { p.muted } else { p.text }))
                .apply_if(
                    (!placeholder && model.typing.get()) || selected.with(Option::is_some),
                    |st| st.hide(),
                )
        }),
        label(move || selected.get().unwrap_or_default())
            .style(move |st| {
                let p = s.with(|a| a.theme.reader_palette(a.paper, a.ink));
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
    ));
    let toolbar = model.toolbar(search);
    let page = page
        .style(move |st| {
            st.flex_grow(1_f32)
                .min_width(0)
                .flex_basis(0)
                .height_full()
                .justify_center()
                .padding_vert(0)
                .padding_horiz(s.with(|a| (a.font_size * 0.8).min(40.)))
                .background(color(s.with(|a| a.paper)))
        })
        .on_resize(move |rect| {
            if rect.width() > 100. && rect.height() > 100. {
                height.set(rect.height() as f32);
                model.dispatch(Action::Resize {
                    width: rect.width() as f32
                        - s.with_untracked(|a| (a.font_size * 0.8).min(40.) * 2.),
                    height: rect.height() as f32,
                })
            }
        })
        .on_event_stop(EventListener::PointerWheel, move |e| {
            if let Event::PointerWheel(e) = e
                && let Some(action) = Action::wheel_step(e.delta.y)
            {
                model.dispatch(action)
            }
        })
        .on_event_stop(EventListener::SecondaryClick, move |e| {
            let mut menu = Menu::new("");
            if let Some(point) = e.point()
                && let Some(line) = rows.with_untracked(|rows| {
                    let y = point.y as f32 + s.with_untracked(|a| a.scroll_y);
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
        label(move || {
            s.with(|a| {
                if a.chapter_label.is_empty() {
                    "就绪".to_owned()
                } else {
                    a.chapter_label.clone()
                }
            })
        })
        .style(|st| st.flex_grow(1_f32).min_width(0).text_ellipsis()),
        label(move || s.with(|a| a.search_label.clone())),
        label(move || {
            s.with(|a| {
                if a.loaded {
                    a.progress_label.clone()
                } else {
                    "进度: --%".to_owned()
                }
            })
        }),
    ))
    .style(move |st| {
        st.width_full()
            .height(26)
            .padding_horiz(8)
            .font_size(13)
            .gap(12)
            .items_center()
            .apply_if(!model.chrome(), |st| st.hide())
    });
    install_updates(model, rows);
    model.page.request_focus();
    use floem::window::ResizeDirection::*;
    v_stack((
        model.caption(),
        toolbar,
        h_stack((model.sidebar(), model.splitter(), page)).style(|st| {
            st.width_full()
                .gap(1)
                .flex_grow(1_f32)
                .flex_basis(0)
                .min_height(0)
        }),
        bottom,
        model.edge(North),
        model.edge(South),
        model.edge(East),
        model.edge(West),
        model.edge(NorthEast),
        model.edge(NorthWest),
        model.edge(SouthEast),
        model.edge(SouthWest),
    ))
    .style(move |st| {
        s.with(|a| skin::window(st, a, !a.fullscreen))
            .size_full()
            .font_size(15.)
    })
    .on_resize(move |r| {
        use txtreader_core::toolbar::{MIN_HEIGHT, MIN_WIDTH};
        model.window_width.set(r.width() as f32);
        let w = r.width().max(f64::from(MIN_WIDTH));
        let h = r.height().max(f64::from(MIN_HEIGHT));
        if r.width() > 0. && r.height() > 0. && (w > r.width() || h > r.height()) {
            _id.set_content_size((w, h).into());
        }
    })
    .window_title(move || s.with(|a| a.title.clone()))
    .on_event(EventListener::DroppedFile, move |event| {
        if let Event::DroppedFile(file) = event {
            model.dispatch(Action::DropFile(file.path.clone()));
            return EventPropagation::Stop;
        }
        EventPropagation::Continue
    })
    .on_event(EventListener::KeyDown, move |e| model.key(e))
    .on_key_up(
        Key::Named(NamedKey::Escape),
        |_| true,
        move |_| {
            if model.searching.get_untracked() {
                model.hide_search();
            }
        },
    )
}
