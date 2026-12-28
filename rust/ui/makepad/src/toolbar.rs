use super::{App, color};
use makepad_widgets::{image_cache::ImageBuffer, *};
use txtreader_core::{
    Screen,
    toolbar::{self, Tool},
};

// Makepad creates named children in live_design. Bind them to the shared order once.
fn cells() -> impl Iterator<Item = (Tool, &'static [LiveId; 1])> {
    Tool::ALL.into_iter().zip([
        id!(open_book),
        id!(recent),
        id!(sidebar),
        id!(font_picker),
        id!(larger),
        id!(smaller),
        id!(loose),
        id!(tight),
        id!(spread),
        id!(compact),
        id!(play),
        id!(faster),
        id!(slower),
        id!(dynamic),
        id!(paper),
        id!(theme_switch),
        id!(back),
        id!(onward),
    ])
}

impl App {
    pub(super) fn update_toolbar(&self, cx: &mut Cx, s: &Screen) {
        let width = if self.toolbar_width == 0 {
            toolbar::DEFAULT_WIDTH
        } else {
            self.toolbar_width
        };
        let compact = width < toolbar::TEXT_WIDTH;
        let search = if compact {
            toolbar::SEARCH_MAX
        } else {
            (toolbar::SEARCH_MIN + width - toolbar::TEXT_WIDTH).min(toolbar::SEARCH_MAX)
        } as f64;
        self.ui
            .text_input(id!(query))
            .apply_over(cx, live! {width:(search)});
        let p = s.theme.reader_palette(s.paper, s.ink);
        let key = (
            s.theme,
            p.text,
            s.scrolling,
            s.loaded,
            s.has_matches,
            s.dynamic,
        );
        let refresh_icons = compact && self.toolbar_icons.replace(Some(key)) != Some(key);
        let border = color(p.border);
        let hover = color(p.hover);
        let muted = color(p.muted);
        let text = color(p.text);
        let base = color(p.base);
        self.ui
            .view(id!(toolbar_hint))
            .apply_over(cx, live! {draw_bg:{color:(base)}});
        self.ui
            .label(id!(tip))
            .apply_over(cx, live! {draw_text:{color:(text)}});
        for id in [
            id!(font_divider),
            id!(scroll_divider),
            id!(background_divider),
        ] {
            self.ui
                .view(id)
                .apply_over(cx, live! {draw_bg:{color:(border)}});
        }
        for (tool, id) in cells() {
            let cell = self.ui.widget(id);
            let button = cell.button(id!(command));
            let glyph = cell.image(id!(glyph));
            let enabled = s.tool_enabled(tool);
            let ink = if enabled { text } else { muted };
            let width = f64::from(if compact {
                toolbar::ICON_WIDTH
            } else {
                toolbar::text_width(tool)
            });
            cell.apply_over(cx, live! {width:(width)});
            let bg = color(if tool.active(s.scrolling, s.dynamic) {
                p.hover
            } else {
                p.window
            });
            button.apply_over(cx,live!{
                draw_bg:{color:(bg),color_hover:(hover),color_focus:(bg),color_down:(hover),color_disabled:(bg)}
                draw_text:{color:(ink),color_hover:(ink),color_focus:(ink),color_down:(ink),color_disabled:(muted)}
            });
            button.set_enabled(cx, enabled);
            button.set_text(cx, if compact { "" } else { tool.label(s.scrolling) });
            glyph.set_visible(cx, compact);
            if refresh_icons {
                let data = tool.rgba(s.scrolling, if enabled { p.text } else { p.muted }, 36);
                if let Ok(image) = ImageBuffer::new(&data, 36, 36) {
                    let texture = image.into_new_texture(cx);
                    glyph.set_texture(cx, Some(texture));
                }
            }
        }
    }

    pub(super) fn clicked_tool(&self, a: &Actions) -> Option<Tool> {
        cells().find_map(|(tool, id)| {
            self.ui
                .widget(id)
                .button(id!(command))
                .clicked(a)
                .then_some(tool)
        })
    }

    pub(super) fn toolbar_event(&mut self, cx: &mut Cx, event: &Event) {
        let Some(s) = self.snapshot.as_ref() else {
            return;
        };
        let hovered = match event {
            Event::MouseMove(e) if !s.fullscreen || self.searching => {
                cells().find_map(|(tool, id)| {
                    let rect = self.ui.view(id).area().rect(cx);
                    rect.contains(e.abs).then_some((tool, rect))
                })
            }
            Event::WindowGeomChange(_)
            | Event::MouseDown(_)
            | Event::KeyDown(_)
            | Event::AppLostFocus => None,
            _ => return,
        };
        if self.hovered == hovered.map(|(tool, _)| tool) {
            return;
        }
        self.hovered = hovered.map(|(tool, _)| tool);
        let hint = self.ui.view(id!(toolbar_hint));
        if let Some((tool, rect)) = hovered {
            self.ui
                .label(id!(tip))
                .set_text(cx, tool.hint(s.scrolling, s.dynamic));
            if let Some(mut view) = hint.borrow_mut() {
                let right = self.ui.view(id!(body)).area().rect(cx).size.x;
                view.walk.abs_pos = Some(dvec2(
                    rect.pos.x.min(right - 185.),
                    rect.pos.y + rect.size.y + 4.,
                ));
            }
        }
        hint.set_visible(cx, hovered.is_some());
        self.ui.redraw(cx);
    }
}
