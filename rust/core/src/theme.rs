//! Application chrome shared by the Rust frontends. Reading colors live in background.rs.
mod chrome;
mod system;
pub use chrome::{CaptionButton, CaptionLayout, Edge, resize_edge};
use serde::{Deserialize, Serialize};
pub use system::SystemTheme;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    #[default]
    Light,
    Dark,
    Xp,
    MacOs,
}

/// Opaque sRGB colors encoded as 0xRRGGBB. Use accent_text over accent and text over selected.
#[derive(Clone, Copy, Debug, Serialize)]
pub struct Palette {
    pub window: u32,
    pub base: u32,
    pub text: u32,
    pub muted: u32,
    pub accent: u32,
    pub accent_text: u32,
    pub hover: u32,
    pub selected: u32,
    pub border: u32,
    pub frame: u32,
    pub frame_inactive: u32,
    pub frame_width: u8,
    pub title: u32,
    pub title_text: u32,
    pub sidebar: u32,
}

impl Theme {
    pub const ALL: [Self; 4] = [Self::Light, Self::Dark, Self::Xp, Self::MacOs];

    pub const fn id(self) -> &'static str {
        match self {
            Self::Light => "light",
            Self::Dark => "dark",
            Self::Xp => "xp",
            Self::MacOs => "macos",
        }
    }
    pub const fn name(self) -> &'static str {
        match self {
            Self::Light => "亮色",
            Self::Dark => "暗色",
            Self::Xp => "Windows XP",
            Self::MacOs => "Mac OS X",
        }
    }
    pub fn next(self) -> Self {
        Self::ALL[(self as usize + 1) % Self::ALL.len()]
    }
    pub const fn default_background(self) -> usize {
        match self {
            Self::Light => 0,
            Self::Dark => 8,
            Self::Xp => 6,
            Self::MacOs => 7,
        }
    }
    /// Classic mode follows the paper. Other themes keep their own window decorations.
    pub fn reader_palette(self, paper: u32, ink: u32) -> Palette {
        if self != Self::Light {
            return *self.palette();
        }
        // Match QColor::lightnessF() < 0.5, including intermediate animated colors.
        let [_, r, g, b] = paper.to_be_bytes();
        let dark = u16::from(r.max(g).max(b)) + u16::from(r.min(g).min(b)) < 255;
        let mut p = *if dark {
            Self::Dark.palette()
        } else {
            self.palette()
        };
        p.window = paper;
        p.sidebar = paper;
        p.title = paper;
        p.text = ink;
        p.title_text = ink;
        p
    }

    pub const fn palette(self) -> &'static Palette {
        match self {
            Self::Light => &Palette {
                window: 0xf6f4ef,
                base: 0xffffff,
                text: 0x2b2622,
                muted: 0x5a5148,
                accent: 0x7a5230,
                accent_text: 0xffffff,
                hover: 0xe6e4df,
                selected: 0xe3dacf,
                border: 0xd2d0ca,
                frame: 0x9b9793,
                frame_inactive: 0xc3c0bc,
                frame_width: 1,
                title: 0xf6f4ef,
                title_text: 0x2b2622,
                sidebar: 0xf6f4ef,
            },
            Self::Dark => &Palette {
                window: 0x262626,
                base: 0x313131,
                text: 0xc8c4bc,
                muted: 0xa09a90,
                accent: 0xd9a86c,
                accent_text: 0x1e1e1e,
                hover: 0x373634,
                selected: 0x504333,
                border: 0x454441,
                frame: 0x6f6d6a,
                frame_inactive: 0x4f4e4c,
                frame_width: 1,
                title: 0x262626,
                title_text: 0xc8c4bc,
                sidebar: 0x262626,
            },
            Self::Xp => &Palette {
                window: 0xece9d8,
                base: 0xffffff,
                text: 0x222222,
                muted: 0x5f5c4d,
                accent: 0x316ac5,
                accent_text: 0xffffff,
                hover: 0xeef3ff,
                selected: 0xc4d8fa,
                border: 0x7f9db9,
                frame: 0x0a4fc4,
                frame_inactive: 0x7a96df,
                frame_width: 3,
                title: 0x0a5ad8,
                title_text: 0xffffff,
                sidebar: 0xd6dff7,
            },
            Self::MacOs => &Palette {
                window: 0xededed,
                base: 0xffffff,
                text: 0x1e1e1e,
                muted: 0x4a4a4a,
                accent: 0x2f6cc0,
                accent_text: 0xffffff,
                hover: 0xf7f7f7,
                selected: 0xc3d9f4,
                border: 0xa6a6a6,
                frame: 0x7d7d7d,
                frame_inactive: 0xb0b0b0,
                frame_width: 1,
                title: 0xd8d8d8,
                title_text: 0x1e1e1e,
                sidebar: 0xdfe5ed,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn themes_match_qt_definitions() {
        let source = include_str!("../../../src/ui/app_theme.cpp");
        let background = include_str!("../../../src/ui/reading_background.cpp");
        for theme in Theme::ALL {
            let body = source
                .split_once(&format!("{{\"{}\"", theme.id()))
                .unwrap()
                .1
                .split('}')
                .next()
                .unwrap()
                .to_ascii_lowercase();
            assert!(body.contains(&theme.name().to_ascii_lowercase()));
            let p = theme.palette();
            let mut rest = body.as_str();
            for color in [p.window, p.base, p.text, p.muted, p.accent, p.accent_text] {
                rest = rest.split_once(&format!("#{color:06x}")).unwrap().1;
            }
            let paper = rest.split('"').nth(2).unwrap();
            assert!(background.contains(&format!(
                "\"{paper}\", \"{}\"",
                crate::background::PAPERS[theme.default_background()].0
            )));
            assert_eq!(serde_json::to_value(theme).unwrap(), theme.id());
        }
    }
    #[test]
    fn caption_controls_are_in_bounds_and_do_not_overlap() {
        for theme in Theme::ALL {
            let bar = theme.caption(660.);
            let mut end = 0.;
            for (_, start) in bar.buttons {
                assert!(start >= end);
                end = start + bar.button_width;
            }
            assert!(end <= 660.);
        }
        assert_eq!(resize_edge(2., 3., 660., 430.), Some(Edge::NorthWest));
        assert_eq!(resize_edge(400., 18., 660., 430.), None);
    }
}
