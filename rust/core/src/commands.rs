//! Shared labels and availability for actions rendered by different widget toolkits.
use crate::{Action, Screen, Tab};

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
            Action::DeleteMark => {
                self.sidebar
                    && !self.fullscreen
                    && self.tab == Tab::Marks
                    && self.selected.is_some()
            }
            Action::ClearRecent => self.tab == Tab::Recent && self.clear_count > 0,
            Action::ListPage(n) if *n < 0 => self.can_prev_group,
            Action::ListPage(_) => self.can_next_group,
            Action::Background => !self.dynamic,
            Action::NextMatch(_) => self.has_matches,
            Action::Speed(_) => self.scrolling,
            Action::Chapter(_) | Action::ToggleMark | Action::Auto => self.loaded,
            _ => true,
        }
    }
}
