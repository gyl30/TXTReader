mod chrome;
mod controls;
mod panels;
mod toolbar;
#[cfg(all(feature = "tray", target_os = "linux"))]
mod tray;

use std::{
    path::PathBuf,
    time::{Duration, Instant},
};

use eframe::egui::{self, CentralPanel, Ui, ViewportCommand};
use encoding_rs::Encoding;

use crate::{
    appearance,
    history::{Autosave, History, Store},
    reader::Reader,
    viewport::{MenuAction, Viewport},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
enum Tab {
    #[default]
    Chapters,
    Marks,
    Matches,
}

#[cfg(test)]
use crate::book::Book;
use txtreader_core::{
    commands::{JumpKey, Notice},
    jobs::{Latest, OpenFailure, OpenRequest, OpenResult, RuleChange, Searches},
};

#[derive(Default)]
pub struct App {
    history: History,
    system_theme: Option<txtreader_core::theme::SystemTheme>,
    paper_cycle: txtreader_core::background::PaperCycle,
    #[cfg(all(feature = "tray", target_os = "linux"))]
    tray: Option<tray::Tray>,
    icon: Option<egui::TextureHandle>,
    reader: Option<Reader>,
    opening: Latest<OpenResult<Viewport>>,
    searches: Searches,
    tab: Tab,
    reveal: bool,
    reveal_after_layout: bool,
    input: String,
    font_picker: toolbar::FontPicker,
    focus_search: bool,
    search_open: bool,
    search_group: usize,
    confirm_clear: bool,
    rule_edit: Option<String>,
    fullscreen: bool,
    prefix: Option<JumpKey>,
    notice: Option<String>,
    feedback: Option<Notice>,
    store: Option<Autosave>,
    save_at: Option<Instant>,
}

impl App {
    pub fn new(ctx: &egui::Context, path: Option<PathBuf>) -> Self {
        let (mut history, store, notice) = match Store::load() {
            Ok((history, Some(store))) => (history, Some(store), None),
            Ok((history, None)) => (
                history,
                None,
                Some("另一个窗口正在管理阅读记录，本窗口只读。".into()),
            ),
            Err(err) => (
                History::default(),
                None,
                Some(format!("无法载入阅读记录，本次暂停保存。{err}")),
            ),
        };
        let monitor = txtreader_core::theme::SystemTheme::watch();
        let changed = monitor.apply(&mut history.preferences);
        let repaint = ctx.clone();
        monitor.on_change(move || repaint.request_repaint());
        appearance::install_fonts(ctx, &history.preferences.font_family);
        let icon = Some(appearance::theme(ctx, history.preferences.theme));
        let mut app = Self {
            #[cfg(all(feature = "tray", target_os = "linux"))]
            tray: tray::Tray::new(ctx, history.preferences.theme),
            icon,
            system_theme: Some(monitor),
            history,
            store: store.map(Store::background),
            notice,
            ..Self::default()
        };
        if changed {
            app.changed();
        }
        if let Some(path) = path {
            app.open(ctx, path);
        }
        app
    }

    fn choose(&mut self, ctx: &egui::Context) {
        if let Some(path) = rfd::FileDialog::new()
            .set_title("打开小说")
            .add_filter("文本文件", &["txt"])
            .pick_file()
        {
            self.open(ctx, path);
        }
    }

    fn open(&mut self, ctx: &egui::Context, path: PathBuf) {
        let request = OpenRequest::new(&self.history, path);
        self.start_open(ctx, request);
    }

    fn load(&mut self, ctx: &egui::Context, path: PathBuf, encoding: Option<&'static Encoding>) {
        let request = OpenRequest::new(&self.history, path).redecode(encoding);
        self.start_open(ctx, request);
    }

    fn start_open(&mut self, ctx: &egui::Context, request: OpenRequest) {
        self.opening
            .submit(move || request.run(|text| Viewport::new(text, 0)));
        ctx.request_repaint();
    }

    fn finish_open(&mut self, ctx: &egui::Context) {
        if self.opening.busy() || self.searches.busy() {
            ctx.request_repaint_after(Duration::from_millis(20));
        }
        if let Some(reader) = &self.reader
            && let Some(result) = self.searches.poll(&reader.book)
        {
            match result {
                Ok(search) => self.show_results(search),
                Err(err) => self.notice = Some(err.into()),
            }
        }
        let Some(result) = self.opening.poll() else {
            return;
        };
        let previous = self.history.recent.len();
        let result = OpenResult::apply(result, &mut self.history, self.reader.is_some());
        let (title, error) = match result {
            Ok((book, view)) => {
                let record = self.history.current();
                self.reader = Some(Reader::restore(book, view, record.position));
                let title = record.book_title().to_owned();
                self.changed();
                (title, None)
            }
            Err(OpenFailure::Welcome(err)) => {
                self.reader = None;
                (txtreader_core::APPLICATION_TITLE.into(), Some(err))
            }
            Err(OpenFailure::KeepReading(err)) => {
                self.notice = Some(err);
                if self.history.recent.len() != previous {
                    self.changed();
                }
                return;
            }
        };
        ctx.send_viewport_cmd(ViewportCommand::Title(title));
        ctx.memory_mut(|m| m.stop_text_input());
        self.confirm_clear = false;
        self.rule_edit = None;
        self.prefix = None;
        self.chapters_loaded();
        if error.is_some() {
            self.notice = error;
        }
    }

    fn chapters_loaded(&mut self) {
        self.searches = Searches::default();
        self.input.clear();
        self.search_open = false;
        self.focus_search = false;
        self.search_group = 0;
        self.tab = Tab::Chapters;
        self.reveal = true;
        if self.store.is_some() {
            self.notice = None;
        }
        self.feedback = self
            .reader
            .as_ref()
            .map(|r| Notice::chapters(r.book.chapters.len()));
    }

    fn changed(&mut self) {
        if self.store.is_some() {
            self.save_at
                .get_or_insert_with(|| Instant::now() + Duration::from_secs(2));
        }
    }

    fn flush(&mut self) {
        if let Some(store) = &mut self.store
            && let Err(err) = store.flush(&self.history, self.save_at.take().is_some())
        {
            self.notice = Some(format!("保存阅读记录失败：{err}"));
        }
    }

    fn show_bookmarks(&mut self) {
        self.reveal_after_layout = !self.history.preferences.sidebar;
        self.history.preferences.sidebar = true;
        self.tab = Tab::Marks;
        self.reveal = true;
    }

    fn toggle_mark(&mut self, line: std::ops::Range<usize>) {
        let record = self.history.current_mut();
        let count = record.bookmarks.len();
        record.toggle_bookmark(line);
        self.feedback = Some(Notice::bookmark(record.bookmarks.len() > count));
        self.changed();
    }

    fn content(&mut self, ui: &mut Ui) {
        let Some(reader) = &mut self.reader else {
            return;
        };
        let prefs = &self.history.preferences;
        if reader.scrolling {
            let elapsed = ui.input(|i| i.stable_dt.min(0.1));
            reader.view.scroll(prefs.speed * elapsed);
            ui.ctx().request_repaint();
        }
        let action = reader.view.show(
            ui,
            &reader.book.text,
            &reader.book.chapters,
            prefs,
            &reader.search,
            &self.history.current().bookmarks,
        );
        if reader.view.at_end() {
            reader.scrolling = false;
        }
        let pos = reader.view.position();
        if pos != self.history.current().position {
            self.history.current_mut().position = pos;
            self.changed();
        }
        match action {
            Some(MenuAction::ToggleBookmark(line)) => self.toggle_mark(line),
            Some(MenuAction::ShowBookmarks) => self.show_bookmarks(),
            None => {}
        }
    }

    fn frame(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        #[cfg(all(feature = "tray", target_os = "linux"))]
        if ctx.input(|i| i.viewport().close_requested())
            && self.tray.as_ref().is_some_and(|tray| tray.hide(&ctx))
        {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
        }
        self.finish_open(&ctx);
        let before = self.history.preferences.clone();
        if let Some(monitor) = &self.system_theme {
            monitor.apply(&mut self.history.preferences);
        }
        if let Some(path) = ctx.input(|i| i.raw.dropped_files.first()?.path.clone()) {
            match txtreader_core::commands::dropped_file(path) {
                Ok(path) => self.open(&ctx, path),
                Err(warning) => self.notice = Some(warning.text),
            }
        }
        self.shortcuts(&ctx);
        let prefs = &self.history.preferences;
        if prefs.theme == txtreader_core::theme::Theme::Light {
            let (paper, ink) = self.paper_cycle.colors(prefs);
            let p = prefs.theme.reader_palette(paper, ink);
            let v = ui.visuals_mut();
            v.panel_fill = appearance::rgb(p.window);
            v.override_text_color = Some(appearance::rgb(p.text));
            v.extreme_bg_color = appearance::rgb(p.base);
            v.selection.bg_fill = appearance::rgb(p.selected);
            v.widgets.hovered.weak_bg_fill = appearance::rgb(p.hover);
            v.widgets.inactive.fg_stroke.color = appearance::rgb(p.text);
        }
        let chrome = !self.fullscreen || self.search_open || self.focus_search;
        if !self.fullscreen {
            self.title_bar(ui);
        }
        if chrome {
            self.toolbar(ui);
        }
        self.notifications(ui);
        if !self.fullscreen {
            self.status(ui);
        }
        if self.reader.is_some() && self.history.preferences.sidebar {
            self.sidebar(ui);
        }
        let prefs = &self.history.preferences;
        if self.reader.is_some() {
            let (paper, ink) = self.paper_cycle.colors(prefs);
            if prefs.dynamic {
                ctx.request_repaint_after(Duration::from_millis(100));
            }
            CentralPanel::default()
                .frame(egui::Frame::central_panel(ui.style()).fill(appearance::rgb(paper)))
                .show(ui, |ui| {
                    ui.visuals_mut().panel_fill = appearance::rgb(paper);
                    ui.visuals_mut().override_text_color = Some(appearance::rgb(ink));
                    self.content(ui);
                });
        } else {
            CentralPanel::default().show(ui, |ui| self.content(ui));
        }
        self.dialogs(&ctx);
        if before.font_family != self.history.preferences.font_family {
            appearance::install_fonts(&ctx, &self.history.preferences.font_family);
        }
        let prefs = &self.history.preferences;
        if before.theme != prefs.theme {
            self.icon = Some(appearance::theme(&ctx, prefs.theme));
        } else if before.background() != prefs.background() {
            self.feedback = Some(Notice::background(prefs.background()));
        }
        if std::mem::take(&mut self.reveal_after_layout) {
            self.reveal = true;
            ctx.request_repaint();
        }
        #[cfg(all(feature = "tray", target_os = "linux"))]
        if before.theme != self.history.preferences.theme
            && let Some(tray) = &self.tray
        {
            tray.set_theme(self.history.preferences.theme);
        }
        if self.store.is_some() && before.sidebar_width != self.history.preferences.sidebar_width {
            self.save_at = Some(Instant::now() + crate::history::SIDEBAR_SAVE_DELAY);
        } else if before != self.history.preferences {
            self.changed();
        }
        if let Some(store) = &mut self.store {
            let now = Instant::now();
            let requested = self.save_at.take_if(|deadline| *deadline <= now).is_some();
            if let Err(err) = store.update(&self.history, requested) {
                self.notice = Some(format!("保存阅读记录失败：{err}"));
                ctx.request_repaint();
            } else if store.busy() {
                ctx.request_repaint_after(Duration::from_millis(20));
            }
            if let Some(deadline) = self.save_at {
                ctx.request_repaint_after(deadline.saturating_duration_since(now));
            }
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        self.window(ui);
    }

    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        self.flush();
        if let Some(error) = &self.notice {
            eprintln!("{error}");
        }
    }
}

#[cfg(test)]
mod tests;
