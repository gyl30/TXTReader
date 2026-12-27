use dioxus::{
    desktop::{self, WindowCloseBehaviour},
    prelude::*,
};
use futures_channel::mpsc;
use futures_util::StreamExt;
use gtk::glib;
use std::{cell::Cell, rc::Rc};
use txtreader_core::{
    Desktop,
    theme::Theme,
    tray::{Event, Indicator},
};

struct Tray {
    indicator: Indicator,
    exiting: Cell<bool>,
}

pub(super) fn use_tray(mut doc: Signal<Desktop>, theme: Theme) {
    let tray = use_hook(move || {
        let (tx, mut events) = mpsc::unbounded();
        let indicator = Indicator::connect(theme, move |event| {
            let _ = tx.unbounded_send(event);
        })?;
        let tray = Rc::new(Tray {
            indicator,
            exiting: Cell::new(false),
        });
        let window = desktop::window();
        let weak = Rc::downgrade(&tray);
        // 窗口隐藏后 WebView 会暂停绘制，托盘操作由 GTK 主循环直接唤醒。
        glib::MainContext::default().spawn_local(async move {
            while let Some(event) = events.next().await {
                let Some(tray) = weak.upgrade() else { break };
                match event {
                    Event::Quit => {
                        doc.write().flush();
                        tray.exiting.set(true);
                        window.set_close_behavior(WindowCloseBehaviour::WindowCloses);
                        window.close();
                        break;
                    }
                    Event::Toggle if window.is_visible() && tray.indicator.available() => {
                        doc.write().flush();
                        window.set_visible(false);
                    }
                    _ if !window.is_visible() => {
                        window.set_visible(true);
                        window.set_minimized(false);
                        window.set_focus();
                    }
                    _ => {}
                }
            }
        });
        Some(tray)
    });

    // Dioxus sends both the native and custom close buttons through its
    // event loop. Set the policy before it processes each close request.
    let policy = tray.clone();
    desktop::use_wry_event_handler(move |_, _| {
        let Some(tray) = &policy else { return };
        let window = desktop::window();
        window.set_close_behavior(if !tray.exiting.get() && tray.indicator.available() {
            WindowCloseBehaviour::WindowHides
        } else {
            WindowCloseBehaviour::WindowCloses
        });
    });
    use_effect(use_reactive((&theme,), move |(theme,)| {
        if let Some(tray) = &tray {
            tray.indicator.set_theme(theme);
        }
    }));
}
