use super::*;

pub fn visible_cells(
    view: Rect,
    origin: Pos2,
    step: f32,
    columns: usize,
    count: usize,
    focus: Option<Pos2>,
) -> Vec<usize> {
    let first = (view.min - origin) / step;
    let last = (view.max - origin) / step;
    let mut visible = Vec::new();
    for row in first.y.floor() as usize..(last.y.ceil() as usize).min(count.div_ceil(columns)) {
        for column in first.x.floor() as usize..(last.x.ceil() as usize).min(columns) {
            let index = row * columns + column;
            if index < count {
                visible.push(index)
            }
        }
    }
    if let Some(point) = focus {
        let target = (point - origin) / step - Vec2::splat(0.5);
        visible.sort_unstable_by_key(|index| {
            let cell = vec2((index % columns) as f32, (index / columns) as f32);
            ((target - cell).length_sq().to_bits(), *index)
        })
    }
    visible
}
pub fn checker(painter: &Painter, rect: Rect, tile: f32) {
    let context = painter.ctx();
    let key = Id::new("alpha tiles");
    let texture = context
        .data(|data| data.get_temp::<TextureHandle>(key))
        .unwrap_or_else(|| {
            let light = Color32::from_gray(172);
            let dark = Color32::from_gray(124);
            let image = ColorImage {
                size: [2, 2],
                pixels: vec![light, dark, dark, light],
            };
            let texture = context.load_texture(
                "alpha tiles",
                image,
                TextureOptions {
                    wrap_mode: TextureWrapMode::Repeat,
                    ..TextureOptions::NEAREST
                },
            );
            context.data_mut(|data| data.insert_temp(key, texture.clone()));
            texture
        });
    let clipped = rect.intersect(painter.clip_rect());
    if clipped.is_positive() {
        let uv = Rect::from_min_size(Pos2::ZERO, clipped.size() / (tile * 2.));
        painter.image(texture.id(), clipped, uv, Color32::WHITE);
    }
}
impl State {
    pub fn column_count(&self, count: usize) -> usize {
        if self.opts.columns == 0 {
            (count as f32).sqrt().ceil() as usize
        } else {
            self.opts.columns.min(count)
        }
        .max(1)
    }
    pub fn reflow_columns(&mut self, columns: usize) {
        let count = self.grid_count();
        let old = self.column_count(count);
        self.opts.columns = columns;
        let new = self.column_count(count);
        if old == new || self.files.is_empty() {
            return;
        }
        let step = 260. * self.zoom;
        let grid_center = |width: usize| vec2(width as f32, count.div_ceil(width) as f32) * 0.5;
        let focus = grid_center(old) - self.pan / step;
        let row = (focus.y.floor() as usize).min((self.files.len() - 1) / old);
        let column = (focus.x.floor() as usize).min(old - 1);
        let anchor = (row * old + column).min(self.files.len() - 1);
        let offset = |width: usize| {
            vec2((anchor % width) as f32, (anchor / width) as f32) - grid_center(width)
        };
        self.pan += (offset(old) - offset(new)) * step;
        self.preview_focus = None;
    }
    // Keep the first intersecting page as the anchor. Only visible pages and
    // their immediate neighbours need dimensions, even for long sequences.
    pub fn webtoon_pages(
        &mut self,
        view: Rect,
        cache: &mut Cache,
        scroll: Vec2,
    ) -> Vec<(usize, Rect)> {
        let width = (view.width() * self.zoom).max(1.);
        self.pan += scroll;
        let horizontal = ((width - view.width()) * 0.5).max(0.);
        self.pan.x = self.pan.x.clamp(-horizontal, horizontal);
        let height = |index: usize, cache: &mut Cache| -> Option<f32> {
            match cache
                .get(&self.files[index], false)
                .or_else(|| cache.get(&self.files[index], true))
            {
                Some(Ok((_, size, _))) => {
                    let rotated = rotated(size, self.rotation);
                    Some((width * rotated.y / rotated.x).max(1.))
                }
                Some(Err(_)) => Some(90.),
                None => None,
            }
        };
        let previous = self.index;
        while self.pan.y > 0. && self.index > 0 {
            let Some(before) = height(self.index - 1, cache) else {
                break;
            };
            self.index -= 1;
            self.pan.y -= before;
        }
        if self.index == 0 {
            self.pan.y = self.pan.y.min(0.)
        }
        while self.index + 1 < self.files.len() {
            let Some(current) = height(self.index, cache) else {
                break;
            };
            if self.pan.y + current > 0. {
                break;
            }
            self.pan.y += current;
            self.index += 1;
        }
        let mut pages = Vec::new();
        let mut top = view.top() + self.pan.y;
        let left = view.center().x + self.pan.x - width * 0.5;
        let mut next = self.index;
        while next < self.files.len() && top < view.bottom() {
            let Some(extent) = height(next, cache) else {
                break;
            };
            pages.push((
                next,
                Rect::from_min_size(pos2(left, top), vec2(width, extent)),
            ));
            top += extent;
            next += 1;
        }
        if next == self.files.len() && top < view.bottom() && !pages.is_empty() {
            let gap = view.bottom() - top;
            while self.index > 0 && self.pan.y + gap > 0. {
                let Some(before) = height(self.index - 1, cache) else {
                    break;
                };
                self.index -= 1;
                self.pan.y -= before;
                pages.insert(
                    0,
                    (
                        self.index,
                        Rect::from_min_size(
                            pos2(left, view.top() + self.pan.y),
                            vec2(width, before),
                        ),
                    ),
                );
            }
            let adjustment = gap.min((-self.pan.y).max(0.));
            self.pan.y += adjustment;
            for (_, rect) in &mut pages {
                *rect = rect.translate(vec2(0., adjustment))
            }
        }
        if previous != self.index {
            self.clear_selection();
            self.reveal = true;
        }
        pages
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reading_direction_and_stride() {
        let mut state = State::default();
        let context = Context::default();
        state.files = ["one", "two", "three"].map(PathBuf::from).to_vec();
        state.command("Manga", &context);
        assert!(state.opts.spread && state.opts.rtl && !state.board);
        state.go(1);
        assert_eq!(state.index, 2);
        state.command("Reverse spread", &context);
        assert!(!state.opts.rtl && state.opts.spread);
        state.command("Webtoon", &context);
        assert!(state.opts.webtoon && !state.opts.spread);
        state.command("Comics", &context);
        assert!(!state.opts.webtoon && !state.opts.rtl && state.opts.spread);
    }
    #[test]
    fn columns_keep_camera_on_same_image() {
        let mut state = State::default();
        state.files = vec![PathBuf::new(); 23];
        state.board = true;
        state.index = 17;
        state.zoom = 0.75;
        state.center_board();
        let shift = vec2(36., -14.);
        state.pan += shift;
        for columns in [1, 8, 23, 0] {
            state.reflow_columns(columns);
            let actual = state.pan;
            state.center_board();
            assert_eq!(actual, state.pan + shift);
            state.pan = actual;
        }
    }
    #[test]
    fn canvas_priority() {
        let view = Rect::from_min_size(Pos2::ZERO, Vec2::splat(100.));
        let near = visible_cells(view, Pos2::ZERO, 10., 10, 100, Some(pos2(95., 95.)));
        assert_eq!(near[0], 99);
        assert_eq!(near.len(), 100);
        assert_eq!(visible_cells(view, Pos2::ZERO, 10., 10, 100, None)[0], 0);
        let mut state = State::default();
        assert_eq!(state.column_count(10), 4);
        state.opts.columns = 3;
        assert_eq!(state.column_count(10), 3);
    }
}
