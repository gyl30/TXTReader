use crate::{
    Action, Screen, Tab, background,
    book::{self, Book, BookError},
    history::{History, Store},
    layout::{Anchor, Layout, Lines, block_starts},
    search::{Search, excerpt},
};
use encoding_rs::Encoding;
use std::{
    path::PathBuf,
    sync::{Arc, OnceLock},
    time::Instant,
};

const LIST_SIZE: usize = 200;

struct Reading {
    book: Book,
    position: usize,
    search: Search,
    anchor: Anchor,
    blocks: Vec<usize>,
}

impl Reading {
    fn chapter(&self) -> usize {
        self.book
            .chapters
            .partition_point(|c| c.offset <= self.position)
            .saturating_sub(1)
    }

    fn lines<'a>(&'a self, layout: &'a Layout) -> Lines<'a> {
        Lines {
            text: &self.book.text,
            blocks: &self.blocks,
            layout,
        }
    }

    fn top_line(&self, layout: &Layout) -> std::ops::Range<usize> {
        self.position..self.lines(layout).forward(self.position, 1)
    }

    fn page_end(&self, layout: &Layout) -> usize {
        self.lines(layout).forward(self.position, layout.rows)
    }

    fn move_to_row(&mut self, start: usize) {
        self.position = start;
        self.anchor = Anchor::Text(start);
    }

    fn place(&mut self, anchor: Anchor, layout: &Layout) {
        let lines = self.lines(layout);
        self.position = match anchor {
            Anchor::Text(offset) => lines.line_start(offset),
            Anchor::Match(offset) => lines.centered(offset),
            Anchor::End => lines.backward(self.book.text.len(), layout.rows),
        };
        self.anchor = anchor;
    }

    fn select_match(&mut self, i: usize, layout: &Layout) {
        if let Some(&pos) = self.search.hits.get(i) {
            self.search.selected = i;
            self.place(Anchor::Match(pos), layout);
        } else if matches!(self.anchor, Anchor::Match(_)) {
            self.move_to_row(self.position);
        }
    }
}

#[derive(Default)]
struct Page {
    stop: usize,
    active_hit: Option<usize>,
    highlights: Vec<std::ops::Range<usize>>,
}

#[derive(Default)]
struct ViewCache {
    items: OnceLock<Arc<Vec<String>>>,
    page: OnceLock<Page>,
    items_revision: u64,
    body_revision: u64,
}

pub struct Desktop {
    cache: ViewCache,
    clear_pending: bool,
    history: History,
    store: Option<Store>,
    reading: Option<Reading>,
    tab: Tab,
    list_base: usize,
    size: (f32, f32),
    fullscreen: bool,
    scroll: Option<Instant>,
    pixels: f32,
    notice: String,
    started: Instant,
    prefix: Option<(char, Instant)>,
    dirty: bool,
    last_save: Instant,
}

impl Default for Desktop {
    fn default() -> Self {
        let (history, store, notice) = match Store::load() {
            Ok((h, s)) => (h, s, String::new()),
            Err(e) => (History::default(), None, format!("无法载入记录：{e}")),
        };
        Self::with_history(history, store, notice)
    }
}

impl Desktop {
    pub fn new() -> Self {
        let mut desktop = Self::default();
        if let Some(path) = std::env::args_os().nth(1) {
            desktop.dispatch(Action::Open(path.into()));
        }
        desktop
    }

    fn with_history(history: History, store: Option<Store>, notice: String) -> Self {
        Self {
            cache: ViewCache::default(),
            clear_pending: false,
            history,
            store,
            notice,
            reading: None,
            tab: Tab::Recent,
            list_base: 0,
            size: (620., 540.),
            fullscreen: false,
            scroll: None,
            pixels: 0.,
            started: Instant::now(),
            prefix: None,
            dirty: false,
            last_save: Instant::now(),
        }
    }

