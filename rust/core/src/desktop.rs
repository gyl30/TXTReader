use crate::{
    Action, Screen, ScrollUnit, Tab, background, book,
    commands::{JumpKey, JumpSequence, Notice},
    history::{self, History, Preferences, Store},
    jobs::{Document, Latest, OpenFailure, OpenRequest, OpenResult, RuleChange, Searches},
    layout::{Anchor, Layout, Lines, block_starts, paragraph_ranges, paragraph_start},
    search::{Search, excerpt},
};

use std::{
    collections::VecDeque,
    ops::Range,
    sync::{Arc, OnceLock},
    time::Instant,
};

const LIST_SIZE: usize = 200;

struct Reading {
    book: Document,
    position: usize,
    // Preserve fractional row heights when reversing a sequence of scroll steps.
    pixels: f64,
    index: ReadingIndex,
    search: Search,
    pending_match: Option<isize>,
    anchor: Anchor,
}

struct ReadingIndex {
    blocks: Vec<usize>,
    first_text: usize,
}

impl ReadingIndex {
    fn new(text: &str) -> Self {
        Self {
            blocks: block_starts(text, 64 * 1024),
            first_text: text.len() - text.trim_start().len(),
        }
    }
}

impl Reading {
    fn chapter(&self) -> usize {
        self.book.chapter_at(self.position)
    }

    fn lines<'a>(&'a self, layout: &'a Layout) -> Lines<'a> {
        Lines {
            text: &self.book.text,
            blocks: &self.index.blocks,
            layout,
        }
    }

    fn top_line(&self, layout: &Layout) -> Range<usize> {
        let start = self.position.max(self.index.first_text);
        start..self.lines(layout).row_end(start)
    }

    fn page_end(&self, layout: &Layout) -> usize {
        self.lines(layout).forward(self.position, layout.rows)
    }

    fn row_height(&self, next: usize, prefs: &Preferences) -> f64 {
        let mut step = prefs.line_height();
        // The next row may skip trailing padding and blank paragraphs.
        let row = self.book.text[self.position..next].trim_start();
        if row.contains('\n') {
            step += history::paragraph_gap(prefs.font_size);
        }
        f64::from(step)
    }

    fn scroll_rows(
        &mut self,
        layout: &Layout,
        prefs: &Preferences,
        end: usize,
        rows: &[(usize, f64)],
    ) {
        while self.pixels < 0. && self.position > 0 {
            let next = self.position;
            self.position = self.lines(layout).backward(self.position, 1);
            self.anchor = Anchor::Text(self.position);
            self.pixels += self.row_height(next, prefs);
        }
        self.pixels = self.pixels.max(0.);
        if !rows.is_empty() {
            let count = rows.partition_point(|&(at, top)| at <= end && top <= self.pixels);
            if let Some(&(at, top)) = rows[..count].last() {
                self.position = at;
                self.anchor = Anchor::Text(at);
                self.pixels -= top;
            }
            if count < rows.len() {
                return;
            }
        }
        while self.pixels >= f64::from(prefs.line_height()) && self.position < end {
            let next = self.lines(layout).forward(self.position, 1).min(end);
            let step = self.row_height(next, prefs);
            if self.pixels < step {
                break;
            }
            self.pixels -= step;
            self.position = next;
            self.anchor = Anchor::Text(next);
        }
    }

    fn move_to_row(&mut self, start: usize) {
        self.position = start;
        self.pixels = 0.;
        self.anchor = Anchor::Text(start);
    }

    fn place(&mut self, anchor: Anchor, layout: &Layout) {
        let lines = self.lines(layout);
        self.position = match anchor {
            Anchor::Text(offset) => lines.line_start(offset),
            Anchor::Match(offset) => lines.centered(offset),
            Anchor::End => lines.backward(self.book.text.len(), layout.rows),
        };
        self.pixels = 0.;
        self.anchor = anchor;
    }

    fn restore(&mut self, record: &history::Record, layout: &Layout, prefs: &Preferences) {
        // 原生换行和字符宽度估算可能不同。恢复原宽度后沿用实测的行首。
        if let Some(line) = record.line
            && line.columns == layout.columns
        {
            self.move_to_row(record.position);
            if line.pixels > 0. {
                let next = self.lines(layout).forward(self.position, 1);
                if line.pixels < self.row_height(next, prefs) {
                    self.pixels = line.pixels;
                }
            }
        } else {
            self.place(Anchor::Text(record.position), layout);
        }
    }

    fn step_match(&mut self, back: bool, partial: bool, layout: &Layout) {
        let count = self.search.hits.len() as isize;
        let current = self.pending_match.unwrap_or(self.search.selected as isize);
        let next = current.saturating_add(if back { -1 } else { 1 });
        if partial && !(0..count).contains(&next) {
            self.pending_match = Some(next);
        } else {
            self.select_match(next.rem_euclid(count) as usize, layout);
        }
    }

    fn select_match(&mut self, i: usize, layout: &Layout) {
        self.pending_match = None;
        if let Some(pos) = self.search.hits.get(i) {
            self.search.selected = i;
            self.place(Anchor::Match(pos), layout);
        } else if matches!(self.anchor, Anchor::Match(_)) {
            self.anchor = Anchor::Text(self.position);
        }
    }
}

impl Action {
    /// One discrete wheel step, with positive deltas moving down the page.
    pub fn wheel_step(dy: f64) -> Option<Self> {
        (dy.is_finite() && dy != 0.).then_some(Self::Lines(if dy > 0. { 3 } else { -3 }))
    }

