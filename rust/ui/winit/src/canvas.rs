use cosmic_text::{
    Attrs, Buffer, Color, Family, FontSystem, LineIter, Metrics, Scroll, Shaping, SwashCache, Wrap,
};
use std::ops::Range;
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

// Cosmic Text indexes bytes within each paragraph, Desktop indexes the page.
pub struct Page {
    pub revision: u64,
    pub bounds: Bounds,
    buffer: Buffer,
    offsets: Vec<usize>,
    scale: f32,
}
impl Page {
    pub fn hit(&self, (x, y): (f32, f32)) -> Option<usize> {
        let cursor = self.buffer.hit(
            (x - self.bounds.0) * self.scale,
            (y - self.bounds.1) * self.scale,
        )?;
        Some(self.offsets.get(cursor.line)? + cursor.index)
    }
    pub fn line(&self, y: f32) -> Option<Range<usize>> {
        let y = (y - self.bounds.1) * self.scale;
        let run = self
            .buffer
            .layout_runs()
            .find(|r| y >= r.line_top && y < r.line_top + r.line_height)?;
        let start = *self.offsets.get(run.line_i)?;
        let first = run.glyphs.iter().map(|g| g.start).min().unwrap_or(0);
        let last = run.glyphs.iter().map(|g| g.end).max().unwrap_or(0);
        Some(start + first..start + last)
    }
}

pub struct Canvas {
    pub page: Option<Page>,
    pub selection: Range<usize>,
    pub pixels: Pixmap,
    pub scale: f32,
    fonts: FontSystem,
    cache: SwashCache,
}

impl Canvas {
    pub fn new() -> Self {
        Self {
            page: None,
            selection: 0..0,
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
        if let Some(page) = page {
            if !page.loaded
                || self
                    .page
                    .as_ref()
                    .is_none_or(|old| old.revision != page.body_revision)
            {
                self.selection = 0..0;
            }
            self.page = None;
        }
        if w <= 0. || h <= 0. {
            return;
        }
        let s = self.scale;
        let mut attrs = Attrs::new().letter_spacing(tracking / size);
        if let Some(p) = page.filter(|p| !p.font_family.is_empty()) {
            attrs = attrs.family(Family::Name(&p.font_family));
        }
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
        if let Some(page) = page {
            buffer.set_scroll(Scroll {
                vertical: page.scroll_y * s,
                ..Default::default()
            });
        }
        buffer.shape_until_scroll(&mut self.fonts, false);
        let mut offsets = Vec::new();
        if let Some(page) = page.filter(|p| p.loaded) {
            offsets.extend(LineIter::new(text).map(|(range, _)| range.start));
            offsets.push(text.len());
            let selection = self.selection.start.min(self.selection.end)
                ..self.selection.start.max(self.selection.end);
            for run in buffer.layout_runs() {
                let Some(&start) = offsets.get(run.line_i) else {
                    continue;
                };
                for glyph in run.glyphs {
                    let color = if selection.contains(&(start + glyph.start)) {
                        page.match_bg
                    } else {
                        match glyph.metadata {
                            1 => page.match_tint,
                            2 => page.match_bg,
                            _ => continue,
                        }
                    };
                    let left = glyph.x.round() / s;
                    let right = (glyph.x + glyph.w).round() / s;
                    let top = (run.line_top / s).max(0.);
                    let bottom = ((run.line_top + run.line_height) / s).min(h);
                    if bottom <= top {
                        continue;
                    }
                    self.fill(
                        Bounds(x + left, y + top, right.min(w) - left, bottom - top),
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
        if let Some(page) = page.filter(|p| p.loaded) {
            self.page = Some(Page {
                bounds: Bounds(x, y, w, h),
                buffer,
                offsets,
                scale: s,
                revision: page.body_revision,
            });
        }
    }
}
