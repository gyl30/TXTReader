//! libui's safe wrappers do not yet expose attributed drawing or fullscreen.
//! Keep the native callback table and all raw handles inside this module.
use super::Message;
use libui::controls::{Area, Entry, SearchEntry, Window};
use libui_ffi::*;
use std::ops::Range;
use std::{
    cell::{Cell, RefCell},
    ffi::{CStr, CString, c_void},
    sync::mpsc::Sender,
};
use txtreader_core::{Action, Screen, tracking::TrackedText};

pub fn fullscreen(window: &Window, active: bool) {
    // SAFETY: The application owns a live window on libui's UI thread.
    unsafe { uiWindowSetFullscreen(window.ptr(), active.into()) }
}

// libui 0.5 omits uiFreeText in both TextEntry::value and SearchEntry::on_changed.
unsafe fn entry_text(entry: *mut uiEntry) -> String {
    // SAFETY: a live uiEntry returns an owned NUL-terminated UTF-8 string.
    unsafe {
        let text = uiEntryText(entry);
        let value = CStr::from_ptr(text).to_string_lossy().into_owned();
        uiFreeText(text);
        value
    }
}

#[cfg(target_os = "linux")]
pub fn search_text(input: &SearchEntry) -> String {
    // SAFETY: SearchEntry wraps a live uiEntry on the UI thread.
    unsafe { entry_text(input.ptr()) }
}

pub fn rule_text(input: &Entry) -> String {
    // SAFETY: Entry wraps a live uiEntry on the UI thread.
    unsafe { entry_text(input.ptr()) }
}

// libui passes the address of our first field back to each callback.
#[repr(C)]
pub struct Page {
    callbacks: uiAreaHandler,
    screen: RefCell<Screen>,
    size: Cell<(f64, f64)>,
    held_toggle: Cell<Option<(u32, i8)>>,
    tx: Sender<Message>,
    rows: RefCell<Vec<(Range<f64>, Range<usize>)>>,
    layout: RefCell<Option<PageLayout>>,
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
            held_toggle: Cell::default(),
            tx,
            rows: RefCell::default(),
            layout: RefCell::default(),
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

    /// # Safety
    /// Keep this page at a stable address for the lifetime of the search entry.
    pub unsafe fn watch_search(&self, input: &SearchEntry) {
        extern "C" fn changed(entry: *mut uiEntry, data: *mut c_void) {
            // SAFETY: libui supplies the live entry and the sender registered below.
            unsafe {
                let tx = &*data.cast::<Sender<Message>>();
                let text = entry_text(entry);
                if text.is_empty() {
                    let _ = tx.send(Message::SearchCleared);
                }
                // 非 GTK 后端的 libui 没有输入框的 Enter 回调，直接提交编辑后的查询。
                #[cfg(not(target_os = "linux"))]
                if !text.is_empty() {
                    let _ = tx.send(Message::Act(Action::Search(text)));
                }
            }
        }
        let data = std::ptr::from_ref(&self.tx).cast_mut().cast();
        // SAFETY: libui retains the sender pointer until the entry is destroyed.
        unsafe { uiEntryOnChanged(input.ptr(), Some(changed), data) }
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
        let screen = page.screen.borrow();
        let line = page
            .rows
            .borrow()
            .iter()
            .find(|(ys, _)| ys.contains(&e.Y))
            .filter(|(_, line)| screen.loaded && line.start < screen.body.len())
            .map(|(_, line)| line.clone());
        let _ = page.tx.send(Message::Context(line, screen.body_revision));
    } else if e.Down == 1 {
        let _ = page.tx.send(Message::Dismiss);
    }
}

#[allow(non_upper_case_globals)]
extern "C" fn key(h: *mut uiAreaHandler, _: *mut uiArea, e: *mut uiAreaKeyEvent) -> i32 {
    // SAFETY: libui invokes the callback with a valid Page table and key event.
    let (page, e) = unsafe { (&*h.cast::<Page>(), &*e) };
    let key = (e.ExtKey, e.Key);
    if e.Up != 0 && page.held_toggle.get() == Some(key) {
        page.held_toggle.set(None);
    }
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
    let ctrl = e.Modifiers & uiModifierCtrl != 0
        || cfg!(target_os = "macos") && e.Modifiers & uiModifierSuper != 0;
    let shift = e.Modifiers & uiModifierShift != 0;
    if txtreader_core::commands::toggle_shortcut(name, ctrl)
        && page.held_toggle.replace(Some(key)) == Some(key)
    {
        return 1;
    }
    if ctrl && matches!(name, "o" | "r") {
        let _ = page.tx.send(if name == "o" {
            Message::Open
        } else {
            Message::Rule
        });
        return 1;
    }
    let _ = page.tx.send(Message::Key(name.to_owned(), ctrl, shift));
    1
}

fn color(rgb: u32) -> (f64, f64, f64) {
    let channel = |shift: u32| f64::from((rgb >> shift) & 255) / 255.;
    (channel(16), channel(8), channel(0))
}

// libui has no hit-test API. Cache measured visual rows and use exactly
// those ranges for drawing, highlights and secondary-click hit testing.
struct PageLayout {
    revision: u64,
    width: f64,
    capacity: usize,
    tracked: TrackedText,
    lines: Vec<(Range<usize>, f64, bool)>,
}

