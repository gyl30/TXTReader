use super::{App, AppTheme, color};
use makepad_widgets::*;
use txtreader_core::{Screen, theme::CaptionButton::*};
use x11rb::{
    connection::Connection,
    protocol::xproto::{ClientMessageEvent, ConnectionExt, EventMask, PropMode},
    wrapper::ConnectionExt as _,
};

fn decorate(window: u32) -> Result<(), Box<dyn std::error::Error>> {
    let (conn, _) = x11rb::connect(None)?;
    let motif = conn.intern_atom(false, b"_MOTIF_WM_HINTS")?.reply()?.atom;
    conn.change_property32(PropMode::REPLACE, window, motif, motif, &[2, 0, 0, 0, 0])?
        .check()?;
    Ok(())
}

fn set_title(window: u32, title: &str) -> Result<(), Box<dyn std::error::Error>> {
    let (conn, _) = x11rb::connect(None)?;
    let name = conn.intern_atom(false, b"_NET_WM_NAME")?;
    let utf8 = conn.intern_atom(false, b"UTF8_STRING")?;
    conn.change_property8(
        PropMode::REPLACE,
        window,
        name.reply()?.atom,
        utf8.reply()?.atom,
        title.as_bytes(),
    )?
    .check()?;
    Ok(())
}

fn toggle_maximized(window: u32) -> Result<(), Box<dyn std::error::Error>> {
    let (conn, screen) = x11rb::connect(None)?;
    let root = conn.setup().roots[screen].root;
    let state = conn.intern_atom(false, b"_NET_WM_STATE")?;
    let h = conn.intern_atom(false, b"_NET_WM_STATE_MAXIMIZED_HORZ")?;
    let v = conn.intern_atom(false, b"_NET_WM_STATE_MAXIMIZED_VERT")?;
    let event = ClientMessageEvent::new(
        32,
        window,
        state.reply()?.atom,
        [2, h.reply()?.atom, v.reply()?.atom, 1, 0],
    );
    conn.send_event(
        false,
        root,
        EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY,
        event,
    )?
    .check()?;
    Ok(())
}

impl App {
    pub(super) fn attach_chrome(&mut self, cx: &mut Cx, xid: u32) {
        if self.chrome.is_some() {
            return;
        }
        match decorate(xid) {
            Ok(()) => {
                self.chrome = Some(Ok(xid));
                if let Some(s) = self.snapshot.as_ref() {
                    self.sync_title(&s.title);
                    self.update_caption(cx, s);
                }
            }
            Err(error) => {
                self.chrome = Some(Err(()));
                eprintln!("使用系统标题栏，{error}");
            }
        }
    }

    pub(super) fn sync_title(&self, title: &str) {
        if let Some(Ok(window)) = self.chrome
            && let Err(err) = set_title(window, title)
        {
            eprintln!("无法设置窗口标题，{err}");
        }
    }

