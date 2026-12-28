//! One Parley layout drives painting, selection and hit testing on the reading surface.
use super::{
    State, color,
    events::{Events, Input},
};
use std::{ops::Range, sync::Arc};
use txtreader_core::{Screen, tracking::TrackedText};
use xilem::{
    Color, Pod, ViewCtx,
    core::{MessageContext, MessageResult, Mut, View, ViewMarker},
    masonry::{
        accesskit::{Node, NodeId, Role},
        core::{
            AccessCtx, BoxConstraints, BrushIndex, ChildrenIds, EventCtx, LayoutCtx, PaintCtx,
            PointerButton, PointerButtonEvent, PointerEvent, PointerUpdate, PropertiesMut,
            PropertiesRef, RegisterCtx, StyleProperty, TextEvent, Widget, WidgetId,
            keyboard::{Key, KeyState},
        },
        kurbo::{Affine, Size},
        parley::{
            Affinity, Cursor, Layout, LayoutAccessibility, PositionedLayoutItem, Selection,
            style::LineHeight,
        },
        peniko::Fill,
        util::bounding_box_to_rect,
        vello::{Glyph, Scene},
    },
};

#[derive(Debug)]
pub(super) enum Interaction {
    Context {
        line: Range<usize>,
        selected: bool,
        revision: u64,
    },
    Dismiss,
}

#[derive(Clone)]
pub(super) struct Page {
    source: Arc<str>,
    tracked: Arc<TrackedText>,
    visible: txtreader_core::VisiblePage,
    events: Events,
    revision: u64,
    family: String,
    hits: Arc<[Range<usize>]>,
    headings: Arc<[Range<usize>]>,
    heading_ink: Color,
    heading_space: f32,
    paragraph_gap: f32,
    active: Option<usize>,
    size: f32,
    scroll_y: f32,
    line_height: f32,
    tracking: f32,
    ink: Color,
    current: Color,
    foreground: Color,
    tint: Color,
    selection: Color,
}

impl Page {
    pub(super) fn take(screen: &mut Screen, events: Events) -> Self {
        let tracked = Arc::new(TrackedText::for_page(screen, 0.));
        let hits: Arc<[_]> = screen
            .highlights
            .iter()
            .map(|r| tracked.display(r.clone()))
            .collect();
        let active = screen.active_hit.map(|i| tracked.display(i..i).start);
        Self {
            revision: screen.body_revision,
            visible: screen.visible.clone(),
            events,
            family: screen.font_family.clone(),
            headings: screen
                .heading_ranges()
                .map(|range| tracked.display(range))
                .collect(),
            heading_ink: color(screen.heading_ink),
            heading_space: screen.heading_space(),
            paragraph_gap: screen.paragraph_gap(),
            source: std::mem::take(&mut screen.body).into(),
            tracked,
            hits,
            active,
            size: screen.font_size,
            scroll_y: screen.scroll_y,
            line_height: screen.line_height(),
            tracking: screen.letter_spacing,
            ink: color(screen.ink),
            current: color(screen.match_bg),
            foreground: color(screen.match_fg),
            tint: color(screen.match_tint),
            selection: color(screen.match_bg).with_alpha(0.35),
        }
    }

    fn selected(&self, selection: Selection) -> String {
        self.source[self.tracked.source(selection.text_range())].to_owned()
    }
}

impl ViewMarker for Page {}
impl View<State, (), ViewCtx> for Page {
    type Element = Pod<ReadingText>;
    type ViewState = ();

    fn build(&self, ctx: &mut ViewCtx, _: &mut State) -> (Self::Element, ()) {
        ctx.with_leaf_action_widget(|ctx| {
            ctx.create_pod(ReadingText {
                page: self.clone(),
                layout: Layout::default(),
                offsets: Vec::new(),
                selection: Selection::default(),
                accessibility: LayoutAccessibility::default(),
            })
        })
    }

    fn rebuild(
        &self,
        prev: &Self,
        _: &mut (),
        _: &mut ViewCtx,
        mut el: Mut<'_, Self::Element>,
        state: &mut State,
    ) {
        let changed = self.revision != prev.revision;
        if std::mem::take(&mut state.copy) && !changed && !el.widget.selection.is_collapsed() {
            el.ctx.set_clipboard(self.selected(el.widget.selection));
        }
        if changed {
            el.widget.selection = Selection::default();
        }
        el.widget.page = self.clone();
        if changed
            || self.hits != prev.hits
            || self.active != prev.active
            || self.family != prev.family
            || self.size != prev.size
            || self.line_height != prev.line_height
            || self.tracking != prev.tracking
        {
            el.ctx.request_layout();
        } else if self.scroll_y != prev.scroll_y
            || self.ink != prev.ink
            || self.heading_ink != prev.heading_ink
            || self.tint != prev.tint
            || self.current != prev.current
        {
            el.ctx.request_paint_only();
        }
    }

