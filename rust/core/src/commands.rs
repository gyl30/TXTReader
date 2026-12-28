//! Shared labels and availability for actions rendered by different widget toolkits.
use crate::{Action, Screen, Tab, background::PAPERS, theme::Theme};
use std::{
    path::PathBuf,
    time::{Duration, Instant},
};

#[cfg(feature = "file-drop")]
mod file_drop;
#[cfg(feature = "file-drop")]
pub use file_drop::dropped_uri;
#[cfg(all(feature = "file-drop", any(windows, target_os = "macos")))]
pub use file_drop::native_path as dropped_native_path;

pub fn dropped_file(path: PathBuf) -> Result<PathBuf, Notice> {
    if path
        .as_os_str()
        .as_encoded_bytes()
        .last_chunk::<4>()
        .is_some_and(|suffix| suffix.eq_ignore_ascii_case(b".txt"))
    {
        Ok(path)
    } else {
        Err(Notice::new(
            "请拖拽 txt 格式的文本文件".into(),
            Duration::from_secs(3),
        ))
    }
}

/// Temporary feedback shown in place of the current chapter title.
#[derive(Clone, Debug)]
pub struct Notice {
    pub text: String,
    pub until: Instant,
}

impl Notice {
    fn new(text: String, duration: Duration) -> Self {
        Self {
            text,
            until: Instant::now() + duration,
        }
    }

    pub fn chapters(count: usize) -> Self {
        Self::new(format!("找到 {count} 个章节"), Duration::from_secs(3))
    }

    pub fn results(count: usize) -> Self {
        Self::new(format!("找到 {count} 个结果"), Duration::from_secs(3))
    }

    pub fn bookmark(added: bool) -> Self {
        let text = if added {
            "已添加书签"
        } else {
            "已删除书签"
        };
        Self::new(text.into(), Duration::from_millis(1500))
    }

    pub fn theme(theme: Theme) -> Self {
        Self::new(
            format!("主题：{}", theme.name()),
            Duration::from_millis(1500),
        )
    }

    pub fn background(index: usize) -> Self {
        Self::new(
            format!("背景：{}", PAPERS[index].0),
            Duration::from_millis(1500),
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group {
    Reading,
    Search,
    Appearance,
    Scrolling,
    Sidebar,
}

pub struct Command {
    pub group: Group,
    pub label: &'static str,
    pub shortcut: &'static str,
    pub action: Action,
}

impl Command {
    const fn new(
        group: Group,
        label: &'static str,
        shortcut: &'static str,
        action: Action,
    ) -> Self {
        Self {
            group,
            label,
            shortcut,
            action,
        }
    }
}

use Group::*;
pub const EMPTY_BOOKMARKS: &str = "还没有书签\n在正文上点右键添加，或按 M";
pub const NO_RESULTS: &str = "找到 0 个结果";
pub const EMPTY_MATCHES: &str = "没有搜索结果\n按 / 搜索全文";

pub const READING: [Command; 4] = [
    Command::new(Reading, "目录", "", Action::ToggleSidebar),
    Command::new(Reading, "上章", "[[", Action::Chapter(-1)),
    Command::new(Reading, "下章", "]]", Action::Chapter(1)),
    Command::new(Reading, "添加书签", "M", Action::ToggleMark),
];
pub const MATCHES: [Command; 2] = [
    Command::new(Search, "上一个", "Shift+N", Action::NextMatch(true)),
    Command::new(Search, "下一个", "N", Action::NextMatch(false)),
];
pub const TABS: [Command; 3] = [
    Command::new(Sidebar, "目录", "", Action::Tab(Tab::Chapters)),
    Command::new(Sidebar, "书签", "'", Action::Tab(Tab::Marks)),
    Command::new(Sidebar, "搜索", "", Action::Tab(Tab::Matches)),
];
pub const APPEARANCE: [Command; 11] = [
    Command::new(Appearance, "字号−", "", Action::Font(-1)),
    Command::new(Appearance, "字号+", "", Action::Font(1)),
    Command::new(Appearance, "行距−", "", Action::Spacing(-1)),
    Command::new(Appearance, "行距+", "", Action::Spacing(1)),
    Command::new(Appearance, "字距−", "", Action::LetterSpacing(-1)),
    Command::new(Appearance, "字距+", "", Action::LetterSpacing(1)),
    Command::new(Appearance, "行宽−", "", Action::Width(-1)),
    Command::new(Appearance, "行宽+", "", Action::Width(1)),
    Command::new(Appearance, "主题", "", Action::Theme),
    Command::new(Appearance, "纸色", "", Action::Background),
    Command::new(Appearance, "动态背景", "", Action::Dynamic),
];
pub const SPEED: [Command; 2] = [
    Command::new(Scrolling, "减速", "", Action::Speed(-1)),
    Command::new(Scrolling, "加速", "", Action::Speed(1)),
];

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum JumpKey {
    BookStart,
    PreviousChapter,
    NextChapter,
}

pub enum JumpSequence {
    Pass,
    Consumed,
    Complete(JumpKey),
}

impl JumpSequence {
    pub fn press(prefix: &mut Option<JumpKey>, key: Option<JumpKey>) -> Self {
        match (prefix.take(), key) {
            (None, None) => Self::Pass,
            (None, Some(key)) => {
                *prefix = Some(key);
                Self::Consumed
            }
            (Some(first), Some(last)) if first == last => Self::Complete(first),
            (Some(_), _) => Self::Consumed,
        }
    }
}

pub fn chapter_target(current: usize, delta: isize, count: usize) -> Option<usize> {
    current
        .checked_add_signed(delta)
        .filter(|&i| i < count && i != current)
}

pub fn clear_label(count: usize, pending: bool) -> String {
    let verb = if pending {
        "确认清空"
    } else {
        "清空最近"
    };
    format!("{verb}（{count}）")
}

pub fn mark_label(marked: bool) -> &'static str {
    if marked {
        "取消书签"
    } else {
        "添加书签"
    }
}

impl Screen {
    pub fn clear_label(&self) -> String {
        clear_label(self.clear_count, self.clear_pending)
    }
    pub fn mark_label(&self) -> &'static str {
        mark_label(self.marked)
    }
    pub fn paged(&self) -> bool {
        self.can_prev_group || self.can_next_group
    }
    pub fn enabled(&self, action: &Action) -> bool {
        match action {
            Action::DeleteMark => self.sidebar && self.tab == Tab::Marks && self.selected.is_some(),
            Action::ClearRecent => self.tab == Tab::Recent && self.clear_count > 0,
            Action::ListPage(n) if *n < 0 => self.can_prev_group,
            Action::ListPage(_) => self.can_next_group,
            Action::Background => !self.dynamic,
            Action::NextMatch(_) => self.has_matches,
            Action::Speed(_) => self.scrolling,
            Action::ToggleSidebar | Action::Chapter(_) | Action::ToggleMark | Action::Auto => {
                self.loaded
            }
            _ => true,
        }
    }
}

pub fn keep_search_open(fullscreen: bool, query: &str) -> bool {
    !fullscreen && !query.is_empty()
}

/// Holding down a toggle must not immediately undo it. Navigation still repeats.
pub fn toggle_shortcut(key: &str, ctrl: bool) -> bool {
    matches!((key, ctrl), ("f5" | "f11", false) | ("p", true))
}

pub fn window_shortcut(key: &str, ctrl: bool) -> bool {
    toggle_shortcut(key, ctrl) || matches!((key, ctrl), ("o" | "r", true))
}
