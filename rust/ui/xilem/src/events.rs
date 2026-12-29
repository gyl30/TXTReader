// Xilem 0.4 exposes widget actions. Use its Masonry driver for window shortcuts and file drops.
use super::{State, Theme};
use masonry_winit::app::{AppDriver, DriverCtx, MasonryState, MasonryUserEvent, WindowId};
use std::sync::{
    Arc, Mutex, OnceLock,
    atomic::{AtomicBool, Ordering},
};
#[cfg(all(feature = "tray", target_os = "linux"))]
use txtreader_core::tray::{Event as TrayEvent, Indicator};
use txtreader_core::{
    Action,
    theme::{CaptionButton, Edge, resize_edge},
};
use xilem::winit::window::{CursorIcon, ResizeDirection};
use xilem::{
    core::MessageProxy,
    masonry::{
        core::{ErasedAction, Widget, WidgetId, WidgetRef},
        widgets::{TextArea, TextInput},
    },
    winit::{
        application::ApplicationHandler,
        event::{KeyEvent, WindowEvent},
        event_loop::ActiveEventLoop,
        keyboard::{Key, ModifiersState, NamedKey},
        window::{Fullscreen, Icon, WindowId as HandleId},
    },
};

#[derive(Debug)]
pub enum Frame {
    Button(CaptionButton),
    Drag,
    Resize(ResizeDirection),
    Cursor(CursorIcon),
}
#[derive(Debug)]
pub enum Input {
    Key(String, bool, bool),
    Blur,
    Frame(Frame),
    SidebarWidth(f32),
    DismissRecent,
    Choose,
    DropFile(std::path::PathBuf),
    EditRule,
    Search,
    Resize(f32, f32),
    Measured,
    SystemTheme,
    Hover(Option<super::toolbar::Hover>),
    #[cfg(all(feature = "tray", target_os = "linux"))]
    Tray(TrayEvent),
}

#[derive(Default, Clone)]
pub struct Events(Arc<Connection>);
#[derive(Default)]
struct Connection {
    proxy: OnceLock<MessageProxy<Input>>,
    fullscreen: AtomicBool,
    field: Mutex<Option<usize>>,
    theme: Mutex<Theme>,
    pending_title: Mutex<Option<String>>,
    frame: Mutex<Option<Frame>>,
    #[cfg(all(feature = "tray", target_os = "linux"))]
    pending: Mutex<Option<TrayEvent>>,
}

impl Events {
    #[cfg(all(feature = "tray", target_os = "linux"))]
    pub fn tray(&self, theme: Theme) -> Option<Indicator> {
        let events = self.clone();
        Indicator::connect_winit(theme, move |evt| events.send(Input::Tray(evt)))
    }

    pub fn bind(&self, proxy: MessageProxy<Input>) {
        let _ = self.0.proxy.set(proxy);
    }
    pub fn fullscreen(&self, value: bool) {
        self.0.fullscreen.store(value, Ordering::Relaxed);
    }
    pub fn focus_field(&self) {
        *self.0.field.lock().unwrap() = Some(0);
    }
    pub fn caption(&self, button: CaptionButton) {
        *self.0.frame.lock().unwrap() = Some(Frame::Button(button));
    }
    pub fn title(&self, title: &str) {
        *self.0.pending_title.lock().unwrap() = Some(title.to_owned());
    }
    pub fn theme(&self, value: Theme) {
        *self.0.theme.lock().unwrap() = value;
    }
    pub(super) fn send(&self, input: Input) {
        if let Some(proxy) = self.0.proxy.get() {
            let _ = proxy.message(input);
        }
    }
}

