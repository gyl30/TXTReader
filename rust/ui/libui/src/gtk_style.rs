//! Linux 下 libui 的原生控件是 GTK 3 控件。使用它已链接的样式接口，
//! 其它平台仍保留系统控件，并由跨平台的阅读画布显示主题颜色。
use libui::controls::{Area, Button, Combobox, Entry, FontButton, Label, SearchEntry};
use std::ffi::{CString, c_char, c_void};
use txtreader_core::theme::Theme;

type Handle = *mut c_void;

#[link(name = "gtk-3")]
unsafe extern "C" {
    fn gtk_css_provider_new() -> Handle;
    fn gtk_css_provider_load_from_data(
        provider: Handle,
        data: *const c_char,
        len: isize,
        error: *mut Handle,
    ) -> i32;
    fn gtk_style_context_add_provider_for_screen(screen: Handle, provider: Handle, priority: u32);
    fn gtk_style_context_remove_provider_for_screen(screen: Handle, provider: Handle);
    fn gtk_widget_set_name(widget: Handle, name: *const c_char);
}

#[link(name = "gdk-3")]
unsafe extern "C" {
    fn gdk_screen_get_default() -> Handle;
}

#[link(name = "gobject-2.0")]
unsafe extern "C" {
    fn g_object_unref(object: Handle);
}

pub struct Style {
    screen: Handle,
    provider: Handle,
}

impl Style {
    pub fn new(theme_button: &Button) -> Self {
        // SAFETY: libui 已在主线程初始化。uiUnixControlDefaultHandle 为 GtkWidget*，
        // GTK 复制控件名。样式对象由此处持有，到 UI 结束之前释放。
        unsafe {
            let widget = libui_ffi::uiControlHandle(theme_button.ptr().cast()) as Handle;
            gtk_widget_set_name(widget, c"reader-theme".as_ptr());
            let screen = gdk_screen_get_default();
            let provider = gtk_css_provider_new();
            const GTK_STYLE_PROVIDER_PRIORITY_APPLICATION: u32 = 600;
            gtk_style_context_add_provider_for_screen(
                screen,
                provider,
                GTK_STYLE_PROVIDER_PRIORITY_APPLICATION,
            );
            Self { screen, provider }
        }
    }