    fn teardown(&self, _: &mut (), ctx: &mut ViewCtx, el: Mut<'_, Self::Element>) {
        ctx.teardown_leaf(el);
    }
    fn message(
        &self,
        _: &mut (),
        msg: &mut MessageContext,
        _: Mut<'_, Self::Element>,
        state: &mut State,
    ) -> MessageResult<()> {
        match msg.take_message::<Interaction>().map(|m| *m) {
            Some(Interaction::Context {
                line,
                selected,
                revision,
            }) => {
                if state.desktop.screen().scrolling {
                    state.desktop.dispatch(txtreader_core::Action::Auto);
                    state.menu = Some((state.desktop.screen().body_revision, line, selected));
                } else {
                    state.menu = Some((revision, line, selected));
                }
            }
            Some(Interaction::Dismiss) => state.menu = None,
            None => return MessageResult::Stale,
        }
        MessageResult::Action(())
    }
}

pub(super) struct ReadingText {
    page: Page,
    layout: Layout<BrushIndex>,
    offsets: Vec<f32>,
    selection: Selection,
    accessibility: LayoutAccessibility,
}

impl ReadingText {
    fn layout_y(&self, point: f64) -> f32 {
        let y = point as f32 + self.page.scroll_y;
        for (line, &offset) in self.layout.lines().zip(&self.offsets) {
            if y < line.metrics().max_coord + offset {
                return (y - offset).max(line.metrics().min_coord);
            }
        }
        self.layout.height()
    }

    fn range(&self, range: Range<usize>) -> Selection {
        Selection::new(
            Cursor::from_byte_index(&self.layout, range.start, Affinity::Downstream),
            Cursor::from_byte_index(&self.layout, range.end, Affinity::Upstream),
        )
    }
}

