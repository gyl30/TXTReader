mod canvas;
mod chrome;
mod reading;
mod view;
use canvas::{Bounds, Canvas};
use softbuffer::{Context, Surface};
use std::{
    error::Error,
    sync::Arc,
    time::{Duration, Instant},
};
use txtreader_core::{Action, Desktop, commands};
use winit::{
    application::ApplicationHandler,
    dpi::LogicalSize,
    event::{ElementState, Ime, KeyEvent, MouseButton, MouseScrollDelta, WindowEvent},
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop},
    keyboard::{Key, ModifiersState, NamedKey},
    window::{Fullscreen, Window, WindowId},
};

#[derive(Clone)]
enum Control {
    Run(Action),
    Open,
    Recent(Bounds),
    ClearHistory,
    Find,
    Copy,
    FontFamily,
    Submit,
    Rule,
}

#[derive(Clone, Copy, PartialEq)]
enum Field {
    Find,
    Rule,
    Font,
}
struct Editor {
    field: Field,
    input: String,
    selected: bool,
}

impl Editor {
    fn insert(&mut self, text: &str) {
        let mut chars = text.chars().filter(|c| !c.is_control()).peekable();
        if chars.peek().is_some() {
            if std::mem::take(&mut self.selected) {
                self.input.clear();
            }
            self.input.extend(chars);
        }
    }
}

struct Reader {
    desktop: Desktop,
    theme: txtreader_core::theme::Theme,
    active: bool,
    canvas: Canvas,
    controls: Vec<(Bounds, Control)>,
    pointer: (f32, f32),
    modifiers: ModifiersState,
    editor: Option<Editor>,
    searching: bool,
    book_revision: u64,
    list_focus: Option<usize>,
    menu: Option<reading::Menu>,
    clipboard: Option<arboard::Clipboard>,
    dragging: bool,
    list_offset: usize,
    list_extent: usize,
    sidebar: f32,
    splitter: Option<Bounds>,
    resizing: bool,
    next_tick: Option<Instant>,
}

impl Reader {
    fn activate(&mut self, control: Control) {
        self.list_focus = None;
        match control {
            Control::Copy => self.copy(),
            Control::Run(cmd) => {
                if let Action::Item(i) = &cmd {
                    self.list_focus = Some(*i);
                    self.editor = None;
                }
                if let Action::Search(text) = &cmd {
                    self.searching = commands::keep_search_open(self.desktop.fullscreen(), text);
                }
                if matches!(cmd, Action::Search(_) | Action::NextMatch(_)) {
                    self.editor = None;
                }
                self.desktop.dispatch(cmd);
            }
            Control::Submit => {
                if let Some(editor) = self.editor.take() {
                    self.desktop.dispatch(match editor.field {
                        Field::Rule => Action::Rule(editor.input),
                        Field::Font => Action::FontFamily(editor.input.trim().to_owned()),
                        Field::Find => {
                            self.searching = commands::keep_search_open(
                                self.desktop.fullscreen(),
                                &editor.input,
                            );
                            Action::Search(editor.input)
                        }
                    });
                }
            }
            Control::Recent(anchor) => {
                self.menu = Some(reading::Menu::Recent {
                    anchor,
                    selected: None,
                });
            }
            Control::ClearHistory => {
                if rfd::MessageDialog::new()
                    .set_title("清空列表")
                    .set_description(commands::clear_confirmation(self.desktop.recent().len()))
                    .set_buttons(rfd::MessageButtons::YesNo)
                    .show()
                    == rfd::MessageDialogResult::Yes
                {
                    self.desktop.clear_recent_confirmed();
                }
            }
            Control::Open => {
                if let Some(path) = rfd::FileDialog::new()
                    .add_filter("文本文件", &["txt"])
                    .pick_file()
                {
                    self.desktop.dispatch(Action::Open(path));
                }
            }
            Control::Find | Control::Rule | Control::FontFamily => {
                let (field, input) = match control {
                    Control::Rule => (Field::Rule, self.desktop.screen().rule),
                    Control::FontFamily => {
                        (Field::Font, self.desktop.preferences().font_family.clone())
                    }
                    _ => {
                        self.searching = true;
                        (Field::Find, self.desktop.query().to_owned())
                    }
                };
                let selected = field != Field::Font && !input.is_empty();
                self.editor = Some(Editor {
                    field,
                    input,
                    selected,
                });
            }
        }
    }

