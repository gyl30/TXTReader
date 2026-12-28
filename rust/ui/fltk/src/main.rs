#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

mod page;

use fltk::{
    app,
    browser::HoldBrowser,
    button::Button,
    dialog, draw,
    enums::{Color, Event, Font, FrameType, Key},
    frame::Frame,
    group::{Flex, Group},
    input::Input,
    menu::{Choice, MenuItem},
    prelude::*,
    valuator::HorSlider,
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
    Context(Range<usize>, i32, i32),
    Rule,
    Find,
    HideSearch,
    CloseSearch,
    Format,
    Focus,
    Resize,
}

type Tx = app::Sender<EventMsg>;

fn button(row: &mut Flex, title: &'static str, width: i32, tx: Tx, event: EventMsg) -> Button {
    let mut button = Button::default().with_label(title);
    button.emit(tx, event);
    row.fixed(&button, width);
    button
}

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

// FLTK 的浏览器默认给长标题加横向滚动条。按当前字体截到整字，
// 选中条目的悬停提示仍使用完整文本。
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
    } else if input.has_focus() && !matches!(key, Key::F5 | Key::F11) && !(ctrl && c == Some('p')) {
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
                Some(c) if !ctrl || "pubdf".contains(c) => c.to_string(),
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
    top: Flex,
    tools: Flex,
    formatting: bool,
    find_bar: Flex,
    finding: bool,
    navigation: [Button; 3],
    matches: [Button; 2],
    mark: Button,
    auto: Button,
    speed: Flex,
    previous: Button,
    next: Button,
    clear: Button,
    delete: Button,
    footer: Flex,
    theme: Button,
    background: Button,
    center: Flex,
    divider: Frame,
    side: Flex,
    list: HoldBrowser,
    empty_hint: Frame,
    viewport: Group,
    body: page::Body,
    family: Choice,
    search: Input,
    status: Frame,
    position: Frame,
    welcome: Flex,
    bottom: Flex,
    progress: HorSlider,
    root: Flex,
}