    pub fn apply(&self, theme: Theme) {
        let p = theme.palette();
        let buttons = match theme {
            Theme::Xp => {
                "background: linear-gradient(#fff,#ece9d8); border: 1px solid #466090; border-radius: 3px;"
            }
            Theme::MacOs => {
                "background: linear-gradient(#fff,#ddd); border: 1px solid #aaa; border-radius: 8px;"
            }
            _ => "background: @chrome; border: 1px solid @edge; border-radius: 4px;",
        };
        let css=format!("
            @define-color chrome #{:06x};
            @define-color base #{:06x};
            @define-color ink #{:06x};
            @define-color accent #{:06x};
            @define-color contrast #{:06x};
            @define-color hover #{:06x};
            @define-color edge #{:06x};
            window, dialog, menu, popover {{ background: @chrome; color: @ink; }}
            window {{ border: {}px solid #{:06x}; }}
            button {{ {buttons} color: @ink; box-shadow: none; text-shadow: none; min-width: 18px; padding: 1px 10px; }}
            button:hover, menuitem:hover {{ background: @hover; color: @ink; }}
            button:disabled {{ color: #{:06x}; }}
            label#reader-heading {{ font-size: 32px; font-weight: bold; }}
            button#reader-theme, menuitem:selected, selection {{ color: @contrast; background: @accent; }}
            button#reader-theme:hover {{ box-shadow: inset 0 0 0 1px @contrast; }}
            entry, textview, textview text {{ background: @base; color: @ink; border-color: @edge; }}
            combobox button {{ background: #{:06x}; color: @ink; }}
            scale trough {{ background: @edge; border: none; }}
            scale slider, scale highlight {{ background: @accent; border-color: @accent; }}
        ",p.window,p.base,p.text,p.accent,p.accent_text,p.hover,p.border,p.frame_width,p.frame,p.muted,p.sidebar);
        // SAFETY: 缓冲区长度以字节计，GTK 在此调用内完成解析，不持有 css。
        unsafe {
            gtk_css_provider_load_from_data(
                self.provider,
                css.as_ptr().cast(),
                css.len() as isize,
                std::ptr::null_mut(),
            );
        }
    }
}

impl Drop for Style {
    fn drop(&mut self) {
        // SAFETY: 先撤销屏幕对样式的引用，再释放构造函数获得的引用。
        unsafe {
            gtk_style_context_remove_provider_for_screen(self.screen, self.provider);
            g_object_unref(self.provider);
        }
    }
}

unsafe extern "C" {
    fn gtk_widget_grab_focus(widget: Handle);
    fn gtk_font_chooser_set_font(widget: Handle, name: *const c_char);
    fn gtk_widget_is_visible(widget: Handle) -> i32;
    fn gtk_widget_is_sensitive(widget: Handle) -> i32;
    fn gdk_event_get_keyval(event: Handle, key: *mut u32) -> i32;
    fn gdk_event_get_state(event: Handle, state: *mut u32) -> i32;
    fn gtk_editable_select_region(editable: Handle, start: i32, end: i32);
    fn gtk_button_clicked(button: Handle);
    fn g_signal_connect_object(
        object: Handle,
        signal: *const c_char,
        callback: unsafe extern "C" fn(Handle, Handle, Handle) -> i32,
        target: Handle,
        flags: i32,
    ) -> std::ffi::c_ulong;
    fn gtk_widget_set_tooltip_text(widget: Handle, text: *const c_char);
    fn gtk_label_set_ellipsize(label: Handle, mode: i32);
    fn gtk_cell_layout_get_cells(layout: Handle) -> Handle;
    fn g_object_set(object: Handle, name: *const c_char, ...);
}

#[link(name = "glib-2.0")]
unsafe extern "C" {
    fn g_list_nth_data(list: Handle, index: u32) -> Handle;
    fn g_list_free(list: Handle);
}

pub fn welcome(window: &libui::controls::Window, title: &Label, open: &Button, rule: &Button) {
    // SAFETY: GTK copies the names of these live widgets on the UI thread.
    unsafe {
        let window = libui_ffi::uiControlHandle(window.ptr().cast()) as Handle;
        bind_key::<0x6f, true>(window, open);
        bind_key::<0x72, true>(window, rule);
        gtk_widget_set_name(
            libui_ffi::uiControlHandle(title.ptr().cast()) as Handle,
            c"reader-heading".as_ptr(),
        );
        gtk_widget_set_name(
            libui_ffi::uiControlHandle(open.ptr().cast()) as Handle,
            c"reader-theme".as_ptr(),
        );
    }
}

pub fn ellipsize(label: &Label, list: &Combobox) {
    // SAFETY: libui 的 Unix 后端使用 GtkLabel 和 GtkComboBoxText。后者实现
    // GtkCellLayout，返回的链表归调用方所有，文本渲染器仍由组合框持有。
    unsafe {
        const PANGO_ELLIPSIZE_END: i32 = 3;
        gtk_label_set_ellipsize(
            libui_ffi::uiControlHandle(label.ptr().cast()) as Handle,
            PANGO_ELLIPSIZE_END,
        );
        let cells =
            gtk_cell_layout_get_cells(libui_ffi::uiControlHandle(list.ptr().cast()) as Handle);
        let text = g_list_nth_data(cells, 0);
        if !text.is_null() {
            g_object_set(
                text,
                c"ellipsize".as_ptr(),
                PANGO_ELLIPSIZE_END,
                std::ptr::null::<c_char>(),
            );
        }
        g_list_free(cells);
    }
}

pub fn tooltip(list: &Combobox, title: Option<&String>) {
    let title = title.and_then(|s| CString::new(s.replace('\0', " ")).ok());
    // SAFETY: GTK 复制传入的字符串，空指针清除旧提示。
    unsafe {
        gtk_widget_set_tooltip_text(
            libui_ffi::uiControlHandle(list.ptr().cast()) as Handle,
            title.as_ref().map_or(std::ptr::null(), |s| s.as_ptr()),
        );
    }
}

pub fn selected_font(button: &FontButton, family: &str, size: f32) {
    let family = if family.is_empty() { "Sans" } else { family };
    if let Ok(name) = CString::new(format!("{family} {}", size * 0.75)) {
        // SAFETY: GtkFontButton implements GtkFontChooser and copies the name.
        unsafe {
            gtk_font_chooser_set_font(
                libui_ffi::uiControlHandle(button.ptr().cast()) as Handle,
                name.as_ptr(),
            );
        }
    }
}

pub fn focus_rule(input: &Entry) {
    // SAFETY: the rule field is a visible GtkEntry owned by this window.
    unsafe {
        let entry = libui_ffi::uiControlHandle(input.ptr().cast()) as Handle;
        gtk_widget_grab_focus(entry);
        gtk_editable_select_region(entry, 0, -1);
    }
}

pub fn focus(input: &SearchEntry) {
    // SAFETY: 在 libui 主线程操作已显示的搜索框。
    unsafe {
        let entry = libui_ffi::uiControlHandle(input.ptr().cast()) as Handle;
        gtk_widget_grab_focus(entry);
        gtk_editable_select_region(entry, 0, -1);
    }
}

pub fn read_focus(area: &Area) {
    // SAFETY: 仅在主线程操作已创建的阅读画布。
    unsafe { gtk_widget_grab_focus(libui_ffi::uiControlHandle(area.ptr().cast()) as Handle) }
}

// GTK connects each shortcut to the corresponding control and disconnects
// automatically when either widget is destroyed. The key signal arrives
// before GtkSearchEntry's default Escape handler would clear the text.
unsafe extern "C" fn shortcut<const KEY: u32, const TOOLBAR: bool>(
    widget: Handle,
    event: Handle,
    button: Handle,
) -> i32 {
    let mut key = 0;
    let mut modifiers = 0;
    // SAFETY: GTK supplies the focused widget, its key event and the live
    // connected button, all valid for the duration of key-press-event.
    unsafe {
        if gdk_event_get_keyval(event, &mut key) != 0
            && (key == KEY || (KEY == 0xff0d && key == 0xff8d))
            && gdk_event_get_state(event, &mut modifiers) != 0
            && modifiers & (1 | 4 | 8)
                == if matches!(KEY, 0x70 | 0x6f | 0x72) {
                    4
                } else {
                    0
                }
            && gtk_widget_is_visible(widget) != 0
            && (TOOLBAR || gtk_widget_is_visible(button) != 0)
            && gtk_widget_is_sensitive(button) != 0
        {
            gtk_button_clicked(button);
            return 1;
        }
    }
    0
}

fn bind_key<const KEY: u32, const TOOLBAR: bool>(widget: Handle, button: &Button) {
    // SAFETY: shortcut uses GTK's key-press-event signature. Both objects
    // are live native widgets belonging to this window.
    unsafe {
        g_signal_connect_object(
            widget,
            c"key-press-event".as_ptr(),
            shortcut::<KEY, TOOLBAR>,
            libui_ffi::uiControlHandle(button.ptr().cast()) as Handle,
            0,
        );
    }
}

pub fn rule_actions(input: &Entry, apply: &Button, cancel: &Button) {
    // SAFETY: libui's Unix backend exposes a GtkEntry here.
    let entry = unsafe { libui_ffi::uiControlHandle(input.ptr().cast()) as Handle };
    bind_key::<0xff0d, false>(entry, apply);
    bind_key::<0xff1b, true>(entry, cancel);
}

pub fn search_actions(
    input: &SearchEntry,
    search: &Button,
    toggle: &Button,
    fullscreen: &Button,
    auto: &Button,
) {
    // SAFETY: libui's Unix backend exposes a GtkSearchEntry here.
    let entry = unsafe { libui_ffi::uiControlHandle(input.ptr().cast()) as Handle };
    bind_key::<0xff0d, false>(entry, search);
    bind_key::<0xff1b, true>(entry, toggle);
    bind_key::<0x70, true>(entry, fullscreen);
    bind_key::<0xffc8, true>(entry, fullscreen);
    bind_key::<0xffc2, true>(entry, auto);
}

pub fn focus_list(list: &Combobox) {
    // SAFETY: called on the UI thread after showing the list.
    unsafe {
        gtk_widget_grab_focus(libui_ffi::uiControlHandle(list.ptr().cast()) as Handle);
    }
}

pub fn list_shortcuts(list: &Combobox, delete: &Button, fullscreen: &Button, find: &Button) {
    // SAFETY: libui's Unix backend exposes a GtkComboBoxText here.
    let widget = unsafe { libui_ffi::uiControlHandle(list.ptr().cast()) as Handle };
    bind_key::<0xffff, false>(widget, delete);
    bind_key::<0x70, true>(widget, fullscreen);
    bind_key::<0xffc8, true>(widget, fullscreen);
    bind_key::<0x2f, true>(widget, find);
}
