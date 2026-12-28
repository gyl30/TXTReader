use super::*;
use iced::widget::Space;
use txtreader_core::theme::{CaptionButton, Theme};

impl Reader {
    pub(super) fn caption(&self) -> Element<'_, Message> {
        let s = &self.screen;
        let skin = Skin::from(s);
        let p = skin.1;
        let layout = s.theme.caption(self.window_width);
        let mac = s.theme == Theme::MacOs;
        let xp = s.theme == Theme::Xp;
        let mut controls = row![].spacing(if xp {
            2
        } else if mac {
            7
        } else {
            0
        });
        for (action, _) in layout.buttons {
            let close = action == CaptionButton::Close;
            let glyph = match action {
                CaptionButton::Minimize => "−",
                CaptionButton::Maximize => "□",
                CaptionButton::Close => "×",
            };
            controls = controls.push(
                button(
                    text(if mac { "" } else { glyph })
                        .size(17)
                        .center()
                        .width(Fill),
                )
                .width(if mac { 14. } else { layout.button_width })
                .height(if mac { 14. } else { layout.button_height })
                .padding(0)
                .style(move |_, status| {
                    let hot = matches!(status, button::Status::Hovered | button::Status::Pressed);
                    let color = if mac {
                        action.light()
                    } else if xp {
                        match (close, hot) {
                            (true, true) => 0xe86f48,
                            (true, false) => 0xd9572f,
                            (false, true) => 0x5a8df0,
                            (false, false) => 0x3a72e6,
                        }
                    } else if hot {
                        if close { 0xd43c31 } else { p.hover }
                    } else {
                        p.title
                    };
                    button::Style {
                        background: Some(rgb(color).into()),
                        text_color: rgb(if hot && close { 0xffffff } else { p.title_text }),
                        border: iced::Border::default()
                            .color(if xp { Color::WHITE } else { rgb(p.border) })
                            .rounded(if mac {
                                7
                            } else if xp {
                                3
                            } else {
                                0
                            })
                            .width(u32::from(mac || xp)),
                        ..Default::default()
                    }
                })
                .on_press(Message::Caption(action)),
            );
        }
        let label = container(
            text(&s.title)
                .size(14)
                .color(rgb(p.title_text))
                .wrapping(text::Wrapping::None),
        )
        .width(Fill)
        .clip(true)
        .center_y(layout.height);
        let title = mouse_area(if mac { label.center_x(Fill) } else { label })
            .on_press(Message::MoveWindow)
            .on_double_click(Message::Caption(CaptionButton::Maximize));
        let row = if mac {
            row![controls, title, Space::new().width(56)].padding([0, 12])
        } else {
            row![title, controls].padding(iced::Padding::ZERO.left(9).right(if xp { 3 } else { 0 }))
        };
        container(row.align_y(iced::Center))
            .style(move |_| {
                let stops = s.theme.title_stops(true);
                if stops.is_empty() {
                    container::background(rgb(p.title))
                } else {
                    container::background(skin::gradient(stops))
                }
            })
            .into()
    }
}

pub(super) fn frame<'a>(
    body: impl Into<Element<'a, Message>>,
    fullscreen: bool,
) -> Element<'a, Message> {
    use iced::{Bottom, Left, Right, Top};
    use mouse::Interaction::*;
    use window::Direction::*;
    let body = body.into();
    let mut frame = stack![body];
    if !fullscreen {
        for (edge, cursor, x, y, w, h) in [
            (North, ResizingVertically, Left, Top, Fill, 4.into()),
            (South, ResizingVertically, Left, Bottom, Fill, 4.into()),
            (West, ResizingHorizontally, Left, Top, 4.into(), Fill),
            (East, ResizingHorizontally, Right, Top, 4.into(), Fill),
            (
                NorthWest,
                ResizingDiagonallyDown,
                Left,
                Top,
                5.into(),
                5.into(),
            ),
            (
                NorthEast,
                ResizingDiagonallyUp,
                Right,
                Top,
                5.into(),
                5.into(),
            ),
            (
                SouthWest,
                ResizingDiagonallyUp,
                Left,
                Bottom,
                5.into(),
                5.into(),
            ),
            (
                SouthEast,
                ResizingDiagonallyDown,
                Right,
                Bottom,
                5.into(),
                5.into(),
            ),
        ] {
            frame = frame.push(
                container(
                    mouse_area(Space::new().width(w).height(h))
                        .interaction(cursor)
                        .on_press(Message::ResizeWindow(edge)),
                )
                .width(Fill)
                .height(Fill)
                .align_x(x)
                .align_y(y),
            );
        }
    }
    frame.into()
}
