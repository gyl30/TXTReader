use super::App;
use crate::appearance::rgb;
use eframe::egui::{
    self, Align2, Color32, CursorIcon, FontId, Frame, Panel, Rect, ResizeDirection, Sense, Stroke,
    StrokeKind, Ui, ViewportCommand, pos2, vec2,
};
use txtreader_core::theme::{CaptionButton, Edge, Theme, resize_edge};

fn resize(ui: &Ui, area: Rect) {
    let Some(pos) = ui.input(|i| i.pointer.hover_pos()) else {
        return;
    };
    let Some(edge) = resize_edge(
        pos.x - area.left(),
        pos.y - area.top(),
        area.width(),
        area.height(),
    ) else {
        return;
    };
    use ResizeDirection as R;
    let (direction, cursor) = match edge {
        Edge::East => (R::East, CursorIcon::ResizeEast),
        Edge::West => (R::West, CursorIcon::ResizeWest),
        Edge::North => (R::North, CursorIcon::ResizeNorth),
        Edge::South => (R::South, CursorIcon::ResizeSouth),
        Edge::NorthWest => (R::NorthWest, CursorIcon::ResizeNorthWest),
        Edge::SouthWest => (R::SouthWest, CursorIcon::ResizeSouthWest),
        Edge::NorthEast => (R::NorthEast, CursorIcon::ResizeNorthEast),
        Edge::SouthEast => (R::SouthEast, CursorIcon::ResizeSouthEast),
    };
    ui.ctx().set_cursor_icon(cursor);
    if ui.input(|i| i.pointer.primary_pressed()) {
        ui.ctx()
            .send_viewport_cmd(ViewportCommand::BeginResize(direction));
    }
}

fn paint_caption(ui: &Ui, rect: Rect, theme: Theme, active: bool) {
    let stops = theme.title_stops(active);
    if stops.is_empty() {
        ui.painter()
            .rect_filled(rect, 0, rgb(theme.palette().title));
        return;
    }
    let mut mesh = egui::Mesh::default();
    for &(t, c) in stops {
        let y = rect.top() + t * rect.height();
        let i = mesh.vertices.len() as u32;
        mesh.colored_vertex(pos2(rect.left(), y), rgb(c));
        mesh.colored_vertex(pos2(rect.right(), y), rgb(c));
        if i > 0 {
            mesh.add_triangle(i - 2, i - 1, i);
            mesh.add_triangle(i, i - 1, i + 1);
        }
    }
    ui.painter().add(mesh);
}

impl App {
    pub(super) fn window(&mut self, ui: &mut Ui) {
        if self.fullscreen || ui.input(|i| i.viewport().maximized.unwrap_or_default()) {
            self.frame(ui);
            return;
        }
        let area = ui.available_rect_before_wrap();
        let p = self.history.preferences.theme.palette();
        let color = if ui.input(|i| i.focused) {
            p.frame
        } else {
            p.frame_inactive
        };
        Frame::NONE
            .stroke(Stroke::new(f32::from(p.frame_width), rgb(color)))
            .show(ui, |ui| {
                ui.set_min_size(ui.available_size());
                self.frame(ui);
            });
        resize(ui, area);
    }

