use super::*;
use windows::Win32::UI::Controls::{
    EM_CHARFROMPOS, EM_LINEFROMCHAR, EM_LINEINDEX, EM_LINELENGTH, EM_POSFROMCHAR,
};

pub(super) fn family(s: &Screen) -> &str {
    if s.font_family.is_empty() {
        "Microsoft YaHei UI"
    } else {
        &s.font_family
    }
}

pub(super) fn choose_family(owner: HWND, s: &Screen) -> Option<String> {
    let mut font = LOGFONTW::default();
    for (dest, ch) in font
        .lfFaceName
        .iter_mut()
        .take(31)
        .zip(family(s).encode_utf16())
    {
        *dest = ch;
    }
    let mut dialog = CHOOSEFONTW {
        hwndOwner: owner,
        lStructSize: size_of::<CHOOSEFONTW>() as u32,
        lpLogFont: &raw mut font,
        Flags: CF_SCREENFONTS | CF_INITTOLOGFONTSTRUCT | CF_NOSIZESEL | CF_NOSTYLESEL,
        ..Default::default()
    };
    if !unsafe { ChooseFontW(&raw mut dialog) }.as_bool() {
        return None;
    }
    let n = font.lfFaceName.iter().position(|ch| *ch == 0)?;
    String::from_utf16(&font.lfFaceName[..n]).ok()
}

// RichEdit returns UTF-16 positions in visual lines, including soft wraps.
fn line_at(body: HWND, point: POINT, text: &str) -> Option<std::ops::Range<usize>> {
    let (start, len) = unsafe {
        let index = SendMessageW(
            body,
            EM_CHARFROMPOS,
            None,
            Some(LPARAM(&raw const point as isize)),
        )
        .0;
        let row = SendMessageW(
            body,
            EM_LINEFROMCHAR,
            Some(WPARAM(usize::try_from(index).ok()?)),
            None,
        )
        .0;
        let start = SendMessageW(
            body,
            EM_LINEINDEX,
            Some(WPARAM(usize::try_from(row).ok()?)),
            None,
        )
        .0;
        let start = usize::try_from(start).ok()?;
        let len = SendMessageW(body, EM_LINELENGTH, Some(WPARAM(start)), None).0;
        (start, usize::try_from(len).ok()?)
    };
    let byte = |units| {
        let mut offset = 0;
        for (index, ch) in text.char_indices() {
            if offset == units {
                return Some(index);
            }
            offset += ch.len_utf16();
        }
        (offset == units).then_some(text.len())
    };
    Some(byte(start)?..byte(start.checked_add(len)?)?)
}

pub(super) fn report_visible(body: HWND, screen: &Screen) -> Result<()> {
    let mut rect = RECT::default();
    unsafe {
        GetClientRect(body, &mut rect)?;
    }
    let mut chars = screen.body.char_indices();
    let mut units = 0;
    for row in 1..=screen.body.len() {
        let mut pos = POINT::default();
        let index = unsafe {
            let start = SendMessageW(body, EM_LINEINDEX, Some(WPARAM(row)), None).0;
            if start < 0 {
                break;
            }
            SendMessageW(
                body,
                EM_POSFROMCHAR,
                Some(WPARAM(&raw mut pos as usize)),
                Some(LPARAM(start)),
            );
            start as usize
        };
        if pos.y + screen.line_height().ceil() as i32 > rect.bottom {
            if let Some((offset, _)) = chars.find(|(_, ch)| {
                if units >= index {
                    return true;
                }
                units += ch.len_utf16();
                false
            }) {
                screen.report_visible(offset);
                return Ok(());
            }
            break;
        }
    }
    screen.report_visible(screen.body.len());
    Ok(())
}

