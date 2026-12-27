use crate::Message;
use libui::controls::Window;
use std::{
    ffi::{c_char, c_void},
    sync::mpsc::Sender,
};
use txtreader_core::{Action, commands};

type Handle = *mut c_void;
type Receive = unsafe extern "C" fn(Handle, Handle, i32, i32, Handle, u32, u32, Handle);

#[link(name = "gtk-3")]
unsafe extern "C" {
    fn gtk_drag_dest_set(widget: Handle, flags: u32, targets: Handle, count: i32, actions: u32);
    fn gtk_drag_dest_add_uri_targets(widget: Handle);
    fn gtk_selection_data_get_data_with_length(data: Handle, len: *mut i32) -> *const u8;
}

#[link(name = "gobject-2.0")]
unsafe extern "C" {
    fn g_signal_connect_data(
        widget: Handle,
        event: *const c_char,
        receive: Receive,
        data: Handle,
        destroy: unsafe extern "C" fn(Handle, Handle),
        flags: u32,
    ) -> std::ffi::c_ulong;
}

unsafe extern "C" fn receive(
    _: Handle,
    _: Handle,
    _: i32,
    _: i32,
    data: Handle,
    _: u32,
    _: u32,
    sender: Handle,
) {
    let mut len = 0;
    // SAFETY: GTK owns this selection for the duration of drag-data-received.
    let bytes = unsafe { gtk_selection_data_get_data_with_length(data, &mut len) };
    if bytes.is_null() || len <= 0 {
        return;
    }
    // SAFETY: the selection contains len bytes. The signal owns the boxed sender.
    let (bytes, tx) = unsafe {
        (
            std::slice::from_raw_parts(bytes, len as usize),
            &*sender.cast::<Sender<Message>>(),
        )
    };
    if let Ok(text) = std::str::from_utf8(bytes)
        && let Some(path) = commands::dropped_uri(text)
    {
        let _ = tx.send(Message::Act(Action::DropFile(path)));
    }
}

unsafe extern "C" fn destroy(sender: Handle, _: Handle) {
    // SAFETY: GObject calls this once when it releases the signal connection.
    unsafe { drop(Box::from_raw(sender.cast::<Sender<Message>>())) }
}

pub fn install(window: &Window, tx: &Sender<Message>) {
    const GTK_DEST_DEFAULT_ALL: u32 = 7;
    const GDK_ACTION_COPY: u32 = 2;
    // SAFETY: libui exposes a live GtkWindow here. The callback signatures
    // match drag-data-received and GClosureNotify on the GTK main thread.
    unsafe {
        let widget = libui_ffi::uiControlHandle(window.ptr().cast()) as Handle;
        gtk_drag_dest_set(
            widget,
            GTK_DEST_DEFAULT_ALL,
            std::ptr::null_mut(),
            0,
            GDK_ACTION_COPY,
        );
        gtk_drag_dest_add_uri_targets(widget);
        g_signal_connect_data(
            widget,
            c"drag-data-received".as_ptr(),
            receive,
            Box::into_raw(Box::new(tx.clone())).cast(),
            destroy,
            0,
        );
    }
}
