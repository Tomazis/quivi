use super::*;
#[derive(Default)]
pub(super) struct Drag {
    pub source: Option<usize>,
    pub rects: Vec<Rect>,
    pub strip: Option<Rect>,
    pub canvas: Option<Rect>,
}
#[derive(Clone, Copy, Debug, PartialEq)]
enum Zone {
    Insert(usize),
    Center,
    Side { vertical: bool, first: bool },
}
pub(super) fn halves(bounds: Rect, vertical: bool) -> (Rect, Rect) {
    let axis = usize::from(vertical);
    let mut first = bounds;
    let mut second = bounds;
    first.max[axis] = bounds.center()[axis] - 2.;
    second.min[axis] = bounds.center()[axis] + 2.;
    (first, second)
}
fn zone(bounds: Rect, point: Pos2) -> (Zone, Rect) {
    let relative = (point - bounds.center()) / bounds.size();
    if relative.x.abs().max(relative.y.abs()) < 0.22 {
        return (Zone::Center, bounds);
    }
    let vertical = relative.y.abs() > relative.x.abs();
    let first = relative[usize::from(vertical)] < 0.;
    let (start, end) = halves(bounds, vertical);
    (
        Zone::Side { vertical, first },
        if first { start } else { end },
    )
}
pub(super) fn header(ui: &mut Ui, title: String, active: bool, paired: bool) -> (Response, bool) {
    let font = TextStyle::Button.resolve(ui.style());
    let galley = ui
        .painter()
        .layout_no_wrap(title, font, ui.visuals().text_color());
    let (rect, response) =
        ui.allocate_exact_size(vec2(galley.size().x + 42., 27.), Sense::click_and_drag());
    let close = Rect::from_center_size(rect.right_center() - vec2(13., 0.), Vec2::splat(18.));
    let over_close = response
        .hover_pos()
        .is_some_and(|point| close.contains(point));
    let painter = ui.painter();
    if active || response.hovered() || paired {
        painter.rect_filled(
            rect,
            6.,
            if active {
                ui.visuals().selection.bg_fill
            } else {
                ui.visuals().widgets.hovered.bg_fill
            },
        );
    }
    painter.galley(
        rect.left_center() + vec2(9., -galley.size().y * 0.5),
        galley,
        Color32::WHITE,
    );
    if paired || active {
        painter.line_segment(
            [
                rect.left_bottom() + vec2(4., -1.),
                rect.right_bottom() - vec2(4., 1.),
            ],
            Stroke::new(2_f32, Color32::LIGHT_BLUE),
        );
    }
    if response.hovered() && !response.dragged() {
        if over_close {
            painter.circle_filled(close.center(), 9., Color32::from_white_alpha(44));
        }
        painter.text(
            close.center(),
            Align2::CENTER_CENTER,
            "×",
            FontId::proportional(17.),
            ui.visuals().text_color(),
        );
    }
    let clicked = response.clicked() && over_close;
    (response, clicked)
}
impl Tabs {
    pub(super) fn insert_at_pointer(&mut self, point: Pos2) {
        if self
            .drag
            .strip
            .is_some_and(|strip| point.y >= strip.top() && point.y <= strip.bottom() + 4.)
        {
            let insert = self
                .drag
                .rects
                .partition_point(|rect| point.x > rect.center().x);
            self.reorder(self.active, insert.min(self.slots.len()));
        }
    }
    fn reorder(&mut self, source: usize, insert: usize) {
        let destination = insert - usize::from(insert > source);
        if destination == source {
            return;
        }
        let before = self.paired.map(|other| self.active < other);
        let document = self.slots.remove(source);
        self.slots.insert(destination, document);
        let remap = |index: usize| {
            if index == source {
                destination
            } else {
                let shifted = index - usize::from(index > source);
                shifted + usize::from(shifted >= destination)
            }
        };
        self.active = remap(self.active);
        self.paired = self.paired.map(remap);
        if before != self.paired.map(|other| self.active < other) {
            self.reversed = !self.reversed;
        }
        self.reveal = true;
    }
    fn place(&mut self, state: &mut State, source: usize, target: Zone) {
        match target {
            Zone::Insert(insert) => self.reorder(source, insert),
            Zone::Center => {
                self.switch(state, source);
                self.apply(state, Action::Single);
            }
            Zone::Side { vertical, first } => {
                if self.slots.len() < 2 {
                    return;
                }
                let partner = if source != self.active {
                    self.active
                } else {
                    self.paired
                        .unwrap_or_else(|| if source == 0 { 1 } else { source - 1 })
                };
                self.switch(state, source);
                self.apply(state, Action::Pair(partner));
                self.vertical = vertical;
                self.reversed = (source < partner) != first;
            }
        }
    }
    pub(super) fn drag_tab(&mut self, ctx: &Context, state: &mut State) {
        let Some(source) = self.drag.source else {
            return;
        };
        if ctx.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Escape)) {
            self.drag.source = None;
            ctx.stop_dragging();
            return;
        }
        ctx.set_cursor_icon(CursorIcon::Grabbing);
        ctx.request_repaint_after(std::time::Duration::from_millis(16));
        let released = ctx.input(|input| !input.pointer.primary_down())
            || (!cfg!(test) && transfer::released());
        let pointer = ctx.input(|input| input.pointer.interact_pos());
        if released {
            self.drag.source = None;
            ctx.request_repaint();
            if let Some(target) = (!cfg!(test)).then(transfer::external_target).flatten() {
                self.send_tab(ctx, state, source, target);
                return;
            }
        }
        let Some(point) = pointer else { return };
        let painter = ctx.layer_painter(LayerId::new(Order::Tooltip, Id::new("tab-drop")));
        let target = if let Some(strip) = self
            .drag
            .strip
            .filter(|strip| point.y <= strip.bottom() + 4.)
        {
            let insert = self
                .drag
                .rects
                .partition_point(|rect| point.x > rect.center().x);
            let line = self
                .drag
                .rects
                .get(insert)
                .map(|rect| rect.left())
                .or_else(|| self.drag.rects.last().map(|rect| rect.right()))
                .unwrap_or(point.x);
            painter.line_segment(
                [pos2(line, strip.top()), pos2(line, strip.bottom())],
                Stroke::new(3_f32, Color32::LIGHT_BLUE),
            );
            Zone::Insert(insert)
        } else if let Some(bounds) = self.drag.canvas.filter(|bounds| bounds.contains(point)) {
            let (zone, preview) = if self.slots.len() > 1 {
                zone(bounds, point)
            } else {
                (Zone::Center, bounds)
            };
            painter.rect_filled(
                preview,
                5.,
                Color32::from_rgba_unmultiplied(80, 165, 245, 65),
            );
            painter.rect_stroke(
                preview,
                5.,
                Stroke::new(2_f32, Color32::LIGHT_BLUE),
                StrokeKind::Inside,
            );
            zone
        } else {
            return;
        };
        let title = self.slots[source].as_ref().unwrap_or(state).title();
        let galley = painter.layout_no_wrap(title, FontId::proportional(13.), Color32::WHITE);
        let origin = point + vec2(14., 16.);
        painter.rect_filled(
            Rect::from_min_size(origin, galley.size()).expand(6.),
            5.,
            Color32::from_rgb(39, 66, 92),
        );
        painter.galley(origin, galley, Color32::WHITE);
        if released {
            self.place(state, source, target);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn drag_header_to_top_and_reorder() {
        let ctx = Context::default();
        let mut tabs = Tabs::default();
        let mut document = State::default();
        document.zoom = 3.;
        tabs.apply(&mut document, Action::New(None));
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1000., 700.));
        let canvas = screen.shrink(60.);
        tabs.drag.canvas = Some(canvas);
        let frame = |tabs: &mut Tabs, state: &mut State, events: Vec<Event>| {
            let _ = ctx.run(
                RawInput {
                    screen_rect: Some(screen),
                    events,
                    ..Default::default()
                },
                |ctx| tabs.bar(ctx, state),
            );
        };
        let button = |pos, pressed| Event::PointerButton {
            pos,
            pressed,
            button: PointerButton::Primary,
            modifiers: Modifiers::NONE,
        };
        frame(&mut tabs, &mut document, vec![]);
        frame(&mut tabs, &mut document, vec![]);
        let start = tabs.drag.rects[0].center();
        let top = canvas.center_top() + vec2(0., 20.);
        frame(
            &mut tabs,
            &mut document,
            vec![Event::PointerMoved(start), button(start, true)],
        );
        frame(&mut tabs, &mut document, vec![Event::PointerMoved(top)]);
        assert_eq!(tabs.drag.source, Some(0));
        frame(&mut tabs, &mut document, vec![button(top, false)]);
        assert_eq!(tabs.paired, Some(1));
        assert!(tabs.vertical && !tabs.reversed);
        assert_eq!(document.zoom, 3.);
        tabs.reorder(0, 2);
        assert_eq!(tabs.active, 1);
        assert_eq!(tabs.paired, Some(0));
        assert!(tabs.reversed);
        tabs.insert_at_pointer(start - vec2(4., 0.));
        assert_eq!(tabs.active, 0);
        tabs.place(&mut document, 0, Zone::Center);
        assert_eq!(tabs.paired, None);
        tabs.drag.source = Some(0);
        frame(
            &mut tabs,
            &mut document,
            vec![Event::Key {
                key: Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            }],
        );
        assert!(tabs.drag.source.is_none());
        assert_eq!(tabs.slots.len(), 2);
        let close = tabs.drag.rects[0].right_center() - vec2(13., 0.);
        frame(&mut tabs, &mut document, vec![Event::PointerMoved(close)]);
        frame(&mut tabs, &mut document, vec![button(close, true)]);
        frame(&mut tabs, &mut document, vec![button(close, false)]);
        assert_eq!(tabs.slots.len(), 1);
    }
    #[test]
    fn edges_have_independent_drop_zones() {
        let rect = Rect::from_min_size(Pos2::ZERO, vec2(800., 500.));
        for (point, vertical, first) in [
            (rect.left_center(), false, true),
            (rect.right_center(), false, false),
            (rect.center_top(), true, true),
            (rect.center_bottom(), true, false),
        ] {
            let (target, preview) = zone(rect, point);
            assert_eq!(target, Zone::Side { vertical, first });
            assert!(preview.contains(point));
        }
        assert_eq!(zone(rect, rect.center()).0, Zone::Center);
    }
}
