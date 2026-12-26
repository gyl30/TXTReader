use super::color;
use floem::{
    peniko::{Brush, Gradient},
    style::Style,
    views::{ButtonClass, TextInputClass},
};
use txtreader_core::theme::Theme;

fn gradient(top: u32, bottom: u32) -> Brush {
    Gradient::new_linear((0., 0.), (0., 30.))
        .with_stops([color(top), color(bottom)])
        .into()
}

pub fn button(st: Style, mode: Theme, primary: bool) -> Style {
    let p = mode.palette();
    let (bg, edge, ink, radius) = match mode {
        Theme::Xp => (
            gradient(0xffffff, 0xe0dcd0),
            if primary { 0xe5971e } else { 0x003c74 },
            p.text,
            3,
        ),
        Theme::MacOs if primary => (gradient(0xd3e6fa, 0x7fb4ee), 0x44679b, p.text, 5),
        Theme::MacOs => (gradient(0xffffff, 0xe9e9e9), 0x8e8e8e, p.text, 5),
        _ if primary => (color(p.accent).into(), p.accent, p.accent_text, 5),
        _ => (color(p.base).into(), p.border, p.text, 5),
    };
    st.background(bg)
        .color(color(ink))
        .border(1)
        .border_radius(radius)
        .border_color(color(edge))
        .padding_horiz(8)
        .padding_vert(4)
        .hover(|st| {
            st.color(color(p.text))
                .background(color(p.hover))
                .border_color(color(if mode == Theme::Xp {
                    0xe5971e
                } else {
                    p.accent
                }))
        })
        .active(|st| st.background(color(p.selected)).color(color(p.text)))
        .focus(|st| st.border_color(color(p.accent)))
        .disabled(|st| st.color(color(p.muted)).background(color(p.window)))
}

pub fn toolbar(st: Style, mode: Theme) -> Style {
    let brush = match mode {
        Theme::Xp => gradient(0xfaf9f5, 0xe3dfcb),
        Theme::MacOs => gradient(0xcdcdcd, 0xb4b4b4),
        _ => color(mode.palette().window).into(),
    };
    st.width_full().padding(4).background(brush)
}

pub fn window(st: Style, mode: Theme, show: bool) -> Style {
    let p = mode.palette();
    let radius = match mode {
        Theme::Xp => 0,
        Theme::MacOs => 14,
        _ => 5,
    };
    st.background(color(p.window))
        .color(color(p.text))
        .apply_if(show, |st| {
            st.border(p.frame_width as f64).border_color(color(p.frame))
        })
        .class(ButtonClass, |st| button(st, mode, false))
        .class(TextInputClass, |st| {
            st.background(color(p.base))
                .color(color(p.text))
                .border_radius(radius)
                .border_color(color(p.border))
                .focus(|st| st.border_color(color(p.accent)))
        })
}

pub fn item(st: Style, mode: Theme, selected: bool) -> Style {
    let p = mode.palette();
    if selected {
        let brush = if mode == Theme::MacOs {
            gradient(0x4a83cb, 0x2459a8)
        } else {
            color(p.accent).into()
        };
        st.background(brush).color(color(p.accent_text))
    } else {
        st.color(color(if mode == Theme::Xp { 0x1c4ba0 } else { p.text }))
            .hover(|st| st.background(color(p.hover)))
    }
}
