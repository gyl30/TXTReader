use super::*;
use txtreader_core::tray::{Event, Indicator};

pub(super) fn setup(app: &tauri::App) {
    let theme = app
        .state::<Reader>()
        .lock()
        .map(|reader| reader.preferences().theme)
        .unwrap_or_default();
    let handle = app.handle().clone();
    if let Some(indicator) = Indicator::connect(theme, move |event| {
        let app = handle.clone();
        let _ = handle.run_on_main_thread(move || {
            let Some(window) = app.get_webview_window("main") else {
                return;
            };
            match event {
                Event::Quit => {
                    if let Ok(mut reader) = app.state::<Reader>().lock() {
                        reader.flush();
                    }
                    // Destroy bypasses the close-to-tray handler.
                    if window.destroy().is_err() {
                        app.exit(0);
                    }
                }
                Event::Toggle if matches!(window.is_visible(), Ok(true)) && available(&app) => {
                    let _ = window.hide();
                }
                _ if matches!(window.is_visible(), Ok(false)) => {
                    let _ = window.show();
                    let _ = window.unminimize();
                    let _ = window.set_focus();
                }
                _ => {}
            }
        });
    }) {
        app.manage(Mutex::new(indicator));
    }
}
pub(super) fn available(app: &tauri::AppHandle) -> bool {
    app.try_state::<Mutex<Indicator>>()
        .is_some_and(|state| state.lock().is_ok_and(|tray| tray.available()))
}
pub(super) fn update_theme(window: &tauri::Window, theme: Theme) {
    if let Some(state) = window.try_state::<Mutex<Indicator>>()
        && let Ok(tray) = state.lock()
    {
        tray.set_theme(theme);
    }
}
