mod canvas;
mod chrome;
mod view;
use canvas::{Bounds, Canvas};
use softbuffer::{Context, Surface};
use std::{
    error::Error,
    sync::Arc,
    time::{Duration, Instant},
};
use txtreader_core::{Action, Desktop};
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
    Find,
    Submit,
    Rule,
    Settings,
    Progress(Bounds),
}

struct Editor {
    rule: bool,
    input: String,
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
    settings: bool,
    list_offset: usize,
    list_extent: usize,
    sidebar: f32,
    next_tick: Option<Instant>,
}

impl Reader {
    fn activate(&mut self, control: Control) {
        match control {
            Control::Run(cmd) => {
                if matches!(cmd, Action::Search(_) | Action::NextMatch(_)) {
                    self.editor = None;
                }
                self.desktop.dispatch(cmd);
            }
            Control::Submit => {
                if let Some(editor) = self.editor.take() {
                    self.desktop.dispatch(if editor.rule {
                        Action::Rule(editor.input)
                    } else {
                        Action::Search(editor.input)
                    });
                }
            }
            Control::Open => {
                if let Some(path) = rfd::FileDialog::new().pick_file() {
                    self.desktop.dispatch(Action::Open(path));
                }
            }
            Control::Find | Control::Rule => {
                let rule = matches!(control, Control::Rule);
                let input = if rule {
                    self.desktop.screen().rule
                } else {
                    self.desktop.query().to_owned()
                };
                self.editor = Some(Editor { rule, input });
            }
            Control::Settings => self.settings = !self.settings,
            Control::Progress(area) => self
                .desktop
                .dispatch(Action::Jump((self.pointer.0 - area.0) / area.2)),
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
        if let Some(edit) = self.editor.as_mut() {
            match event.logical_key {
                Key::Named(NamedKey::Escape) => self.editor = None,
                Key::Named(NamedKey::Backspace) => {
                    edit.input.pop();
                }
                Key::Named(NamedKey::Enter) => self.activate(Control::Submit),
                _ if !ctrl => {
                    if let Some(text) = event.text {
                        edit.input.extend(text.chars().filter(|c| !c.is_control()));
                    }
                }
                _ => {}
            }
            return;
        }
        match (ctrl, name.as_str()) {
            (true, "o") => self.activate(Control::Open),
            (true, "r") => self.activate(Control::Rule),
            (false, "/") => self.activate(Control::Find),
            (false, "space") => self.desktop.dispatch(Action::Page(1)),
            (false, "escape") if !self.desktop.fullscreen() && !self.desktop.query().is_empty() => {
                self.desktop.dispatch(Action::Search(String::new()))
            }
            (false, "escape") if self.settings => self.settings = false,
            _ => {
                self.desktop.key(&name, ctrl, self.modifiers.shift_key());
            }
        }
    }
}

struct App {
    reader: Reader,
    window: Option<Arc<Window>>,
    surface: Option<Surface<Arc<Window>, Arc<Window>>>,
}

impl App {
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
            window.set_window_icon(
                winit::window::Icon::from_rgba(ui.theme.app_icon().to_vec(), 32, 32).ok(),
            );
        }
        window.set_title(&state.title);
        if window.fullscreen().is_some() != state.fullscreen {
            window.set_fullscreen(state.fullscreen.then_some(Fullscreen::Borderless(None)));
        }
        if state.scrolling || state.dynamic {
            ui.next_tick
                .get_or_insert(Instant::now() + Duration::from_millis(100));
        } else {
            ui.next_tick = None;
        }
        let mut buffer = surface.buffer_mut()?;
        for (dest, src) in buffer
            .iter_mut()
            .zip(ui.canvas.pixels.data().chunks_exact(4))
        {
            *dest = u32::from_be_bytes([0, src[0], src[1], src[2]]);
        }
        buffer.present()?;
        Ok(())
    }
}

impl ApplicationHandler for App {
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
                        .with_inner_size(LogicalSize::new(1060, 760))
                        .with_min_inner_size(LogicalSize::new(760, 420)),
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
    fn window_event(&mut self, el: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        let Some(window) = &self.window else { return };
        let ui = &mut self.reader;
        match event {
            WindowEvent::CloseRequested => {
                ui.desktop.flush();
                el.exit();
                return;
            }
            WindowEvent::RedrawRequested => {
                if let Err(e) = self.redraw() {
                    eprintln!("绘制失败：{e}");
                    el.exit();
                }
                return;
            }
            WindowEvent::DroppedFile(path) => ui.desktop.dispatch(Action::Open(path)),
            WindowEvent::CursorMoved { position, .. } => {
                let pos = position.to_logical::<f32>(window.scale_factor());
                ui.pointer_moved(window, (pos.x, pos.y));
                return;
            }
            WindowEvent::Focused(active) => ui.active = active,
            WindowEvent::CursorLeft { .. } => ui.pointer_moved(window, (-1., -1.)),
            WindowEvent::ModifiersChanged(m) => {
                ui.modifiers = m.state();
                return;
            }
            WindowEvent::KeyboardInput { event, .. } if event.state.is_pressed() => ui.key(event),
            WindowEvent::Ime(Ime::Commit(text)) => {
                if let Some(edit) = &mut ui.editor {
                    edit.input.push_str(&text);
                }
            }
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                button: MouseButton::Left,
                ..
            } => {
                if ui.caption_press(window, el) {
                    return;
                }
                if let Some((_, control)) = ui
                    .controls
                    .iter()
                    .rev()
                    .find(|(area, _)| area.contains(ui.pointer))
                {
                    ui.activate(control.clone());
                }
            }
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                button: MouseButton::Right,
                ..
            } if ui.pointer.0 >= ui.sidebar => {
                ui.desktop.dispatch(Action::ToggleMark);
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let amount = match delta {
                    MouseScrollDelta::LineDelta(_, y) => y,
                    MouseScrollDelta::PixelDelta(p) => p.y as f32,
                };
                let lines = if amount > 0. {
                    -3
                } else if amount < 0. {
                    3
                } else {
                    return;
                };
                if ui.pointer.0 < ui.sidebar {
                    ui.list_offset = ui
                        .list_offset
                        .saturating_add_signed(lines)
                        .min(ui.list_extent);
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
            self.reader.desktop.dispatch(Action::Tick);
            if let Some(window) = &self.window {
                window.request_redraw();
            }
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
        settings: false,
        list_offset: 0,
        list_extent: 0,
        sidebar: 0.,
        next_tick: None,
    };
    EventLoop::new()?.run_app(&mut App {
        reader,
        window: None,
        surface: None,
    })?;
    Ok(())
}