pub fn handle(s: &mut State, input: Input) {
    if s.recent
        && matches!(
            input,
            Input::Key(..)
                | Input::Search
                | Input::EditRule
                | Input::Choose
                | Input::DropFile(_)
                | Input::DismissRecent
        )
    {
        s.dismiss_recent();
        if matches!(input, Input::Key(..)) {
            return;
        }
    }
    match input {
        Input::DismissRecent => s.mark_menu = None,
        Input::SidebarWidth(w) => s.desktop.dispatch(Action::SidebarWidth(w)),
        Input::Frame(frame) => *s.events.0.frame.lock().unwrap() = Some(frame),
        Input::Blur => s.mark_focus = false,
        Input::Hover(tool) => s.hint = tool,
        Input::Key(k, ctrl, shift) => {
            if k == "delete" && !ctrl && s.mark_focus {
                s.mark_focus = false;
                s.desktop.dispatch(Action::DeleteMark);
                return;
            }
            s.mark_focus = k == "'" && !ctrl;
            if k == "escape" && (s.mark_menu.take().is_some() || s.menu.take().is_some()) {
                return;
            }
            if k == "escape" && (s.searching || s.editor.is_some()) {
                if s.searching {
                    s.searching = false;
                } else {
                    s.editor = None;
                }
            } else {
                let was_full = s.desktop.fullscreen();
                s.desktop.key(&k, ctrl, shift);
                if was_full != s.desktop.fullscreen() {
                    s.editor = None;
                    s.searching = false;
                }
            }
        }
        #[cfg(all(feature = "tray", target_os = "linux"))]
        Input::Tray(event) => *s.events.0.pending.lock().unwrap() = Some(event),
        Input::Choose => s.choose(),
        Input::DropFile(path) => s.desktop.dispatch(Action::DropFile(path)),
        Input::EditRule => s.edit(super::Editor::Rule),
        Input::Search => {
            s.editor = None;
            s.searching = true;
            s.events.focus_field();
        }
        Input::Resize(width, height) => s.size = (width, height),
        Input::SystemTheme => s.desktop.dispatch(Action::Tick),
        Input::Measured => {
            if s.desktop.needs_reflow() {
                s.desktop.dispatch(Action::Tick);
            }
        }
    }
}

fn fields(node: WidgetRef<'_, dyn Widget>, result: &mut Vec<WidgetId>) {
    if let Some(input) = node.downcast::<TextInput>() {
        result.push(input.inner().area_pod().id());
    } else {
        for child in node.children() {
            fields(child, result);
        }
    }
}

pub fn icon(theme: Theme) -> Option<Icon> {
    Icon::from_rgba(theme.app_icon().to_vec(), 32, 32).ok()
}

pub struct Driver<D> {
    pub theme: Theme,
    pub inner: D,
    #[cfg(all(feature = "tray", target_os = "linux"))]
    pub tray: Option<Indicator>,
    pub events: Events,
}
impl<D: AppDriver> AppDriver for Driver<D> {
    fn on_action(
        &mut self,
        id: WindowId,
        ctx: &mut DriverCtx<'_, '_>,
        widget: WidgetId,
        action: ErasedAction,
    ) {
        self.inner.on_action(id, ctx, widget, action);
        let frame = self.events.0.frame.lock().unwrap().take();
        if let Some(frame) = frame {
            let window = ctx.window(id).handle();
            match frame {
                Frame::Button(CaptionButton::Close) => return self.on_close_requested(id, ctx),
                Frame::Button(CaptionButton::Minimize) => window.set_minimized(true),
                Frame::Button(CaptionButton::Maximize) => {
                    window.set_maximized(!window.is_maximized())
                }
                Frame::Drag => {
                    let _ = window.drag_window();
                }
                Frame::Resize(direction) => {
                    let _ = window.drag_resize_window(direction);
                }
                Frame::Cursor(icon) => window.set_cursor(icon),
            }
        }
        #[cfg(all(feature = "tray", target_os = "linux"))]
        if let Some(event) = self.events.0.pending.lock().unwrap().take() {
            if matches!(event, TrayEvent::Quit) {
                ctx.exit();
                return;
            }
            let window = ctx.window(id).handle();
            let visible =
                matches!(event, TrayEvent::Restore) || !window.is_visible().unwrap_or(false);
            window.set_visible(visible);
            if visible {
                window.focus_window();
            }
        }
        let window = ctx.window(id).handle();
        if let Some(title) = self.events.0.pending_title.lock().unwrap().take() {
            window.set_title(&title);
        }
        let theme = *self.events.0.theme.lock().unwrap();
        if self.theme != theme {
            window.set_window_icon(icon(theme));
            self.theme = theme;
            #[cfg(all(feature = "tray", target_os = "linux"))]
            if let Some(tray) = &self.tray {
                tray.set_theme(theme);
            }
        }
        let fullscreen = self.events.0.fullscreen.load(Ordering::Relaxed);
        if window.fullscreen().is_some() != fullscreen {
            window.set_fullscreen(fullscreen.then_some(Fullscreen::Borderless(None)));
        }
        if let Some(index) = self.events.0.field.lock().unwrap().take() {
            let root = ctx.render_root(id);
            let mut inputs = Vec::new();
            fields(root.get_layer_root(0), &mut inputs);
            if let Some(&id) = inputs.get(index) {
                root.focus_on(Some(id));
                root.edit_widget(id, |mut field| {
                    let mut area = field.downcast::<TextArea<true>>();
                    TextArea::set_word_wrap(&mut area, false);
                    let end = area.widget.text().into_iter().map(str::len).sum();
                    TextArea::select_byte_range(&mut area, 0, end);
                });
            }
        }
    }
    fn on_start(&mut self, state: &mut MasonryState<'_>) {
        self.inner.on_start(state);
    }
    fn on_close_requested(&mut self, id: WindowId, ctx: &mut DriverCtx<'_, '_>) {
        #[cfg(all(feature = "tray", target_os = "linux"))]
        if self.tray.as_ref().is_some_and(Indicator::available) {
            ctx.window(id).handle().set_visible(false);
            return;
        }
        self.inner.on_close_requested(id, ctx);
    }
}

