use super::{Bounds, Reader};
use tiny_skia::{
    Color, GradientStop, LinearGradient, Paint, PathBuilder, Point, Rect, SpreadMode, Stroke,
    Transform,
};
use txtreader_core::theme::{CaptionButton, Edge, Theme, resize_edge};
use winit::window::{CursorIcon, ResizeDirection as Direction, Window};

pub enum Press {
    Close,
    Handled,
    Miss,
}

fn color(c: u32) -> Color {
    let [_, r, g, b] = c.to_be_bytes();
    Color::from_rgba8(r, g, b, 255)
}

impl Reader {
    fn edge(&self, window: &Window) -> Option<Direction> {
        if window.is_maximized() || window.fullscreen().is_some() {
            return None;
        }
        let size = window.inner_size().to_logical(window.scale_factor());
        Some(
            match resize_edge(self.pointer.0, self.pointer.1, size.width, size.height)? {
                Edge::East => Direction::East,
                Edge::West => Direction::West,
                Edge::North => Direction::North,
                Edge::South => Direction::South,
                Edge::NorthEast => Direction::NorthEast,
                Edge::NorthWest => Direction::NorthWest,
                Edge::SouthEast => Direction::SouthEast,
                Edge::SouthWest => Direction::SouthWest,
            },
        )
    }

    pub fn on_splitter(&self) -> bool {
        self.menu.is_none() && self.splitter.is_some_and(|r| r.contains(self.pointer))
    }

    pub fn pointer_moved(&mut self, window: &Window, pos: (f32, f32)) {
        let old = self.pointer;
        self.pointer = pos;
        window.set_cursor(if self.resizing || self.on_splitter() {
            CursorIcon::ColResize
        } else {
            self.edge(window).map(CursorIcon::from).unwrap_or_default()
        });
        let hovered = |point| self.controls.iter().position(|(b, _)| b.contains(point));
        if old.1 <= 80. || pos.1 <= 80. || hovered(old) != hovered(pos) {
            window.request_redraw();
        }
    }

    pub fn caption_press(&self, window: &Window) -> Press {
        if let Some(dir) = self.edge(window) {
            let _ = window.drag_resize_window(dir);
            return Press::Handled;
        }
        let bar = self.theme.caption(
            window
                .inner_size()
                .to_logical::<f32>(window.scale_factor())
                .width,
        );
        if window.fullscreen().is_some() || self.pointer.1 >= bar.height {
            return Press::Miss;
        }
        let y = (bar.height - bar.button_height) * 0.5;
        for (button, x) in bar.buttons {
            if Bounds(x, y, bar.button_width, bar.button_height).contains(self.pointer) {
                match button {
                    CaptionButton::Close => return Press::Close,
                    CaptionButton::Minimize => window.set_minimized(true),
                    CaptionButton::Maximize => window.set_maximized(!window.is_maximized()),
                }
                return Press::Handled;
            }
        }
        let _ = window.drag_window();
        Press::Handled
    }
    pub fn frame_border(&mut self, w: f32, h: f32) {
        let p = self.theme.palette();
        let c = if self.active {
            p.frame
        } else {
            p.frame_inactive
        };
        let b = f32::from(p.frame_width);
        for r in [
            Bounds(0., 0., w, b),
            Bounds(0., 0., b, h),
            Bounds(w - b, 0., b, h),
            Bounds(0., h - b, w, b),
        ] {
            self.canvas.fill(r, c);
        }
    }
    pub fn caption(&mut self, width: f32, title: &str, p: &txtreader_core::theme::Palette) -> f32 {
        use CaptionButton::*;
        let bar = self.theme.caption(width);
        let h = bar.height;
        let scale = self.canvas.scale;
        let transform = Transform::from_scale(scale, scale);
        let mac = self.theme == Theme::MacOs;
        let mut paint = Paint::default();
        let stops = self.theme.title_stops(self.active);
        if !stops.is_empty()
            && let Some(shader) = LinearGradient::new(
                Point::from_xy(0., 0.),
                Point::from_xy(0., h),
                stops
                    .iter()
                    .map(|&(t, c)| GradientStop::new(t, color(c)))
                    .collect(),
                SpreadMode::Pad,
                Transform::identity(),
            )
            && let Some(rect) = Rect::from_xywh(0., 0., width, h)
        {
            paint.shader = shader;
            self.canvas.pixels.fill_rect(rect, &paint, transform, None);
        }
        let left = if mac {
            (width * 0.5
                - title
                    .chars()
                    .map(|c| if c.is_ascii() { 4. } else { 7. })
                    .sum::<f32>())
            .max(80.)
        } else {
            12.
        };
        self.canvas.label(
            Bounds(left, 0., width - left - if mac { 80. } else { 146. }, h),
            title,
            p.title_text,
        );
        let group = self.pointer.0 < 76. && self.pointer.1 < h;
        for (button, x) in bar.buttons {
            let bounds = Bounds(
                x,
                (h - bar.button_height) * 0.5,
                bar.button_width,
                bar.button_height,
            );
            let hover = bounds.contains(self.pointer);
            let x = x + bar.button_width * 0.5;
            let y = h * 0.5;
            let mut ink = p.title_text;
            if mac {
                let circle = PathBuilder::from_circle(x, y, 7.).unwrap();
                paint.set_color(color(if self.active || group {
                    button.light()
                } else {
                    0xaaaaaa
                }));
                self.canvas.pixels.fill_path(
                    &circle,
                    &paint,
                    tiny_skia::FillRule::Winding,
                    transform,
                    None,
                );
                if !group {
                    continue;
                }
            } else if self.theme == Theme::Xp {
                self.canvas.fill(bounds, 0xffffff);
                let fill = match (button, hover) {
                    (Close, true) => 0xe86f48,
                    (Close, false) => 0xd9572f,
                    (_, true) => 0x5a8df0,
                    _ => 0x3a72e6,
                };
                self.canvas.fill(
                    Bounds(bounds.0 + 1., bounds.1 + 1., bounds.2 - 2., bounds.3 - 2.),
                    fill,
                );
            } else if hover {
                self.canvas.fill(
                    bounds,
                    if button == Close {
                        ink = 0xffffff;
                        0xc42b1c
                    } else {
                        p.hover
                    },
                );
            }
            let r = if mac { 3.5 } else { 5. };
            let mut path = PathBuilder::new();
            match button {
                Close => {
                    path.move_to(x - r, y - r);
                    path.line_to(x + r, y + r);
                    path.move_to(x + r, y - r);
                    path.line_to(x - r, y + r);
                }
                Maximize if !mac => {
                    path.push_rect(Rect::from_xywh(x - r, y - r, r * 2., r * 2.).unwrap())
                }
                _ => {
                    let y = if mac { y } else { y + r };
                    path.move_to(x - r, y);
                    path.line_to(x + r, y);
                    if button == Maximize {
                        path.move_to(x, y - r);
                        path.line_to(x, y + r);
                    }
                }
            }
            paint.set_color(color(ink));
            if let Some(path) = path.finish() {
                self.canvas.pixels.stroke_path(
                    &path,
                    &paint,
                    &Stroke {
                        width: if self.theme == Theme::Xp { 2. } else { 1.2 },
                        ..Default::default()
                    },
                    transform,
                    None,
                );
            }
        }
        h
    }
}
