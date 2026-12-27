use dioxus::{
    desktop::{self, WindowCloseBehaviour},
    prelude::*,
};
use std::{cell::Cell, rc::Rc, sync::mpsc};
use txtreader_core::{
    Desktop,
    theme::Theme,
    tray::{Event, Indicator},
};

struct Tray {
    indicator: Indicator,
    events: mpsc::Receiver<Event>,
    exiting: Cell<bool>,
}

pub(super) fn use_tray(mut doc: Signal<Desktop>, theme: Theme) {
    let tray = use_hook(move || {
        let (tx, events) = mpsc::channel();
        let wake = dioxus::core::schedule_update();
        Indicator::connect(theme, move |event| {
            if tx.send(event).is_ok() {
                wake();
            }
        })
        .map(|indicator| {
            Rc::new(Tray {
                indicator,
                events,
                exiting: Cell::new(false),
            })
        })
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
        for event in tray.events.try_iter() {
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
    use_effect(use_reactive((&theme,), move |(theme,)| {
        if let Some(tray) = &tray {
            tray.indicator.set_theme(theme);
        }
    }));
}