impl PageLayout {
    fn new(s: &Screen, width: f64, capacity: usize, font: &mut uiFontDescriptor) -> Self {
        let tracked = TrackedText::new(&s.body, s.font_size, s.letter_spacing);
        let mut lines = Vec::new();
        let mut start = 0;
        'page: for logical in tracked.text.split('\n') {
            let offset = tracked.source(start..start).start;
            let heading = s.headings.binary_search(&offset).is_ok();
            font.Weight = if heading {
                uiTextWeightNormal
            } else {
                uiTextWeightLight
            };
            let indent = (offset > 0 || s.indent) && !logical.starts_with(char::is_whitespace);
            let mut inset = if indent {
                (2. * f64::from(s.font_size)).min(width / 2.)
            } else {
                0.
            };
            let end = start + logical.len();
            loop {
                let stop = tracked.row_end(start..end, |text| measure(text, font) <= width - inset);
                lines.push((start..stop, inset, heading));
                inset = 0.;
                if lines.len() >= capacity {
                    break 'page;
                }
                if stop == end {
                    break;
                }
                start = stop;
            }
            start = end + 1;
        }
        Self {
            revision: s.body_revision,
            width,
            capacity,
            tracked,
            lines,
        }
    }
}

fn measure(value: &str, font: &mut uiFontDescriptor) -> f64 {
    let Ok(value) = CString::new(value.replace('\0', " ")) else {
        return 0.;
    };
    // SAFETY: value and font remain live through text layout and measurement.
    unsafe {
        let text = uiNewAttributedString(value.as_ptr());
        let mut params = uiDrawTextLayoutParams {
            String: text,
            DefaultFont: font,
            Width: 1_000_000.,
            Align: uiDrawTextAlignLeft,
        };
        let layout = uiDrawNewTextLayout(&mut params);
        let (mut measured, mut height) = (0., 0.);
        uiDrawTextLayoutExtents(layout, &mut measured, &mut height);
        uiDrawFreeTextLayout(layout);
        uiFreeAttributedString(text);
        measured
    }
}

extern "C" fn draw(h: *mut uiAreaHandler, _: *mut uiArea, p: *mut uiAreaDrawParams) {
    // SAFETY: libui owns the context and parameters until this function returns.
    let (page, p) = unsafe { (&*h.cast::<Page>(), &*p) };
    let (w, h) = (p.AreaWidth, p.AreaHeight);
    if w < 48. || h < 48. {
        return;
    }
    let available = w - 2. * (w / 14.).clamp(16., 44.);
    if page.size.replace((w, h)) != (w, h) {
        let _ = page.tx.send(Message::Act(Action::Resize {
            width: available as f32,
            height: h as f32,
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
    }
    let family = CString::new(s.font_family.as_str())
        .ok()
        .filter(|s| !s.is_empty());
    let mut font = uiFontDescriptor {
        Family: family
            .as_deref()
            .unwrap_or(c"sans-serif")
            .as_ptr()
            .cast_mut(),
        Size: f64::from(s.font_size) * 0.75,
        Weight: uiTextWeightNormal,
        Italic: uiTextItalicNormal,
        Stretch: uiTextStretchNormal,
    };
    let width = f64::from(s.width).min(available);
    let step = f64::from(s.line_height());
    let top = f64::from(s.heading_space().max(4.));
    let mut y = top - f64::from(s.scroll_y);
    let capacity = (h / step).ceil() as usize + 2;
    let mut cache = page.layout.borrow_mut();
    if cache
        .as_ref()
        .is_none_or(|l| l.revision != s.body_revision || l.width != width || l.capacity < capacity)
    {
        *cache = Some(PageLayout::new(&s, width, capacity, &mut font));
    }
    let Some(layout) = cache.as_ref() else {
        return;
    };
    let tracked = &layout.tracked;
    let hits: Vec<_> = s
        .highlights
        .iter()
        .map(|hit| {
            (
                tracked.display(hit.clone()),
                s.active_hit == Some(hit.start),
            )
        })
        .collect();
    let mut rows = page.rows.borrow_mut();
    rows.clear();
    let mut visible = s.body.len();
    for &(Range { start, end }, inset, heading) in &layout.lines {
        let (r, g, b) = color(if heading { s.heading_ink } else { s.ink });
        if start > 0 && tracked.text[..start].ends_with('\n') {
            y += f64::from(s.paragraph_gap());
        }
        if start > 0 && y + f64::from(s.text_height()) > h {
            visible = tracked.source(start..start).start;
            break;
        }
        let top = y;
        let line = &tracked.text[start..end];
        if !line.is_empty()
            && let Ok(value) = CString::new(line.replace('\0', " "))
        {
            // SAFETY: The layout borrows font and text only while both are live.
            // Highlight ranges are UTF-8 byte offsets clipped to this line.
            unsafe {
                font.Weight = if heading {
                    uiTextWeightNormal
                } else {
                    uiTextWeightLight
                };
                let text = uiNewAttributedString(value.as_ptr());
                uiAttributedStringSetAttribute(
                    text,
                    uiNewColorAttribute(r, g, b, 1.),
                    0,
                    line.len(),
                );
                for (span, active) in &hits {
                    let a = span.start.max(start);
                    let b = span.end.min(end);
                    if a < b {
                        let (background, foreground) = if *active {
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
                    Width: width - inset,
                    Align: uiDrawTextAlignLeft,
                };
                let layout = uiDrawNewTextLayout(&mut params);
                let (mut measured, mut height) = (0., 0.);
                uiDrawTextLayoutExtents(layout, &mut measured, &mut height);
                uiDrawText(p.Context, layout, (w - width) / 2. + inset, y);
                uiDrawFreeTextLayout(layout);
                uiFreeAttributedString(text);
                y += step.max(height);
            }
        } else {
            y += step;
        }
        rows.push((top..y, tracked.source(start..end)));
    }
    s.report_visible(visible);
}
