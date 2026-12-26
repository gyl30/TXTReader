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
    pub fn app_icon_svg(self) -> String {
        let p = self.palette();
        match self {
            Self::Light | Self::Dark => {
                include_str!("../../../../src/ui/themes/icons/flat/app.svg")
                    .replace("@accent", &format!("#{:06X}", p.accent))
                    .replace("@on_accent", &format!("#{:06X}", p.accent_text))
            }
            Self::Xp => include_str!("../../../../src/ui/themes/icons/xp/app.svg").to_owned(),
            Self::MacOs => include_str!("../../../../src/ui/themes/icons/macos/app.svg").to_owned(),
        }
    }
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
    pub fn title_stops(self, active: bool) -> &'static [(f32, u32)] {
        match (self, active) {
            (Self::Xp, true) => &[
                (0., 0x3c8cf6),
                (0.08, 0x2d74ea),
                (0.18, 0x1462dd),
                (0.55, 0x0a5ad8),
                (0.88, 0x0853cf),
                (1., 0x0640ae),
            ],
            (Self::Xp, false) => &[(0., 0xa6b9ef), (0.2, 0x8fa6e6), (1., 0x7a96df)],
            (Self::MacOs, true) => &[(0., 0xededed), (0.05, 0xdedede), (1., 0xcdcdcd)],
            (Self::MacOs, false) => &[(0., 0xf1f1f1), (1., 0xe0e0e0)],
            _ => &[],
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Edge {
    North,
    South,
    East,
    West,
    NorthEast,
    NorthWest,
    SouthEast,
    SouthWest,
}

pub fn resize_edge(x: f32, y: f32, width: f32, height: f32) -> Option<Edge> {
    use Edge::*;
    if x < 0. || y < 0. || x >= width || y >= height {
        return None;
    }
    let left = x < 4.;
    let right = x >= width - 4.;
    let top = y < 4.;
    let bottom = y >= height - 4.;
    match (left, right, top, bottom) {
        (true, _, true, _) => Some(NorthWest),
        (_, true, true, _) => Some(NorthEast),
        (true, _, _, true) => Some(SouthWest),
        (_, true, _, true) => Some(SouthEast),
        (_, _, true, _) => Some(North),
        (_, _, _, true) => Some(South),
        (true, _, _, _) => Some(West),
        (_, true, _, _) => Some(East),
        _ => None,
    }
}