    pub(super) fn title_bar(&self, ui: &mut Ui) {
        use CaptionButton::*;
        let theme = self.history.preferences.theme;
        let (paper, ink) = self.paper_cycle.colors(&self.history.preferences);
        let p = theme.reader_palette(paper, ink);
        let mac = theme == Theme::MacOs;
        let layout = theme.caption(ui.available_width());
        let maximized = ui.input(|i| i.viewport().maximized.unwrap_or_default());
        let active = ui.input(|i| i.focused);
        Panel::top("window-title")
            .exact_size(layout.height)
            .resizable(false)
            .frame(Frame::NONE)
            .show(ui, |ui| {
                let rect = ui.max_rect();
                if theme == Theme::Light {
                    ui.painter().rect_filled(rect, 0, rgb(p.title));
                } else {
                    paint_caption(ui, rect, theme, active);
                }
                let mut drag = rect;
                if mac {
                    drag.min.x += 78.;
                } else {
                    drag.max.x = rect.left() + layout.buttons[0].1;
                }
                let hit = ui.interact(drag, ui.id().with("drag"), Sense::click_and_drag());
                if hit.double_clicked() {
                    ui.ctx()
                        .send_viewport_cmd(ViewportCommand::Maximized(!maximized));
                } else if hit.drag_started_by(egui::PointerButton::Primary) {
                    ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
                }
                let title = if self.reader.is_some() {
                    self.history
                        .current()
                        .display_name()
                        .trim_end_matches(".txt")
                        .to_owned()
                } else {
                    "TXT 小说阅读器".to_owned()
                };
                let text_rect = if mac {
                    rect.shrink2(vec2(84., 0.))
                } else {
                    drag.shrink2(vec2(10., 0.))
                };
                let pos = if mac {
                    text_rect.center()
                } else {
                    text_rect.left_center()
                };
                let mut inset = 0.;
                if theme == Theme::Xp
                    && let Some(icon) = &self.icon
                {
                    let area = Rect::from_center_size(pos + vec2(9., 0.), vec2(20., 20.));
                    ui.painter().image(
                        icon.id(),
                        area,
                        Rect::from_min_max(pos2(0., 0.), pos2(1., 1.)),
                        Color32::WHITE,
                    );
                    inset = 26.;
                }
                ui.painter().with_clip_rect(text_rect).text(
                    pos + vec2(inset, 0.),
                    if mac {
                        Align2::CENTER_CENTER
                    } else {
                        Align2::LEFT_CENTER
                    },
                    title,
                    FontId::proportional(14.),
                    rgb(p.title_text),
                );
                let group_hovered = ui.input(|i| {
                    i.pointer
                        .hover_pos()
                        .is_some_and(|pos| rect.contains(pos) && pos.x < rect.left() + 76.)
                });
                for (button, x) in layout.buttons {
                    let center = pos2(rect.left() + x + layout.button_width / 2., rect.center().y);
                    let bounds = Rect::from_center_size(
                        center,
                        vec2(layout.button_width, layout.button_height),
                    );
                    let key = ui.interact(bounds, ui.id().with(button), Sense::click());
                    let (label, command) = match button {
                        Close => ("关闭", ViewportCommand::Close),
                        Maximize => (
                            if maximized { "还原" } else { "最大化" },
                            ViewportCommand::Maximized(!maximized),
                        ),
                        Minimize => ("最小化", ViewportCommand::Minimized(true)),
                    };
                    if key.clicked() {
                        #[cfg(all(feature = "tray", target_os = "linux"))]
                        if button == Close
                            && self.tray.as_ref().is_some_and(|tray| tray.hide(ui.ctx()))
                        {
                            continue;
                        }
                        ui.ctx().send_viewport_cmd(command);
                    }
                    let hover = key.hovered();
                    key.on_hover_text(label);
                    let paint = ui.painter();
                    let mut ink = rgb(p.title_text);
                    if mac {
                        let fill = if active || group_hovered {
                            rgb(button.light())
                        } else {
                            Color32::from_gray(200)
                        };
                        paint.circle(center, 7., fill, Stroke::new(1., fill.gamma_multiply(0.8)));
                        if !group_hovered {
                            continue;
                        }
                    } else if theme == Theme::Xp {
                        let fill = match (button, hover) {
                            (Close, true) => 0xe86f48,
                            (Close, false) => 0xd9572f,
                            (_, true) => 0x5a8df0,
                            _ => 0x3a72e6,
                        };
                        paint.rect(
                            bounds,
                            3,
                            rgb(fill),
                            Stroke::new(1., ink),
                            StrokeKind::Inside,
                        );
                    } else if hover {
                        let fill = if button == Close {
                            ink = Color32::WHITE;
                            0xc42b1c
                        } else {
                            p.hover
                        };
                        paint.rect_filled(bounds, 0, rgb(fill));
                    }
                    let pen = Stroke::new(if theme == Theme::Xp { 2. } else { 1.25 }, ink);
                    let size = if mac { 3.5 } else { 5. };
                    let h = vec2(size, 0.);
                    let v = vec2(0., size);
                    match button {
                        Close => {
                            paint.line_segment([center - h - v, center + h + v], pen);
                            paint.line_segment([center - h + v, center + h - v], pen);
                        }
                        Minimize => {
                            let y = if mac { center } else { center + v };
                            paint.line_segment([y - h, y + h], pen);
                        }
                        Maximize if mac => {
                            paint.line_segment([center - h, center + h], pen);
                            paint.line_segment([center - v, center + v], pen);
                        }
                        Maximize => {
                            let square = Rect::from_center_size(center, vec2(10., 10.));
                            if maximized {
                                paint.rect_stroke(
                                    square.translate(vec2(2., -2.)),
                                    0,
                                    pen,
                                    StrokeKind::Inside,
                                );
                            }
                            paint.rect_stroke(square, 0, pen, StrokeKind::Inside);
                        }
                    }
                }
            });
    }
}
