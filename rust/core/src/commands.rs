//! Reader commands, labels and availability.
use crate::{Action, Screen, Tab, background::PAPERS, theme::Theme};
use std::{
    path::PathBuf,
    time::{Duration, Instant},
};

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
    pub(crate) search: bool,
}

impl Notice {
    fn new(text: String, duration: Duration) -> Self {
        Self {
            text,
            until: Instant::now() + duration,
            search: false,
        }
    }

    pub fn chapters(count: usize) -> Self {
        Self::new(format!("找到 {count} 个章节"), Duration::from_secs(3))
    }

    pub fn results(count: usize) -> Self {
        Self {
            search: true,
            ..Self::new(format!("找到 {count} 个结果"), Duration::from_secs(3))
        }
    }

    pub fn bookmark(added: bool) -> Self {
        if added {
            Self::new("已添加书签".into(), Duration::from_millis(1500))
        } else {
            let key = if cfg!(target_os = "macos") {
                "⌘Z"
            } else {
                "Ctrl+Z"
            };
            Self::new(
                format!("已删除书签，按 {key} 撤销"),
                crate::history::UNDO_WINDOW,
            )
        }
    }

    pub fn restored_bookmark() -> Self {
        Self::new("已恢复书签".into(), Duration::from_millis(1500))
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

pub const EMPTY_BOOKMARKS: &str = "还没有书签\n在正文上点右键添加，或按 M";
pub const EMPTY_MATCHES: &str = "没有搜索结果\n按 / 搜索全文";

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
    pub fn paged(&self) -> bool {
        self.can_prev_group || self.can_next_group
    }
    pub fn enabled(&self, action: &Action) -> bool {
        match action {
            Action::DeleteMarkAt(i) => {
                self.sidebar && self.tab == Tab::Marks && *i < self.items.len()
            }
            Action::DeleteMark => self.sidebar && self.tab == Tab::Marks && self.selected.is_some(),
            Action::ClearRecent => self.tab == Tab::Recent && self.clear_count > 0,
            Action::OpenRecent(index) => *index < self.recent_files.len(),
            Action::ListPage(n) if *n < 0 => self.can_prev_group,
            Action::ListPage(_) => self.can_next_group,
            Action::Background => self.loaded && !self.dynamic,
            Action::Dynamic => self.loaded,
            Action::NextMatch(_) => self.has_matches,
            Action::ToggleSidebar | Action::Chapter(_) | Action::ToggleMark | Action::Auto => {
                self.loaded
            }
            _ => true,
        }
    }
}
