use super::{App, Tab};

use eframe::egui::{self, Key, Modifiers, ViewportCommand};

impl App {
    pub(super) fn fullscreen(&mut self, ctx: &egui::Context) {
        self.fullscreen = !self.fullscreen;
        self.search_open = false;
        self.focus_search = false;
        ctx.send_viewport_cmd(ViewportCommand::Fullscreen(self.fullscreen));
    }

    pub(super) fn search(&mut self) {
        if let Some(reader) = &mut self.reader {
            let Some(search) = self.searches.find(&reader.book, &self.input) else {
                return;
            };
            reader.search = search;
            reader.select_match(0);
            self.tab = match (self.input.is_empty(), self.tab) {
                (false, _) => Tab::Matches,
                (true, Tab::Matches) => Tab::Chapters,
                (true, _) => return,
            };
            self.reveal = true;
        }
    }

    pub(super) fn shortcuts(&mut self, ctx: &egui::Context) {
        let pressed = |key| ctx.input(|i| i.key_pressed(key));
        if pressed(Key::Escape) {
            if self.confirm_clear {
                self.confirm_clear = false;
                return;
            }
            if self.rule_edit.take().is_some() {
                return;
            }
            if self.settings {
                self.settings = false;
                return;
            }
            if self.search_open {
                self.search_open = false;
                self.focus_search = false;
                ctx.memory_mut(|m| m.stop_text_input());
            } else if ctx.text_edit_focused() {
                ctx.memory_mut(|m| m.stop_text_input());
            } else if self.fullscreen {
                self.fullscreen(ctx);
            }
            return;
        }
        if self.confirm_clear
            || self.rule_edit.is_some()
            || self.settings
            || ctx.text_edit_focused()
        {
            self.prefix = None;
            return;
        }
        let command = |key| ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, key));
        if command(Key::O) {
            self.choose(ctx);
            return;
        }
        if self.reader.is_none() {
            return;
        }
        if command(Key::P) || pressed(Key::F11) {
            self.fullscreen(ctx);
            return;
        }
        if command(Key::R) {
            self.rule_edit = Some(self.history.current().rule.clone());
            return;
        }
        let reader = self.reader.as_mut().unwrap();
        for (key, dir) in [(Key::D, 0.5), (Key::U, -0.5), (Key::F, 1.), (Key::B, -1.)] {
            if command(key) {
                reader.view.scroll_pages(dir);
                return;
            }
        }
        let (mods, now) = ctx.input(|i| (i.modifiers, i.time));
        if mods.command || mods.alt {
            return;
        }
        if pressed(Key::Slash) {
            self.focus_search = true;
            ctx.input_mut(|i| {
                i.events
                    .retain(|event| !matches!(event,egui::Event::Text(s) if s=="/"))
            });
        } else if pressed(Key::J) || pressed(Key::K) {
            let distance = self.history.preferences.line_height().round();
            reader
                .view
                .scroll(if pressed(Key::K) { -distance } else { distance });
        } else if pressed(Key::ArrowDown) {
            reader.view.scroll_lines(1.);
        } else if pressed(Key::ArrowUp) {
            reader.view.scroll_lines(-1.);
        } else if pressed(Key::PageDown) || pressed(Key::Space) {
            reader.view.scroll_pages(1.);
        } else if pressed(Key::PageUp) {
            reader.view.scroll_pages(-1.);
        } else if pressed(Key::Home) {
            reader.view.jump(0);
        } else if pressed(Key::End) || (mods.shift && pressed(Key::G)) {
            reader.view.jump(reader.book.text.len());
        } else if pressed(Key::F5) {
            reader.scrolling = !reader.scrolling;
        } else if pressed(Key::N) {
            reader.next_match(mods.shift);
            self.reveal = true;
        } else if pressed(Key::Quote) {
            self.show_bookmarks(ctx);
        } else if pressed(Key::M) {
            let line = reader.view.top_line();
            self.toggle_mark(line);
        } else if let Some(key) = [Key::G, Key::OpenBracket, Key::CloseBracket]
            .into_iter()
            .find(|&k| pressed(k))
        {
            if self
                .prefix
                .take()
                .is_some_and(|(k, t)| k == key && now - t < 1.)
            {
                match key {
                    Key::G => reader.view.jump(0),
                    Key::OpenBracket => reader.change_chapter(-1),
                    _ => reader.change_chapter(1),
                }
                self.reveal = true;
            } else {
                self.prefix = Some((key, now));
            }
        }
    }
}