impl Ui {
    fn new(tx: Tx) -> Self {
        use EventMsg::*;
        let mut win = Window::new(80, 40, 1100, 760, "TXTReader · FLTK");
        let mut root = Flex::default_fill().column();
        root.set_margin(2);
        root.set_pad(2);
        let mut top = Flex::default().row();
        top.set_pad(5);
        button(&mut top, "打开", 50, tx, Choose);
        button(&mut top, "最近", 50, tx, Send(Action::Tab(Tab::Recent)));
        let [toggle_sidebar, prev_chapter, next_chapter, mark] = commands::READING.map(|cmd| {
            let width = if matches!(cmd.action, Action::ToggleMark) {
                82
            } else {
                50
            };
            let mut b = button(&mut top, cmd.label, width, tx, Send(cmd.action));
            if !cmd.shortcut.is_empty() {
                b.set_tooltip(cmd.shortcut);
            }
            b
        });
        Frame::default();
        button(&mut top, "搜索", 50, tx, Focus).set_tooltip("全文查找（/）");
        button(&mut top, "排版", 50, tx, Format);
        let auto = button(&mut top, "滚动", 55, tx, Send(Action::Auto));
        button(&mut top, "全屏", 50, tx, Send(Action::Fullscreen));
        top.end();
        root.fixed(&top, 36);

        let mut find_bar = Flex::default().row();
        find_bar.set_pad(5);
        let mut search = Input::default();
        search.set_text_size(16);
        search.set_trigger(fltk::enums::CallbackTrigger::Changed);
        search.set_callback(move |input| {
            if input.value().is_empty() {
                tx.send(Send(Action::Search(String::new())));
            }
        });
        button(&mut find_bar, "查找", 52, tx, Find);
        let matches = commands::MATCHES.map(|cmd| {
            let mut b = button(&mut find_bar, cmd.label, 64, tx, Send(cmd.action));
            b.set_tooltip(cmd.shortcut);
            b
        });
        button(&mut find_bar, "关闭查找", 82, tx, CloseSearch);
        find_bar.end();
        root.fixed(&find_bar, 32);

        let tools = Flex::default().column();
        let layout = Flex::default().row();
        for cmd in commands::APPEARANCE {
            if matches!(
                cmd.action,
                Action::Font(_) | Action::Spacing(_) | Action::LetterSpacing(_) | Action::Width(_)
            ) {
                Button::default()
                    .with_label(cmd.label)
                    .emit(tx, Send(cmd.action));
            }
        }
        layout.end();
        let mut appearance = Flex::default().row();
        let mut family = Choice::default();
        family.add_choice("默认字体");
        for name in app::fonts() {
            family.add_choice(&name.replace(['/', '|', '&'], " "));
        }
        family.set_callback(move |list| {
            let name = usize::try_from(list.value() - 1)
                .ok()
                .and_then(app::font_name)
                .unwrap_or_default();
            tx.send(Send(Action::FontFamily(name)));
        });
        family.set_tooltip("正文字体");
        let mut theme = Button::default();
        theme.emit(tx, Send(Action::Theme));
        appearance.fixed(&theme, 154);
        let mut background = Button::default().with_label("阅读背景");
        background.emit(tx, Send(Action::Background));
        Button::default()
            .with_label("动态背景")
            .emit(tx, Send(Action::Dynamic));
        Button::default().with_label("章节规则").emit(tx, Rule);
        appearance.end();
        tools.end();
        root.fixed(&tools, 64);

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
        let mut list = HoldBrowser::default();
        list.set_format_char('\u{1f}');
        list.set_text_size(14);
        list.set_frame(FrameType::FlatBox);
        list.set_callback(move |list| {
            if list.value() > 0 {
                tx.send(Send(Action::Item((list.value() - 1) as usize)));
            }
        });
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
                    (app::event_x() - f.parent().unwrap().x()) as f32,
                )));
                true
            }
            _ => false,
        });
        center.fixed(&divider, 4);

        let welcome_frame = || {
            let mut frame = Frame::default();
            let mut accept = file_receiver(tx);
            frame.handle(move |_, event| accept(event));
            frame
        };
        let mut welcome = Flex::default().column();
        welcome_frame();
        let mut title = welcome_frame().with_label("开始阅读");
        title.set_label_size(32);
        title.set_label_font(Font::HelveticaBold);
        welcome.fixed(&title, 54);
        let hint = welcome_frame().with_label("选择一本 txt 小说开始阅读。");
        welcome.fixed(&hint, 32);
        let mut open = Flex::default().row();
        welcome_frame();
        let mut choose = button(&mut open, "打开文件", 112, tx, Choose);
        let mut accept = file_receiver(tx);
        choose.handle(move |_, event| accept(event));
        welcome_frame();
        open.end();
        welcome.fixed(&open, 36);
        welcome_frame();
        welcome.end();
        let mut viewport = Group::default();
        viewport.set_frame(FrameType::FlatBox);
        viewport.set_clip_children(true);
        let body = page::Body::new(search.clone(), tx);
        viewport.end();
        center.end();
        let mut bottom = Flex::default().row();
        let mut status = Frame::default();
        let mut progress = HorSlider::default();
        progress.set_bounds(0., 1.);
        progress.set_slider_size(0.03);
        progress.set_callback(move |s| tx.send(Send(Action::Jump(s.value() as f32))));
        bottom.fixed(&progress, 125);
        status.set_align(
            fltk::enums::Align::Left | fltk::enums::Align::Inside | fltk::enums::Align::Clip,
        );
        let speed = Flex::default().row();
        for cmd in commands::SPEED {
            Button::default()
                .with_label(cmd.label)
                .emit(tx, Send(cmd.action));
        }
        speed.end();
        bottom.fixed(&speed, 104);
        button(&mut bottom, "上页", 55, tx, Send(Action::Page(-1)));
        button(&mut bottom, "下页", 55, tx, Send(Action::Page(1)));
        let position = Frame::default();
        bottom.fixed(&position, 160);
        bottom.end();
        root.fixed(&bottom, 30);
        root.end();
        win.end();
        win.resizable(&root);
        win.size_range(660, 430, 0, 0);
        let input = search.clone();
        win.handle(move |_, e| {
            if e == Event::KeyUp {
                tx.send(KeyUp(app::event_key()));
            }
            e == Event::KeyDown && key_event(&input, tx)
        });
        win.resize_callback(move |_, _, _, _, _| tx.send(Resize));
        win.show();
        Self {
            win,
            top,
            tools,
            formatting: false,
            find_bar,
            finding: false,
            matches,
            navigation: [toggle_sidebar, prev_chapter, next_chapter],
            mark,
            auto,
            speed,
            previous,
            next,
            delete,
            clear,
            footer,
            theme,
            background,
            center,
            divider,
            side,
            list,
            empty_hint,
            viewport,
            body,
            family,
            search,
            status,
            position,
            welcome,
            bottom,
            progress,
            root,
        }
    }

    fn apply_theme(&mut self, theme: Theme) {
        let p = theme.palette();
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
        self.theme.set_label(&format!("主题 · {}", theme.name()));
        self.theme
            .set_tooltip(&format!("切换到{}", theme.next().name()));
        self.theme.set_color(Color::from_hex(p.accent));
        self.theme.set_frame(FrameType::FlatBox);
        self.theme.set_label_color(Color::from_hex(p.accent_text));
        self.top.set_frame(FrameType::FlatBox);
        self.top.set_color(Color::from_hex(p.title));
        self.top.set_margin(3);
        self.side.set_frame(FrameType::FlatBox);
        self.side.set_color(Color::from_hex(p.sidebar));
        self.list.set_color(Color::from_hex(p.sidebar));
        self.empty_hint.set_label_color(Color::from_hex(p.text));
        self.list.set_selection_color(Color::from_hex(p.accent));
        self.search.set_color(Color::from_hex(p.base));
        self.search.set_text_color(Color::from_hex(p.text));
        self.search.set_cursor_color(Color::from_hex(p.text));
        self.progress.set_color(Color::from_hex(p.border));
        self.progress.set_selection_color(Color::from_hex(p.accent));
        self.status.set_label_color(Color::from_hex(p.muted));
        self.position.set_label_color(Color::from_hex(p.muted));
        self.divider.set_color(Color::from_hex(p.border));
        self.root.recalc();
        self.win.redraw();
    }

    fn update(&mut self, state: &Screen, previous: Option<&Screen>) {
        if previous.is_some_and(|old| old.book_revision != state.book_revision) {
            self.finding = false;
            self.search.set_value(&state.query);
            app::set_focus(&self.body.frame);
        }
        if self.win.fullscreen_active() != state.fullscreen {
            self.win.fullscreen(state.fullscreen);
        }
        if previous.is_some_and(|p| p.fullscreen != state.fullscreen) {
            self.finding = false;
            app::set_focus(&self.body.frame);
        }
        let layout_changed = self.tools.visible() != (self.formatting && !state.fullscreen)
            || self.find_bar.visible() != self.finding
            || previous.is_none_or(|p| {
                p.loaded != state.loaded
                    || p.status.is_empty() != state.status.is_empty()
                    || p.sidebar != state.sidebar
                    || p.fullscreen != state.fullscreen
                    || p.scrolling != state.scrolling
                    || p.tab != state.tab
                    || p.paged() != state.paged()
                    || p.clear_count != state.clear_count
            });
        visible(&mut self.top, !state.fullscreen);
        visible(&mut self.tools, self.formatting && !state.fullscreen);
        visible(&mut self.find_bar, self.finding);
        visible(&mut self.side, state.sidebar);
        visible(&mut self.divider, state.sidebar);
        let sidebar_width = (state.sidebar_width as i32).min(self.win.w() / 2);
        let resized = state.sidebar && self.side.w() != sidebar_width;
        if resized {
            self.center.fixed(&self.side, sidebar_width);
        }
        visible(
            &mut self.bottom,
            !state.fullscreen && (state.loaded || !state.status.is_empty()),
        );
        visible(&mut self.progress, !state.fullscreen && state.loaded);
        visible(&mut self.viewport, state.loaded);
        visible(&mut self.welcome, !state.loaded);
        visible(&mut self.speed, state.scrolling && !state.fullscreen);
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
        if previous.is_none_or(|p| p.marked != state.marked) {
            self.mark.set_label(state.mark_label());
        }
        if previous.is_none_or(|p| p.loaded != state.loaded) {
            enabled(&mut self.mark, state.loaded);
            enabled(&mut self.auto, state.loaded);
            for b in &mut self.navigation {
                enabled(b, state.loaded);
            }
        }
        if previous.is_none_or(|p| p.scrolling != state.scrolling) {
            self.auto
                .set_label(if state.scrolling { "暂停" } else { "滚动" });
        }
        if layout_changed || resized {
            self.root.recalc();
        }
        if previous.is_none_or(|p| p.theme != state.theme) {
            self.apply_theme(state.theme);
        }
        if previous.is_none_or(|p| p.dynamic != state.dynamic) {
            if state.dynamic {
                self.background.deactivate();
            } else {
                self.background.activate();
            }
        }
        if previous.is_none_or(|p| p.title != state.title || p.fullscreen != state.fullscreen) {
            self.win.set_label(&format!("{} · FLTK", state.title));
        }
        if previous.is_none_or(|p| p.status != state.status) {
            self.status
                .set_label(&state.chapter_label.replace('@', "@@"));
            self.position
                .set_label(&format!("{}  {}", state.search_label, state.progress_label));
            self.status.set_tooltip(&state.status);
        }
        if previous.is_none_or(|p| p.progress != state.progress) {
            self.progress.set_value(state.progress as f64);
        }
        if resized
            || previous
                .is_none_or(|p| p.items_revision != state.items_revision || p.tab != state.tab)
        {
            self.empty_hint.set_label(state.empty_hint);
            visible(&mut self.empty_hint, !state.empty_hint.is_empty());
            visible(&mut self.list, state.empty_hint.is_empty());
            self.side.recalc();
            self.list.clear();
            draw::set_font(Font::Helvetica, self.list.text_size());
            let width = self.side.w() - app::scrollbar_size() - 14;
            for item in state.items.iter() {
                self.list.add(&list_title(item, width));
            }
        }
        if previous.is_none_or(|p| {
            resized || p.selected != state.selected || p.items_revision != state.items_revision
        }) {
            if self.list.value() > 0 {
                self.list.deselect(self.list.value());
            }
            if let Some(index) = state.selected {
                self.list.select(index as i32 + 1);
                self.list.make_visible(index as i32 + 1);
                self.list.set_tooltip(&state.items[index]);
            } else {
                self.list.set_tooltip("");
            }
        }
        if previous.is_none_or(|p| p.query != state.query || p.has_matches != state.has_matches) {
            for b in &mut self.matches {
                enabled(b, state.has_matches);
            }
            if !self.search.has_focus() {
                self.search.set_value(&state.query);
            }
        }
        if !state.loaded {
            return;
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
        if previous.is_none_or(|p| p.font_family != state.font_family) {
            let index = app::font_index(&state.font_family);
            self.family.set_value(index.map_or(0, |i| i as i32 + 1));
        }
        let font = if self.family.value() > 0 {
            Font::by_name(&state.font_family)
        } else {
            Font::Helvetica
        };
        self.body.update(state, font, bounds);
    }
}

