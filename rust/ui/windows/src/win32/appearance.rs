use super::{CaptionButton, caption_id, get_text, rgb, tool_for};
use txtreader_core::{
    Screen,
    theme::{Palette, Theme},
    toolbar::{ICON_WIDTH, Tool},
};
use windows::Win32::{
    Foundation::*,
    Graphics::{Dwm::*, Gdi::*},
    UI::{
        Controls::{DRAWITEMSTRUCT, ODS_DISABLED, ODS_FOCUS, ODS_SELECTED},
        WindowsAndMessaging::*,
    },
};

// Painting is synchronous. Keep the palette inputs in the window class's
// extra bytes so owner-draw never borrows a Screen being updated.
const PAPER: WINDOW_LONG_PTR_INDEX = WINDOW_LONG_PTR_INDEX(0);
const INK: WINDOW_LONG_PTR_INDEX = WINDOW_LONG_PTR_INDEX(4);
pub const COLOR_BYTES: i32 = 8;
fn current(hwnd: HWND) -> (Theme, Palette) {
    let index = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as usize;
    let theme = Theme::ALL.get(index).copied().unwrap_or_default();
    let paper = unsafe { GetWindowLongW(hwnd, PAPER) } as u32;
    let ink = unsafe { GetWindowLongW(hwnd, INK) } as u32;
    (theme, theme.reader_palette(paper, ink))
}

pub fn apply(hwnd: HWND, s: &Screen) {
    let theme = s.theme;
    let p = theme.reader_palette(s.paper, s.ink);
    unsafe {
        SetWindowLongW(hwnd, PAPER, s.paper as i32);
        SetWindowLongW(hwnd, INK, s.ink as i32);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, theme as isize);
        // Older systems ignore unsupported DWM attributes.
        for (attribute, value) in [
            (
                DWMWA_USE_IMMERSIVE_DARK_MODE,
                u32::from(p.title_text & 0xff > 0x80),
            ),
            (DWMWA_CAPTION_COLOR, rgb(p.title).0),
            (DWMWA_TEXT_COLOR, rgb(p.title_text).0),
            (DWMWA_BORDER_COLOR, rgb(p.frame).0),
        ] {
            let _ = DwmSetWindowAttribute(
                hwnd,
                attribute,
                (&raw const value).cast(),
                size_of::<u32>() as u32,
            );
        }
    }
}

pub fn panel(hwnd: HWND, msg: u32, dc: HDC) -> LRESULT {
    let (theme, p) = current(hwnd);
    let background = match msg {
        WM_CTLCOLOREDIT => p.base,
        WM_CTLCOLORLISTBOX => p.sidebar,
        _ => p.window,
    };
    unsafe {
        let brush = HBRUSH(GetStockObject(DC_BRUSH).0);
        SetDCBrushColor(dc, rgb(background));
        if msg == WM_ERASEBKGND {
            let mut rect = RECT::default();
            if GetClientRect(hwnd, &mut rect).is_ok() {
                FillRect(dc, &rect, brush);
                if has_caption(hwnd) {
                    draw_caption(hwnd, dc, theme, &p, rect);
                }
                SetDCBrushColor(dc, rgb(p.frame));
                for _ in 0..p.frame_width {
                    FrameRect(dc, &rect, brush);
                    let _ = InflateRect(&mut rect, -1, -1);
                }
            }
            return LRESULT(1);
        }
        SetTextColor(dc, rgb(p.text));
        SetBkColor(dc, rgb(background));
        LRESULT(brush.0 as isize)
    }
}

fn gradient(dc: HDC, rect: RECT, top: u32, bottom: u32) {
    let vertex = |x, y, color: u32| TRIVERTEX {
        x,
        y,
        Red: (color >> 16) as u16 * 257,
        Green: ((color >> 8) & 255) as u16 * 257,
        Blue: (color & 255) as u16 * 257,
        Alpha: 0,
    };
    let vertices = [
        vertex(rect.left, rect.top, top),
        vertex(rect.right, rect.bottom, bottom),
    ];
    let mesh = GRADIENT_RECT {
        UpperLeft: 0,
        LowerRight: 1,
    };
    unsafe {
        let _ = GradientFill(
            dc,
            &vertices,
            (&raw const mesh).cast(),
            1,
            GRADIENT_FILL_RECT_V,
        );
    }
}

