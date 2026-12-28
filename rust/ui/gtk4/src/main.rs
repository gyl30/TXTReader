#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

mod reading_menu;
mod theme;

use gtk4::{
    self as gtk, Box as Row, Button, Entry, Label,
    Orientation::{Horizontal, Vertical},
    Window, gdk, gio,
    glib::{self, Propagation},
    prelude::*,
};
use std::{
    sync::mpsc::{self, Sender},
    time::{Duration, Instant},
};
use txtreader_core::{Action, Desktop, Screen, Tab, commands};

enum Message {
    #[cfg(all(feature = "tray", target_os = "linux"))]
    Tray(txtreader_core::tray::Event),
    Act(Action),
    Open,
    Rule,
    ChooseFont,
    Key(String, bool, bool),
    SearchFocus,
    SearchCleared,
    HideSearch,
    CloseSearch,
    Context(i32, i32),
    DeleteSelected(usize),
}

fn button(row: &Row, label: &str, cb: impl Fn() + 'static) -> Button {
    let b = Button::with_label(label);
    b.connect_clicked(move |_| cb());
    row.append(&b);
    b
}

fn action(row: &Row, tx: &Sender<Message>, label: &str, action: Action) -> Button {
    let tx = tx.clone();
    button(row, label, move || {
        let _ = tx.send(Message::Act(action.clone()));
    })
}

fn command(row: &Row, tx: &Sender<Message>, cmd: commands::Command) -> Button {
    let b = action(row, tx, cmd.label, cmd.action);
    if !cmd.shortcut.is_empty() {
        b.set_tooltip_text(Some(cmd.shortcut));
    }
    b
}

fn row() -> Row {
    Row::new(Horizontal, 5)
}

fn font_family(screen: &Screen) -> Option<&str> {
    let family = screen.font_family.as_str();
    (!family.is_empty() && !family.contains('\0')).then_some(family)
}

struct Ui {
    window: Window,
    header: gtk::HeaderBar,
    icon: gtk::Image,
    theme: Button,
    background: Button,
    chrome: gtk::CssProvider,
    bar: Row,
    format: gtk::ToggleButton,
    style: Row,
    navigation: [Button; 3],
    matches: [Button; 2],
    mark: Button,
    auto: Button,
    speed: Row,
    find_bar: Row,
    previous: Button,
    next: Button,
    footer: Row,
    clear: Button,
    delete: Button,
    active: gtk::TextTag,
    search: Entry,
    body: gtk::TextView,
    sidebar: Row,
    list: gtk::ListBox,
    bottom: Row,
    page: gtk::ScrolledWindow,
    welcome: Row,
    paragraph: gtk::TextTag,
    status: Label,
    progress: gtk::Scale,
    search_status: Label,
    progress_status: Label,
    heading: gtk::TextTag,
    css: gtk::CssProvider,
    marker: gtk::TextTag,
    tracking: gtk::TextTag,
}