    fn open(&mut self, path: PathBuf) {
        let path = std::path::absolute(&path).unwrap_or(path);
        let record = self.history.lookup(&path);
        let mut rule = record.map(|r| r.rule.clone()).unwrap_or_default();
        let encoding = record
            .and_then(|r| r.encoding.as_ref())
            .and_then(|s| Encoding::for_label(s.as_bytes()));
        let result = Book::open(&path, &rule, encoding).or_else(|err| match err {
            BookError::Rule(_) | BookError::TooManyChapters if !rule.is_empty() => {
                rule.clear();
                Book::open(&path, &rule, encoding)
            }
            _ => Err(err),
        });
        let book = match result {
            Ok(book) => book,
            Err(e) => {
                self.notice = format!("{} · {e}", crate::display_name(&path));
                return;
            }
        };
        self.history.open(path, &book.text, rule);
        let record = &mut self.history.recent[0];
        record.encoding = encoding.map(|e| e.name().to_owned());
        let mut reading = Reading {
            blocks: block_starts(&book.text, 64 * 1024),
            book,
            position: record.position,
            search: Search::default(),
            anchor: Anchor::Text(record.position),
        };
        let layout = Layout::new(self.size, &self.history.preferences);
        reading.place(reading.anchor, &layout);
        self.reading = Some(reading);
        self.tab = Tab::Chapters;
        self.scroll = None;
        self.notice.clear();
        self.dirty = true;
        self.reveal();
    }

    fn current_bookmark(&self) -> Option<usize> {
        let reading = self.reading.as_ref()?;
        let record = &self.history.recent[0];
        if record.bookmarks.is_empty() {
            return None;
        }
        let layout = Layout::new(self.size, self.preferences());
        record.bookmark_on_line(reading.top_line(&layout))
    }

    fn selection(&self) -> Option<usize> {
        let reading = self.reading.as_ref()?;
        match self.tab {
            Tab::Chapters => Some(reading.chapter()),
            Tab::Matches => reading.search.active().map(|_| reading.search.selected),
            Tab::Marks => self.current_bookmark(),
            Tab::Recent => Some(0),
        }
    }

    fn count(&self) -> usize {
        if self.tab == Tab::Recent {
            return self.history.recent.len();
        }
        let Some(r) = &self.reading else { return 0 };
        match self.tab {
            Tab::Chapters => r.book.chapters.len(),
            Tab::Marks => self.history.recent[0].bookmarks.len(),
            Tab::Matches => r.search.hits.len(),
            Tab::Recent => unreachable!(),
        }
    }

    fn reveal(&mut self) {
        self.list_base = self.selection().unwrap_or(0) / LIST_SIZE * LIST_SIZE;
    }

    fn item(&mut self, i: usize, layout: &Layout) {
        if i >= LIST_SIZE || self.list_base + i >= self.count() {
            return;
        }
        let i = i + self.list_base;
        if self.tab == Tab::Recent {
            self.open(self.history.recent[i].path().to_owned());
            return;
        }
        let Some(r) = &mut self.reading else { return };
        match self.tab {
            Tab::Chapters => r.move_to_row(r.book.chapters[i].offset),
            Tab::Matches => r.select_match(i, layout),
            Tab::Marks => r.place(Anchor::Text(self.history.recent[0].bookmarks[i]), layout),
            Tab::Recent => unreachable!(),
        }
    }

