use super::{Message, Reader, Skin, families, rgb};
use iced::{
    Center, Element, Fill,
    widget::{button, container, image, pick_list, row, text, text_input, tooltip},
};
use std::time::Duration;
use txtreader_core::{
    Action,
    toolbar::{self, Tool},
};

// A fixed Chinese UI font lets the basic shaper skip glyph substitutions
// that give 背 zero advance on some systems. Keep fallback for other fonts.
fn caption(value: &'static str) -> Element<'static, Message> {
    static FONT: std::sync::OnceLock<Option<iced::Font>> = std::sync::OnceLock::new();
    let font = FONT.get_or_init(|| {
        [
            "Noto Sans CJK SC",
            "Microsoft YaHei UI",
            "PingFang SC",
            "Source Han Sans SC",
            "WenQuanYi Micro Hei",
        ]
        .into_iter()
        .find(|family| families().iter().any(|name| name == family))
        .map(iced::Font::with_name)
    });
    let label = text(value).size(13).wrapping(text::Wrapping::None);
    if let Some(font) = font {
        label.font(*font).shaping(text::Shaping::Basic).into()
    } else {
        label.into()
    }
}

impl Reader {
    pub(super) fn toolbar(&self) -> Element<'_, Message> {
        let s = &self.screen;
        let skin = Skin::from(s);
        let p = skin.1;
        let mut bar = row![].align_y(Center);
        let settings = self.rule_mode || self.font_menu;
        for tool in Tool::ALL {
            if tool == Tool::Previous {
                if self.font_menu {
                    bar = bar.push(
                        pick_list(
                            families(),
                            families().iter().find(|name| **name == s.font_family),
                            |name: String| {
                                Message::Send(Action::FontFamily(if name == "默认字体" {
                                    String::new()
                                } else {
                                    name
                                }))
                            },
                        )
                        .width(Fill)
                        .placeholder("设置字体"),
                    );
                } else {
                    let field = text_input(
                        if self.rule_mode {
                            "章节正则，留空恢复默认"
                        } else {
                            "搜索..."
                        },
                        &self.input,
                    )
                    .id("input")
                    .style(move |_, state| skin.input(state))
                    .size(13)
                    .padding([3, 6])
                    .on_input(Message::Text)
                    .on_submit(Message::Enter);
                    bar = bar.push(
                        container(container(field).width(Fill).max_width(
                            if settings || s.fullscreen {
                                f32::INFINITY
                            } else {
                                toolbar::SEARCH_MAX as f32
                            },
                        ))
                        .align_right(Fill),
                    );
                }
                if settings {
                    if self.rule_mode {
                        bar = bar.push(
                            button("应用")
                                .style(skin.button(false))
                                .on_press(Message::Enter),
                        );
                    }
                    bar = bar.push(
                        button("取消")
                            .style(skin.button(false))
                            .on_press(Message::HideSearch),
                    );
                    break;
                }
            }
            if (settings || s.fullscreen) && !matches!(tool, Tool::Previous | Tool::Next) {
                continue;
            }
            if tool.separator_before() {
                bar = bar.push(
                    container(
                        container(iced::widget::Space::new())
                            .width(1)
                            .height(17)
                            .style(move |_| container::background(rgb(p.border))),
                    )
                    .center_x(8),
                );
            }
            let enabled = s.tool_enabled(tool);
            let active = tool.active(s.scrolling, s.dynamic);
            let color = if enabled { p.text } else { p.muted };
            let width = if self.compact {
                toolbar::ICON_WIDTH
            } else {
                toolbar::text_width(tool)
            };
            let content: Element<'_, Message> = if self.compact {
                image(self.icons.get(tool, s.scrolling, color))
                    .width(24)
                    .height(18)
                    .into()
            } else {
                caption(tool.label(s.scrolling))
            };
            let action = match tool {
                Tool::Open => Message::Pick,
                Tool::Font => Message::FontMenu,
                _ => Message::Send(tool.action().unwrap()),
            };
            let control = button(container(content).center_x(width as f32).center_y(28))
                .padding(0)
                .style(move |_, status| button::Style {
                    background: match status {
                        button::Status::Hovered | button::Status::Pressed => {
                            Some(rgb(p.hover).into())
                        }
                        _ if active => Some(rgb(p.selected).into()),
                        _ => None,
                    },
                    text_color: rgb(color),
                    border: iced::Border::default().rounded(4),
                    ..Default::default()
                })
                .on_press_maybe(enabled.then_some(action));
            bar = bar.push(
                tooltip(
                    control,
                    caption(tool.hint(s.scrolling)),
                    tooltip::Position::Bottom,
                )
                .style(container::rounded_box)
                .delay(Duration::from_millis(400)),
            );
        }
        container(bar)
            .padding([0, 5])
            .width(Fill)
            .center_y(toolbar::HEIGHT as f32)
            .style(move |_| skin.toolbar())
            .into()
    }
}

#[derive(Default)]
pub(super) struct Icons(
    std::cell::RefCell<std::collections::HashMap<(Tool, bool, u32), image::Handle>>,
);

impl Icons {
    fn get(&self, tool: Tool, scrolling: bool, color: u32) -> image::Handle {
        self.0
            .borrow_mut()
            .entry((tool, tool == Tool::Scroll && scrolling, color))
            .or_insert_with(|| image::Handle::from_rgba(36, 36, tool.rgba(scrolling, color, 36)))
            .clone()
    }
}
