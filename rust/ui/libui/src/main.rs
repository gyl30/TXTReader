#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

#[cfg(target_os = "linux")]
mod gtk_dialogs;
#[cfg(target_os = "linux")]
mod gtk_drop;
#[cfg(target_os = "linux")]
mod gtk_recent;
#[cfg(target_os = "linux")]
mod gtk_splitter;
#[cfg(target_os = "linux")]
mod gtk_style;
mod navigation;
mod page;
mod toolbar;
use txtreader_core::toolbar::DEFAULT_WIDTH;

use libui::{
    controls::{
        Area, Button, Entry, HorizontalBox as Row, Label,
        LayoutStrategy::{Compact, Stretchy},
        MultilineEntry, VerticalBox,
    },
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
    Key(String, bool, bool),
    CopyView,
    CancelRule,
    Open,
    Rule,
    #[cfg(target_os = "linux")]
    ToggleFind,
    SearchCleared,
    #[cfg(target_os = "linux")]
    ChooseFont,
    #[cfg(target_os = "linux")]
    ClearMenu,
    #[cfg(target_os = "linux")]
    DragSidebar(f32),
    #[cfg(target_os = "linux")]
    EndDrag,
    Resize,
    Context(Option<std::ops::Range<usize>>, u64),
    MarkLine,
    Dismiss,
}

fn row() -> Row {
    let mut row = Row::new();
    row.set_padded(true);
    row
}

fn button(
    row: &mut Row,
    title: &str,
    tx: &Sender<Message>,
    act: impl Fn() -> Message + 'static,
) -> Button {
    let mut button = Button::new(title);
    let tx = tx.clone();
    button.on_clicked(move |_| {
        let _ = tx.send(act());
    });
    row.append(button.clone(), Compact);
    button
}

fn action(row: &mut Row, tx: &Sender<Message>, title: &str, action: Action) -> Button {
    button(row, title, tx, move || Message::Act(action.clone()))
}

fn state(button: &mut Button, visible: bool, enabled: bool) {
    if visible {
        button.show();
    } else {
        button.hide();
    }
    if enabled {
        button.enable();
    } else {
        button.disable();
    }
}

struct Ui {
    window: Window,
    toolbar: toolbar::Toolbar,
    tabs: Row,
    footer: Row,
    rule_editor: Row,
    context: Row,
    line_mark: Button,
    target: Option<Action>,
    finding: bool,
    previous: Button,
    next: Button,
    delete: Button,
    clear: Button,
    return_copy: Button,
    #[cfg(target_os = "linux")]
    style: gtk_style::Style,
    navigation: VerticalBox,
    sidebar_width: i32,
    #[cfg(target_os = "linux")]
    splitter: Area,
    list: navigation::Navigation,
    empty_hint: Label,
    rule: Entry,
    area: Area,
    copy: MultilineEntry,
    copy_view: bool,
    status: Label,
    search_status: Label,
    progress_status: Label,
}

