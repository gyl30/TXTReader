//! Shared command order, semantics and SVG sources for the single-row reader toolbar.
use crate::{Action, Screen, Tab};

pub const MIN_WIDTH: u32 = 720;
pub const MIN_HEIGHT: u32 = 430;
pub const DEFAULT_WIDTH: u32 = 1024;
pub const HEIGHT: u32 = 41;
pub const ICON_WIDTH: u32 = 28;
pub const SEARCH_MIN: u32 = 80;
pub const SEARCH_MAX: u32 = 150;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash, serde::Serialize, serde::Deserialize)]
pub enum Tool {
    Open,
    Recent,
    Contents,
    Font,
    FontUp,
    FontDown,
    LineUp,
    LineDown,
    LetterUp,
    LetterDown,
    Scroll,
    Faster,
    Slower,
    Dynamic,
    Background,
    Theme,
    Previous,
    Next,
}

macro_rules! icon {
    ($name:literal) => {
        include_str!(concat!(
            "../../../src/ui/themes/icons/toolbar/",
            $name,
            ".svg"
        ))
    };
}

impl Tool {
    pub const ALL: [Self; 18] = {
        use Tool::*;
        [
            Open, Recent, Contents, Font, FontUp, FontDown, LineUp, LineDown, LetterUp, LetterDown,
            Scroll, Faster, Slower, Dynamic, Background, Theme, Previous, Next,
        ]
    };

    pub const fn separator_before(self) -> bool {
        matches!(self, Self::Font | Self::Scroll | Self::Dynamic)
    }

    pub const fn label(self, scrolling: bool) -> &'static str {
        use Tool::*;
        match self {
            Open => "打开",
            Recent => "最近",
            Contents => "目录",
            Font => "设置字体",
            FontUp => "字体+",
            FontDown => "字体-",
            LineUp => "行距+",
            LineDown => "行距-",
            LetterUp => "字距+",
            LetterDown => "字距-",
            Scroll if scrolling => "停止滚动",
            Scroll => "自动滚动",
            Faster => "加速",
            Slower => "减速",
            Dynamic => "动态背景",
            Background => "切换背景",
            Theme => "切换主题",
            Previous => "上一个",
            Next => "下一个",
        }
    }

    pub const fn hint(self, scrolling: bool, dynamic: bool) -> &'static str {
        match self {
            Self::Dynamic if dynamic => "关闭动态背景",
            Self::Dynamic => "开启动态背景",
            Self::Open => "打开（Ctrl+O）",
            Self::Theme => "切换主题（Ctrl+T）",
            Self::Scroll if scrolling => "停止滚动（F5）",
            Self::Scroll => "自动滚动（F5）",
            Self::Previous => "上一个搜索结果（Shift+N）",
            Self::Next => "下一个搜索结果（N）",
            _ => self.label(scrolling),
        }
    }

    pub fn enabled(self, loaded: bool, dynamic: bool, has_matches: bool) -> bool {
        use Tool::*;
        match self {
            Contents | Scroll | Dynamic => loaded,
            Background => loaded && !dynamic,
            Previous | Next => loaded && has_matches,
            _ => true,
        }
    }

    pub fn active(self, scrolling: bool, dynamic: bool) -> bool {
        (self == Self::Scroll && scrolling) || (self == Self::Dynamic && dynamic)
    }

    /// File and font pickers and the recent popup are owned by the toolkit.
    pub fn action(self) -> Option<Action> {
        use Tool::*;
        Some(match self {
            Open | Font | Recent => return None,
            Contents => Action::ToggleSidebar,
            FontUp => Action::Font(1),
            FontDown => Action::Font(-1),
            LineUp => Action::Spacing(1),
            LineDown => Action::Spacing(-1),
            LetterUp => Action::LetterSpacing(1),
            LetterDown => Action::LetterSpacing(-1),
            Scroll => Action::Auto,
            Faster => Action::Speed(1),
            Slower => Action::Speed(-1),
            Dynamic => Action::Dynamic,
            Background => Action::Background,
            Theme => Action::Theme,
            Previous => Action::NextMatch(true),
            Next => Action::NextMatch(false),
        })
    }

    pub const fn svg(self, scrolling: bool) -> &'static str {
        use Tool::*;
        match self {
            Open => icon!("open"),
            Recent => icon!("recent"),
            Contents => icon!("contents"),
            Font => icon!("font"),
            FontUp => icon!("font-larger"),
            FontDown => icon!("font-smaller"),
            LineUp => icon!("line-taller"),
            LineDown => icon!("line-shorter"),
            LetterUp => icon!("spacing-wider"),
            LetterDown => icon!("spacing-narrower"),
            Scroll if scrolling => icon!("stop"),
            Scroll => icon!("scroll"),
            Faster => icon!("faster"),
            Slower => icon!("slower"),
            Dynamic => icon!("animate"),
            Background => icon!("background"),
            Theme => icon!("theme"),
            Previous => icon!("previous"),
            Next => icon!("next"),
        }
    }

    pub fn colored_svg(self, scrolling: bool, color: u32) -> String {
        self.svg(scrolling)
            .replace("currentColor", &format!("#{:06x}", color & 0xffffff))
    }
}

