use super::Theme;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CaptionButton {
    Close,
    Minimize,
    Maximize,
}

impl CaptionButton {
    pub fn light(self) -> u32 {
        match self {
            Self::Close => 0xf57468,
            Self::Minimize => 0xf9c54a,
            Self::Maximize => 0x8dd664,
        }
    }
}

/// Title bar geometry in logical pixels, matching src/ui/app_theme.cpp.
pub struct CaptionLayout {
    pub height: f32,
    pub button_width: f32,
    pub button_height: f32,
    pub buttons: [(CaptionButton, f32); 3],
}

impl Theme {
    pub fn app_icon(self) -> &'static [u8; 4096] {
        match self {
            Self::Light => include_bytes!("icons/light.rgba"),
            Self::Dark => include_bytes!("icons/dark.rgba"),
            Self::Xp => include_bytes!("icons/xp.rgba"),
            Self::MacOs => include_bytes!("icons/macos.rgba"),
        }
    }
    pub fn caption(self, width: f32) -> CaptionLayout {
        use CaptionButton::*;
        match self {
            Self::MacOs => CaptionLayout {
                height: 30.,
                button_width: 20.,
                button_height: 22.,
                buttons: [(Close, 9.), (Minimize, 30.), (Maximize, 51.)],
            },
            Self::Xp => CaptionLayout {
                height: 34.,
                button_width: 28.,
                button_height: 26.,
                buttons: [
                    (Minimize, width - 92.),
                    (Maximize, width - 62.),
                    (Close, width - 32.),
                ],
            },
            _ => CaptionLayout {
                height: 36.,
                button_width: 46.,
                button_height: 36.,
                buttons: [
                    (Minimize, width - 138.),
                    (Maximize, width - 92.),
                    (Close, width - 46.),
                ],
            },
        }
    }
}