// Xilem 0.4 has no split callback. Identify the actual panel after Masonry
// lays out a captured drag, independent of DPI and the pointer's grab point.
#[derive(Clone, Copy, Default, PartialEq)]
pub struct Sidebar;
impl xilem::masonry::core::Property for Sidebar {
    fn static_default() -> &'static Self {
        &Sidebar
    }
}
impl xilem::masonry::core::HasProperty<Sidebar> for xilem::masonry::widgets::SizedBox {}

pub struct Window<D> {
    pub masonry: MasonryState<'static>,
    pub driver: Driver<D>,
    pub mods: ModifiersState,
    pub scale: f64,
    pub hover: Option<super::toolbar::Hover>,
    pub pointer: (f32, f32),
    pub edge: Option<ResizeDirection>,
    pub last_press: Option<std::time::Instant>,
}

impl<D> Window<D> {
    fn frame_event(&mut self, event: &WindowEvent) -> bool {
        if self.driver.events.0.fullscreen.load(Ordering::Relaxed) {
            self.edge = None;
            return false;
        }
        let Some(root) = self.masonry.roots().next() else {
            return false;
        };
        let size = root.size().to_logical::<f32>(self.scale);
        let events = &self.driver.events;
        match event {
            WindowEvent::CursorMoved { position, .. } => {
                let point = position.to_logical::<f32>(self.scale);
                self.pointer = (point.x, point.y);
                let edge =
                    resize_edge(point.x, point.y, size.width, size.height).map(|edge| match edge {
                        Edge::North => ResizeDirection::North,
                        Edge::South => ResizeDirection::South,
                        Edge::East => ResizeDirection::East,
                        Edge::West => ResizeDirection::West,
                        Edge::NorthEast => ResizeDirection::NorthEast,
                        Edge::NorthWest => ResizeDirection::NorthWest,
                        Edge::SouthEast => ResizeDirection::SouthEast,
                        Edge::SouthWest => ResizeDirection::SouthWest,
                    });
                if self.edge != edge {
                    events.send(Input::Frame(Frame::Cursor(
                        edge.map(CursorIcon::from).unwrap_or_default(),
                    )));
                    self.edge = edge;
                }
            }
            WindowEvent::MouseInput {
                state: xilem::winit::event::ElementState::Pressed,
                button: xilem::winit::event::MouseButton::Left,
                ..
            } => {
                if let Some(edge) = self.edge {
                    events.send(Input::Frame(Frame::Resize(edge)));
                    return true;
                }
                let (x, y) = self.pointer;
                let theme = *events.0.theme.lock().unwrap();
                let bar = theme.caption(size.width);
                if y > 0.
                    && y < bar.height
                    && (if theme == Theme::MacOs {
                        x > 82.
                    } else {
                        x < bar.buttons[0].1 - 9.
                    })
                {
                    let double = self
                        .last_press
                        .take()
                        .is_some_and(|t| t.elapsed().as_millis() < 400);
                    if double {
                        events.send(Input::Frame(Frame::Button(CaptionButton::Maximize)));
                    } else {
                        self.last_press = Some(std::time::Instant::now());
                        events.send(Input::Frame(Frame::Drag));
                    }
                    return true;
                }
            }
            _ => {}
        }
        false
    }
    fn shortcut(&mut self, event: &KeyEvent) -> bool {
        let Some(root) = self.masonry.roots().next() else {
            return false;
        };
        let ctrl = self.mods.control_key() || self.mods.super_key();
        let key = match &event.logical_key {
            Key::Character(text) => text.to_lowercase(),
            Key::Named(NamedKey::Space) => " ".to_string(),
            Key::Named(name) => format!("{name:?}")
                .to_ascii_lowercase()
                .trim_start_matches("arrow")
                .to_string(),
            _ => return false,
        };
        if root
            .focused_widget()
            .and_then(|id| root.get_widget(id))
            .is_some_and(|w| w.downcast::<TextArea<true>>().is_some())
        {
            if event.logical_key == Key::Named(NamedKey::Escape) {
                root.focus_on(None);
                self.driver
                    .events
                    .send(Input::Key("escape".into(), false, false));
                return true;
            }
            if !txtreader_core::commands::window_shortcut(&key, ctrl) {
                return false;
            }
        }
        if event.repeat && txtreader_core::commands::toggle_shortcut(&key, ctrl) {
            return true;
        }
        let input = match (ctrl, key.as_str()) {
            (true, "o") => Input::Choose,
            (true, "r") => Input::EditRule,
            (false, "/") => Input::Search,
            (true, "d" | "u" | "f" | "b" | "p" | "t" | "z")
            | (
                false,
                "g" | "[" | "]" | "m" | "'" | "n" | "j" | "k" | "up" | "down" | "f5" | "f11"
                | "delete" | "escape" | "home" | "end" | "pageup" | "pagedown" | " ",
            ) => Input::Key(key, ctrl, self.mods.shift_key()),
            _ => return false,
        };
        self.driver.events.send(input);
        true
    }
}

