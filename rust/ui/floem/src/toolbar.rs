use super::{Color, Model, color, skin};
use floem::{
    prelude::*,
    views::{svg, tooltip},
};
use txtreader_core::toolbar::{self, Tool};

impl Model {
    pub(super) fn toolbar(self, search: impl View + 'static) -> impl View {
        let s = self.screen;
        let compact = RwSignal::new(false);
        let scrolling = floem::reactive::create_memo(move |_| s.with(|a| a.scrolling));
        let settings = move || self.rule.get() || self.font.get();
        let tools = move |matches: bool| {
            h_stack_from_iter(
                Tool::ALL
                    .into_iter()
                    .filter(move |tool| matches!(tool, Tool::Previous | Tool::Next) == matches)
                    .map(move |tool| {
                        let content = stack((
                            label(move || tool.label(scrolling.get()))
                                .style(move |st| st.apply_if(compact.get(), |st| st.hide())),
                            svg(tool.svg(false))
                                .update_value(move || {
                                    tool.svg(tool == Tool::Scroll && scrolling.get())
                                })
                                .style(move |st| {
                                    st.size(18, 18).apply_if(!compact.get(), |st| st.hide())
                                }),
                        ))
                        .style(|st| st.items_center().justify_center());
                        let control = button(content)
                            .style(move |st| {
                                s.with(|screen| {
                                    let p = screen.theme.reader_palette(screen.paper, screen.ink);
                                    let active = tool.active(screen.scrolling, screen.dynamic);
                                    let w = if compact.get() {
                                        toolbar::ICON_WIDTH
                                    } else {
                                        toolbar::text_width(tool)
                                    };
                                    st.width(w as f32)
                                        .height(28)
                                        .items_center()
                                        .justify_center()
                                        .padding(0)
                                        .border(0)
                                        .background(Color::TRANSPARENT)
                                        .apply_if(active, |st| st.background(color(p.selected)))
                                        .hover(|st| st.background(color(p.hover)))
                                        .disabled(|st| {
                                            st.background(Color::TRANSPARENT).color(color(p.muted))
                                        })
                                })
                            })
                            .disabled(move || s.with(|a| !a.tool_enabled(tool)))
                            .action(move || match tool {
                                Tool::Recent => self.recent(compact.get_untracked()),
                                Tool::Open => self.open(),
                                Tool::Font => self.focus_font(),
                                _ => {
                                    self.dispatch(tool.action().unwrap());
                                    self.page.request_focus();
                                }
                            });
                        let separator = empty().style(move |st| {
                            st.width(1)
                                .height(17)
                                .margin_horiz(3.5)
                                .background(color(
                                    s.with(|a| a.theme.reader_palette(a.paper, a.ink).border),
                                ))
                                .apply_if(!tool.separator_before(), |st| st.hide())
                        });
                        h_stack((
                            separator,
                            tooltip(control, move || {
                                text(tool.hint(
                                    scrolling.get_untracked(),
                                    s.with_untracked(|s| s.dynamic),
                                ))
                            }),
                        ))
                        .style(|st| st.items_center())
                    }),
            )
            .style(move |st| {
                st.items_center()
                    .flex_shrink(0_f32)
                    .apply_if(settings(), |st| st.hide())
            })
        };
        h_stack((
            tools(false),
            label(move || {
                if self.font.get() {
                    "设置字体"
                } else {
                    "章节规则"
                }
            })
            .style(move |st| st.padding_horiz(6).apply_if(!settings(), |st| st.hide())),
            empty().style(move |st| st.flex_grow(1_f32).apply_if(settings(), |st| st.hide())),
            search.style(move |st| {
                st.min_width(toolbar::SEARCH_MIN as f32)
                    .flex_grow(1_f32)
                    .apply_if(!settings(), |st| st.max_width(toolbar::SEARCH_MAX as f32))
            }),
            tools(true),
            h_stack((
                button("应用").action(move || self.submit()),
                button("取消").action(move || self.hide_search()),
            ))
            .style(move |st| st.apply_if(!settings(), |st| st.hide())),
        ))
        .style(move |st| {
            s.with(|a| skin::toolbar(st, a))
                .height(toolbar::HEIGHT as f32)
                .font_size(13)
                .items_center()
                .apply_if(!self.chrome() && !self.searching.get(), |st| st.hide())
        })
        .on_resize(move |r| compact.set(r.width() < f64::from(toolbar::TEXT_WIDTH)))
    }
}
