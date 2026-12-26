use cosmic_text::{Attrs, Buffer, Color, FontSystem, Metrics, Shaping, SwashCache, Wrap};
use tiny_skia::{Paint, Pixmap, Rect, Transform};
use txtreader_core::Screen;

#[derive(Clone, Copy)]
pub struct Bounds(pub f32, pub f32, pub f32, pub f32);

impl Bounds {
    pub fn contains(self, (x, y): (f32, f32)) -> bool {
        x >= self.0 && x < self.0 + self.2 && y >= self.1 && y < self.1 + self.3
    }
}

fn rgb(color: u32) -> Color {
    let [_, r, g, b] = color.to_be_bytes();
    Color::rgb(r, g, b)
}

pub struct TextStyle {
    pub size: f32,
    pub stride: f32,
    pub tracking: f32,
    pub ink: u32,
}

pub struct Canvas {
    pub pixels: Pixmap,
    pub scale: f32,
    fonts: FontSystem,
    cache: SwashCache,
}

impl Canvas {
    pub fn new() -> Self {
        Self {
            pixels: Pixmap::new(1, 1).unwrap(),
            scale: 1.,
            fonts: FontSystem::new(),
            cache: SwashCache::new(),
        }
    }
    pub fn fill(&mut self, Bounds(x, y, w, h): Bounds, color: u32) {
        let s = self.scale;
        let Some(rect) = Rect::from_xywh(x * s, y * s, w * s, h * s) else {
            return;
        };
        let mut paint = Paint::default();
        let [_, r, g, b] = color.to_be_bytes();
        paint.set_color_rgba8(r, g, b, 255);
        self.pixels
            .fill_rect(rect, &paint, Transform::identity(), None);
    }
    pub fn label(&mut self, area: Bounds, text: &str, ink: u32) {
        self.text(
            area,
            text,
            TextStyle {
                size: 14.,
                stride: area.3,
                tracking: 0.,
                ink,
            },
            None,
        );
    }
    pub fn text(
        &mut self,
        Bounds(x, y, w, h): Bounds,
        text: &str,
        TextStyle {
            size,
            stride,
            tracking,
            ink,
        }: TextStyle,
        page: Option<&Screen>,
    ) {
        if w <= 0. || h <= 0. {
            return;
        }
        let s = self.scale;
        let attrs = Attrs::new().letter_spacing(tracking / size);
        let mut buffer = Buffer::new(&mut self.fonts, Metrics::new(size * s, stride * s));
        buffer.set_size(&mut self.fonts, Some(w * s), Some(h * s));
        buffer.set_wrap(&mut self.fonts, Wrap::Glyph);
        if let Some(page) = page.filter(|p| !p.highlights.is_empty()) {
            let mut spans = Vec::new();
            let mut start = 0;
            for range in &page.highlights {
                spans.push((&text[start..range.start], attrs.clone()));
                let style = if page.active_hit == Some(range.start) {
                    attrs.clone().metadata(2).color(rgb(page.match_fg))
                } else {
                    attrs.clone().metadata(1)
                };
                spans.push((&text[range.clone()], style));
                start = range.end;
            }
            spans.push((&text[start..], attrs.clone()));
            buffer.set_rich_text(&mut self.fonts, spans, &attrs, Shaping::Advanced, None);
        } else {
            buffer.set_text(&mut self.fonts, text, &attrs, Shaping::Advanced, None);
        }
        buffer.shape_until_scroll(&mut self.fonts, false);
        if let Some(page) = page.filter(|p| !p.highlights.is_empty()) {
            for run in buffer.layout_runs() {
                for glyph in run.glyphs {
                    let color = match glyph.metadata {
                        1 => page.match_tint,
                        2 => page.match_bg,
                        _ => continue,
                    };
                    let left = glyph.x.round() / s;
                    let right = (glyph.x + glyph.w).round() / s;
                    let top = run.line_top / s;
                    self.fill(
                        Bounds(
                            x + left,
                            y + top,
                            right.min(w) - left,
                            (run.line_height / s).min(h - top),
                        ),
                        color,
                    );
                }
            }
        }
        let (width, height) = (self.pixels.width() as i32, self.pixels.height() as i32);
        let pixels = self.pixels.data_mut();
        buffer.draw(
            &mut self.fonts,
            &mut self.cache,
            rgb(ink),
            |dx, dy, cw, ch, c| {
                for iy in dy..dy + ch as i32 {
                    let row = iy + (y * s) as i32;
                    if !(0..height).contains(&row) || iy < 0 || iy >= (h * s) as i32 {
                        continue;
                    }
                    for ix in dx..dx + cw as i32 {
                        let col = ix + (x * s) as i32;
                        if !(0..width).contains(&col) || ix < 0 || ix >= (w * s) as i32 {
                            continue;
                        }
                        let offset = 4 * (row as usize * width as usize + col as usize);
                        let alpha = u32::from(c.a());
                        for (dest, src) in
                            pixels[offset..offset + 3]
                                .iter_mut()
                                .zip([c.r(), c.g(), c.b()])
                        {
                            *dest =
                                ((u32::from(src) * alpha + u32::from(*dest) * (255 - alpha) + 127)
                                    / 255) as u8;
                        }
                    }
                }
            },
        );
    }
}
