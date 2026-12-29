use super::{App, JumpKey, Notice, Tab};
use crate::reader::Search;
use txtreader_core::commands::JumpSequence;

use eframe::egui::{self, Key, Modifiers, ViewportCommand};

impl App {
    pub(super) fn fullscreen(&mut self, ctx: &egui::Context) {
        self.fullscreen = !self.fullscreen;
        self.search_open = false;
        self.focus_search = false;
        ctx.memory_mut(|m| m.stop_text_input());
        ctx.send_viewport_cmd(ViewportCommand::Fullscreen(self.fullscreen));
    }

    pub(super) fn edit_rule(&mut self) {
        let rule = if self.reader.is_some() {
            &self.history.current().rule
        } else {
            &self.history.default_rule
        };
        self.rule_edit = Some(crate::book::editor_rule(rule).to_owned());
    }

    pub(super) fn search(&mut self) {
        if let Some(reader) = &self.reader
            && let Some(search) = self.searches.find(&reader.book, &self.input)
        {
            self.show_results(search);
        }
    }

    pub(super) fn show_results(&mut self, search: Search) {
        let Some(reader) = &mut self.reader else {
            return;
        };
        let empty = search.query.is_empty();
        self.feedback = (!empty).then(|| Notice::results(search.hits.len()));
        reader.search = search;
        reader.select_match(0);
        self.tab = match (empty, self.tab) {
            (false, _) => Tab::Matches,
            (true, Tab::Matches) => Tab::Chapters,
            (true, _) => return,
        };
        self.reveal = true;
    }

    fn consume_jump(&mut self, event: &egui::Event) -> bool {
        let egui::Event::Key {
            key,
            modifiers,
            pressed: true,
            ..
        } = event
        else {
            return false;
        };
        let Some(reader) = &mut self.reader else {
            return false;
        };
        let jump = match (key, modifiers.is_none()) {
            (Key::G, true) => Some(JumpKey::BookStart),
            (Key::OpenBracket, true) => Some(JumpKey::PreviousChapter),
            (Key::CloseBracket, true) => Some(JumpKey::NextChapter),
            _ => None,
        };
        match JumpSequence::press(&mut self.prefix, jump) {
            JumpSequence::Pass => return false,
            JumpSequence::Consumed => {}
            JumpSequence::Complete(jump) => {
                match jump {
                    JumpKey::BookStart => reader.view.jump(0),
                    JumpKey::PreviousChapter => reader.change_chapter(-1),
                    JumpKey::NextChapter => reader.change_chapter(1),
                }
                self.reveal |= self.tab == Tab::Chapters;
            }
        }
        true
    }

    pub(super) fn shortcuts(&mut self, ctx: &egui::Context) {
        if egui::Popup::is_any_open(ctx) {
            self.prefix = None;
            return;
        }
        let modal = self.confirm_clear || self.rule_edit.is_some();
        if modal || ctx.text_edit_focused() {
            self.prefix = None;
        } else {
            ctx.input_mut(|i| i.events.retain(|event| !self.consume_jump(event)));
        }
        let pressed = |key| ctx.input(|i| i.key_pressed(key));
        if pressed(Key::Escape) {
            if self.confirm_clear {
                self.confirm_clear = false;
                return;
            }
            if self.rule_edit.take().is_some() {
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
        if modal {
            return;
        }
        let command =
            |key| ctx.input_mut(|i| !i.modifiers.shift && i.consume_key(Modifiers::COMMAND, key));
        if command(Key::O) {
            self.choose(ctx);
            return;
        }
        let toggle = |key, mods| {
            ctx.input(|i| {
                i.events.iter().any(|event| {
                    matches!(
                        event,
                        egui::Event::Key {key: k, modifiers, repeat: false, pressed: true, ..}
                            if *k == key && modifiers.matches_exact(mods)
                    )
                })
            })
        };
        if toggle(Key::P, Modifiers::COMMAND) || toggle(Key::F11, Modifiers::NONE) {
            self.fullscreen(ctx);
            return;
        }
        if toggle(Key::T, Modifiers::COMMAND) {
            self.activate(txtreader_core::Action::Theme);
            return;
        }
        if command(Key::R) {
            self.edit_rule();
            return;
        }
        let Some(reader) = &mut self.reader else {
            return;
        };
        if toggle(Key::F5, Modifiers::NONE) {
            reader.view.scrolling = !reader.view.scrolling;
            return;
        }
        if ctx.text_edit_focused() {
            return;
        }
        if command(Key::Z) {
            if self.history.undo_bookmark() {
                self.feedback = Some(Notice::restored_bookmark());
                self.changed();
            }
            return;
        }
        for (key, dir) in [(Key::D, 0.5), (Key::U, -0.5), (Key::F, 1.), (Key::B, -1.)] {
            if command(key) {
                reader.view.scroll_pages(dir);
                return;
            }
        }
        let mods = ctx.input(|i| i.modifiers);
        if mods.command || mods.alt {
            return;
        }
        if mods.shift {
            if pressed(Key::G) {
                reader.view.jump(reader.book.text.len());
            } else if pressed(Key::N) {
                reader.next_match(true);
                self.reveal = true;
            }
        } else if pressed(Key::Slash) {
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
        } else if pressed(Key::End) {
            reader.view.jump(reader.book.text.len());
        } else if pressed(Key::N) {
            reader.next_match(false);
            self.reveal = true;
        } else if pressed(Key::Quote) {
            self.show_bookmarks();
        } else if pressed(Key::M) {
            let line = reader.view.top_line();
            self.toggle_mark(line);
        }
    }
}
