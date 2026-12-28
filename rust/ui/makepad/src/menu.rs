use super::{App, Command, ReadingText, shared};
use makepad_widgets::*;

use txtreader_core::{Tab, history::bookmark_slot};

pub(super) struct ReadingMenu {
    pub revision: u64,
    mark: Option<Command>,
    selection: Option<String>,
}

impl App {
    fn item_at(&self, cx: &Cx, pos: DVec2) -> Option<usize> {
        let list = self.ui.portal_list(id!(list));
        if !self.snapshot.as_ref()?.sidebar || !list.area().rect(cx).contains(pos) {
            return None;
        }
        let first = list.first_id();
        (first..first + list.visible_items()).find(|&i| {
            list.get_item(i)
                .is_some_and(|(_, row)| row.button(id!(entry)).area().rect(cx).contains(pos))
        })
    }

    pub(super) fn item_hint(&mut self, cx: &mut Cx, event: &Event) {
        let next = match event {
            Event::MouseMove(e)
                if self.menu.is_none() && self.recent_menu.is_none() && !self.resizing_sidebar =>
            {
                self.item_at(cx, e.abs)
            }
            Event::Scroll(_)
            | Event::WindowGeomChange(_)
            | Event::AppLostFocus
            | Event::MouseDown(_)
            | Event::KeyDown(_) => None,
            _ => return,
        };
        if self.hovered_item == next {
            return;
        }
        self.hovered_item = next;
        let Some(s) = self.snapshot.as_ref() else {
            return;
        };
        let hint = self.ui.view(id!(recent_path));
        let label = next
            .and_then(|i| s.item_hints.get(i))
            .filter(|v| !v.is_empty());
        if let Some(text) = label
            && let Event::MouseMove(e) = event
        {
            self.ui.label(id!(path_hint)).set_text(cx, text);
            let body = self.ui.view(id!(body)).area().rect(cx);
            let list = self.ui.portal_list(id!(list)).area().rect(cx);
            if let Some(mut view) = hint.borrow_mut() {
                view.walk.abs_pos = Some(dvec2(
                    (list.pos.x + list.size.x + 6.).min(body.size.x - 310.),
                    e.abs.y.min(body.size.y - 105.),
                ));
            }
        }
        hint.set_visible(cx, label.is_some());
        self.ui.redraw(cx);
    }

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
                    && self.snapshot.as_ref().is_some_and(|s| s.tab == Tab::Marks)
                    && let Some(index) = self.item_at(cx, e.abs)
                {
                    let mark = self.ui.button(id!(menu_mark));
                    mark.set_visible(cx, true);
                    mark.set_text(cx, "删除书签");
                    self.position_menu(cx, e.abs, Some(Command::DeleteMarkAt(index)), None);
                    return true;
                }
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
        let action = line.map(|line| Command::ToggleMarkAt {
            line,
            revision: screen.body_revision,
        });
        self.position_menu(cx, pos, action, selection);
    }

    fn position_menu(
        &mut self,
        cx: &mut Cx,
        pos: DVec2,
        mark: Option<Command>,
        selection: Option<String>,
    ) {
        let Some(screen) = self.snapshot.as_ref() else {
            return;
        };
        let body = !matches!(mark, Some(Command::DeleteMarkAt(_)));
        for id in [id!(menu_list), id!(menu_copy)] {
            self.ui.button(id).set_visible(cx, body);
        }
        self.ui
            .button(id!(menu_copy))
            .set_enabled(cx, selection.is_some());
        self.menu = Some(ReadingMenu {
            revision: screen.body_revision,
            mark,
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
            menu.mark.clone()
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
