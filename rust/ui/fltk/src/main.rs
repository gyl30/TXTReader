#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

mod caption;
mod page;
mod toolbar;
use txtreader_core::toolbar::{DEFAULT_WIDTH, HEIGHT, MIN_HEIGHT, MIN_WIDTH};

use fltk::{
    app,
    button::Button,
    dialog, draw,
    enums::{Color, Event, Font, FrameType, Key},
    frame::Frame,
    group::{Flex, Group},
    group::{Scroll, ScrollType},
    input::Input,
    menu::MenuItem,
    prelude::*,
    window::Window,
};
use std::ops::Range;
use std::time::{Duration, Instant};
use txtreader_core::{Action, Desktop, Screen, Tab, commands, theme::Theme};

#[derive(Clone)]
enum EventMsg {
    #[cfg(all(feature = "tray", target_os = "linux"))]
    Tray(txtreader_core::tray::Event),
    Send(Action),
    Key(Key, String, bool, bool),
    KeyUp(Key),
    Choose,
    Recent,
    Context(Range<usize>, i32, i32),
    Rule,
    Find,
    HideSearch,
    Focus,
    Resize,
}

type Tx = app::Sender<EventMsg>;

fn visible(w: &mut impl WidgetExt, enabled: bool) {
    if w.visible() != enabled {
        if enabled { w.show() } else { w.hide() }
    }
}

fn enabled(w: &mut impl WidgetExt, state: bool) {
    if w.active() != state {
        if state { w.activate() } else { w.deactivate() }
    }
}

fn list_title(value: &str, width: i32) -> String {
    let mut text = value.replace(['\u{1f}', '\0'], " ");
    if draw::width(&text) > f64::from(width) {
        let mut available = f64::from(width) - draw::width("…");
        for (index, c) in text.char_indices() {
            available -= draw::width(c.encode_utf8(&mut [0; 4]));
            if available < 0. {
                text.truncate(index);
                text.push('…');
                break;
            }
        }
    }
    text
}

fn file_receiver(tx: Tx) -> impl FnMut(Event) -> bool {
    let mut awaiting_drop = false;
    move |e| match e {
        Event::DndEnter | Event::DndLeave | Event::DndRelease => {
            awaiting_drop = e == Event::DndRelease;
            true
        }
        Event::DndDrag => true,
        Event::Paste if std::mem::take(&mut awaiting_drop) => {
            let text = app::event_text();
            let path = commands::dropped_uri(&text);
            #[cfg(any(target_os = "windows", target_os = "macos"))]
            let path = path.or_else(|| commands::dropped_native_path(&text));
            if let Some(path) = path {
                tx.send(EventMsg::Send(Action::DropFile(path)));
            }
            true
        }
        _ => false,
    }
}

fn key_event(input: &Input, tx: Tx) -> bool {
    let key = app::event_key();
    let ctrl = app::is_event_command();
    let shift = app::is_event_shift();
    let c = key.to_char().filter(|_| key.bits() < 128);
    let msg = if ctrl && c == Some('o') {
        EventMsg::Choose
    } else if ctrl && c == Some('r') {
        EventMsg::Rule
    } else if input.has_focus()
        && !matches!(key, Key::F5 | Key::F11)
        && !matches!((ctrl, c), (true, Some('p' | 't')))
    {
        match key {
            Key::Enter | Key::KPEnter => EventMsg::Find,
            Key::Escape => EventMsg::HideSearch,
            _ => return false,
        }
    } else if c == Some('/') {
        EventMsg::Focus
    } else {
        let name = match key {
            Key::Up => "up".into(),
            Key::Down => "down".into(),
            Key::F5 => "f5".into(),
            Key::F11 => "f11".into(),
            Key::Escape => "escape".into(),
            Key::PageUp => "pageup".into(),
            Key::PageDown => "pagedown".into(),
            Key::Home => "home".into(),
            Key::End => "end".into(),
            Key::Delete => "delete".into(),
            _ => match c {
                Some(c) if !ctrl || "ptubdfz".contains(c) => c.to_string(),
                _ => return false,
            },
        };
        EventMsg::Key(key, name, ctrl, shift)
    };
    tx.send(msg);
    true
}