fn main() {
    let _app = app::App::default()
        .with_scheme(app::Scheme::Gtk)
        .load_system_fonts();
    app::set_font_size(15);
    let (tx, rx) = app::channel();
    let mut model = Desktop::new();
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
                            ui.win.hide();
                        }
                        _ if !ui.win.shown() => ui.win.show(),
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
                        && ui.list.has_focus()
                        && state.sidebar
                        && state.enabled(&Action::DeleteMark)
                        && ui
                            .list
                            .value()
                            .checked_sub(1)
                            .and_then(|i| usize::try_from(i).ok())
                            == state.selected =>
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
                EventMsg::Choose => {
                    let mut chooser =
                        dialog::NativeFileChooser::new(dialog::NativeFileChooserType::BrowseFile);
                    chooser.set_filter("文本文件\t*.txt\n所有文件\t*");
                    if let Ok(dialog::FileDialogAction::Success) = chooser.try_show() {
                        model.dispatch(Action::Open(chooser.filename()));
                    }
                }
                EventMsg::Find => {
                    let query = ui.search.value();
                    ui.finding = commands::keep_search_open(state.fullscreen, &query);
                    model.dispatch(Action::Search(query));
                    app::set_focus(&ui.body.frame);
                }
                EventMsg::Format => ui.formatting = !ui.formatting,
                EventMsg::Focus => {
                    ui.finding = true;
                    ui.find_bar.show();
                    ui.root.recalc();
                    ui.search.set_value(&state.query);
                    app::set_focus(&ui.search);
                    let _ = ui.search.set_position(state.query.len() as i32);
                    let _ = ui.search.set_mark(0);
                }
                EventMsg::HideSearch | EventMsg::CloseSearch => {
                    ui.finding = false;
                    if matches!(event, EventMsg::CloseSearch) {
                        ui.search.set_value("");
                        model.dispatch(Action::Search(String::new()));
                    }
                    app::set_focus(&ui.body.frame);
                }
                EventMsg::Rule => {
                    if let Some(rule) =
                        dialog::input_default("按行匹配章节标题，留空恢复默认", &state.rule)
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
                app::set_focus(&ui.list);
            } else if ui.list.has_focus() && (!next.sidebar || next.fullscreen != state.fullscreen)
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