impl Widget for ReadingText {
    type Action = Interaction;
    fn register_children(&mut self, _: &mut RegisterCtx<'_>) {}
    fn children_ids(&self) -> ChildrenIds {
        ChildrenIds::new()
    }
    fn accepts_focus(&self) -> bool {
        true
    }

    fn layout(
        &mut self,
        ctx: &mut LayoutCtx<'_>,
        _: &mut PropertiesMut<'_>,
        bc: &BoxConstraints,
    ) -> Size {
        let page = &self.page;
        let (fonts, layouts) = ctx.text_contexts();
        let mut builder = layouts.ranged_builder(fonts, &page.tracked.text, 1., true);
        if !page.family.is_empty() {
            builder.push_default(StyleProperty::from(
                xilem::masonry::parley::FontFamily::Named(page.family.clone().into()),
            ));
        }
        builder.push_default(StyleProperty::FontSize(page.size));
        builder.push_default(StyleProperty::LineHeight(LineHeight::Absolute(
            page.line_height,
        )));
        builder.push_default(StyleProperty::LetterSpacing(page.tracking));
        builder.push_default(StyleProperty::FontWeight(xilem::FontWeight::LIGHT));
        for range in page.headings.iter() {
            builder.push(
                StyleProperty::FontWeight(xilem::FontWeight::NORMAL),
                range.clone(),
            );
            builder.push(StyleProperty::Brush(BrushIndex(2)), range.clone());
        }
        if let Some(start) = page.active
            && let Some(hit) = page.hits.iter().find(|hit| hit.start == start)
        {
            builder.push(StyleProperty::Brush(BrushIndex(1)), hit.clone());
        }
        builder.build_into(&mut self.layout, &page.tracked.text);
        self.layout.break_all_lines(Some(bc.max().width as f32));
        let mut offset = page.heading_space;
        self.offsets.clear();
        for line in self.layout.lines() {
            self.offsets.push(offset);
            if page.tracked.text[line.text_range()].ends_with('\n') {
                offset += page.paragraph_gap;
            }
        }
        let size = bc.constrain(Size::new(
            self.layout.width().into(),
            (self.layout.height() + offset).into(),
        ));
        let end = self
            .layout
            .lines()
            .zip(&self.offsets)
            .skip(1)
            .find(|(line, delta)| line.metrics().max_coord + **delta > size.height as f32)
            .map_or(page.tracked.text.len(), |(line, _)| line.text_range().start);
        if page.visible.report(page.tracked.source(end..end).start) {
            page.events.send(Input::Measured);
        }
        size
    }

    fn paint(&mut self, ctx: &mut PaintCtx<'_>, _: &PropertiesRef<'_>, scene: &mut Scene) {
        let page = &self.page;
        scene.push_clip_layer(Affine::IDENTITY, &ctx.size().to_rect());
        let translate =
            |index: usize| Affine::translate((0., f64::from(self.offsets[index] - page.scroll_y)));
        let mut fill = |selection: Selection, brush: Color| {
            selection.geometry_with(&self.layout, |rect, index| {
                let mut bounds = bounding_box_to_rect(rect);
                let inset = (bounds.height()
                    - f64::from(page.size * txtreader_core::history::FONT_LINE_RATIO))
                .max(0.)
                    * 0.5;
                bounds.y0 += inset;
                bounds.y1 -= inset;
                scene.fill(Fill::NonZero, translate(index), brush, None, &bounds);
            });
        };
        for hit in page.hits.iter() {
            let bg = if Some(hit.start) == page.active {
                page.current
            } else {
                page.tint
            };
            fill(self.range(hit.clone()), bg);
        }
        fill(self.selection, page.selection);
        let brushes = [page.ink, page.foreground, page.heading_ink];
        for (index, line) in self.layout.lines().enumerate() {
            if line.metrics().min_coord + self.offsets[index] - page.scroll_y
                >= ctx.size().height as f32
            {
                break;
            }
            for item in line.items() {
                let PositionedLayoutItem::GlyphRun(glyphs) = item else {
                    continue;
                };
                let run = glyphs.run();
                let skew = run
                    .synthesis()
                    .skew()
                    .map(|angle| Affine::skew(angle.to_radians().tan().into(), 0.));
                let mut x = glyphs.offset();
                scene
                    .draw_glyphs(run.font())
                    .brush(brushes[glyphs.style().brush.0])
                    .hint(true)
                    .transform(translate(index))
                    .glyph_transform(skew)
                    .font_size(run.font_size())
                    .normalized_coords(run.normalized_coords())
                    .draw(
                        Fill::NonZero,
                        glyphs.glyphs().map(|glyph| {
                            let positioned = Glyph {
                                id: glyph.id,
                                x: x + glyph.x,
                                y: glyphs.baseline() - glyph.y,
                            };
                            x += glyph.advance;
                            positioned
                        }),
                    );
            }
        }
        scene.pop_layer();
    }

    fn on_pointer_event(
        &mut self,
        ctx: &mut EventCtx<'_>,
        _: &mut PropertiesMut<'_>,
        event: &PointerEvent,
    ) {
        match event {
            PointerEvent::Down(PointerButtonEvent {
                button: Some(PointerButton::Secondary),
                state,
                ..
            }) => {
                let p = ctx.local_position(state.position);
                let mut line =
                    Selection::line_from_point(&self.layout, p.x as f32, self.layout_y(p.y))
                        .text_range();
                if self.page.tracked.text[line.clone()].ends_with('\n') {
                    line.end -= 1;
                }
                if line.start < self.page.tracked.text.len() {
                    ctx.submit_action::<Interaction>(Interaction::Context {
                        line: self.page.tracked.source(line),
                        selected: !self.selection.is_collapsed(),
                        revision: self.page.revision,
                    });
                }
            }
            PointerEvent::Down(PointerButtonEvent {
                button: None | Some(PointerButton::Primary),
                state,
                ..
            }) => {
                let p = ctx.local_position(state.position);
                let (x, y) = (p.x as f32, self.layout_y(p.y));
                self.selection = match state.count {
                    2 => Selection::word_from_point(&self.layout, x, y),
                    3 => Selection::line_from_point(&self.layout, x, y),
                    _ => Selection::from_point(&self.layout, x, y),
                };
                ctx.submit_action::<Interaction>(Interaction::Dismiss);
                ctx.request_focus();
                ctx.capture_pointer();
            }
            PointerEvent::Move(PointerUpdate { current, .. }) if ctx.is_active() => {
                let p = ctx.local_position(current.position);
                self.selection =
                    self.selection
                        .extend_to_point(&self.layout, p.x as f32, self.layout_y(p.y));
            }
            _ => return,
        }
        ctx.request_paint_only();
    }

    fn on_text_event(
        &mut self,
        ctx: &mut EventCtx<'_>,
        _: &mut PropertiesMut<'_>,
        event: &TextEvent,
    ) {
        let TextEvent::Keyboard(key) = event else {
            return;
        };
        if key.state != KeyState::Down || !(key.modifiers.ctrl() || key.modifiers.meta()) {
            return;
        }
        let Key::Character(c) = &key.key else { return };
        if c.eq_ignore_ascii_case("c") && !self.selection.is_collapsed() {
            ctx.set_clipboard(self.page.selected(self.selection));
        } else if c.eq_ignore_ascii_case("a") {
            self.selection = self.range(0..self.page.tracked.text.len());
            ctx.request_paint_only();
        } else {
            return;
        }
        ctx.set_handled();
    }

    fn accessibility_role(&self) -> Role {
        Role::Document
    }
    fn accessibility(&mut self, ctx: &mut AccessCtx<'_>, _: &PropertiesRef<'_>, node: &mut Node) {
        self.accessibility.build_nodes(
            &self.page.tracked.text,
            &self.layout,
            ctx.tree_update(),
            node,
            || NodeId::from(WidgetId::next()),
            0.,
            f64::from(self.page.heading_space - self.page.scroll_y),
        );
    }
}
