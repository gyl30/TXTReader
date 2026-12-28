use super::*;
use std::{collections::HashMap, sync::Arc};
use txtreader_core::toolbar::{self, Tool};
use xilem::{
    core::one_of::OneOf2,
    masonry::{
        core::{HasProperty, Property, Widget, WidgetRef},
        peniko::{Blob, ImageAlphaType, ImageData, ImageFormat},
        properties::{Background, types::Gradient},
        widgets::Button,
    },
    view::{FlexSpacer, image},
};

// Masonry has no built-in tooltip. Attach command identities to actual buttons so
// hover hit testing follows the layout, even with DPI changes or disabled commands.
#[derive(Default, Clone, PartialEq)]
pub(super) struct Hint(pub Option<Target>);
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Target {
    Tool(Tool),
    Item(usize),
}
pub(super) type Hover = (Target, f64, f64);
impl Property for Hint {
    fn static_default() -> &'static Self {
        &Hint(None)
    }
}
impl HasProperty<Hint> for Button {}

pub(super) fn hovered(node: WidgetRef<'_, dyn Widget>) -> Option<Hover> {
    if !node.ctx().has_hovered() {
        return None;
    }
    if let Some(tool) = node.get_prop::<Hint>().0 {
        let origin = node.ctx().window_origin();
        return Some((tool, origin.x, origin.y + node.ctx().size().height));
    }
    node.children().into_iter().find_map(hovered)
}

#[derive(Default)]
pub(super) struct Icons(HashMap<(Tool, bool, u32), ImageData>);

impl Icons {
    fn get(&mut self, tool: Tool, scrolling: bool, ink: u32) -> ImageData {
        self.0
            .entry((tool, tool == Tool::Scroll && scrolling, ink))
            .or_insert_with(|| ImageData {
                data: Blob::new(Arc::new(tool.rgba(scrolling, ink, 36))),
                format: ImageFormat::Rgba8,
                alpha_type: ImageAlphaType::Alpha,
                width: 36,
                height: 36,
            })
            .clone()
    }
}

// Keep adjacent CJK characters in separate runs to prevent overprinting
// in labels such as “背景”. ASCII shortcut names still shape as a unit.
pub(super) fn caption(value: &'static str, ink: u32) -> impl WidgetView<State> {
    flex_row(
        value
            .split_inclusive(|c: char| !c.is_ascii())
            .map(|part| {
                let run = sized_box(
                    label(part)
                        .text_size(13.)
                        .color(color(ink))
                        .prop(LineBreaking::Overflow),
                );
                if part.starts_with(|c: char| !c.is_ascii()) {
                    run.width(13.px())
                } else {
                    run
                }
            })
            .collect::<Vec<_>>(),
    )
    .gap(0.px())
}

