//! GTK 3 menus for the Linux libui backend.
use super::{Message, Sender};
use libui::controls::Button;
use std::{
    ffi::{CString, c_char, c_void},
    ptr,
};
use txtreader_core::{Action, RecentFile};

type Handle = *mut c_void;
type Callback = unsafe extern "C" fn(Handle, Handle);
unsafe extern "C" {
    fn gtk_menu_new() -> Handle;
    fn gtk_menu_attach_to_widget(menu: Handle, widget: Handle, detach: Handle);
    fn gtk_menu_item_new_with_label(label: *const c_char) -> Handle;
    fn gtk_separator_menu_item_new() -> Handle;
    fn gtk_menu_shell_append(menu: Handle, item: Handle);
    fn gtk_menu_popup_at_widget(
        menu: Handle,
        widget: Handle,
        widget_anchor: i32,
        menu_anchor: i32,
        event: Handle,
    );
    fn gtk_widget_show_all(widget: Handle);
    fn gtk_widget_destroy(widget: Handle);
    fn gtk_widget_set_sensitive(widget: Handle, sensitive: i32);
    fn gtk_widget_set_tooltip_text(widget: Handle, tip: *const c_char);
    fn g_cclosure_new(callback: Callback, data: Handle, destroy: Option<Callback>) -> Handle;
    fn g_signal_connect_closure(
        widget: Handle,
        signal: *const c_char,
        closure: Handle,
        after: i32,
    ) -> std::ffi::c_ulong;
}

struct Choice(Sender<Message>, Option<usize>);

unsafe extern "C" fn activate(_: Handle, data: Handle) {
    // SAFETY: this signal owns the Choice until the closure is released.
    let choice = unsafe { &*data.cast::<Choice>() };
    let _ = choice.0.send(match choice.1 {
        Some(i) => Message::Act(Action::OpenRecent(i)),
        None => Message::ClearMenu,
    });
}

unsafe extern "C" fn release(data: Handle, _: Handle) {
    // SAFETY: one boxed Choice was allocated per activation closure.
    unsafe { drop(Box::from_raw(data.cast::<Choice>())) }
}

unsafe extern "C" fn closed(menu: Handle, _: Handle) {
    // SAFETY: selection-done runs after activation or cancellation.
    unsafe { gtk_widget_destroy(menu) }
}

pub fn show(anchor: &Button, files: &[RecentFile], tx: &Sender<Message>) {
    // SAFETY: GTK takes ownership of the menu and its items. Each closure
    // owns a sender, never a pointer to a temporary Screen or file name.
    unsafe {
        let button = libui_ffi::uiControlHandle(anchor.ptr().cast()) as Handle;
        let menu = gtk_menu_new();
        gtk_menu_attach_to_widget(menu, button, ptr::null_mut());
        let add = |name: &str, index: Option<usize>| {
            let name = CString::new(name.replace('\0', " ")).unwrap();
            let item = gtk_menu_item_new_with_label(name.as_ptr());
            gtk_menu_shell_append(menu, item);
            if files.is_empty() {
                gtk_widget_set_sensitive(item, 0);
            } else {
                let data = Box::into_raw(Box::new(Choice(tx.clone(), index))).cast();
                let closure = g_cclosure_new(activate, data, Some(release));
                g_signal_connect_closure(item, c"activate".as_ptr(), closure, 0);
            }
            item
        };
        if files.is_empty() {
            add("（无最近文件）", None);
        }
        for (i, file) in files.iter().enumerate() {
            let item = add(&file.name, Some(i));
            if let Ok(path) = CString::new(file.path.as_str()) {
                gtk_widget_set_tooltip_text(item, path.as_ptr());
            }
        }
        gtk_menu_shell_append(menu, gtk_separator_menu_item_new());
        add("清空列表", None);
        let cleanup = g_cclosure_new(closed, ptr::null_mut(), None);
        g_signal_connect_closure(menu, c"selection-done".as_ptr(), cleanup, 0);
        gtk_widget_show_all(menu);
        // GDK_GRAVITY_SOUTH_WEST / GDK_GRAVITY_NORTH_WEST
        gtk_menu_popup_at_widget(menu, button, 7, 1, ptr::null_mut());
    }
}
