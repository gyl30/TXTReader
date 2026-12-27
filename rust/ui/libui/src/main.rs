#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

#[cfg(target_os = "linux")]
mod gtk_drop;
#[cfg(target_os = "linux")]
mod gtk_style;
mod page;

use libui::{
    controls::{
        Area, Button, Combobox, Entry, FontButton, HorizontalBox as Row, Label,
        LayoutStrategy::{Compact, Stretchy},
        MultilineEntry, SearchEntry, Slider, VerticalBox,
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
    Format,
    Open,
    Rule,
    ToggleFind,
    SearchCleared,
    CloseSearch,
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
    bar: Row,
    footer: Row,
    welcome: VerticalBox,
    tools: VerticalBox,
    formatting: bool,
    find_bar: Row,
    context: Row,
    line_mark: Button,
    target: Option<Action>,
    finding: bool,
    mark: Button,
    auto: Button,
    speed: Row,
    previous: Button,
    next: Button,
    delete: Button,
    clear: Button,
    matches: [Button; 2],
    chapters: [Button; 2],
    copy_button: Button,
    theme: Button,
    background: Button,
    #[cfg(target_os = "linux")]
    style: gtk_style::Style,
    navigation: Row,
    list: Combobox,
    empty_hint: Label,
    query: SearchEntry,
    rule: Entry,
    #[cfg(target_os = "linux")]
    family: FontButton,
    area: Area,
    copy: MultilineEntry,
    copy_view: bool,
    progress: Slider,
    status: Label,
    search_status: Label,
    progress_status: Label,
}

impl Ui {
    fn new(ui: &UI, tx: &Sender<Message>, area: Area) -> Self {
        let mut window = Window::new(ui, "TXTReader · libui", 1100, 760, WindowType::NoMenubar);
        let mut root = VerticalBox::new();
        root.set_padded(true);
        let mut bar = row();
        button(&mut bar, "打开", tx, || Message::Open);
        action(&mut bar, tx, "最近", Action::Tab(Tab::Recent));
        action(&mut bar, tx, "目录", Action::ToggleSidebar);
        let chapters = [("上章", -1), ("下章", 1)]
            .map(|(title, n)| action(&mut bar, tx, title, Action::Chapter(n)));
        let mark = action(&mut bar, tx, "添加书签", Action::ToggleMark);
        bar.append(Label::new(""), Stretchy);
        let _find = button(&mut bar, "搜索", tx, || Message::ToggleFind);
        let _format = button(&mut bar, "排版", tx, || Message::Format);
        let auto = action(&mut bar, tx, "滚动", Action::Auto);
        let _fullscreen = action(&mut bar, tx, "全屏", Action::Fullscreen);
        root.append(bar.clone(), Compact);

        let mut find_bar = row();
        let query = SearchEntry::new();
        find_bar.append(query.clone(), Stretchy);
        let input = query.clone();
        let _search = button(&mut find_bar, "查找", tx, move || {
            Message::Act(Action::Search(page::search_text(&input)))
        });
        let matches = commands::MATCHES.map(|cmd| action(&mut find_bar, tx, cmd.label, cmd.action));
        let _close = button(&mut find_bar, "关闭查找", tx, || Message::CloseSearch);
        #[cfg(target_os = "linux")]
        gtk_style::search_actions(&query, &_search, &_find, &_fullscreen, &auto);
        root.append(find_bar.clone(), Compact);

        let mut tools = VerticalBox::new();
        tools.set_padded(true);
        let mut layout = row();
        for cmd in commands::APPEARANCE {
            if matches!(
                cmd.action,
                Action::Font(_) | Action::Spacing(_) | Action::LetterSpacing(_) | Action::Width(_)
            ) {
                action(&mut layout, tx, cmd.label, cmd.action);
            }
        }
        let copy_button = button(&mut layout, "选取文本", tx, || Message::CopyView);
        tools.append(layout, Compact);
        let mut appearance = row();
        let theme = action(&mut appearance, tx, "主题", Action::Theme);
        #[cfg(target_os = "linux")]
        let style = gtk_style::Style::new(&theme);
        let background = action(&mut appearance, tx, "纸色", Action::Background);
        action(&mut appearance, tx, "动态背景", Action::Dynamic);
        let mut family = FontButton::new();
        let set_font = tx.clone();
        family.on_changed(ui, move |b| {
            let _ = set_font.send(Message::Act(Action::FontFamily(b.font().family)));
        });
        appearance.append(family.clone(), Compact);
        let rule = Entry::new();
        appearance.append(rule.clone(), Stretchy);
        let pattern = rule.clone();
        let _apply = button(&mut appearance, "应用章节规则", tx, move || {
            Message::Act(Action::Rule(page::rule_text(&pattern)))
        });
        #[cfg(target_os = "linux")]
        gtk_style::rule_actions(&rule, &_apply, &_format);
        tools.append(appearance, Compact);
        root.append(tools.clone(), Compact);

        let mut navigation = row();
        for cmd in commands::TABS {
            action(&mut navigation, tx, cmd.label, cmd.action);
        }

        let mut list = Combobox::new();
        let pick = tx.clone();
        list.on_selected(ui, move |i| {
            if let Ok(i) = usize::try_from(i) {
                let _ = pick.send(Message::Act(Action::Item(i)));
            }
        });
        navigation.append(list.clone(), Stretchy);
        let empty_hint = Label::new("");
        navigation.append(empty_hint.clone(), Stretchy);
        let previous = action(&mut navigation, tx, "上组", Action::ListPage(-1));
        let next = action(&mut navigation, tx, "下组", Action::ListPage(1));
        let delete = action(&mut navigation, tx, "删除书签", Action::DeleteMark);
        #[cfg(target_os = "linux")]
        gtk_style::list_shortcuts(&list, &delete, &_fullscreen, &_find);
        let clear = action(&mut navigation, tx, "清空最近", Action::ClearRecent);
        root.append(navigation.clone(), Compact);
        let mut context = row();
        let line_mark = button(&mut context, "添加书签", tx, || Message::MarkLine);
        action(&mut context, tx, "书签列表", Action::Tab(Tab::Marks));
        button(&mut context, "取消", tx, || Message::Dismiss);

        let mut welcome = VerticalBox::new();
        welcome.set_padded(true);
        welcome.append(Label::new(""), Stretchy);
        let mut centered = row();
        centered.append(Label::new(""), Stretchy);
        let mut column = VerticalBox::new();
        column.set_padded(true);
        let title = Label::new("开始阅读");
        column.append(title.clone(), Compact);
        column.append(Label::new("选择一本 txt 小说开始阅读。"), Compact);
        let mut open = row();
        let _choose = button(&mut open, "打开文件", tx, || Message::Open);
        let _rule = button(&mut open, "章节规则", tx, || Message::Rule);
        #[cfg(target_os = "linux")]
        gtk_drop::install(&window, tx);
        #[cfg(target_os = "linux")]
        gtk_style::welcome(&window, &title, &_choose, &_rule);
        column.append(open, Compact);
        centered.append(column, Compact);
        centered.append(Label::new(""), Stretchy);
        welcome.append(centered, Compact);
        welcome.append(Label::new(""), Stretchy);
        root.append(welcome.clone(), Stretchy);
        root.append(area.clone(), Stretchy);
        let mut copy = MultilineEntry::new();
        copy.set_readonly(true);
        root.append(copy.clone(), Stretchy);
        let mut footer = row();
        let status = Label::new("");
        #[cfg(target_os = "linux")]
        gtk_style::ellipsize(&status, &list);
        footer.append(context.clone(), Compact);
        footer.append(status.clone(), Stretchy);
        let mut progress = Slider::new(0, 10000);
        let jump = tx.clone();
        progress.on_changed(move |n| {
            let _ = jump.send(Message::Act(Action::Jump(n as f32 / 10000.)));
        });
        footer.append(progress.clone(), Stretchy);
        let mut speed = row();
        for cmd in commands::SPEED {
            action(&mut speed, tx, cmd.label, cmd.action);
        }
        footer.append(speed.clone(), Compact);
        action(&mut footer, tx, "上页", Action::Page(-1));
        action(&mut footer, tx, "下页", Action::Page(1));
        let search_status = Label::new("");
        let progress_status = Label::new("");
        footer.append(search_status.clone(), Compact);
        footer.append(progress_status.clone(), Compact);
        root.append(footer.clone(), Compact);
        window.set_child(root);
        copy.hide();
        context.hide();
        tools.hide();
        find_bar.hide();
        window.show();
        #[cfg(target_os = "linux")]
        gtk_style::read_focus(&area);
        Self {
            window,
            bar,
            footer,
            welcome,
            tools,
            formatting: false,
            find_bar,
            context,
            line_mark,
            target: None,
            finding: false,
            mark,
            auto,
            chapters,
            speed,
            previous,
            next,
            delete,
            clear,
            matches,
            copy_button,
            theme,
            background,
            #[cfg(target_os = "linux")]
            style,
            navigation,
            list,
            empty_hint,
            query,
            rule,
            #[cfg(target_os = "linux")]
            family,
            area,
            copy,
            copy_view: false,
            progress,
            status,
            search_status,
            progress_status,
        }
    }

    fn render(&mut self, s: &Screen, old: Option<&Screen>) {
        if old.is_some_and(|o| o.book_revision != s.book_revision) {
            self.hide_search();
            self.rule.set_value(&s.rule.replace('\0', " "));
            self.query.set_value(&s.query.replace('\0', " "));
        }
        if old.is_some_and(|o| o.body_revision != s.body_revision) {
            self.context.hide();
            self.status.show();
            self.target = None;
        }
        #[cfg(target_os = "linux")]
        if old.is_none_or(|o| o.font_size != s.font_size || o.font_family != s.font_family) {
            gtk_style::selected_font(&self.family, &s.font_family, s.font_size);
        }
        if old.is_none_or(|o| o.theme != s.theme) {
            self.theme.set_text(&format!("主题 · {}", s.theme.name()));
            #[cfg(target_os = "linux")]
            self.style.apply(s.theme);
        }
        if old.is_none_or(|o| o.dynamic != s.dynamic) {
            if s.dynamic {
                self.background.disable();
            } else {
                self.background.enable();
            }
        }
        if old.is_none_or(|o| {
            o.fullscreen != s.fullscreen
                || o.loaded != s.loaded
                || o.status.is_empty() != s.status.is_empty()
        }) {
            if s.fullscreen {
                self.bar.hide();
            } else {
                self.bar.show();
            }
            if s.fullscreen || (!s.loaded && s.status.is_empty()) {
                self.footer.hide();
            } else {
                self.footer.show();
            }
        }
        if old.is_none_or(|o| o.loaded != s.loaded) {
            if s.loaded {
                self.welcome.hide();
                self.area.show();
                #[cfg(target_os = "linux")]
                gtk_style::read_focus(&self.area);
            } else {
                self.area.hide();
                self.welcome.show();
            }
        }
        if old.is_none_or(|o| o.fullscreen != s.fullscreen) {
            if self.finding {
                self.hide_search();
            }
            page::fullscreen(&self.window, s.fullscreen);
            #[cfg(target_os = "linux")]
            if s.loaded {
                gtk_style::read_focus(&self.area);
            }
            if self.formatting && !s.fullscreen {
                self.tools.show();
            } else {
                self.tools.hide();
            }
        }
        if old.is_none_or(|o| o.sidebar != s.sidebar || o.fullscreen != s.fullscreen) {
            if s.sidebar {
                self.navigation.show();
            } else {
                self.navigation.hide();
            }
        }
        if old.is_none_or(|o| o.marked != s.marked) {
            self.mark.set_text(s.mark_label());
        }
        if old.is_none_or(|o| o.loaded != s.loaded) {
            state(&mut self.mark, true, s.loaded);
            state(&mut self.auto, true, s.loaded);
            for b in &mut self.chapters {
                state(b, true, s.loaded);
            }
        }
        if old.is_none_or(|o| o.scrolling != s.scrolling) {
            self.auto
                .set_text(if s.scrolling { "暂停" } else { "滚动" });
            if s.scrolling {
                self.speed.show();
            } else {
                self.speed.hide();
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
                self.list.show();
            } else {
                self.list.hide();
                self.empty_hint.set_text(&s.empty_hint.replace('\n', "，"));
                self.empty_hint.show();
            }
            self.list.clear();
            for item in s.items.iter() {
                self.list.append(&item.replace('\0', " "));
            }
        }
        #[cfg(target_os = "linux")]
        if old.is_none_or(|o| o.items_revision != s.items_revision || o.selected != s.selected) {
            gtk_style::tooltip(&self.list, s.selected.and_then(|i| s.items.get(i)));
        }
        let selected = s.selected.map_or(-1, |i| i as i32);
        if self.list.selected() != selected {
            self.list.set_selected(selected);
        }
        if old.is_none_or(|o| o.query != s.query || o.has_matches != s.has_matches) {
            for b in &mut self.matches {
                state(b, true, s.has_matches);
            }
            self.query.set_value(&s.query.replace('\0', " "));
        }
        if old.is_none_or(|o| o.rule != s.rule) {
            self.rule.set_value(&s.rule.replace('\0', " "));
        }
        if old.is_none_or(|o| o.title != s.title) {
            self.window
                .set_title(&format!("{} · libui", s.title.replace('\0', " ")));
        }
        if old.is_none_or(|o| o.status != s.status) {
            self.search_status.set_text(&s.search_label);
            self.progress_status.set_text(&s.progress_label);
            self.status.set_text(&s.chapter_label.replace('\0', " "));
        }
        if old.is_none_or(|o| o.progress != s.progress) {
            self.progress
                .set_value((s.progress * 10000.).round() as i32);
        }
        if self.copy_view && old.is_none_or(|o| o.body_revision != s.body_revision) {
            self.copy.set_value(&s.body.replace('\0', " "));
        }
    }

    fn toggle_format(&mut self) {
        self.formatting = !self.formatting;
        if self.formatting {
            self.tools.show();
        } else {
            self.tools.hide();
        }
    }

    fn find(&mut self, screen: &Screen) {
        self.query.set_value(&screen.query);
        self.finding = true;
        self.find_bar.show();
        #[cfg(target_os = "linux")]
        gtk_style::focus(&self.query);
    }

    fn hide_search(&mut self) {
        self.finding = false;
        self.find_bar.hide();
        #[cfg(target_os = "linux")]
        gtk_style::read_focus(&self.area);
    }

    fn close_search(&mut self, model: &mut Desktop) {
        self.hide_search();
        self.query.set_value("");
        model.dispatch(Action::Search(String::new()));
    }

    fn toggle_copy(&mut self, s: &Screen) {
        self.copy_view = !self.copy_view;
        if self.copy_view {
            self.copy_button.set_text("返回阅读");
            self.copy.set_value(&s.body.replace('\0', " "));
            self.area.hide();
            self.copy.show();
        } else {
            self.copy_button.set_text("选取文本");
            self.copy.hide();
            self.area.show();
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
    unsafe { page.watch_search(&view.query) };
    view.render(&screen, None);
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
            let target = if matches!(msg, Message::Act(Action::Resize { .. } | Action::Tick)) {
                None
            } else {
                view.context.hide();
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
                    if let Action::Search(query) = &action
                        && !commands::keep_search_open(screen.fullscreen, query)
                    {
                        view.hide_search();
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
                    model.dispatch(action);
                }
                Message::Open => {
                    if let Some(path) = view.window.open_file() {
                        model.dispatch(Action::Open(path));
                    }
                }
                Message::CopyView => view.toggle_copy(&screen),
                Message::Format => {
                    view.toggle_format();
                    #[cfg(target_os = "linux")]
                    if !view.formatting {
                        gtk_style::read_focus(&view.area);
                    }
                }
                Message::SearchCleared => model.dispatch(Action::Search(String::new())),
                Message::ToggleFind if view.finding => view.hide_search(),
                Message::ToggleFind => view.find(&screen),
                Message::CloseSearch => view.close_search(&mut model),
                Message::Key(key, false, _)
                    if key == "escape" && view.finding && !screen.clear_pending =>
                {
                    view.hide_search()
                }
                Message::Key(key, false, _) if key == "/" => view.find(&screen),
                Message::Rule => {
                    view.formatting = true;
                    view.tools.show();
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
                gtk_style::focus_list(&view.list);
            } else if next.fullscreen != screen.fullscreen || next.sidebar != screen.sidebar {
                gtk_style::read_focus(&view.area);
            }
            screen = next;
        }
    }
    model.flush();
}
