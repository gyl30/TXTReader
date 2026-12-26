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
pub mod tracking;

pub use desktop::Desktop;
pub use filename::display_name;
pub use layout::{Anchor, block_starts};
use serde::Serialize;
use std::{ops::Range, path::PathBuf};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize)]
pub enum Tab {
    #[default]
    Recent,
    Chapters,
    Marks,
    Matches,
}

#[derive(Clone, Debug)]
pub enum Action {
    Open(PathBuf),
    Tab(Tab),
    Item(usize),
    ListPage(i32),
    ToggleSidebar,
    Chapter(i32),
    Page(i32),
    HalfPage(i32),
    Lines(i32),
    Home,
    End,
    Jump(f32),
    Search(String),
    NextMatch(bool),
    ToggleMark,
    ToggleMarkAt { line: Range<usize>, revision: u64 },
    DeleteMark,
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
    Resize { width: f32, height: f32 },
}

#[derive(Clone, Debug, Serialize)]
pub struct Screen {
    pub title: String,
    pub body: String,
    pub status: String,
    pub items: std::sync::Arc<Vec<String>>,
    pub items_revision: u64,
    pub body_revision: u64,
    pub book_revision: u64,
    pub can_prev_group: bool,
    pub can_next_group: bool,
    pub marked: bool,
    /// Sorted byte offsets relative to this snapshot's body.
    pub bookmarks: Vec<usize>,
    pub busy: bool,
    pub clear_count: usize,
    pub clear_pending: bool,
    pub match_bg: u32,
    pub match_fg: u32,
    pub match_tint: u32,
    pub active_hit: Option<usize>,
    pub selected: Option<usize>,
    pub tab: Tab,
    pub sidebar: bool,
    pub font_family: String,
    pub font_size: f32,
    pub line_spacing: f32,
    pub letter_spacing: f32,
    pub width: f32,
    pub paper: u32,
    pub ink: u32,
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
    pub highlights: Vec<Range<usize>>,
}

#[cfg(all(feature = "tray", target_os = "linux"))]
pub mod tray;
