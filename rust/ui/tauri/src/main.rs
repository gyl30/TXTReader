#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

#[cfg(all(feature = "tray", target_os = "linux"))]
mod tray;

use std::sync::Mutex;
use tauri::{DragDropEvent, Manager, State, WebviewWindow, WindowEvent};
use txtreader_core::theme::{Palette, Theme};
use txtreader_core::{Action, Desktop, Screen, Tab};

type Reader = Mutex<Desktop>;

#[derive(serde::Deserialize)]
enum Request {
    Refresh,
    Open,
    Chapters,
    Marks,
    Matches,
    Recent,
    ClearRecent,
    Item(usize),
    ListPage(i32),
    Sidebar,
    SidebarWidth(f32),
    Chapter(i32),
    Page(i32),
    Lines(i32),
    Jump(f32),
    Search(String),
    NextMatch(bool),
    Mark,
    MarkAt(usize, usize, u64),
    FontFamily(String),
    Delete,
    Rule(String),
    Font(i32),
    Spacing(i32),
    LetterSpacing(i32),
    Width(i32),
    Speed(i32),
    Theme,
    Background,
    Dynamic,
    Fullscreen,
    Auto,
    Tick,
    Resize(f32, f32),
    Key(String, bool, bool),
}

impl Request {
    fn apply(self, reader: &mut Desktop) {
        let action = match self {
            Self::Refresh | Self::Open => return,
            Self::Chapters => Action::Tab(Tab::Chapters),
            Self::Marks => Action::Tab(Tab::Marks),
            Self::Matches => Action::Tab(Tab::Matches),
            Self::Recent => Action::Tab(Tab::Recent),
            Self::ClearRecent => Action::ClearRecent,
            Self::Item(index) => Action::Item(index.min(199)),
            Self::ListPage(n) => Action::ListPage(n.signum()),
            Self::Sidebar => Action::ToggleSidebar,
            Self::SidebarWidth(width) => Action::SidebarWidth(width),
            Self::Chapter(n) => Action::Chapter(n.signum()),
            Self::Page(n) => Action::Page(n.signum()),
            Self::Lines(n) => Action::Lines(n.clamp(-20, 20)),
            Self::Jump(fraction) => Action::Jump(fraction.clamp(0., 1.)),
            Self::Search(s) => Action::Search(s),
            Self::NextMatch(back) => Action::NextMatch(back),
            Self::Mark => Action::ToggleMark,
            Self::MarkAt(start, end, revision) => Action::ToggleMarkAt {
                line: start..end,
                revision,
            },
            Self::FontFamily(name) => Action::FontFamily(name),
            Self::Delete => Action::DeleteMark,
            Self::Rule(s) => Action::Rule(s),
            Self::Font(n) => Action::Font(n.signum()),
            Self::Spacing(n) => Action::Spacing(n.signum()),
            Self::LetterSpacing(n) => Action::LetterSpacing(n.signum()),
            Self::Width(n) => Action::Width(n.signum()),
            Self::Speed(n) => Action::Speed(n.signum()),
            Self::Theme => Action::Theme,
            Self::Background => Action::Background,
            Self::Dynamic => Action::Dynamic,
            Self::Fullscreen => Action::Fullscreen,
            Self::Auto => Action::Auto,
            Self::Tick => Action::Tick,
            Self::Resize(w, h) => Action::Resize {
                width: w.clamp(1., 16384.),
                height: h.clamp(1., 16384.),
            },
            Self::Key(key, ctrl, shift) => {
                reader.key(&key, ctrl, shift);
                return;
            }
        };
        reader.dispatch(action);
    }
}

#[derive(serde::Serialize)]
struct View {
    #[serde(flatten)]
    screen: Screen,
    mark_label: &'static str,
    clear_label: String,
    palette: &'static Palette,
    theme_name: &'static str,
    line_height: f32,
    paragraph_gap: f32,
    heading_space: f32,
}

