mod appearance;
mod reading;
mod tray;

use std::{ffi::OsString, mem::size_of, os::windows::ffi::OsStringExt, path::PathBuf};
use txtreader_core::{
    Action, Desktop, Screen, Tab, commands,
    theme::CaptionButton,
    toolbar::{self, Tool},
};
use windows::{
    Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        System::LibraryLoader::*,
        UI::{
            Controls::{
                DRAWITEMSTRUCT, Dialogs::*, EM_SETCUEBANNER, EM_SETSEL, ICC_BAR_CLASSES,
                INITCOMMONCONTROLSEX, InitCommonControlsEx, ODT_BUTTON, ODT_LISTBOX, RichEdit::*,
                TOOLTIPS_CLASSW, TTF_IDISHWND, TTF_SUBCLASS, TTM_ADDTOOLW, TTM_SETMAXTIPWIDTH,
                TTM_UPDATETIPTEXTW, TTS_ALWAYSTIP, TTS_NOPREFIX, TTTOOLINFOW,
            },
            Input::KeyboardAndMouse::*,
            Shell::{DragFinish, DragQueryFileW, HDROP},
            WindowsAndMessaging::*,
        },
    },
    core::{Error, HSTRING, PCWSTR, PWSTR, Result, w},
};

const FRAME: WINDOW_STYLE = WINDOW_STYLE(WS_OVERLAPPEDWINDOW.0 & !WS_CAPTION.0);
fn caption_id(button: CaptionButton) -> usize {
    match button {
        CaptionButton::Close => SC_CLOSE as usize,
        CaptionButton::Minimize => SC_MINIMIZE as usize,
        CaptionButton::Maximize => SC_MAXIMIZE as usize,
    }
}

const APPLY: usize = 4;
const LIST: usize = 5;
const STATUS: usize = 9;
const EMPTY_HINT: usize = 14;
const QUERY: usize = 15;
const FIRST_TOOL: usize = 30;
fn tool_for(id: usize) -> Option<Tool> {
    Tool::ALL.get(id.wrapping_sub(FIRST_TOOL)).copied()
}

const FIRST_ACTION: usize = 100;

