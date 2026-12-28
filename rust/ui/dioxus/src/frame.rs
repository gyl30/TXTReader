use dioxus::{
    desktop::{self, tao::window::ResizeDirection},
    html::input_data::MouseButton,
    prelude::*,
};
use txtreader_core::theme::Theme;

pub fn style(s: &txtreader_core::Screen) -> String {
    let p = s.theme.reader_palette(s.paper, s.ink);
    format!(
        "--window:#{:06x};--base:#{:06x};--text:#{:06x};--muted:#{:06x};\
         --accent:#{:06x};--accent_text:#{:06x};--hover:#{:06x};--selected:#{:06x};\
         --border:#{:06x};--frame:#{:06x};--frame_inactive:#{:06x};--frame_width:{}px;\
         --title:#{:06x};--title_text:#{:06x};--sidebar:#{:06x}",
        p.window,
        p.base,
        p.text,
        p.muted,
        p.accent,
        p.accent_text,
        p.hover,
        p.selected,
        p.border,
        p.frame,
        p.frame_inactive,
        p.frame_width,
        p.title,
        p.title_text,
        p.sidebar
    )
}

#[component]
pub fn TitleBar(title: String, theme: Theme) -> Element {
    use ResizeDirection::*;
    let icon = theme
        .app_icon_svg()
        .replace('%', "%25")
        .replace('#', "%23")
        .replace('<', "%3C")
        .replace('>', "%3E");
    let directions = [
        North, South, East, West, NorthEast, NorthWest, SouthEast, SouthWest,
    ];
    rsx! {
        div {class:"titlebar",
            div { class:"caption",
                onmousedown:move |e| {
                    if e.trigger_button() == Some(MouseButton::Primary) {
                        desktop::window().drag();
                    }
                },
                ondoubleclick:move |_|desktop::window().toggle_maximized(),
                img {src:"data:image/svg+xml,{icon}",alt:"",draggable:false}
                strong {{title}}
            }
            div {class:"controls",
                button {class:"minimize",title:"最小化",aria_label:"最小化",onclick:move |_|desktop::window().set_minimized(true),"−"}
                button {class:"maximize",title:"最大化或还原",aria_label:"最大化或还原",onclick:move |_|desktop::window().toggle_maximized(),"□"}
                button {class:"close",title:"关闭",aria_label:"关闭",onclick:move |_|desktop::window().close(),"×"}
            }
        }
        for direction in directions {
            i { class:"edge {direction:?}",
                onmousedown:move |e|{
                    if e.trigger_button() == Some(MouseButton::Primary) {
                        let _ = desktop::window().drag_resize_window(direction);
                    }
                },
            }
        }
    }
}
