mod appearance;
mod menu;
mod reading;
mod tray;

use std::{ffi::OsString, mem::size_of, os::windows::ffi::OsStringExt, path::PathBuf};
use txtreader_core::{Action, Desktop, Screen, Tab};
use windows::{
    Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        System::LibraryLoader::*,
        UI::{
            Controls::{
                DRAWITEMSTRUCT, Dialogs::*, EM_SETSEL, ICC_BAR_CLASSES, INITCOMMONCONTROLSEX,
                InitCommonControlsEx, ODT_BUTTON, RichEdit::*, TBM_SETPOS, TBM_SETRANGEMAX,
                TBS_NOTICKS, TRACKBAR_CLASSW,
            },
            Input::KeyboardAndMouse::*,
            Shell::{DragFinish, DragQueryFileW, HDROP},
            WindowsAndMessaging::*,
        },
    },
    core::{Error, HSTRING, PCWSTR, PWSTR, Result, w},
};

const OPEN: usize = 1;
const SEARCH: usize = 2;
const RULE: usize = 3;
const APPLY: usize = 4;
const LIST: usize = 5;
const PROGRESS: usize = 6;
const THEME: usize = 7;
const DISMISS: usize = 8;
const STATUS: usize = 9;
const FONT_FAMILY: usize = 10;
const RESET_FONT: usize = 11;
const START: usize = 12;
const WELCOME: usize = 13;
const EMPTY_HINT: usize = 14;
const QUERY: usize = 15;
// The SDK defines TBM_GETPOS as WM_USER, which windows-rs does not re-export.
const TBM_GETPOS: u32 = WM_USER;
const FIRST_ACTION: usize = 100;

use Action::*;
unsafe extern "system" fn procedure(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_DESTROY => {
                tray::remove(hwnd);
                PostQuitMessage(0);
            }
            WM_CLOSE if tray::hide(hwnd) => {}
            tray::CALLBACK => tray::event(hwnd, l.0 as u32),
            message if tray::restarted(message) => {
                if !tray::sync(hwnd) && !IsWindowVisible(hwnd).as_bool() {
                    tray::show(hwnd);
                }
            }
            WM_ERASEBKGND | WM_CTLCOLORSTATIC | WM_CTLCOLORLISTBOX | WM_CTLCOLOREDIT => {
                return appearance::panel(hwnd, msg, HDC(w.0 as *mut _));
            }
            WM_DRAWITEM if l.0 != 0 => {
                let item = &*(l.0 as *const DRAWITEMSTRUCT);
                if item.CtlType == ODT_BUTTON {
                    appearance::button(hwnd, item);
                    return LRESULT(1);
                }
                return DefWindowProcW(hwnd, msg, w, l);
            }
            WM_COMMAND if w.0 & 0xffff == QUERY && w.0 >> 16 == EN_CHANGE as usize => {
                if GetWindowTextLengthW(HWND(l.0 as _)) == 0 {
                    let _ = PostMessageW(Some(hwnd), WM_APP, WPARAM(QUERY), LPARAM(0));
                }
            }
            WM_COMMAND
                if w.0 >> 16 == 0
                    || ((w.0 & 0xffff) == LIST && w.0 >> 16 == LBN_SELCHANGE as usize) =>
            {
                let _ = PostMessageW(Some(hwnd), WM_APP, WPARAM(w.0 & 0xffff), LPARAM(0));
            }
            WM_HSCROLL if l.0 != 0 => {
                let _ = PostMessageW(Some(hwnd), WM_APP, WPARAM(PROGRESS), LPARAM(0));
            }
            WM_SIZE => {
                let _ = PostMessageW(Some(hwnd), WM_APP, WPARAM(0), LPARAM(0));
            }
            WM_GETMINMAXINFO => {
                (*(l.0 as *mut MINMAXINFO)).ptMinTrackSize = POINT { x: 640, y: 410 };
            }
            _ => return DefWindowProcW(hwnd, msg, w, l),
        }
        LRESULT(0)
    }
}

fn file_dialog(hwnd: HWND) -> Option<PathBuf> {
    let mut path = [0u16; 32768];
    let mut picker = OPENFILENAMEW {
        lStructSize: size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: hwnd,
        lpstrFile: PWSTR(path.as_mut_ptr()),
        nMaxFile: path.len() as u32,
        Flags: OFN_FILEMUSTEXIST | OFN_NOCHANGEDIR | OFN_PATHMUSTEXIST,
        ..Default::default()
    };
    if !unsafe { GetOpenFileNameW(&mut picker) }.as_bool() {
        return None;
    }
    let length = path.iter().position(|c| *c == 0)?;
    Some(OsString::from_wide(&path[..length]).into())
}