use Action::*;
unsafe extern "system" fn procedure(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_NCHITTEST => {
                let hit = DefWindowProcW(hwnd, msg, w, l);
                if hit.0 == HTCLIENT as isize && appearance::in_caption(hwnd, l) {
                    return LRESULT(HTCAPTION as isize);
                }
                return hit;
            }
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
                if item.CtlType == ODT_LISTBOX && item.CtlID == LIST as u32 {
                    appearance::row(hwnd, item);
                    return LRESULT(1);
                }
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
            WM_SIZE => {
                let _ = PostMessageW(Some(hwnd), WM_APP, WPARAM(0), LPARAM(0));
            }
            WM_GETMINMAXINFO => {
                (*(l.0 as *mut MINMAXINFO)).ptMinTrackSize = POINT {
                    x: toolbar::MIN_WIDTH as i32,
                    y: toolbar::MIN_HEIGHT as i32,
                };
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
        lpstrFilter: w!("文本文件 (*.txt)\0*.txt\0"),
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
                | if id == STATUS {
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
    fmt.Base.dwMask = CFM_FACE | CFM_WEIGHT | CFM_SIZE | CFM_SPACING | CFM_COLOR | CFM_BACKCOLOR;
    fmt.wWeight = 300;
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
            let indent = (offset != 0 || s.indent) && !line.starts_with(char::is_whitespace);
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
            if s.headings.binary_search(&offset).is_ok() {
                fmt.wWeight = 400;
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
        fmt.Base.dwMask = CFM_COLOR | CFM_BACKCOLOR;
        fmt.Base.dwEffects = CFE_EFFECTS::default();
        // RichEdit uses UTF-16 offsets. Count each span only once.
        let (mut byte, mut units) = (0, 0);
        for mark in s.highlights.iter() {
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
    // Tooltip controls retain the UTF-16 pointer until the next update.
    hints: [HSTRING; 2],
}

impl Button {
    fn hint(&self, hwnd: HWND, tips: HWND, active: bool, first: bool) {
        set_hint(
            hwnd,
            tips,
            self.handle,
            &self.hints[usize::from(active)],
            first,
        );
    }
}

fn set_hint(hwnd: HWND, tips: HWND, handle: HWND, text: &HSTRING, first: bool) {
    let info = TTTOOLINFOW {
        cbSize: size_of::<TTTOOLINFOW>() as u32,
        uFlags: TTF_IDISHWND | TTF_SUBCLASS,
        hwnd,
        uId: handle.0 as usize,
        lpszText: PWSTR(text.as_ptr().cast_mut()),
        ..Default::default()
    };
    unsafe {
        SendMessageW(
            tips,
            if first {
                TTM_ADDTOOLW
            } else {
                TTM_UPDATETIPTEXTW
            },
            None,
            Some(LPARAM(&raw const info as isize)),
        );
    }
}

struct Window {
    hwnd: HWND,
    restore: Option<RECT>,
    query: HWND,
    body: HWND,
    tips: HWND,
    list: HWND,
    hint: HSTRING,
    hovered: Option<usize>,
    empty_hint: HWND,

    status: HWND,
    icon: Option<appearance::Icon>,
    buttons: Vec<Button>,
    actions: Vec<Action>,
    reader: Desktop,
    previous: Option<Screen>,
    editor: Option<Editor>,
    splitter: Option<RECT>,
}

impl Window {
    fn new() -> Result<Self> {
        unsafe {
            LoadLibraryExW(w!("Msftedit.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32)?;
            let instance = HINSTANCE(GetModuleHandleW(None)?.0);
            let class = WNDCLASSW {
                style: CS_DBLCLKS,
                hInstance: instance,
                cbWndExtra: appearance::COLOR_BYTES,
                lpszClassName: w!("TXTReaderRustWin32"),
                lpfnWndProc: Some(procedure),
                hCursor: LoadCursorW(None, IDC_ARROW)?,
                hbrBackground: GetSysColorBrush(COLOR_BTNFACE),
                ..Default::default()
            };
            if RegisterClassW(&class) == 0 {
                return Err(Error::from_thread());
            }
            let mut actions = Vec::new();
            let hwnd = CreateWindowExW(
                WS_EX_ACCEPTFILES,
                class.lpszClassName,
                w!("TXT 小说阅读器"),
                FRAME | WS_CLIPCHILDREN,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                toolbar::DEFAULT_WIDTH as i32,
                768,
                None,
                None,
                Some(instance),
                None,
            )?;
            InitCommonControlsEx(&INITCOMMONCONTROLSEX {
                dwSize: size_of::<INITCOMMONCONTROLSEX>() as u32,
                dwICC: ICC_BAR_CLASSES,
            })
            .ok()?;
            let tips = CreateWindowExW(
                WS_EX_TOPMOST,
                TOOLTIPS_CLASSW,
                None,
                WS_POPUP | WINDOW_STYLE(TTS_ALWAYSTIP | TTS_NOPREFIX),
                0,
                0,
                0,
                0,
                Some(hwnd),
                None,
                None,
                None,
            )?;
            let mut buttons = Vec::new();
            let mut button = |id, caption: &str, width| -> Result<()> {
                buttons.push(Button {
                    handle: child(hwnd, w!("BUTTON"), caption, id, BS_OWNERDRAW)?,
                    width,
                    id,
                    hints: [false, true].map(|active| {
                        HSTRING::from(tool_for(id).map_or("", |tool| tool.hint(active, active)))
                    }),
                });
                Ok(())
            };
            let query = child(
                hwnd,
                w!("EDIT"),
                "",
                QUERY,
                ES_AUTOHSCROLL | WS_BORDER.0 as i32,
            )?;
            SendMessageW(
                query,
                EM_SETCUEBANNER,
                None,
                Some(LPARAM(w!("搜索...").as_ptr() as isize)),
            );
            for (kind, label) in [
                (CaptionButton::Minimize, "最小化"),
                (CaptionButton::Maximize, "最大化或还原"),
                (CaptionButton::Close, "关闭"),
            ] {
                button(caption_id(kind), label, 0)?;
            }
            for (index, tool) in Tool::ALL.into_iter().enumerate() {
                button(
                    FIRST_TOOL + index,
                    tool.label(false),
                    toolbar::text_width(tool) as i32,
                )?;
            }
            let mut add = |action, caption: &str, width| -> Result<()> {
                button(FIRST_ACTION + actions.len(), caption, width)?;
                actions.push(action);
                Ok(())
            };
            for (action, caption) in [
                (ListPage(-1), "上一组"),
                (ListPage(1), "下一组"),
                (ClearRecent, "清空最近"),
                (DeleteMark, "删除书签"),
            ] {
                add(action, caption, 50)?;
            }
            for cmd in commands::TABS {
                add(cmd.action, cmd.label, 56)?;
            }
            for b in &buttons {
                if tool_for(b.id).is_some() {
                    b.hint(hwnd, tips, false, true);
                }
            }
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
                LBS_OWNERDRAWFIXED
                    | LBS_HASSTRINGS
                    | LBS_NOTIFY
                    | LBS_NOINTEGRALHEIGHT
                    | WS_VSCROLL.0 as i32,
            )?;
            SendMessageW(tips, TTM_SETMAXTIPWIDTH, None, Some(LPARAM(460)));
            let hint = HSTRING::new();
            set_hint(hwnd, tips, list, &hint, true);
            let status = child(hwnd, w!("STATIC"), "", STATUS, 0)?;
            let _ = ShowWindow(hwnd, SW_SHOW);
            SetTimer(Some(hwnd), 1, 100, None);
            Ok(Self {
                hwnd,
                restore: None,
                query,
                body,
                tips,
                list,
                hint,
                hovered: None,
                empty_hint,
                status,
                icon: None,
                buttons,
                actions,
                reader: Desktop::new(),
                previous: None,
                editor: None,
                splitter: None,
            })
        }
    }
    fn fullscreen(&mut self, enable: bool) -> Result<()> {
        if enable == self.restore.is_some() {
            return Ok(());
        }
        unsafe {
            let (bounds, style) = if enable {
                let mut old = RECT::default();
                GetWindowRect(self.hwnd, &mut old)?;
                let monitor = MonitorFromWindow(self.hwnd, MONITOR_DEFAULTTONEAREST);
                let mut info = MONITORINFO {
                    cbSize: size_of::<MONITORINFO>() as u32,
                    ..Default::default()
                };
                GetMonitorInfoW(monitor, &mut info).ok()?;
                self.restore = Some(old);
                (info.rcMonitor, WS_POPUP)
            } else {
                (self.restore.take().unwrap(), FRAME)
            };
            SetWindowLongPtrW(
                self.hwnd,
                GWL_STYLE,
                (style | WS_VISIBLE | WS_CLIPCHILDREN).0 as isize,
            );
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
        let bar = if full { 0 } else { toolbar::HEIGHT as i32 };
        let caption = s.theme.caption(rect.right as f32);
        let title = if full { 0 } else { caption.height as i32 };
        let extra = if full && self.editor.is_some() {
            40
        } else {
            title
        };
        let left = if sidebar {
            txtreader_core::history::sidebar_width(s.sidebar_width, (rect.right - 4) as f32) as i32
        } else {
            0
        };
        let width = (rect.right - left - 26).min(s.width as i32 + 24).max(1);
        let height = (rect.bottom - bar * 2 - extra - 18).max(1);
        self.splitter = sidebar.then_some(RECT {
            left: left - 4,
            right: left + 4,
            top: bar + extra + 9,
            bottom: bar + extra + 9 + height,
        });
        let x = left + (rect.right - left - width) / 2;
        place(self.body, x, bar + extra + 9, width, height, s.loaded);
        let tabs = if s.loaded && s.show_tabs() { 34 } else { 0 };
        let show_hint = !s.empty_hint.is_empty();
        let list_actions = matches!(s.tab, Tab::Marks | Tab::Recent);
        let list_height = height - tabs - 34 * (i32::from(list_actions) + i32::from(s.paged()));
        place(
            self.list,
            6,
            bar + extra + 9 + tabs,
            left - 10,
            list_height,
            sidebar && !show_hint,
        );
        place(
            self.empty_hint,
            10,
            bar + extra + 12 + tabs,
            left - 18,
            list_height,
            sidebar && show_hint,
        );
        place(
            self.status,
            10,
            rect.bottom - 32,
            rect.right - 20,
            25,
            !full,
        );
        let rule = self.editor == Some(Editor::Rule);
        let compact = rect.right < toolbar::TEXT_WIDTH as i32;
        let navigation = if compact {
            2 * toolbar::ICON_WIDTH
        } else {
            toolbar::text_width(Tool::Previous) + toolbar::text_width(Tool::Next)
        };
        let input_end = rect.right - 6 - if rule { 0 } else { navigation as i32 };
        let mut top = 6;
        let mut tab = 6;
        for b in &self.buttons {
            if let Some((_, x)) = caption
                .buttons
                .iter()
                .find(|(kind, _)| caption_id(*kind) == b.id)
            {
                place(
                    b.handle,
                    *x as i32,
                    (title - caption.button_height as i32) / 2,
                    caption.button_width as i32,
                    caption.button_height as i32,
                    !full,
                );
                continue;
            }
            let action = self.action(b.id);
            let (x, y, width, visible) = if let Some(tool) = tool_for(b.id) {
                if tool == Tool::Previous {
                    let x = if rule {
                        6
                    } else {
                        top.max(input_end - toolbar::SEARCH_MAX as i32)
                    };
                    place(
                        self.query,
                        x,
                        title + 10,
                        input_end - x,
                        22,
                        !full || self.editor.is_some(),
                    );
                    top = input_end;
                }
                let width = if compact {
                    toolbar::ICON_WIDTH as i32
                } else {
                    b.width
                } + if tool.separator_before() { 8 } else { 0 };
                let x = top;
                top += width;
                (
                    x,
                    title + 5,
                    width,
                    (!full || self.editor.is_some()) && !rule,
                )
            } else {
                match action {
                    Some(Action::Tab(Tab::Chapters | Tab::Marks | Tab::Matches)) => {
                        let width = (left - 14) / 3;
                        let x = tab;
                        tab += width;
                        (x, bar + extra + 7, width, sidebar && tabs > 0)
                    }
                    Some(ListPage(n)) => {
                        let width = (left - 14) / 2;
                        (
                            6 + if *n > 0 { width } else { 0 },
                            bar + extra + height - 22 - 34 * i32::from(list_actions),
                            width,
                            sidebar && s.paged(),
                        )
                    }
                    Some(DeleteMark | ClearRecent) => {
                        let relevant = if matches!(action, Some(DeleteMark)) {
                            s.tab == Tab::Marks
                        } else {
                            s.tab == Tab::Recent
                        };
                        (6, bar + extra + height - 22, left - 12, sidebar && relevant)
                    }
                    _ => continue,
                }
            };
            place(b.handle, x, y, width, 30, visible);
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
                p.theme != s.theme
                    || p.width != s.width
                    || p.fullscreen != s.fullscreen
                    || p.sidebar != s.sidebar
                    || p.sidebar_width != s.sidebar_width
                    || p.empty_hint != s.empty_hint
                    || p.show_tabs() != s.show_tabs()
                    || p.tab != s.tab
                    || p.paged() != s.paged()
            })
        {
            self.layout(&s)?;
            s = self.reader.screen();
        }
        let theme_changed = self.previous.as_ref().is_none_or(|p| p.theme != s.theme);
        if theme_changed
            || (s.theme == txtreader_core::theme::Theme::Light
                && self
                    .previous
                    .as_ref()
                    .is_some_and(|p| (p.paper, p.ink) != (s.paper, s.ink)))
        {
            appearance::apply(self.hwnd, &s);
            if theme_changed && let Some(icon) = appearance::Icon::install(self.hwnd, s.theme) {
                self.icon = Some(icon);
                tray::sync(self.hwnd);
            }
            unsafe {
                for handle in [
                    self.hwnd,
                    self.list,
                    self.empty_hint,
                    self.query,
                    self.status,
                ]
                .into_iter()
                .chain(self.buttons.iter().map(|b| b.handle))
                {
                    let _ = InvalidateRect(Some(handle), None, true);
                }
            }
        }
        let previous = self.previous.as_ref();
        if previous.is_none_or(|p| {
            p.loaded != s.loaded
                || p.marked != s.marked
                || p.has_matches != s.has_matches
                || p.scrolling != s.scrolling
                || p.dynamic != s.dynamic
                || p.tab != s.tab
                || p.clear_pending != s.clear_pending
                || p.clear_count != s.clear_count
                || p.selected != s.selected
                || p.can_prev_group != s.can_prev_group
                || p.can_next_group != s.can_next_group
        }) {
            for b in &self.buttons {
                if let Some(tool) = tool_for(b.id) {
                    let active = tool.active(s.scrolling, s.dynamic);
                    unsafe {
                        SetWindowLongPtrW(b.handle, GWLP_USERDATA, active as isize);
                        let _ = EnableWindow(b.handle, s.tool_enabled(tool));
                        let _ = InvalidateRect(Some(b.handle), None, false);
                    }
                    if tool == Tool::Dynamic {
                        b.hint(self.hwnd, self.tips, s.dynamic, false);
                    } else if tool == Tool::Scroll {
                        set_text(b.handle, tool.label(s.scrolling));
                        b.hint(self.hwnd, self.tips, s.scrolling, false);
                    }
                } else if let Some(a) = self.action(b.id) {
                    if matches!(a, ClearRecent) {
                        set_text(b.handle, &s.clear_label());
                    }
                    unsafe {
                        let _ = EnableWindow(b.handle, s.enabled(a));
                    }
                }
            }
        }
        if previous.is_none_or(|p| p.title != s.title) {
            set_text(self.hwnd, &s.title);
            unsafe {
                let _ = InvalidateRect(Some(self.hwnd), None, true);
            }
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
        let list_changed = previous.is_none_or(|p| p.items_revision != s.items_revision);
        if list_changed {
            set_text(self.empty_hint, s.empty_hint);
            self.hovered = None;
            set_hint(self.hwnd, self.tips, self.list, &HSTRING::new(), false);
            self.hint = HSTRING::new();
            unsafe {
                SendMessageW(self.list, LB_RESETCONTENT, None, None);
                SendMessageW(
                    self.list,
                    LB_SETITEMHEIGHT,
                    Some(WPARAM(0)),
                    Some(LPARAM(if s.tab == Tab::Marks { 46 } else { 26 })),
                );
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
        unsafe {
            let _ = ShowWindow(self.query, SW_SHOW);
            let _ = SetFocus(Some(self.query));
            SendMessageW(self.query, EM_SETSEL, None, Some(LPARAM(-1)));
        }
    }

    fn dismiss(&mut self) {
        if self.editor.take() == Some(Editor::Rule) {
            set_text(self.query, &self.reader.screen().query);
        }
        unsafe {
            let _ = SetFocus(Some(self.body));
        }
    }

    fn invoke(&mut self, tool: Tool) {
        let screen = self.reader.screen();
        if !screen.tool_enabled(tool) {
            return;
        }
        let action = match tool {
            Tool::Open => file_dialog(self.hwnd).map(Open),
            Tool::Recent => {
                let Some(button) = self
                    .buttons
                    .iter()
                    .find(|b| tool_for(b.id) == Some(Tool::Recent))
                else {
                    return;
                };
                match reading::recent(self.hwnd, button.handle, &screen) {
                    Ok(Some(ClearRecent)) => {
                        self.reader.clear_recent_confirmed();
                        None
                    }
                    Ok(action) => action,
                    Err(_) => None,
                }
            }
            Tool::Font => reading::choose_family(self.hwnd, &screen).map(FontFamily),
            _ => tool.action(),
        };
        if let Some(action) = action {
            self.reader.dispatch(action);
        }
    }

    fn command(&mut self, id: usize) {
        if matches!(id as u32, SC_MINIMIZE | SC_MAXIMIZE | SC_CLOSE) {
            unsafe {
                let cmd = if id == SC_MAXIMIZE as usize && IsZoomed(self.hwnd).as_bool() {
                    SC_RESTORE as usize
                } else {
                    id
                };
                let _ = PostMessageW(Some(self.hwnd), WM_SYSCOMMAND, WPARAM(cmd), LPARAM(0));
            }
            return;
        }
        if let Some(tool) = tool_for(id) {
            self.invoke(tool);
            return;
        }
        match id {
            QUERY if self.editor != Some(Editor::Rule) && get_text(self.query).is_empty() => {
                self.reader.dispatch(Search(String::new()));
            }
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
            && (self.editor.is_some() || focus == self.query)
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
        } else if focus == self.query && ctrl && vk == 0x41 {
            unsafe {
                SendMessageW(self.query, EM_SETSEL, None, Some(LPARAM(-1)));
            }
        } else if focus == self.query
            && (self.editor == Some(Editor::Rule)
                || !(matches!(vk, 0x74 | 0x7a) || ctrl && matches!(vk, 0x4f | 0x50 | 0x52 | 0x54)))
        {
            if vk != 13 {
                return false;
            }
            self.command(APPLY);
        } else if matches!(vk, 13 | 32) && self.buttons.iter().any(|b| b.handle == focus) {
            if vk == 32 {
                return false;
            }
            self.command(unsafe { GetDlgCtrlID(focus) } as usize);
        } else if focus == self.list && matches!(vk, 0x21..=0x28) {
            return false;
        } else if ctrl && vk == 0x4f {
            self.invoke(Tool::Open);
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
                resize = matches!(msg.wParam.0, 0 | APPLY);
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
                        || (matches!(msg.wParam.0, 0x50 | 0x54)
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
            WM_MOUSEMOVE | WM_LBUTTONDOWN | WM_LBUTTONUP if msg.hwnd == self.hwnd => {
                let point = POINT {
                    x: msg.lParam.0 as i16 as i32,
                    y: (msg.lParam.0 >> 16) as i16 as i32,
                };
                unsafe {
                    let captured = GetCapture() == self.hwnd;
                    if msg.message == WM_LBUTTONUP && captured {
                        ReleaseCapture()?;
                        return Ok(true);
                    }
                    if !captured && !self.splitter.is_some_and(|r| PtInRect(&r, point).as_bool()) {
                        return Ok(false);
                    }
                    SetCursor(Some(LoadCursorW(None, IDC_SIZEWE)?));
                    if msg.message == WM_LBUTTONDOWN {
                        SetCapture(self.hwnd);
                        return Ok(true);
                    }
                    if !captured {
                        return Ok(true);
                    }
                    let mut client = RECT::default();
                    GetClientRect(self.hwnd, &mut client)?;
                    self.reader
                        .dispatch(SidebarWidth(txtreader_core::history::sidebar_width(
                            point.x as f32,
                            (client.right - 4) as f32,
                        )));
                }
            }
            WM_MOUSEMOVE | WM_RBUTTONUP if msg.hwnd == self.list => {
                let Some(s) = self.previous.as_ref() else {
                    return Ok(false);
                };
                let row = reading::row_at(self.list, msg.lParam).filter(|&i| i < s.items.len());
                if msg.message == WM_MOUSEMOVE {
                    if self.hovered != row {
                        let text =
                            row.map_or_else(HSTRING::new, |i| HSTRING::from(&s.item_hints[i]));
                        set_hint(self.hwnd, self.tips, self.list, &text, false);
                        self.hint = text;
                        self.hovered = row;
                    }
                    return Ok(false);
                }
                if s.tab == Tab::Marks
                    && let Some(i) = row
                    && reading::delete_popup(self.hwnd, msg.pt)?
                {
                    self.reader.dispatch(DeleteMarkAt(i));
                }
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