pub(super) fn view(s: &mut State, screen: &Screen, c: Controls) -> impl WidgetView<State> + use<> {
    let compact = s.size.0 < toolbar::TEXT_WIDTH as f32;
    let p = c.1;
    let gradient = |top, bottom| {
        Background::Gradient(
            Gradient::new_linear(std::f64::consts::PI).with_stops([color(top), color(bottom)]),
        )
    };
    let background = match screen.theme {
        Theme::Xp => gradient(0xfaf9f5, 0xe3dfcb),
        Theme::MacOs => gradient(0xcdcdcd, 0xb4b4b4),
        _ => Background::Color(color(p.window)),
    };
    let mut tools = |matches: bool| {
        Tool::ALL
            .into_iter()
            .filter(|tool| matches!(tool, Tool::Previous | Tool::Next) == matches)
            .map(|tool| {
                let enabled = screen.tool_enabled(tool);
                let ink = if enabled { p.text } else { p.muted };
                let fill = if tool.active(screen.scrolling, screen.dynamic) {
                    color(p.selected)
                } else {
                    Color::TRANSPARENT
                };
                let width = if compact {
                    toolbar::ICON_WIDTH
                } else {
                    toolbar::text_width(tool)
                };
                let content = if compact {
                    OneOf2::A(
                        sized_box(image(s.icons.get(tool, screen.scrolling, ink)))
                            .width(18.px())
                            .height(18.px()),
                    )
                } else {
                    OneOf2::B(caption(tool.label(screen.scrolling), ink))
                };
                let control = button(content, move |s: &mut State| match tool {
                    Tool::Recent => s.toggle_recent(),
                    Tool::Open => s.choose(),
                    Tool::Font => s.edit(Editor::Font),
                    _ => s.desktop.dispatch(tool.action().unwrap()),
                })
                .disabled(!enabled)
                .prop(Hint(Some(Target::Tool(tool))))
                .padding(0.)
                .border_width(1.)
                .border_color(Color::TRANSPARENT)
                .hovered_border_color(color(p.border))
                .background_color(fill)
                .disabled_background_color(Color::TRANSPARENT)
                .active_background_color(color(p.hover))
                .corner_radius(4.);
                flex_row((
                    tool.separator_before().then(|| {
                        flex_row((
                            FlexSpacer::Fixed(3.px()),
                            sized_box(flex_row((FlexSpacer::Fixed(1.px()),)))
                                .width(1.px())
                                .height(17.px())
                                .background_color(color(p.border)),
                            FlexSpacer::Fixed(4.px()),
                        ))
                        .gap(0.px())
                    }),
                    sized_box(control)
                        .width(f64::from(width).px())
                        .height(28.px()),
                ))
                .gap(0.px())
            })
            .collect::<Vec<_>>()
    };
    let field = c.input(
        text_input(s.query.clone(), |s: &mut State, v| {
            if v.is_empty() && !s.query.is_empty() {
                s.desktop.dispatch(Action::Search(String::new()));
            }
            s.query = v;
        })
        .placeholder("搜索...")
        .on_enter(|s: &mut State, _| s.submit_search()),
    );
    let width = toolbar::search_width(s.size.0 as u32);
    sized_box(
        flex_row((
            tools(false),
            FlexSpacer::Flex(1.),
            sized_box(field).width(f64::from(width).px()),
            tools(true),
        ))
        .gap(0.px())
        .must_fill_major_axis(true),
    )
    .height(f64::from(toolbar::HEIGHT).px())
    .background(background)
}

pub(super) fn recent_menu(s: &Screen, c: Controls, width: f32) -> impl WidgetView<State> + use<> {
    let p = c.1;
    let files = s
        .recent_files
        .iter()
        .enumerate()
        .map(|(i, file)| {
            button(
                sized_box(
                    label(file.name.clone())
                        .text_size(14.)
                        .color(color(p.text))
                        .prop(LineBreaking::Clip),
                )
                .expand_width(),
                move |state: &mut State| {
                    state.recent = false;
                    state.desktop.dispatch(Action::OpenRecent(i));
                },
            )
            .padding(Padding::from_vh(5., 8.))
            .border_width(1.)
            .border_color(Color::TRANSPARENT)
            .hovered_border_color(color(p.accent))
            .background_color(color(p.base))
            .active_background_color(color(p.selected))
        })
        .collect::<Vec<_>>();
    let menu = sized_box(
        flex_col((
            files
                .is_empty()
                .then(|| label("（无最近文件）").text_size(14.).color(color(p.muted))),
            files,
            c.button(
                s.clear_label(),
                s.clear_pending,
                s.clear_count > 0,
                |state| {
                    state.desktop.dispatch(Action::ClearRecent);
                    state.recent = state.desktop.screen().clear_pending;
                },
            ),
        ))
        .cross_axis_alignment(CrossAxisAlignment::Fill)
        .gap(1.px()),
    )
    .width(310.px())
    .padding(4.)
    .border_width(1.)
    .background_color(color(p.base))
    .border_color(color(p.border));
    let left = if width < toolbar::TEXT_WIDTH as f32 {
        33.
    } else {
        45.
    };
    flex_col((
        FlexSpacer::Fixed(
            (f64::from(toolbar::HEIGHT)
                + if s.fullscreen {
                    0.
                } else {
                    f64::from(s.theme.caption(width).height)
                })
            .px(),
        ),
        flex_row((FlexSpacer::Fixed(left.px()), menu)).gap(0.px()),
    ))
    .gap(0.px())
}
