use super::{Message, font, rgb};
use iced::{
    Color, Fill, Length, Point, Rectangle, Renderer, Size, Theme,
    advanced::{
        Layout, Renderer as _, Widget,
        graphics::text::{Paragraph, cosmic_text::Cursor},
        layout, mouse, renderer,
        text::{LineHeight, Paragraph as _, Renderer as _, Shaping, Span, Text, Wrapping},
        widget::Tree,
    },
};
use std::ops::Range;
use txtreader_core::{Screen, tracking::TrackedText};

struct Block {
    paragraph: Paragraph,
    start: usize,
    top: f32,
    ink: Color,
}

#[derive(Default)]
pub(super) struct Page {
    blocks: Vec<Block>,
    tracked: TrackedText,
    highlights: Vec<(Range<usize>, bool)>,
    pub selection: Range<usize>,
}

impl Page {
    pub fn layout(s: &Screen, width: f32, height: f32) -> Self {
        let tracked = TrackedText::for_screen(s);
        let active = s
            .highlights
            .iter()
            .find(|r| Some(r.start) == s.active_hit)
            .map(|r| tracked.display(r.clone()));
        let mut blocks = Vec::new();
        let mut start = 0;
        let mut top = s.heading_space();
        let mut end = None;
        for content in tracked.text.split('\n') {
            let offset = tracked.source(start..start).start;
            let heading = s.headings.binary_search(&offset).is_ok();
            let mut spans: Vec<Span<'_, ()>> = vec![];
            if let Some(range) = &active {
                let from = range.start.saturating_sub(start);
                let to = range.end.saturating_sub(start).min(content.len());
                if from < to {
                    spans.push(Span::new(&content[..from]));
                    spans.push(Span::new(&content[from..to]).color(rgb(s.match_fg)));
                    spans.push(Span::new(&content[to..]));
                }
            }
            if spans.is_empty() {
                spans.push(Span::new(content));
            }
            let paragraph = Paragraph::with_spans(Text {
                content: &spans,
                bounds: Size::new(width, f32::INFINITY),
                size: s.font_size.into(),
                line_height: LineHeight::Absolute(s.line_height().into()),
                font: iced::Font {
                    weight: if heading {
                        iced::font::Weight::Normal
                    } else {
                        iced::font::Weight::Light
                    },
                    ..font(s)
                },
                align_x: Default::default(),
                align_y: iced::alignment::Vertical::Top,
                shaping: Shaping::Advanced,
                wrapping: Wrapping::WordOrGlyph,
            });
            if end.is_none() {
                end = paragraph
                    .buffer()
                    .layout_runs()
                    .skip(usize::from(start == 0))
                    .find(|run| top + run.line_top + run.line_height > height)
                    .map(|run| {
                        let lo = start + run.glyphs.iter().map(|g| g.start).min().unwrap_or(0);
                        tracked.source(lo..lo).start
                    });
            }
            let advance = paragraph.min_height() + s.paragraph_gap();
            blocks.push(Block {
                paragraph,
                start,
                top,
                ink: rgb(if heading { s.heading_ink } else { s.ink }),
            });
            start += content.len() + 1;
            top += advance;
            if top > height + s.line_height() && end.is_some() {
                break;
            }
        }
        s.report_visible(end.unwrap_or(s.body.len()));
        let highlights = s
            .highlights
            .iter()
            .map(|hit| {
                (
                    tracked.display(hit.clone()),
                    Some(hit.start) == s.active_hit,
                )
            })
            .collect();
        Self {
            blocks,
            tracked,
            highlights,
            selection: 0..0,
        }
    }

    fn block(&self, y: f32) -> Option<&Block> {
        let index = self.blocks.partition_point(|b| b.top <= y);
        self.blocks.get(index.saturating_sub(1))
    }

    pub fn hit(&self, p: Point) -> Option<usize> {
        let b = self.block(p.y)?;
        let cursor = b.paragraph.buffer().hit(p.x, p.y - b.top)?;
        let i = b.start + cursor.index;
        Some(self.tracked.source(i..i).start)
    }

    pub fn line(&self, y: f32) -> Option<Range<usize>> {
        let b = self.block(y)?;
        let run = b
            .paragraph
            .buffer()
            .layout_runs()
            .find(|r| (r.line_top..r.line_top + r.line_height).contains(&(y - b.top)))?;
        let lo = run.glyphs.iter().map(|g| g.start).min()?;
        let hi = run.glyphs.iter().map(|g| g.end).max()?;
        Some(self.tracked.source(b.start + lo..b.start + hi))
    }
}

pub(super) struct Surface<'a>(pub &'a Page, pub &'a Screen);

impl Widget<Message, Theme, Renderer> for Surface<'_> {
    fn size(&self) -> Size<Length> {
        Size::new(Fill, Fill)
    }

    fn layout(&mut self, _: &mut Tree, _: &Renderer, limits: &layout::Limits) -> layout::Node {
        layout::Node::new(limits.max())
    }

    fn draw(
        &self,
        _: &Tree,
        renderer: &mut Renderer,
        _: &Theme,
        _: &renderer::Style,
        layout: Layout<'_>,
        _: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let Some(clip) = layout.bounds().intersection(viewport) else {
            return;
        };
        let page = self.0;
        let selection = (page.tracked.display(page.selection.clone()), false);
        let active = rgb(self.1.match_bg);
        let tint = rgb(self.1.match_tint);
        renderer.with_layer(clip, |renderer| {
            for block in &page.blocks {
                let pos = Point::new(
                    layout.bounds().x,
                    layout.bounds().y + block.top - self.1.scroll_y,
                );
                if pos.y >= clip.y + clip.height {
                    break;
                }
                for run in block.paragraph.buffer().layout_runs() {
                    let y = pos.y + run.line_top;
                    if y > clip.y + clip.height {
                        break;
                    }
                    let cursor = |at: usize| {
                        Cursor::new(0, at.saturating_sub(block.start).min(run.text.len()))
                    };
                    for (range, is_active) in page.highlights.iter().chain([&selection]) {
                        if range.is_empty()
                            || range.end <= block.start
                            || range.start >= block.start + run.text.len()
                        {
                            continue;
                        }
                        if let Some((left, width)) =
                            run.highlight(cursor(range.start), cursor(range.end))
                        {
                            let height = self.1.text_height().min(run.line_height);
                            let bounds = Rectangle {
                                x: pos.x + left,
                                y: y + (run.line_height - height) * 0.5,
                                width,
                                height,
                            };
                            renderer.fill_quad(
                                renderer::Quad {
                                    bounds,
                                    ..Default::default()
                                },
                                if *is_active { active } else { tint },
                            );
                        }
                    }
                }
                renderer.fill_paragraph(&block.paragraph, pos, block.ink, clip);
            }
        });
    }
}
