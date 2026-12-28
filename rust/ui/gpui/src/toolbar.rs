use super::*;
use txtreader_core::toolbar::{self, Tool};

struct Hint(&'static str, txtreader_core::theme::Palette);

impl Render for Hint {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let p = self.1;
        div()
            .px_2()
            .py_1()
            .rounded_sm()
            .bg(rgb(p.base))
            .text_color(rgb(p.text))
            .border_1()
            .border_color(rgb(p.border))
            .text_size(px(13.))
            .child(self.0)
    }
}

impl Reader {
    pub(super) fn toolbar(&self, s: &Screen, width: f32, cx: &mut Context<Self>) -> Div {
        let compact = width < toolbar::TEXT_WIDTH as f32;
        let p = s.theme.reader_palette(s.paper, s.ink);
        let mut bar = row()
            .gap_0()
            .h(px(toolbar::HEIGHT as f32))
            .px(px(5.))
            .text_size(px(13.));
        if matches!(self.editing, Some(Field::Rule | Field::Font)) || s.fullscreen {
            return bar.child(self.search_bar(s, cx).flex_1());
        }
        for tool in Tool::ALL {
            if tool == Tool::Previous {
                bar = bar.child(div().flex_1()).child(
                    self.search_bar(s, cx)
                        .min_w(px(toolbar::SEARCH_MIN as f32))
                        .w(px(toolbar::search_width(width as u32) as f32))
                        .flex_shrink_1(),
                );
            }
            if tool.separator_before() {
                bar = bar.child(div().w(px(1.)).h(px(17.)).mx(px(3.5)).bg(rgb(p.border)));
            }
            let scrolling = s.scrolling;
            let enabled = s.tool_enabled(tool);
            let label = tool.label(scrolling);
            let cmd = match tool {
                Tool::Open => Command::Pick,
                Tool::Font => Command::Edit(Field::Font),
                _ => Command::Send(tool.action().unwrap()),
            };
            let width = if compact {
                toolbar::ICON_WIDTH
            } else {
                toolbar::text_width(tool)
            };
            let color = if enabled { p.text } else { p.muted };
            let control = div()
                .id(label)
                .role(gpui::Role::Button)
                .aria_label(label)
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(4.))
                .w(px(width as f32))
                .h(px(28.))
                .text_color(rgb(color))
                .when(tool.active(scrolling, s.dynamic), |v| v.bg(rgb(p.selected)))
                .tooltip(move |_, cx| cx.new(|_| Hint(tool.hint(scrolling), p)).into())
                .when(enabled, |v| {
                    v.cursor_pointer()
                        .tab_index(0)
                        .focus_visible(move |v| v.border_1().border_color(rgb(p.accent)))
                        .hover(move |v| v.bg(rgb(p.hover)))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.focus.focus(window, cx);
                            this.run(cmd.clone(), cx);
                        }))
                });
            bar = bar.child(if compact {
                let icon = gpui::Image::from_bytes(
                    gpui::ImageFormat::Svg,
                    tool.colored_svg(scrolling, color).into_bytes(),
                );
                control.child(gpui::img(Arc::new(icon)).w(px(24.)).h(px(18.)))
            } else {
                control.child(label)
            });
        }
        bar
    }
}
