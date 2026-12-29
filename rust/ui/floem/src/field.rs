use floem::{
    View, ViewId,
    context::{ComputeLayoutCx, EventCx, LayoutCx, PaintCx, StyleCx, UpdateCx},
    event::{Event, EventPropagation},
    kurbo::Rect,
    taffy::tree::NodeId,
    views::TextInput,
};

// Floem 0.2 schedules another cursor repaint every time it paints TextInput,
// even when blurred. Keep the native input and its styling, but let the
// placeholder label show the value when the editor has no focus.
pub(super) struct InputField(pub(super) TextInput);

impl View for InputField {
    fn id(&self) -> ViewId {
        self.0.id()
    }

    fn update(&mut self, cx: &mut UpdateCx, state: Box<dyn std::any::Any>) {
        self.0.update(cx, state)
    }

    fn event_before_children(&mut self, cx: &mut EventCx, event: &Event) -> EventPropagation {
        self.0.event_before_children(cx, event)
    }

    fn style_pass(&mut self, cx: &mut StyleCx) {
        self.0.style_pass(cx)
    }

    fn layout(&mut self, cx: &mut LayoutCx) -> NodeId {
        self.0.layout(cx)
    }

    fn compute_layout(&mut self, cx: &mut ComputeLayoutCx) -> Option<Rect> {
        self.0.compute_layout(cx)
    }

    fn paint(&mut self, cx: &mut PaintCx) {
        if cx.is_focused(self.id()) {
            self.0.paint(cx);
        }
    }
}
