use super::*;
use std::collections::VecDeque;

const GAP: f32 = 160.;
#[derive(Default)]
pub struct Workspace {
    pub others: Vec<State>,
    pub browser: Option<Box<State>>,
    queue: VecDeque<PathBuf>,
    loading: Option<Box<State>>,
    pub dragging: Option<Vec<PathBuf>>,
    overview: Option<Overview>,
    drag: Option<GridDrag>,
    last_camera: Option<(Vec2, f32)>,
    fit: bool,
    preview_deadline: Option<std::time::Instant>,
}
struct GridDrag {
    index: usize,
    initial: Vec2,
    pan: Vec2,
    start: Pos2,
}
struct Overview {
    bounds: Rect,
}
impl Workspace {
    pub fn busy(&self) -> bool {
        !self.queue.is_empty() || self.loading.is_some()
    }
    pub fn arranging(&self) -> bool {
        self.overview.is_some()
    }
    pub fn finish(&mut self) {
        self.drag = None;
        self.overview = None;
    }
}
fn snap(moving: Rect, others: &[Rect], scale: f32) -> Vec2 {
    let mut result = moving.center();
    let mut best = 18.;
    for target in others {
        let spacing = (target.size() + moving.size()) * 0.5 + Vec2::splat(GAP);
        for direction in [Vec2::X, -Vec2::X, Vec2::Y, -Vec2::Y] {
            let candidate = target.center() + spacing * direction;
            let distance = moving.center().distance(candidate) * scale;
            if distance < best
                && !others
                    .iter()
                    .any(|other| other.intersects(Rect::from_center_size(candidate, moving.size())))
            {
                result = candidate;
                best = distance;
            }
        }
    }
    result.to_vec2()
}
impl State {
    fn canvas_name(&self) -> String {
        self.location()
            .map(|path| name(path))
            .filter(|label| !label.is_empty())
            .or_else(|| self.current().map(|path| name(&path)))
            .unwrap_or_else(|| local("Canvas"))
    }
    fn image_under(&self, point: Vec2, cache: &Cache) -> Option<usize> {
        if self.collapsed || self.files.is_empty() {
            return None;
        }
        let offset = point - self.canvas_rect().min.to_vec2();
        let columns = self.column_count(self.grid_count());
        if offset.min_elem() < 0. || offset.x >= columns as f32 * 260. {
            return None;
        }
        let column = (offset.x / 260.).floor();
        let row = (offset.y / 260.).floor();
        let index = row as usize * columns + column as usize;
        let path = self.files.get(index)?;
        let distance = (offset - vec2(column + 0.5, row + 0.5) * 260.).abs();
        let limit = cache
            .map_texture(path)
            .map_or(Vec2::splat(122.), |(_, size, _)| {
                *size * (122. / size.max_elem())
            });
        (distance.x <= limit.x && distance.y <= limit.y).then_some(index)
    }
    fn fold_canvas(&mut self, index: usize) {
        let document = self.canvas_mut(index);
        document.collapsed = !document.collapsed;
        if index == self.workspace.others.len() && !self.workspace.arranging() {
            if self.collapsed {
                self.pan = Vec2::ZERO;
            } else {
                self.center_board();
            }
        }
        if self.workspace.arranging() {
            self.workspace.overview = Some(Overview {
                bounds: self.bounds(),
            });
        }
    }
    pub fn focus_grid(&mut self, index: usize) {
        if index < self.workspace.others.len() {
            self.activate_canvas(index);
        }
        self.workspace.browser = None;
        self.workspace.finish();
        self.workspace.fit = false;
        self.collapsed = false;
        self.board = true;
        self.waiting = false;
        self.reset();
        self.reveal = true;
    }
    pub fn folder_menu(&mut self, ctx: &Context, view: Rect) -> bool {
        if self.location().is_none() && self.workspace.others.is_empty() && self.files.is_empty() {
            return false;
        }
        let active = self.workspace.others.len();
        let mut focus = None;
        let mut fold = None;
        Area::new(Id::new("canvas-folders"))
            .order(Order::Foreground)
            .default_size(vec2(150., 32.))
            .fixed_pos(view.min + vec2(14., 14.))
            .movable(false)
            .show(ctx, |ui| {
                ui.menu_button(
                    format!("{} · {} ▾", local("Open folders"), active + 1),
                    |ui| {
                        ScrollArea::vertical()
                            .max_height(view.height() * 0.55)
                            .show(ui, |ui| {
                                for index in (0..=active).rev() {
                                    let document = self.canvas(index);
                                    ui.horizontal(|ui| {
                                        if ui
                                            .small_button(if document.collapsed {
                                                "+"
                                            } else {
                                                "−"
                                            })
                                            .on_hover_text(local(if document.collapsed {
                                                "Expand canvas"
                                            } else {
                                                "Collapse canvas"
                                            }))
                                            .clicked()
                                        {
                                            fold = Some(index);
                                        }
                                        if ui
                                            .selectable_label(
                                                index == active,
                                                document.canvas_name(),
                                            )
                                            .on_hover_text(
                                                document
                                                    .location()
                                                    .map(|path| path.display().to_string())
                                                    .unwrap_or_default(),
                                            )
                                            .clicked()
                                        {
                                            focus = Some(index);
                                            ui.close_menu();
                                        }
                                    });
                                }
                            });
                    },
                );
            });
        if let Some(index) = focus {
            self.focus_grid(index);
            ctx.request_repaint();
            return true;
        }
        if let Some(index) = fold {
            self.fold_canvas(index);
            ctx.request_repaint();
            return true;
        }
        false
    }
    fn canvas_rect(&self) -> Rect {
        if self.collapsed {
            return Rect::from_center_size(self.position.to_pos2(), vec2(260., 56.));
        }
        let count = self.grid_count().max(1);
        let columns = self.column_count(count);
        Rect::from_center_size(
            self.position.to_pos2(),
            vec2(columns as f32, count.div_ceil(columns) as f32) * 260.,
        )
    }
    fn bounds(&self) -> Rect {
        self.workspace
            .others
            .iter()
            .fold(self.canvas_rect(), |bounds, other| {
                bounds.union(other.canvas_rect())
            })
    }
    pub fn toggle_arrange(&mut self) {
        if self.workspace.arranging() {
            self.workspace.finish();
            self.workspace.fit = true;
            self.center_board();
        } else {
            self.workspace.overview = Some(Overview {
                bounds: self.bounds(),
            });
        }
    }
    pub fn add_canvases(&mut self, paths: Vec<PathBuf>, ctx: &Context) {
        if paths.is_empty() {
            return;
        }
        self.workspace.finish();
        if self.location().is_none() && self.files.is_empty() {
            self.workspace.browser = None;
        }
        if !self.board {
            self.toggle_view();
        }
        self.workspace.queue.extend(paths);
        if self.folder.is_none()
            && self.files.is_empty()
            && self.workspace.others.is_empty()
            && self.loading.is_none()
            && self.workspace.loading.is_none()
        {
            if let Some(first) = self.workspace.queue.pop_front() {
                self.open(vec![first]);
                self.board = true;
            }
        }
        ctx.request_repaint();
    }
    pub fn finish_canvas_drop(&mut self, ctx: &Context, view: Rect) {
        if self.workspace.dragging.is_none() {
            return;
        }
        let inside = ctx.input(|input| {
            input
                .pointer
                .interact_pos()
                .is_some_and(|point| view.contains(point))
        });
        if inside {
            ctx.set_cursor_icon(CursorIcon::Copy);
            ctx.layer_painter(LayerId::new(Order::Tooltip, Id::new("canvas-drop")))
                .rect_stroke(
                    view.shrink(3.),
                    6.,
                    Stroke::new(3_f32, Color32::LIGHT_BLUE),
                    StrokeKind::Inside,
                );
        }
        if !ctx.input(|input| input.pointer.primary_down()) {
            let paths = self.workspace.dragging.take().unwrap();
            if inside && ctx.input(|input| input.pointer.primary_released()) {
                self.add_canvases(paths, ctx);
            }
        }
    }
    pub fn poll_workspace(&mut self, ctx: &Context, cache: &Cache) {
        if !self.workspace.busy()
            || self.workspace.arranging()
            || self.loading.is_some()
            || self.folder_load.scanning()
        {
            return;
        }
        ctx.request_repaint_after(std::time::Duration::from_millis(16));
        if self.workspace.loading.is_none() {
            let Some(path) = self.workspace.queue.pop_front() else {
                return;
            };
            let mut next = Box::<State>::default();
            next.inherit(self, true);
            next.open(vec![path]);
            next.board = true;
            self.workspace.loading = Some(next);
        }
        let next = self.workspace.loading.as_mut().unwrap();
        next.archive_progress(ctx, false);
        if next.loading.is_some() {
            return;
        }
        next.poll_scan(ctx);
        if next.folder_load.scanning() {
            return;
        }
        // Give the active canvas time to publish previews before switching.
        // Never block a batch on a broken image or an off-screen selection.
        if self.board
            && self
                .files
                .get(self.index)
                .is_some_and(|path| cache.map_texture(path).is_none())
        {
            let deadline = self.workspace.preview_deadline.get_or_insert_with(|| {
                std::time::Instant::now() + std::time::Duration::from_millis(300)
            });
            if std::time::Instant::now() < *deadline {
                return;
            }
        }
        self.workspace.preview_deadline = None;
        let mut next = self.workspace.loading.take().unwrap();
        if next.folder.is_none() && next.files.is_empty() {
            self.message = next.message;
            return;
        }
        next.finish_batches();
        next.waiting = false;
        next.position = vec2(
            self.bounds().right() + GAP + next.canvas_rect().width() * 0.5,
            self.position.y,
        );
        let index = self.workspace.others.len();
        self.workspace.others.push(*next);
        if self.board
            && !self.browser_modal()
            && self.workspace.drag.is_none()
            && !self.settings
            && self.frames.is_none()
            && self.pending.is_none()
            && self.saving.is_none()
            && !self.manager.modal()
            && !ctx.input(|input| input.pointer.any_down())
        {
            self.activate_canvas(index);
            self.reset();
            self.workspace.fit = true;
        }
        ctx.request_repaint();
    }
    pub fn open_list_canvas(&mut self) {
        let Some(mut list) = self.workspace.browser.take() else {
            self.focus_grid(self.workspace.others.len());
            return;
        };
        let image = std::mem::take(&mut list.open_image);
        list.open_grid = false;
        if list.loading.is_some() || list.folder_load.scanning() || list.location().is_none() {
            self.workspace.browser = Some(list);
            return;
        }
        let selected = if image {
            list.current().map(|path| list.persisted_path(&path))
        } else {
            None
        };
        let target = self
            .workspace
            .others
            .iter()
            .chain(std::iter::once(&*self))
            .position(|document| document.location() == list.location());
        if let Some(index) = target {
            self.focus_grid(index);
        } else {
            list.browsing = false;
            list.board = true;
            list.waiting = false;
            list.in_split = self.in_split;
            list.clear_selection();
            list.sources.clear();
            if self.location().is_none()
                && self.files.is_empty()
                && self.workspace.others.is_empty()
            {
                list.workspace = std::mem::take(&mut self.workspace);
                *self = *list;
                self.folder_load.changed = true;
            } else {
                list.position = vec2(
                    self.bounds().right() + GAP + list.canvas_rect().width() * 0.5,
                    self.position.y,
                );
                let index = self.workspace.others.len();
                self.workspace.others.push(*list);
                self.activate_canvas(index);
            }
            self.focus_grid(self.workspace.others.len());
            self.workspace.fit = true;
        }
        if let Some(path) = selected {
            if let Some(index) = self
                .files
                .iter()
                .position(|file| self.persisted_path(file) == path)
            {
                self.select(index);
                self.toggle_view();
            }
        }
    }
    fn activate_canvas(&mut self, index: usize) {
        if !self.board {
            self.toggle_view();
        }
        self.workspace.drag = None;
        self.workspace.browser = None;
        let mut workspace = std::mem::take(&mut self.workspace);
        let next = &mut workspace.others[index];
        let pan = self.pan + (next.position - self.position) * self.zoom;
        let zoom = self.zoom;
        next.inherit(self, false);
        next.in_split = self.in_split;
        self.drag_origin = None;
        self.sources.clear();
        self.marquee = None;
        std::mem::swap(self, next);
        self.workspace = workspace;
        self.workspace.last_camera = Some((self.position - pan / zoom, zoom));
        self.zoom = zoom;
        self.pan = pan;
        self.reveal = true;
        self.preview_focus = None;
        self.folder_load.changed = true;
    }
    fn close_canvas(&mut self, index: usize) {
        if self.canvas(index).locked {
            return;
        }
        if index == self.workspace.others.len() {
            if index == 0 {
                let mut fresh = State::default();
                fresh.inherit(self, true);
                fresh.in_split = self.in_split;
                fresh.board = true;
                fresh.folder_load.changed = true;
                fresh.workspace.browser = self.workspace.browser.take();
                if fresh.workspace.browser.is_none() {
                    if let Some(path) = self.location() {
                        fresh.browse_to(path.clone());
                    }
                }
                *self = fresh;
                return;
            }
            self.activate_canvas(index - 1);
            self.workspace.others.pop();
            self.reset();
        } else {
            self.workspace.others.remove(index);
        }
        self.workspace.fit = true;
        if self.workspace.arranging() {
            self.workspace.finish();
            self.toggle_arrange();
        }
    }
    fn canvas(&self, index: usize) -> &State {
        self.workspace.others.get(index).unwrap_or(self)
    }
    fn canvas_mut(&mut self, index: usize) -> &mut State {
        if index == self.workspace.others.len() {
            self
        } else {
            &mut self.workspace.others[index]
        }
    }
    fn paint_cached(&self, paint: &Painter, rect: Rect, cache: &Cache, overview: bool) {
        let columns = self.column_count(self.grid_count().max(1));
        let step = rect.width() / columns as f32;
        let indices = if overview && self.files.len() > 1500 {
            (0..self.files.len())
                .step_by(self.files.len().div_ceil(1500))
                .collect()
        } else {
            presentation::visible_cells(
                paint.clip_rect(),
                rect.min,
                step,
                columns,
                self.files.len(),
                None,
            )
        };
        for index in indices {
            let path = &self.files[index];
            let center = rect.min
                + vec2(
                    (index % columns) as f32 + 0.5,
                    (index / columns) as f32 + 0.5,
                ) * step;
            let cell = Rect::from_center_size(center, Vec2::splat(step * 0.94));
            if let Some((texture, size, _)) = cache.map_texture(path) {
                let size = *size * (cell.size() / *size).min_elem();
                paint.image(
                    texture.id(),
                    Rect::from_center_size(center, size),
                    Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                    Color32::WHITE,
                );
            } else {
                paint.rect_filled(cell, 2., Color32::from_gray(46));
                if step > 66. {
                    paint.with_clip_rect(cell).text(
                        center,
                        Align2::CENTER_CENTER,
                        name(path),
                        FontId::default(),
                        Color32::GRAY,
                    );
                }
            }
        }
    }
    pub fn move_header(&mut self, response: &Response, view: Rect) -> bool {
        if !self.board || self.workspace.arranging() || self.manager.modal() || self.browser_modal()
        {
            return false;
        }
        let origin = view.center() + self.pan - self.position * self.zoom;
        self.move_grid(response, origin, self.zoom, false)
    }
    fn move_grid(&mut self, response: &Response, origin: Pos2, scale: f32, overview: bool) -> bool {
        let context = &response.ctx;
        if context.input(|input| input.pointer.primary_pressed()) {
            self.workspace.drag = None;
            if let Some(start) =
                context
                    .input(|input| input.pointer.press_origin())
                    .filter(|point| {
                        response.rect.contains(*point)
                            && context.layer_id_at(*point) == Some(response.layer_id)
                    })
            {
                for index in (0..=self.workspace.others.len()).rev() {
                    let document = self.canvas(index);
                    let grid = Rect::from_center_size(
                        origin + document.position * scale,
                        document.canvas_rect().size() * scale,
                    );
                    let header = Rect::from_min_max(
                        grid.left_top() - vec2(0., 29.),
                        grid.right_top() - vec2(78., 0.),
                    );

                    if header.contains(start)
                        || ((overview || document.collapsed) && grid.contains(start))
                    {
                        if !document.locked {
                            self.workspace.drag = Some(GridDrag {
                                index,
                                initial: document.position,
                                pan: self.pan,
                                start,
                            });
                        }
                        break;
                    }
                }
            }
        }
        let Some(GridDrag {
            index,
            initial,
            pan,
            start,
        }) = self.workspace.drag
        else {
            return false;
        };
        if !context.input(|input| input.pointer.primary_down()) {
            self.workspace.drag = None;
        }
        if let Some(point) = context
            .pointer_interact_pos()
            .filter(|point| point.distance(start) > 3.)
        {
            let moving = Rect::from_center_size(
                (initial + (point - start) / scale).to_pos2(),
                self.canvas(index).canvas_rect().size(),
            );
            let position = if context.input(|input| input.modifiers.shift) {
                moving.center().to_vec2()
            } else {
                let others: Vec<_> = (0..=self.workspace.others.len())
                    .filter(|other| *other != index)
                    .map(|other| self.canvas(other).canvas_rect())
                    .collect();
                snap(moving, &others, scale)
            };
            self.canvas_mut(index).position = position;
            if !overview && index == self.workspace.others.len() {
                self.pan = pan + (position - initial) * scale;
            }
        }
        if overview && self.workspace.drag.is_none() {
            let bounds = self.bounds();
            if !response.rect.contains_rect(Rect::from_center_size(
                origin + bounds.center().to_vec2() * scale,
                bounds.size() * scale,
            )) {
                self.workspace.overview = Some(Overview { bounds });
            }
        }
        context.set_cursor_icon(CursorIcon::Grabbing);

        context.request_repaint();
        true
    }
    pub fn workspace_ui(
        &mut self,
        response: &Response,
        paint: &Painter,
        view: Rect,
        cache: &Cache,
        focused: bool,
    ) -> bool {
        if self.workspace.others.is_empty() && self.folder.is_none() && self.files.is_empty() {
            self.workspace.finish();
            return false;
        }
        let arranging = self.workspace.arranging();
        let active = self.workspace.others.len();
        let frame = self
            .workspace
            .overview
            .as_ref()
            .map(|overview| overview.bounds)
            .unwrap_or_else(|| self.bounds());
        // Reserve space for dropping the largest canvas on the outside of the group.
        let fit_size = if arranging {
            let largest = self
                .workspace
                .others
                .iter()
                .fold(self.canvas_rect().size(), |size, other| {
                    size.max(other.canvas_rect().size())
                });
            frame.size() + largest + Vec2::splat(GAP * 2.)
        } else {
            frame.size()
        };
        let fit = ((view.size() - vec2(140., 200.)).max(Vec2::splat(30.)) / fit_size)
            .min_elem()
            .min(1.);
        if !arranging && std::mem::take(&mut self.workspace.fit) && fit >= 0.25 {
            self.zoom = fit;
            self.pan = (self.position - frame.center().to_vec2()) * fit;
        }
        let (scale, origin) = if arranging {
            (fit, view.center() - frame.center().to_vec2() * fit)
        } else {
            (
                self.zoom,
                view.center() + self.pan - self.position * self.zoom,
            )
        };
        let screen = |rect: Rect| {
            Rect::from_center_size(
                origin + rect.center().to_vec2() * scale,
                rect.size() * scale,
            )
        };
        let context = paint.ctx();
        let pointer = context.input(|input| input.pointer.interact_pos());
        let interactive =
            focused && self.saving.is_none() && self.loading.is_none() && !self.manager.modal();
        let camera = (self.position - self.pan / scale, scale);
        let moved = self.workspace.last_camera.replace(camera) != Some(camera);
        if interactive
            && moved
            && self.workspace.drag.is_none()
            && !arranging
            && self.zoom * 100. >= self.opts.switch_zoom_percent as f32
            && !self.workspace.busy()
            && !self.browser_modal()
            && self.marquee.is_none()
            && self.drag_origin.is_none()
            && !self.collapsed
        {
            let center = self.position - self.pan / self.zoom;
            if self.image_under(center, cache).is_none() {
                if let Some((index, image)) = self
                    .workspace
                    .others
                    .iter()
                    .enumerate()
                    .rev()
                    .find_map(|(index, other)| {
                        other.image_under(center, cache).map(|image| (index, image))
                    })
                {
                    self.activate_canvas(index);
                    self.index = image;
                    self.waiting = false;
                    self.reveal = true;
                    self.file_size = None;
                    self.loaded = None;
                    self.status_size = None;
                    context.request_repaint();
                    return true;
                }
            }
        }
        if interactive && arranging {
            self.move_grid(response, origin, scale, true);
        }
        for index in 0..=active {
            let document = self.canvas(index);
            let rect = screen(document.canvas_rect());
            if !view.intersects(rect.expand(32.)) {
                continue;
            }
            let color = if index == active {
                Color32::LIGHT_BLUE
            } else {
                Color32::GRAY
            };
            if document.collapsed {
                paint.rect_filled(rect, 5., Color32::from_gray(37));
                paint.with_clip_rect(rect).text(
                    rect.center(),
                    Align2::CENTER_CENTER,
                    document.canvas_name(),
                    FontId::default(),
                    color,
                );
            } else if document.files.is_empty() && !document.folder_load.scanning() {
                paint.with_clip_rect(rect).text(
                    rect.center(),
                    Align2::CENTER_CENTER,
                    local("No images in this folder."),
                    FontId::default(),
                    color,
                );
            } else if index != active || arranging {
                paint.rect_filled(rect, 4., Color32::from_gray(25));
                document.paint_cached(paint, rect, cache, arranging);
            }
            paint.rect_stroke(rect, 4., Stroke::new(1.5_f32, color), StrokeKind::Outside);
            let close = Rect::from_min_size(rect.right_top() - vec2(24., 29.), Vec2::splat(24.));
            let lock = close.translate(vec2(-26., 0.));
            let fold = lock.translate(vec2(-26., 0.));
            let title = Rect::from_min_max(rect.left_top() - vec2(0., 29.), close.max);
            if title.width() > 80. {
                paint.rect_filled(title, 4., Color32::from_gray(33));
                let label = document
                    .location()
                    .map(|path| name(path))
                    .unwrap_or_default();
                paint
                    .with_clip_rect(Rect::from_min_max(title.min, fold.left_bottom()))
                    .text(
                        title.left_center() + vec2(5., 0.),
                        Align2::LEFT_CENTER,
                        label,
                        FontId::default(),
                        color,
                    );
            }
            paint.text(
                fold.center(),
                Align2::CENTER_CENTER,
                if document.collapsed { "+" } else { "−" },
                FontId::proportional(19.),
                Color32::WHITE,
            );
            let ink = if document.locked {
                Color32::GOLD
            } else {
                Color32::WHITE
            };
            paint.rect_filled(
                Rect::from_center_size(lock.center() + vec2(0., 3.), vec2(12., 9.)),
                2.,
                ink,
            );
            let offset = if document.locked { 0. } else { 4. };
            paint.rect_stroke(
                Rect::from_center_size(lock.center() + vec2(offset, -3.), vec2(8., 9.)),
                3.,
                Stroke::new(1.6_f32, ink),
                StrokeKind::Inside,
            );
            paint.text(
                close.center(),
                Align2::CENTER_CENTER,
                "×",
                FontId::proportional(19.),
                if document.locked {
                    Color32::DARK_GRAY
                } else {
                    Color32::WHITE
                },
            );
            if interactive
                && response.hovered()
                && pointer.is_some_and(|point| {
                    fold.contains(point)
                        || lock.contains(point)
                        || close.contains(point)
                        || rect.contains(point)
                        || title.contains(point)
                })
            {
                let point = pointer.unwrap();
                if fold.contains(point) || lock.contains(point) || close.contains(point) {
                    context.set_cursor_icon(CursorIcon::PointingHand);
                    let label = if fold.contains(point) {
                        if document.collapsed {
                            "Expand canvas"
                        } else {
                            "Collapse canvas"
                        }
                    } else if lock.contains(point) {
                        if document.locked {
                            "Unlock canvas"
                        } else {
                            "Lock canvas"
                        }
                    } else {
                        "Close canvas"
                    };
                    response.clone().on_hover_text(local(label));
                } else if (arranging || title.contains(point) || document.collapsed)
                    && !document.locked
                    && self.workspace.drag.is_none()
                {
                    context.set_cursor_icon(CursorIcon::Grab);
                }
                if response.clicked() {
                    if fold.contains(point) || (document.collapsed && rect.contains(point)) {
                        self.fold_canvas(index);
                    } else if lock.contains(point) {
                        self.canvas_mut(index).locked = !document.locked;
                    } else if close.contains(point) {
                        self.close_canvas(index);
                    } else if index != active {
                        self.activate_canvas(index);
                    } else {
                        continue;
                    }
                    context.request_repaint();
                    return true;
                }
            }
        }
        arranging
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn navigation_does_not_replace_canvas() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path();
        let folder = root.join("album");
        std::fs::create_dir(&folder)?;
        let picture = folder.join("page.png");
        image::RgbaImage::new(8, 8).save(&picture)?;
        let mut document = State::default();
        document.open(vec![folder.clone()]);
        document.finish_scan()?;
        let context = Context::default();
        document.pan = vec2(51., 12.);
        document.command("Open parent", &context);
        let list = document.workspace.browser.as_mut().unwrap();
        list.finish_scan()?;
        assert_eq!(list.location().unwrap(), root);
        assert!(list.files.is_empty());
        assert_eq!(document.current(), Some(picture.clone()));
        assert_eq!(document.pan, vec2(51., 12.));
        document.command("Open canvas", &context);
        assert_eq!(document.location().unwrap(), root);
        assert!(document.files.is_empty());
        assert_eq!(document.workspace.others.len(), 1);
        document.browse_to(folder);
        document.workspace.browser.as_mut().unwrap().finish_scan()?;
        document.open_list_canvas();
        assert_eq!(document.current(), Some(picture));
        assert_eq!(document.workspace.others.len(), 1);
        Ok(())
    }
    fn draw_frame(document: &mut State, context: &Context, events: Vec<Event>) {
        let (mut cache, _policy) = images::canvas_tests::fixture();
        let view = Rect::from_min_size(Pos2::ZERO, vec2(1200., 900.));
        let _ = context.run(
            RawInput {
                screen_rect: Some(view),
                events,
                ..Default::default()
            },
            |context| {
                CentralPanel::default()
                    .frame(Frame::NONE)
                    .show(context, |ui| {
                        draw_document(ui, context, document, &mut cache, true);
                    });
            },
        );
    }
    #[test]
    fn centered_image_switches_only_above_threshold() {
        let context = Context::default();
        let mut document = State {
            board: true,
            zoom: 1.,
            folder: Some("empty".into()),
            pan: vec2(-420., 0.),
            ..Default::default()
        };
        document.opts.switch_zoom_percent = 250;
        document.workspace.others.push(State {
            board: true,
            position: vec2(420., 0.),
            folder: Some("second".into()),
            files: vec!["page.png".into()],
            ..Default::default()
        });
        draw_frame(&mut document, &context, vec![]);
        assert_eq!(document.position, Vec2::ZERO);
        document.zoom = 2.5;
        document.pan = vec2(-1050., 0.);
        document.fold_canvas(0);
        draw_frame(&mut document, &context, vec![]);
        assert_eq!(document.position, Vec2::ZERO);
        document.fold_canvas(0);
        document.pan.x = -1051.;
        draw_frame(&mut document, &context, vec![]);
        assert_eq!(document.position, vec2(420., 0.));
        assert_eq!(document.pan, vec2(-1., 0.));
        assert_eq!(document.zoom, 2.5);
    }
    #[test]
    fn toolbar_drags_and_collapses_in_full_view() {
        let context = Context::default();
        let mut document = State {
            board: true,
            zoom: 1.,
            folder: Some("first".into()),
            ..Default::default()
        };
        document.opts.toolbar = true;
        document.workspace.others.push(State {
            board: true,
            position: vec2(420., 0.),
            folder: Some("second".into()),
            ..Default::default()
        });
        let gesture = |document: &mut State, start: Pos2, end: Pos2| {
            let button = |pos, pressed| Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            };
            draw_frame(document, &context, vec![Event::PointerMoved(start)]);
            draw_frame(document, &context, vec![button(start, true)]);
            draw_frame(document, &context, vec![Event::PointerMoved(end)]);
            draw_frame(document, &context, vec![button(end, false)]);
        };
        draw_frame(&mut document, &context, vec![]);
        draw_frame(&mut document, &context, vec![]);
        let arrange = pos2(994., 36.);
        gesture(&mut document, arrange, arrange);
        assert!(document.workspace.arranging());
        gesture(&mut document, pos2(775., 450.), pos2(625., 460.));
        let moved = document.workspace.others[0].position;
        assert!(moved.x < 300. && moved.y > 0., "{moved:?}");
        let done = pos2(1164., 36.);
        gesture(&mut document, done, done);
        assert!(!document.workspace.arranging());
        draw_frame(&mut document, &context, vec![]);
        let fold = pos2(600. + document.pan.x + 66., 450. + document.pan.y - 147.);
        gesture(&mut document, fold, fold);
        assert!(document.collapsed);
    }
    #[test]
    fn drag_header_across_another_grid() {
        let context = Context::default();
        let mut document = State {
            board: true,
            zoom: 1.,
            folder: Some("first".into()),
            ..Default::default()
        };
        document.workspace.others.push(State {
            board: true,
            position: vec2(420., 0.),
            folder: Some("second".into()),
            ..Default::default()
        });
        let button = |pos, pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        let start = pos2(535., 305.);
        let end = pos2(895., 315.);
        draw_frame(&mut document, &context, vec![]);
        draw_frame(
            &mut document,
            &context,
            vec![Event::PointerMoved(start), button(start, true)],
        );
        draw_frame(&mut document, &context, vec![Event::PointerMoved(end)]);
        draw_frame(&mut document, &context, vec![button(end, false)]);
        assert_eq!(document.position, vec2(360., 10.));
        assert_eq!(document.pan, document.position);
        assert!(document
            .canvas_rect()
            .intersects(document.workspace.others[0].canvas_rect()));
    }
    #[test]
    fn snap_to_four_sides() {
        let fixed = Rect::from_center_size(Pos2::ZERO, vec2(260., 520.));
        for center in [
            vec2(550., 0.),
            vec2(-550., 0.),
            vec2(0., 550.),
            vec2(0., -550.),
        ] {
            let moving =
                Rect::from_center_size((center + vec2(3., 4.)).to_pos2(), vec2(520., 260.));
            assert_eq!(snap(moving, &[fixed], 1.), center);
        }
    }
    #[test]
    fn import_folders_and_archive() -> Result<()> {
        let context = Context::default();
        let temp = tempfile::tempdir()?;
        let mut paths = Vec::new();
        for label in ["漫画", "第二巻", "empty"] {
            let directory = temp.path().join(label);
            std::fs::create_dir(&directory)?;
            if label != "empty" {
                image::RgbaImage::new(4, 4).save(directory.join("絵.png"))?;
            }
            paths.push(directory);
        }
        if let Some(path) = std::env::var_os("QUIVI_TEST_CBR") {
            paths.push(PathBuf::from(path));
        }
        let count = paths.len();
        let mut document = State::default();
        document.add_canvases(paths, &context);
        document.finish_scan()?;
        let start = std::time::Instant::now();
        let (cache, _policy) = images::canvas_tests::fixture();
        while document.workspace.busy() {
            document.poll_workspace(&context, &cache);
            assert!(start.elapsed().as_secs() < 10);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert_eq!(document.workspace.others.len(), count - 1);
        for index in 0..count {
            assert_eq!(document.canvas(index).files.len(), usize::from(index != 2));
            if index > 0 {
                assert!(
                    document.canvas(index).canvas_rect().left()
                        > document.canvas(index - 1).canvas_rect().right()
                );
            }
        }
        Ok(())
    }
    #[test]
    fn click_blank_space_and_drag_overview() {
        let context = Context::default();
        let (cache, _policy) = images::canvas_tests::fixture();
        let mut document = State {
            board: true,
            zoom: 1.,
            ..Default::default()
        };
        document.workspace.others.push(State {
            board: true,
            position: vec2(420., 0.),
            folder: Some("second".into()),
            ..Default::default()
        });
        let view = Rect::from_min_size(Pos2::ZERO, vec2(1200., 900.));
        let frame = |document: &mut State, events| {
            let _ = context.run(
                RawInput {
                    screen_rect: Some(view),
                    events,
                    ..Default::default()
                },
                |context| {
                    CentralPanel::default().show(context, |ui| {
                        let response = ui.allocate_rect(view, Sense::click_and_drag());
                        document.workspace_ui(&response, ui.painter(), view, &cache, true);
                    });
                },
            );
        };
        let button = |pos, pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        let point = pos2(1000., 440.);
        frame(&mut document, vec![]);
        frame(
            &mut document,
            vec![Event::PointerMoved(point), button(point, true)],
        );
        frame(&mut document, vec![button(point, false)]);
        assert_eq!(document.position, vec2(420., 0.));
        assert_eq!(document.pan, document.position);
        document.toggle_arrange();
        let start = pos2(775., 450.);
        let end = pos2(425., 100.);
        frame(
            &mut document,
            vec![Event::PointerMoved(start), button(start, true)],
        );
        frame(&mut document, vec![Event::PointerMoved(end)]);
        frame(&mut document, vec![button(end, false)]);
        assert_eq!(document.position, vec2(0., -420.));
        document.locked = true;
        document.close_canvas(1);
        assert_eq!(document.workspace.others.len(), 1);
        document.locked = false;
        document.close_canvas(1);
        assert!(document.workspace.others.is_empty());
        assert_eq!(cache.missing_count(), 0);
    }
}
