#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

use ffi::{Command, Snapshot};
use txtreader_core::{Action, Desktop, Tab, toolbar::Tool};

#[cxx_qt::bridge]
mod ffi {
    enum Command {
        Open,
        DropFile,
        Chapters,
        Marks,
        Matches,
        Item,
        ListPage,
        ToggleSidebar,
        SidebarWidth,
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
        headings: Vec<i32>,
        heading_ink: u32,
        paragraph_gap: f32,
        indent: bool,
        tab: i32,
        status: String,
        chapter_label: String,
        progress_label: String,
        search_label: String,
        items: Vec<String>,
        empty_hint: String,
        items_revision: u64,
        body_revision: u64,
        book_revision: u64,
        bookmarks: Vec<usize>,
        family: String,
        can_prev_group: bool,
        can_next_group: bool,
        marks: bool,
        has_matches: bool,
        mark_label: String,
        loaded: bool,
        match_bg: u32,
        match_fg: u32,
        match_tint: u32,
        selected: i32,
        sidebar: bool,
        sidebar_width: f32,
        font: f32,
        line_height: f32,
        letter_spacing: f32,
        width: f32,
        paper: u32,
        ink: u32,
        theme: String,
        fullscreen: bool,
        scrolling: bool,
        scroll_y: f32,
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
        fn busy(self: &Model) -> bool;
        fn visible(self: &Model, revision: u64, end: usize);
        fn match_line(self: &mut Model, revision: u64, top: i32, height: i32);
        fn recent(self: &Model) -> Vec<String>;
        fn open_recent(self: &mut Model, i: usize);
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
            Command::DropFile => Action::DropFile(value.to_string().into()),
            Command::Chapters => Action::Tab(Tab::Chapters),
            Command::Marks => Action::Tab(Tab::Marks),
            Command::Matches => Action::Tab(Tab::Matches),
            Command::Item if n >= 0 => Action::Item(n as usize),
            Command::ListPage => Action::ListPage(n),
            Command::ToggleSidebar => return self.0.activate_tool(Tool::Contents),
            Command::SidebarWidth => Action::SidebarWidth(n as f32),
            Command::Chapter => Action::Chapter(n),
            Command::Page => Action::Page(n),
            Command::Lines => Action::Lines(n),
            Command::Jump => Action::Jump(n as f32 / 10000.),
            Command::Search => Action::Search(value.to_string()),
            Command::Find => {
                return self
                    .0
                    .activate_tool(if n < 0 { Tool::Previous } else { Tool::Next });
            }
            Command::Mark => Action::ToggleMark,
            Command::DeleteMark => Action::DeleteMark,
            Command::Rule => Action::Rule(value.to_string()),
            Command::FontSize => Action::Font(n),
            Command::Spacing => Action::Spacing(n),
            Command::LetterSpacing => Action::LetterSpacing(n),
            Command::Width => Action::Width(n),
            Command::Speed => Action::Speed(n),
            Command::Theme => return self.0.activate_tool(Tool::Theme),
            Command::Background => return self.0.activate_tool(Tool::Background),
            Command::Dynamic => return self.0.activate_tool(Tool::Dynamic),
            Command::Fullscreen => Action::Fullscreen,
            Command::Auto => return self.0.activate_tool(Tool::Scroll),
            Command::Tick => Action::Tick,
            Command::ClearRecent => return self.0.clear_recent_confirmed(),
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

    fn busy(&self) -> bool {
        self.0.busy()
    }

    fn visible(&self, revision: u64, end: usize) {
        self.0.report_visible(revision, end);
    }

    fn match_line(&mut self, revision: u64, top: i32, height: i32) {
        self.0.report_match(revision, top, height);
    }

    fn recent(&self) -> Vec<String> {
        self.0
            .recent()
            .iter()
            .map(|record| record.display_name().to_owned())
            .collect()
    }

    fn open_recent(&mut self, i: usize) {
        if let Some(record) = self.0.recent().get(i) {
            self.0.dispatch(Action::Open(record.path().to_owned()));
        }
    }

    fn flush(&mut self) {
        self.0.flush();
    }

    fn snapshot(&self, previous_items: u64) -> Snapshot {
        let s = self.0.screen();
        let body = s.body.as_str();
        let to_utf16 = || {
            let mut pos = 0;
            let mut utf16 = 0;
            move |at: usize| {
                utf16 += body[pos..at].encode_utf16().count() as i32;
                pos = at;
                utf16
            }
        };
        let headings = s.headings.iter().copied().map(to_utf16()).collect();
        let mut index = to_utf16();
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
            line_height: s.line_height(),
            paragraph_gap: s.paragraph_gap(),
            mark_label: s.mark_label().into(),
            marks: s.tab == Tab::Marks,
            has_matches: s.has_matches,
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
            headings,
            heading_ink: s.heading_ink,
            indent: s.indent,
            tab: match s.tab {
                Tab::Chapters => 0,
                Tab::Marks => 1,
                Tab::Matches => 2,
                Tab::Recent => -1,
            },
            status: s.status,
            chapter_label: s.chapter_label,
            progress_label: s.progress_label,
            search_label: s.search_label,
            empty_hint: s.empty_hint.into(),
            items: if previous_items == s.items_revision {
                Vec::new()
            } else {
                std::sync::Arc::unwrap_or_clone(s.items)
            },
            selected: s.selected.map_or(-1, |i| i as i32),
            sidebar: s.sidebar,
            sidebar_width: s.sidebar_width,
            font: s.font_size,
            letter_spacing: s.letter_spacing,
            width: s.width,
            paper: s.paper,
            ink: s.ink,
            theme: s.theme.id().to_owned(),
            fullscreen: s.fullscreen,
            scrolling: s.scrolling,
            scroll_y: s.scroll_y,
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
