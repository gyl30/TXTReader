#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

use ffi::{Command, Snapshot};
use txtreader_core::{Action, Desktop, Tab};

#[cxx_qt::bridge]
mod ffi {
    enum Command {
        Open,
        Chapters,
        Marks,
        Matches,
        Recent,
        Item,
        ListPage,
        ToggleSidebar,
        Chapter,
        Page,
        Lines,
        Jump,
        Search,
        Find,
        Mark,
        DeleteMark,
        Rule,
        FontSize,
        Spacing,
        LetterSpacing,
        Width,
        Speed,
        Theme,
        Background,
        Dynamic,
        Fullscreen,
        Auto,
        Tick,
        ClearRecent,
    }

    struct Hit {
        start: i32,
        end: i32,
        active: bool,
    }

    struct Snapshot {
        title: String,
        body: String,
        status: String,
        items: Vec<String>,
        items_revision: u64,
        body_revision: u64,
        book_revision: u64,
        bookmarks: Vec<usize>,
        family: String,
        can_prev_group: bool,
        can_next_group: bool,
        marks: bool,
        mark_label: String,
        clear_label: String,
        loaded: bool,
        match_bg: u32,
        match_fg: u32,
        match_tint: u32,
        selected: i32,
        sidebar: bool,
        font: f32,
        spacing: f32,
        letter_spacing: f32,
        width: f32,
        paper: u32,
        ink: u32,
        theme: String,
        fullscreen: bool,
        scrolling: bool,
        scroll_y: f32,
        busy: bool,
        dynamic: bool,
        rule: String,
        query: String,
        progress: f32,
        hits: Vec<Hit>,
    }

    unsafe extern "C++" {

        include!("txtreader-cxx-qt/window.h");
        fn run_window(model: &mut Model);
    }

    extern "Rust" {
        type Model;
        fn send(self: &mut Model, command: Command, n: i32, value: &str);
        fn key(self: &mut Model, key: &str, ctrl: bool, shift: bool) -> bool;
        fn mark_at(self: &mut Model, start: usize, end: usize, revision: u64);
        fn family(self: &mut Model, value: &str);
        fn resize(self: &mut Model, w: i32, h: i32);
        fn snapshot(self: &Model, previous_items: u64) -> Snapshot;
        fn flush(self: &mut Model);
    }
}

struct Model(Desktop);

impl Model {
    fn mark_at(&mut self, start: usize, end: usize, revision: u64) {
        self.0.dispatch(Action::ToggleMarkAt {
            line: start..end,
            revision,
        });
    }
    fn family(&mut self, value: &str) {
        self.0.dispatch(Action::FontFamily(value.to_owned()));
    }

    fn send(&mut self, command: Command, n: i32, value: &str) {
        self.0.dispatch(match command {
            Command::Open => Action::Open(value.to_string().into()),
            Command::Chapters => Action::Tab(Tab::Chapters),
            Command::Marks => Action::Tab(Tab::Marks),
            Command::Matches => Action::Tab(Tab::Matches),
            Command::Recent => Action::Tab(Tab::Recent),
            Command::Item if n >= 0 => Action::Item(n as usize),
            Command::ListPage => Action::ListPage(n),
            Command::ToggleSidebar => Action::ToggleSidebar,
            Command::Chapter => Action::Chapter(n),
            Command::Page => Action::Page(n),
            Command::Lines => Action::Lines(n),
            Command::Jump => Action::Jump(n as f32 / 10000.),
            Command::Search => Action::Search(value.to_string()),
            Command::Find => Action::NextMatch(n < 0),
            Command::Mark => Action::ToggleMark,
            Command::DeleteMark => Action::DeleteMark,
            Command::Rule => Action::Rule(value.to_string()),
            Command::FontSize => Action::Font(n),
            Command::Spacing => Action::Spacing(n),
            Command::LetterSpacing => Action::LetterSpacing(n),
            Command::Width => Action::Width(n),
            Command::Speed => Action::Speed(n),
            Command::Theme => Action::Theme,
            Command::Background => Action::Background,
            Command::Dynamic => Action::Dynamic,
            Command::Fullscreen => Action::Fullscreen,
            Command::Auto => Action::Auto,
            Command::Tick => Action::Tick,
            Command::ClearRecent => Action::ClearRecent,
            _ => return,
        });
    }

    fn key(&mut self, key: &str, ctrl: bool, shift: bool) -> bool {
        self.0.key(key, ctrl, shift)
    }

    fn resize(&mut self, w: i32, h: i32) {
        self.0.dispatch(Action::Resize {
            width: w as f32,
            height: h as f32,
        });
    }

    fn flush(&mut self) {
        self.0.flush();
    }

    fn snapshot(&self, previous_items: u64) -> Snapshot {
        let s = self.0.screen();
        let mut pos = 0;
        let mut utf16 = 0;
        let mut index = |at: usize| {
            utf16 += s.body[pos..at].encode_utf16().count() as i32;
            pos = at;
            utf16
        };
        let hits = s
            .highlights
            .iter()
            .map(|r| ffi::Hit {
                start: index(r.start),
                end: index(r.end),
                active: Some(r.start) == s.active_hit,
            })
            .collect();
        Snapshot {
            mark_label: s.mark_label().into(),
            clear_label: if s.enabled(&Action::ClearRecent) {
                s.clear_label()
            } else {
                String::new()
            },
            marks: s.tab == Tab::Marks,
            loaded: s.loaded,
            can_prev_group: s.can_prev_group,
            can_next_group: s.can_next_group,
            items_revision: s.items_revision,
            body_revision: s.body_revision,
            book_revision: s.book_revision,
            bookmarks: s.bookmarks,
            family: s.font_family,
            match_bg: s.match_bg,
            match_fg: s.match_fg,
            match_tint: s.match_tint,
            title: s.title,
            body: s.body,
            status: s.status,
            items: if previous_items == s.items_revision {
                Vec::new()
            } else {
                std::sync::Arc::unwrap_or_clone(s.items)
            },
            selected: s.selected.map_or(-1, |i| i as i32),
            sidebar: s.sidebar,
            font: s.font_size,
            spacing: s.line_spacing,
            letter_spacing: s.letter_spacing,
            width: s.width,
            paper: s.paper,
            ink: s.ink,
            theme: s.theme.id().to_owned(),
            fullscreen: s.fullscreen,
            scrolling: s.scrolling,
            scroll_y: s.scroll_y,
            busy: s.busy,
            dynamic: s.dynamic,
            rule: s.rule,
            query: s.query,
            progress: s.progress,
            hits,
        }
    }
}

fn main() {
    let mut model = Model(Desktop::new());
    ffi::run_window(&mut model);
    model.flush();
}
