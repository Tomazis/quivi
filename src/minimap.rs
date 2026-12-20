use super::*;

#[derive(Default)]
pub struct Minimap {
    texture: Option<TextureHandle>,
    layout: Option<(usize, usize, [usize; 2])>,
    revision: (usize, u64),
    next_update: f64,
    grab: Option<Vec2>,
}
impl Minimap {
    pub fn invalidate(&mut self) {
        self.layout = None;
        self.grab = None;
    }
}

fn viewport(map: Rect, scale: Vec2, pan: Vec2, size: Vec2) -> Rect {
    Rect::from_center_size(map.center() - pan * scale, size * scale)
}
fn camera(map: Rect, scale: Vec2, target: Pos2) -> Vec2 {
    (map.center() - map.clamp(target)) / scale
}

// Sample no more than one cell per map pixel, even for very long strips.
fn raster(
    files: &[PathBuf],
    cache: &Cache,
    columns: usize,
    rows: usize,
    size: [usize; 2],
) -> ColorImage {
    let [width, height] = size;
    let mut image = ColorImage::new(size, Color32::from_rgb(25, 29, 35));
    for row in 0..rows.min(height) {
        let top = row * height / rows.min(height);
        let bottom = (row + 1) * height / rows.min(height);
        let grid_row = row * rows / rows.min(height);
        for col in 0..columns.min(width) {
            let left = col * width / columns.min(width);
            let right = (col + 1) * width / columns.min(width);
            let grid_col = col * columns / columns.min(width);
            let Some(path) = files.get(grid_row * columns + grid_col) else {
                continue;
            };
            let tile = cache.map_tile(path);
            let extent = right - left;
            let depth = bottom - top;
            let gap = usize::from(extent.min(depth) >= 5);
            let (draw_width, draw_height) = if let Some(source) = tile.filter(|_| gap > 0) {
                let fit = ((extent - gap) as f32 / source.size[0] as f32)
                    .min((depth - gap) as f32 / source.size[1] as f32);
                (
                    (source.size[0] as f32 * fit).round().max(1.) as usize,
                    (source.size[1] as f32 * fit).round().max(1.) as usize,
                )
            } else {
                (extent - gap, depth - gap)
            };
            let left = left + (extent - gap - draw_width) / 2;
            let top = top + (depth - gap - draw_height) / 2;
            for vertical in 0..draw_height {
                for horizontal in 0..draw_width {
                    image[(left + horizontal, top + vertical)] = match tile {
                        Some(source) => {
                            source[(
                                horizontal * source.size[0] / draw_width,
                                vertical * source.size[1] / draw_height,
                            )]
                        }
                        None => {
                            if (grid_col + grid_row) % 2 == 0 {
                                Color32::from_gray(74)
                            } else {
                                Color32::from_gray(65)
                            }
                        }
                    }
                }
            }
        }
    }
    image
}
impl State {
    pub fn show_minimap(&mut self, ctx: &Context, view: Rect, cache: &Cache) {
        let count = self.grid_count();
        if !self.board
            || !self.opts.minimap
            || count < 2
            || view.width() < 238.
            || view.height() < 265.
        {
            return;
        }
        let columns = self.column_count(count);
        let rows = count.div_ceil(columns);
        let grid = vec2(columns as f32, rows as f32);
        let max_width = (view.width() * 0.24).clamp(96., 184.);
        let max_height = (view.height() - 205.).min(280.);
        let fit = (max_width / grid.x).min(max_height / grid.y);
        let size = (grid * fit).max(vec2(42., 36.)).round();
        let pixels = [size.x as usize, size.y as usize];
        let layout = (count, columns, pixels);
        let revision = (self.files.len(), cache.decoded);
        let now = ctx.input(|input| input.time);
        if self.minimap.layout != Some(layout)
            || self.minimap.revision != revision && now >= self.minimap.next_update
        {
            let image = raster(&self.files, cache, columns, rows, pixels);
            if let Some(texture) = &mut self.minimap.texture {
                texture.set(image, TextureOptions::NEAREST);
            } else {
                self.minimap.texture =
                    Some(ctx.load_texture("canvas overview", image, TextureOptions::NEAREST));
            }
            self.minimap.layout = Some(layout);
            self.minimap.revision = revision;
            self.minimap.next_update = now + 0.12;
        } else if self.minimap.revision != revision {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(
                self.minimap.next_update - now,
            ));
        }
        let corner = view.right_bottom() - vec2(14., 67.);
        let scale = size / (grid * (260. * self.zoom));
        Area::new(Id::new("canvas-minimap"))
            .pivot(Align2::RIGHT_BOTTOM)
            .fixed_pos(corner)
            .movable(false)
            .order(Order::Middle)
            .show(ctx, |ui| {
                let (panel, response) =
                    ui.allocate_exact_size(size + Vec2::splat(14.), Sense::click_and_drag());
                let map = panel.shrink(7.);
                let active = response.hovered() || response.dragged();
                ui.set_opacity(0.7 + 0.3 * ctx.animate_bool_with_time(response.id, active, 0.12));
                let painter = ui.painter();
                painter.rect_filled(panel, 11., Color32::from_rgb(34, 39, 47));
                painter.rect_stroke(
                    panel,
                    11.,
                    Stroke::new(1_f32, Color32::from_gray(88)),
                    StrokeKind::Inside,
                );
                if let Some(texture) = &self.minimap.texture {
                    painter.image(
                        texture.id(),
                        map,
                        Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                        Color32::WHITE,
                    );
                }
                if count <= 144 {
                    let step = map.size() / grid;
                    for (index, path) in self.files.iter().enumerate() {
                        if let Some((texture, dimensions, _)) = cache.map_texture(path) {
                            let cell = Rect::from_min_size(
                                map.min
                                    + vec2((index % columns) as f32, (index / columns) as f32)
                                        * step,
                                step,
                            );
                            let fit = ((step - Vec2::splat(1.)).max(Vec2::splat(1.)) / *dimensions)
                                .min_elem();
                            painter.rect_filled(cell, 0., Color32::from_rgb(25, 29, 35));
                            painter.image(
                                texture.id(),
                                Rect::from_center_size(cell.center(), *dimensions * fit),
                                Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                                Color32::WHITE,
                            );
                        }
                    }
                }
                let frame = viewport(map, scale, self.pan, view.size());
                if response.drag_started() {
                    let origin = ctx
                        .input(|input| input.pointer.press_origin())
                        .unwrap_or(map.center());
                    self.minimap.grab = Some(if frame.contains(origin) {
                        origin - frame.center()
                    } else {
                        Vec2::ZERO
                    });
                }
                if response.dragged() || response.clicked() {
                    if let Some(pointer) = response.interact_pointer_pos() {
                        let offset = if response.dragged() {
                            self.minimap.grab.unwrap_or_default()
                        } else {
                            Vec2::ZERO
                        };
                        let pan = camera(map, scale, pointer - offset);
                        self.canvas_cache.pan(pan - self.pan);
                        self.pan = pan;
                        self.preview_focus = None;
                        ctx.request_repaint();
                    }
                }
                if !response.dragged() {
                    self.minimap.grab = None;
                }
                if active {
                    ctx.set_cursor_icon(if response.dragged() {
                        CursorIcon::Grabbing
                    } else {
                        CursorIcon::Grab
                    });
                }
                let frame = viewport(map, scale, self.pan, view.size());
                let clipped = frame.intersect(map);
                let highlight = Color32::from_rgb(125, 201, 255);
                if clipped.is_positive() {
                    let outline = Rect::from_center_size(
                        clipped.center(),
                        clipped.size().max(Vec2::splat(4.)),
                    );
                    painter.rect_filled(
                        clipped,
                        1.,
                        Color32::from_rgba_unmultiplied(92, 172, 255, 48),
                    );
                    painter.rect_stroke(
                        outline,
                        1.,
                        Stroke::new(1.6_f32, highlight),
                        StrokeKind::Inside,
                    );
                } else {
                    painter.circle_filled(map.clamp(frame.center()), 3., highlight);
                }
            });
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn minimap_round_trip_and_edge_clamp() {
        let map = Rect::from_min_size(pos2(105., 230.), vec2(64., 256.));
        let scale = vec2(0.125, 0.0625);
        let pan = vec2(48., -400.);
        let frame = viewport(map, scale, pan, vec2(800., 640.));
        assert_eq!(frame.size(), vec2(100., 40.));
        assert_eq!(camera(map, scale, frame.center()), pan);
        assert_eq!(camera(map, scale, map.center()), Vec2::ZERO);
        assert_eq!(camera(map, scale, Pos2::ZERO), vec2(256., 2048.));
    }
}
