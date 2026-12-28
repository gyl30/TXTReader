use super::rgb;
use iced::{
    Background, Border, Theme, gradient,
    theme::Palette,
    widget::{button, container, text_input},
};
use txtreader_core::theme::Theme as Mode;

#[derive(Clone, Copy)]
pub struct Skin(pub Mode, pub txtreader_core::theme::Palette);

impl From<&txtreader_core::Screen> for Skin {
    fn from(s: &txtreader_core::Screen) -> Self {
        Self(s.theme, s.theme.reader_palette(s.paper, s.ink))
    }
}

pub(super) fn gradient(stops: &[(f32, u32)]) -> Background {
    stops
        .iter()
        .fold(
            gradient::Linear::new(std::f32::consts::PI),
            |g, (pos, color)| g.add_stop(*pos, rgb(*color)),
        )
        .into()
}

impl Skin {
    pub fn theme(self) -> Theme {
        let p = self.1;
        Theme::custom(
            self.0.name(),
            Palette {
                background: rgb(p.window),
                text: rgb(p.text),
                primary: rgb(p.accent),
                ..if self.0 == Mode::Dark {
                    Palette::DARK
                } else {
                    Palette::LIGHT
                }
            },
        )
    }
    pub fn frame(self) -> container::Style {
        let p = self.1;
        container::Style {
            background: Some(rgb(p.window).into()),
            border: Border::default()
                .width(p.frame_width as f32)
                .color(rgb(p.frame)),
            ..Default::default()
        }
    }

    pub fn toolbar(self) -> container::Style {
        let p = self.1;
        let fill = match self.0 {
            Mode::Xp => gradient(&[(0., 0xfaf9f5), (0.5, 0xf0eee1), (1., 0xe3dfcb)]),
            Mode::MacOs => gradient(&[(0., 0xcdcdcd), (1., 0xb4b4b4)]),
            _ => rgb(p.window).into(),
        };
        container::background(fill)
    }

    pub fn input(self, state: text_input::Status) -> text_input::Style {
        let p = self.1;
        let focused = matches!(state, text_input::Status::Focused { .. });
        let radius = match self.0 {
            Mode::Xp => 0.,
            Mode::MacOs => 15.,
            _ => 5.,
        };
        text_input::Style {
            background: rgb(p.base).into(),
            border: Border::default()
                .width(1)
                .rounded(radius)
                .color(rgb(if focused { p.accent } else { p.border })),
            icon: rgb(p.muted),
            placeholder: rgb(p.muted),
            value: rgb(p.text),
            selection: rgb(p.selected),
        }
    }
    pub fn button(self, primary: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
        move |_, status| {
            let p = self.1;
            let over = matches!(status, button::Status::Hovered | button::Status::Pressed);
            let (fill, text, edge, radius) = match self.0 {
                Mode::Xp => {
                    let fill = if over {
                        gradient(&[(0., 0xfff6dc), (0.5, 0xf6f5f0), (1., 0xfcd38a)])
                    } else {
                        gradient(&[(0., 0xffffff), (0.85, 0xecebe5), (1., 0xd8d0c4)])
                    };
                    (
                        fill,
                        p.text,
                        if over || primary { 0xe5971e } else { 0x003c74 },
                        3.,
                    )
                }
                Mode::MacOs => {
                    let fill = if primary {
                        gradient(&[
                            (0., 0xd3e6fa),
                            (0.5, 0x9cc5f2),
                            (0.51, 0x7fb4ee),
                            (1., 0xc3e2fc),
                        ])
                    } else if over {
                        gradient(&[(0., 0xffffff), (1., 0xe2ecf8)])
                    } else {
                        gradient(&[
                            (0., 0xffffff),
                            (0.5, 0xf4f4f4),
                            (0.51, 0xe9e9e9),
                            (1., 0xfbfbfb),
                        ])
                    };
                    (
                        fill,
                        p.text,
                        if primary || over { 0x44679b } else { 0x8e8e8e },
                        5.,
                    )
                }
                _ if primary && !over => (rgb(p.accent).into(), p.accent_text, p.accent, 5.),
                _ => (
                    rgb(if over { p.hover } else { p.base }).into(),
                    p.text,
                    if over { p.accent } else { p.border },
                    5.,
                ),
            };
            button::Style {
                background: Some(fill),
                text_color: rgb(if status == button::Status::Disabled {
                    p.muted
                } else {
                    text
                }),
                border: Border::default().width(1).rounded(radius).color(rgb(edge)),
                ..Default::default()
            }
        }
    }
    pub fn sidebar(self) -> container::Style {
        container::background(rgb(self.1.sidebar))
    }
    pub fn item(self, selected: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
        move |_, status| {
            let p = self.1;
            let background = if selected {
                Some(if self.0 == Mode::MacOs {
                    gradient(&[(0., 0x4a83cb), (1., 0x2459a8)])
                } else {
                    rgb(p.accent).into()
                })
            } else if status == button::Status::Hovered {
                Some(rgb(p.hover).into())
            } else {
                None
            };
            button::Style {
                background,
                text_color: rgb(if selected {
                    p.accent_text
                } else if self.0 == Mode::Xp {
                    0x1c4ba0
                } else {
                    p.text
                }),
                ..Default::default()
            }
        }
    }
}