impl Ui {
    fn new(ui: &UI, tx: &Sender<Message>, area: Area) -> Self {
        let mut window = Window::new(
            ui,
            txtreader_core::APPLICATION_TITLE,
            DEFAULT_WIDTH as i32,
            768,
            WindowType::NoMenubar,
        );
        window.set_margined(false);
        let mut root = VerticalBox::new();
        let mut shortcuts = Row::new();
        let toolbar = toolbar::Toolbar::new(ui, tx, &mut shortcuts);
        #[cfg(target_os = "linux")]
        let style = gtk_style::Style::new(&window);
        #[cfg(target_os = "linux")]
        let (find_key, fullscreen_key) = {
            let input = toolbar.query.clone();
            let search = button(&mut shortcuts, "", tx, move || {
                Message::Act(Action::Search(page::search_text(&input)))
            });
            let find = button(&mut shortcuts, "", tx, || Message::ToggleFind);
            let fullscreen = action(&mut shortcuts, tx, "", Action::Fullscreen);
            let rule = button(&mut shortcuts, "", tx, || Message::Rule);
            toolbar.bind(&window, &rule, &fullscreen, &find, &search);
            (find, fullscreen)
        };
        root.append(shortcuts.clone(), Compact);
        shortcuts.hide();
        root.append(toolbar.row.clone(), Compact);
        let resize = tx.clone();
        window.on_content_size_changed(move |_| {
            let _ = resize.send(Message::Resize);
        });
        let mut rule_editor = row();
        let rule = Entry::new();
        rule_editor.append(rule.clone(), Stretchy);
        let pattern = rule.clone();
        let _apply = button(&mut rule_editor, "应用章节规则", tx, move || {
            Message::Act(Action::Rule(page::rule_text(&pattern)))
        });
        let _cancel = button(&mut rule_editor, "取消", tx, || Message::CancelRule);
        #[cfg(target_os = "linux")]
        gtk_style::rule_actions(&rule, &_apply, &_cancel);
        root.append(rule_editor.clone(), Compact);

        let mut middle = Row::new();
        let mut navigation = VerticalBox::new();
        let mut tabs = row();
        for cmd in commands::TABS {
            action(&mut tabs, tx, cmd.label, cmd.action);
        }
        navigation.append(tabs.clone(), Compact);

        let list = navigation::Navigation::new(tx);
        navigation.append(list.table.clone(), Stretchy);
        let empty_hint = Label::new("");
        navigation.append(empty_hint.clone(), Stretchy);
        let mut actions = Row::new();
        let previous = action(&mut actions, tx, "上组", Action::ListPage(-1));
        let next = action(&mut actions, tx, "下组", Action::ListPage(1));
        let delete = action(&mut actions, tx, "删除书签", Action::DeleteMark);
        #[cfg(target_os = "linux")]
        gtk_style::list_shortcuts(&list.table, &delete, &fullscreen_key, &find_key);
        let clear = action(&mut actions, tx, "清空最近", Action::ClearRecent);
        navigation.append(actions, Compact);
        middle.append(navigation.clone(), Compact);
        #[cfg(target_os = "linux")]
        let splitter = {
            let splitter = gtk_splitter::new(tx);
            middle.append(splitter.clone(), Compact);
            splitter
        };
        let mut context = row();
        let line_mark = button(&mut context, "添加书签", tx, || Message::MarkLine);
        action(&mut context, tx, "书签列表", Action::Tab(Tab::Marks));
        button(&mut context, "取消", tx, || Message::Dismiss);

        button(&mut context, "选取文本", tx, || Message::CopyView);
        #[cfg(target_os = "linux")]
        gtk_drop::install(&window, tx);
        middle.append(area.clone(), Stretchy);
        let mut copy = MultilineEntry::new();
        copy.set_readonly(true);
        middle.append(copy.clone(), Stretchy);
        root.append(middle, Stretchy);
        let mut footer = row();
        let status = Label::new("");
        #[cfg(target_os = "linux")]
        gtk_style::setup_view(&footer, &status, &list.table);
        footer.append(context.clone(), Compact);
        let mut return_copy = button(&mut footer, "返回阅读", tx, || Message::CopyView);
        return_copy.hide();
        footer.append(status.clone(), Stretchy);
        let search_status = Label::new("");
        let progress_status = Label::new("");
        footer.append(search_status.clone(), Compact);
        footer.append(progress_status.clone(), Compact);
        root.append(footer.clone(), Compact);
        window.set_child(root);
        copy.hide();
        context.hide();
        rule_editor.hide();
        window.show();
        #[cfg(target_os = "linux")]
        gtk_style::read_focus(&area);
        Self {
            window,
            toolbar,
            tabs,
            footer,
            rule_editor,
            context,
            line_mark,
            target: None,
            finding: false,
            previous,
            next,
            delete,
            clear,
            return_copy,
            #[cfg(target_os = "linux")]
            style,
            navigation,
            sidebar_width: 0,
            #[cfg(target_os = "linux")]
            splitter,
            list,
            empty_hint,
            rule,
            area,
            copy,
            copy_view: false,
            status,
            search_status,
            progress_status,
        }
    }

