use super::*;
use txtreader_core::toolbar::{self, Tool};

pub(super) struct Hint(pub String, pub txtreader_core::theme::Palette);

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
            .child(self.0.clone())
    }
}

impl Reader {
    pub(super) fn recent_menu(&self, s: &Screen, width: f32, cx: &mut Context<Self>) -> Div {
        let p = s.theme.reader_palette(s.paper, s.ink);
        let mut menu = div()
            .absolute()
            .occlude()
            .p_1()
            .flex()
            .flex_col()
            .top(px(toolbar::HEIGHT as f32 + s.theme.caption(width).height))
            .left(px(if width < toolbar::TEXT_WIDTH as f32 {
                33.
            } else {
                45.
            }))
            .w(px(310.))
            .bg(rgb(p.base))
            .border_1()
            .border_color(rgb(p.border));
        if s.recent_files.is_empty() {
            menu = menu.child(div().text_color(rgb(p.muted)).child("（无最近文件）"));
        }
        for (index, file) in s.recent_files.iter().enumerate() {
            let path = file.path.clone();
            let item = div()
                .id(("recent", index))
                .role(gpui::Role::Button)
                .aria_label(path.clone())
                .tab_index(0)
                .focus_visible(move |v| v.bg(rgb(p.selected)))
                .hover(move |v| v.bg(rgb(p.hover)))
                .cursor_pointer()
                .px_2()
                .py_1()
                .truncate()
                .child(file.name.clone())
                .tooltip(move |_, cx| cx.new(|_| Hint(path.clone(), p)).into())
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.focus.focus(window, cx);
                    this.run(Command::Send(Action::OpenRecent(index)), cx);
                }));
            menu = menu.child(item);
        }
        if s.clear_count > 0 {
            menu = menu.child(button(s, "清空列表", Command::ClearRecent, cx));
        } else {
            menu = menu.child(div().text_color(rgb(p.muted)).child("清空列表"));
        }
        div()
            .absolute()
            .inset_0()
            .occlude()
            .child(div().absolute().inset_0().on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    this.dismiss_recent();
                    this.focus.focus(window, cx);
                    cx.notify();
                }),
            ))
            .child(menu)
    }

    pub(super) fn toolbar(&self, s: &Screen, width: f32, cx: &mut Context<Self>) -> Div {
        let compact = width < toolbar::TEXT_WIDTH as f32;
        let p = s.theme.reader_palette(s.paper, s.ink);
        let mut bar = row()
            .gap_0()
            .h(px(toolbar::HEIGHT as f32))
            .px(px(5.))
            .text_size(px(13.));
        if matches!(self.editing, Some(Field::Rule | Field::Font)) {
            return bar.child(self.search_bar(s, cx).min_w_0().flex_1().overflow_hidden());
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
            let dynamic = s.dynamic;
            let enabled = s.tool_enabled(tool);
            let label = tool.label(scrolling);
            let cmd = match tool {
                Tool::Recent => Command::Recent,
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
                .when(!self.recent, |v| {
                    v.tooltip(move |_, cx| {
                        cx.new(|_| Hint(tool.hint(scrolling, dynamic).into(), p))
                            .into()
                    })
                })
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
