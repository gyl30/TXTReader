//! libui's safe wrappers do not yet expose attributed drawing or fullscreen.
//! Keep the native callback table and all raw handles inside this module.
use super::Message;
use libui::controls::{Area, Window};
use libui_ffi::*;
use std::{
    cell::{Cell, RefCell},
    ffi::CString,
    sync::mpsc::Sender,
};
use txtreader_core::{Action, Screen};

pub fn fullscreen(window: &Window, active: bool) {
    // SAFETY: The application owns a live window on libui's UI thread.
    unsafe { uiWindowSetFullscreen(window.ptr(), active.into()) }
}

// libui passes the address of our first field back to each callback.
#[repr(C)]
pub struct Page {
    callbacks: uiAreaHandler,
    screen: RefCell<Screen>,
    size: Cell<(f64, f64)>,
    tx: Sender<Message>,
}

impl Page {
    pub fn new(screen: Screen, tx: Sender<Message>) -> Box<Self> {
        Box::new(Self {
            callbacks: uiAreaHandler {
                Draw: Some(draw),
                KeyEvent: Some(key),
                MouseEvent: Some(mouse),
                MouseCrossed: Some(crossed),
                DragBroken: Some(broken),
            },
            screen: RefCell::new(screen),
            size: Cell::default(),
            tx,
        })
    }

    /// # Safety
    /// Initialize libui first and keep the Page at a stable address through UI shutdown.
    pub unsafe fn area(&self) -> Area {
        // SAFETY: the first field is the callback table. libui stores this pointer
        // for event dispatch and reads the function pointers without modifying them.
        let handler = std::ptr::from_ref(self).cast_mut().cast::<uiAreaHandler>();
        unsafe { Area::from_ui_area(uiNewArea(handler)) }
    }

    pub fn update(&self, screen: Screen) {
        self.screen.replace(screen);
    }
}

extern "C" fn crossed(_: *mut uiAreaHandler, _: *mut uiArea, _: i32) {}
extern "C" fn broken(_: *mut uiAreaHandler, _: *mut uiArea) {}

extern "C" fn mouse(h: *mut uiAreaHandler, _: *mut uiArea, e: *mut uiAreaMouseEvent) {
    // SAFETY: h points to the callback table of a live Page. e is valid during this call.
    let (page, e) = unsafe { (&*h.cast::<Page>(), &*e) };
    if e.Down == 3 {
        let _ = page.tx.send(Message::Act(Action::ToggleMark));
    }
}

#[allow(non_upper_case_globals)]
extern "C" fn key(h: *mut uiAreaHandler, _: *mut uiArea, e: *mut uiAreaKeyEvent) -> i32 {
    // SAFETY: libui invokes the callback with a valid Page table and key event.
    let (page, e) = unsafe { (&*h.cast::<Page>(), &*e) };
    if e.Up != 0 || e.Modifier != 0 {
        return 0;
    }
    let name = match e.ExtKey {
        uiExtKeyPageDown => "pagedown",
        uiExtKeyPageUp => "pageup",
        uiExtKeyHome => "home",
        uiExtKeyEnd => "end",
        uiExtKeyEscape => "escape",
        uiExtKeyF5 => "f5",
        uiExtKeyF11 => "f11",
        uiExtKeyDelete => "delete",
        uiExtKeyUp => "up",
        uiExtKeyDown => "down",
        0 if e.Key != 0 => &char::from(e.Key as u8).to_ascii_lowercase().to_string(),
        _ => return 0,
    };
    let ctrl = e.Modifiers & uiModifierCtrl != 0;
    let shift = e.Modifiers & uiModifierShift != 0;
    if ctrl && name == "o" {
        let _ = page.tx.send(Message::Open);
        return 1;
    }
    let _ = page.tx.send(Message::Key(name.to_owned(), ctrl, shift));
    1
}

fn color(rgb: u32) -> (f64, f64, f64) {
    let channel = |shift: u32| f64::from((rgb >> shift) & 255) / 255.;
    (channel(16), channel(8), channel(0))
}