    fn key(&mut self, event: KeyEvent) {
        let ctrl = self.modifiers.control_key() || self.modifiers.super_key();
        let name = match &event.logical_key {
            Key::Named(NamedKey::ArrowDown) => "down".into(),
            Key::Named(NamedKey::ArrowUp) => "up".into(),
            Key::Named(key) => format!("{key:?}").to_ascii_lowercase(),
            Key::Character(c) => c.to_lowercase(),
            _ => return,
        };
        if event.repeat && commands::toggle_shortcut(&name, ctrl) {
            return;
        }
        if let Some(reading::Menu::Recent { selected, .. }) = &mut self.menu {
            let n = self.desktop.recent().len();
            match name.as_str() {
                "down" if n > 0 => *selected = Some(selected.map_or(0, |i| (i + 1) % (n + 1))),
                "up" if n > 0 => *selected = Some(selected.map_or(n, |i| (i + n) % (n + 1))),
                "enter" | "space" if n > 0 => {
                    if let Some(i) = *selected {
                        self.menu = None;
                        self.activate(if i == n {
                            Control::ClearHistory
                        } else {
                            Control::Run(Action::OpenRecent(i))
                        });
                    }
                }
                "escape" => self.menu = None,
                _ => {}
            }
            return;
        }
        if self.menu.take().is_some() && name == "escape" {
            return;
        }
        if let Some(edit) = self.editor.as_mut()
            && (edit.field != Field::Find || !commands::window_shortcut(&name, ctrl))
        {
            match event.logical_key {
                Key::Named(NamedKey::Escape) => {
                    if edit.field == Field::Find {
                        self.searching = false;
                    }
                    self.editor = None;
                }
                _ if ctrl && name == "a" => edit.selected = !edit.input.is_empty(),
                _ if ctrl && name == "v" => {
                    if self.clipboard.is_none() {
                        self.clipboard = arboard::Clipboard::new().ok();
                    }
                    if let Some(text) = self.clipboard.as_mut().and_then(|c| c.get_text().ok()) {
                        edit.insert(&text);
                    }
                }
                Key::Named(key @ (NamedKey::Backspace | NamedKey::Delete)) => {
                    let had_input = !edit.input.is_empty();
                    if std::mem::take(&mut edit.selected) {
                        edit.input.clear();
                    } else if key == NamedKey::Backspace {
                        edit.input.pop();
                    }
                    if edit.field == Field::Find && had_input && edit.input.is_empty() {
                        self.desktop.dispatch(Action::Search(String::new()));
                    }
                }
                Key::Named(NamedKey::End | NamedKey::ArrowRight) => edit.selected = false,
                Key::Named(NamedKey::Enter) => self.activate(Control::Submit),
                _ if !ctrl => {
                    if let Some(text) = event.text {
                        edit.insert(&text);
                    }
                }
                _ => {}
            }
            return;
        }
        if name == "delete" && self.modifiers.is_empty() && !event.repeat {
            if let Some(index) = self.list_focus.take() {
                let s = self.desktop.screen();
                if s.enabled(&Action::DeleteMark)
                    && s.selected == Some(index)
                    && self
                        .controls
                        .iter()
                        .any(|(_, c)| matches!(c,Control::Run(Action::Item(i)) if *i==index))
                {
                    self.desktop.dispatch(Action::DeleteMark);
                }
            }
            return;
        }
        self.list_focus = None;
        match (ctrl, name.as_str()) {
            (true, "c") => self.copy(),
            (true, "o") => self.activate(Control::Open),
            (true, "r") => self.activate(Control::Rule),
            (false, "'") => {
                self.desktop.key("'", false, false);
                self.list_focus = self.desktop.screen().selected;
                self.list_offset = self.list_focus.unwrap_or(0);
            }
            (false, "/") => self.activate(Control::Find),
            (false, "space") => self.desktop.dispatch(Action::Page(1)),
            (false, "escape") if !self.desktop.fullscreen() && self.searching => {
                self.searching = false
            }
            _ => {
                let fullscreen = self.desktop.fullscreen();
                self.desktop.key(&name, ctrl, self.modifiers.shift_key());
                if self.desktop.fullscreen() != fullscreen {
                    self.editor = None;
                    self.searching = false;
                }
            }
        }
    }
}