impl Ui {
    fn new(tx: &Sender<Message>, sidebar_width: f32) -> Self {
        let window = Window::builder()
            .default_width(1120)
            .default_height(740)
            .title("TXTReader · GTK4")
            .build();
        window.add_css_class("reader");
        let header = gtk::HeaderBar::new();
        let icon = gtk::Image::new();
        icon.set_pixel_size(20);
        header.pack_start(&icon);
        let theme = Button::with_label("主题");
        theme.add_css_class("theme");
        let cycle = tx.clone();
        theme.connect_clicked(move |_| {
            let _ = cycle.send(Message::Act(Action::Theme));
        });
        header.pack_end(&theme);
        window.set_titlebar(Some(&header));
        let root = Row::new(Vertical, 0);
        window.set_child(Some(&root));
        let bar = row();
        bar.add_css_class("tools");
        let open = tx.clone();
        button(&bar, "打开", move || {
            let _ = open.send(Message::Open);
        });
        action(&bar, tx, "最近", Action::Tab(Tab::Recent));
        let [toggle_sidebar, prev_chapter, next_chapter, mark] =
            commands::READING.map(|cmd| command(&bar, tx, cmd));
        let spacer = row();
        spacer.set_hexpand(true);
        bar.append(&spacer);
        let start = tx.clone();
        button(&bar, "搜索", move || {
            let _ = start.send(Message::SearchFocus);
        })
        .set_tooltip_text(Some("搜索全文（/）"));
        let format = gtk::ToggleButton::with_label("排版");
        bar.append(&format);
        let auto = action(&bar, tx, "滚动", Action::Auto);
        action(&bar, tx, "全屏", Action::Fullscreen);
        root.append(&bar);
        let find_bar = row();
        find_bar.add_css_class("tools");
        find_bar.set_visible(false);
        let search = Entry::builder()
            .placeholder_text("搜索全文   /")
            .hexpand(true)
            .build();
        let clear = tx.clone();
        search.connect_changed(move |input| {
            if input.text().is_empty()
                && input.state_flags().contains(gtk::StateFlags::FOCUS_WITHIN)
            {
                let _ = clear.send(Message::SearchCleared);
            }
        });
        let find = tx.clone();
        search.connect_activate(move |input| {
            let _ = find.send(Message::Act(Action::Search(input.text().to_string())));
        });
        find_bar.append(&search);
        let query = search.clone();
        button(&find_bar, "查找", move || query.emit_activate());
        let matches = commands::MATCHES.map(|cmd| command(&find_bar, tx, cmd));
        let end = tx.clone();
        button(&find_bar, "关闭查找", move || {
            let _ = end.send(Message::CloseSearch);
        });
        root.append(&find_bar);

        let style = Row::new(Vertical, 5);
        style.set_visible(false);
        let panel = style.clone();
        format.connect_toggled(move |b| panel.set_visible(b.is_active()));
        let layout = row();
        for cmd in commands::APPEARANCE {
            if matches!(
                cmd.action,
                Action::Font(_) | Action::Spacing(_) | Action::LetterSpacing(_) | Action::Width(_)
            ) {
                command(&layout, tx, cmd);
            }
        }
        style.append(&layout);
        let appearance = row();
        let font = tx.clone();
        button(&appearance, "字体", move || {
            let _ = font.send(Message::ChooseFont);
        });
        let background = action(&appearance, tx, "阅读背景", Action::Background);
        action(&appearance, tx, "动态背景", Action::Dynamic);
        let rule = tx.clone();
        button(&appearance, "章节规则", move || {
            let _ = rule.send(Message::Rule);
        });
        style.append(&appearance);
        root.append(&style);
        let middle = gtk::Paned::new(Horizontal);
        middle.set_vexpand(true);
        middle.set_position(sidebar_width.round() as i32);
        let resized = tx.clone();
        middle.connect_position_notify(move |paned| {
            if paned.is_mapped() && paned.start_child().is_some_and(|side| side.is_visible()) {
                let _ = resized.send(Message::Act(Action::SidebarWidth(paned.position() as f32)));
            }
        });
        middle.set_resize_start_child(false);
        root.append(&middle);
        let sidebar = Row::new(Vertical, 6);
        sidebar.add_css_class("navigation");
        let tabs = row();
        for cmd in commands::TABS {
            command(&tabs, tx, cmd).set_hexpand(true);
        }

        sidebar.append(&tabs);
        let list = gtk::ListBox::new();
        let select = tx.clone();
        list.connect_row_activated(move |_, r| {
            let _ = select.send(Message::Act(Action::Item(r.index() as usize)));
        });
        let scroller = gtk::ScrolledWindow::builder()
            .vexpand(true)
            .child(&list)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .build();
        sidebar.append(&scroller);
        let footer = row();
        let previous = action(&footer, tx, "上组", Action::ListPage(-1));
        let next = action(&footer, tx, "下组", Action::ListPage(1));
        let delete = action(&footer, tx, "删除书签", Action::DeleteMark);
        let clear = action(&footer, tx, "清空最近", Action::ClearRecent);
        sidebar.append(&footer);
        middle.set_start_child(Some(&sidebar));
        let body = gtk::TextView::builder()
            .editable(false)
            .cursor_visible(false)
            .wrap_mode(gtk::WrapMode::WordChar)
            .top_margin(12)
            .bottom_margin(12)
            .build();
        body.add_css_class("paper");
        let marker = gtk::TextTag::new(None);
        let heading = gtk::TextTag::new(None);
        body.buffer().tag_table().add(&heading);
        let active = gtk::TextTag::new(None);
        body.buffer().tag_table().add(&active);
        let tracking = gtk::TextTag::new(None);
        let paragraph = gtk::TextTag::new(None);
        body.buffer().tag_table().add(&paragraph);
        body.buffer().tag_table().add(&tracking);
        body.buffer().tag_table().add(&marker);
        reading_menu::install(&body, tx.clone());
        let page = gtk::ScrolledWindow::builder()
            .child(&body)
            .hexpand(true)
            .vexpand(true)
            .build();
        let column = Row::new(Vertical, 0);
        let welcome = Row::new(Vertical, 12);
        welcome.set_halign(gtk::Align::Center);
        welcome.set_valign(gtk::Align::Center);
        welcome.set_vexpand(true);
        welcome.set_width_request(440);
        let title = Label::new(Some("开始阅读"));
        title.add_css_class("welcome-title");
        title.set_xalign(0.);
        welcome.append(&title);
        let hint = Label::new(Some("选择一本 txt 小说，或者把文件拖进窗口。"));
        hint.set_xalign(0.);
        welcome.append(&hint);
        let open = tx.clone();
        let choose = button(&welcome, "打开文件", move || {
            let _ = open.send(Message::Open);
        });
        choose.set_halign(gtk::Align::Start);
        choose.add_css_class("theme");
        choose.set_tooltip_text(Some("Ctrl+O"));
        column.append(&welcome);
        column.append(&page);
        middle.set_end_child(Some(&column));
        let scroll = gtk::EventControllerScroll::new(
            gtk::EventControllerScrollFlags::VERTICAL | gtk::EventControllerScrollFlags::DISCRETE,
        );
        scroll.set_propagation_phase(gtk::PropagationPhase::Capture);
        let wheel = tx.clone();
        scroll.connect_scroll(move |_, _, dy| {
            let _ = wheel.send(Message::Act(Action::Lines(dy.signum() as i32 * 3)));
            Propagation::Stop
        });
        page.add_controller(scroll);
        let key = gtk::EventControllerKey::new();
        key.set_propagation_phase(gtk::PropagationPhase::Capture);
        let marks = list.clone();
        let keys = tx.clone();
        let input = search.clone();
        let find_panel = find_bar.clone();
        let held = std::rc::Rc::new(std::cell::Cell::new(None));
        let released = held.clone();
        key.connect_key_released(move |_, _, code, _| {
            if released.get() == Some(code) {
                released.set(None);
            }
        });
        let activation = held.clone();
        window.connect_is_active_notify(move |_| activation.set(None));
        key.connect_key_pressed(move |_, k, code, mods| {
            let ctrl = mods.contains(gdk::ModifierType::CONTROL_MASK);
            let shift = mods.contains(gdk::ModifierType::SHIFT_MASK);
            let c = k.to_lower().to_unicode();
            let focused = input.state_flags().contains(gtk::StateFlags::FOCUS_WITHIN);
            let msg = match (ctrl, c, focused) {
                (true, Some('o'), _) => Message::Open,
                (true, Some('r'), _) => Message::Rule,
                (_, _, _) if k == gdk::Key::Escape && find_panel.is_visible() => {
                    Message::HideSearch
                }
                (false, _, false)
                    if k == gdk::Key::Delete
                        && marks.state_flags().contains(gtk::StateFlags::FOCUS_WITHIN) =>
                {
                    let Some(row) = marks.selected_row() else {
                        return Propagation::Proceed;
                    };
                    Message::DeleteSelected(row.index() as usize)
                }
                (false, Some('/'), false) => Message::SearchFocus,
                _ => {
                    let name = match k {
                        gdk::Key::Page_Down => "pagedown".into(),
                        gdk::Key::Page_Up => "pageup".into(),
                        gdk::Key::Up
                        | gdk::Key::Down
                        | gdk::Key::F5
                        | gdk::Key::F11
                        | gdk::Key::Home
                        | gdk::Key::End
                        | gdk::Key::Delete
                        | gdk::Key::Escape => k.name().unwrap_or_default().to_lowercase(),
                        _ => match c {
                            Some(c)
                                if (ctrl && "pdufb".contains(c))
                                    || (!ctrl && "jkg[]mn' ".contains(c)) =>
                            {
                                c.to_string()
                            }
                            _ => return Propagation::Proceed,
                        },
                    };
                    if focused && !commands::window_shortcut(&name, ctrl) {
                        return Propagation::Proceed;
                    }
                    if commands::toggle_shortcut(&name, ctrl)
                        && held.replace(Some(code)) == Some(code)
                    {
                        return Propagation::Stop;
                    }
                    Message::Key(name, ctrl, shift)
                }
            };
            let _ = keys.send(msg);
            Propagation::Stop
        });
        window.add_controller(key);
        let status = Label::new(None);
        status.set_ellipsize(gtk::pango::EllipsizeMode::End);
        status.set_hexpand(true);
        status.set_xalign(0.);
        let search_status = Label::new(None);
        let progress_status = Label::new(None);
        search_status.add_css_class("status");
        progress_status.add_css_class("status");
        status.add_css_class("status");
        let progress = gtk::Scale::with_range(Horizontal, 0., 1., 0.001);
        progress.set_width_request(144);
        let jump = tx.clone();
        progress.connect_change_value(move |_, _, v| {
            let _ = jump.send(Message::Act(Action::Jump(v.clamp(0., 1.) as f32)));
            Propagation::Proceed
        });
        let bottom = row();
        bottom.add_css_class("bottom");
        bottom.append(&status);
        let speed = row();
        for cmd in commands::SPEED {
            command(&speed, tx, cmd);
        }
        bottom.append(&speed);
        action(&bottom, tx, "上页", Action::Page(-1));
        bottom.append(&progress);
        action(&bottom, tx, "下页", Action::Page(1));
        bottom.append(&search_status);
        bottom.append(&progress_status);
        root.append(&bottom);
        let chrome = gtk::CssProvider::new();
        gtk::style_context_add_provider_for_display(
            &WidgetExt::display(&window),
            &chrome,
            gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
        let css = gtk::CssProvider::new();
        gtk::style_context_add_provider_for_display(
            &WidgetExt::display(&window),
            &css,
            gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
        let drop = gtk::DropTarget::new(gio::File::static_type(), gdk::DragAction::COPY);
        let dropped = tx.clone();
        drop.connect_drop(move |_, value, _, _| {
            value
                .get::<gio::File>()
                .ok()
                .and_then(|f| f.path())
                .is_some_and(|path| dropped.send(Message::Act(Action::DropFile(path))).is_ok())
        });
        window.add_controller(drop);
        window.present();
        body.grab_focus();
        Self {
            window,
            header,
            icon,
            theme,
            background,
            chrome,
            bar,
            format,
            style,
            matches,
            navigation: [toggle_sidebar, prev_chapter, next_chapter],
            mark,
            auto,
            speed,
            find_bar,
            previous,
            next,
            footer,
            clear,
            delete,
            active,
            search,
            body,
            sidebar,
            list,
            page,
            welcome,
            bottom,
            paragraph,
            status,
            progress,
            search_status,
            progress_status,
            heading,
            css,
            marker,
            tracking,
        }
    }

    fn file_chooser(&self, tx: Sender<Message>) -> gtk::FileChooserNative {
        let chooser = gtk::FileChooserNative::new(
            Some("打开小说"),
            Some(&self.window),
            gtk::FileChooserAction::Open,
            Some("打开"),
            Some("取消"),
        );
        chooser.connect_response(move |d, r| {
            if r == gtk::ResponseType::Accept
                && let Some(path) = d.file().and_then(|file| file.path())
            {
                let _ = tx.send(Message::Act(Action::Open(path)));
            }
            d.hide();
        });
        chooser
    }

    fn choose_font(&self, family: Option<&str>, tx: Sender<Message>) {
        const RESET: gtk::ResponseType = gtk::ResponseType::Other(1);
        let dialog = gtk::FontChooserDialog::new(Some("选择正文字体"), Some(&self.window));
        dialog.set_modal(true);
        dialog.set_level(gtk::FontChooserLevel::FAMILY);
        dialog.set_preview_text("夜色渐深，风掠过山头。 Across the lake, moonlight.");
        dialog.add_button("自动选择", RESET);
        if let Some(family) = family {
            let mut description = gtk::pango::FontDescription::new();
            description.set_family(family);
            dialog.set_font_desc(&description);
        }
        dialog.connect_response(move |dialog, response| {
            let selected = match response {
                gtk::ResponseType::Ok => dialog.font_family().map(|f| f.name().to_string()),
                RESET => Some(String::new()),
                _ => None,
            };
            if let Some(name) = selected {
                let _ = tx.send(Message::Act(Action::FontFamily(name)));
            }
            dialog.close();
        });
        dialog.present();
    }

    fn edit_rule(&self, rule: &str, tx: Sender<Message>) {
        let dialog = gtk::Dialog::with_buttons(
            Some("章节规则"),
            Some(&self.window),
            gtk::DialogFlags::MODAL,
            &[
                ("取消", gtk::ResponseType::Cancel),
                ("应用", gtk::ResponseType::Accept),
            ],
        );
        dialog.set_default_size(460, 100);
        let input = Entry::builder()
            .text(rule)
            .placeholder_text("留空使用默认规则")
            .activates_default(true)
            .build();
        dialog.content_area().append(&input);
        dialog.set_default_response(gtk::ResponseType::Accept);
        dialog.connect_response(move |dlg, resp| {
            if resp == gtk::ResponseType::Accept {
                let _ = tx.send(Message::Act(Action::Rule(input.text().to_string())));
            }
            dlg.close();
        });
        dialog.present();
    }

    fn report_visible(&self, s: &Screen, model: &mut Desktop) {
        if !s.loaded || !self.body.is_mapped() {
            return;
        }
        let buffer = self.body.buffer();
        let start = buffer.start_iter();
        let mut next = start;
        let rect = self.body.visible_rect();
        if s.scroll_y == 0.
            && let Some(at) = s.active_hit
        {
            let it = buffer.iter_at_offset(s.body[..at].chars().count() as i32);
            model.report_match(
                s.body_revision,
                self.body.iter_location(&it).y() - rect.y(),
                rect.height(),
            );
        }
        while self.body.forward_display_line(&mut next) {
            let bounds = self.body.iter_location(&next);
            if bounds.y() + bounds.height() > rect.y() + rect.height() {
                s.report_visible(buffer.text(&start, &next, true).len());
                return;
            }
        }
        s.report_visible(s.body.len());
    }

    fn render(&self, s: &Screen, old: Option<&Screen>) {
        if old.is_none_or(|p| p.title != s.title) {
            self.window.set_title(Some(&format!("{} · GTK4", s.title)));
        }
        if old.is_none_or(|p| p.fullscreen != s.fullscreen) {
            if s.fullscreen {
                self.window.fullscreen();
            } else {
                self.window.unfullscreen();
            }
        }
        self.bar.set_visible(!s.fullscreen);
        self.header.set_visible(!s.fullscreen);
        self.bottom
            .set_visible(!s.fullscreen && (s.loaded || !s.status.is_empty()));
        self.welcome.set_visible(!s.loaded);
        self.page.set_visible(s.loaded);
        if old.is_some_and(|p| p.fullscreen != s.fullscreen) {
            self.find_bar.set_visible(false);
            self.body.grab_focus();
        }
        self.style
            .set_visible(!s.fullscreen && self.format.is_active());
        self.mark.set_label(s.mark_label());
        if old.is_none_or(|p| p.loaded != s.loaded) {
            for button in self.navigation.iter().chain([&self.mark, &self.auto]) {
                button.set_sensitive(s.loaded);
            }
        }
        self.speed.set_visible(s.scrolling);
        self.auto
            .set_label(if s.scrolling { "暂停" } else { "滚动" });
        self.clear.set_visible(s.enabled(&Action::ClearRecent));
        self.clear.set_label(&s.clear_label());
        self.delete.set_visible(s.tab == Tab::Marks);
        self.delete.set_sensitive(s.enabled(&Action::DeleteMark));
        self.previous.set_visible(s.paged());
        self.next.set_visible(s.paged());
        self.previous.set_sensitive(s.can_prev_group);
        self.next.set_sensitive(s.can_next_group);
        self.footer
            .set_visible(s.paged() || s.tab == Tab::Marks || s.enabled(&Action::ClearRecent));
        self.sidebar.set_visible(s.sidebar);
        if old.is_none_or(|p| p.status != s.status) {
            self.status.set_text(&s.chapter_label);
            self.progress_status.set_text(&s.progress_label);
            self.search_status.set_text(&s.search_label);
            self.status.set_tooltip_text(Some(&s.status));
        }
        self.progress.set_value(s.progress as f64);
        if old.is_some_and(|p| p.book_revision != s.book_revision) {
            self.find_bar.set_visible(false);
            self.body.grab_focus();
        }
        if old.is_none_or(|p| {
            p.query != s.query
                || p.book_revision != s.book_revision
                || p.has_matches != s.has_matches
        }) {
            for b in &self.matches {
                b.set_sensitive(s.has_matches);
            }
            if !self
                .search
                .state_flags()
                .contains(gtk::StateFlags::FOCUS_WITHIN)
            {
                self.search.set_text(&s.query);
            }
        }
        if old.is_none_or(|p| p.items_revision != s.items_revision) {
            while let Some(row) = self.list.first_child() {
                self.list.remove(&row);
            }
            let hint = Label::new(Some(s.empty_hint));
            hint.set_wrap(true);
            hint.set_margin_top(12);
            self.list.set_placeholder(Some(&hint));
            for item in s.items.iter() {
                let label = Label::new(Some(item));
                label.set_tooltip_text(Some(item));
                label.set_xalign(0.);
                label.set_margin_start(8);
                label.set_margin_top(5);
                label.set_margin_bottom(5);
                label.set_ellipsize(gtk::pango::EllipsizeMode::End);
                self.list.append(&label);
            }
        }
        self.list.select_row(
            s.selected
                .and_then(|i| self.list.row_at_index(i as i32))
                .as_ref(),
        );
        if s.tab == Tab::Marks
            && s.sidebar
            && old.is_some_and(|p| p.tab != Tab::Marks)
            && let Some(row) = self.list.selected_row()
        {
            row.grab_focus();
        }
        if old.is_none_or(|p| p.font_family != s.font_family) {
            self.tracking.set_family(font_family(s));
        }
        if old.is_none_or(|p| p.letter_spacing != s.letter_spacing) {
            self.tracking
                .set_letter_spacing((s.letter_spacing * gtk::pango::SCALE as f32).round() as i32);
        }
        if old.is_none_or(|p| {
            (p.match_tint, p.match_bg, p.match_fg, p.ink)
                != (s.match_tint, s.match_bg, s.match_fg, s.ink)
        }) {
            self.marker
                .set_background(Some(&format!("#{:06x}", s.match_tint)));
            self.marker.set_foreground(Some(&format!("#{:06x}", s.ink)));
            self.active
                .set_background(Some(&format!("#{:06x}", s.match_bg)));
            self.active
                .set_foreground(Some(&format!("#{:06x}", s.match_fg)));
        }
        if old.is_none_or(|p| p.heading_ink != s.heading_ink) {
            self.heading
                .set_foreground(Some(&format!("#{:06x}", s.heading_ink)));
        }
        if old.is_none_or(|p| p.body_revision != s.body_revision || p.active_hit != s.active_hit) {
            let buffer = self.body.buffer();
            buffer.set_text(&s.body);
            let (start, end) = buffer.bounds();
            buffer.apply_tag(&self.tracking, &start, &end);
            self.paragraph.set_indent((s.font_size * 2.) as i32);
            let mut offset = 0;
            let mut a = start;
            for line in s.body.split_inclusive('\n') {
                let mut b = a;
                b.forward_line();
                if s.headings.binary_search(&offset).is_ok() {
                    buffer.apply_tag(&self.heading, &a, &b);
                } else if offset > 0 || s.indent {
                    buffer.apply_tag(&self.paragraph, &a, &b);
                }
                a = b;
                offset += line.len();
            }
            // Rust search returns ordered byte ranges. GTK indexes Unicode scalars.
            let mut bytes = 0;
            let mut chars = 0;
            let mut index = |end: usize| {
                chars += s.body[bytes..end].chars().count() as i32;
                bytes = end;
                buffer.iter_at_offset(chars)
            };
            for span in &s.highlights {
                let a = index(span.start);
                let b = index(span.end);
                let marker = if Some(span.start) == s.active_hit {
                    &self.active
                } else {
                    &self.marker
                };
                buffer.apply_tag(marker, &a, &b);
            }
        }
        if (s.scroll_y > 0. || old.is_some_and(|p| p.scroll_y > 0.))
            && let Some(scroll) = self.body.vadjustment()
        {
            scroll.set_value(f64::from(s.scroll_y));
        }
        let margin =
            ((self.body.width() - s.width as i32) / 2).max((self.body.width() / 14).clamp(16, 44));
        self.body.set_left_margin(margin);
        self.body.set_right_margin(margin);
        let gap = (s.line_height() - s.text_height()).max(0.).round() as i32;
        self.body
            .set_top_margin(s.heading_space().round().max(4.) as i32);
        self.body
            .set_pixels_below_lines(gap + s.paragraph_gap().round() as i32);
        self.body.set_pixels_inside_wrap(gap);
        self.background.set_sensitive(!s.dynamic);
        if old.is_none_or(|p| p.theme != s.theme) {
            self.header.set_decoration_layout(Some(
                if s.theme == txtreader_core::theme::Theme::MacOs {
                    "close,minimize,maximize:"
                } else {
                    ":minimize,maximize,close"
                },
            ));
            let icon = gdk::MemoryTexture::new(
                32,
                32,
                gdk::MemoryFormat::R8g8b8a8,
                &glib::Bytes::from_static(s.theme.app_icon()),
                128,
            );
            self.icon.set_paintable(Some(&icon));
            self.icon
                .set_visible(s.theme == txtreader_core::theme::Theme::Xp);
            if let Some(toplevel) = self.window.surface().and_downcast::<gdk::Toplevel>() {
                toplevel.set_icon_list(&[icon.upcast()]);
            }
            self.theme.set_label(&format!("主题 · {}", s.theme.name()));
            self.theme
                .set_tooltip_text(Some(&format!("切换到{}", s.theme.next().name())));
            self.chrome.load_from_data(&theme::stylesheet(s.theme));
        }
        if old.is_none_or(|p| p.paper != s.paper || p.ink != s.ink || p.font_size != s.font_size) {
            self.css.load_from_data(&format!(".paper, .paper text {{ background-color: #{:06x}; color: #{:06x}; font-size: {}px; }}",s.paper,s.ink,s.font_size));
        }
    }
}

fn main() {
    glib::set_prgname(Some("txtreader-gtk4"));
    gtk::init().expect("无法初始化 GTK4");
    let mut model = Desktop::new();
    let (tx, rx) = mpsc::channel();
    let ui = Ui::new(&tx, model.screen().sidebar_width);
    let chooser = std::cell::OnceCell::new();
    let mut screen = model.screen();
    ui.render(&screen, None);
    let ctx = glib::MainContext::default();
    let hidden = std::rc::Rc::new(std::cell::Cell::new(false));
    #[cfg(all(feature = "tray", target_os = "linux"))]
    let tray = {
        let wake = ctx.clone();
        let sender = tx.clone();
        let indicator = txtreader_core::tray::Indicator::connect(screen.theme, move |event| {
            let _ = sender.send(Message::Tray(event));
            wake.wakeup();
        })
        .map(std::rc::Rc::new);
        if let Some(tray) = indicator.clone() {
            let hidden = hidden.clone();
            ui.window.connect_close_request(move |window| {
                if !tray.available() {
                    return Propagation::Proceed;
                }
                hidden.set(true);
                window.hide();
                Propagation::Stop
            });
        }
        indicator
    };
    let mut last = Instant::now();
    let mut size = (0, 0);
    let mut timer = None;
    let frame = || ui.body.frame_clock().map(|clock| clock.frame_counter());
    // Before GTK has laid out the new buffer, iter_location can still report
    // heights from the previous page and incorrectly trigger a second jump.
    let mut pending_layout = frame();
    while ui.window.is_visible() || hidden.get() {
        let interval = Duration::from_millis(if screen.scrolling || screen.busy {
            24
        } else {
            100
        });
        if screen.scrolling || screen.dynamic || screen.busy {
            timer.get_or_insert_with(|| {
                glib::timeout_add_local(Duration::from_millis(24), || glib::ControlFlow::Continue)
            });
        } else if let Some(id) = timer.take() {
            id.remove();
        }
        ctx.iteration(true);
        let mut changed = false;
        let mut focus_marks = false;
        if pending_layout != frame() {
            ui.report_visible(&screen, &mut model);
        }
        while let Ok(msg) = rx.try_recv() {
            match msg {
                #[cfg(all(feature = "tray", target_os = "linux"))]
                Message::Tray(event) => {
                    use txtreader_core::tray::Event;
                    match event {
                        Event::Quit => {
                            model.flush();
                            return;
                        }
                        Event::Toggle if ui.window.is_visible() => {
                            hidden.set(true);
                            ui.window.hide();
                        }
                        _ if hidden.replace(false) => ui.window.present(),
                        _ => {}
                    }
                }
                Message::SearchCleared => model.dispatch(Action::Search(String::new())),
                Message::Act(Action::Search(query)) => {
                    ui.find_bar
                        .set_visible(commands::keep_search_open(screen.fullscreen, &query));
                    ui.body.grab_focus();
                    model.dispatch(Action::Search(query));
                }
                Message::Act(a) => model.dispatch(a),
                Message::Key(key, c, s) => {
                    focus_marks = key == "'" && !c;
                    model.key(&key, c, s);
                }
                Message::Open => chooser.get_or_init(|| ui.file_chooser(tx.clone())).show(),
                Message::Rule => ui.edit_rule(&screen.rule, tx.clone()),
                Message::ChooseFont => ui.choose_font(font_family(&screen), tx.clone()),
                Message::SearchFocus => {
                    ui.find_bar.set_visible(true);
                    ui.search.grab_focus();
                    ui.search.select_region(0, -1);
                }
                Message::HideSearch | Message::CloseSearch => {
                    ui.find_bar.set_visible(false);
                    if matches!(msg, Message::CloseSearch) {
                        ui.search.set_text("");
                        model.dispatch(Action::Search(String::new()));
                    }
                    ui.body.grab_focus();
                }
                Message::Context(x, y) => {
                    if screen.scrolling {
                        model.dispatch(Action::Auto);
                    }
                    reading_menu::show(&ui.body, &model.screen(), &tx, x, y);
                }
                Message::DeleteSelected(i) => {
                    if screen.selected == Some(i) && screen.enabled(&Action::DeleteMark) {
                        model.dispatch(Action::DeleteMark);
                    }
                }
            }
            changed = true;
        }
        if model.needs_reflow()
            || (screen.scrolling || screen.dynamic || screen.busy) && last.elapsed() >= interval
        {
            model.dispatch(Action::Tick);
            last = Instant::now();
            changed = true;
        }
        let new_size = (ui.body.width(), ui.body.height());
        if size != new_size && new_size.0 > 48 && new_size.1 > 32 {
            size = new_size;
            model.dispatch(Action::Resize {
                width: (size.0 - 2 * (size.0 / 14).clamp(16, 44)) as f32,
                height: (size.1 - ui.body.bottom_margin()) as f32,
            });
            changed = true;
        }
        if changed {
            let next = model.screen();
            #[cfg(all(feature = "tray", target_os = "linux"))]
            if next.theme != screen.theme
                && let Some(tray) = &tray
            {
                tray.set_theme(next.theme);
            }
            ui.render(&next, Some(&screen));
            if next.body_revision != screen.body_revision {
                pending_layout = frame();
            }
            if focus_marks
                && next.enabled(&Action::DeleteMark)
                && let Some(row) = ui.list.selected_row()
            {
                row.grab_focus();
            }
            screen = next;
        }
    }
    if let Some(id) = timer {
        id.remove();
    }
    model.flush();
}