#[tauri::command]
fn app_icon(window: tauri::Window, theme: Theme) -> String {
    let _ = window.set_icon(tauri::image::Image::new(theme.app_icon(), 32, 32));
    #[cfg(all(feature = "tray", target_os = "linux"))]
    tray::update_theme(&window, theme);
    theme.app_icon_svg()
}

#[derive(serde::Deserialize)]
enum WindowAction {
    Drag,
    Resize(tauri_runtime::ResizeDirection),
    Minimize,
    Maximize,
    Close,
}

#[tauri::command]
fn window_action(window: tauri::Window, action: WindowAction) -> Result<(), String> {
    match action {
        WindowAction::Drag => window.start_dragging(),
        WindowAction::Resize(direction) => window.start_resize_dragging(direction),
        WindowAction::Minimize => window.minimize(),
        WindowAction::Maximize => window.is_maximized().and_then(|maximized| {
            if maximized {
                window.unmaximize()
            } else {
                window.maximize()
            }
        }),
        WindowAction::Close => window.close(),
    }
    .map_err(|e| e.to_string())
}

#[tauri::command]
fn report_visible(state: State<'_, Reader>, revision: u64, end: usize) -> bool {
    state.lock().is_ok_and(|reader| {
        reader.report_visible(revision, end);
        reader.needs_reflow()
    })
}

#[tauri::command]
fn update(
    window: WebviewWindow,
    state: State<'_, Reader>,
    request: Request,
    known: Option<[u64; 2]>,
) -> Result<View, String> {
    // A native dialog may pump window events. Keep the reader unlocked until it closes.
    let file = if matches!(request, Request::Open) {
        rfd::FileDialog::new().pick_file()
    } else {
        None
    };
    let mut reader = state.lock().map_err(|_| "阅读器状态不可用")?;
    if let Some(path) = file {
        reader.dispatch(Action::Open(path));
    } else {
        request.apply(&mut reader);
    }
    let mut screen = reader.screen();
    drop(reader);
    // 前端按顺序应用快照。只传回浏览器还未渲染的正文和列表。
    if let Some([body, items]) = known {
        if body == screen.body_revision {
            screen.body.clear();
            screen.highlights.clear();
        }
        if items == screen.items_revision {
            screen.items = Default::default();
        }
    }
    window.set_title(&screen.title).map_err(|e| e.to_string())?;
    if window.is_fullscreen().map_err(|e| e.to_string())? != screen.fullscreen {
        window
            .set_fullscreen(screen.fullscreen)
            .map_err(|e| e.to_string())?;
    }
    Ok(View {
        mark_label: screen.mark_label(),
        clear_label: screen.clear_label(),
        palette: screen.theme.palette(),
        theme_name: screen.theme.name(),
        line_height: screen.line_height(),
        paragraph_gap: screen.paragraph_gap(),
        heading_space: screen.heading_space(),
        screen,
    })
}

fn main() {
    let builder = tauri::Builder::default().manage(Mutex::new(Desktop::new()));
    #[cfg(all(feature = "tray", target_os = "linux"))]
    let builder = builder.setup(|app| {
        tray::setup(app);
        Ok(())
    });
    builder
        .invoke_handler(tauri::generate_handler![
            update,
            report_visible,
            window_action,
            app_icon
        ])
        .on_window_event(|window, event| {
            if matches!(event, WindowEvent::CloseRequested { .. })
                && let Ok(mut reader) = window.state::<Reader>().lock()
            {
                reader.flush();
            }
            #[cfg(all(feature = "tray", target_os = "linux"))]
            if let WindowEvent::CloseRequested { api, .. } = event
                && tray::available(window.app_handle())
                && window.hide().is_ok()
            {
                api.prevent_close();
            }
            if let WindowEvent::DragDrop(DragDropEvent::Drop { paths, .. }) = event
                && let Some(path) = paths.first()
                && let Ok(mut reader) = window.state::<Reader>().lock()
            {
                reader.dispatch(Action::DropFile(path.clone()));
                drop(reader);
                if let Some(webview) = window.get_webview_window("main") {
                    let _ = webview.eval("window.refresh?.()");
                }
            }
        })
        .run(tauri::generate_context!())
        .expect("无法启动 TXTReader");
}
