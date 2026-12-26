#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

#[cfg(target_os = "linux")]
mod gtk_style;
mod page;

use libui::{
    controls::{
        Area, Button, Combobox, Entry, HorizontalBox as Row, Label,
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
    Act(Action),
    Key(String, bool, bool),
    CopyView,
    Format,
    Open,
    Find,
    CloseSearch,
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
    tools: VerticalBox,
    formatting: bool,
    find_bar: Row,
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
    query: SearchEntry,
    rule: Entry,
    area: Area,
    copy: MultilineEntry,
    copy_view: bool,
    progress: Slider,
    status: Label,
}

impl Ui {
    fn new(ui: &UI, tx: &Sender<Message>, area: Area) -> Self {
        let mut window = Window::new(ui, "TXTReader · libui", 1100, 760, WindowType::NoMenubar);
        let mut root = VerticalBox::new();
        root.set_padded(true);
        let mut bar = row();
        button(&mut bar, "打开", tx, || Message::Open);
        action(&mut bar, tx, "导航", Action::ToggleSidebar);
        let chapters = [("上章", -1), ("下章", 1)]
            .map(|(title, n)| action(&mut bar, tx, title, Action::Chapter(n)));
        let mark = action(&mut bar, tx, "添加书签", Action::ToggleMark);
        bar.append(Label::new(""), Stretchy);
        button(&mut bar, "查找", tx, || Message::Find);
        button(&mut bar, "排版", tx, || Message::Format);
        let auto = action(&mut bar, tx, "自动滚动", Action::Auto);
        action(&mut bar, tx, "全屏", Action::Fullscreen);
        root.append(bar, Compact);

        let mut find_bar = row();
        let query = SearchEntry::new();
        find_bar.append(query.clone(), Stretchy);
        let input = query.clone();
        let _search = button(&mut find_bar, "查找", tx, move || {
            Message::Act(Action::Search(input.value()))
        });
        let matches = commands::MATCHES.map(|cmd| action(&mut find_bar, tx, cmd.label, cmd.action));
        let _close = button(&mut find_bar, "关闭查找", tx, || Message::CloseSearch);
        #[cfg(target_os = "linux")]
        gtk_style::search_actions(&query, &_search, &_close);
        root.append(find_bar.clone(), Compact);

        let mut tools = VerticalBox::new();
        tools.set_padded(true);
        let mut layout = row();
        for cmd in commands::APPEARANCE {
            if matches!(
                cmd.action,
                Action::Font(_) | Action::Spacing(_) | Action::Width(_)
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
        let rule = Entry::new();
        appearance.append(rule.clone(), Stretchy);
        let pattern = rule.clone();
        button(&mut appearance, "应用章节规则", tx, move || {
            Message::Act(Action::Rule(pattern.value()))
        });
        tools.append(appearance, Compact);
        root.append(tools.clone(), Compact);

        let mut navigation = row();
        for cmd in commands::TABS {
            action(&mut navigation, tx, cmd.label, cmd.action);
        }
        action(&mut navigation, tx, "最近", Action::Tab(Tab::Recent));
        let mut list = Combobox::new();
        let pick = tx.clone();
        list.on_selected(ui, move |i| {
            if let Ok(i) = usize::try_from(i) {
                let _ = pick.send(Message::Act(Action::Item(i)));
            }
        });
        navigation.append(list.clone(), Stretchy);
        let previous = action(&mut navigation, tx, "上组", Action::ListPage(-1));
        let next = action(&mut navigation, tx, "下组", Action::ListPage(1));
        let delete = action(&mut navigation, tx, "删除书签", Action::DeleteMark);
        let clear = action(&mut navigation, tx, "清空最近", Action::ClearRecent);
        root.append(navigation.clone(), Compact);
        root.append(area.clone(), Stretchy);
        let mut copy = MultilineEntry::new();
        copy.set_readonly(true);
        root.append(copy.clone(), Stretchy);
        let mut footer = row();
        let status = Label::new("");
        #[cfg(target_os = "linux")]
        gtk_style::ellipsize(&status, &list);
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
        root.append(footer, Compact);
        window.set_child(root);
        copy.hide();
        tools.hide();
        find_bar.hide();
        window.show();
        #[cfg(target_os = "linux")]
        gtk_style::read_focus(&area);
        Self {
            window,
            tools,
            formatting: false,
            find_bar,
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
            query,
            rule,
            area,
            copy,
            copy_view: false,
            progress,
            status,
        }
    }

    fn render(&mut self, s: &Screen, old: Option<&Screen>) {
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
        if old.is_none_or(|o| o.fullscreen != s.fullscreen) {
            page::fullscreen(&self.window, s.fullscreen);
            if self.formatting && !s.fullscreen {
                self.tools.show();
            } else {
                self.tools.hide();
            }
        }
        if old.is_none_or(|o| o.sidebar != s.sidebar || o.fullscreen != s.fullscreen) {
            if s.sidebar && !s.fullscreen {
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
            self.auto.set_text(if s.scrolling {
                "停止滚动"
            } else {
                "自动滚动"
            });
            if s.scrolling {
                self.speed.show();
            } else {
                self.speed.hide();
            }
        }
        if old.is_none_or(|o| {
            o.tab != s.tab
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
        if old.is_none_or(|o| o.query != s.query) {
            for b in &mut self.matches {
                state(b, true, !s.query.is_empty());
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
            self.status.set_text(&s.status.replace('\0', " "));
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

    fn find(&mut self) {
        self.finding = true;
        self.find_bar.show();
        #[cfg(target_os = "linux")]
        gtk_style::focus(&self.query);
    }

    fn close_search(&mut self, model: &mut Desktop) {
        self.finding = false;
        self.find_bar.hide();
        #[cfg(target_os = "linux")]
        gtk_style::read_focus(&self.area);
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
    view.render(&screen, None);
    let mut events = ui.event_loop();
    let mut last = Instant::now();
    loop {
        let animate = screen.dynamic || screen.scrolling;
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
        while let Ok(msg) = rx.try_recv() {
            match msg {
                Message::Act(action) => {
                    #[cfg(target_os = "linux")]
                    if matches!(
                        action,
                        Action::Search(_) | Action::NextMatch(_) | Action::ClearRecent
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
                Message::Format => view.toggle_format(),
                Message::Find => view.find(),
                Message::CloseSearch => view.close_search(&mut model),
                Message::Key(key, false, _)
                    if key == "escape" && view.finding && !screen.clear_pending =>
                {
                    view.close_search(&mut model)
                }
                Message::Key(key, false, _) if key == "/" => view.find(),
                Message::Key(key, true, _) if key == "r" => view.toggle_format(),
                Message::Key(key, ctrl, shift) => {
                    model.key(&key, ctrl, shift);
                }
            }
            changed = true;
        }
        if animate && last.elapsed() >= Duration::from_millis(100) {
            model.dispatch(Action::Tick);
            last = Instant::now();
            changed = true;
        }
        if changed {
            let next = model.screen();
            if screen.body_revision != next.body_revision
                || screen.paper != next.paper
                || screen.theme != next.theme
                || screen.ink != next.ink
            {
                page.update(next.clone());
                if !view.copy_view {
                    view.area.queue_redraw_all();
                }
            }
            view.render(&next, Some(&screen));
            screen = next;
        }
    }
    model.flush();
}