extern "C" fn draw(h: *mut uiAreaHandler, _: *mut uiArea, p: *mut uiAreaDrawParams) {
    // SAFETY: libui owns the context and parameters until this function returns.
    let (page, p) = unsafe { (&*h.cast::<Page>(), &*p) };
    let (w, h) = (p.AreaWidth, p.AreaHeight);
    if w < 48. || h < 48. {
        return;
    }
    if page.size.replace((w, h)) != (w, h) {
        let _ = page.tx.send(Message::Act(Action::Resize {
            width: (w - 36.) as f32,
            height: (h - 24.) as f32,
        }));
    }
    let s = page.screen.borrow();
    let (r, g, b) = color(s.paper);
    // SAFETY: A solid brush uses only the following initialized fields. All path,
    // string and layout objects are released here in reverse order of use.
    unsafe {
        let mut brush: uiDrawBrush = std::mem::zeroed();
        brush.Type = uiDrawBrushTypeSolid;
        brush.R = r;
        brush.G = g;
        brush.B = b;
        brush.A = 1.;
        let path = uiDrawNewPath(uiDrawFillModeWinding);
        uiDrawPathAddRectangle(path, 0., 0., w, h);
        uiDrawPathEnd(path);
        uiDrawFill(p.Context, path, &mut brush);
        uiDrawFreePath(path);
        let (r, g, b) = color(s.theme.palette().accent);
        brush.R = r;
        brush.G = g;
        brush.B = b;
        let accent = uiDrawNewPath(uiDrawFillModeWinding);
        uiDrawPathAddRectangle(
            accent,
            0.,
            0.,
            w,
            2. + f64::from(s.theme.palette().frame_width),
        );
        uiDrawPathEnd(accent);
        uiDrawFill(p.Context, accent, &mut brush);
        uiDrawFreePath(accent);
    }
    let mut font = uiFontDescriptor {
        Family: c"sans-serif".as_ptr().cast_mut(),
        Size: f64::from(s.font_size) * 0.75,
        Weight: uiTextWeightNormal,
        Italic: uiTextItalicNormal,
        Stretch: uiTextStretchNormal,
    };
    let width = f64::from(s.width).min(w - 36.);
    let step = f64::from(s.font_size * s.line_spacing);
    let (r, g, b) = color(s.ink);
    let mut y = 10.;
    let mut start = 0;
    for line in s.body.split('\n') {
        let end = start + line.len();
        if !line.is_empty()
            && let Ok(value) = CString::new(line.replace('\0', " "))
        {
            // SAFETY: The layout borrows font and text only while both are live.
            // Highlight ranges are UTF-8 byte offsets clipped to this line.
            unsafe {
                let text = uiNewAttributedString(value.as_ptr());
                uiAttributedStringSetAttribute(
                    text,
                    uiNewColorAttribute(r, g, b, 1.),
                    0,
                    line.len(),
                );
                for span in &s.highlights {
                    let a = span.start.max(start);
                    let b = span.end.min(end);
                    if a < b {
                        let (background, foreground) = if s.active_hit == Some(span.start) {
                            (s.match_bg, s.match_fg)
                        } else {
                            (s.match_tint, s.ink)
                        };
                        let (red, green, blue) = color(background);
                        uiAttributedStringSetAttribute(
                            text,
                            uiNewBackgroundAttribute(red, green, blue, 1.),
                            a - start,
                            b - start,
                        );
                        let (red, green, blue) = color(foreground);
                        uiAttributedStringSetAttribute(
                            text,
                            uiNewColorAttribute(red, green, blue, 1.),
                            a - start,
                            b - start,
                        );
                    }
                }
                let mut params = uiDrawTextLayoutParams {
                    String: text,
                    DefaultFont: &mut font,
                    Width: width,
                    Align: uiDrawTextAlignLeft,
                };
                let layout = uiDrawNewTextLayout(&mut params);
                let (mut measured, mut height) = (0., 0.);
                uiDrawTextLayoutExtents(layout, &mut measured, &mut height);
                uiDrawText(p.Context, layout, (w - width) / 2., y);
                uiDrawFreeTextLayout(layout);
                uiFreeAttributedString(text);
                y += step.max(height);
            }
        } else {
            y += step;
        }
        start = end + 1;
        if y >= h {
            break;
        }
    }
}