fn get_text(handle: HWND) -> String {
    unsafe {
        let mut text = vec![0; GetWindowTextLengthW(handle) as usize + 1];
        let len = GetWindowTextW(handle, &mut text);
        String::from_utf16_lossy(&text[..len as usize])
    }
}

fn set_text(handle: HWND, text: &str) {
    let _ = unsafe { SetWindowTextW(handle, &HSTRING::from(text)) };
}

fn child(parent: HWND, class: PCWSTR, caption: &str, id: usize, style: i32) -> Result<HWND> {
    unsafe {
        let handle = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            class,
            &HSTRING::from(caption),
            WS_CHILD
                | WS_VISIBLE
                | if matches!(id, STATUS | WELCOME) {
                    WINDOW_STYLE(0)
                } else {
                    WS_TABSTOP
                }
                | WINDOW_STYLE(style as u32),
            0,
            0,
            0,
            0,
            Some(parent),
            Some(HMENU(id as *mut _)),
            None,
            None,
        )?;
        let font = GetStockObject(DEFAULT_GUI_FONT);
        SendMessageW(handle, WM_SETFONT, Some(WPARAM(font.0 as usize)), None);
        Ok(handle)
    }
}

fn place(hwnd: HWND, x: i32, y: i32, w: i32, h: i32, visible: bool) {
    unsafe {
        let _ = ShowWindow(hwnd, if visible { SW_SHOW } else { SW_HIDE });
        if visible {
            let _ = MoveWindow(hwnd, x, y, w.max(1), h.max(1), true);
        }
    }
}

fn rgb(value: u32) -> COLORREF {
    COLORREF(value.swap_bytes() >> 8)
}

