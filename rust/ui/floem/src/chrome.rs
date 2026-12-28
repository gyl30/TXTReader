use super::*;
use floem::{
    peniko::{Brush, Gradient},
    style::CursorStyle,
    views::stack_from_iter,
    window::ResizeDirection,
};
use txtreader_core::theme::{CaptionButton, Theme};

// floem-winit 0.29 exposes global coordinates only for X11. On Wayland
// the numeric window ID is a surface pointer, not a usable XID.
#[cfg(target_os = "linux")]
pub(super) fn xid(window: floem::window::WindowId) -> Option<u32> {
    window.position_of_content_on_screen()?;
    u32::try_from(u64::from(window)).ok()
}

impl Model {
    fn minimize(self) {
        #[cfg(target_os = "linux")]
        if let Some(id) = self.page.window_id().and_then(xid) {
            if let Err(error) = txtreader_core::x11::minimize(id) {
                eprintln!("最小化失败，{error}");
            }
            return;
        }
        action::minimize_window();
    }

    pub(super) fn caption(self) -> impl View {
        let s = self.screen;
        dyn_container(
            move || s.with(|a| a.theme),
            move |theme| {
                let bar = theme.caption(0.);
                let mac = theme == Theme::MacOs;
                let xp = theme == Theme::Xp;
                let buttons = stack_from_iter(bar.buttons.map(|(button, x)| {
                    let close = button == CaptionButton::Close;
                    let glyph = match button {
                        CaptionButton::Close => "×",
                        CaptionButton::Minimize => "−",
                        CaptionButton::Maximize => "□",
                    };
                    container(text(if mac { "" } else { glyph }))
                        .style(move |st| {
                            let p = s.with(|a| a.theme.reader_palette(a.paper, a.ink));
                            let fill = if mac {
                                button.light()
                            } else if xp {
                                if close { 0xd9572f } else { 0x3a72e6 }
                            } else {
                                p.title
                            };
                            st.absolute()
                                .apply_if(mac, |st| st.inset_left(x + 3.))
                                .apply_if(!mac, |st| st.inset_right(-x - bar.button_width))
                                .width(if mac { 14. } else { bar.button_width })
                                .height(if mac { 14. } else { bar.button_height })
                                .background(color(fill))
                                .color(color(p.title_text))
                                .font_size(16)
                                .justify_center()
                                .items_center()
                                .border(if mac || xp { 1 } else { 0 })
                                .border_color(color(if xp { 0xffffff } else { p.border }))
                                .border_radius(if mac {
                                    7
                                } else if xp {
                                    3
                                } else {
                                    0
                                })
                                .hover(|st| {
                                    st.apply_if(!mac, |st| {
                                        if close {
                                            st.background(color(0xd43c31)).color(color(0xffffff))
                                        } else {
                                            st.background(color(p.hover)).color(color(p.text))
                                        }
                                    })
                                })
                        })
                        .on_event_stop(EventListener::PointerDown, |_| {})
                        .on_click_stop(move |_| match button {
                            CaptionButton::Close => {
                                self.core.update(Desktop::flush);
                                if let Some(id) = self.page.window_id() {
                                    floem::window::close_window(id);
                                }
                            }
                            CaptionButton::Minimize => self.minimize(),
                            CaptionButton::Maximize => action::toggle_window_maximized(),
                        })
                }))
                .style(move |st| st.absolute().size_full().items_center());
                stack((
                    container(
                        label(move || s.with(|a| a.title.clone())).style(|st| st.text_ellipsis()),
                    )
                    .style(move |st| {
                        st.width_full()
                            .padding_left(if mac { 80 } else { 12 })
                            .padding_right(if mac { 80 } else { 145 })
                            .font_size(14)
                            .apply_if(mac, |st| st.justify_center().items_center())
                            .text_ellipsis()
                    }),
                    buttons,
                ))
                .style(move |st| {
                    let p = s.with(|a| a.theme.reader_palette(a.paper, a.ink));
                    let stops: Vec<_> = theme
                        .title_stops(true)
                        .iter()
                        .map(|&(stop, rgb)| (stop, color(rgb)))
                        .collect();
                    let background: Brush = if stops.is_empty() {
                        color(p.title).into()
                    } else {
                        Gradient::new_linear((0., 0.), (0., f64::from(bar.height)))
                            .with_stops(stops.as_slice())
                            .into()
                    };
                    st.width_full()
                        .height(bar.height)
                        .items_center()
                        .background(background)
                        .color(color(p.title_text))
                })
                .on_event_stop(EventListener::PointerDown, |_| action::drag_window())
                .on_event_stop(EventListener::DoubleClick, |_| {
                    action::toggle_window_maximized()
                })
            },
        )
        .style(move |st| {
            st.width_full()
                .flex_shrink(0_f32)
                .apply_if(!self.chrome(), |st| st.hide())
        })
    }

    pub(super) fn edge(self, edge: ResizeDirection) -> impl View {
        use ResizeDirection::*;
        let cursor = match edge {
            North => CursorStyle::NResize,
            South => CursorStyle::SResize,
            East => CursorStyle::EResize,
            West => CursorStyle::WResize,
            NorthEast => CursorStyle::NeResize,
            NorthWest => CursorStyle::NwResize,
            SouthEast => CursorStyle::SeResize,
            SouthWest => CursorStyle::SwResize,
        };
        empty()
            .style(move |st| {
                let inset = -self
                    .screen
                    .with(|s| f32::from(s.theme.palette().frame_width));
                let top = matches!(edge, North | NorthEast | NorthWest);
                let left = matches!(edge, West | NorthWest | SouthWest);
                st.absolute()
                    .cursor(cursor)
                    .apply_if(!self.chrome(), |st| st.hide())
                    .apply_if(top, |st| st.inset_top(inset))
                    .apply_if(!top, |st| st.inset_bottom(inset))
                    .apply_if(left, |st| st.inset_left(inset))
                    .apply_if(!left, |st| st.inset_right(inset))
                    .width(4)
                    .height(4)
                    .apply_if(matches!(edge, North | South), |st| st.width_full())
                    .apply_if(matches!(edge, West | East), |st| st.height_full())
            })
            .on_event_stop(EventListener::PointerDown, move |_| {
                action::drag_resize_window(edge)
            })
    }
}
