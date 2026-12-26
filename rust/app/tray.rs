use eframe::egui::{Context, ViewportCommand};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use txtreader_core::{
    theme::Theme,
    tray::{Event, Indicator},
};

pub(super) struct Tray {
    indicator: Indicator,
    hidden: Arc<AtomicBool>,
    exiting: Arc<AtomicBool>,
}

impl Tray {
    pub fn new(ctx: &Context, theme: Theme) -> Option<Self> {
        let hidden = Arc::new(AtomicBool::new(false));
        let exiting = Arc::new(AtomicBool::new(false));
        let hide = hidden.clone();
        let quit = exiting.clone();
        let ctx = ctx.clone();
        let indicator = Indicator::connect_winit(theme, move |event| {
            let visible = match event {
                Event::Quit => {
                    quit.store(true, Ordering::Release);
                    ctx.send_viewport_cmd(ViewportCommand::Visible(true));
                    ctx.send_viewport_cmd(ViewportCommand::Close);
                    return;
                }
                Event::Toggle => hide.fetch_xor(true, Ordering::AcqRel),
                Event::Restore if hide.swap(false, Ordering::AcqRel) => true,
                Event::Restore => return,
            };
            ctx.send_viewport_cmd(ViewportCommand::Visible(visible));
            if visible {
                ctx.send_viewport_cmd(ViewportCommand::Focus);
            }
        })?;
        Some(Self {
            indicator,
            hidden,
            exiting,
        })
    }

    pub fn hide(&self, ctx: &Context) -> bool {
        if !self.indicator.available() || self.exiting.load(Ordering::Acquire) {
            return false;
        }
        self.hidden.store(true, Ordering::Release);
        ctx.send_viewport_cmd(ViewportCommand::Visible(false));
        true
    }

    pub fn set_theme(&self, theme: Theme) {
        self.indicator.set_theme(theme);
    }
}
