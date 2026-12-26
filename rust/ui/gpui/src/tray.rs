use super::*;
use gpui::{Entity, QuitMode};
use std::{cell::Cell, sync::mpsc};
use txtreader_core::tray::{Event, Indicator};

fn remember_bounds(window: &Window, cx: &App, bounds: Rc<Cell<WindowBounds>>) {
    window.on_window_should_close(cx, move |window, _| {
        bounds.set(window.window_bounds());
        true
    });
}

// Linux GPUI does not implement App::hide. Keep the reader entity alive
// across native window lifetimes, including its history lock and active book.
pub(super) fn install(window: &Window, reader: Entity<Reader>, cx: &mut App) {
    let (tx, rx) = mpsc::channel();
    let mut theme = reader.read(cx).core.preferences().theme;
    let Some(indicator) = Indicator::connect(theme, move |event| {
        let _ = tx.send(event);
    }) else {
        return;
    };
    let indicator = Rc::new(indicator);
    let bounds = Rc::new(Cell::new(window.window_bounds()));
    remember_bounds(window, cx, bounds.clone());
    cx.set_quit_mode(QuitMode::Explicit);
    let icon = indicator.clone();
    cx.observe(&reader, move |reader, cx| {
        let next = reader.read(cx).core.preferences().theme;
        if theme != next {
            theme = next;
            icon.set_theme(theme);
        }
    })
    .detach();
    let host = indicator.clone();
    let model = reader.clone();
    cx.on_window_closed(move |cx, _| {
        model.update(cx, |reader, _| {
            reader.core.flush();
            reader.menu = None;
            reader.ticking = false;
            reader.scrolling = false;
        });
        if !host.available() {
            cx.quit();
        }
    })
    .detach();
    cx.spawn(async move |cx| {
        loop {
            cx.background_executor()
                .timer(Duration::from_millis(100))
                .await;
            for event in rx.try_iter() {
                if matches!(event, Event::Quit) {
                    reader.update(cx, |reader, cx| {
                        reader.core.flush();
                        cx.quit();
                    });
                    return;
                }
                if let Some(handle) = cx.update(|cx| cx.windows().first().copied()) {
                    if matches!(event, Event::Toggle) && indicator.available() {
                        let _ = handle.update(cx, |_, window, _| {
                            bounds.set(window.window_bounds());
                            window.remove_window();
                        });
                    }
                    continue;
                }
                let model = reader.clone();
                let saved = bounds.clone();
                if let Err(err) = cx
                    .open_window(window_options(bounds.get()), move |window, cx| {
                        remember_bounds(window, cx, saved);
                        model.update(cx, |reader, cx| {
                            reader.fullscreen = window.is_fullscreen();
                            reader.focus.focus(window, cx);
                        });
                        model
                    })
                    .await
                {
                    eprintln!("无法恢复阅读窗口：{err}");
                    cx.update(|cx| cx.quit());
                    return;
                }
            }
        }
    })
    .detach();
}