pub fn button(hwnd: HWND, item: &DRAWITEMSTRUCT) {
    let (theme, p) = current(hwnd);
    let mut rect = item.rcItem;
    let dc = item.hDC;
    if let Some((kind, _)) = theme
        .caption(0.)
        .buttons
        .into_iter()
        .find(|(kind, _)| caption_id(*kind) == item.CtlID as usize)
    {
        draw_control(dc, rect, theme, &p, kind);
        return;
    }
    let tool = tool_for(item.CtlID as usize);
    if tool.is_some_and(Tool::separator_before) {
        let mut gap = rect;
        gap.right = 8;
        gradient(dc, gap, p.window, p.window);
        gradient(
            dc,
            RECT {
                left: 3,
                right: 4,
                top: 6,
                bottom: 23,
            },
            p.border,
            p.border,
        );
        rect.left += 8;
    }
    let active = unsafe { GetWindowLongPtrW(item.hwndItem, GWLP_USERDATA) != 0 };
    let pressed = item.itemState.0 & ODS_SELECTED.0 != 0;
    let focused = item.itemState.0 & ODS_FOCUS.0 != 0;
    let mut ink = p.text;
    let base = if pressed {
        p.selected
    } else if active {
        p.hover
    } else {
        p.window
    };
    match theme {
        _ if tool.is_some() => gradient(dc, rect, base, base),
        _ if pressed => gradient(dc, rect, p.selected, p.hover),
        Theme::MacOs => {
            let middle = (rect.top + rect.bottom) / 2;
            let (a, b, c, d) = (p.base, 0xf4f4f4, 0xe9e9e9, 0xfbfbfb);
            gradient(
                dc,
                RECT {
                    bottom: middle,
                    ..rect
                },
                a,
                b,
            );
            gradient(
                dc,
                RECT {
                    top: middle,
                    ..rect
                },
                c,
                d,
            );
        }
        Theme::Xp => gradient(dc, rect, p.base, 0xe1e0d7),
        _ => gradient(dc, rect, p.base, p.base),
    }
    if item.itemState.0 & ODS_DISABLED.0 != 0 {
        ink = p.muted;
    }
    let border = if focused { p.accent } else { p.border };
    let mut text: Vec<_> = get_text(item.hwndItem).encode_utf16().collect();
    unsafe {
        let saved = SaveDC(dc);
        SetDCBrushColor(dc, rgb(border));
        if focused || tool.is_none() {
            FrameRect(dc, &rect, HBRUSH(GetStockObject(DC_BRUSH).0));
        }
        if let Some(tool) = tool.filter(|_| rect.right - rect.left <= ICON_WIDTH as i32) {
            draw_icon(dc, rect, tool, active, ink, base);
            let _ = RestoreDC(dc, saved);
            return;
        }
        SetBkMode(dc, TRANSPARENT);
        SetTextColor(dc, rgb(ink));
        DrawTextW(
            dc,
            &mut text,
            &mut rect,
            DT_VCENTER | DT_CENTER | DT_SINGLELINE | DT_NOPREFIX,
        );
        if focused {
            let _ = InflateRect(&mut rect, -3, -3);
            let _ = DrawFocusRect(dc, &rect);
        }
        let _ = RestoreDC(dc, saved);
    }
}

fn draw_icon(dc: HDC, rect: RECT, tool: Tool, active: bool, ink: u32, base: u32) {
    let mut pixels = tool.rgba(active, ink, 18);
    let [_, r, g, b] = base.to_be_bytes();
    for px in pixels.chunks_exact_mut(4) {
        let alpha = u32::from(px[3]);
        for (channel, background) in px.iter_mut().zip([r, g, b]) {
            *channel =
                ((u32::from(*channel) * alpha + u32::from(background) * (255 - alpha)) / 255) as u8;
        }
        px.swap(0, 2);
    }
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: 18,
            biHeight: -18,
            biPlanes: 1,
            biBitCount: 32,
            ..Default::default()
        },
        ..Default::default()
    };
    unsafe {
        SetDIBitsToDevice(
            dc,
            (rect.left + rect.right - 18) / 2,
            (rect.bottom - 18) / 2,
            18,
            18,
            0,
            0,
            0,
            18,
            pixels.as_ptr().cast(),
            &info,
            DIB_RGB_COLORS,
        );
    }
}

// Keep both WM_SETICON handles alive until the next theme change or window destruction.
pub struct Icon(HICON);

impl Icon {
    pub fn install(hwnd: HWND, theme: Theme) -> Option<Self> {
        let mut bgra = *theme.app_icon();
        let mut mask = [0u8; 32 * 32 / 8];
        for (index, pixel) in bgra.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            pixel.swap(0, 2);
            if pixel[3] == 0 {
                mask[index / 8] |= 0x80 >> (index % 8);
            }
        }
        unsafe {
            let handle = CreateIcon(None, 32, 32, 1, 32, mask.as_ptr(), bgra.as_ptr()).ok()?;
            for size in [ICON_SMALL, ICON_BIG] {
                SendMessageW(
                    hwnd,
                    WM_SETICON,
                    Some(WPARAM(size as usize)),
                    Some(LPARAM(handle.0 as isize)),
                );
            }
            Some(Self(handle))
        }
    }
}

impl Drop for Icon {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyIcon(self.0);
        }
    }
}