    pub(super) fn update_caption(&self, cx: &mut Cx, s: &Screen) {
        if !matches!(self.chrome, Some(Ok(_))) {
            return;
        }
        let bar = self.ui.view(id!(titlebar));
        bar.set_visible(cx, !s.fullscreen);
        if s.fullscreen {
            return;
        }
        let palette = s.theme.reader_palette(s.paper, s.ink);
        let layout = s.theme.caption(self.toolbar_width as f32);
        let stops = s.theme.title_stops(!self.inactive);
        let top = color(stops.first().map_or(palette.title, |p| p.1));
        let mid = color(stops.get(1).map_or(palette.title, |p| p.1));
        let bottom = color(stops.last().map_or(palette.title, |p| p.1));
        let ink = color(palette.title_text);
        let height = layout.height as f64;
        let mac = s.theme == AppTheme::MacOs;
        let xp = s.theme == AppTheme::Xp;
        let left = if mac { 80.0 } else { 12.0 };
        let right = if mac { 80.0 } else { 146.0 };
        let align = if mac { 0.5 } else { 0.0 };
        bar.apply_over(
            cx,
            live! {height:(height), draw_bg:{color:(top),middle:(mid),bottom:(bottom)}},
        );
        let title = self.ui.label(id!(book_title));
        title.set_text(cx, &s.title);
        self.ui.view(id!(title_space)).apply_over(
            cx,
            live! {padding:{left:(left),right:(right)},align:{x:(align),y:0.5}},
        );
        title.apply_over(cx, live! {draw_text:{color:(ink)}});
        for (button, x) in layout.buttons {
            let (id, glyph) = match button {
                Close => (id!(quit_btn), "×"),
                Minimize => (id!(min_btn), "−"),
                Maximize => (id!(max_btn), "□"),
            };
            let w = layout.button_width;
            let h = layout.button_height;
            let position = dvec2(
                (x + (layout.button_width - w) / 2.) as f64,
                ((layout.height - h) / 2.) as f64,
            );
            let background = color(if mac {
                button.light()
            } else if xp {
                if button == Close { 0xd5380f } else { 0x276ee8 }
            } else {
                palette.title
            });
            let hover = color(if button == Close {
                0xe74d42
            } else if xp {
                0x3d91ff
            } else {
                palette.hover
            });
            let radius = if mac {
                7.
            } else if xp {
                4.
            } else {
                0.
            };
            let traffic = if mac { 1. } else { 0. };
            let border = if xp { 1. } else { 0. };
            let control = self.ui.button(id);
            control.set_text(cx, if mac { "" } else { glyph });
            control.apply_over(cx,live!{
                width:(w),height:(h),abs_pos:(position)
                draw_bg:{traffic:(traffic),color:(background),color_down:(hover),color_hover:(hover),color_focus:(background),
                    border_radius:(radius),border_size:(border),border_color_1:(ink),border_color_2:(ink)}
                draw_text:{color:(ink),color_hover:(ink),color_focus:(ink),color_down:(ink)}
            });
        }
    }

    pub(super) fn chrome_event(&mut self, cx: &mut Cx, event: &Event) {
        let Some(Ok(xid)) = self.chrome else {
            return;
        };
        let Some(s) = self.snapshot.as_ref() else {
            return;
        };
        match event {
            Event::AppGotFocus | Event::AppLostFocus => {
                self.inactive = matches!(event, Event::AppLostFocus);
                self.update_caption(cx, s);
                self.ui.redraw(cx);
            }
            // Makepad 1.0 queries using the previous position, then sends the current
            // motion before checking the response. Hit-test the latter.
            Event::WindowDragQuery(e) => self.drag_response = Some(e.response.clone()),
            Event::MouseMove(e) if !s.fullscreen => {
                let Some(response) = self.drag_response.take() else {
                    return;
                };
                let bar = s.theme.caption(self.toolbar_width as f32);
                if e.abs.y < bar.height as f64
                    && !bar
                        .buttons
                        .iter()
                        .any(|(_, x)| (*x..*x + bar.button_width).contains(&(e.abs.x as f32)))
                {
                    response.set(WindowDragQueryResponse::Caption);
                }
            }
            Event::Actions(a) if !s.fullscreen => {
                use makepad_platform::{CxOsOp, CxWindowPool};
                if self.ui.button(id!(quit_btn)).clicked(a) {
                    cx.push_unique_platform_op(CxOsOp::CloseWindow(CxWindowPool::id_zero()));
                } else if self.ui.button(id!(min_btn)).clicked(a) {
                    cx.push_unique_platform_op(CxOsOp::MinimizeWindow(CxWindowPool::id_zero()));
                } else if self.ui.button(id!(max_btn)).clicked(a)
                    && let Err(error) = toggle_maximized(xid)
                {
                    eprintln!("调整窗口失败，{error}");
                }
            }
            _ => {}
        }
    }
}
