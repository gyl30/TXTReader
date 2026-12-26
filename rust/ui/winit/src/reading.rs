use super::*;
use txtreader_core::{Screen, Tab};

pub(super) struct Menu {
    pub point: (f32, f32),
    pub line: Option<std::ops::Range<usize>>,
    pub revision: u64,
}

impl Reader {
    pub fn popup(&mut self) {
        self.dragging = false;
        self.list_focus = None;
        self.menu = self
            .canvas
            .page
            .as_ref()
            .filter(|p| p.bounds.contains(self.pointer))
            .map(|p| Menu {
                point: self.pointer,
                line: p.line(self.pointer.1),
                revision: p.revision,
            });
    }
    pub fn copy(&mut self) {
        let Some(page) = &self.canvas.page else {
            return;
        };
        let s = self.desktop.screen();
        let range = &self.canvas.selection;
        let selected = range.start.min(range.end)..range.start.max(range.end);
        if page.revision != s.body_revision || selected.is_empty() {
            return;
        }
        if let Some(text) = s.body.get(selected) {
            if self.clipboard.is_none() {
                self.clipboard = arboard::Clipboard::new().ok();
            }
            if let Some(clipboard) = &mut self.clipboard {
                let _ = clipboard.set_text(text.to_owned());
            }
        }
    }
    pub fn draw_menu(&mut self, s: &Screen, w: f32, h: f32) {
        let Some(menu) = &self.menu else {
            return;
        };
        if menu.revision != s.body_revision || !s.loaded {
            self.menu = None;
            return;
        }
        let x = menu.point.0.min(w - 148.).max(0.);
        let mut y = menu.point.1.min(h - 104.).max(0.);
        let line = menu.line.clone();
        self.controls.clear();
        if let Some(line) = line {
            let marked = txtreader_core::history::bookmark_slot(&s.bookmarks, line.clone()).is_ok();
            self.button(
                s,
                Bounds(x, y, 144., 32.),
                if marked {
                    "删除书签"
                } else {
                    "添加书签"
                },
                Control::Run(Action::ToggleMarkAt {
                    line,
                    revision: s.body_revision,
                }),
                false,
            );
            y += 32.;
        }
        self.button(
            s,
            Bounds(x, y, 144., 32.),
            "书签列表",
            Control::Run(Action::Tab(Tab::Marks)),
            false,
        );
        self.button(
            s,
            Bounds(x, y + 32., 144., 32.),
            "复制",
            Control::Copy,
            false,
        );
    }
}