pub(super) fn popup(owner: HWND, body: HWND, pos: POINT, s: &Screen) -> Result<Option<Action>> {
    let mut point = pos;
    unsafe { ScreenToClient(body, &raw mut point) }.ok()?;
    let line = line_at(body, point, &s.body);
    let marked = line.as_ref().is_some_and(|range| {
        txtreader_core::history::bookmark_slot(&s.bookmarks, range.clone()).is_ok()
    });
    let mut selection = CHARRANGE::default();
    let menu = unsafe { CreatePopupMenu()? };
    let result = (|| unsafe {
        SendMessageW(
            body,
            EM_EXGETSEL,
            None,
            Some(LPARAM(&raw mut selection as isize)),
        );
        let enabled = |ok| if ok { MF_ENABLED } else { MF_GRAYED };
        AppendMenuW(
            menu,
            enabled(line.is_some()),
            1,
            if marked {
                w!("删除书签")
            } else {
                w!("添加书签")
            },
        )?;
        AppendMenuW(menu, MF_STRING, 2, w!("书签列表"))?;
        AppendMenuW(
            menu,
            enabled(selection.cpMin != selection.cpMax),
            3,
            w!("复制"),
        )?;
        let command = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_RIGHTBUTTON,
            pos.x,
            pos.y,
            None,
            owner,
            None,
        );
        Ok(match command.0 {
            1 => line.map(|line| ToggleMarkAt {
                line,
                revision: s.body_revision,
            }),
            2 => Some(Action::Tab(Tab::Marks)),
            3 => {
                SendMessageW(body, WM_COPY, None, None);
                None
            }
            _ => None,
        })
    })();
    unsafe {
        DestroyMenu(menu)?;
    }
    result
}

pub(super) fn recent(owner: HWND, anchor: HWND, s: &Screen) -> Result<Option<Action>> {
    let mut bounds = RECT::default();
    let menu = unsafe {
        GetWindowRect(anchor, &mut bounds)?;
        CreatePopupMenu()?
    };
    let result = (|| unsafe {
        let count = s.recent_files.len();
        if count == 0 {
            AppendMenuW(menu, MF_GRAYED, 0, w!("（无最近文件）"))?;
        }
        for (i, file) in s.recent_files.iter().enumerate() {
            let label = file
                .name
                .replace('&', "&&")
                .replace(['\r', '\n', '\t'], " ");
            AppendMenuW(menu, MF_STRING, i + 1, &HSTRING::from(label))?;
        }
        AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null())?;
        AppendMenuW(
            menu,
            if count == 0 { MF_GRAYED } else { MF_STRING },
            count + 1,
            w!("清空列表"),
        )?;
        let command = TrackPopupMenu(
            menu,
            TPM_RETURNCMD,
            bounds.left,
            bounds.bottom,
            None,
            owner,
            None,
        );
        Ok(match command.0 as usize {
            0 => None,
            id if id <= count => Some(OpenRecent(id - 1)),
            id if id == count + 1
                && count != 0
                && MessageBoxW(
                    Some(owner),
                    &HSTRING::from(txtreader_core::commands::clear_confirmation(count)),
                    w!("清空列表"),
                    MB_YESNO | MB_DEFBUTTON2,
                ) == IDYES =>
            {
                Some(ClearRecent)
            }
            _ => None,
        })
    })();
    unsafe {
        DestroyMenu(menu)?;
    }
    result
}

pub(super) fn row_at(list: HWND, point: LPARAM) -> Option<usize> {
    unsafe {
        let hit = SendMessageW(list, LB_ITEMFROMPOINT, None, Some(point)).0;
        if hit >> 16 != 0 {
            return None;
        }
        let row = hit as usize & 0xffff;
        let mut bounds = RECT::default();
        let ok = SendMessageW(
            list,
            LB_GETITEMRECT,
            Some(WPARAM(row)),
            Some(LPARAM(&raw mut bounds as isize)),
        )
        .0;
        let p = POINT {
            x: point.0 as i16 as i32,
            y: (point.0 >> 16) as i16 as i32,
        };
        (ok > 0 && PtInRect(&bounds, p).as_bool()).then_some(row)
    }
}

pub(super) fn delete_popup(hwnd: HWND, pos: POINT) -> Result<bool> {
    unsafe {
        let menu = CreatePopupMenu()?;
        let result = AppendMenuW(menu, MF_STRING, 1, w!("删除书签")).map(|_| {
            TrackPopupMenu(
                menu,
                TPM_RETURNCMD | TPM_RIGHTBUTTON,
                pos.x,
                pos.y,
                None,
                hwnd,
                None,
            )
            .0 == 1
        });
        DestroyMenu(menu)?;
        result
    }
}
