use super::*;
use txtreader_core::{Screen, Tab};

pub(super) enum Menu {
    Reading {
        point: (f32, f32),
        line: Option<std::ops::Range<usize>>,
        revision: u64,
    },
    Bookmark {
        point: (f32, f32),
        index: usize,
        revision: u64,
    },
    Recent {
        anchor: Bounds,
        selected: Option<usize>,
    },
}

impl Reader {
    fn hovered_item(&self) -> Option<(Bounds, usize)> {
        self.controls
            .iter()
            .find_map(|(bounds, control)| match control {
                Control::Run(Action::Item(i)) if bounds.contains(self.pointer) => {
                    Some((*bounds, *i))
                }
                _ => None,
            })
    }

    pub fn popup(&mut self) {
        self.dragging = false;
        self.list_focus = None;
        if self.desktop.tab() == Tab::Marks
            && let Some((_, index)) = self.hovered_item()
        {
            self.menu = Some(Menu::Bookmark {
                point: self.pointer,
                index,
                revision: self.desktop.screen().body_revision,
            });
            return;
        }
        self.menu = self
            .canvas
            .page
            .as_ref()
            .filter(|p| p.bounds.contains(self.pointer))
            .map(|p| Menu::Reading {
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
    fn draw_recent(&mut self, s: &Screen, anchor: Bounds, selected: Option<usize>, h: f32) {
        self.controls.clear();
        let count = s.recent_files.len();
        let row_height = ((h - anchor.1 - anchor.3 - 6.) / (count.max(1) + 1) as f32).min(32.);
        let row = |i: usize| {
            Bounds(
                anchor.0,
                anchor.1 + anchor.3 + row_height * i as f32,
                310.,
                row_height,
            )
        };
        let p = self.theme.reader_palette(s.paper, s.ink);
        if count == 0 {
            for (i, text) in ["（无最近文件）", "清空列表"].into_iter().enumerate() {
                self.canvas.fill(row(i), p.base);
                self.canvas.label(row(i), text, p.muted);
            }
            return;
        }
        for (i, file) in s.recent_files.iter().enumerate() {
            self.button(
                s,
                row(i),
                &file.name,
                Control::Run(Action::OpenRecent(i)),
                selected == Some(i),
            );
            if row(i).contains(self.pointer) || selected == Some(i) {
                let area = Bounds(row(i).0 + row(i).2 + 2., row(i).1, 320., row_height);
                self.canvas.fill(area, p.base);
                self.canvas.label(area, &file.path, p.text);
            }
        }
        self.button(
            s,
            row(count),
            "清空列表",
            Control::ClearHistory,
            selected == Some(count),
        );
    }

    pub fn draw_menu(&mut self, s: &Screen, w: f32, h: f32) {
        if self.menu.is_none()
            && !self.resizing
            && let Some((bounds, index)) = self.hovered_item()
            && let Some(text) = s.item_hints.get(index).filter(|v| !v.is_empty())
        {
            let p = s.theme.reader_palette(s.paper, s.ink);
            let width = (text
                .lines()
                .map(str::chars)
                .map(Iterator::count)
                .max()
                .unwrap_or(0) as f32
                * 14.
                + 16.)
                .min(w - 8.);
            let height = text.lines().count() as f32 * 23. + 6.;
            let x = (self.sidebar + 4.).min(w - width - 4.);
            let y = bounds.1.min(h - height - 4.);
            self.canvas.fill(Bounds(x, y, width, height), p.border);
            self.canvas
                .fill(Bounds(x + 1., y + 1., width - 2., height - 2.), p.base);
            for (i, line) in text.lines().enumerate() {
                self.canvas.label(
                    Bounds(x + 6., y + 3. + i as f32 * 23., width - 12., 23.),
                    line,
                    p.text,
                );
            }
            return;
        }
        if let Some(Menu::Bookmark {
            point,
            index,
            revision,
        }) = self.menu
        {
            if s.tab != Tab::Marks || revision != s.body_revision || index >= s.items.len() {
                self.menu = None;
                return;
            }
            self.controls.clear();
            self.button(
                s,
                Bounds(point.0.min(w - 148.), point.1.min(h - 36.), 144., 32.),
                "删除书签",
                Control::Run(Action::DeleteMarkAt(index)),
                false,
            );
            return;
        }
        if let Some(Menu::Recent { anchor, selected }) = &self.menu {
            self.draw_recent(s, *anchor, *selected, h);
            return;
        }
        let Some(Menu::Reading {
            point,
            line,
            revision,
        }) = &self.menu
        else {
            return;
        };
        if *revision != s.body_revision || !s.loaded {
            self.menu = None;
            return;
        }
        let x = point.0.min(w - 148.).max(0.);
        let mut y = point.1.min(h - 104.).max(0.);
        let line = line.clone();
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