    pub fn dispatch(&mut self, action: Action) {
        use Action::*;
        let before = self.history.preferences.clone();
        let layout = Layout::new(self.size, &before);
        let prev_list = (self.tab, self.list_base);
        let prev_position = self
            .reading
            .as_ref()
            .map(|r| (r.position, r.search.active()));
        let new_book = matches!(action, Open(_))
            || matches!(action, Item(_)) && self.tab == crate::Tab::Recent;
        let new_search = matches!(action, Search(_));
        let list_changed = new_book
            || new_search
            || matches!(action, Rule(_))
            || (self.tab == crate::Tab::Marks && matches!(action, ToggleMark | DeleteMark))
            || (self.clear_pending && matches!(action, ClearRecent));
        if !matches!(action, ClearRecent | Tick | Resize { .. }) {
            self.clear_pending = false;
        }
        let prefs = &mut self.history.preferences;
        let changed_book = matches!(
            action,
            Open(_) | Item(_) | ToggleMark | DeleteMark | ClearRecent | Rule(_)
        );
        match action {
            Open(path) => self.open(path),
            Tab(tab) => {
                self.tab = tab;
                prefs.sidebar = true;
                self.reveal();
            }
            ListPage(n) => {
                let last = self.count().saturating_sub(1) / LIST_SIZE;
                self.list_base = (self.list_base / LIST_SIZE)
                    .saturating_add_signed(n as isize)
                    .min(last)
                    * LIST_SIZE;
            }
            Item(i) => self.item(i, &layout),
            ToggleSidebar => prefs.sidebar = !prefs.sidebar,
            FontFamily(name) => prefs.font_family = name,
            Font(n) => prefs.font_size = (prefs.font_size + n as f32).clamp(12., 48.),
            Spacing(n) => prefs.line_spacing = (prefs.line_spacing + n as f32 * 0.1).clamp(1., 3.),
            LetterSpacing(n) => {
                prefs.letter_spacing = (prefs.letter_spacing + n as f32 * 0.5).clamp(0., 12.)
            }
            Width(n) => prefs.width = (prefs.width + n as f32 * 40.).clamp(320., 1600.),
            Speed(n) => prefs.speed = (prefs.speed + n as f32 * 5.).clamp(1., 300.),
            Background if !prefs.dynamic => {
                prefs.set_background((prefs.background() + 1) % background::PAPERS.len())
            }
            Theme => prefs.theme = prefs.theme.next(),
            Dynamic => {
                prefs.dynamic = !prefs.dynamic;
                self.started = Instant::now();
            }
            Fullscreen => self.fullscreen = !self.fullscreen,
            Resize { width, height } => {
                self.size = (width.clamp(32., 8192.), height.clamp(32., 8192.))
            }
            ClearRecent if self.tab == crate::Tab::Recent && self.clear_count() > 0 => {
                if self.clear_pending {
                    self.history.clear_recent(self.reading.is_some());
                    self.clear_pending = false;
                    self.dirty = true;
                } else {
                    self.clear_pending = true;
                    return;
                }
            }
            _ => self.read_action(action),
        }
        let new_layout = Layout::new(self.size, &self.history.preferences);
        if let Some(r) = &mut self.reading {
            if layout != new_layout {
                r.place(r.anchor, &new_layout);
            }
            let record = &mut self.history.recent[0];
            let position = r.anchor.saved_position(r.position);
            if record.position != position {
                record.position = position;
                self.dirty = true;
            }
        }
        if list_changed || prev_list != (self.tab, self.list_base) {
            self.cache.items.take();
            self.cache.items_revision += 1;
        }
        if new_book
            || new_search
            || prev_position
                != self
                    .reading
                    .as_ref()
                    .map(|r| (r.position, r.search.active()))
            || layout != new_layout
        {
            self.cache.page.take();
            self.cache.body_revision += 1;
        }
        self.dirty |= before != self.history.preferences;
        if changed_book || self.last_save.elapsed().as_secs() >= 2 {
            self.flush();
        }
    }

    fn read_action(&mut self, action: Action) {
        use Action::*;
        let Some(r) = &mut self.reading else { return };
        let record = &mut self.history.recent[0];
        let prefs = &self.history.preferences;
        let layout = Layout::new(self.size, prefs);
        let text = &r.book.text;
        let mut lines = 0;
        match action {
            Chapter(n) => {
                let i = r
                    .chapter()
                    .saturating_add_signed(n as isize)
                    .min(r.book.chapters.len() - 1);
                r.move_to_row(r.book.chapters[i].offset);
            }
            Page(n) => lines = n.saturating_mul(layout.rows as i32),
            HalfPage(n) => lines = n.saturating_mul(layout.rows.div_ceil(2) as i32),
            Lines(n) => lines = n,
            Home => r.move_to_row(0),
            End | Jump(1.) => {
                self.scroll = None;
                r.place(Anchor::End, &layout);
            }
            Jump(f) => {
                let byte = (f.clamp(0., 1.) as f64 * text.len() as f64) as usize;
                let target = text.floor_char_boundary(byte.min(text.len() - 1));
                r.place(Anchor::Text(target), &layout);
            }
            Search(query) => {
                r.search = crate::search::Search::find(text, &query);
                r.select_match(0, &layout);
                self.tab = if query.is_empty() {
                    crate::Tab::Chapters
                } else {
                    crate::Tab::Matches
                };
            }
            NextMatch(back) => {
                let len = r.search.hits.len();
                if len > 0 {
                    r.select_match(
                        (r.search.selected + if back { len - 1 } else { 1 }) % len,
                        &layout,
                    );
                }
            }
            ToggleMark => {
                record.toggle_bookmark(r.top_line(&layout));
                self.dirty = true;
            }
            DeleteMark if self.tab == crate::Tab::Marks => {
                let Some(i) = record.bookmark_on_line(r.top_line(&layout)) else {
                    return;
                };
                if !(self.list_base..self.list_base + LIST_SIZE).contains(&i) {
                    return;
                }
                record.bookmarks.remove(i);
                self.dirty = true;
            }
            Rule(rule) => match book::chapters(text, &rule) {
                Ok(chapters) => {
                    r.book.chapters = chapters;
                    record.rule = rule;
                    self.tab = crate::Tab::Chapters;
                    self.dirty = true;
                    self.notice.clear();
                }
                Err(e) => self.notice = e.to_string(),
            },
            Auto => {
                self.scroll = if self.scroll.is_some() || r.page_end(&layout) == text.len() {
                    None
                } else {
                    Some(Instant::now())
                };
                self.pixels = 0.;
                return;
            }
            Tick => {
                let Some(last) = &mut self.scroll else { return };
                self.pixels += last.elapsed().as_secs_f32().min(1.) * prefs.speed;
                *last = Instant::now();
                let stride = prefs.font_size * prefs.line_spacing;
                lines = (self.pixels / stride) as i32;
                self.pixels %= stride;
                if lines == 0 {
                    return;
                }
            }
            _ => return,
        }
        if lines != 0 {
            let len = r.book.text.len();
            let n = lines.unsigned_abs().min(1000) as usize;
            if lines < 0 {
                r.move_to_row(r.lines(&layout).backward(r.position, n));
            } else {
                let end = r.page_end(&layout);
                if end == len {
                    self.scroll = None;
                    return;
                }
                let next = if n == layout.rows {
                    end
                } else {
                    r.lines(&layout).forward(r.position, n)
                };
                if next < len {
                    r.move_to_row(next);
                } else {
                    r.place(Anchor::End, &layout);
                }
                if self.scroll.is_some() && r.page_end(&layout) == len {
                    self.scroll = None;
                }
            }
        }
        self.reveal();
    }

