use cosmic_text::{
    Attrs, Buffer, Color, Family, FontSystem, LineIter, Metrics, Scroll, Shaping, SwashCache, Wrap,
};
use std::ops::Range;
use tiny_skia::{Paint, Pixmap, Rect, Transform};
use txtreader_core::{Screen, tracking::TrackedText};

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
    tracked: TrackedText,
    paragraph_gap: f32,
    offsets: Vec<usize>,
    scale: f32,
}
impl Page {
    pub fn hit(&self, (x, y): (f32, f32)) -> Option<usize> {
        let y = (y - self.bounds.1) * self.scale;
        let row = self.buffer.layout_runs().find(|run| {
            y < run.line_top + run.line_height + run.line_i as f32 * self.paragraph_gap
        })?;
        let cursor = self.buffer.hit(
            (x - self.bounds.0) * self.scale,
            row.line_top + row.line_height * 0.5,
        )?;
        let i = self.offsets.get(cursor.line)? + cursor.index;
        Some(self.tracked.source(i..i).start)
    }
    pub fn line(&self, y: f32) -> Option<Range<usize>> {
        let y = (y - self.bounds.1) * self.scale;
        let run = self.buffer.layout_runs().find(|run| {
            let top = run.line_top + run.line_i as f32 * self.paragraph_gap;
            y >= top && y < top + run.line_height
        })?;
        let start = *self.offsets.get(run.line_i)?;
        let first = run.glyphs.iter().map(|g| g.start).min().unwrap_or(0);
        let last = run.glyphs.iter().map(|g| g.end).max().unwrap_or(0);
        Some(self.tracked.source(start + first..start + last))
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
        let tracked = page
            .filter(|s| s.loaded)
            .map(|s| TrackedText::for_page(s, 0.))
            .unwrap_or_default();
        let text = if tracked.text.is_empty() {
            text
        } else {
            &tracked.text
        };
        let s = self.scale;
        let mut attrs = Attrs::new().letter_spacing(tracking / size);
        if let Some(p) = page.filter(|p| !p.font_family.is_empty()) {
            attrs = attrs.family(Family::Name(&p.font_family));
        }
        let mut buffer = Buffer::new(&mut self.fonts, Metrics::new(size * s, stride * s));
        let layout_height = if page.is_some() { h + stride } else { h };
        buffer.set_size(&mut self.fonts, Some(w * s), Some(layout_height * s));
        buffer.set_wrap(
            &mut self.fonts,
            if page.is_some() {
                Wrap::WordOrGlyph
            } else {
                Wrap::None
            },
        );
        if let Some(page) = page.filter(|p| !p.highlights.is_empty()) {
            let mut spans = Vec::new();
            let mut start = 0;
            for hit in &page.highlights {
                let range = tracked.display(hit.clone());
                spans.push((&text[start..range.start], attrs.clone()));
                let style = if page.active_hit == Some(hit.start) {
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
        let paragraph_gap = page.map_or(0., |p| (p.paragraph_gap() * s).round());
        let mut offsets = Vec::new();
        if let Some(page) = page.filter(|p| p.loaded) {
            offsets.extend(LineIter::new(text).map(|(range, _)| range.start));
            offsets.push(text.len());
            let selection = self.selection.start.min(self.selection.end)
                ..self.selection.start.max(self.selection.end);
            let selection = tracked.display(selection);
            let mut end = text.len();
            for run in buffer.layout_runs() {
                let Some(&start) = offsets.get(run.line_i) else {
                    continue;
                };
                let row_y = run.line_top + paragraph_gap * run.line_i as f32;
                if end == text.len() && row_y + run.line_height > h * s + 0.5 {
                    let first = start + run.glyphs.iter().map(|g| g.start).min().unwrap_or(0);
                    if tracked.source(first..first).start > 0 {
                        end = first;
                    }
                }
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
                    let inset = (run.line_height
                        - size * s * txtreader_core::history::FONT_LINE_RATIO)
                        .max(0.)
                        * 0.5;
                    let top = ((row_y + inset) / s).max(0.);
                    let bottom = ((row_y + run.line_height - inset) / s).min(h);
                    if bottom <= top {
                        continue;
                    }
                    self.fill(
                        Bounds(x + left, y + top, right.min(w) - left, bottom - top),
                        color,
                    );
                }
            }
            page.report_visible(tracked.source(end..end).start);
        }
        let (width, height) = (self.pixels.width() as i32, self.pixels.height() as i32);
        let pixels = self.pixels.data_mut();
        for run in buffer.layout_runs() {
            let baseline = (run.line_y + run.line_i as f32 * paragraph_gap).round() as i32;
            let ink = page
                .filter(|p| {
                    p.heading_ink != ink
                        && offsets.get(run.line_i).is_some_and(|&at| {
                            p.headings
                                .binary_search(&tracked.source(at..at).start)
                                .is_ok()
                        })
                })
                .map_or(ink, |p| p.heading_ink);
            for glyph in run.glyphs {
                let physical = glyph.physical((0., 0.), 1.);
                self.cache.with_pixels(
                    &mut self.fonts,
                    physical.cache_key,
                    glyph.color_opt.unwrap_or(rgb(ink)),
                    |dx, dy, c| {
                        let ix = dx + physical.x;
                        let iy = dy + physical.y + baseline;
                        let row = iy + (y * s) as i32;
                        let col = ix + (x * s) as i32;
                        if !(0..height).contains(&row)
                            || !(0..width).contains(&col)
                            || !(0..(h * s) as i32).contains(&iy)
                            || !(0..(w * s) as i32).contains(&ix)
                        {
                            return;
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
                    },
                );
            }
        }
        if let Some(page) = page.filter(|p| p.loaded) {
            self.page = Some(Page {
                bounds: Bounds(x, y, w, h),
                buffer,
                tracked,
                paragraph_gap,
                offsets,
                scale: s,
                revision: page.body_revision,
            });
        }
    }
}
