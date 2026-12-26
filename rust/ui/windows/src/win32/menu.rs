use super::{FIRST_ACTION, FONT_FAMILY, OPEN, RESET_FONT, RULE};
use txtreader_core::{Action, Action::*, Screen, Tab};
use windows::{
    Win32::UI::WindowsAndMessaging::*,
    core::{HSTRING, Result, w},
};

const MENU: &[(&str, &[(Action, &str)])] = &[
    (
        "文件",
        &[
            (Action::Tab(Tab::Recent), "最近阅读"),
            (ClearRecent, "清空最近记录"),
        ],
    ),
    (
        "导航",
        &[
            (ToggleSidebar, "显示／隐藏侧栏"),
            (Action::Tab(Tab::Chapters), "目录"),
            (Action::Tab(Tab::Marks), "书签列表   '"),
            (Action::Tab(Tab::Matches), "搜索结果"),
            (ListPage(-1), "上一组"),
            (ListPage(1), "下一组"),
            (Home, "开头   gg"),
            (End, "末尾   G"),
        ],
    ),
    (
        "书签",
        &[
            (ToggleMark, "添加／移除   m"),
            (DeleteMark, "删除   Delete"),
        ],
    ),
    (
        "阅读",
        &[
            (Auto, "自动滚动   F5"),
            (Speed(-1), "减速"),
            (Speed(1), "加速"),
            (Fullscreen, "全屏   Ctrl+P"),
        ],
    ),
    (
        "排版",
        &[
            (Font(-1), "减小字号"),
            (Font(1), "增大字号"),
            (Spacing(-1), "减小行距"),
            (Spacing(1), "增大行距"),
            (LetterSpacing(-1), "减小字距"),
            (LetterSpacing(1), "增大字距"),
            (Width(-1), "缩窄正文"),
            (Width(1), "加宽正文"),
            (Background, "更换背景"),
            (Dynamic, "动态背景"),
            (Theme, "切换主题"),
        ],
    ),
];

// Command IDs stay fixed even when optional menu entries are absent.
pub(super) fn update(bar: HMENU, s: &Screen) -> Result<()> {
    unsafe {
        let mut id = FIRST_ACTION;
        for (index, &(title, items)) in MENU.iter().enumerate() {
            let mut menu = GetSubMenu(bar, index as i32);
            if menu.is_invalid() {
                menu = CreatePopupMenu()?;
                AppendMenuW(bar, MF_POPUP, menu.0 as usize, &HSTRING::from(title))?;
            }
            while GetMenuItemCount(Some(menu)) > 0 {
                RemoveMenu(menu, 0, MF_BYPOSITION)?;
            }
            if title == "文件" {
                AppendMenuW(menu, MF_STRING, OPEN, w!("打开   Ctrl+O"))?;
            }
            for (action, caption) in items {
                let item_id = id;
                id += 1;
                let enabled = s.enabled(action);
                if matches!(action, ClearRecent | Speed(_)) && !enabled
                    || matches!(action, ListPage(_)) && !s.paged()
                    || matches!(action, DeleteMark) && s.tab != Tab::Marks
                {
                    continue;
                }
                let label = match action {
                    ClearRecent => s.clear_label(),
                    ToggleMark => format!("{}   M", s.mark_label()),
                    Auto if s.scrolling => "暂停滚动   F5".into(),
                    _ => (*caption).into(),
                };
                let flag = if enabled { MF_ENABLED } else { MF_GRAYED };
                AppendMenuW(menu, MF_STRING | flag, item_id, &HSTRING::from(label))?;
            }
            if title == "排版" {
                AppendMenuW(menu, MF_STRING, FONT_FAMILY, w!("选择字体…"))?;
                AppendMenuW(menu, MF_STRING, RESET_FONT, w!("恢复默认字体"))?;
            }
            if title == "排版" && s.loaded {
                AppendMenuW(menu, MF_STRING, RULE, w!("章节规则   Ctrl+R"))?;
            }
        }
        Ok(())
    }
}

pub(super) fn state(s: &Screen) -> impl PartialEq {
    (
        s.tab,
        s.loaded,
        s.marked,
        s.clear_count,
        s.clear_pending,
        s.can_prev_group,
        s.can_next_group,
        s.scrolling,
        s.dynamic,
        s.selected.is_some(),
    )
}

pub(super) fn actions() -> Vec<Action> {
    MENU.iter()
        .flat_map(|(_, items)| items.iter().map(|(a, _)| a.clone()))
        .collect()
}