impl<D: AppDriver> ApplicationHandler<MasonryUserEvent> for Window<D> {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        self.masonry.handle_resumed(el, &mut self.driver);
    }
    fn suspended(&mut self, el: &ActiveEventLoop) {
        self.masonry.handle_suspended(el);
    }
    fn window_event(&mut self, el: &ActiveEventLoop, id: HandleId, event: WindowEvent) {
        if self.frame_event(&event) {
            return;
        }
        let mut blur = false;
        match &event {
            WindowEvent::MouseInput {
                state: xilem::winit::event::ElementState::Pressed,
                ..
            } => self.driver.events.send(Input::Blur),
            WindowEvent::Focused(false) => {
                self.driver.events.send(Input::Blur);
                self.driver.events.send(Input::DismissRecent);
            }
            WindowEvent::KeyboardInput {
                event: key,
                is_synthetic,
                ..
            } if key.state.is_pressed() => {
                // Focus gain replays held keys. Don't send them to shortcuts or text fields.
                if *is_synthetic {
                    return;
                }
                if key.logical_key == Key::Named(NamedKey::Tab) {
                    self.driver.events.send(Input::Blur);
                }
                if self.shortcut(key) {
                    return;
                }
                blur = key.logical_key == Key::Named(NamedKey::Enter);
            }
            WindowEvent::ModifiersChanged(m) => self.mods = m.state(),
            WindowEvent::DroppedFile(path) => {
                self.driver.events.send(Input::DropFile(path.clone()))
            }
            WindowEvent::ScaleFactorChanged { scale_factor, .. } => self.scale = *scale_factor,
            WindowEvent::Resized(size) => {
                let logical = size.to_logical(self.scale);
                self.driver
                    .events
                    .send(Input::Resize(logical.width, logical.height));
            }
            _ => {}
        }
        let moved = matches!(event, WindowEvent::CursorMoved { .. });
        let dismiss = matches!(
            event,
            WindowEvent::CursorLeft { .. }
                | WindowEvent::MouseInput {
                    button: xilem::winit::event::MouseButton::Left,
                    ..
                }
                | WindowEvent::Focused(false)
                | WindowEvent::Resized(_)
                | WindowEvent::KeyboardInput { .. }
        );
        self.masonry
            .handle_window_event(el, id, event, &mut self.driver);
        if moved
            && let Some(root) = self.masonry.roots().next()
            && let Some(target) = root
                .pointer_capture_target()
                .and_then(|id| root.get_widget(id))
            && let Some(sidebar) = target
                .children()
                .into_iter()
                .find(|child| child.contains_prop::<Sidebar>())
        {
            self.driver
                .events
                .send(Input::SidebarWidth(sidebar.ctx().size().width as f32));
        }
        if moved || dismiss {
            let next = if moved {
                self.masonry
                    .roots()
                    .next()
                    .and_then(|root| super::toolbar::hovered(root.get_layer_root(0)))
            } else {
                None
            };
            if self.hover != next {
                self.hover = next;
                self.driver.events.send(Input::Hover(next));
            }
        }
        if blur && let Some(root) = self.masonry.roots().next() {
            root.focus_on(None);
        }
    }
    fn user_event(&mut self, el: &ActiveEventLoop, event: MasonryUserEvent) {
        self.masonry.handle_user_event(el, event, &mut self.driver);
    }
}