#[cfg(all(feature = "tray", target_os = "linux"))]
use txtreader_core::tray::{Event as TrayEvent, Indicator};

enum AppEvent {
    ThemeChanged,
    #[cfg(all(feature = "tray", target_os = "linux"))]
    Tray(TrayEvent),
}

struct App {
    #[cfg(all(feature = "tray", target_os = "linux"))]
    tray: Option<Indicator>,
    #[cfg(all(feature = "tray", target_os = "linux"))]
    hidden: bool,
    reader: Reader,
    window: Option<Arc<Window>>,
    surface: Option<Surface<Arc<Window>, Arc<Window>>>,
}

impl App {
    fn close(&mut self, el: &ActiveEventLoop) {
        self.reader.desktop.flush();
        #[cfg(all(feature = "tray", target_os = "linux"))]
        if self.tray.as_ref().is_some_and(Indicator::available)
            && let Some(window) = &self.window
        {
            self.hidden = true;
            self.reader.next_tick = None;
            self.reader.menu = None;
            self.reader.list_focus = None;
            self.reader.dragging = false;
            window.set_visible(false);
            return;
        }
        el.exit();
    }

    fn redraw(&mut self) -> Result<(), Box<dyn Error>> {
        let (Some(window), Some(surface)) = (&self.window, &mut self.surface) else {
            return Ok(());
        };
        let size = window.inner_size();
        let (Ok(w), Ok(h)) = (size.width.try_into(), size.height.try_into()) else {
            return Ok(());
        };
        surface.resize(w, h)?;
        let ui = &mut self.reader;
        if ui.canvas.pixels.width() != size.width || ui.canvas.pixels.height() != size.height {
            ui.canvas.pixels =
                tiny_skia::Pixmap::new(size.width, size.height).ok_or("画布尺寸无效")?;
        }
        ui.canvas.scale = window.scale_factor() as f32;
        let previous = ui.theme;
        let state = ui.paint();
        if previous != ui.theme {
            #[cfg(all(feature = "tray", target_os = "linux"))]
            if let Some(tray) = &self.tray {
                tray.set_theme(ui.theme);
            }
            window.set_window_icon(
                winit::window::Icon::from_rgba(ui.theme.app_icon().to_vec(), 32, 32).ok(),
            );
        }
        window.set_title(&state.title);
        if window.fullscreen().is_some() != state.fullscreen {
            window.set_fullscreen(state.fullscreen.then_some(Fullscreen::Borderless(None)));
        }
        if ui.desktop.busy() || state.scrolling || state.dynamic {
            let ms = if state.scrolling { 25 } else { 100 };
            ui.next_tick
                .get_or_insert(Instant::now() + Duration::from_millis(ms));
        } else {
            ui.next_tick = None;
        }
        let mut buffer = surface.buffer_mut()?;
        for (dest, src) in buffer
            .iter_mut()
            .zip(ui.canvas.pixels.data().as_chunks::<4>().0)
        {
            *dest = u32::from_be_bytes([0, src[0], src[1], src[2]]);
        }
        buffer.present()?;
        Ok(())
    }
}