    fn render(&mut self, s: &Screen, old: Option<&Screen>) {
        if old.is_some_and(|o| o.book_revision != s.book_revision) {
            self.hide_search(s.fullscreen);
            self.rule.set_value(&s.rule.replace('\0', " "));
            self.toolbar.query.set_value(&s.query.replace('\0', " "));
        }
        if !self.copy_view && old.is_some_and(|o| o.body_revision != s.body_revision) {
            self.context.hide();
            self.status.show();
            self.target = None;
        }
        #[cfg(target_os = "linux")]
        if old.is_none_or(|o| {
            o.theme != s.theme
                || (s.theme == txtreader_core::theme::Theme::Light
                    && (o.paper != s.paper || o.ink != s.ink))
        }) {
            self.style.apply(s, &self.window);
        }
        self.toolbar.update(s, old, self.window.content_size().0);
        if old.is_none_or(|o| o.show_tabs() != s.show_tabs()) {
            if s.show_tabs() {
                self.tabs.show();
            } else {
                self.tabs.hide();
            }
        }
        if old.is_none_or(|o| o.fullscreen != s.fullscreen) {
            if self.finding {
                self.hide_search(s.fullscreen);
            }
            page::fullscreen(&self.window, s.fullscreen);
            #[cfg(target_os = "linux")]
            if s.loaded {
                gtk_style::read_focus(&self.area);
            }
            self.rule_editor.hide();
            if s.fullscreen {
                if !self.copy_view {
                    self.footer.hide();
                }
                self.toolbar.row.hide();
            } else {
                self.footer.show();
                self.toolbar.row.show();
            }
        }
        if old.is_none_or(|o| o.sidebar != s.sidebar || o.fullscreen != s.fullscreen) {
            if s.sidebar {
                self.navigation.show();
                #[cfg(target_os = "linux")]
                self.splitter.show();
            } else {
                self.navigation.hide();
                #[cfg(target_os = "linux")]
                self.splitter.hide();
            }
        }
        if old.is_none_or(|o| {
            o.tab != s.tab
                || o.sidebar != s.sidebar
                || o.fullscreen != s.fullscreen
                || o.items_revision != s.items_revision
                || o.selected != s.selected
                || o.clear_pending != s.clear_pending
                || o.clear_count != s.clear_count
        }) {
            self.clear.set_text(&s.clear_label());
            state(&mut self.clear, s.enabled(&Action::ClearRecent), true);
            state(
                &mut self.delete,
                s.tab == Tab::Marks,
                s.enabled(&Action::DeleteMark),
            );
            state(&mut self.previous, s.paged(), s.can_prev_group);
            state(&mut self.next, s.paged(), s.can_next_group);
        }
        if old.is_none_or(|o| o.items_revision != s.items_revision) {
            if s.empty_hint.is_empty() {
                self.empty_hint.hide();
                self.list.table.show();
            } else {
                self.list.table.hide();
                self.empty_hint.set_text(&s.empty_hint.replace('\n', "，"));
                self.empty_hint.show();
            }
        }
        let width = txtreader_core::history::sidebar_width(
            s.sidebar_width,
            self.window.content_size().0 as f32 - 8.,
        ) as i32;
        if self.sidebar_width != width {
            self.sidebar_width = width;
            self.list.table.set_column_width(0, width);
            #[cfg(target_os = "linux")]
            gtk_style::sidebar_width(&self.navigation, width);
        }
        self.list.update(s, old);
        if old.is_none_or(|o| o.query != s.query || o.has_matches != s.has_matches) {
            self.toolbar.query.set_value(&s.query.replace('\0', " "));
        }
        if old.is_none_or(|o| o.rule != s.rule) {
            self.rule.set_value(&s.rule.replace('\0', " "));
        }
        if old.is_none_or(|o| o.title != s.title) {
            self.window.set_title(&s.title.replace('\0', " "));
        }
        if old.is_none_or(|o| o.status != s.status) {
            self.search_status.set_text(&s.search_label);
            self.progress_status.set_text(&s.progress_label);
            self.status.set_text(&s.chapter_label.replace('\0', " "));
        }
        if self.copy_view && old.is_none_or(|o| o.body_revision != s.body_revision) {
            self.copy.set_value(&s.body.replace('\0', " "));
        }
    }

    fn find(&mut self, screen: &Screen) {
        self.toolbar.query.set_value(&screen.query);
        self.finding = true;
        self.toolbar.row.show();
        #[cfg(target_os = "linux")]
        gtk_style::focus(&self.toolbar.query);
    }

    fn hide_search(&mut self, fullscreen: bool) {
        self.finding = false;
        if fullscreen {
            self.toolbar.row.hide();
        }
        #[cfg(target_os = "linux")]
        gtk_style::read_focus(&self.area);
    }

    fn toggle_copy(&mut self, s: &Screen) {
        self.copy_view = !self.copy_view;
        if self.copy_view {
            self.footer.show();
            self.return_copy.show();
            self.copy.set_value(&s.body.replace('\0', " "));
            self.area.hide();
            self.copy.show();
        } else {
            self.return_copy.hide();
            self.copy.hide();
            self.area.show();
            if s.fullscreen {
                self.footer.hide();
            }
            #[cfg(target_os = "linux")]
            gtk_style::read_focus(&self.area);
        }
    }
}

