use super::*;
use gpui::{CursorStyle::*, ResizeEdge::*};
use txtreader_core::theme::CaptionButton::*;

pub(super) fn caption(s: &Screen, width: f32, window: &Window) -> Div {
    let p = s.theme.reader_palette(s.paper, s.ink);
    let layout = s.theme.caption(width);
    let mac = s.theme == Theme::MacOs;
    let xp = s.theme == Theme::Xp;
    let mut bar = div()
        .relative()
        .flex_none()
        .w_full()
        .h(px(layout.height))
        .bg(rgb(p.title))
        .on_mouse_down(MouseButton::Left, |e, window, _| {
            if e.click_count == 2 {
                window.zoom_window();
            } else {
                window.start_window_move();
            }
        });
    for pair in s.theme.title_stops(window.is_window_active()).windows(2) {
        let [(start, top), (end, bottom)] = [pair[0], pair[1]];
        bar = bar.child(
            div()
                .absolute()
                .w_full()
                .top(px(start * layout.height))
                .bottom(px((1. - end) * layout.height))
                .bg(gradient(top, bottom)),
        );
    }
    let title = s
        .title
        .trim_end_matches(" · TXTReader")
        .trim_end_matches(".txt")
        .to_owned();
    bar = bar.child(
        div()
            .absolute()
            .h_full()
            .left(px(if mac { 80. } else { 12. }))
            .right(px(if mac { 80. } else { 146. }))
            .flex()
            .items_center()
            .when(mac, |v| v.justify_center())
            .text_color(rgb(p.title_text))
            .child(div().truncate().child(title)),
    );
    for (button, x) in layout.buttons {
        let (label, glyph) = match button {
            Close => ("关闭", "×"),
            Minimize => ("最小化", "−"),
            Maximize => (
                "最大化或还原",
                if window.is_maximized() { "❐" } else { "□" },
            ),
        };
        let mut icon = div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .text_color(rgb(p.title_text))
            .text_size(px(16.));
        if mac {
            icon = icon
                .size(px(14.))
                .rounded_full()
                .bg(rgb(button.light()))
                .border_1()
                .border_color(rgb(0x999999));
        } else {
            icon = icon
                .child(glyph)
                .when(xp, |v| {
                    v.rounded(px(4.)).border_1().border_color(rgb(0xffffff)).bg(
                        if button == Close {
                            gradient(0xff9162, 0xc12e07)
                        } else {
                            gradient(0x5ba4fc, 0x0644cd)
                        },
                    )
                })
                .hover(move |v| {
                    if button == Close {
                        v.bg(rgb(0xce372b)).text_color(rgb(0xffffff))
                    } else {
                        v.bg(rgb(p.hover)).text_color(rgb(p.text))
                    }
                });
        }
        bar = bar.child(
            div()
                .absolute()
                .id(label)
                .role(gpui::Role::Button)
                .aria_label(label)
                .left(px(x))
                .top(px((layout.height - layout.button_height) / 2.))
                .w(px(layout.button_width))
                .h(px(layout.button_height))
                .flex()
                .items_center()
                .justify_center()
                .child(icon)
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(move |_, window, _| match button {
                    Close => window.remove_window(),
                    Minimize => window.minimize_window(),
                    Maximize => window.zoom_window(),
                }),
        );
    }
    bar
}

pub(super) fn handles(width: f32, height: f32, border: f32) -> impl IntoIterator<Item = Div> {
    let grip = 5.;
    let right = width - grip;
    let bottom = height - grip;
    [
        (Top, ResizeUpDown, grip, 0., right - grip, grip),
        (Bottom, ResizeUpDown, grip, bottom, right - grip, grip),
        (Left, ResizeLeftRight, 0., grip, grip, bottom - grip),
        (Right, ResizeLeftRight, right, grip, grip, bottom - grip),
        (TopLeft, ResizeUpLeftDownRight, 0., 0., grip, grip),
        (
            BottomRight,
            ResizeUpLeftDownRight,
            right,
            bottom,
            grip,
            grip,
        ),
        (TopRight, ResizeUpRightDownLeft, right, 0., grip, grip),
        (BottomLeft, ResizeUpRightDownLeft, 0., bottom, grip, grip),
    ]
    .into_iter()
    .map(move |(edge, cursor, x, y, w, h)| {
        div()
            .absolute()
            .occlude()
            .left(px(x - border))
            .top(px(y - border))
            .w(px(w))
            .h(px(h))
            .cursor(cursor)
            .on_mouse_down(MouseButton::Left, move |_, window, _| {
                window.start_window_resize(edge)
            })
    })
}
