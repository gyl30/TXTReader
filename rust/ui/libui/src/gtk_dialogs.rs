//! Native GTK dialogs used by the Linux libui backend.
use libui::controls::Window;
use std::{
    ffi::{CStr, c_char, c_void},
    os::unix::ffi::OsStrExt,
    path::PathBuf,
    ptr,
};

type Handle = *mut c_void;

unsafe extern "C" {
    fn gtk_message_dialog_new(
        parent: Handle,
        flags: i32,
        kind: i32,
        buttons: i32,
        format: *const c_char,
        ...
    ) -> Handle;
    fn gtk_dialog_set_default_response(dialog: Handle, response: i32);
    fn gtk_dialog_run(dialog: Handle) -> i32;
    fn gtk_widget_destroy(widget: Handle);
    fn gtk_file_chooser_dialog_new(
        title: *const c_char,
        parent: Handle,
        action: i32,
        first: *const c_char,
        ...
    ) -> Handle;
    fn gtk_file_filter_new() -> Handle;
    fn gtk_file_filter_set_name(filter: Handle, name: *const c_char);
    fn gtk_file_filter_add_pattern(filter: Handle, pattern: *const c_char);
    fn gtk_file_chooser_add_filter(chooser: Handle, filter: Handle);
    fn gtk_file_chooser_get_filename(chooser: Handle) -> *mut c_char;
    fn g_free(ptr: Handle);
}

pub fn open(window: &Window) -> Option<PathBuf> {
    const ACCEPT: i32 = -3;
    const CANCEL: i32 = -6;
    // SAFETY: the GTK owner is live on this thread. The chooser takes the
    // floating filter, and we copy and release the native filename before closing.
    unsafe {
        let parent = libui_ffi::uiControlHandle(window.ptr().cast()) as Handle;
        let chooser = gtk_file_chooser_dialog_new(
            c"打开小说".as_ptr(),
            parent,
            0,
            c"取消".as_ptr(),
            CANCEL,
            c"打开".as_ptr(),
            ACCEPT,
            ptr::null::<c_char>(),
        );
        let filter = gtk_file_filter_new();
        gtk_file_filter_set_name(filter, c"文本文件 (*.txt)".as_ptr());
        gtk_file_filter_add_pattern(filter, c"*.[tT][xX][tT]".as_ptr());
        gtk_file_chooser_add_filter(chooser, filter);
        let mut path = None;
        if gtk_dialog_run(chooser) == ACCEPT {
            let file = gtk_file_chooser_get_filename(chooser);
            if !file.is_null() {
                path = Some(PathBuf::from(std::ffi::OsStr::from_bytes(
                    CStr::from_ptr(file).to_bytes(),
                )));
                g_free(file.cast());
            }
        }
        gtk_widget_destroy(chooser);
        path
    }
}

pub fn confirm_clear(window: &Window, count: usize) -> bool {
    let text = std::ffi::CString::new(txtreader_core::commands::clear_confirmation(count))
        .expect("固定文案和数字不含空字符");
    // SAFETY: the libui window remains live throughout gtk_dialog_run.
    unsafe {
        let parent = libui_ffi::uiControlHandle(window.ptr().cast()) as Handle;
        let dialog = gtk_message_dialog_new(parent, 1, 2, 4, c"%s".as_ptr(), text.as_ptr());
        gtk_dialog_set_default_response(dialog, -9); // GTK_RESPONSE_NO
        let response = gtk_dialog_run(dialog);
        gtk_widget_destroy(dialog);
        response == -8 // GTK_RESPONSE_YES
    }
}