impl ApplicationHandler<AppEvent> for App {
    fn user_event(&mut self, _el: &ActiveEventLoop, event: AppEvent) {
        match event {
            AppEvent::ThemeChanged => self.reader.next_tick = Some(Instant::now()),
            #[cfg(all(feature = "tray", target_os = "linux"))]
            AppEvent::Tray(event) => match event {
                TrayEvent::Quit => {
                    self.reader.desktop.flush();
                    _el.exit();
                }
                TrayEvent::Toggle if !self.hidden => {
                    if self.tray.as_ref().is_some_and(Indicator::available) {
                        self.close(_el);
                    }
                }
                _ if self.hidden => {
                    self.hidden = false;
                    if let Some(window) = &self.window {
                        window.set_visible(true);
                        window.set_minimized(false);
                        window.focus_window();
                        window.request_redraw();
                    }
                }
                _ => {}
            },
        }
    }
    fn resumed(&mut self, el: &ActiveEventLoop) {
        let window = self.window.get_or_insert_with(|| {
            Arc::new(
                el.create_window(
                    Window::default_attributes()
                        .with_decorations(false)
                        .with_window_icon(
                            winit::window::Icon::from_rgba(
                                self.reader.theme.app_icon().to_vec(),
                                32,
                                32,
                            )
                            .ok(),
                        )
                        .with_inner_size(LogicalSize::new(1024, 768))
                        .with_min_inner_size(LogicalSize::new(720, 430)),
                )
                .expect("无法创建窗口"),
            )
        });
        let context = Context::new(window.clone()).expect("无法初始化图形设备");
        self.surface = Some(Surface::new(&context, window.clone()).expect("无法创建绘图表面"));
        window.request_redraw();
    }
    fn suspended(&mut self, _: &ActiveEventLoop) {
        self.surface = None;
    }
    fn window_event(&mut self, el: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        let Some(window) = self.window.as_ref().filter(|w| w.id() == id) else {
            return;
        };
        let ui = &mut self.reader;
        match event {
            WindowEvent::CloseRequested => return self.close(el),
            WindowEvent::RedrawRequested => {
                if let Err(e) = self.redraw() {
                    eprintln!("绘制失败：{e}");
                    el.exit();
                }
                return;
            }
            WindowEvent::DroppedFile(path) => ui.desktop.dispatch(Action::DropFile(path)),
            WindowEvent::CursorMoved { position, .. } => {
                let pos = position.to_logical::<f32>(window.scale_factor());
                ui.pointer_moved(window, (pos.x, pos.y));
                if ui.resizing {
                    let width = window
                        .inner_size()
                        .to_logical::<f32>(window.scale_factor())
                        .width;
                    ui.desktop.dispatch(Action::SidebarWidth(
                        txtreader_core::history::sidebar_width(pos.x, width),
                    ));
                    window.request_redraw();
                } else if ui.dragging
                    && let Some(index) = ui.canvas.page.as_ref().and_then(|p| p.hit(ui.pointer))
                {
                    ui.canvas.selection.end = index;
                    window.request_redraw();
                }
                return;
            }
            WindowEvent::Focused(active) => {
                ui.active = active;
                if !active {
                    ui.menu = None;
                    ui.dragging = false;
                    ui.resizing = false;
                    ui.list_focus = None;
                }
            }
            WindowEvent::CursorLeft { .. } => ui.pointer_moved(window, (-1., -1.)),
            WindowEvent::ModifiersChanged(m) => {
                ui.modifiers = m.state();
                return;
            }
            // Focus gain can replay a key held in another window.
            WindowEvent::KeyboardInput {
                event,
                is_synthetic: false,
                ..
            } if event.state.is_pressed() => ui.key(event),
            WindowEvent::Ime(Ime::Commit(text)) => {
                if let Some(edit) = &mut ui.editor {
                    edit.insert(&text);
                }
            }
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                button: MouseButton::Left,
                ..
            } => {
                ui.list_focus = None;
                let menu = ui.menu.take().is_some();
                if !menu {
                    match ui.caption_press(window) {
                        chrome::Press::Close => return self.close(el),
                        chrome::Press::Handled => return,
                        chrome::Press::Miss => {}
                    }
                }
                if !menu && ui.on_splitter() {
                    ui.resizing = true;
                } else if let Some((_, control)) = ui
                    .controls
                    .iter()
                    .rev()
                    .find(|(area, _)| area.contains(ui.pointer))
                {
                    ui.activate(control.clone());
                } else if !menu
                    && let Some(page) = &ui.canvas.page
                    && page.bounds.contains(ui.pointer)
                    && let Some(index) = page.hit(ui.pointer)
                {
                    ui.editor = None;
                    ui.dragging = true;
                    ui.canvas.selection = index..index;
                }
            }
            WindowEvent::MouseInput {
                state: ElementState::Released,
                button: MouseButton::Left,
                ..
            } => {
                ui.dragging = false;
                ui.resizing = false;
                ui.pointer_moved(window, ui.pointer);
            }
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                button: MouseButton::Right,
                ..
            } => ui.popup(),
            WindowEvent::MouseWheel { delta, .. } => {
                let amount = match delta {
                    MouseScrollDelta::LineDelta(_, y) => f64::from(y),
                    MouseScrollDelta::PixelDelta(p) => p.to_logical::<f64>(window.scale_factor()).y,
                };
                if !amount.is_finite() || amount == 0. {
                    return;
                }
                ui.menu = None;
                let lines = if amount > 0. { -3 } else { 3 };
                if ui.pointer.0 < ui.sidebar {
                    ui.list_offset = ui
                        .list_offset
                        .saturating_add_signed(lines)
                        .min(ui.list_extent);
                } else if matches!(delta, MouseScrollDelta::PixelDelta(_)) {
                    ui.desktop.dispatch(Action::ScrollPixels(-amount));
                } else {
                    ui.desktop.dispatch(Action::Lines(lines as i32));
                }
            }
            WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => {}
            _ => return,
        }
        window.set_ime_allowed(ui.editor.is_some());
        window.request_redraw();
    }
    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        if let Some(t) = self.reader.next_tick
            && t <= Instant::now()
        {
            self.reader.next_tick = None;
            let ui = &mut self.reader;
            let pending = ui.desktop.busy();
            ui.desktop.dispatch(Action::Tick);
            if pending {
                let revision = ui.desktop.screen().book_revision;
                if ui.book_revision != revision {
                    ui.book_revision = revision;
                    ui.editor = None;
                    ui.searching = false;
                    ui.menu = None;
                    ui.controls.clear();
                    ui.canvas.page = None;
                    ui.dragging = false;
                    ui.resizing = false;
                    ui.list_focus = None;
                    ui.list_offset = 0;
                }
            }
            if let Some(window) = &self.window {
                window.set_ime_allowed(ui.editor.is_some());
                window.request_redraw();
            }
        }
        if self.reader.desktop.busy() {
            self.reader
                .next_tick
                .get_or_insert(Instant::now() + Duration::from_millis(100));
        }
        el.set_control_flow(
            self.reader
                .next_tick
                .map_or(ControlFlow::Wait, ControlFlow::WaitUntil),
        );
    }
}

