use super::*;
use std::sync::OnceLock;
use windows::Win32::UI::Shell::{
    NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW,
    Shell_NotifyIconW,
};

pub(super) const CALLBACK: u32 = WM_APP + 1;
pub(super) const HIDDEN: u32 = WM_APP + 2;
static TASKBAR_CREATED: OnceLock<u32> = OnceLock::new();

fn data(hwnd: HWND) -> NOTIFYICONDATAW {
    NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: 1,
        ..Default::default()
    }
}

// Re-check the actual shell before hiding. A previous successful add may
// have been lost when Explorer exited.
pub(super) fn sync(hwnd: HWND) -> bool {
    let created =
        TASKBAR_CREATED.get_or_init(|| unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) });
    if *created == 0 {
        return false;
    }
    let mut icon = data(hwnd);
    icon.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
    icon.uCallbackMessage = CALLBACK;
    let mut tip = [0; 128];
    for (dest, ch) in tip.iter_mut().zip("TXT 小说阅读器".encode_utf16()) {
        *dest = ch;
    }
    icon.szTip = tip;
    unsafe {
        let handle = SendMessageW(hwnd, WM_GETICON, Some(WPARAM(ICON_SMALL as usize)), None);
        if handle.0 == 0 {
            return false;
        }
        icon.hIcon = HICON(handle.0 as *mut _);
        Shell_NotifyIconW(NIM_MODIFY, &icon).as_bool()
            || Shell_NotifyIconW(NIM_ADD, &icon).as_bool()
    }
}

pub(super) fn remove(hwnd: HWND) {
    unsafe {
        let _ = Shell_NotifyIconW(NIM_DELETE, &data(hwnd));
    }
}

pub(super) fn restarted(msg: u32) -> bool {
    msg != 0 && TASKBAR_CREATED.get() == Some(&msg)
}

pub(super) fn show(hwnd: HWND) {
    unsafe {
        let _ = ShowWindow(
            hwnd,
            if IsIconic(hwnd).as_bool() {
                SW_RESTORE
            } else {
                SW_SHOW
            },
        );
        let _ = SetForegroundWindow(hwnd);
    }
}

pub(super) fn hide(hwnd: HWND) -> bool {
    if !sync(hwnd) {
        return false;
    }
    unsafe {
        let _ = ShowWindow(hwnd, SW_HIDE);
        let _ = PostMessageW(Some(hwnd), HIDDEN, WPARAM(0), LPARAM(0));
    }
    true
}

fn toggle(hwnd: HWND) {
    if unsafe { IsWindowVisible(hwnd).as_bool() && !IsIconic(hwnd).as_bool() } {
        hide(hwnd);
    } else {
        show(hwnd);
    }
}

fn menu(hwnd: HWND) -> Result<()> {
    let popup = unsafe { CreatePopupMenu()? };
    let action = (|| -> Result<i32> {
        let mut at = POINT::default();
        unsafe {
            GetCursorPos(&mut at)?;
            AppendMenuW(popup, MF_STRING, 1, w!("显示/隐藏"))?;
            AppendMenuW(popup, MF_STRING, 2, w!("退出"))?;
            let _ = SetForegroundWindow(hwnd);
            let result = TrackPopupMenu(
                popup,
                TPM_RETURNCMD | TPM_RIGHTBUTTON,
                at.x,
                at.y,
                None,
                hwnd,
                None,
            );
            let _ = PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0));
            Ok(result.0)
        }
    })();
    unsafe {
        DestroyMenu(popup)?;
    }
    match action? {
        1 => toggle(hwnd),
        2 => unsafe {
            DestroyWindow(hwnd)?;
        },
        _ => {}
    }
    Ok(())
}

pub(super) fn event(hwnd: HWND, msg: u32) {
    match msg {
        WM_LBUTTONUP => toggle(hwnd),
        WM_RBUTTONUP => {
            if menu(hwnd).is_err() {
                show(hwnd);
            }
        }
        _ => {}
    }
}
