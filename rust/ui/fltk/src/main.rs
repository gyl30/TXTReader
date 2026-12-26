#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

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
    text::{PositionType, StyleTableEntryExt, TextAttr, TextBuffer, TextDisplay, WrapMode},
    valuator::HorSlider,
    window::Window,
};
use std::time::{Duration, Instant};
use txtreader_core::tracking::TrackedText;
use txtreader_core::{Action, Desktop, Screen, Tab, commands, theme::Theme};

#[derive(Clone)]
enum EventMsg {
    #[cfg(all(feature = "tray", target_os = "linux"))]
    Tray(txtreader_core::tray::Event),
    Send(Action),
    Key(String, bool, bool),
    Choose,
    Context(i32, i32, i32),
    CopySelection,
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

fn key_event(input: &Input, tx: Tx) -> bool {
    let key = app::event_key();
    let ctrl = app::is_event_command();
    let shift = app::is_event_shift();
    let c = key.to_char().filter(|_| key.bits() < 128);
    let msg = if ctrl && c == Some('o') {
        EventMsg::Choose
    } else if ctrl && c == Some('r') {
        EventMsg::Rule
    } else if input.has_focus() {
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
        EventMsg::Key(name, ctrl, shift)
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
    chapters: [Button; 2],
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
    side: Flex,
    list: HoldBrowser,
    viewport: Group,
    body: TextDisplay,
    family: Choice,
    tracked: TrackedText,
    buffer: TextBuffer,
    styles: TextBuffer,
    search: Input,
    status: Frame,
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
        root.set_margin(10);
        root.set_pad(7);
        let mut top = Flex::default().row();
        top.set_pad(5);
        button(&mut top, "打开", 50, tx, Choose);
        button(&mut top, "最近", 50, tx, Send(Action::Tab(Tab::Recent)));
        let [_, prev_chapter, next_chapter, mark] = commands::READING.map(|cmd| {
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
        center.set_pad(12);
        let mut side = Flex::default().column();
        let tabs = Flex::default().row();
        for cmd in commands::TABS {
            Button::default()
                .with_label(cmd.label)
                .emit(tx, Send(cmd.action));
        }
        tabs.end();
        side.fixed(&tabs, 32);
        let mut list = HoldBrowser::default();
        list.set_format_char('\u{1f}');
        list.set_text_size(16);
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
        center.fixed(&side, 258);

        let mut welcome = Flex::default().column();
        Frame::default();
        let mut title = Frame::default().with_label("开始阅读");
        title.set_label_size(30);
        welcome.fixed(&title, 54);
        let hint = Frame::default().with_label("选择一本 txt 小说开始阅读。");
        welcome.fixed(&hint, 32);
        let mut open = Flex::default().row();
        Frame::default();
        button(&mut open, "打开文件", 112, tx, Choose);
        Frame::default();
        open.end();
        welcome.fixed(&open, 36);
        Frame::default();
        welcome.end();
        let mut viewport = Group::default();
        viewport.set_frame(FrameType::FlatBox);
        viewport.set_clip_children(true);
        let mut body = TextDisplay::default();
        let buffer = TextBuffer::default();
        body.set_buffer(buffer.clone());
        body.set_frame(FrameType::FlatBox);
        body.super_handle_first(false);
        body.set_text_font(Font::Helvetica);
        body.wrap_mode(WrapMode::AtBounds, 0);
        let query = search.clone();
        body.handle(move |display, e| {
            if e == Event::KeyDown
                && app::is_event_command()
                && app::event_key().to_char() == Some('c')
            {
                tx.send(CopySelection);
                true
            } else if e == Event::KeyDown {
                key_event(&query, tx)
            } else if e == Event::MouseWheel {
                tx.send(Send(Action::Lines(app::event_dy_value() * 3)));
                true
            } else if e == Event::Push && app::event_button() == 3 {
                let pos =
                    display.xy_to_position(app::event_x(), app::event_y(), PositionType::Cursor);
                tx.send(Context(pos, app::event_x(), app::event_y()));
                true
            } else {
                false
            }
        });
        viewport.end();
        center.end();
        let mut progress = HorSlider::default();
        progress.set_bounds(0., 1.);
        progress.set_slider_size(0.03);
        progress.set_callback(move |s| tx.send(Send(Action::Jump(s.value() as f32))));
        root.fixed(&progress, 15);
        let mut bottom = Flex::default().row();
        let mut status = Frame::default();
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
        bottom.end();
        root.fixed(&bottom, 30);
        root.end();
        win.end();
        win.resizable(&root);
        win.size_range(660, 430, 0, 0);
        let input = search.clone();
        win.handle(move |_, e| e == Event::KeyDown && key_event(&input, tx));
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
            chapters: [prev_chapter, next_chapter],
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
            side,
            list,
            viewport,
            body,
            family,
            tracked: TrackedText::default(),
            buffer,
            styles: TextBuffer::default(),
            search,
            status,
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
        self.list.set_selection_color(Color::from_hex(p.accent));
        self.search.set_color(Color::from_hex(p.base));
        self.search.set_text_color(Color::from_hex(p.text));
        self.search.set_cursor_color(Color::from_hex(p.text));
        self.progress.set_color(Color::from_hex(p.border));
        self.progress.set_selection_color(Color::from_hex(p.accent));
        self.status.set_label_color(Color::from_hex(p.muted));
        self.root.recalc();
        self.win.redraw();
    }

    fn update(&mut self, state: &Screen, previous: Option<&Screen>) {
        if previous.is_some_and(|old| old.book_revision != state.book_revision) {
            self.finding = false;
            self.search.set_value(&state.query);
            app::set_focus(&self.body);
        }
        if self.win.fullscreen_active() != state.fullscreen {
            self.win.fullscreen(state.fullscreen);
        }
        if previous.is_some_and(|p| p.fullscreen != state.fullscreen) {
            self.finding = false;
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
            for b in &mut self.chapters {
                enabled(b, state.loaded);
            }
        }
        if previous.is_none_or(|p| p.scrolling != state.scrolling) {
            self.auto
                .set_label(if state.scrolling { "暂停" } else { "滚动" });
        }
        if layout_changed {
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
        if previous.is_none_or(|p| p.title != state.title) {
            self.win.set_label(&format!("{} · FLTK", state.title));
        }
        if previous.is_none_or(|p| p.status != state.status) {
            self.status.set_label(&state.status.replace('@', "@@"));
            self.status.set_tooltip(&state.status);
        }
        if previous.is_none_or(|p| p.progress != state.progress) {
            self.progress.set_value(state.progress as f64);
        }
        if previous.is_none_or(|p| p.items_revision != state.items_revision || p.tab != state.tab) {
            self.list.clear();
            draw::set_font(Font::Helvetica, self.list.text_size());
            let width = self.side.w().max(258) - app::scrollbar_size() - 14;
            for item in state.items.iter() {
                self.list.add(&list_title(item, width));
            }
        }
        if previous.is_none_or(|p| {
            p.selected != state.selected || p.items_revision != state.items_revision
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
            self.search.set_value(&state.query);
        }
        // Fl_Text_Display uses the native font height for each visual row.
        draw::set_font(self.body.text_font(), self.body.text_size());
        let scroll = (state.scroll_y * draw::height() as f32 / state.line_height()).round() as i32;
        let viewport = &self.viewport;
        let margin =
            ((viewport.w() - state.width as i32) / 2).max((viewport.w() / 14).clamp(16, 44));
        let x = viewport.x() + margin;
        let width = (viewport.w() - margin * 2).max(32);
        let y = viewport.y() - scroll;
        let h = viewport.h() + scroll;
        if (self.body.x(), self.body.y(), self.body.w(), self.body.h()) != (x, y, width, h) {
            self.body.resize(x, y, width, h);
            self.viewport.redraw();
        }
        if previous.is_some_and(|p| {
            p.paper == state.paper
                && p.ink == state.ink
                && p.body_revision == state.body_revision
                && p.match_tint == state.match_tint
                && p.match_bg == state.match_bg
                && p.match_fg == state.match_fg
        }) {
            return;
        }
        self.body.set_color(Color::from_hex(state.paper));
        self.viewport.set_color(Color::from_hex(state.paper));
        self.body.wrap_mode(WrapMode::AtPixel, (width - 20).max(32));
        if previous.is_none_or(|p| {
            p.ink != state.ink
                || p.line_spacing != state.line_spacing
                || p.font_size != state.font_size
                || p.font_family != state.font_family
                || p.match_tint != state.match_tint
                || p.match_bg != state.match_bg
                || p.match_fg != state.match_fg
        }) {
            let index = app::font_index(&state.font_family);
            self.family.set_value(index.map_or(0, |i| i as i32 + 1));
            let font = index.map_or(Font::Helvetica, |_| Font::by_name(&state.font_family));
            self.body.set_text_font(font);
            // FLTK uses the maximum of the base font and styled fonts for
            // row height. The style table keeps the glyph size unchanged.
            draw::set_font(font, state.font_size as i32);
            let scale = state.line_height() / draw::height().max(1) as f32;
            self.body
                .set_text_size((state.font_size * scale.max(1.)).round() as i32);
            let normal = StyleTableEntryExt {
                color: Color::from_hex(state.ink),
                font,
                size: state.font_size as i32,
                ..Default::default()
            };
            let found = StyleTableEntryExt {
                bgcolor: Color::from_hex(state.match_tint),
                attr: TextAttr::BgColor,
                ..normal
            };
            let active = StyleTableEntryExt {
                color: Color::from_hex(state.match_fg),
                bgcolor: Color::from_hex(state.match_bg),
                ..found
            };
            self.body
                .set_highlight_data_ext(self.styles.clone(), [normal, found, active]);
        }
        if previous.is_none_or(|p| {
            p.body_revision != state.body_revision || p.active_hit != state.active_hit
        }) {
            // FLTK associates one style byte with each UTF-8 byte, including continuations.
            self.tracked = TrackedText::for_screen(state);
            let mut styles = vec![b'A'; self.tracked.text.len()];
            for hit in &state.highlights {
                styles[self.tracked.display(hit.clone())].fill(
                    if Some(hit.start) == state.active_hit {
                        b'C'
                    } else {
                        b'B'
                    },
                );
            }
            self.styles
                .set_text(&String::from_utf8(styles).expect("ASCII styles"));
            self.buffer.set_text(&self.tracked.text);
            self.body.scroll(1, 0);
        }
        draw::set_font(self.body.text_font(), self.body.text_size());
        let lines = ((self.viewport.h() - 2) / draw::height().max(1)).max(1);
        let end = self.body.skip_lines(0, lines, true).max(0) as usize;
        state.report_visible(self.tracked.source(0..end).end);
        self.body.redraw();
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
            focus_marks |= matches!(&event, EventMsg::Key(key, false, _) if key == "'")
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
                EventMsg::Key(key, _, _)
                    if key == "escape" && ui.finding && !state.clear_pending =>
                {
                    tx.send(EventMsg::HideSearch)
                }
                EventMsg::Key(key, false, false)
                    if key == "delete"
                        && ui.list.has_focus()
                        && state.sidebar
                        && !state.fullscreen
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
                EventMsg::Key(key, ctrl, shift) => {
                    model.key(&key, ctrl, shift);
                }
                EventMsg::CopySelection => {
                    if let Some((start, end)) = ui.buffer.selection_position()
                        && let Some(text) = state
                            .body
                            .get(ui.tracked.source(start as usize..end as usize))
                    {
                        app::copy(text);
                    }
                }
                EventMsg::Context(pos, x, y) => {
                    let start = ui.body.line_start(pos).max(0);
                    let end = ui.body.line_end(start, true).max(start);
                    let line = ui.tracked.source(start as usize..end as usize);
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
                    model.dispatch(Action::Search(ui.search.value()));
                    app::set_focus(&ui.body);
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
                    app::set_focus(&ui.body);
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
            if focus_marks && next.sidebar && !next.fullscreen && next.tab == Tab::Marks {
                app::set_focus(&ui.list);
            } else if ui.list.has_focus() && (!next.sidebar || next.fullscreen) {
                app::set_focus(&ui.body);
            }
            if size != (ui.viewport.w(), ui.viewport.h()) {
                tx.send(EventMsg::Resize);
            }
            state = next;
        }
    }
    model.flush();
}
