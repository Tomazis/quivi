use super::*;

const ACTIONS: &[(&str, &str)] = &[
    ("Zoom out", "Zoom out"),
    ("Zoom in", "Zoom in"),
    ("Reset zoom and position", "Reset"),
    ("Canvas", "Open image"),
    ("Metadata", "Metadata"),
    ("Combine & split", "Layout"),
    ("Full screen", "Fullscreen"),
    ("Show spread", "Spread"),
    ("Reverse spread", "Reverse spread"),
    ("Transparency grid", "Transparency grid"),
    ("Previous image", "Previous"),
    ("Next image", "Next"),
    ("Single view", "Single view"),
    ("Pixel comparison", "Compare pixels"),
    ("Arrange canvases", "Arrange canvases"),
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
        7 => {
            frame(Vec2::ZERO, vec2(18., 15.));
            line(vec2(0., -7.), vec2(0., 7.));
        }
        8 => {
            for sign in [-1., 1.] {
                line(vec2(-8. * sign, -3. * sign), vec2(8. * sign, -3. * sign));
                line(vec2(4. * sign, -7. * sign), vec2(8. * sign, -3. * sign));
            }
        }
        9 => {
            frame(Vec2::ZERO, Vec2::splat(16.));
            for offset in [-4., 4.] {
                painter.rect_filled(
                    Rect::from_center_size(center + Vec2::splat(offset), Vec2::splat(7.)),
                    0.,
                    color,
                );
            }
        }
        12 => {
            frame(Vec2::ZERO, vec2(18., 15.));
            line(vec2(-4., 0.), vec2(4., 0.));
        }
        14 => {
            for left in [-5., 5.] {
                for top in [-5., 5.] {
                    frame(vec2(left, top), Vec2::splat(7.));
                }
            }
        }
        13 => {
            for offset in [-3., 3.] {
                frame(Vec2::splat(offset), Vec2::splat(11.));
            }
        }
        10 | 11 => {
            let sign = if index == 10 { -1. } else { 1. };
            for vertical in [-6., 6.] {
                line(vec2(-3. * sign, vertical), vec2(3. * sign, 0.));
            }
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
    let inset = if state.board { 14. } else { 60. };
    if !state.opts.toolbar || view.width() < inset + 64. || view.height() < 62. {
        return None;
    }
    let mut icons = if state.board {
        vec![14, 3, 4, 5, 9, 6]
    } else {
        vec![7, 8, 9, 4, 5, 6]
    };
    if state.in_split {
        icons.splice(0..0, [12, 13]);
    }
    if state.workspace.arranging() {
        icons = vec![14];
    }
    let columns = (((view.width() - inset - 24.) / 34.).floor() as usize).clamp(1, icons.len());
    let size = vec2(
        columns as f32 * 34. + 10.,
        icons.len().div_ceil(columns) as f32 * 34. + 10.,
    );
    let mut action = panel(
        ctx,
        state,
        "canvas-tools",
        &icons,
        columns,
        Rect::from_min_size(view.right_top() - vec2(size.x + inset, -14.), size),
    );
    if !state.workspace.arranging() && view.height() > 225. {
        action = action.or_else(|| {
            panel(
                ctx,
                state,
                "zoom-tools",
                &[1, 2, 0],
                1,
                Rect::from_center_size(view.left_center() + vec2(36., 0.), vec2(44., 112.)),
            )
        });
    }
    if !state.board && view.height() > 128. {
        action = action.or_else(|| {
            panel(
                ctx,
                state,
                "page-tools",
                &[10, 11],
                2,
                Rect::from_center_size(view.center_bottom() - vec2(0., 36.), vec2(78., 44.)),
            )
        });
    }
    action
}
fn panel(
    ctx: &Context,
    state: &State,
    key: &str,
    icons: &[usize],
    columns: usize,
    bounds: Rect,
) -> Option<String> {
    let size = bounds.size();
    let hovered = ctx
        .pointer_hover_pos()
        .is_some_and(|position| bounds.contains(position));
    let opacity = 0.52 + 0.48 * ctx.animate_bool_with_time(Id::new((key, "fade")), hovered, 0.16);
    let mut action = None;
    Area::new(Id::new(key))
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
            for (slot, &index) in icons.iter().enumerate() {
                let (command, tip) = ACTIONS[index];
                let center = panel.min
                    + vec2(
                        22. + 34. * (slot % columns) as f32,
                        22. + 34. * (slot / columns) as f32,
                    );
                let rect = Rect::from_center_size(center, Vec2::splat(32.));
                let response = ui
                    .interact(rect, ui.id().with(command), Sense::click())
                    .on_hover_text(state.tr(if index == 14 && state.workspace.arranging() {
                        "Done"
                    } else {
                        tip
                    }));
                if response.hovered()
                    || (index == 14 && state.workspace.arranging())
                    || (index == 4 && state.info)
                    || (index == 5 && state.join)
                    || (index == 6 && state.full)
                    || (index == 7 && state.opts.spread)
                    || (index == 8 && state.opts.rtl)
                    || (index == 9 && state.opts.checkerboard)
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

pub fn column_slider(ctx: &Context, view: Rect, state: &mut State) -> bool {
    let count = state.grid_count();
    if !state.board || count < 2 || view.width() < 238. || view.height() < 135. {
        return false;
    }
    let width = (view.width() - 28.).min(308.);
    let corner = view.right_bottom() - vec2(14., 14.);
    let bounds = Rect::from_min_size(corner - vec2(width, 42.), vec2(width, 42.));
    let hovered = ctx
        .pointer_hover_pos()
        .is_some_and(|position| bounds.contains(position));
    let mut dragging = false;
    let automatic = state.opts.columns == 0;
    let mut columns = state.column_count(count).min(256);
    let mut requested = None;
    Area::new(Id::new("canvas-columns"))
        .pivot(Align2::RIGHT_BOTTOM)
        .fixed_pos(corner)
        .movable(false)
        .order(Order::Middle)
        .show(ctx, |ui| {
            ui.set_opacity(
                0.58 + 0.42 * ctx.animate_bool_with_time(Id::new("columns-fade"), hovered, 0.16),
            );
            Frame::NONE
                .fill(Color32::from_rgb(34, 39, 47))
                .stroke(Stroke::new(1_f32, Color32::from_gray(88)))
                .corner_radius(13)
                .inner_margin(Margin::symmetric(10, 8))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.;
                        ui.spacing_mut().slider_width = width - 166.;
                        ui.visuals_mut().override_text_color = Some(Color32::WHITE);
                        ui.label(state.tr("Columns"));
                        let slider = ui
                            .add(
                                Slider::new(&mut columns, 1..=count.min(256))
                                    .logarithmic(true)
                                    .show_value(false),
                            )
                            .on_hover_text(state.tr("Canvas columns"));
                        dragging = slider.dragged();
                        if slider.changed() {
                            requested = Some(columns);
                        }
                        let mut display = if automatic && requested.is_none() {
                            state.column_count(count)
                        } else {
                            columns
                        };
                        let number = ui.add(
                            DragValue::new(&mut display)
                                .range(1..=count.min(256))
                                .clamp_existing_to_range(false),
                        );
                        dragging |= number.dragged();
                        if number.changed() {
                            requested = Some(display);
                        }
                        if ui
                            .selectable_label(automatic, state.tr("Auto"))
                            .on_hover_text(state.tr("Automatic"))
                            .clicked()
                        {
                            requested = Some(0);
                        }
                    });
                });
        });
    if let Some(value) = requested {
        state.reflow_columns(value);
        ctx.request_repaint();
    }
    dragging
}