fn rich_text(hwnd: HWND, s: &Screen, replace: bool) {
    let mut fmt = CHARFORMAT2W::default();
    fmt.Base.cbSize = size_of::<CHARFORMAT2W>() as u32;
    fmt.Base.dwMask = CFM_FACE | CFM_SIZE | CFM_SPACING | CFM_COLOR | CFM_BACKCOLOR;
    fmt.Base.crTextColor = rgb(s.ink);
    fmt.Base.yHeight = (s.font_size * 15.) as i32;
    fmt.sSpacing = (s.letter_spacing * 15.).round() as i16;
    fmt.Base.dwEffects = CFE_AUTOBACKCOLOR;
    for (dest, ch) in fmt
        .Base
        .szFaceName
        .iter_mut()
        .take(31)
        .zip(reading::family(s).encode_utf16())
    {
        *dest = ch;
    }
    let mut spacing = PARAFORMAT2 {
        Base: PARAFORMAT {
            cbSize: size_of::<PARAFORMAT2>() as u32,
            dwMask: PFM_LINESPACING
                | PFM_SPACEAFTER
                | PFM_SPACEBEFORE
                | PFM_STARTINDENT
                | PFM_OFFSET,
            ..Default::default()
        },
        dySpaceAfter: (s.paragraph_gap() * 15.) as i32,
        bLineSpacingRule: 4,
        dyLineSpacing: (s.line_height() * 15.) as i32,
        ..Default::default()
    };
    unsafe {
        SendMessageW(hwnd, WM_SETREDRAW, Some(WPARAM(0)), None);
        let mut selection = CHARRANGE::default();
        if replace {
            set_text(hwnd, &s.body);
        } else {
            SendMessageW(
                hwnd,
                EM_EXGETSEL,
                None,
                Some(LPARAM(&raw mut selection as isize)),
            );
        }
        SendMessageW(
            hwnd,
            EM_SETCHARFORMAT,
            Some(WPARAM(SCF_ALL as usize)),
            Some(LPARAM(&fmt as *const _ as isize)),
        );
        let mut offset = 0;
        let mut position = 0;
        for line in s.body.split_inclusive('\n') {
            let indent = if offset == 0 {
                s.indent
            } else {
                s.headings.binary_search(&offset).is_err()
            };
            spacing.dySpaceBefore = if offset == 0 {
                (s.heading_space() * 15.) as i32
            } else {
                0
            };
            spacing.Base.dxStartIndent = if indent {
                (s.font_size * 30.) as i32
            } else {
                0
            };
            spacing.Base.dxOffset = -spacing.Base.dxStartIndent;
            SendMessageW(
                hwnd,
                EM_SETSEL,
                Some(WPARAM(position)),
                Some(LPARAM(position as isize)),
            );
            SendMessageW(
                hwnd,
                EM_SETPARAFORMAT,
                None,
                Some(LPARAM(&spacing as *const _ as isize)),
            );
            let end = position + line.encode_utf16().count();
            if s.heading_ink != s.ink && s.headings.binary_search(&offset).is_ok() {
                fmt.Base.crTextColor = rgb(s.heading_ink);
                SendMessageW(
                    hwnd,
                    EM_SETSEL,
                    Some(WPARAM(position)),
                    Some(LPARAM(end as isize)),
                );
                SendMessageW(
                    hwnd,
                    EM_SETCHARFORMAT,
                    Some(WPARAM(SCF_SELECTION as usize)),
                    Some(LPARAM(&fmt as *const _ as isize)),
                );
            }
            offset += line.len();
            position = end;
        }
        fmt.Base.dwEffects = CFE_EFFECTS::default();
        // RichEdit uses UTF-16 offsets. Count each span only once.
        let (mut byte, mut units) = (0, 0);
        for mark in &s.highlights {
            let active = s.active_hit == Some(mark.start);
            fmt.crBackColor = rgb(if active { s.match_bg } else { s.match_tint });
            fmt.Base.crTextColor = rgb(if active { s.match_fg } else { s.ink });
            let a = units + s.body[byte..mark.start].encode_utf16().count();
            let b = a + s.body[mark.clone()].encode_utf16().count();
            (byte, units) = (mark.end, b);
            SendMessageW(hwnd, EM_SETSEL, Some(WPARAM(a)), Some(LPARAM(b as isize)));
            SendMessageW(
                hwnd,
                EM_SETCHARFORMAT,
                Some(WPARAM(SCF_SELECTION as usize)),
                Some(LPARAM(&fmt as *const _ as isize)),
            );
        }
        SendMessageW(
            hwnd,
            EM_EXSETSEL,
            None,
            Some(LPARAM(&raw const selection as isize)),
        );
        SendMessageW(hwnd, WM_SETREDRAW, Some(WPARAM(1)), None);
        let _ = InvalidateRect(Some(hwnd), None, true);
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Editor {
    Find,
    Rule,
}

struct Button {
    handle: HWND,
    width: i32,
    id: usize,
}

struct Window {
    hwnd: HWND,
    menu: HMENU,
    restore: Option<RECT>,
    query: HWND,
    body: HWND,
    welcome: HWND,
    list: HWND,
    empty_hint: HWND,
    progress: HWND,
    status: HWND,
    theme: HWND,
    icon: Option<appearance::Icon>,
    buttons: Vec<Button>,
    actions: Vec<Action>,
    reader: Desktop,
    previous: Option<Screen>,
    editor: Option<Editor>,
}

impl Window {
    fn new() -> Result<Self> {
        unsafe {
            LoadLibraryExW(w!("Msftedit.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32)?;
            let instance = HINSTANCE(GetModuleHandleW(None)?.0);
            let class = WNDCLASSW {
                hInstance: instance,
                lpszClassName: w!("TXTReaderRustWin32"),
                lpfnWndProc: Some(procedure),
                hCursor: LoadCursorW(None, IDC_ARROW)?,
                hbrBackground: GetSysColorBrush(COLOR_BTNFACE),
                ..Default::default()
            };
            if RegisterClassW(&class) == 0 {
                return Err(Error::from_thread());
            }
            let mut actions = menu::actions();
            let menu = CreateMenu()?;
            let hwnd = CreateWindowExW(
                WS_EX_ACCEPTFILES,
                class.lpszClassName,
                w!("TXTReader"),
                WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                1080,
                760,
                None,
                Some(menu),
                Some(instance),
                None,
            )?;
            let mut buttons = Vec::new();
            let mut button = |id, caption: &str, width| -> Result<()> {
                buttons.push(Button {
                    handle: child(hwnd, w!("BUTTON"), caption, id, BS_OWNERDRAW)?,
                    width,
                    id,
                });
                Ok(())
            };
            button(OPEN, "打开", 56)?;
            button(START, "打开文件", 110)?;
            let welcome = child(
                hwnd,
                w!("STATIC"),
                "开始阅读\r\n选择一本 txt 小说，或者把文件拖进窗口。",
                WELCOME,
                0,
            )?;
            for (action, caption) in [
                (Action::Tab(Tab::Recent), "最近"),
                (ToggleSidebar, "目录"),
                (Chapter(-1), "上章"),
                (Chapter(1), "下章"),
                (Page(-1), "上页"),
                (Page(1), "下页"),
                (ToggleMark, "添加书签"),
            ] {
                button(
                    FIRST_ACTION + actions.len(),
                    caption,
                    if matches!(action, ToggleMark) { 90 } else { 56 },
                )?;
                actions.push(action);
            }
            button(SEARCH, "搜索", 56)?;
            let query = child(
                hwnd,
                w!("EDIT"),
                "",
                QUERY,
                ES_AUTOHSCROLL | WS_BORDER.0 as i32,
            )?;
            button(APPLY, "查找", 84)?;
            for cmd in txtreader_core::commands::MATCHES {
                button(FIRST_ACTION + actions.len(), cmd.label, 70)?;
                actions.push(cmd.action);
            }
            button(DISMISS, "关闭", 56)?;
            let body = child(
                hwnd,
                MSFTEDIT_CLASS,
                "",
                0,
                ES_MULTILINE | ES_READONLY | WS_VSCROLL.0 as i32,
            )?;
            let empty_hint = child(hwnd, w!("STATIC"), "", EMPTY_HINT, 0)?;
            let list = child(
                hwnd,
                w!("LISTBOX"),
                "",
                LIST,
                LBS_NOTIFY | LBS_NOINTEGRALHEIGHT | WS_VSCROLL.0 as i32,
            )?;
            InitCommonControlsEx(&INITCOMMONCONTROLSEX {
                dwSize: size_of::<INITCOMMONCONTROLSEX>() as u32,
                dwICC: ICC_BAR_CLASSES,
            })
            .ok()?;
            let progress = child(hwnd, TRACKBAR_CLASSW, "", PROGRESS, TBS_NOTICKS as i32)?;
            SendMessageW(
                progress,
                TBM_SETRANGEMAX,
                Some(WPARAM(1)),
                Some(LPARAM(10000)),
            );
            let status = child(hwnd, w!("STATIC"), "", STATUS, 0)?;
            let theme = child(hwnd, w!("BUTTON"), "切换主题", THEME, BS_OWNERDRAW)?;
            let _ = ShowWindow(hwnd, SW_SHOW);
            SetTimer(Some(hwnd), 1, 100, None);
            Ok(Self {
                hwnd,
                menu,
                restore: None,
                query,
                body,
                welcome,
                list,
                empty_hint,
                status,
                progress,
                theme,
                icon: None,
                buttons,
                actions,
                reader: Desktop::new(),
                previous: None,
                editor: None,
            })
        }
    }
    fn fullscreen(&mut self, enable: bool) -> Result<()> {
        if enable == self.restore.is_some() {
            return Ok(());
        }
        unsafe {
            let (bounds, style, menu) = if enable {
                let mut old = RECT::default();
                GetWindowRect(self.hwnd, &mut old)?;
                let monitor = MonitorFromWindow(self.hwnd, MONITOR_DEFAULTTONEAREST);
                let mut info = MONITORINFO {
                    cbSize: size_of::<MONITORINFO>() as u32,
                    ..Default::default()
                };
                GetMonitorInfoW(monitor, &mut info).ok()?;
                self.restore = Some(old);
                (info.rcMonitor, WS_POPUP, None)
            } else {
                (
                    self.restore.take().unwrap(),
                    WS_OVERLAPPEDWINDOW,
                    Some(self.menu),
                )
            };
            SetWindowLongPtrW(
                self.hwnd,
                GWL_STYLE,
                (style | WS_VISIBLE | WS_CLIPCHILDREN).0 as isize,
            );
            SetMenu(self.hwnd, menu)?;
            SetWindowPos(
                self.hwnd,
                None,
                bounds.left,
                bounds.top,
                bounds.right - bounds.left,
                bounds.bottom - bounds.top,
                SWP_FRAMECHANGED | SWP_NOZORDER,
            )?;
        }
        Ok(())
    }

    fn layout(&mut self, s: &Screen) -> Result<()> {
        let mut rect = RECT::default();
        unsafe {
            GetClientRect(self.hwnd, &mut rect)?;
        }
        let full = s.fullscreen;
        let sidebar = s.sidebar;
        let bar = if full { 0 } else { 45 };
        let extra = if self.editor.is_some() { 40 } else { 0 };
        let left = if sidebar {
            (s.sidebar_width as i32).min(rect.right / 2)
        } else {
            0
        };
        let width = (rect.right - left - 26).min(s.width as i32).max(1);
        let height = (rect.bottom - bar * 2 - extra - 18).max(1);
        let x = left + (rect.right - left - width) / 2;
        place(self.body, x, bar + extra + 9, width, height, s.loaded);
        let welcome_x = left + ((rect.right - left - 400) / 2).max(12);
        place(
            self.welcome,
            welcome_x,
            rect.bottom / 2 - 60,
            (rect.right - welcome_x - 10).min(400),
            48,
            !s.loaded,
        );
        let show_hint = !s.empty_hint.is_empty();
        place(
            self.list,
            6,
            bar + extra + 9,
            left - 10,
            height,
            sidebar && !show_hint,
        );
        place(
            self.empty_hint,
            10,
            bar + extra + 12,
            left - 18,
            height,
            sidebar && show_hint,
        );
        place(
            self.status,
            10,
            rect.bottom - 32,
            rect.right - 410,
            25,
            !full,
        );
        place(
            self.progress,
            rect.right - 230,
            rect.bottom - 36,
            220,
            28,
            !full && s.loaded,
        );
        place(
            self.theme,
            rect.right - 395,
            rect.bottom - 38,
            155,
            30,
            !full,
        );
        let find = self.editor == Some(Editor::Find);
        let query_width = rect.right - 166 - if find { 150 } else { 0 };
        place(self.query, 8, bar + 6, query_width, 28, extra > 0);
        let mut top = 8;
        let mut second = query_width + 13;
        for b in &self.buttons {
            if b.id == START {
                place(b.handle, welcome_x, rect.bottom / 2, b.width, 32, !s.loaded);
                continue;
            }
            let action = self.action(b.id);
            let hit = matches!(action, Some(NextMatch(_)));
            let editor = matches!(b.id, APPLY | DISMISS) || hit;
            let visible = if editor {
                extra > 0 && (!hit || find)
            } else {
                !full
            };
            let (x, y) = if editor {
                (&mut second, bar + 5)
            } else {
                (&mut top, 10)
            };
            place(b.handle, *x, y, b.width, 30, visible);
            if visible {
                *x += b.width + 5;
            }
        }
        self.reader.dispatch(Resize {
            width: (width - 24).max(1) as f32,
            height: height as f32,
        });
        Ok(())
    }

    fn action(&self, id: usize) -> Option<&Action> {
        self.actions.get(id.wrapping_sub(FIRST_ACTION))
    }

    fn render(&mut self, resize: bool) -> Result<()> {
        let mut s = self.reader.screen();
        let changed_book = self
            .previous
            .as_ref()
            .is_some_and(|p| p.book_revision != s.book_revision);
        if changed_book {
            self.dismiss();
            set_text(self.query, "");
        }
        if self
            .previous
            .as_ref()
            .is_some_and(|prev| prev.fullscreen != s.fullscreen)
        {
            self.dismiss();
        }
        self.fullscreen(s.fullscreen)?;
        if resize
            || changed_book
            || self.previous.as_ref().is_none_or(|p| {
                p.width != s.width
                    || p.fullscreen != s.fullscreen
                    || p.sidebar != s.sidebar
                    || p.sidebar_width != s.sidebar_width
                    || p.empty_hint != s.empty_hint
            })
        {
            self.layout(&s)?;
            s = self.reader.screen();
        }
        if self.previous.as_ref().is_none_or(|p| p.theme != s.theme) {
            appearance::apply(self.hwnd, s.theme);
            if let Some(icon) = appearance::Icon::install(self.hwnd, s.theme) {
                self.icon = Some(icon);
                tray::sync(self.hwnd);
            }
            set_text(self.theme, &format!("主题 · {}", s.theme.name()));
            unsafe {
                for handle in [
                    self.hwnd,
                    self.list,
                    self.empty_hint,
                    self.query,
                    self.status,
                    self.theme,
                    self.progress,
                ]
                .into_iter()
                .chain(self.buttons.iter().map(|b| b.handle))
                {
                    let _ = InvalidateRect(Some(handle), None, true);
                }
            }
        }
        let previous = self.previous.as_ref();
        if previous.is_none_or(|p| menu::state(p) != menu::state(&s)) {
            menu::update(self.menu, &s)?;
            if !s.fullscreen {
                unsafe {
                    DrawMenuBar(self.hwnd)?;
                }
            }
        }
        if previous.is_none_or(|p| {
            p.loaded != s.loaded || p.marked != s.marked || p.has_matches != s.has_matches
        }) {
            for b in &self.buttons {
                if let Some(a) = self.action(b.id) {
                    if matches!(a, ToggleMark) {
                        set_text(b.handle, s.mark_label());
                    }
                    unsafe {
                        let _ = EnableWindow(b.handle, s.enabled(a));
                    }
                }
            }
        }
        if previous.is_none_or(|p| p.title != s.title) {
            set_text(self.hwnd, &s.title);
        }
        if previous.is_none_or(|p| {
            p.chapter_label != s.chapter_label
                || p.search_label != s.search_label
                || p.progress_label != s.progress_label
        }) {
            let labels = [&s.chapter_label, &s.search_label, &s.progress_label];
            let status = labels
                .into_iter()
                .map(String::as_str)
                .filter(|label| !label.is_empty())
                .collect::<Vec<_>>()
                .join("   ");
            set_text(self.status, &status);
        }
        if self
            .previous
            .as_ref()
            .is_none_or(|p| p.progress != s.progress)
        {
            unsafe {
                SendMessageW(
                    self.progress,
                    TBM_SETPOS,
                    Some(WPARAM(1)),
                    Some(LPARAM((s.progress * 10000.).round() as isize)),
                );
            }
        }
        let list_changed = previous.is_none_or(|p| p.items_revision != s.items_revision);
        if list_changed {
            set_text(self.empty_hint, s.empty_hint);
            unsafe {
                SendMessageW(self.list, LB_RESETCONTENT, None, None);
                for title in s.items.iter() {
                    let label = HSTRING::from(title);
                    SendMessageW(
                        self.list,
                        LB_ADDSTRING,
                        None,
                        Some(LPARAM(label.as_ptr() as isize)),
                    );
                }
            }
        }
        if list_changed || previous.is_none_or(|p| p.selected != s.selected) {
            unsafe {
                SendMessageW(
                    self.list,
                    LB_SETCURSEL,
                    Some(WPARAM(s.selected.unwrap_or(usize::MAX))),
                    None,
                );
            }
        }
        if previous.is_none_or(|p| p.paper != s.paper) {
            unsafe {
                SendMessageW(
                    self.body,
                    EM_SETBKGNDCOLOR,
                    None,
                    Some(LPARAM(rgb(s.paper).0 as isize)),
                );
            }
        }
        if previous.is_some_and(|p| p.scrolling != s.scrolling) {
            unsafe {
                SetTimer(Some(self.hwnd), 1, if s.scrolling { 25 } else { 100 }, None);
            }
        }
        let replace = previous.is_none_or(|p| p.body_revision != s.body_revision);
        if s.loaded
            && (replace
                || previous.is_some_and(|p| {
                    p.ink != s.ink
                        || p.heading_ink != s.heading_ink
                        || p.font_family != s.font_family
                        || p.line_spacing != s.line_spacing
                        || p.letter_spacing != s.letter_spacing
                        || p.font_size != s.font_size
                        || !s.highlights.is_empty()
                            && (p.match_bg, p.match_fg, p.match_tint)
                                != (s.match_bg, s.match_fg, s.match_tint)
                }))
        {
            rich_text(self.body, &s, replace);
            reading::report_visible(self.body, &s)?;
        }
        // Scroll the RichEdit layout itself so the native selection and
        // EM_CHARFROMPOS use the same coordinates as the glyphs.
        if (replace && s.scroll_y > 0.)
            || previous.is_some_and(|p| {
                p.scroll_y.round() != s.scroll_y.round() || p.scrolling != s.scrolling
            })
        {
            let offset = POINT {
                x: 0,
                y: s.scroll_y.round() as i32,
            };
            unsafe {
                SendMessageW(
                    self.body,
                    EM_SETSCROLLPOS,
                    None,
                    Some(LPARAM(&raw const offset as isize)),
                );
            }
        }
        self.previous = Some(s);
        Ok(())
    }

    fn focus(&mut self, editor: Editor) {
        let screen = self.reader.screen();
        let rule = editor == Editor::Rule;
        self.editor = Some(editor);
        set_text(self.query, if rule { &screen.rule } else { &screen.query });
        if let Some(b) = self.buttons.iter().find(|b| b.id == APPLY) {
            set_text(b.handle, if rule { "应用规则" } else { "查找" });
        }
        unsafe {
            let _ = ShowWindow(self.query, SW_SHOW);
            let _ = SetFocus(Some(self.query));
            SendMessageW(self.query, EM_SETSEL, None, Some(LPARAM(-1)));
        }
    }

    fn dismiss(&mut self) {
        self.editor = None;
        unsafe {
            let _ = SetFocus(Some(self.body));
        }
    }

    fn command(&mut self, id: usize) {
        match id {
            OPEN | START => {
                if let Some(path) = file_dialog(self.hwnd) {
                    self.reader.dispatch(Open(path));
                }
            }
            QUERY if self.editor == Some(Editor::Find) && get_text(self.query).is_empty() => {
                self.reader.dispatch(Search(String::new()));
            }
            RULE => self.focus(Editor::Rule),
            SEARCH => self.focus(Editor::Find),
            DISMISS => {
                if self.editor == Some(Editor::Find) {
                    self.reader.dispatch(Search(String::new()));
                }
                self.dismiss();
            }
            FONT_FAMILY => {
                let screen = self.reader.screen();
                if let Some(name) = reading::choose_family(self.hwnd, &screen) {
                    self.reader.dispatch(FontFamily(name));
                }
            }
            RESET_FONT => self.reader.dispatch(FontFamily(String::new())),
            THEME => self.reader.dispatch(Theme),
            APPLY => {
                let value = get_text(self.query);
                if self.editor == Some(Editor::Rule) {
                    self.reader.dispatch(Rule(value));
                    self.dismiss();
                } else {
                    if !txtreader_core::commands::keep_search_open(self.reader.fullscreen(), &value)
                    {
                        self.editor = None;
                    }
                    self.reader.dispatch(Search(value));
                    unsafe {
                        let _ = SetFocus(Some(self.body));
                    }
                }
            }
            PROGRESS => {
                let value = unsafe { SendMessageW(self.progress, TBM_GETPOS, None, None).0 };
                self.reader.dispatch(Jump(value as f32 / 10000.));
            }
            LIST => {
                let value = unsafe { SendMessageW(self.list, LB_GETCURSEL, None, None).0 };
                if value >= 0 {
                    self.reader.dispatch(Item(value as usize));
                }
            }
            _ => {
                if let Some(a) = self.action(id) {
                    self.reader.dispatch(a.clone());
                }
            }
        }
    }

    fn key(&mut self, vk: usize) -> bool {
        let ctrl = unsafe { GetKeyState(VK_CONTROL.0 as i32) < 0 };
        let shift = unsafe { GetKeyState(VK_SHIFT.0 as i32) < 0 };
        let focus = unsafe { GetFocus() };
        if vk == 9 {
            unsafe {
                if let Ok(next) =
                    GetNextDlgTabItem(self.hwnd, (focus != self.hwnd).then_some(focus), shift)
                {
                    let _ = SetFocus(Some(next));
                }
            }
        } else if vk == 27
            && self.editor.is_some()
            && !self.previous.as_ref().is_some_and(|s| s.clear_pending)
        {
            self.dismiss();
        } else if vk == VK_DELETE.0 as usize && focus == self.list && !ctrl && !shift {
            let index = unsafe { SendMessageW(self.list, LB_GETCURSEL, None, None).0 };
            if self.previous.as_ref().is_some_and(|s| {
                s.enabled(&DeleteMark) && s.selected == usize::try_from(index).ok()
            }) {
                self.reader.dispatch(DeleteMark);
            }
        } else if focus == self.query
            && (self.editor != Some(Editor::Find)
                || !(matches!(vk, 0x74 | 0x7a) || ctrl && matches!(vk, 0x4f | 0x50 | 0x52)))
        {
            if vk != 13 {
                return false;
            }
            self.command(APPLY);
        } else if matches!(vk, 13 | 32)
            && (focus == self.theme || self.buttons.iter().any(|b| b.handle == focus))
        {
            if vk == 32 {
                return false;
            }
            self.command(unsafe { GetDlgCtrlID(focus) } as usize);
        } else if (focus == self.list || focus == self.progress) && matches!(vk, 0x21..=0x28) {
            return false;
        } else if ctrl && vk == 0x4f {
            self.command(OPEN);
        } else if ctrl && vk == 0x52 {
            self.focus(Editor::Rule);
        } else if vk == 0xbf {
            self.focus(Editor::Find);
        } else {
            let key = match vk {
                0x41..=0x5a => (vk as u8 as char).to_ascii_lowercase().to_string(),
                0xdb => "[".into(),
                0xdd => "]".into(),
                0xde => "'".into(),
                0x1b => "escape".into(),
                0x74 => "f5".into(),
                0x7a => "f11".into(),
                0x26 => "up".into(),
                0x28 => "down".into(),
                0x21 => "pageup".into(),
                0x22 => "pagedown".into(),
                0x20 => " ".into(),
                0x23 => "end".into(),
                0x24 => "home".into(),
                _ => return false,
            };
            return self.reader.key(&key, ctrl, shift);
        }
        true
    }

    fn handle(&mut self, msg: &MSG) -> Result<bool> {
        let mut resize = false;
        match msg.message {
            tray::HIDDEN if msg.hwnd == self.hwnd => {
                self.reader.flush();
                return Ok(true);
            }
            WM_APP if msg.hwnd == self.hwnd => {
                self.command(msg.wParam.0);
                resize = matches!(msg.wParam.0, 0 | RULE | SEARCH | APPLY | DISMISS);
            }
            WM_KEYDOWN
                if msg.hwnd == self.list
                    && msg.wParam.0 == VK_DELETE.0 as usize
                    && (msg.lParam.0 & (1 << 30)) != 0 =>
            {
                return Ok(true);
            }
            WM_KEYDOWN
                if (msg.lParam.0 & (1 << 30)) != 0
                    && (matches!(msg.wParam.0, 0x74 | 0x7a)
                        || (msg.wParam.0 == 0x50
                            && unsafe { GetKeyState(VK_CONTROL.0 as i32) < 0 })) =>
            {
                return Ok(true);
            }
            WM_KEYDOWN if self.key(msg.wParam.0) => resize = true,
            WM_TIMER if msg.hwnd == self.hwnd && msg.wParam.0 == 1 => {
                if !self.reader.busy()
                    && !self
                        .previous
                        .as_ref()
                        .is_some_and(|s| s.dynamic || s.scrolling)
                {
                    return Ok(true);
                }
                self.reader.dispatch(Tick);
            }
            WM_RBUTTONUP if msg.hwnd == self.body => {
                if let Some(s) = &self.previous
                    && s.loaded
                    && let Some(action) = reading::popup(self.hwnd, self.body, msg.pt, s)?
                {
                    self.reader.dispatch(action);
                }
            }
            WM_MOUSEWHEEL if msg.hwnd != self.list => {
                let amount = (msg.wParam.0 >> 16) as i16;
                self.reader.dispatch(Lines(-3 * i32::from(amount.signum())));
            }
            WM_DROPFILES if msg.hwnd == self.hwnd => {
                let drop = HDROP(msg.wParam.0 as *mut _);
                unsafe {
                    let len = DragQueryFileW(drop, 0, None);
                    let mut buffer = vec![0; len as usize + 1];
                    let count = DragQueryFileW(drop, 0, Some(&mut buffer));
                    DragFinish(drop);
                    if count > 0 {
                        self.reader.dispatch(DropFile(
                            OsString::from_wide(&buffer[..count as usize]).into(),
                        ));
                    }
                }
            }
            _ => return Ok(false),
        }
        self.render(resize)?;
        if msg.message == WM_KEYDOWN
            && msg.wParam.0 == 0xde
            && self
                .previous
                .as_ref()
                .is_some_and(|s| s.enabled(&DeleteMark))
        {
            unsafe {
                let _ = SetFocus(Some(self.list));
            }
        }
        Ok(true)
    }
}

pub fn run() -> Result<()> {
    let mut window = Window::new()?;
    window.render(true)?;
    let mut msg = MSG::default();
    unsafe {
        loop {
            match GetMessageW(&mut msg, None, 0, 0).0 {
                -1 => return Err(Error::from_thread()),
                0 => break,
                _ => {
                    if !window.handle(&msg)? {
                        let _ = TranslateMessage(&msg);
                        DispatchMessageW(&msg);
                    }
                }
            }
        }
    }
    window.reader.flush();
    Ok(())
}
