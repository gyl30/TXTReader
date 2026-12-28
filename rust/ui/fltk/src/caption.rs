use fltk::{
    app, draw,
    enums::{Align, Color, Cursor, Event, Font},
    frame::Frame,
    prelude::*,
    window::Window,
};
use txtreader_core::{
    Screen,
    theme::{CaptionButton, Edge, Theme, resize_edge},
    toolbar::{MIN_HEIGHT, MIN_WIDTH},
};

pub fn paint(frame: &mut Frame, screen: &Screen) {
    let theme = screen.theme;
    let p = theme.reader_palette(screen.paper, screen.ink);
    let title = screen.title.clone();
    frame.draw(move |f| {
        let layout = theme.caption(f.w() as f32);
        let stops = theme.title_stops(true);
        for i in 0..f.h() {
            let t = i as f32 / (f.h() - 1).max(1) as f32;
            let color =
                stops
                    .windows(2)
                    .find(|v| v[1].0 >= t)
                    .map_or(Color::from_hex(p.title), |v| {
                        Color::color_average(
                            Color::from_hex(v[0].1),
                            Color::from_hex(v[1].1),
                            (v[1].0 - t) / (v[1].0 - v[0].0),
                        )
                    });
            draw::set_draw_color(color);
            draw::draw_line(f.x(), f.y() + i, f.x() + f.w() - 1, f.y() + i);
        }
        draw::set_font(Font::HelveticaBold, 14);
        draw::set_draw_color(Color::from_hex(p.title_text));
        let mac = theme == Theme::MacOs;
        draw::draw_text2(
            &title.replace('@', "@@"),
            f.x() + if mac { 84 } else { 10 },
            f.y(),
            f.w() - 168,
            f.h(),
            Align::Clip | Align::Inside | if mac { Align::Center } else { Align::Left },
        );
        for (button, left) in layout.buttons {
            let x = f.x() + left as i32;
            let width = layout.button_width as i32;
            let cx = x + width / 2;
            let cy = f.y() + f.h() / 2;
            if mac {
                draw::set_draw_color(Color::from_hex(0x999999));
                draw::draw_pie(cx - 8, cy - 8, 16, 16, 0., 360.);
                draw::set_draw_color(Color::from_hex(button.light()));
                draw::draw_pie(cx - 7, cy - 7, 14, 14, 0., 360.);
                continue;
            }
            if theme == Theme::Xp {
                let height = layout.button_height as i32;
                draw::draw_rect_fill(
                    x,
                    cy - height / 2,
                    width,
                    height,
                    Color::from_hex(if button == CaptionButton::Close {
                        0xe25834
                    } else {
                        0x3679da
                    }),
                );
                draw::set_draw_color(Color::White);
                draw::draw_rect(x, cy - height / 2, width, height);
            }
            match button {
                CaptionButton::Close => {
                    draw::draw_line(cx - 5, cy - 5, cx + 5, cy + 5);
                    draw::draw_line(cx + 5, cy - 5, cx - 5, cy + 5);
                }
                CaptionButton::Minimize => draw::draw_line(cx - 5, cy + 4, cx + 5, cy + 4),
                CaptionButton::Maximize => draw::draw_rect(cx - 5, cy - 5, 11, 11),
            }
        }
    });
    frame.redraw();
}

struct Drag {
    edge: Option<Edge>,
    origin: (i32, i32),
    bounds: (i32, i32, i32, i32),
}

#[derive(Default)]
pub struct Gesture {
    drag: Option<Drag>,
    pressed: Option<CaptionButton>,
}

fn maximize(win: &mut Window) {
    if win.maximize_active() {
        win.un_maximize()
    } else {
        win.maximize()
    }
}

impl Gesture {
    pub fn event(&mut self, win: &mut Window, frame: &Frame, theme: Theme, e: Event) -> bool {
        use Edge::*;
        if win.fullscreen_active() {
            return false;
        }
        let x = app::event_x();
        let y = app::event_y();
        let edge = resize_edge(x as f32, y as f32, win.w() as f32, win.h() as f32)
            .filter(|_| !win.maximize_active());
        let button = || {
            let layout = theme.caption(frame.w() as f32);
            layout.buttons.into_iter().find_map(|(button, left)| {
                let start = frame.x() + left as i32;
                ((start..start + layout.button_width as i32).contains(&x)
                    && (frame.y()..frame.y() + frame.h()).contains(&y))
                .then_some(button)
            })
        };
        match e {
            Event::Push
                if app::event_button() == 1 && (edge.is_some() || y < frame.y() + frame.h()) =>
            {
                self.pressed = button().filter(|_| edge.is_none());
                if self.pressed.is_none() {
                    if app::event_clicks() && edge.is_none() {
                        maximize(win)
                    } else if !win.maximize_active() {
                        self.drag = Some(Drag {
                            edge,
                            origin: (app::event_x_root(), app::event_y_root()),
                            bounds: (win.x(), win.y(), win.w(), win.h()),
                        });
                    }
                }
                true
            }
            Event::Move | Event::Leave => {
                win.set_cursor(match edge.filter(|_| e != Event::Leave) {
                    Some(North | South) => Cursor::NS,
                    Some(East | West) => Cursor::WE,
                    Some(NorthWest | SouthEast) => Cursor::NWSE,
                    Some(NorthEast | SouthWest) => Cursor::NESW,
                    _ => Cursor::Default,
                });
                edge.is_some()
            }
            Event::Drag => {
                let Some(Drag {
                    edge,
                    origin: (sx, sy),
                    bounds: (x, y, w, h),
                }) = self.drag
                else {
                    return self.pressed.is_some();
                };
                let dx = app::event_x_root() - sx;
                let dy = app::event_y_root() - sy;
                if let Some(edge) = edge {
                    let left = matches!(edge, NorthWest | West | SouthWest);
                    let top = matches!(edge, NorthWest | North | NorthEast);
                    let width = (w + if left {
                        -dx
                    } else if matches!(edge, North | South) {
                        0
                    } else {
                        dx
                    })
                    .max(MIN_WIDTH as i32);
                    let height = (h + if top {
                        -dy
                    } else if matches!(edge, East | West) {
                        0
                    } else {
                        dy
                    })
                    .max(MIN_HEIGHT as i32);
                    win.resize(
                        if left { x + w - width } else { x },
                        if top { y + h - height } else { y },
                        width,
                        height,
                    );
                } else {
                    win.set_pos(x + dx, y + dy)
                }
                true
            }
            Event::Released if self.drag.take().is_some() => {
                win.set_cursor(Cursor::Default);
                true
            }
            Event::Released if self.pressed.is_some() => {
                if let Some(pressed) = self.pressed.take().filter(|v| Some(*v) == button()) {
                    match pressed {
                        CaptionButton::Close => win.do_callback(),
                        CaptionButton::Minimize => win.iconize(),
                        CaptionButton::Maximize => maximize(win),
                    }
                }
                true
            }
            _ => false,
        }
    }
}