fn main() {
    let mut model = Desktop::new();
    let (tx, rx) = mpsc::channel();
    let mut screen = model.screen();
    // The libui Area borrows the callback table for the lifetime of the UI.
    let page = page::Page::new(screen.clone(), tx.clone());
    let ui = UI::init().expect("无法初始化 libui");
    // SAFETY: page is boxed and drops after ui, once no callbacks can run.
    let area = unsafe { page.area() };
    let mut view = Ui::new(&ui, &tx, area);
    // SAFETY: the boxed page and its sender outlive the UI and the entry.
    unsafe { page.watch_search(&view.toolbar.query) };
    view.render(&screen, None);
    let queue = ui.event_queue();
    let sender = tx.clone();
    model.on_theme_change(move || {
        let tx = sender.clone();
        queue.queue_main(move || {
            let _ = tx.send(Message::Act(Action::Tick));
        });
    });
    #[cfg(all(feature = "tray", target_os = "linux"))]
    let tray = {
        use txtreader_core::tray::{Event, Indicator};
        let queue = ui.event_queue();
        let sender = tx.clone();
        let tray = Indicator::connect(screen.theme, move |event| {
            let tx = sender.clone();
            queue.queue_main(move || {
                let _ = tx.send(Message::Tray(event));
            });
        });
        if tray.is_some() {
            view.window.on_closing(&ui, move |_| {
                let _ = tx.send(Message::Tray(Event::Toggle));
            });
        }
        tray
    };
    #[cfg(all(feature = "tray", target_os = "linux"))]
    let mut hidden = false;
    let mut events = ui.event_loop();
    let mut last = Instant::now();
    loop {
        let animate = screen.dynamic || screen.scrolling || screen.busy;
        let running = if animate {
            std::thread::sleep(Duration::from_millis(8));
            events.next_tick()
        } else {
            events.next_event_tick()
        };
        if !running {
            break;
        }
        let mut changed = false;
        #[cfg(target_os = "linux")]
        let mut focus_marks = false;
        while let Ok(msg) = rx.try_recv() {
            #[cfg(target_os = "linux")]
            {
                focus_marks |= matches!(&msg, Message::Key(k,false,_) if k == "'")
                    || matches!(msg, Message::Act(Action::Tab(Tab::Marks)));
            }
            let target = if matches!(
                msg,
                Message::Resize | Message::Act(Action::Resize { .. } | Action::Tick)
            ) {
                None
            } else {
                view.context.hide();
                if screen.fullscreen && !view.copy_view {
                    view.footer.hide();
                }
                view.status.show();
                view.target.take()
            };
            match msg {
                #[cfg(all(feature = "tray", target_os = "linux"))]
                Message::Tray(event) => {
                    use txtreader_core::tray::Event;
                    match event {
                        Event::Quit => {
                            model.flush();
                            return;
                        }
                        Event::Toggle if !hidden => {
                            if !tray.as_ref().is_some_and(|t| t.available()) {
                                model.flush();
                                return;
                            }
                            model.flush();
                            view.window.hide();
                            hidden = true;
                        }
                        _ if hidden => {
                            view.window.show();
                            hidden = false;
                            gtk_style::read_focus(&view.area);
                        }
                        _ => {}
                    }
                }
                Message::Context(line, revision) => {
                    if revision != screen.body_revision {
                        continue;
                    }
                    if let Some(line) = line {
                        let marked =
                            txtreader_core::history::bookmark_slot(&screen.bookmarks, line.clone())
                                .is_ok();
                        view.line_mark.set_text(commands::mark_label(marked));
                        view.target = Some(Action::ToggleMarkAt { line, revision });
                    }
                    state(
                        &mut view.line_mark,
                        view.target.is_some(),
                        view.target.is_some(),
                    );
                    view.status.hide();
                    view.footer.show();
                    view.context.show();
                }
                Message::MarkLine => {
                    if let Some(action) = target {
                        model.dispatch(action);
                    }
                    #[cfg(target_os = "linux")]
                    gtk_style::read_focus(&view.area);
                }
                Message::Dismiss => {}
                Message::Key(key, _, _) if key == "escape" && target.is_some() => {}
                Message::Act(action) => {
                    #[cfg(target_os = "linux")]
                    if matches!(action, Action::DeleteMark)
                        && !screen
                            .selected
                            .is_some_and(|i| gtk_style::is_selected(&view.list.table, i))
                    {
                        continue;
                    }
                    if let Action::Search(query) = &action
                        && !commands::keep_search_open(screen.fullscreen, query)
                    {
                        view.hide_search(screen.fullscreen);
                    }
                    #[cfg(target_os = "linux")]
                    if matches!(
                        action,
                        Action::Search(_)
                            | Action::NextMatch(_)
                            | Action::ClearRecent
                            | Action::Rule(_)
                            | Action::ToggleMark
                            | Action::DeleteMark
                            | Action::FontFamily(_)
                    ) {
                        gtk_style::read_focus(&view.area);
                    }
                    if matches!(action, Action::Rule(_)) {
                        view.rule_editor.hide();
                    }
                    model.dispatch(action);
                }
                Message::Open => {
                    #[cfg(target_os = "linux")]
                    let file = gtk_dialogs::open(&view.window);
                    #[cfg(not(target_os = "linux"))]
                    let file = view.window.open_file();
                    if let Some(path) = file {
                        model.dispatch(Action::Open(path));
                    }
                }
                Message::CopyView => view.toggle_copy(&screen),
                Message::CancelRule => {
                    view.rule_editor.hide();
                    #[cfg(target_os = "linux")]
                    gtk_style::read_focus(&view.area);
                }
                Message::SearchCleared => model.dispatch(Action::Search(String::new())),
                #[cfg(target_os = "linux")]
                Message::ToggleFind => {
                    if gtk_style::search_focused(&view.toolbar.query) {
                        view.hide_search(screen.fullscreen);
                    } else {
                        view.find(&screen);
                    }
                }
                #[cfg(target_os = "linux")]
                Message::ChooseFont => view.toolbar.choose_font(),
                #[cfg(target_os = "linux")]
                Message::ClearMenu => {
                    if gtk_dialogs::confirm_clear(&view.window, screen.clear_count) {
                        model.clear_recent_confirmed();
                    }
                    gtk_style::read_focus(&view.area);
                }
                #[cfg(target_os = "linux")]
                Message::EndDrag => gtk_style::read_focus(&view.area),
                #[cfg(target_os = "linux")]
                Message::DragSidebar(delta) => {
                    let available = view.window.content_size().0 as f32 - 8.;
                    model.dispatch(Action::SidebarWidth(
                        txtreader_core::history::sidebar_width(
                            view.sidebar_width as f32 + delta,
                            available,
                        ),
                    ));
                }
                Message::Resize => {}
                Message::Key(key, false, _)
                    if key == "escape" && view.finding && !screen.clear_pending =>
                {
                    view.hide_search(screen.fullscreen)
                }
                Message::Key(key, false, _) if key == "/" => view.find(&screen),
                Message::Rule => {
                    view.rule_editor.show();
                    view.rule.set_value(&screen.rule.replace('\0', " "));
                    #[cfg(target_os = "linux")]
                    gtk_style::focus_rule(&view.rule);
                }
                Message::Key(key, ctrl, shift) => {
                    model.key(&key, ctrl, shift);
                }
            }
            changed = true;
        }
        if model.needs_reflow()
            || animate
                && last.elapsed() >= Duration::from_millis(if screen.scrolling { 24 } else { 100 })
        {
            model.dispatch(Action::Tick);
            last = Instant::now();
            changed = true;
        }
        if changed {
            let next = model.screen();
            if screen.body_revision != next.body_revision
                || screen.scroll_y != next.scroll_y
                || screen.paper != next.paper
                || screen.theme != next.theme
                || screen.ink != next.ink
            {
                page.update(next.clone());
                if !view.copy_view {
                    view.area.queue_redraw_all();
                }
            }
            #[cfg(all(feature = "tray", target_os = "linux"))]
            if next.theme != screen.theme
                && let Some(tray) = &tray
            {
                tray.set_theme(next.theme);
            }
            view.render(&next, Some(&screen));
            #[cfg(target_os = "linux")]
            if focus_marks && next.enabled(&Action::DeleteMark) {
                gtk_style::focus_list(&view.list.table);
            } else if next.fullscreen != screen.fullscreen || next.sidebar != screen.sidebar {
                gtk_style::read_focus(&view.area);
            }
            screen = next;
        }
    }
    model.flush();
}