struct Ui {
    win: Window,
    header: Frame,
    theme: std::rc::Rc<std::cell::Cell<Theme>>,
    toolbar: toolbar::Toolbar,
    finding: bool,
    tabs: Flex,
    previous: Button,
    next: Button,
    clear: Button,
    delete: Button,
    footer: Flex,
    center: Flex,
    divider: Frame,
    side: Flex,
    list: Scroll,
    tx: Tx,
    empty_hint: Frame,
    viewport: Group,
    body: page::Body,
    status: Frame,
    position: Frame,
    bottom: Flex,
    root: Flex,
}

impl Ui {
    fn new(tx: Tx) -> Self {
        use EventMsg::*;
        let mut win = Window::new(
            80,
            40,
            DEFAULT_WIDTH as i32,
            768,
            txtreader_core::APPLICATION_TITLE,
        );
        win.set_border(false);
        let mut root = Flex::default_fill().column();
        root.set_margin(2);
        root.set_pad(2);
        let header = Frame::default();
        let toolbar = toolbar::Toolbar::new(tx);
        root.fixed(&toolbar.row, HEIGHT as i32);
        let search = toolbar.search.clone();
        let mut center = Flex::default().row();
        center.set_pad(0);
        let mut side = Flex::default().column();
        let tabs = Flex::default().row();
        for cmd in commands::TABS {
            Button::default()
                .with_label(cmd.label)
                .emit(tx, Send(cmd.action));
        }
        tabs.end();
        side.fixed(&tabs, 32);
        let mut empty_hint = Frame::default();
        empty_hint.set_align(
            fltk::enums::Align::Inside | fltk::enums::Align::Top | fltk::enums::Align::Wrap,
        );
        let mut list = Scroll::default();
        list.set_type(ScrollType::Vertical);
        list.set_frame(FrameType::FlatBox);
        list.end();
        let footer = Flex::default().row();
        let side_action = |label, action| {
            let mut button = Button::default().with_label(label);
            button.emit(tx, Send(action));
            button
        };
        let previous = side_action("上组", Action::ListPage(-1));
        let next = side_action("下组", Action::ListPage(1));
        let delete = side_action("删除书签", Action::DeleteMark);
        let clear = side_action("清空最近", Action::ClearRecent);
        footer.end();
        side.fixed(&footer, 30);
        side.end();
        let mut divider = Frame::default();
        divider.set_frame(FrameType::FlatBox);
        divider.handle(move |f, e| match e {
            Event::Push => true,
            Event::Drag => {
                tx.send(Send(Action::SidebarWidth(
                    txtreader_core::history::sidebar_width(
                        (app::event_x() - f.parent().unwrap().x()) as f32,
                        (f.parent().unwrap().w() - f.w()) as f32,
                    ),
                )));
                true
            }
            _ => false,
        });
        center.fixed(&divider, 4);

        let mut viewport = Group::default();
        viewport.set_frame(FrameType::FlatBox);
        viewport.set_clip_children(true);
        let mut accept = file_receiver(tx);
        viewport.handle(move |_, event| accept(event));
        let body = page::Body::new(search.clone(), tx);
        viewport.end();
        center.end();
        let mut bottom = Flex::default().row();
        let mut status = Frame::default();
        status.set_align(
            fltk::enums::Align::Left | fltk::enums::Align::Inside | fltk::enums::Align::Clip,
        );
        let position = Frame::default();
        bottom.fixed(&position, 215);
        bottom.end();
        root.fixed(&bottom, 30);
        root.end();
        win.end();
        win.resizable(&root);
        win.size_range(MIN_WIDTH as i32, MIN_HEIGHT as i32, 0, 0);
        let input = search.clone();
        let theme = std::rc::Rc::new(std::cell::Cell::new(Theme::Light));
        let current = theme.clone();
        let bar = header.clone();
        let mut gesture = caption::Gesture::default();
        win.handle(move |win, e| {
            if gesture.event(win, &bar, current.get(), e) {
                return true;
            }
            if e == Event::KeyUp {
                tx.send(KeyUp(app::event_key()));
            }
            e == Event::KeyDown && key_event(&input, tx)
        });
        win.resize_callback(move |_, _, _, _, _| tx.send(Resize));
        win.show();
        Self {
            win,
            header,
            theme,
            toolbar,
            finding: false,
            tabs,
            previous,
            next,
            delete,
            clear,
            footer,
            center,
            divider,
            side,
            list,
            tx,
            empty_hint,
            viewport,
            body,
            status,
            position,
            bottom,
            root,
        }
    }

