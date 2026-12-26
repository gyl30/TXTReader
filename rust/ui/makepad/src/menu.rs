use super::{App, Command, ReadingText, shared};
use makepad_widgets::*;
use std::ops::Range;
use txtreader_core::{Tab, history::bookmark_slot};

pub(super) struct ReadingMenu {
    pub revision: u64,
    line: Option<Range<usize>>,
    selection: Option<String>,
}

impl App {
    pub(super) fn close_menu(&mut self, cx: &mut Cx) {
        if self.menu.take().is_some() {
            self.ui.view(id!(reading_menu)).set_visible(cx, false);
            self.ui.redraw(cx);
        }
    }

    pub(super) fn menu_event(&mut self, cx: &mut Cx, event: &Event) -> bool {
        match event {
            Event::MouseDown(e) => {
                if self.menu.is_some()
                    && self
                        .ui
                        .view(id!(reading_menu))
                        .area()
                        .rect(cx)
                        .contains(e.abs)
                {
                    return false;
                }
                self.close_menu(cx);
                if e.button.is_secondary()
                    && self.ui.view(id!(sheet)).area().rect(cx).contains(e.abs)
                {
                    self.show_menu(cx, e.abs);
                    return true;
                }
            }
            Event::KeyDown(e) if self.menu.is_some() => {
                self.close_menu(cx);
                return e.key_code == KeyCode::Escape;
            }
            Event::Scroll(_) | Event::WindowGeomChange(_) | Event::AppLostFocus => {
                self.close_menu(cx)
            }
            _ => {}
        }
        false
    }

    fn show_menu(&mut self, cx: &mut Cx, pos: DVec2) {
        let Some(screen) = self.snapshot.as_ref().filter(|screen| screen.loaded) else {
            return;
        };
        let widget = self.ui.widget(id!(body_text));
        let Some(page) = widget.borrow::<ReadingText>() else {
            return;
        };
        let line = page.line_at(cx, pos);
        let selection = page.selected_text().map(str::to_owned);
        drop(page);

        let mark = self.ui.button(id!(menu_mark));
        mark.set_visible(cx, line.is_some());
        if let Some(range) = line.clone() {
            let marked = bookmark_slot(&screen.bookmarks, range).is_ok();
            mark.set_text(cx, shared::mark_label(marked));
        }
        self.ui
            .button(id!(menu_copy))
            .set_enabled(cx, selection.is_some());
        self.menu = Some(ReadingMenu {
            revision: screen.body_revision,
            line,
            selection,
        });
        let bounds = self.ui.view(id!(body)).area().rect(cx);
        let menu = self.ui.view(id!(reading_menu));
        if let Some(mut view) = menu.borrow_mut() {
            let x = pos
                .x
                .min(bounds.pos.x + bounds.size.x - 144.)
                .max(bounds.pos.x);
            let y = pos
                .y
                .min(bounds.pos.y + bounds.size.y - 112.)
                .max(bounds.pos.y);
            view.walk.abs_pos = Some(dvec2(x, y));
        }
        menu.set_visible(cx, true);
        self.ui.redraw(cx);
    }

    pub(super) fn menu_action(&mut self, cx: &mut Cx, actions: &Actions) -> bool {
        let Some(menu) = self.menu.as_ref() else {
            return false;
        };
        let action = if self.ui.button(id!(menu_mark)).clicked(actions) {
            menu.line.clone().map(|line| Command::ToggleMarkAt {
                line,
                revision: menu.revision,
            })
        } else if self.ui.button(id!(menu_list)).clicked(actions) {
            Some(Command::Tab(Tab::Marks))
        } else if self.ui.button(id!(menu_copy)).clicked(actions) {
            if let Some(text) = &menu.selection {
                cx.copy_to_clipboard(text);
            }
            None
        } else {
            return false;
        };
        self.close_menu(cx);
        if let Some(action) = action {
            self.run(cx, action);
        }
        true
    }
}
