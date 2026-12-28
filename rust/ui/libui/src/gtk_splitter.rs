use super::{Message, Sender};
use libui::controls::{Area, AreaHandler, AreaMouseEvent};
use std::ffi::{c_char, c_void};

type Handle = *mut c_void;

unsafe extern "C" {
    fn gtk_widget_set_size_request(widget: Handle, width: i32, height: i32);
    fn gtk_widget_get_window(widget: Handle) -> Handle;
    fn gtk_widget_get_display(widget: Handle) -> Handle;
    fn gdk_cursor_new_from_name(display: Handle, name: *const c_char) -> Handle;
    fn gdk_window_set_cursor(window: Handle, cursor: Handle);
    fn g_object_unref(object: Handle);
}

struct Splitter {
    tx: Sender<Message>,
    start: Option<f64>,
}

impl AreaHandler for Splitter {
    fn mouse_event(&mut self, _: &Area, event: &AreaMouseEvent) {
        if event.down == 1 {
            self.start = Some(event.x);
        }
        if let Some(start) = self.start
            && event.held_1_to_64 & 1 != 0
        {
            let _ = self.tx.send(Message::DragSidebar((event.x - start) as f32));
        }
        if event.up == 1 && self.start.take().is_some() {
            let _ = self.tx.send(Message::EndDrag);
        }
    }
    fn drag_broken(&mut self, _: &Area) {
        self.start = None;
    }
    fn mouse_crossed(&mut self, area: &Area, left: bool) {
        if left {
            return;
        }
        // SAFETY: the area is mapped when the crossing event is delivered.
        unsafe {
            let widget = libui_ffi::uiControlHandle(area.ptr().cast()) as Handle;
            let window = gtk_widget_get_window(widget);
            if !window.is_null() {
                let cursor = gdk_cursor_new_from_name(
                    gtk_widget_get_display(widget),
                    c"col-resize".as_ptr(),
                );
                if !cursor.is_null() {
                    gdk_window_set_cursor(window, cursor);
                    g_object_unref(cursor);
                }
            }
        }
    }
}

pub fn new(tx: &Sender<Message>) -> Area {
    let area = Area::new(Box::new(Splitter {
        tx: tx.clone(),
        start: None,
    }));
    // SAFETY: libui owns the GtkDrawingArea for the splitter.
    unsafe {
        gtk_widget_set_size_request(
            libui_ffi::uiControlHandle(area.ptr().cast()) as Handle,
            8,
            -1,
        );
    }
    area
}
