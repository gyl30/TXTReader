mod chrome;
mod controls;
mod panels;

use std::{
    path::PathBuf,
    sync::mpsc::{self, Receiver, TryRecvError},
    time::{Duration, Instant},
};

use eframe::egui::{self, CentralPanel, Key, Ui, ViewportCommand};
use encoding_rs::Encoding;

use crate::{
    appearance,
    book::Book,
    history::{History, Store},
    reader::Reader,
    viewport::MenuAction,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
enum Tab {
    #[default]
    Chapters,
    Marks,
    Matches,
}

struct Opened {
    path: PathBuf,
    book: Book,
    rule: String,
    encoding: Option<&'static Encoding>,
}

#[derive(Default)]
pub struct App {
    history: History,
    icon: Option<egui::TextureHandle>,
    reader: Option<Reader>,
    opening: Option<Receiver<Result<Opened, String>>>,
    tab: Tab,
    reveal: bool,
    input: String,
    focus_search: bool,
    search_open: bool,
    confirm_clear: bool,
    rule_edit: Option<String>,
    settings: bool,
    fullscreen: bool,
    prefix: Option<(Key, f64)>,
    notice: Option<String>,
    store: Option<Store>,
    dirty_since: Option<Instant>,
}

impl App {
    pub fn new(ctx: &egui::Context, path: Option<PathBuf>) -> Self {
        let (history, store, notice) = match Store::load() {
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
        appearance::install_fonts(ctx, &history.preferences.font_family);
        let icon = Some(appearance::theme(ctx, history.preferences.theme));
        let mut app = Self {
            icon,
            history,
            store,
            notice,
            ..Self::default()
        };
        if let Some(path) = path {
            app.open(ctx, path);
        }
        app
    }

    fn choose(&mut self, ctx: &egui::Context) {
        if self.opening.is_none()
            && let Some(path) = rfd::FileDialog::new()
                .add_filter("文本", &["txt", "text", "md"])
                .add_filter("全部文件", &["*"])
                .pick_file()
        {
            self.open(ctx, path);
        }
    }

    fn open(&mut self, ctx: &egui::Context, path: PathBuf) {
        let path = std::path::absolute(&path).unwrap_or(path);
        let encoding = self
            .history
            .lookup(&path)
            .and_then(|record| record.encoding.as_ref())
            .and_then(|label| Encoding::for_label(label.as_bytes()));
        self.load(ctx, path, encoding);
    }

    fn load(&mut self, ctx: &egui::Context, path: PathBuf, encoding: Option<&'static Encoding>) {
        if self.opening.is_some() {
            return;
        }
        let mut rule = self
            .history
            .lookup(&path)
            .map(|r| r.rule.clone())
            .unwrap_or_default();
        let (tx, rx) = mpsc::channel();
        let ctx = ctx.clone();
        self.opening = Some(rx);
        std::thread::spawn(move || {
            let result = Book::open(&path, &rule, encoding)
                .or_else(|err| match err {
                    crate::book::BookError::Rule(_) | crate::book::BookError::TooManyChapters
                        if !rule.is_empty() =>
                    {
                        rule.clear();
                        Book::open(&path, &rule, encoding)
                    }
                    _ => Err(err),
                })
                .map_err(|err| format!("{} · {err}", txtreader_core::display_name(&path)))
                .map(|book| Opened {
                    path,
                    book,
                    rule,
                    encoding,
                });
            let _ = tx.send(result);
            ctx.request_repaint();
        });
    }

    fn finish_open(&mut self, ctx: &egui::Context) {
        let Some(rx) = &self.opening else { return };
        let result = rx.try_recv();
        if matches!(result, Err(TryRecvError::Empty)) {
            return;
        }
        self.opening = None;
        let opened = match result {
            Ok(Ok(opened)) => opened,
            Ok(Err(err)) => {
                self.notice = Some(err);
                return;
            }
            Err(_) => {
                self.notice = Some("读取任务中断".into());
                return;
            }
        };
        self.history
            .open(opened.path, &opened.book.text, opened.rule);
        ctx.send_viewport_cmd(ViewportCommand::Title(format!(
            "{} · TXTReader",
            self.history.recent[0].display_name()
        )));
        self.history.recent[0].encoding = opened.encoding.map(|enc| enc.name().to_owned());
        self.reader = Some(Reader::new(opened.book, self.history.recent[0].position));
        self.input.clear();
        self.search_open = false;
        self.confirm_clear = false;
        self.tab = Tab::Chapters;
        self.rule_edit = None;
        self.reveal = true;
        if self.store.is_some() {
            self.notice = None;
        }
        self.changed();
    }

    fn changed(&mut self) {
        if self.store.is_some() {
            self.dirty_since.get_or_insert_with(Instant::now);
        }
    }

    fn flush(&mut self) {
        if let Some(store) = &self.store
            && self.dirty_since.take().is_some()
            && let Err(err) = store.save(&self.history)
        {
            self.notice = Some(format!("保存阅读记录失败：{err}"));
        }
    }

    fn show_bookmarks(&mut self) {
        self.history.preferences.sidebar = true;
        self.tab = Tab::Marks;
        self.reveal = true;
    }

    fn toggle_mark(&mut self, line: std::ops::Range<usize>) {
        self.history.recent[0].toggle_bookmark(line);
        self.changed();
    }

    fn content(&mut self, ui: &mut Ui) {
        let Some(reader) = &mut self.reader else {
            self.welcome(ui);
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
            prefs,
            &reader.search,
            &self.history.recent[0].bookmarks,
        );
        if reader.view.at_end() {
            reader.scrolling = false;
        }
        let pos = reader.view.position();
        if pos != self.history.recent[0].position {
            self.history.recent[0].position = pos;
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
        self.finish_open(&ctx);
        let before = self.history.preferences.clone();
        if let Some(path) = ctx.input(|i| i.raw.dropped_files.first()?.path.clone()) {
            self.open(&ctx, path);
        }
        self.shortcuts(&ctx, ui.available_height());
        let chrome = !self.fullscreen || self.search_open || self.focus_search;
        if !self.fullscreen {
            self.title_bar(ui);
        }
        if chrome {
            self.toolbar(ui);
        }
        self.notifications(ui);
        if chrome && self.reader.is_some() {
            self.status(ui);
            if self.history.preferences.sidebar {
                self.sidebar(ui);
            }
        }
        let prefs = &self.history.preferences;
        if self.reader.is_some() {
            let (paper, ink) = txtreader_core::background::colors(prefs, ctx.input(|i| i.time));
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
        if before.theme != self.history.preferences.theme {
            self.icon = Some(appearance::theme(&ctx, self.history.preferences.theme));
        }
        if before != self.history.preferences {
            self.changed();
        }
        if let Some(time) = self.dirty_since {
            let wait = Duration::from_secs(2).saturating_sub(time.elapsed());
            if wait.is_zero() {
                self.flush();
            } else {
                ctx.request_repaint_after(wait);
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
