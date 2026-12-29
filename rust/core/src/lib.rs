pub mod background;
pub mod book;
pub mod commands;
mod desktop;
mod filename;
#[cfg(test)]
mod fuzz;
pub mod history;
pub mod jobs;
mod layout;
pub mod search;
pub mod theme;
pub mod toolbar;
pub mod tracking;
#[cfg(all(target_os = "linux", feature = "x11"))]
pub mod x11;

pub const APPLICATION_TITLE: &str = "TXT 小说阅读器";

pub use desktop::Desktop;
pub use filename::display_name;
pub use layout::{Anchor, block_starts, paragraph_ranges};
use serde::Serialize;
use std::{
    ops::Range,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
};

/// One measurement belongs to one rendered page. Discarding the page also
/// detaches any callbacks still holding its previous measurement.
#[derive(Clone, Debug, Default)]
pub struct VisiblePage(Arc<AtomicUsize>);

impl VisiblePage {
    /// UTF-8 offset of the first row that did not fit completely.
    pub fn report(&self, end: usize) -> bool {
        end != 0 && self.0.swap(end, Ordering::Relaxed) != end
    }

    fn end(&self, body: &str) -> Option<usize> {
        let end = self.0.load(Ordering::Relaxed);
        (end > 0 && body.is_char_boundary(end)).then_some(end)
    }
}

impl Screen {
    pub fn text_height(&self) -> f32 {
        self.font_size * history::FONT_LINE_RATIO
    }

    pub fn line_height(&self) -> f32 {
        self.text_height() * self.line_spacing
    }

    pub fn paragraph_gap(&self) -> f32 {
        history::paragraph_gap(self.font_size)
    }

    pub fn heading_space(&self) -> f32 {
        0.
    }

    pub fn heading_ranges(&self) -> impl Iterator<Item = Range<usize>> + '_ {
        self.headings.iter().map(|&start| {
            let rest = &self.body[start..];
            start..start + rest.find('\n').unwrap_or(rest.len())
        })
    }

    pub fn report_visible(&self, end: usize) {
        self.visible.report(end);
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize)]
#[cfg_attr(
    all(target_os = "linux", feature = "tray", feature = "x11"),
    derive(serde::Deserialize)
)]
pub enum Tab {
    #[default]
    Recent,
    Chapters,
    Marks,
    Matches,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScrollUnit {
    Line,
    HalfPage,
    Page,
}

#[derive(Clone, Debug)]
pub enum Action {
    Open(PathBuf),
    OpenRecent(usize),
    DropFile(PathBuf),
    Tab(Tab),
    Item(usize),
    ListPage(i32),
    ToggleSidebar,
    SidebarWidth(f32),
    Chapter(i32),
    Page(i32),
    Lines(i32),
    /// Signed logical pixels. Positive deltas advance through the book.
    ScrollPixels(f64),
    Scroll {
        unit: ScrollUnit,
        backwards: bool,
    },
    Home,
    End,
    Jump(f32),
    Search(String),
    NextMatch(bool),
    ToggleMark,
    ToggleMarkAt {
        line: Range<usize>,
        revision: u64,
    },
    DeleteMark,
    UndoBookmark,
    DeleteMarkAt(usize),
    Rule(String),
    FontFamily(String),
    Font(i32),
    Spacing(i32),
    LetterSpacing(i32),
    Width(i32),
    Speed(i32),
    Theme,
    Background,
    Dynamic,
    Fullscreen,
    Auto,
    Tick,
    ClearRecent,
    CancelClearRecent,
    Resize {
        width: f32,
        height: f32,
    },
}

/// Display-only labels. Opening an item uses the original OS path in History.
#[derive(Clone, Debug, Serialize)]
pub struct RecentFile {
    pub name: String,
    pub path: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct Screen {
    pub title: String,
    pub body: Arc<str>,
    #[serde(skip)]
    pub visible: VisiblePage,
    pub indent: bool,
    pub headings: Arc<[usize]>,
    pub status: String,
    pub chapter_label: String,
    pub progress_label: String,
    pub search_label: String,
    pub items: Arc<Vec<String>>,
    pub item_hints: Arc<Vec<String>>,
    pub empty_hint: &'static str,
    pub items_revision: u64,
    pub body_revision: u64,
    pub book_revision: u64,
    pub can_prev_group: bool,
    pub can_next_group: bool,
    pub marked: bool,
    /// Sorted byte offsets relative to this snapshot's body.
    pub bookmarks: Vec<usize>,
    pub busy: bool,
    pub recent_files: Arc<Vec<RecentFile>>,
    pub clear_count: usize,
    pub clear_pending: bool,
    pub match_bg: u32,
    pub match_fg: u32,
    pub match_tint: u32,
    pub active_hit: Option<usize>,
    pub selected: Option<usize>,
    pub tab: Tab,
    pub sidebar: bool,
    pub sidebar_width: f32,
    pub font_family: String,
    pub font_size: f32,
    pub line_spacing: f32,
    pub letter_spacing: f32,
    pub width: f32,
    pub paper: u32,
    pub ink: u32,
    pub heading_ink: u32,
    pub theme: theme::Theme,
    pub fullscreen: bool,
    pub scrolling: bool,
    pub scroll_y: f32,
    pub dynamic: bool,
    pub rule: String,
    pub query: String,
    pub has_matches: bool,
    pub progress: f32,
    pub loaded: bool,
    pub highlights: Arc<[Range<usize>]>,
}

#[cfg(all(feature = "tray", target_os = "linux"))]
pub mod tray;