    /// Window chrome needed to measure the reading area before building a page.
    pub fn sidebar_visible(&self) -> bool {
        !self.fullscreen && (self.history.preferences.sidebar || self.reading.is_none())
    }

    pub fn preferences(&self) -> &crate::history::Preferences {
        &self.history.preferences
    }

    pub fn query(&self) -> &str {
        self.reading.as_ref().map_or("", |r| &r.search.query)
    }

    pub fn fullscreen(&self) -> bool {
        self.fullscreen
    }

    pub fn tab(&self) -> Tab {
        self.tab
    }

    fn clear_count(&self) -> usize {
        self.history
            .recent
            .len()
            .saturating_sub(usize::from(self.reading.is_some()))
    }

    fn list_items(&self, end: usize) -> Arc<Vec<String>> {
        self.cache
            .items
            .get_or_init(|| {
                let items = if self.tab == Tab::Recent {
                    self.history
                        .recent
                        .iter()
                        .map(|record| record.display_name().to_owned())
                        .collect()
                } else if let Some(r) = &self.reading {
                    let text = &r.book.text;
                    (self.list_base..end)
                        .map(|i| match self.tab {
                            Tab::Chapters => r.book.chapters[i].title.clone(),
                            Tab::Marks => excerpt(text, self.history.recent[0].bookmarks[i]),
                            Tab::Matches => excerpt(text, r.search.hits[i]),
                            Tab::Recent => unreachable!(),
                        })
                        .collect()
                } else {
                    Vec::new()
                };
                Arc::new(items)
            })
            .clone()
    }