    fn apply_theme(&mut self, s: &Screen) {
        let theme = s.theme;
        let p = theme.reader_palette(s.paper, s.ink);
        app::set_scheme(match theme {
            Theme::Light | Theme::Dark => app::Scheme::Gtk,
            Theme::Xp => app::Scheme::Gleam,
            Theme::MacOs => app::Scheme::Oxy,
        });
        let set = |f: fn(u8, u8, u8), rgb: u32| f((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8);
        set(app::set_background_color, p.window);
        set(app::set_background2_color, p.base);
        set(app::set_foreground_color, p.text);
        set(app::set_selection_color, p.accent);
        set(app::set_inactive_color, p.muted);
        if let Ok(icon) =
            fltk::image::RgbImage::new(theme.app_icon(), 32, 32, fltk::enums::ColorDepth::Rgba8)
        {
            self.win.set_icon(Some(icon));
        }
        self.win.set_color(Color::from_hex(p.window));
        self.side.set_frame(FrameType::FlatBox);
        self.side.set_color(Color::from_hex(p.sidebar));
        self.list.set_color(Color::from_hex(p.sidebar));
        self.empty_hint.set_label_color(Color::from_hex(p.text));
        self.list.set_selection_color(Color::from_hex(p.accent));
        self.toolbar.search.set_color(Color::from_hex(p.base));
        self.toolbar.search.set_text_color(Color::from_hex(p.text));
        self.toolbar
            .search
            .set_cursor_color(Color::from_hex(p.text));
        self.status.set_label_color(Color::from_hex(p.muted));
        self.position.set_label_color(Color::from_hex(p.muted));
        self.divider.set_color(Color::from_hex(p.border));
        self.root.recalc();
        self.win.redraw();
    }

    fn update_list(&mut self, state: &Screen, previous: Option<&Screen>, resized: bool) {
        let changed = resized
            || previous
                .is_none_or(|p| p.items_revision != state.items_revision || p.tab != state.tab);
        let marks = state.tab == Tab::Marks;
        let height = if marks { 46 } else { 28 };
        if changed {
            self.empty_hint.set_label(state.empty_hint);
            visible(&mut self.empty_hint, !state.empty_hint.is_empty());
            visible(&mut self.list, state.empty_hint.is_empty());
            self.side.recalc();
            self.list.clear();
            self.list.scroll_to(0, 0);
            self.list.begin();
            draw::set_font(Font::Helvetica, 14);
            let width = self.side.w() - app::scrollbar_size();
            let tx = self.tx;
            for (index, item) in state.items.iter().enumerate() {
                let mut row = Button::new(
                    self.list.x(),
                    self.list.y() + index as i32 * height,
                    width,
                    height,
                    None,
                );
                let label = item
                    .lines()
                    .map(|v| list_title(v, width - 14))
                    .collect::<Vec<_>>()
                    .join("\n");
                row.set_align(
                    fltk::enums::Align::Left
                        | fltk::enums::Align::Inside
                        | fltk::enums::Align::Clip,
                );
                row.set_label(&label.replace('@', "@@"));
                row.set_tooltip(&state.item_hints[index]);
                row.set_frame(FrameType::FlatBox);
                row.handle(move |_, event| {
                    if event != Event::Push || app::event_button() != 3 {
                        return false;
                    }
                    if marks
                        && MenuItem::new(&["删除书签"])
                            .popup(app::event_x(), app::event_y())
                            .is_some()
                    {
                        tx.send(EventMsg::Send(Action::DeleteMarkAt(index)));
                    }
                    true
                });
                row.emit(tx, EventMsg::Send(Action::Item(index)));
            }
            self.list.end();
        }
        if changed
            || previous.is_none_or(|p| {
                p.selected != state.selected || p.theme != state.theme || p.paper != state.paper
            })
        {
            let p = state.theme.reader_palette(state.paper, state.ink);
            for i in 0..self.list.children() {
                let mut row = self.list.child(i).unwrap();
                let selected = state.selected == Some(i as usize);
                row.set_color(Color::from_hex(if selected { p.accent } else { p.sidebar }));
                row.set_label_color(Color::from_hex(if selected {
                    p.accent_text
                } else {
                    p.text
                }));
            }
            if let Some(index) = state.selected {
                let top = index as i32 * height;
                let y = self
                    .list
                    .yposition()
                    .clamp((top + height - self.list.h()).min(top), top);
                self.list.scroll_to(0, y);
            }
            self.list.redraw();
        }
    }

    fn update(&mut self, state: &Screen, previous: Option<&Screen>) {
        if previous.is_some_and(|old| old.book_revision != state.book_revision) {
            self.finding = false;
            self.toolbar.set_query(&state.query);
            app::set_focus(&self.body.frame);
        }
        if self.win.fullscreen_active() != state.fullscreen {
            self.win.fullscreen(state.fullscreen);
        }
        if previous.is_some_and(|p| p.fullscreen != state.fullscreen) {
            self.finding = false;
            app::set_focus(&self.body.frame);
        }
        if previous.is_none_or(|p| {
            p.theme != state.theme
                || p.title != state.title
                || p.paper != state.paper
                || p.ink != state.ink
        }) {
            self.theme.set(state.theme);
            caption::paint(&mut self.header, state);
            self.root
                .fixed(&self.header, state.theme.caption(0.).height as i32);
        }
        visible(&mut self.header, !state.fullscreen);
        let show_tools = !state.fullscreen || self.finding;
        let layout_changed = self.toolbar.row.visible() != show_tools
            || previous.is_none_or(|p| {
                p.loaded != state.loaded
                    || p.status.is_empty() != state.status.is_empty()
                    || p.sidebar != state.sidebar
                    || p.fullscreen != state.fullscreen
                    || p.scrolling != state.scrolling
                    || p.show_tabs() != state.show_tabs()
                    || p.tab != state.tab
                    || p.paged() != state.paged()
                    || p.clear_count != state.clear_count
            });
        visible(&mut self.toolbar.row, show_tools);
        visible(&mut self.side, state.sidebar);
        visible(&mut self.divider, state.sidebar);
        let sidebar_width =
            txtreader_core::history::sidebar_width(state.sidebar_width, (self.win.w() - 8) as f32)
                as i32;
        let resized = state.sidebar && self.side.w() != sidebar_width;
        if resized {
            self.center.fixed(&self.side, sidebar_width);
        }
        visible(&mut self.bottom, !state.fullscreen);
        visible(&mut self.tabs, state.show_tabs());
        visible(&mut self.previous, state.paged());
        visible(&mut self.next, state.paged());
        enabled(&mut self.previous, state.can_prev_group);
        enabled(&mut self.next, state.can_next_group);
        visible(&mut self.delete, state.tab == Tab::Marks);
        enabled(&mut self.delete, state.enabled(&Action::DeleteMark));
        let clearable = state.enabled(&Action::ClearRecent);
        visible(&mut self.clear, clearable);
        visible(
            &mut self.footer,
            state.paged() || state.tab == Tab::Marks || clearable,
        );
        if previous.is_none_or(|p| {
            p.clear_pending != state.clear_pending || p.clear_count != state.clear_count
        }) {
            self.clear.set_label(&state.clear_label());
        }
        if layout_changed || resized {
            self.root.recalc();
        }
        if previous.is_none_or(|p| p.theme != state.theme || p.ink != state.ink) {
            self.apply_theme(state);
        } else if state.theme == Theme::Light && previous.is_some_and(|p| p.paper != state.paper) {
            let color = Color::from_hex(state.paper);
            self.win.set_color(color);
            self.side.set_color(color);
            self.list.set_color(color);
            self.win.redraw();
        }
        self.toolbar.update(state, previous);
        if previous.is_none_or(|p| p.title != state.title || p.fullscreen != state.fullscreen) {
            self.win.set_label(&state.title);
        }
        if previous.is_none_or(|p| p.status != state.status) {
            self.status
                .set_label(&state.chapter_label.replace('@', "@@"));
            self.position
                .set_label(&format!("{}  {}", state.search_label, state.progress_label));
            self.status.set_tooltip(&state.status);
        }
        self.update_list(state, previous, resized);
        if previous.is_none_or(|p| p.query != state.query || p.has_matches != state.has_matches)
            && !self.toolbar.search.has_focus()
        {
            self.toolbar.set_query(&state.query);
        }
        let view = &mut self.viewport;
        let margin = ((view.w() - state.width as i32) / 2).max((view.w() / 14).clamp(16, 44));
        let bounds = (
            view.x() + margin,
            view.y(),
            (view.w() - margin * 2).max(32),
            view.h(),
        );
        if previous.is_none_or(|p| p.paper != state.paper) {
            view.set_color(Color::from_hex(state.paper));
            view.redraw();
        }
        self.body.update(state, bounds);
    }
}

fn main() {
    let _app = app::App::default()
        .with_scheme(app::Scheme::Gtk)
        .load_system_fonts();
    app::set_font_size(14);
    let (tx, rx) = app::channel();
    let mut model = Desktop::new();
    model.on_theme_change(move || tx.send(EventMsg::Send(Action::Tick)));
    let mut ui = Ui::new(tx);
    let mut state = model.screen();
    ui.update(&state, None);
    let mut last = Instant::now();
    let mut size = (0, 0);
    #[cfg(all(feature = "tray", target_os = "linux"))]
    let tray = {
        use txtreader_core::tray::{Event, Indicator};
        let tray = Indicator::connect(state.theme, move |event| tx.send(EventMsg::Tray(event)));
        if tray.is_some() {
            ui.win
                .set_callback(move |_| tx.send(EventMsg::Tray(Event::Toggle)));
        }
        tray
    };
    #[cfg(all(feature = "tray", target_os = "linux"))]
    let mut resume_search = false;
    let mut held_toggle = None;
    loop {
        if !ui.win.shown() {
            #[cfg(all(feature = "tray", target_os = "linux"))]
            if tray.is_some() {
                // FLTK's regular wait returns immediately with no visible windows.
                let _ = app::wait_for(0.10);
            } else {
                break;
            }
            #[cfg(not(all(feature = "tray", target_os = "linux")))]
            break;
        } else if state.scrolling || state.dynamic || model.busy() {
            let _ = app::wait_for(if state.scrolling { 0.012 } else { 0.05 });
        } else {
            app::wait();
        }
        let mut dirty = false;
        let mut focus_marks = false;
        while let Some(event) = rx.recv() {
            focus_marks |= matches!(&event, EventMsg::Key(_, key, false, _) if key == "'")
                || matches!(event, EventMsg::Send(Action::Tab(Tab::Marks)));
            match event {
                #[cfg(all(feature = "tray", target_os = "linux"))]
                EventMsg::Tray(event) => {
                    use txtreader_core::tray::Event;
                    match event {
                        Event::Quit => {
                            model.flush();
                            return;
                        }
                        Event::Toggle if ui.win.shown() => {
                            if !tray.as_ref().is_some_and(|t| t.available()) {
                                model.flush();
                                return;
                            }
                            model.flush();
                            resume_search = ui.toolbar.search.has_focus();
                            ui.win.hide();
                        }
                        _ if !ui.win.shown() => {
                            ui.win.show();
                            if resume_search {
                                app::set_focus(&ui.toolbar.search);
                            } else {
                                app::set_focus(&ui.body.frame);
                            }
                        }
                        _ => {}
                    }
                }
                EventMsg::Send(action) => model.dispatch(action),
                EventMsg::Key(_, key, _, _)
                    if key == "escape" && ui.finding && !state.clear_pending =>
                {
                    tx.send(EventMsg::HideSearch)
                }
                EventMsg::Key(_, key, false, false)
                    if key == "delete"
                        && state.sidebar
                        && state.enabled(&Action::DeleteMark)
                        && app::focus().is_some_and(|focus| {
                            state
                                .selected
                                .is_some_and(|i| ui.list.find(&focus) == i as i32)
                        }) =>
                {
                    model.dispatch(Action::DeleteMark);
                }
                EventMsg::KeyUp(code) => {
                    if held_toggle == Some(code) {
                        held_toggle = None;
                    }
                    continue;
                }
                EventMsg::Key(code, key, ctrl, shift) => {
                    if commands::toggle_shortcut(&key, ctrl)
                        && held_toggle.replace(code) == Some(code)
                    {
                        continue;
                    }
                    model.key(&key, ctrl, shift);
                }
                EventMsg::Context(line, x, y) => {
                    let marked =
                        txtreader_core::history::bookmark_slot(&state.bookmarks, line.clone())
                            .is_ok();
                    let title = commands::mark_label(marked);
                    let menu = if state.loaded && line.start < state.body.len() {
                        MenuItem::new(&[title, "书签列表"])
                    } else {
                        MenuItem::new(&["书签列表"])
                    };
                    if let Some(item) = menu.popup(x, y) {
                        if item.label().as_deref() == Some(title) {
                            model.dispatch(Action::ToggleMarkAt {
                                line,
                                revision: state.body_revision,
                            });
                        } else {
                            focus_marks = true;
                            model.dispatch(Action::Tab(Tab::Marks));
                        }
                    }
                }
                EventMsg::Recent => {
                    if let Some(i) = ui.toolbar.recent(&state) {
                        if i < state.recent_files.len() {
                            model.dispatch(Action::OpenRecent(i));
                        } else if !state.recent_files.is_empty()
                            && dialog::choice2_default(
                                &commands::clear_confirmation(state.clear_count),
                                "取消",
                                "清空",
                                "",
                            ) == Some(1)
                        {
                            model.clear_recent_confirmed();
                        }
                    }
                }
                EventMsg::Choose => {
                    let mut chooser =
                        dialog::NativeFileChooser::new(dialog::NativeFileChooserType::BrowseFile);
                    chooser.set_filter("文本文件\t*.txt");
                    if let Ok(dialog::FileDialogAction::Success) = chooser.try_show() {
                        model.dispatch(Action::Open(chooser.filename()));
                    }
                }
                EventMsg::Find => {
                    let query = ui.toolbar.search.value();
                    ui.finding = commands::keep_search_open(state.fullscreen, &query);
                    model.dispatch(Action::Search(query));
                    app::set_focus(&ui.body.frame);
                }
                EventMsg::Focus => {
                    ui.finding = true;
                    ui.toolbar.row.show();
                    ui.root.recalc();
                    ui.toolbar.set_query(&state.query);
                    app::set_focus(&ui.toolbar.search);
                    let _ = ui.toolbar.search.set_position(state.query.len() as i32);
                    let _ = ui.toolbar.search.set_mark(0);
                }
                EventMsg::HideSearch => {
                    ui.finding = false;
                    app::set_focus(&ui.body.frame);
                }
                EventMsg::Rule => {
                    if let Some(rule) =
                        dialog::input_default("按行匹配章节标题，留空不修改", &state.rule)
                    {
                        model.dispatch(Action::Rule(rule));
                    }
                }
                EventMsg::Resize => {}
            }
            dirty = true;
        }
        if model.needs_reflow()
            || (state.scrolling || state.dynamic || state.busy)
                && last.elapsed() >= Duration::from_millis(if state.scrolling { 24 } else { 100 })
        {
            model.dispatch(Action::Tick);
            last = Instant::now();
            dirty = true;
        }
        if size != (ui.viewport.w(), ui.viewport.h()) {
            size = (ui.viewport.w(), ui.viewport.h());
            model.dispatch(Action::Resize {
                width: (size.0 - 2 * (size.0 / 14).clamp(16, 44)).max(32) as f32,
                height: size.1 as f32,
            });
            dirty = true;
        }
        if dirty {
            let next = model.screen();
            #[cfg(all(feature = "tray", target_os = "linux"))]
            if next.theme != state.theme
                && let Some(tray) = &tray
            {
                tray.set_theme(next.theme);
            }
            ui.update(&next, Some(&state));
            if focus_marks && next.sidebar && next.tab == Tab::Marks {
                if let Some(selected) = next.selected.and_then(|i| ui.list.child(i as i32)) {
                    app::set_focus(&selected);
                }
            } else if app::focus().is_some_and(|focus| focus.inside(&ui.list))
                && (!next.sidebar || next.fullscreen != state.fullscreen)
            {
                app::set_focus(&ui.body.frame);
            }
            if size != (ui.viewport.w(), ui.viewport.h()) {
                tx.send(EventMsg::Resize);
            }
            state = next;
        }
    }
    model.flush();
}
