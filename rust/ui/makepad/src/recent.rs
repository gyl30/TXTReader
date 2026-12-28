use super::{App, Command, style_entry};
use makepad_widgets::*;
use txtreader_core::Screen;

#[derive(Default)]
pub(super) struct RecentMenu {
    selected: usize,
    confirm: bool,
    hovered: Option<usize>,
}

impl RecentMenu {
    pub(super) fn draw(&self, cx: &mut Cx2d, list: &mut PortalList, s: &Screen) {
        let count = s.recent_files.len();
        let rows = count.max(1) + 1;
        list.set_item_range(cx, 0, rows);
        while let Some(i) = list.next_visible_item(cx) {
            if i >= rows {
                continue;
            }
            let row = list.item(cx, i, live_id!(RecentRow));
            let button = row.button(id!(file));
            let confirmation;
            let title = if i == rows - 1 {
                if self.confirm {
                    confirmation = format!("确认清空 {count} 条最近阅读记录？");
                    &confirmation
                } else {
                    "清空列表"
                }
            } else {
                s.recent_files
                    .get(i)
                    .map_or("（无最近文件）", |file| &file.name)
            };
            style_entry(cx, &button, s, count != 0 && i == self.selected);
            button.set_text(cx, title);
            button.set_enabled(cx, count != 0);
            row.draw_all(cx, &mut Scope::empty());
        }
    }
}

impl App {
    pub(super) fn show_recent(&mut self, cx: &mut Cx) {
        let Some(s) = self.snapshot.as_ref() else {
            return;
        };
        let anchor = self.ui.view(id!(recent)).area().rect(cx);
        let popup = self.ui.view(id!(recent_menu));
        let height = 10. + 30. * (s.recent_files.len().max(1) + 1) as f64;
        popup.apply_over(cx, live! {height:(height)});
        if let Some(mut view) = popup.borrow_mut() {
            view.walk.abs_pos = Some(dvec2(anchor.pos.x, anchor.pos.y + anchor.size.y));
        }
        self.recent_menu = Some(RecentMenu::default());
        popup.set_visible(cx, true);
        self.ui.view(id!(sheet)).set_key_focus(cx);
        self.ui.redraw(cx);
    }

    pub(super) fn hide_recent(&mut self, cx: &mut Cx) {
        if self.recent_menu.take().is_some() {
            self.ui.view(id!(recent_menu)).set_visible(cx, false);
            self.ui.view(id!(recent_path)).set_visible(cx, false);
            self.ui.redraw(cx);
        }
    }

    fn select_recent(&mut self, cx: &mut Cx, index: usize) {
        let (Some(menu), Some(s)) = (&mut self.recent_menu, &self.snapshot) else {
            return;
        };
        let count = s.recent_files.len();
        if count == 0 || index > count {
            return;
        }
        if index < count {
            self.hide_recent(cx);
            self.run(cx, Command::OpenRecent(index));
        } else if menu.confirm {
            self.hide_recent(cx);
            if let Some(reader) = &mut self.reader {
                reader.clear_recent_confirmed();
            }
            self.refresh(cx);
        } else {
            menu.selected = index;
            menu.confirm = true;
            self.ui.redraw(cx);
        }
    }

    pub(super) fn recent_event(&mut self, cx: &mut Cx, event: &Event) -> bool {
        let Some(menu) = &mut self.recent_menu else {
            return false;
        };
        match event {
            Event::MouseDown(e)
                if !self
                    .ui
                    .view(id!(recent_menu))
                    .area()
                    .rect(cx)
                    .contains(e.abs) =>
            {
                self.hide_recent(cx);
                return true;
            }
            Event::MouseMove(e) => {
                let list = self.ui.portal_list(id!(recent_list)).area().rect(cx);
                let index = ((e.abs.y - list.pos.y) / 30.).floor() as usize;
                let file = self
                    .snapshot
                    .as_ref()
                    .and_then(|s| s.recent_files.get(index))
                    .filter(|_| list.contains(e.abs));
                let next = file.map(|_| index);
                if menu.hovered != next {
                    menu.hovered = next;
                    let hint = self.ui.view(id!(recent_path));
                    if let Some(file) = file {
                        self.ui.label(id!(path_hint)).set_text(cx, &file.path);
                        if let Some(mut view) = hint.borrow_mut() {
                            view.walk.abs_pos = Some(dvec2(
                                list.pos.x + list.size.x + 6.,
                                list.pos.y + 30. * index as f64,
                            ));
                        }
                    }
                    hint.set_visible(cx, file.is_some());
                    self.ui.redraw(cx);
                }
            }
            Event::Actions(a) => {
                for (i, row) in self.ui.portal_list(id!(recent_list)).items_with_actions(a) {
                    if row.button(id!(file)).clicked(a) {
                        self.select_recent(cx, i);
                        break;
                    }
                }
                return true;
            }
            Event::KeyDown(key) => {
                let end = self.snapshot.as_ref().map_or(0, |s| s.recent_files.len());
                let selected = menu.selected;
                match key.key_code {
                    KeyCode::Escape => self.hide_recent(cx),
                    KeyCode::ArrowDown => menu.selected = (selected + 1) % (end + 1),
                    KeyCode::ArrowUp => {
                        menu.selected = if selected == 0 { end } else { selected - 1 }
                    }
                    KeyCode::Home => menu.selected = 0,
                    KeyCode::End => menu.selected = end,
                    KeyCode::ReturnKey | KeyCode::NumpadEnter | KeyCode::Space
                        if !key.is_repeat =>
                    {
                        self.select_recent(cx, selected)
                    }
                    _ => {}
                }
                self.ui.redraw(cx);
                return true;
            }
            Event::WindowGeomChange(_) | Event::AppLostFocus => self.hide_recent(cx),
            Event::Scroll(_) => return true,
            _ => {}
        }
        false
    }
}
