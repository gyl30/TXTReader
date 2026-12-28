use super::*;
use txtreader_core::theme::CaptionButton;
use xilem::{
    masonry::properties::{Background, types::Gradient},
    view::FlexSpacer,
};

pub(super) fn caption(s: &Screen, c: Controls) -> impl WidgetView<State> + use<> {
    let p = c.1;
    let bar = s.theme.caption(0.);
    let mac = s.theme == Theme::MacOs;
    let xp = s.theme == Theme::Xp;
    let stops: Vec<_> = s
        .theme
        .title_stops(true)
        .iter()
        .map(|&(stop, rgb)| (stop, color(rgb)))
        .collect();
    let bg = if stops.is_empty() {
        Background::Color(color(p.title))
    } else {
        Background::Gradient(
            Gradient::new_linear(std::f64::consts::PI).with_stops(stops.as_slice()),
        )
    };
    let buttons = bar
        .buttons
        .into_iter()
        .map(|(kind, _)| {
            let glyph = match kind {
                CaptionButton::Close => "×",
                CaptionButton::Minimize => "−",
                CaptionButton::Maximize => "□",
            };
            let fill = if mac {
                kind.light()
            } else if xp {
                if kind == CaptionButton::Close {
                    0xd9572f
                } else {
                    0x3a72e6
                }
            } else {
                p.title
            };
            let button = button(
                label(if mac { "" } else { glyph })
                    .text_size(15.)
                    .color(color(p.title_text)),
                move |s: &mut State| s.events.caption(kind),
            )
            .padding(0.)
            .border_width(if mac || xp { 1. } else { 0. })
            .border_color(color(if xp { 0xffffff } else { p.border }))
            .corner_radius(if mac {
                7.
            } else if xp {
                3.
            } else {
                0.
            })
            .background_color(color(fill))
            .active_background_color(color(p.hover))
            .hovered_border_color(color(p.accent));
            sized_box(button)
                .width(if mac {
                    14.px()
                } else {
                    f64::from(bar.button_width).px()
                })
                .height(if mac {
                    14.px()
                } else {
                    f64::from(bar.button_height).px()
                })
        })
        .collect::<Vec<_>>();
    let title = sized_box(
        label(s.title.clone())
            .text_size(14.)
            .text_alignment(if mac {
                xilem::TextAlign::Center
            } else {
                xilem::TextAlign::Start
            })
            .color(color(p.title_text))
            .prop(LineBreaking::Clip),
    )
    .expand_width()
    .flex(1.);
    let buttons = flex_row(buttons).gap(if mac {
        7.px()
    } else if xp {
        2.px()
    } else {
        0.px()
    });
    let row = if mac {
        xilem::core::one_of::OneOf2::A(
            flex_row((buttons, title, FlexSpacer::Fixed(56.px()))).gap(0.px()),
        )
    } else {
        xilem::core::one_of::OneOf2::B(
            flex_row((FlexSpacer::Fixed(8.px()), title, buttons)).gap(0.px()),
        )
    };
    sized_box(row)
        .expand_width()
        .height(f64::from(bar.height).px())
        .padding(Padding::horizontal(if mac { 8. } else { 0. }))
        .background(bg)
}
