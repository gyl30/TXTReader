//! GTK 3 menus for the Linux libui backend.
use super::gtk_style::tree;
use super::{Message, Sender};
use libui::controls::{Button, Table};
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

struct Choice(Sender<Message>, Option<Action>);

unsafe extern "C" fn activate(_: Handle, data: Handle) {
    // SAFETY: this signal owns the Choice until the closure is released.
    let choice = unsafe { &*data.cast::<Choice>() };
    let _ = choice.0.send(match choice.1.clone() {
        Some(action) => Message::Act(action),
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
        let add = |name: &str, action: Option<Action>| {
            let name = CString::new(name.replace('\0', " ")).unwrap();
            let item = gtk_menu_item_new_with_label(name.as_ptr());
            gtk_menu_shell_append(menu, item);
            if files.is_empty() {
                gtk_widget_set_sensitive(item, 0);
            } else {
                connect_item(item, tx, action);
            }
            item
        };
        if files.is_empty() {
            add("（无最近文件）", None);
        }
        for (i, file) in files.iter().enumerate() {
            let item = add(&file.name, Some(Action::OpenRecent(i)));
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

unsafe fn connect_item(item: Handle, tx: &Sender<Message>, action: Option<Action>) {
    let data = Box::into_raw(Box::new(Choice(tx.clone(), action))).cast();
    unsafe {
        let closure = g_cclosure_new(activate, data, Some(release));
        g_signal_connect_closure(item, c"activate".as_ptr(), closure, 0);
    }
}

unsafe extern "C" {
    fn gtk_tree_view_set_tooltip_column(tree: Handle, column: i32);
    fn gtk_tree_view_get_path_at_pos(
        tree: Handle,
        x: i32,
        y: i32,
        path: *mut Handle,
        col: Handle,
        dx: Handle,
        dy: Handle,
    ) -> i32;
    fn gtk_tree_path_free(path: Handle);
    fn gtk_tree_path_get_indices(path: Handle) -> *const i32;
    fn gtk_menu_popup_at_pointer(menu: Handle, event: Handle);
    fn gdk_event_get_coords(event: Handle, x: *mut f64, y: *mut f64) -> i32;
    fn gdk_event_get_button(event: Handle, button: *mut u32) -> i32;
    fn g_signal_handler_block(tree: Handle, id: std::ffi::c_ulong);
    fn g_signal_handler_unblock(tree: Handle, id: std::ffi::c_ulong);
}

unsafe extern "C" fn right_click(tree: Handle, event: Handle, data: Handle) -> i32 {
    let mut button = 0;
    let (mut x, mut y) = (0., 0.);
    let mut path = ptr::null_mut();
    // GTK owns the tree and event. The path outlives only this lookup.
    unsafe {
        if gdk_event_get_button(event, &mut button) == 0
            || button != 3
            || gdk_event_get_coords(event, &mut x, &mut y) == 0
            || gtk_tree_view_get_path_at_pos(
                tree,
                x as i32,
                y as i32,
                &mut path,
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
            ) == 0
        {
            return 0;
        }
        let index = *gtk_tree_path_get_indices(path) as usize;
        gtk_tree_path_free(path);
        let menu = gtk_menu_new();
        gtk_menu_attach_to_widget(menu, tree, ptr::null_mut());
        let item = gtk_menu_item_new_with_label(c"删除书签".as_ptr());
        gtk_menu_shell_append(menu, item);
        let choice = &*data.cast::<Choice>();
        connect_item(item, &choice.0, Some(Action::DeleteMarkAt(index)));
        let cleanup = g_cclosure_new(closed, ptr::null_mut(), None);
        g_signal_connect_closure(menu, c"selection-done".as_ptr(), cleanup, 0);
        gtk_widget_show_all(menu);
        gtk_menu_popup_at_pointer(menu, event);
        1
    }
}

pub fn install_list(table: &Table, tx: &Sender<Message>) -> std::ffi::c_ulong {
    let tree = tree(table);
    // The signal retains the sender until GtkTreeView is destroyed.
    unsafe {
        gtk_tree_view_set_tooltip_column(tree, 1);
        let data = Box::into_raw(Box::new(Choice(tx.clone(), None))).cast();
        let callback = std::mem::transmute::<
            unsafe extern "C" fn(Handle, Handle, Handle) -> i32,
            Callback,
        >(right_click);
        let closure = g_cclosure_new(callback, data, Some(release));
        let id = g_signal_connect_closure(tree, c"button-press-event".as_ptr(), closure, 0);
        g_signal_handler_block(tree, id);
        id
    }
}

pub fn set_marks(table: &Table, id: std::ffi::c_ulong, enabled: bool) {
    unsafe {
        if enabled {
            g_signal_handler_unblock(tree(table), id);
        } else {
            g_signal_handler_block(tree(table), id);
        }
    }
}