    fn page_turn(&self) -> Option<(TurnUnit, bool)> {
        match *self {
            Self::Page(n @ (1 | -1)) => Some((TurnUnit::Page, n < 0)),
            Self::Lines(n) => Some((TurnUnit::Rows(n.unsigned_abs()), n < 0)),
            Self::Scroll { unit, backwards } => Some((TurnUnit::Scroll(unit), backwards)),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum TurnUnit {
    Page,
    Rows(u32),
    Scroll(ScrollUnit),
}

struct PageStart {
    unit: TurnUnit,
    row: usize,
    saved_position: usize,
    pixels: f64,
}

struct PageParagraph {
    display_start: usize,
    source: Range<usize>,
}

#[derive(Default)]
struct Page {
    start: usize,
    stop: usize,
    // 当前页下一行起的原文偏移和相对页顶的纵坐标。
    rows: Vec<(usize, f64)>,
    covers_scroll: bool,
    body: Arc<str>,
    paragraphs: Vec<PageParagraph>,
    indent: bool,
    headings: Arc<[usize]>,
    at_end: bool,
    active_hit: Option<usize>,
    highlights: Arc<[Range<usize>]>,
}

impl Page {
    fn new(r: &Reading, stop: usize, at_end: bool) -> Self {
        let text = &r.book.text;
        let start = r.position;
        let paragraph = paragraph_start(text, start);
        let mut page = Self {
            start,
            stop,
            at_end,
            ..Self::default()
        };
        let mut body = String::new();
        for range in paragraph_ranges(text, start..stop) {
            page.paragraphs.push(PageParagraph {
                display_start: body.len(),
                source: range.clone(),
            });
            body.push_str(&text[range.clone()]);
            if text[range.end..stop].contains('\n') {
                body.push('\n');
            }
        }
        page.body = body.into();
        let mut headings = Vec::new();
        for c in r.book.chapters[r.chapter()..]
            .iter()
            .take_while(|c| c.offset < stop)
        {
            let at = page.display(c.offset);
            if at < page.body.len() && c.is_heading_at(text, start.max(c.offset)) {
                headings.push(at);
            }
        }
        page.headings = headings.into();
        page.indent = paragraph.is_some();
        let mut highlights = Vec::new();
        for (hit, active) in r.search.highlights(text, start..stop) {
            let local = page.display(hit.start)..page.display(hit.end);
            if !local.is_empty() {
                if active {
                    page.active_hit = Some(local.start);
                }
                highlights.push(local);
            }
        }
        page.highlights = highlights.into();
        page
    }

    fn display(&self, offset: usize) -> usize {
        let i = self.paragraphs.partition_point(|p| p.source.end < offset);
        self.paragraphs.get(i).map_or(self.body.len(), |p| {
            p.display_start + offset.saturating_sub(p.source.start)
        })
    }

    fn source(&self, offset: usize) -> usize {
        if offset == self.body.len() {
            return self.stop;
        }
        let i = self
            .paragraphs
            .partition_point(|p| p.display_start <= offset);
        let p = &self.paragraphs[i - 1];
        p.source.start + (offset - p.display_start)
    }
}

#[derive(Default)]
struct SidebarItems {
    labels: Arc<Vec<String>>,
    hints: Arc<Vec<String>>,
}

#[derive(Default)]
struct ViewCache {
    visible: crate::VisiblePage,
    match_scroll: Option<f32>,
    items: OnceLock<SidebarItems>,
    recent_files: OnceLock<Arc<Vec<crate::RecentFile>>>,
    page: OnceLock<Page>,
    items_revision: u64,
    body_revision: u64,
    book_revision: u64,
}

pub struct Desktop {
    cache: ViewCache,
    previous_pages: VecDeque<PageStart>,
    clear_pending: bool,
    history: History,
    system_theme: Option<crate::theme::SystemTheme>,
    store: Option<history::Autosave>,
    reading: Option<Reading>,
    opening: Latest<OpenResult<ReadingIndex>>,
    searches: Searches,
    tab: Tab,
    list_base: usize,
    size: (f32, f32),
    fullscreen: bool,
    scroll: Option<Instant>,
    suspended: bool,
    notice: String,
    feedback: Option<Notice>,
    paper_cycle: background::PaperCycle,
    prefix: Option<JumpKey>,
    dirty: bool,
    last_save: Instant,
    sidebar_save_at: Option<Instant>,
}

impl Default for Desktop {
    fn default() -> Self {
        let monitor = crate::theme::SystemTheme::watch();
        let (history, store, notice) = match Store::load() {
            Ok((h, s)) => (h, s, String::new()),
            Err(e) => (History::default(), None, format!("无法载入记录：{e}")),
        };
        let mut desktop = Self::with_history(history, store, notice);
        desktop.dirty = monitor.apply(&mut desktop.history.preferences);
        desktop.system_theme = Some(monitor);
        desktop
    }
}

impl Desktop {
    pub fn new(wake: impl Fn() + Send + Sync + 'static) -> Self {
        let mut desktop = Self::default();
        desktop.on_wake(wake);
        if let Some(path) = std::env::args_os().nth(1) {
            desktop.dispatch(Action::Open(path.into()));
        }
        desktop
    }

    fn on_wake(&mut self, wake: impl Fn() + Send + Sync + 'static) {
        let wake = Arc::new(wake);
        self.opening.wake = Some(wake.clone());
        self.searches.on_ready(wake.clone());
        if let Some(monitor) = &self.system_theme {
            monitor.on_change(move || wake());
        }
    }

    fn with_history(history: History, store: Option<Store>, notice: String) -> Self {
        Self {
            cache: ViewCache::default(),
            previous_pages: VecDeque::new(),
            clear_pending: false,
            history,
            system_theme: None,
            store: store.map(Store::background),
            notice,
            feedback: None,
            reading: None,
            opening: Latest::default(),
            searches: Searches::default(),
            tab: Tab::Recent,
            list_base: 0,
            size: (620., 540.),
            fullscreen: false,
            scroll: None,
            suspended: false,
            paper_cycle: background::PaperCycle::default(),
            prefix: None,
            dirty: false,
            last_save: Instant::now(),
            sidebar_save_at: None,
        }
    }

    fn open_recent(&mut self, index: usize) {
        if let Some(record) = self.history.recent.get(index) {
            self.start_open(OpenRequest::recent(record));
        }
    }

    fn start_open(&mut self, request: OpenRequest) {
        let previous = self
            .reading
            .as_ref()
            .filter(|_| request.same_file(self.history.current()))
            .map(|r| r.book.text.clone());
        self.opening
            .submit(move || request.run_with_previous(previous, ReadingIndex::new));
    }

    fn finish_open(&mut self, opened: Result<OpenResult<ReadingIndex>, &'static str>) {
        self.cache.recent_files.take();
        let previous = self.history.recent.len();
        let (book, index) =
            match OpenResult::apply(opened, &mut self.history, self.reading.is_some()) {
                Ok(book) => book,
                Err(OpenFailure::KeepReading(e)) => {
                    self.dirty |= previous != self.history.recent.len();
                    self.notice = e;
                    return;
                }
                Err(OpenFailure::Welcome(e)) => {
                    self.replace_reading(None);
                    self.notice = e;
                    return;
                }
            };
        let record = self.history.current();
        let mut reading = Reading {
            index,
            book,
            position: record.position,
            pixels: 0.,
            search: Search::default(),
            pending_match: None,
            anchor: Anchor::Text(record.position),
        };
        let layout = Layout::new(self.size, &self.history.preferences);
        reading.restore(record, &layout, &self.history.preferences);
        self.replace_reading(Some(reading));
        self.notice.clear();
        self.dirty = true;
    }

    fn replace_reading(&mut self, reading: Option<Reading>) {
        self.clear_pending = false;
        self.prefix = None;
        self.scroll = None;
        self.searches.cancel();
        self.tab = if reading.is_some() {
            Tab::Chapters
        } else {
            Tab::Recent
        };
        self.feedback = reading
            .as_ref()
            .map(|r| Notice::chapters(r.book.chapters.len()));
        self.reading = reading;
        self.cache.book_revision += 1;
        self.reveal();
    }

    fn apply_rule(&mut self, rule: String) {
        match RuleChange::prepare(&self.history, self.reading.is_some(), rule) {
            Ok(RuleChange::Unchanged) => {}
            Ok(RuleChange::Default(rule)) => {
                self.history.default_rule = rule;
                self.notice.clear();
                self.dirty = true;
            }
            Ok(RuleChange::Reload(request)) => self.start_open(request),
            Err(e) => self.notice = e.to_string(),
        }
    }

    fn finish_search(&mut self, search: Search, layout: &Layout) {
        let Some(r) = &mut self.reading else { return };
        let clear = search.query.is_empty();
        self.feedback =
            (!clear && !self.searches.busy()).then(|| Notice::results(search.hits.len()));
        if !search.hits.is_empty() {
            self.scroll = None;
        }
        r.search = search;
        r.select_match(0, layout);
        self.tab = match (clear, self.tab) {
            (false, _) => Tab::Matches,
            (true, Tab::Matches) => Tab::Chapters,
            (true, _) => return,
        };
        self.reveal();
    }

    fn current_bookmark(&self) -> Option<usize> {
        let reading = self.reading.as_ref()?;
        let record = self.history.current();
        if record.bookmarks.is_empty() {
            return None;
        }
        let layout = Layout::new(self.size, self.preferences());
        record.bookmark_in_view(
            reading.top_line(&layout),
            reading.anchor.saved_position(reading.position),
        )
    }

    fn selection(&self) -> Option<usize> {
        let reading = self.reading.as_ref()?;
        match self.tab {
            Tab::Chapters => Some(reading.chapter()),
            Tab::Matches => reading.search.active().map(|_| reading.search.selected),
            Tab::Marks => self.current_bookmark(),
            Tab::Recent => self.history.current_is_listed().then_some(0),
        }
    }

    fn count(&self) -> usize {
        if self.tab == Tab::Recent {
            return self.history.recent.len();
        }
        let Some(r) = &self.reading else { return 0 };
        match self.tab {
            Tab::Chapters => r.book.chapters.len(),
            Tab::Marks => self.history.current().bookmarks.len(),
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
            self.open_recent(i);
            return;
        }
        let Some(r) = &mut self.reading else { return };
        match self.tab {
            Tab::Chapters if i == r.chapter() => return,
            Tab::Chapters => r.move_to_row(r.book.chapters[i].offset),
            Tab::Matches => r.select_match(i, layout),
            Tab::Marks => r.place(Anchor::Text(self.history.current().bookmarks[i]), layout),
            Tab::Recent => unreachable!(),
        }
        self.scroll = None;
    }

    pub fn clear_recent_confirmed(&mut self) {
        self.history.clear_recent(self.reading.is_some());
        self.cache.recent_files.take();
        self.clear_pending = false;
        if self.tab == Tab::Recent {
            self.cache.items.take();
            self.cache.items_revision += 1;
        }
        self.dirty = true;
        self.flush();
    }

    pub fn recent(&self) -> &[crate::history::Record] {
        &self.history.recent
    }

    pub fn delete_bookmark(&mut self, row: usize, items_revision: u64) {
        if self.cache.items_revision == items_revision {
            self.dispatch(Action::DeleteMarkAt(row));
        }
    }

    pub fn report_visible(&self, revision: u64, end: usize) {
        if revision == self.cache.body_revision && self.cache.page.get().is_some() {
            self.cache.visible.report(end);
        }
    }

    pub fn report_rows(&mut self, revision: u64, last_top: f32, mut rows: Vec<(usize, f64)>) {
        let Some(page) = self.cache.page.get_mut() else {
            return;
        };
        if revision != self.cache.body_revision {
            return;
        }
        let mut previous = (0, 0.);
        rows.retain_mut(|(offset, top)| {
            if *offset <= previous.0
                || *offset >= page.body.len()
                || !page.body.is_char_boundary(*offset)
                || !top.is_finite()
                || *top <= previous.1
            {
                return false;
            }
            previous = (*offset, *top);
            *offset = page.source(*offset);
            true
        });
        page.rows = rows;
        page.covers_scroll = page
            .rows
            .first()
            .is_some_and(|&(_, step)| f64::from(last_top) >= f64::from(self.size.1) + step);
    }

    /// Native text widgets can refine the row estimate after laying out the page.
    /// Qt aligns the top of the matching line with the middle of the viewport.
    pub fn report_match(&mut self, revision: u64, top: i32, height: i32) {
        if revision == self.cache.body_revision && height > 0 {
            let delta = top as f32 - height as f32 * 0.5;
            self.cache.match_scroll =
                (delta > 0. && delta < self.preferences().line_height()).then_some(delta);
        }
    }

    fn visible_end(&self) -> Option<usize> {
        let r = self.reading.as_ref()?;
        let page = self.cache.page.get()?;
        if page.start != r.position {
            return None;
        }
        let end = self.cache.visible.end(&page.body)?;
        Some(page.source(end + usize::from(page.body[end..].starts_with('\n'))))
    }

    // A paused page still needs the extra row exposed by its partial scroll.
    fn needs_scroll_tail(&self) -> bool {
        self.scroll.is_some() || self.reading.as_ref().is_some_and(|r| r.pixels > 0.)
    }

    /// Native and web bridges can receive a click after its button was disabled.
    pub fn activate_tool(&mut self, tool: crate::toolbar::Tool) {
        let has_matches = self
            .reading
            .as_ref()
            .is_some_and(|r| !r.search.hits.is_empty());
        if tool.enabled(
            self.reading.is_some(),
            self.history.preferences.dynamic,
            has_matches,
        ) && let Some(action) = tool.action()
        {
            self.dispatch(action);
        }
    }

    pub fn set_suspended(&mut self, suspended: bool) {
        if self.suspended == suspended {
            return;
        }
        self.suspended = suspended;
        if suspended {
            self.flush();
        } else if let Some(last) = &mut self.scroll {
            *last = Instant::now();
        }
    }

    pub fn dispatch(&mut self, action: Action) {
        use Action::*;
        let action = match action {
            Lines(0) => return,
            ScrollPixels(dy) if dy == 0. || !dy.is_finite() => return,
            Search(query) if !query.is_empty() => {
                match (self.searches.awaiting_first_batch(), &self.reading) {
                    (Some(pending), _) if pending == query => return,
                    (None, Some(r)) if r.search.query == query => {
                        if r.search.hits.is_empty() {
                            self.feedback = Some(Notice::results(0));
                            return;
                        }
                        NextMatch(false)
                    }
                    _ => Search(query),
                }
            }
            CancelClearRecent => {
                self.clear_pending = false;
                return;
            }
            DropFile(path) => match crate::commands::dropped_file(path) {
                Ok(path) => Open(path),
                Err(warning) => {
                    self.feedback = Some(warning);
                    return;
                }
            },
            other => other,
        };
        self.feedback
            .take_if(|notice| Instant::now() >= notice.until);
        let before = self.history.preferences.clone();
        if let Some(monitor) = &self.system_theme {
            self.dirty |= monitor.apply(&mut self.history.preferences);
        }
        let size = self.size;
        let had_scroll_tail = self.needs_scroll_tail();
        let turn = action.page_turn();
        if matches!(
            action,
            Page(_) | Lines(_) | ScrollPixels(_) | Scroll { .. } | Home | End | Jump(_)
        ) {
            self.scroll = None;
        }
        let previous_pixels = self.reading.as_ref().map(|r| r.pixels);
        let page_start = match (turn, &self.reading) {
            (Some((unit, false)), Some(r)) => Some(PageStart {
                unit,
                row: r.position,
                saved_position: r.anchor.saved_position(r.position),
                pixels: r.pixels,
            }),
            _ => None,
        };
        let mut layout = Layout::new(self.size, &before);
        let prev_list = (self.tab, self.list_base);
        let prev_position = self
            .reading
            .as_ref()
            .map(|r| (r.position, r.search.active()));
        if matches!(action, Tick | Resize { .. })
            && let Some((start, pixels)) = self.reflow_target()
            && let Some(r) = &mut self.reading
        {
            r.position = start;
            r.pixels = f64::from(pixels);
        }
        let mut new_book = false;
        let mut new_search = matches!(action, Search(_));
        if matches!(action, Tick) {
            if let Some(result) = self.opening.poll() {
                self.finish_open(result);
                new_book = true;
            }
            let extending = self.searches.showing_first_batch();
            if let Some(r) = &mut self.reading
                && let Some(result) = self.searches.poll(&r.book)
            {
                match result {
                    Ok(search) if extending => {
                        let count = search.hits.len();
                        r.search.hits = search.hits;
                        if let Some(next) = r.pending_match.take() {
                            r.select_match(next.rem_euclid(count as isize) as usize, &layout);
                            self.reveal();
                        }
                        self.feedback = Some(Notice::results(count));
                        new_search = true;
                    }
                    Ok(search) => {
                        self.finish_search(search, &layout);
                        new_search = true;
                    }
                    Err(error) => self.notice = error.into(),
                }
            }
        }
        let list_changed = new_book
            || new_search
            || (self.tab == crate::Tab::Marks
                && matches!(
                    action,
                    ToggleMark | ToggleMarkAt { .. } | DeleteMark | DeleteMarkAt(_) | UndoBookmark
                ));
        if !matches!(action, ClearRecent | Tick | Resize { .. } | SidebarWidth(_)) {
            self.clear_pending = false;
        }
        let prefs = &mut self.history.preferences;
        let changed_book = new_book
            || matches!(
                action,
                Open(_)
                    | OpenRecent(_)
                    | Item(_)
                    | ToggleMark
                    | ToggleMarkAt { .. }
                    | DeleteMark
                    | DeleteMarkAt(_)
                    | UndoBookmark
                    | ClearRecent
            );
        match action {
            UndoBookmark => {
                if self.reading.is_none() || !self.history.undo_bookmark() {
                    return;
                }
                self.feedback = Some(Notice::restored_bookmark());
                self.dirty = true;
            }
            Open(path) => self.start_open(OpenRequest::new(&self.history, path)),
            OpenRecent(index) => self.open_recent(index),
            Rule(rule) => return self.apply_rule(rule),
            Search(query) => {
                if let Some(r) = &self.reading
                    && let Some(search) = self.searches.find(&r.book, &query)
                {
                    self.finish_search(search, &layout);
                }
            }
            Tab(tab) if self.reading.is_some() => {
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
            ToggleSidebar if self.reading.is_some() => {
                prefs.sidebar = !prefs.sidebar;
                if prefs.sidebar && self.tab == crate::Tab::Chapters {
                    self.reveal();
                }
            }
            SidebarWidth(width) if width.is_finite() => {
                prefs.sidebar_width = width.max(history::MIN_SIDEBAR_WIDTH)
            }
            FontFamily(name) => prefs.font_family = name,
            Font(n) => prefs.font_size = history::FONT_SIZE.adjust(prefs.font_size, n),
            Spacing(n) => prefs.line_spacing = history::LINE_SPACING.adjust(prefs.line_spacing, n),
            LetterSpacing(n) => {
                prefs.letter_spacing = history::LETTER_SPACING.adjust(prefs.letter_spacing, n)
            }
            Width(n) => prefs.adjust_width(n),
            Speed(n) => prefs.adjust_speed(n),
            Background if !prefs.dynamic => {
                prefs.set_background((prefs.background() + 1) % background::PAPERS.len());
                self.feedback = Some(Notice::background(prefs.background()));
            }
            Theme => {
                prefs.cycle_theme();
                self.feedback = Some(Notice::theme(prefs.theme));
            }
            Dynamic => self.paper_cycle.toggle(prefs),
            Fullscreen => self.fullscreen = !self.fullscreen,
            Resize { width, height } => {
                self.size = (
                    width.clamp(32., history::MAX_VIEWPORT),
                    height.clamp(32., history::MAX_VIEWPORT),
                )
            }
            ClearRecent if self.clear_count() > 0 => {
                if self.clear_pending {
                    self.clear_recent_confirmed();
                } else {
                    self.clear_pending = true;
                }
                return;
            }
            _ => self.read_action(action),
        }
        let lines_changed = size.0 != self.size.0
            || before.font_family != self.history.preferences.font_family
            || before.font_size != self.history.preferences.font_size
            || before.letter_spacing != self.history.preferences.letter_spacing
            || before.line_spacing != self.history.preferences.line_spacing
            || before.fixed_width != self.history.preferences.fixed_width;
        let reflow = lines_changed || size.1 != self.size.1;
        if let Some(r) = &mut self.reading {
            let record = self.history.current();
            let prefs = &self.history.preferences;
            // A height change alone keeps native line starts and partial rows intact.
            if lines_changed || (reflow && !matches!(r.anchor, Anchor::Text(_))) {
                let new_layout = Layout::new(self.size, prefs);
                if size.0 != self.size.0
                    && r.anchor == Anchor::Text(record.position)
                    && record.line.is_some()
                {
                    r.restore(record, &new_layout, prefs);
                } else if layout != new_layout {
                    r.place(r.anchor, &new_layout);
                } else {
                    r.pixels = 0.;
                }
                layout = new_layout;
            }
            let position = r.anchor.saved_position(r.position);
            if position != record.position
                || (!new_book && !reflow && previous_pixels != Some(r.pixels))
            {
                let record = self.history.current_mut();
                record.position = position;
                record.line = (r.position == position && (position != 0 || r.pixels != 0.))
                    .then_some(history::SavedLine {
                        columns: layout.columns,
                        pixels: r.pixels,
                    });
                self.dirty = true;
            }
        }
        if list_changed || prev_list != (self.tab, self.list_base) {
            self.cache.items.take();
            self.cache.items_revision += 1;
        }
        let moved = prev_position
            != self
                .reading
                .as_ref()
                .map(|r| (r.position, r.search.active()));
        let scrolled = previous_pixels != self.reading.as_ref().map(|r| r.pixels);
        if new_book || reflow || (turn.is_none() && (moved || scrolled)) {
            self.previous_pages.clear();
        } else if (moved || scrolled)
            && let Some(start) = page_start
        {
            if self.previous_pages.len() == 512 {
                self.previous_pages.pop_front();
            }
            self.previous_pages.push_back(start);
        }
        let tail_changed = had_scroll_tail != self.needs_scroll_tail()
            && !self.cache.page.get().is_some_and(|page| page.covers_scroll);
        if new_book || reflow || moved || new_search || tail_changed {
            self.cache.page.take();
            self.cache.visible = crate::VisiblePage::default();
            self.cache.match_scroll = None;
            self.cache.body_revision += 1;
        }
        self.dirty |= before != self.history.preferences;
        if self.store.is_some() && before.sidebar_width != self.history.preferences.sidebar_width {
            self.sidebar_save_at = Some(Instant::now() + history::SIDEBAR_SAVE_DELAY);
        }
        let due = match self.sidebar_save_at {
            Some(deadline) => Instant::now() >= deadline,
            None => self.last_save.elapsed().as_secs() >= 2,
        };
        if let Some(store) = &mut self.store {
            let requested = (changed_book || due) && self.dirty;
            if requested {
                self.sidebar_save_at = None;
                self.last_save = Instant::now();
                self.dirty = false;
            }
            if let Err(e) = store.update(&self.history, requested) {
                self.notice = format!("保存记录失败：{e}");
            }
        }
    }

    fn read_action(&mut self, action: Action) {
        use Action::*;
        let visible_end = self.visible_end();
        let Some(r) = &mut self.reading else { return };
        let prefs = &self.history.preferences;
        let layout = Layout::new(self.size, prefs);
        let rows = self
            .cache
            .page
            .get()
            .filter(|page| page.start == r.position)
            .map_or(&[][..], |page| page.rows.as_slice());
        let sidebar = prefs.sidebar;
        let text = &r.book.text;
        let marks = self.history.current().bookmarks.len();
        let follow_selection = match self.tab {
            crate::Tab::Chapters => {
                r.book.chapters.len() > LIST_SIZE
                    && (self.list_base..self.list_base + LIST_SIZE).contains(&r.chapter())
            }
            crate::Tab::Marks => !matches!(action, DeleteMarkAt(_)),
            crate::Tab::Matches => matches!(action, NextMatch(_)),
            crate::Tab::Recent => false,
        };
        let mut lines = 0;
        let mut pixels = 0.;
        if let Some((unit, true)) = action.page_turn()
            && let Some(start) = self.previous_pages.pop_back()
        {
            if start.unit == unit {
                r.position = start.row;
                r.pixels = start.pixels;
                r.anchor = Anchor::Text(start.saved_position);
                if follow_selection {
                    self.reveal();
                }
                return;
            }
            self.previous_pages.clear();
        }
        match action {
            Chapter(n) => {
                if let Some(i) =
                    crate::commands::chapter_target(r.chapter(), n as isize, r.book.chapters.len())
                {
                    self.scroll = None;
                    r.move_to_row(r.book.chapters[i].offset);
                }
            }
            Page(1) => {
                let end = visible_end.unwrap_or_else(|| r.page_end(&layout));
                if end < text.len() {
                    r.move_to_row(end);
                }
            }
            Page(-1) => r.move_to_row(r.lines(&layout).backward(r.position, layout.rows)),
            Page(n) => lines = n.saturating_mul(layout.rows as i32),
            Lines(n) => lines = n,
            ScrollPixels(dy) => {
                let height = f64::from(self.size.1).max(0.);
                pixels = dy.clamp(-height, height);
            }
            Scroll { unit, backwards } => {
                let distance = match unit {
                    ScrollUnit::Line => prefs.line_height(),
                    ScrollUnit::HalfPage => self.size.1 * 0.5,
                    ScrollUnit::Page => self.size.1,
                };
                let distance = f64::from(distance.round());
                pixels = if backwards { -distance } else { distance };
            }
            Home => r.move_to_row(0),
            End | Jump(1.) => r.place(Anchor::End, &layout),
            Jump(f) => {
                let target = r.book.offset_at(f);
                r.place(Anchor::Text(target), &layout);
            }
            NextMatch(back) => {
                if !r.search.hits.is_empty() {
                    self.scroll = None;
                    r.step_match(back, self.searches.showing_first_batch(), &layout);
                }
            }
            ToggleMark => {
                self.history.toggle_bookmark(r.top_line(&layout));
                self.dirty = true;
            }
            ToggleMarkAt { line, revision } => {
                if revision != self.cache.body_revision || line.start > line.end {
                    return;
                }
                let Some(page) = self.cache.page.get() else {
                    return;
                };
                let Some(row) = page.body.get(line.clone()) else {
                    return;
                };
                if row.is_empty() || row.contains('\n') {
                    return;
                }
                self.history
                    .toggle_bookmark(page.source(line.start)..page.source(line.end));
                self.dirty = true;
            }
            DeleteMarkAt(row) if self.tab == crate::Tab::Marks && sidebar => {
                if row >= LIST_SIZE || self.list_base + row >= marks {
                    return;
                }
                self.history.remove_bookmark(self.list_base + row);
                if marks == self.list_base + 1 {
                    self.list_base = self.list_base.saturating_sub(LIST_SIZE);
                }
                self.dirty = true;
            }
            DeleteMark if self.tab == crate::Tab::Marks && sidebar => {
                let record = self.history.current();
                let Some(i) = record
                    .bookmark_in_view(r.top_line(&layout), r.anchor.saved_position(r.position))
                else {
                    return;
                };
                if !(self.list_base..self.list_base + LIST_SIZE).contains(&i) {
                    return;
                }
                self.history.remove_bookmark(i);
                self.dirty = true;
            }
            Auto => {
                self.scroll = if self.scroll.is_some()
                    || visible_end.unwrap_or_else(|| r.page_end(&layout)) == text.len()
                {
                    None
                } else {
                    Some(Instant::now())
                };
                return;
            }
            Tick if !self.suspended => {
                let Some(last) = &mut self.scroll else { return };
                let end = visible_end.unwrap_or_else(|| r.page_end(&layout));
                if end == text.len() {
                    self.scroll = None;
                    return;
                }
                let now = Instant::now();
                let elapsed = now.duration_since(*last);
                *last = now;
                // The slowest regular timer fires once a second. A missed full
                // interval can mean the process slept without a window event.
                if elapsed.as_secs() >= 2 {
                    return;
                }
                r.pixels += elapsed.as_secs_f64().min(1.) * f64::from(prefs.speed);
                let before = r.position;
                r.scroll_rows(&layout, prefs, end, rows);
                if r.position == before {
                    return;
                }
            }
            _ => return,
        }
        let count = self.history.current().bookmarks.len();
        if count != marks {
            self.feedback = Some(Notice::bookmark(count > marks));
        }
        if pixels != 0. {
            let prefs = &self.history.preferences;
            let end = visible_end.unwrap_or_else(|| r.page_end(&layout));
            if pixels > 0. && end == r.book.text.len() {
                return;
            }
            r.anchor = Anchor::Text(r.position);
            r.pixels += pixels;
            r.scroll_rows(&layout, prefs, end, if pixels > 0. { rows } else { &[] });
            // Native wrapping can reach the first unread line before the
            // estimated pixel distance is exhausted. Keep that line visible.
            if pixels > 0.
                && visible_end == Some(r.position)
                && r.pixels >= f64::from(prefs.line_height())
            {
                r.pixels = 0.;
            }
        } else if lines != 0 {
            let len = r.book.text.len();
            let n = lines.unsigned_abs().min(1000) as usize;
            if lines < 0 {
                r.move_to_row(r.lines(&layout).backward(r.position, n));
            } else {
                let end = visible_end.unwrap_or_else(|| r.page_end(&layout));
                if end == len {
                    self.scroll = None;
                    return;
                }
                let next = rows
                    .get(n - 1)
                    .map_or_else(|| r.lines(&layout).forward(r.position, n), |&(at, _)| at)
                    .min(end);
                if next < len {
                    r.move_to_row(next);
                } else {
                    r.place(Anchor::End, &layout);
                }
            }
        }
        if follow_selection {
            self.reveal();
        }
    }

    /// Window chrome needed to measure the reading area before building a page.
    pub fn sidebar_visible(&self) -> bool {
        if self.reading.is_some() {
            self.history.preferences.sidebar
        } else {
            !self.history.recent.is_empty()
        }
    }

    pub fn preferences(&self) -> &crate::history::Preferences {
        &self.history.preferences
    }

    pub fn query(&self) -> &str {
        self.reading.as_ref().map_or("", |r| &r.search.query)
    }

    pub fn needs_reflow(&self) -> bool {
        self.reflow_target().is_some()
    }

    fn reflow_target(&self) -> Option<(usize, f32)> {
        let r = self.reading.as_ref()?;
        let end = self.visible_end()?;
        match r.anchor {
            Anchor::Match(at) => {
                if r.pixels == 0.
                    && self.scroll.is_none()
                    && let Some(delta) = self.cache.match_scroll
                {
                    return Some((r.position, delta));
                }
                (at > r.position && at + r.search.query.len() > end).then_some((at, 0.))
            }
            Anchor::End if end < r.book.text.len() => Some((end, 0.)),
            _ => None,
        }
    }

    fn pending_work(&self) -> bool {
        self.opening.busy() || self.searches.busy() || self.needs_reflow() || self.saving()
    }

    fn saving(&self) -> bool {
        self.store.as_ref().is_some_and(history::Autosave::busy)
    }

    pub fn busy(&self) -> bool {
        self.pending_work() || self.timer_pending()
    }

    pub fn needs_timer(&self) -> bool {
        // 自动滚动的下一帧会检查保存结果，另开短轮询会重置慢速滚动的计时。
        self.timer_pending()
            || self.needs_reflow()
            || ((self.scroll.is_none() || self.suspended) && self.saving())
    }

    fn timer_pending(&self) -> bool {
        self.feedback.is_some()
            || self.sidebar_save_at.is_some()
            || self
                .system_theme
                .as_ref()
                .is_some_and(crate::theme::SystemTheme::pending)
    }

    pub fn fullscreen(&self) -> bool {
        self.fullscreen
    }

    pub fn tab(&self) -> Tab {
        self.tab
    }

    fn clear_count(&self) -> usize {
        self.history.recent.len()
    }

    fn list_items(&self, end: usize) -> &SidebarItems {
        self.cache.items.get_or_init(|| {
            let (labels, hints) = (self.list_base..end)
                .map(|i| {
                    if self.tab == Tab::Recent {
                        let record = &self.history.recent[i];
                        return (
                            record.display_name().to_owned(),
                            record.path().display().to_string(),
                        );
                    }
                    let r = self.reading.as_ref().unwrap();
                    match self.tab {
                        Tab::Chapters => {
                            let title = r.book.chapters[i].label().to_owned();
                            (title.clone(), title)
                        }
                        Tab::Marks => {
                            let offset = self.history.current().bookmarks[i];
                            let label = r.book.bookmark_label(offset);
                            let hint = format!("{label}\n进度: {:.2}%", r.book.percent(offset));
                            (label, hint)
                        }
                        Tab::Matches => {
                            let offset = r.search.hits.get(i).unwrap();
                            let title = r.book.chapters[r.book.chapter_at(offset)].label();
                            let label = excerpt(&r.book.text, offset);
                            let hint = format!("{title}\n{label}");
                            (label, hint)
                        }
                        Tab::Recent => unreachable!(),
                    }
                })
                .unzip();
            SidebarItems {
                labels: Arc::new(labels),
                hints: Arc::new(hints),
            }
        })
    }

    pub fn screen(&self) -> Screen {
        let prefs = &self.history.preferences;
        let (paper, ink) = self.paper_cycle.colors(prefs);
        let end = (self.list_base + LIST_SIZE).min(self.count());
        let colors = background::highlights(prefs, paper);
        let items = self.list_items(end);
        let mut screen = Screen {
            title: crate::APPLICATION_TITLE.into(),
            body: Arc::default(),
            visible: self.cache.visible.clone(),
            indent: false,
            headings: Arc::default(),
            status: "就绪".into(),
            chapter_label: "就绪".into(),
            progress_label: "进度: --%".into(),
            search_label: String::new(),
            search_feedback: false,
            items: items.labels.clone(),
            item_hints: items.hints.clone(),
            empty_hint: match self.tab {
                Tab::Marks if end == 0 => crate::commands::EMPTY_BOOKMARKS,
                Tab::Matches if end == 0 => crate::commands::EMPTY_MATCHES,
                _ => "",
            },
            items_revision: self.cache.items_revision,
            body_revision: self.cache.body_revision,
            book_revision: self.cache.book_revision,
            can_prev_group: self.list_base > 0,
            can_next_group: end < self.count(),
            recent_files: self
                .cache
                .recent_files
                .get_or_init(|| {
                    Arc::new(
                        self.history
                            .recent
                            .iter()
                            .map(|record| crate::RecentFile {
                                name: record.display_name().to_owned(),
                                path: record.path().display().to_string(),
                            })
                            .collect(),
                    )
                })
                .clone(),
            clear_count: self.clear_count(),
            clear_pending: self.clear_pending,
            match_bg: colors.background,
            match_fg: colors.foreground,
            match_tint: colors.tint,
            active_hit: None,
            marked: false,
            bookmarks: Vec::new(),
            busy: self.busy(),
            selected: self
                .selection()
                .filter(|i| (self.list_base..end).contains(i))
                .map(|i| i - self.list_base),
            tab: self.tab,
            sidebar: self.sidebar_visible(),
            sidebar_width: prefs.sidebar_width,
            font_family: prefs.font_family.clone(),
            font_size: prefs.font_size,
            line_spacing: prefs.line_spacing,
            letter_spacing: prefs.letter_spacing,
            width: prefs.column_width(),
            paper,
            ink,
            heading_ink: background::heading_ink(prefs),
            theme: prefs.theme,
            fullscreen: self.fullscreen,
            scrolling: self.scroll.is_some(),
            scroll_y: self.reading.as_ref().map_or(0., |r| r.pixels as f32),
            dynamic: prefs.dynamic,
            query: String::new(),
            has_matches: false,
            rule: book::editor_rule(&self.history.default_rule).to_owned(),
            progress: 0.,
            loaded: self.reading.is_some(),
            highlights: Arc::default(),
        };
        if let Some(r) = &self.reading {
            let record = self.history.current();
            let text = &r.book.text;
            let chapter = r.chapter();
            screen.title = record.book_title().to_owned();
            screen.query = r.search.query.clone();
            screen.has_matches = !r.search.hits.is_empty();
            screen.marked = self.current_bookmark().is_some();
            let page = self.cache.page.get_or_init(|| {
                let layout = Layout::new(self.size, prefs);
                let end = r.page_end(&layout);
                let stop = if self.needs_scroll_tail() && end < text.len() {
                    r.lines(&layout).forward(end, 1)
                } else {
                    end
                };
                Page::new(r, stop, end == text.len())
            });
            let stop = page.stop;
            screen.headings.clone_from(&page.headings);
            screen.indent = page.indent;
            let from = record.bookmarks.partition_point(|&at| at < r.position);
            let to = record.bookmarks.partition_point(|&at| at < stop);
            screen.bookmarks.extend(
                record.bookmarks[from..to]
                    .iter()
                    .map(|&at| page.display(at)),
            );
            screen.highlights.clone_from(&page.highlights);
            screen.active_hit = page.active_hit;
            screen.body.clone_from(&page.body);
            let percent = r.book.percent(r.position);
            screen.chapter_label = r.book.chapters[chapter].label().to_owned();
            screen.progress_label = format!("进度: {percent:.2}%");
            screen.progress =
                if page.at_end && self.visible_end().is_none_or(|end| end == text.len()) {
                    1.
                } else {
                    (percent / 100.) as f32
                };
            screen.status = format!(
                "{:.2}%   {}   第 {} / {} 章",
                percent,
                r.book.encoding,
                chapter + 1,
                r.book.chapters.len()
            );
            if screen.has_matches {
                screen.status.push_str("   搜索 ");
                screen.search_label = if self.searches.showing_first_batch() {
                    format!("{} / …", r.search.selected + 1)
                } else {
                    r.search.position_label()
                };
                screen.status.push_str(&screen.search_label);
            }
            screen.status.push_str("  ");
            screen.status.push_str(&screen.chapter_label);
        }
        if self.opening.busy() {
            screen.status = "正在读取…".into();
        } else if self.searches.busy() {
            screen.status = "正在查找…".into();
        } else if !self.notice.is_empty() {
            screen.status.clone_from(&self.notice);
        }
        if self.opening.busy() || self.searches.busy() || !self.notice.is_empty() {
            screen.chapter_label.clone_from(&screen.status);
        } else if let Some(feedback) = &self.feedback {
            screen.search_feedback = feedback.search;
            screen.chapter_label.clone_from(&feedback.text);
            screen.status.push_str("   ");
            screen.status.push_str(&feedback.text);
        }
        if self.store.is_none() {
            screen.chapter_label.push_str("   阅读记录只读");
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
        if self.reading.is_some() {
            let jump = match (key, ctrl || shift) {
                ("g", false) => Some(JumpKey::BookStart),
                ("[", false) => Some(JumpKey::PreviousChapter),
                ("]", false) => Some(JumpKey::NextChapter),
                _ => None,
            };
            match JumpSequence::press(&mut self.prefix, jump) {
                JumpSequence::Pass => {}
                JumpSequence::Consumed => return true,
                JumpSequence::Complete(jump) => {
                    self.dispatch(match jump {
                        JumpKey::BookStart => Home,
                        JumpKey::PreviousChapter => Chapter(-1),
                        JumpKey::NextChapter => Chapter(1),
                    });
                    return true;
                }
            }
        }
        if shift && (ctrl || !matches!(key, "n" | "g")) {
            return false;
        }
        let action = match (key, ctrl) {
            ("p", true) | ("f11", false) => Fullscreen,
            ("t", true) => Theme,
            ("z", true) if self.reading.is_some() && self.history.can_undo_bookmark() => {
                UndoBookmark
            }
            ("d" | "u", true) => Scroll {
                unit: ScrollUnit::HalfPage,
                backwards: key == "u",
            },
            ("f" | "b", true) => Scroll {
                unit: ScrollUnit::Page,
                backwards: key == "b",
            },
            ("j" | "k", false) => Scroll {
                unit: ScrollUnit::Line,
                backwards: key == "k",
            },
            ("down", false) => Lines(1),
            ("up", false) => Lines(-1),
            ("pagedown" | " ", false) => Page(1),
            ("pageup", false) => Page(-1),
            ("home", false) => Home,
            ("end", false) => End,
            ("g", false) if shift => End,
            ("m", false) => ToggleMark,
            ("'", false) => Tab(crate::Tab::Marks),
            ("n", false) => NextMatch(shift),
            ("f5", false) => Auto,
            ("escape", false) if self.fullscreen => Fullscreen,
            _ => return false,
        };
        self.dispatch(action);
        true
    }

    pub fn flush(&mut self) {
        if let Some(store) = &mut self.store {
            match store.flush(&self.history, self.dirty) {
                Ok(()) => self.dirty = false,
                Err(e) => self.notice = format!("保存记录失败：{e}"),
            }
        }
        self.sidebar_save_at = None;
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
