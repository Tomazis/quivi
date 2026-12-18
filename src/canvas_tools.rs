use super::*;

const ACTIONS: &[(&str, &str)] = &[
    ("Zoom out", "Zoom out"),
    ("Zoom in", "Zoom in"),
    ("Reset zoom and position", "Reset"),
    ("Canvas", "Open image"),
    ("Metadata", "Metadata"),
    ("Combine & split", "Layout"),
    ("Full screen", "Fullscreen"),
];

fn draw_icon(painter: &Painter, center: Pos2, index: usize, color: Color32) {
    let stroke = Stroke::new(1.7_f32, color);
    let line = |start: Vec2, end: Vec2| {
        painter.line_segment([center + start, center + end], stroke);
    };
    let frame = |offset: Vec2, size: Vec2| {
        painter.rect_stroke(
            Rect::from_center_size(center + offset, size),
            2.,
            stroke,
            StrokeKind::Inside,
        );
    };
    match index {
        0 | 1 => {
            line(vec2(-6., 0.), vec2(6., 0.));
            if index == 1 {
                line(vec2(0., -6.), vec2(0., 6.))
            }
        }
        2 => {
            painter.circle_stroke(center, 6., stroke);
            painter.circle_filled(center, 1.8, color);
            for axis in [Vec2::X, Vec2::Y, -Vec2::X, -Vec2::Y] {
                line(axis * 5., axis * 9.)
            }
        }
        3 => {
            frame(Vec2::ZERO, vec2(18., 15.));
            line(vec2(-7., 4.), vec2(-2., -1.));
            line(vec2(-2., -1.), vec2(5., 6.));
            painter.circle_filled(center + vec2(4., -3.), 1.6, color);
        }
        4 => {
            painter.circle_stroke(center, 8., stroke);
            painter.circle_filled(center - vec2(0., 4.), 1.2, color);
            line(vec2(0., -1.), vec2(0., 5.))
        }
        5 => {
            frame(vec2(-5., 0.), vec2(8., 16.));
            frame(vec2(5., -4.5), vec2(8., 7.));
            frame(vec2(5., 4.5), vec2(8., 7.));
        }
        _ => {
            for horizontal in [-1., 1.] {
                for vertical in [-1., 1.] {
                    let corner = vec2(8. * horizontal, 8. * vertical);
                    line(corner, corner - vec2(5. * horizontal, 0.));
                    line(corner, corner - vec2(0., 5. * vertical));
                }
            }
        }
    }
}
pub fn toolbar(ctx: &Context, view: Rect, state: &State) -> Option<String> {
    if !state.opts.toolbar || !state.board || view.width() < 58. || view.height() < 62. {
        return None;
    }
    let columns = (((view.width() - 36.) / 34.).floor() as usize).clamp(1, ACTIONS.len());
    let size = vec2(
        columns as f32 * 34. + 10.,
        ACTIONS.len().div_ceil(columns) as f32 * 34. + 10.,
    );
    let bounds = Rect::from_min_size(view.right_top() + vec2(-size.x - 14., 14.), size);
    let hovered = ctx
        .pointer_hover_pos()
        .is_some_and(|position| bounds.contains(position));
    let opacity = 0.52 + 0.48 * ctx.animate_bool_with_time(Id::new("tools-fade"), hovered, 0.16);
    let mut action = None;
    Area::new(Id::new("canvas-tools"))
        .fixed_pos(bounds.min)
        .movable(false)
        .order(Order::Middle)
        .show(ctx, |ui| {
            ui.set_opacity(opacity);
            let (panel, _) = ui.allocate_exact_size(size, Sense::hover());
            ui.painter()
                .rect_filled(panel, 13., Color32::from_rgb(34, 39, 47));
            ui.painter().rect_stroke(
                panel,
                13.,
                Stroke::new(1_f32, Color32::from_gray(88)),
                StrokeKind::Inside,
            );
            for (index, &(command, tip)) in ACTIONS.iter().enumerate() {
                let center = panel.min
                    + vec2(
                        22. + 34. * (index % columns) as f32,
                        22. + 34. * (index / columns) as f32,
                    );
                let rect = Rect::from_center_size(center, Vec2::splat(32.));
                let response = ui
                    .interact(rect, ui.id().with(command), Sense::click())
                    .on_hover_text(state.tr(tip));
                if response.hovered()
                    || (index == 4 && state.info)
                    || (index == 5 && state.join)
                    || (index == 6 && state.full)
                {
                    ui.painter()
                        .rect_filled(rect, 8., Color32::from_rgb(43, 101, 135));
                }
                draw_icon(ui.painter(), center, index, Color32::WHITE);
                if response.clicked() {
                    action = Some(command.to_owned());
                }
            }
        });
    action
}