fn main() -> Result<(), Box<dyn Error>> {
    let reader = Reader {
        desktop: Desktop::new(),
        theme: Default::default(),
        active: false,
        canvas: Canvas::new(),
        controls: vec![],
        pointer: (0., 0.),
        modifiers: ModifiersState::empty(),
        editor: None,
        searching: false,
        book_revision: 0,
        list_focus: None,
        menu: None,
        clipboard: None,
        dragging: false,
        list_offset: 0,
        list_extent: 0,
        sidebar: 0.,
        splitter: None,
        resizing: false,
        next_tick: None,
    };
    let event_loop = EventLoop::<AppEvent>::with_user_event().build()?;
    let wake = event_loop.create_proxy();
    reader.desktop.on_theme_change(move || {
        let _ = wake.send_event(AppEvent::ThemeChanged);
    });
    #[cfg(all(feature = "tray", target_os = "linux"))]
    let tray = {
        let proxy = event_loop.create_proxy();
        Indicator::connect_winit(reader.desktop.preferences().theme, move |event| {
            let _ = proxy.send_event(AppEvent::Tray(event));
        })
    };
    event_loop.run_app(&mut App {
        #[cfg(all(feature = "tray", target_os = "linux"))]
        tray,
        #[cfg(all(feature = "tray", target_os = "linux"))]
        hidden: false,
        reader,
        window: None,
        surface: None,
    })?;
    Ok(())
}
