use txtreader_core::theme::Theme;

pub fn stylesheet(theme: Theme) -> String {
    let p = theme.palette();
    let colors = format!(
        "
        @define-color win #{:06x};
        @define-color base #{:06x};
        @define-color ink #{:06x};
        @define-color muted #{:06x};
        @define-color accent #{:06x};
        @define-color on_accent #{:06x};
        @define-color hover #{:06x};
        @define-color selected #{:06x};
        @define-color edge #{:06x};
        @define-color side #{:06x};
        @define-color title #{:06x};
        @define-color on_title #{:06x};
        window.reader {{ border: {}px solid #{:06x}; }}
        window.reader:backdrop {{ border-color: #{:06x}; }}
    ",
        p.window,
        p.base,
        p.text,
        p.muted,
        p.accent,
        p.accent_text,
        p.hover,
        p.selected,
        p.border,
        p.sidebar,
        p.title,
        p.title_text,
        p.frame_width,
        p.frame,
        p.frame_inactive
    );
    let extra = match theme {
        Theme::Light | Theme::Dark => "",
        Theme::Xp => {
            r#"
            headerbar { background: linear-gradient(#458ffa, #1462dd 20%, #0a5ad8 65%, #0640ae); }
            headerbar windowcontrols button { color: white; background: linear-gradient(135deg,#7daaf8,#1c4fc9); border: 1px solid white; border-radius: 3px; padding: 0; margin: 0 1px; }
            headerbar windowcontrols button.close { background: linear-gradient(135deg,#ee9c80,#b53a13); }
            headerbar windowcontrols button:hover { box-shadow: inset 0 0 3px white; }
            .tools { background: linear-gradient(#faf9f5,#e3dfcb); }
            button { background: linear-gradient(#fff,#ece9d8); border: 1px solid #466090; border-radius: 3px; }
            button:hover { background: #fff7dc; box-shadow: inset 0 0 0 2px #ffb433; }
            .navigation list { background: white; }
            .navigation row { color: #16468b; }
            .navigation row:selected { color: white; background: @accent; }
            button.theme, button.theme:hover { background: #16468b; color: white; border-color: white; }
            scrollbar slider { background: #9bb5ed; }
        "#
        }
        Theme::MacOs => {
            r#"
            headerbar { background: linear-gradient(#f8f8f8,#ccc); }
            headerbar windowcontrols button { border-radius: 50%; border: 1px solid alpha(black,0.25); padding: 0; min-width: 16px; min-height: 16px; margin: 4px; color: transparent; }
            headerbar windowcontrols button:hover { color: #2c2525; }
            headerbar windowcontrols button.close { background: linear-gradient(#ff9895,#ff524b); }
            headerbar windowcontrols button.minimize { background: linear-gradient(#ffdf8a,#ffbb22); }
            headerbar windowcontrols button.maximize { background: linear-gradient(#a6e988,#43bd31); }
            headerbar windowcontrols button image { background: transparent; box-shadow: none; padding: 0; }
            .tools { background: linear-gradient(#fafafa,#d2d2d2); }
            button { background: linear-gradient(#fff,#e2e2e2); border: 1px solid #aaa; border-radius: 7px; }
            button:hover { background: white; border-color: @accent; }
            entry { border-radius: 14px; }
            .navigation row:selected, button.theme { background: linear-gradient(#68a5e8,#2765b0); color: white; }
        "#
        }
    };
    colors + include_str!("theme.css") + extra
}
