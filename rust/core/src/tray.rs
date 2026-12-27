//! Optional Linux StatusNotifierItem. Never hide the last window without a host.
use crate::theme::Theme;
use ksni::{Tray, blocking::TrayMethods};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
    mpsc,
};

#[derive(Debug, Clone, Copy)]
pub enum Event {
    Toggle,
    Restore,
    Quit,
}

struct Item {
    theme: Theme,
    available: Arc<AtomicBool>,
    send: Box<dyn Fn(Event) + Send>,
}

impl Tray for Item {
    fn id(&self) -> String {
        "txtreader".into()
    }
    fn title(&self) -> String {
        "TXTReader".into()
    }
    fn icon_pixmap(&self) -> Vec<ksni::Icon> {
        let mut data = self.theme.app_icon().to_vec();
        for rgba in data.chunks_exact_mut(4) {
            rgba.rotate_right(1);
        }
        vec![ksni::Icon {
            width: 32,
            height: 32,
            data,
        }]
    }
    fn activate(&mut self, _: i32, _: i32, _: Option<String>) {
        (self.send)(Event::Toggle);
    }
    fn menu(&self) -> Vec<ksni::MenuItem<Self>> {
        [("显示或隐藏", Event::Toggle), ("退出", Event::Quit)]
            .into_iter()
            .map(|(label, event)| {
                ksni::menu::StandardItem {
                    label: label.into(),
                    activate: Box::new(move |item: &mut Self, _| (item.send)(event)),
                    ..Default::default()
                }
                .into()
            })
            .collect()
    }
    fn tray_unavailable(&self, _: ksni::Error) -> bool {
        self.available.store(false, Ordering::Release);
        (self.send)(Event::Restore);
        true
    }
    fn tray_available(&self) {
        self.available.store(true, Ordering::Release);
    }
}

pub struct Indicator {
    updates: mpsc::Sender<Theme>,
    available: Arc<AtomicBool>,
}

impl Indicator {
    /// winit 0.30 cannot hide a Wayland surface with Window::set_visible.
    pub fn connect_winit(theme: Theme, send: impl Fn(Event) + Send + 'static) -> Option<Self> {
        if ["WAYLAND_DISPLAY", "WAYLAND_SOCKET"]
            .iter()
            .any(|key| std::env::var_os(key).is_some_and(|v| !v.is_empty()))
        {
            return None;
        }
        Self::connect(theme, send)
    }
    pub fn connect(theme: Theme, send: impl Fn(Event) + Send + 'static) -> Option<Self> {
        let available = Arc::new(AtomicBool::new(true));
        let item = Item {
            theme,
            available: available.clone(),
            send: Box::new(send),
        };
        let (updates, receive) = mpsc::channel();
        let (ready, connected) = mpsc::sync_channel(1);
        // ksni's blocking API enters a Tokio runtime. Dioxus callbacks can
        // already be inside a runtime on the UI thread.
        std::thread::Builder::new()
            .name("reader-tray".into())
            .spawn(move || {
                let Ok(handle) = item.spawn() else { return };
                if ready.send(()).is_ok() {
                    for theme in receive {
                        if handle.update(|item| item.theme = theme).is_none() {
                            break;
                        }
                    }
                }
                handle.shutdown().wait();
            })
            .ok()?;
        connected
            .recv_timeout(std::time::Duration::from_secs(2))
            .ok()?;
        Some(Self { updates, available })
    }
    pub fn available(&self) -> bool {
        self.available.load(Ordering::Acquire)
    }
    pub fn set_theme(&self, theme: Theme) {
        let _ = self.updates.send(theme);
    }
}

#[cfg(feature = "x11")]
pub mod host;
