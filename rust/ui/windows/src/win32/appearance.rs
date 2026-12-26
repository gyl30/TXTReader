use super::{OPEN, THEME, get_text, rgb};
use txtreader_core::theme::Theme;
use windows::Win32::{
    Foundation::*,
    Graphics::{Dwm::*, Gdi::*},
    UI::{
        Controls::{DRAWITEMSTRUCT, ODS_DISABLED, ODS_FOCUS, ODS_SELECTED},
        WindowsAndMessaging::*,
    },
};

// GWLP_USERDATA holds only the palette index. Redraw messages are synchronous and can
// arrive before the reader is created or while it is mutating its current Screen.
pub fn current(hwnd: HWND) -> Theme {
    let index = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as usize;
    Theme::ALL.get(index).copied().unwrap_or_default()
}

pub fn apply(hwnd: HWND, theme: Theme) {
    let p = theme.palette();
    unsafe {
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, theme as isize);
        // Keep native window controls. Older systems ignore unsupported DWM attributes.
        for (attribute, value) in [
            (
                DWMWA_USE_IMMERSIVE_DARK_MODE,
                u32::from(theme == Theme::Dark),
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
    let p = current(hwnd).palette();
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
    let theme = current(hwnd);
    let p = theme.palette();
    let mut rect = item.rcItem;
    let dc = item.hDC;
    let primary = item.CtlID as usize == OPEN;
    let pressed = item.itemState.0 & ODS_SELECTED.0 != 0;
    let focused = item.itemState.0 & ODS_FOCUS.0 != 0;
    let mut ink = p.text;
    match theme {
        _ if pressed => gradient(dc, rect, p.selected, p.hover),
        Theme::MacOs => {
            let middle = (rect.top + rect.bottom) / 2;
            let (a, b, c, d) = if primary {
                (0xd3e6fa, 0x9cc5f2, 0x7fb4ee, 0xc3e2fc)
            } else {
                (p.base, 0xf4f4f4, 0xe9e9e9, 0xfbfbfb)
            };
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
        _ if primary => {
            ink = p.accent_text;
            gradient(dc, rect, p.accent, p.accent);
        }
        _ => gradient(dc, rect, p.base, p.base),
    }
    if item.itemState.0 & ODS_DISABLED.0 != 0 {
        ink = p.muted;
    }
    let border = if focused || primary || item.CtlID as usize == THEME {
        p.accent
    } else {
        p.border
    };
    let mut text: Vec<_> = get_text(item.hwndItem).encode_utf16().collect();
    unsafe {
        let saved = SaveDC(dc);
        SetDCBrushColor(dc, rgb(border));
        FrameRect(dc, &rect, HBRUSH(GetStockObject(DC_BRUSH).0));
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