pub(super) fn row(hwnd: HWND, item: &DRAWITEMSTRUCT) {
    if item.itemID == u32::MAX {
        return;
    }
    let (_, p) = current(hwnd);
    let selected = item.itemState.0 & ODS_SELECTED.0 != 0;
    let index = Some(WPARAM(item.itemID as usize));
    let dc = item.hDC;
    let mut rect = item.rcItem;
    unsafe {
        let len = SendMessageW(item.hwndItem, LB_GETTEXTLEN, index, None).0;
        if len < 0 {
            return;
        }
        let mut text = vec![0u16; len as usize + 1];
        SendMessageW(
            item.hwndItem,
            LB_GETTEXT,
            index,
            Some(LPARAM(text.as_mut_ptr() as isize)),
        );
        let save = SaveDC(dc);
        SetDCBrushColor(dc, rgb(if selected { p.accent } else { p.sidebar }));
        FillRect(dc, &rect, HBRUSH(GetStockObject(DC_BRUSH).0));
        SetBkMode(dc, TRANSPARENT);
        SetTextColor(dc, rgb(if selected { p.accent_text } else { p.text }));
        rect.left += 6;
        rect.top += 4;
        for line in text[..len as usize].split_mut(|&v| v == 10) {
            DrawTextW(
                dc,
                line,
                &mut rect,
                DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS,
            );
            rect.top += 19;
        }
        let _ = RestoreDC(dc, save);
    }
}

fn has_caption(hwnd: HWND) -> bool {
    (unsafe { GetWindowLongW(hwnd, GWL_STYLE) } as u32 & WS_THICKFRAME.0) != 0
}

pub(super) fn in_caption(hwnd: HWND, coord: LPARAM) -> bool {
    if !has_caption(hwnd) {
        return false;
    }
    let mut p = POINT {
        x: coord.0 as i16 as i32,
        y: (coord.0 >> 16) as i16 as i32,
    };
    let mut rect = RECT::default();
    unsafe {
        if !ScreenToClient(hwnd, &mut p).as_bool() || GetClientRect(hwnd, &mut rect).is_err() {
            return false;
        }
    }
    let caption = current(hwnd).0.caption(rect.right as f32);
    p.y < caption.height as i32
        && !caption
            .buttons
            .iter()
            .any(|(_, x)| (*x as i32..(*x + caption.button_width) as i32).contains(&p.x))
}

fn draw_caption(hwnd: HWND, dc: HDC, theme: Theme, p: &Palette, mut rect: RECT) {
    rect.bottom = theme.caption(rect.right as f32).height as i32;
    let stops = theme.title_stops(unsafe { super::GetActiveWindow() } == hwnd);
    if stops.is_empty() {
        gradient(dc, rect, p.title, p.title)
    }
    for pair in stops.windows(2) {
        gradient(
            dc,
            RECT {
                top: (pair[0].0 * rect.bottom as f32).round() as i32,
                bottom: (pair[1].0 * rect.bottom as f32).round() as i32,
                ..rect
            },
            pair[0].1,
            pair[1].1,
        );
    }
    let mut text = get_text(hwnd).encode_utf16().collect::<Vec<_>>();
    let alignment = if theme == Theme::MacOs {
        rect.left = 82;
        rect.right -= 82;
        DT_CENTER
    } else {
        rect.left = 10;
        rect.right -= 148;
        DT_LEFT
    };
    unsafe {
        let save = SaveDC(dc);
        SelectObject(dc, GetStockObject(DEFAULT_GUI_FONT));
        SetBkMode(dc, TRANSPARENT);
        SetTextColor(dc, rgb(p.title_text));
        DrawTextW(
            dc,
            &mut text,
            &mut rect,
            DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX | alignment,
        );
        let _ = RestoreDC(dc, save);
    }
}

fn draw_control(dc: HDC, rect: RECT, theme: Theme, p: &Palette, button: CaptionButton) {
    let (x, y) = (rect.right / 2, rect.bottom / 2);
    unsafe {
        let saved = SaveDC(dc);
        if theme == Theme::MacOs {
            gradient(dc, rect, 0xdddddd, 0xcdcdcd);
            SelectObject(dc, GetStockObject(DC_BRUSH));
            SelectObject(dc, GetStockObject(DC_PEN));
            SetDCBrushColor(dc, rgb(button.light()));
            SetDCPenColor(dc, rgb(0x888888));
            let _ = Ellipse(dc, x - 8, y - 8, x + 8, y + 8);
        } else {
            if theme == Theme::Xp {
                let (top, bottom) = if button == CaptionButton::Close {
                    (0xf88b6b, 0xc8300e)
                } else {
                    (0x7daaf8, 0x1c4fc9)
                };
                gradient(dc, rect, top, bottom);
                FrameRect(dc, &rect, HBRUSH(GetStockObject(WHITE_BRUSH).0));
            } else {
                gradient(dc, rect, p.title, p.title);
            }
            SelectObject(dc, GetStockObject(DC_PEN));
            SetDCPenColor(dc, rgb(p.title_text));
            let line = |a, b, c, d| {
                let _ = MoveToEx(dc, x + a, y + b, None);
                let _ = LineTo(dc, x + c, y + d);
            };
            match button {
                CaptionButton::Close => {
                    line(-5, -5, 6, 6);
                    line(-5, 5, 6, -6)
                }
                CaptionButton::Minimize => line(-5, 4, 6, 4),
                CaptionButton::Maximize => {
                    SelectObject(dc, GetStockObject(NULL_BRUSH));
                    let _ = Rectangle(dc, x - 5, y - 5, x + 6, y + 6);
                }
            }
        }
        let _ = RestoreDC(dc, saved);
    }
}
