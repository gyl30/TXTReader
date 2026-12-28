//! Linux 下 libui 的原生控件是 GTK 3 控件。使用它已链接的样式接口，
//! 其它平台仍保留系统控件，并由跨平台的阅读画布显示主题颜色。
use libui::controls::{Area, Button, Entry, FontButton, Label, SearchEntry, Table, Window};
use std::ffi::{CString, c_char, c_void};
use txtreader_core::{
    Screen,
    theme::Theme,
    toolbar::{MIN_HEIGHT, MIN_WIDTH, Tool},
};

type Handle = *mut c_void;

#[link(name = "gtk-3")]
unsafe extern "C" {
    fn gtk_header_bar_new() -> Handle;
    fn gtk_header_bar_set_show_close_button(bar: Handle, show: i32);
    fn gtk_header_bar_set_has_subtitle(bar: Handle, has: i32);
    fn gtk_header_bar_set_decoration_layout(bar: Handle, layout: *const c_char);
    fn gtk_window_set_titlebar(window: Handle, bar: Handle);
    fn gtk_window_get_titlebar(window: Handle) -> Handle;
    fn gtk_widget_show(widget: Handle);
    fn gtk_widget_unrealize(widget: Handle);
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
    pub fn new(window: &Window) -> Self {
        unsafe {
            // libui eagerly realizes the hidden window to query its content size.
            gtk_widget_unrealize(libui_ffi::uiControlHandle(window.ptr().cast()) as Handle);
            let bar = gtk_header_bar_new();
            gtk_header_bar_set_show_close_button(bar, 1);
            gtk_header_bar_set_has_subtitle(bar, 0);
            gtk_window_set_titlebar(
                libui_ffi::uiControlHandle(window.ptr().cast()) as Handle,
                bar,
            );
            gtk_widget_show(bar);
        }
        // SAFETY: libui 已在主线程初始化。样式对象由此处持有，到 UI 结束之前释放。
        unsafe {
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

    pub fn apply(&self, s: &Screen, window: &Window) {
        let theme = s.theme;
        let p = theme.reader_palette(s.paper, s.ink);
        let layout = if theme == Theme::MacOs {
            c"close,minimize,maximize:"
        } else {
            c":minimize,maximize,close"
        };
        unsafe {
            let bar =
                gtk_window_get_titlebar(libui_ffi::uiControlHandle(window.ptr().cast()) as Handle);
            gtk_header_bar_set_decoration_layout(bar, layout.as_ptr());
        }
        let header = match theme {
            Theme::Xp => "headerbar { background: linear-gradient(#3c8cf6, #1462dd 18%, #0a5ad8 55%, #0640ae); }
            headerbar button.titlebutton { color: white; background: linear-gradient(135deg,#7daaf8,#1c4fc9); border: 1px solid white; border-radius: 3px; min-width: 26px; min-height: 24px; }
            headerbar button.close { background: linear-gradient(135deg,#ee9c80,#b53a13); }",
            Theme::MacOs => "headerbar { background: linear-gradient(#ededed, #dedede 5%, #cdcdcd); }
            headerbar button.titlebutton { border-radius: 50%; border: 1px solid alpha(black,0.25); min-width: 16px; min-height: 16px; color: transparent; }
            headerbar button.titlebutton:hover { color: #2c2525; }
            headerbar button.close { background: linear-gradient(#ff9895,#ff524b); }
            headerbar button.minimize { background: linear-gradient(#ffdf8a,#ffbb22); }
            headerbar button.maximize { background: linear-gradient(#a6e988,#43bd31); }",
            _ => "",
        };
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
            button {{ {buttons} color: @ink; box-shadow: none; text-shadow: none; min-width: 18px; padding: 1px 2px; font-size: 13px; }}
            button:hover, menuitem:hover {{ background: @hover; color: @ink; }}
            button:disabled {{ color: #{:06x}; }}
            #reader-tools {{ padding: 5px 6px; border-bottom: 1px solid @edge; }}
            #reader-tools button {{ background: transparent; border: none; padding: 0 4px; min-height: 30px; }}
            #reader-tools button:hover {{ background: @hover; }}
            #reader-tools button#active {{ background: rgba(76,145,210,0.16); }}
            #reader-tools entry {{ min-width: 0; min-height: 20px; padding: 0 3px; font-size: 13px; }}
            menuitem:selected, selection {{ color: @contrast; background: @accent; }}
            entry, textview, textview text {{ background: @base; color: @ink; border-color: @edge; }}
            headerbar {{ min-height: {}px; padding: 0 6px; background: #{:06x}; color: #{:06x}; border: none; box-shadow: none; }}
            headerbar button.titlebutton {{ padding: 0; margin: 0 1px; background: transparent; color: inherit; border: none; }}
            headerbar button.titlebutton:hover {{ background: @hover; }}
            {header}
            treeview.view {{ background: #{:06x}; color: @ink; -GtkTreeView-vertical-separator: 12; }}
            treeview.view:selected {{ background: @accent; color: @contrast; }}
            #reader-status {{ padding: 3px 8px; border-top: 1px solid @edge; }}
            #reader-tools > label {{ color: @edge; padding-top: 6px; }}
        ",p.window,p.base,p.text,p.accent,p.accent_text,p.hover,p.border,p.frame_width,p.frame,p.muted,theme.caption(0.).height,p.title,p.title_text,p.sidebar);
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
    fn gtk_widget_has_focus(widget: Handle) -> i32;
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

pub fn window_keys(
    window: &libui::controls::Window,
    open: &Button,
    rule: &Button,
    fullscreen: &Button,
    theme: &Button,
) {
    // SAFETY: GTK 键盘信号仅连接到当前窗口持有的按钮。
    unsafe {
        let window = libui_ffi::uiControlHandle(window.ptr().cast()) as Handle;
        bind_key::<0x6f, true>(window, open);
        bind_key::<0x72, true>(window, rule);
        bind_key::<0x70, true>(window, fullscreen);
        bind_key::<0x74, true>(window, theme);
    }
}

pub fn setup_view(footer: &libui::controls::HorizontalBox, label: &Label, list: &Table) {
    // SAFETY: libui 的 Unix 后端使用 GtkLabel 和 GtkTreeView。后者的列实现
    // GtkCellLayout，返回的链表归调用方所有，文本渲染器仍由表格持有。
    unsafe {
        gtk_widget_set_name(
            libui_ffi::uiControlHandle(footer.ptr().cast()) as Handle,
            c"reader-status".as_ptr(),
        );
        const PANGO_ELLIPSIZE_END: i32 = 3;
        gtk_label_set_ellipsize(
            libui_ffi::uiControlHandle(label.ptr().cast()) as Handle,
            PANGO_ELLIPSIZE_END,
        );
        let cells = gtk_cell_layout_get_cells(gtk_tree_view_get_column(tree(list), 0));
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

pub fn search_focused(input: &SearchEntry) -> bool {
    // SAFETY: libui owns this GtkSearchEntry for the lifetime of the window.
    unsafe { gtk_widget_has_focus(libui_ffi::uiControlHandle(input.ptr().cast()) as Handle) != 0 }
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
                == if matches!(KEY, 0x70 | 0x6f | 0x72 | 0x74) {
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
    bind_key::<0xff0d, true>(entry, search);
    bind_key::<0xff1b, true>(entry, toggle);
    bind_key::<0x70, true>(entry, fullscreen);
    bind_key::<0xffc8, true>(entry, fullscreen);
    bind_key::<0xffc2, true>(entry, auto);
}

pub fn focus_list(list: &Table) {
    // SAFETY: called on the UI thread after showing the list.
    unsafe {
        gtk_widget_grab_focus(tree(list));
    }
}

pub fn list_shortcuts(list: &Table, delete: &Button, fullscreen: &Button, find: &Button) {
    let widget = tree(list);
    bind_key::<0xffff, false>(widget, delete);
    bind_key::<0x70, true>(widget, fullscreen);
    bind_key::<0xffc8, true>(widget, fullscreen);
    bind_key::<0x2f, true>(widget, find);
}

#[link(name = "gdk_pixbuf-2.0")]
unsafe extern "C" {
    fn gdk_pixbuf_new_from_bytes(
        bytes: Handle,
        colorspace: i32,
        alpha: i32,
        bits: i32,
        width: i32,
        height: i32,
        stride: i32,
    ) -> Handle;
    fn g_bytes_new(data: *const u8, len: usize) -> Handle;
    fn g_bytes_unref(bytes: Handle);
    fn gtk_image_new_from_pixbuf(pixbuf: Handle) -> Handle;
    fn gtk_button_set_image(button: Handle, image: Handle);
    fn gtk_button_set_always_show_image(button: Handle, show: i32);
    fn gtk_widget_set_size_request(widget: Handle, width: i32, height: i32);
    fn gtk_widget_set_valign(widget: Handle, align: i32);
    fn gtk_entry_set_placeholder_text(entry: Handle, text: *const c_char);
    fn gtk_entry_set_width_chars(entry: Handle, width: i32);
    fn gtk_entry_set_max_width_chars(entry: Handle, width: i32);
    fn gtk_bin_get_child(widget: Handle) -> Handle;
    fn gtk_tree_view_get_column(tree: Handle, column: i32) -> Handle;
    fn gtk_tree_path_new_from_indices(first: i32, ...) -> Handle;
    fn gtk_tree_view_get_selection(tree: Handle) -> Handle;
    fn gtk_tree_selection_path_is_selected(selection: Handle, path: Handle) -> i32;
    fn gtk_tree_path_free(path: Handle);
}

pub fn setup_toolbar(
    window: &libui::controls::Window,
    row: &libui::controls::HorizontalBox,
    field: &SearchEntry,
) {
    // SAFETY: libui 的 Unix 后端将这三个控件分别实现为 GtkWindow、GtkBox 和 GtkSearchEntry。
    unsafe {
        let window = libui_ffi::uiControlHandle(window.ptr().cast()) as Handle;
        let row = libui_ffi::uiControlHandle(row.ptr().cast()) as Handle;
        let field = libui_ffi::uiControlHandle(field.ptr().cast()) as Handle;
        gtk_widget_set_size_request(window, MIN_WIDTH as i32, MIN_HEIGHT as i32);
        gtk_widget_set_name(row, c"reader-tools".as_ptr());
        gtk_entry_set_width_chars(field, 1);
        gtk_entry_set_max_width_chars(field, 1);
        gtk_entry_set_placeholder_text(field, c"搜索...".as_ptr());
        gtk_widget_set_tooltip_text(field, c"搜索全文（/）".as_ptr());
        gtk_widget_set_valign(field, 3); // GTK_ALIGN_CENTER
    }
}

pub fn search_width(field: &SearchEntry, width: i32) {
    // SAFETY: field 在窗口更新期间由 libui 持有。
    unsafe {
        gtk_widget_set_size_request(
            libui_ffi::uiControlHandle(field.ptr().cast()) as Handle,
            width,
            -1,
        );
    }
}

pub fn open_font(font: &FontButton) {
    // SAFETY: GtkFontButton 继承 GtkButton，隐藏的原生字体控件仍在当前窗口中。
    unsafe {
        gtk_button_clicked(libui_ffi::uiControlHandle(font.ptr().cast()) as Handle);
    }
}

pub fn tool_button(button: &mut Button, tool: Tool, s: &Screen, compact: bool) {
    let tip = CString::new(tool.hint(s.scrolling, s.dynamic)).unwrap();
    let name = if tool.active(s.scrolling, s.dynamic) {
        c"active"
    } else {
        c"command"
    };
    // SAFETY: GTK 复制字符串和图像数据。GtkImage 接管 pixbuf 引用，按钮接管浮动的 GtkImage。
    unsafe {
        let widget = libui_ffi::uiControlHandle(button.ptr().cast()) as Handle;
        gtk_widget_set_name(widget, name.as_ptr());
        gtk_widget_set_tooltip_text(widget, tip.as_ptr());
        if compact {
            let p = s.theme.reader_palette(s.paper, s.ink);
            let rgba = tool.rgba(
                s.scrolling,
                if s.tool_enabled(tool) {
                    p.text
                } else {
                    p.muted
                },
                18,
            );
            let bytes = g_bytes_new(rgba.as_ptr(), rgba.len());
            let pixbuf = gdk_pixbuf_new_from_bytes(bytes, 0, 1, 8, 18, 18, 72);
            g_bytes_unref(bytes);
            let image = gtk_image_new_from_pixbuf(pixbuf);
            g_object_unref(pixbuf);
            button.set_text("");
            gtk_button_set_always_show_image(widget, 1);
            gtk_button_set_image(widget, image);
        } else {
            gtk_button_set_image(widget, std::ptr::null_mut());
            button.set_text(tool.label(s.scrolling));
            // 使用自然文字宽度，同时允许窗口缩小到图标模式。
            gtk_label_set_ellipsize(gtk_bin_get_child(widget), 3);
        }
    }
}

pub(super) fn tree(list: &Table) -> Handle {
    // SAFETY: libui 的 uiTable 由一个 GtkScrolledWindow 和直接子控件 GtkTreeView 构成。
    unsafe { gtk_bin_get_child(libui_ffi::uiControlHandle(list.ptr().cast()) as Handle) }
}

pub fn sidebar_width(sidebar: &libui::controls::VerticalBox, width: i32) {
    // SAFETY: sidebar 属于当前窗口，在 UI 线程内更新宽度。
    unsafe {
        gtk_widget_set_size_request(
            libui_ffi::uiControlHandle(sidebar.ptr().cast()) as Handle,
            width,
            -1,
        )
    }
}

pub fn is_selected(list: &Table, index: usize) -> bool {
    // SAFETY: 选择对象归 GtkTreeView 持有，临时路径查询后释放。
    unsafe {
        let selection = gtk_tree_view_get_selection(tree(list));
        let path = gtk_tree_path_new_from_indices(index as i32, -1i32);
        let selected = gtk_tree_selection_path_is_selected(selection, path) != 0;
        gtk_tree_path_free(path);
        selected
    }
}