    pub fn screen(&self) -> Screen {
        let prefs = &self.history.preferences;
        let (paper, ink) = background::colors(prefs, self.started.elapsed().as_secs_f64());
        let end = (self.list_base + LIST_SIZE).min(self.count());
        let colors = background::highlights(prefs.background(), paper);
        let mut screen = Screen {
            title: "TXTReader".into(),
            body: "打开本地文本，或从最近阅读中选择一本书。".into(),
            status: String::new(),
            items: self.list_items(end),
            items_revision: self.cache.items_revision,
            body_revision: self.cache.body_revision,
            can_prev_group: self.list_base > 0,
            can_next_group: end < self.count(),
            clear_count: self.clear_count(),
            clear_pending: self.clear_pending,
            match_bg: colors.background,
            match_fg: colors.foreground,
            match_tint: colors.tint,
            active_hit: None,
            marked: false,
            selected: self
                .selection()
                .filter(|i| (self.list_base..end).contains(i))
                .map(|i| i - self.list_base),
            tab: self.tab,
            sidebar: prefs.sidebar || self.reading.is_none(),
            font_family: prefs.font_family.clone(),
            font_size: prefs.font_size,
            line_spacing: prefs.line_spacing,
            letter_spacing: prefs.letter_spacing,
            width: prefs.width,
            paper,
            ink,
            theme: prefs.theme,
            fullscreen: self.fullscreen,
            scrolling: self.scroll.is_some(),
            dynamic: prefs.dynamic,
            query: String::new(),
            has_matches: false,
            rule: String::new(),
            progress: 0.,
            loaded: self.reading.is_some(),
            highlights: vec![],
        };
        if let Some(r) = &self.reading {
            let record = &self.history.recent[0];
            let text = &r.book.text;
            let chapter = r.chapter();
            screen.title = format!("{} · TXTReader", record.display_name());
            screen.rule = record.rule.clone();
            screen.query = r.search.query.clone();
            screen.has_matches = !r.search.hits.is_empty();
            screen.marked = self.current_bookmark().is_some();
            let page = self.cache.page.get_or_init(|| {
                let layout = Layout::new(self.size, prefs);
                let stop = r.page_end(&layout);
                let mut page = Page {
                    stop,
                    ..Page::default()
                };
                for (hit, active) in r.search.visible(r.position..stop) {
                    let local = hit.start - r.position..hit.end - r.position;
                    if active {
                        page.active_hit = Some(local.start);
                    }
                    page.highlights.push(local);
                }
                page
            });
            let stop = page.stop;
            screen.highlights.clone_from(&page.highlights);
            screen.active_hit = page.active_hit;
            screen.body = text[r.position..stop].to_owned();
            screen.progress = if stop == text.len() {
                1.
            } else {
                r.position as f32 / text.len() as f32
            };
            screen.status = format!(
                "{:.1}%   {}   {}/{}",
                screen.progress * 100.,
                r.book.encoding,
                chapter + 1,
                r.book.chapters.len()
            );
            if !screen.query.is_empty() {
                let n = r.search.hits.len();
                screen.status.push_str(&format!(
                    "   搜索 {}/{}{}",
                    if n == 0 { 0 } else { r.search.selected + 1 },
                    n,
                    if r.search.truncated { "+" } else { "" }
                ));
            }
            screen.status.push_str("  ");
            screen.status.push_str(&r.book.chapters[chapter].title);
        }
        if !self.notice.is_empty() {
            screen.status.clone_from(&self.notice);
        }
        if self.store.is_none() {
            screen.status.push_str("   阅读记录只读");
        }
        screen
    }

    pub fn key(&mut self, key: &str, ctrl: bool, shift: bool) -> bool {
        use Action::*;
        if key == "escape" && self.clear_pending {
            self.clear_pending = false;
            return true;
        }
        let previous = self.prefix.take();
        let action = match (key, ctrl) {
            ("p", true) | ("f11", false) => Fullscreen,
            ("d", true) => HalfPage(1),
            ("u", true) => HalfPage(-1),
            ("f", true) => Page(1),
            ("b", true) => Page(-1),
            ("j" | "down", false) => Lines(1),
            ("k" | "up", false) => Lines(-1),
            ("pagedown" | " ", false) => Page(1),
            ("pageup", false) => Page(-1),
            ("home", false) => Home,
            ("end", false) => End,
            ("g", false) if shift => End,
            ("g" | "[" | "]", false) => {
                let ch = key.as_bytes()[0] as char;
                if !previous.is_some_and(|(c, t)| c == ch && t.elapsed().as_secs() < 1) {
                    self.prefix = Some((ch, Instant::now()));
                    return true;
                }
                match ch {
                    'g' => Home,
                    '[' => Chapter(-1),
                    _ => Chapter(1),
                }
            }
            ("m", false) => ToggleMark,
            ("'", false) => Tab(crate::Tab::Marks),
            ("delete", false) if self.tab == crate::Tab::Marks => DeleteMark,
            ("n", false) => NextMatch(shift),
            ("f5", false) => Auto,
            ("escape", false) if self.fullscreen => Fullscreen,
            _ => return false,
        };
        self.dispatch(action);
        true
    }

    pub fn flush(&mut self) {
        if self.dirty
            && let Some(store) = &self.store
        {
            match store.save(&self.history) {
                Ok(()) => self.dirty = false,
                Err(e) => self.notice = format!("保存记录失败：{e}"),
            }
        }
        self.last_save = Instant::now();
    }
}

impl Drop for Desktop {
    fn drop(&mut self) {
        self.flush();
    }
}

#[cfg(test)]
mod tests;