impl Screen {
    pub fn tool_enabled(&self, tool: Tool) -> bool {
        tool.enabled(self.loaded, self.dynamic, self.has_matches)
    }

    pub fn show_tabs(&self) -> bool {
        self.tab != Tab::Chapters || self.has_matches
    }
}

/// Fixed cells for backends without synchronous text measurement (13 px UI font).
pub const fn text_width(tool: Tool) -> u32 {
    use Tool::*;
    match tool {
        Font | Scroll | Dynamic | Background | Theme => 62,
        Previous | Next => 50,
        FontUp | FontDown | LineUp | LineDown | LetterUp | LetterDown => 45,
        _ => 37,
    }
}

pub const TEXT_WIDTH: u32 = {
    let mut width = SEARCH_MIN + 12 + 3 * 8;
    let mut i = 0;
    while i < Tool::ALL.len() {
        width += text_width(Tool::ALL[i]);
        i += 1;
    }
    width
};

/// Reserve both margins and three separators before dividing up the remaining width.
pub fn search_width(width: u32) -> u32 {
    let fixed = if width < TEXT_WIDTH {
        ICON_WIDTH * Tool::ALL.len() as u32 + 36
    } else {
        TEXT_WIDTH - SEARCH_MIN
    };
    width.saturating_sub(fixed).clamp(SEARCH_MIN, SEARCH_MAX)
}

#[cfg(feature = "toolbar-raster")]
impl Tool {
    /// Straight RGBA for toolkits with bitmap-only controls. Only compiled-in SVGs are parsed.
    pub fn rgba(self, scrolling: bool, color: u32, size: u32) -> Vec<u8> {
        use std::sync::OnceLock;
        // Store only coverage, independent of theme or paper color. Each common
        // size has 18 command masks and a separate mask for the stop action.
        type Masks = [OnceLock<Vec<u8>>; Tool::ALL.len() + 1];
        static SMALL: Masks = [const { OnceLock::new() }; Tool::ALL.len() + 1];
        static LARGE: Masks = [const { OnceLock::new() }; Tool::ALL.len() + 1];
        let index = if self == Tool::Scroll && scrolling {
            Tool::ALL.len()
        } else {
            self as usize
        };
        let mask = || {
            use resvg::{
                tiny_skia::{Pixmap, Transform},
                usvg::Tree,
            };
            let tree =
                Tree::from_str(self.svg(scrolling), &Default::default()).expect("toolbar SVG");
            let mut pixels = Pixmap::new(size, size).expect("toolbar icon size");
            let scale = size as f32 / tree.size().width();
            resvg::render(
                &tree,
                Transform::from_scale(scale, scale),
                &mut pixels.as_mut(),
            );
            pixels
                .pixels()
                .iter()
                .map(|pixel| pixel.alpha())
                .collect::<Vec<_>>()
        };
        let other;
        let alpha = match size {
            18 => SMALL[index].get_or_init(mask),
            36 => LARGE[index].get_or_init(mask),
            _ => {
                other = mask();
                &other
            }
        };
        let [_, r, g, b] = color.to_be_bytes();
        let mut data = Vec::with_capacity(alpha.len() * 4);
        for &a in alpha {
            data.extend_from_slice(&[r, g, b, a]);
        }
        data
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn command_row_fits_both_window_sizes() {
        let icons = ICON_WIDTH * Tool::ALL.len() as u32 + SEARCH_MIN + 12 + 3 * 8;
        assert!(icons <= MIN_WIDTH);
        assert_eq!(search_width(TEXT_WIDTH), SEARCH_MIN);
        assert_eq!(search_width(MIN_WIDTH), SEARCH_MAX);
        assert_eq!(search_width(u32::MAX), SEARCH_MAX);
        assert!(std::hint::black_box(TEXT_WIDTH) <= DEFAULT_WIDTH);
        assert_eq!(
            Tool::ALL.map(|t| t.label(false)).join(" "),
            "打开 最近 目录 设置字体 字体+ 字体- 行距+ 行距- 字距+ 字距- 自动滚动 加速 减速 动态背景 切换背景 切换主题 上一个 下一个"
        );
        assert!(!Tool::Background.enabled(true, true, false));
        assert!(Tool::Theme.enabled(false, true, false));
        assert!(!Tool::Dynamic.enabled(false, false, false));
        assert!(!Tool::Next.enabled(true, false, false));
    }

    #[cfg(feature = "toolbar-raster")]
    #[test]
    fn all_icons_render_and_have_distinct_shapes() {
        let mut icons = std::collections::HashSet::new();
        for (tool, active) in Tool::ALL
            .map(|t| (t, false))
            .into_iter()
            .chain([(Tool::Scroll, true)])
        {
            let pixels = tool.rgba(active, 0x123456, 36);
            assert!(pixels.chunks_exact(4).any(|p| p[3] > 128));
            assert!(icons.insert(pixels));
        }
    }
}
