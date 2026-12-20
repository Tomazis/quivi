use super::*;
#[derive(serde::Serialize, serde::Deserialize, Clone)]
pub struct Piece {
    path: PathBuf,
    src: Rect,
    at: Pos2,
    size: Vec2,
}
impl Piece {
    pub fn new(path: PathBuf) -> Result<Self> {
        let (width, height) = dimensions(&path)?;
        let size = vec2(width as _, height as _);
        Ok(Self {
            path,
            src: Rect::from_min_size(Pos2::ZERO, size),
            at: Pos2::ZERO,
            size,
        })
    }
    fn rect(&self) -> Rect {
        Rect::from_min_size(self.at, self.src.size())
    }
    fn pixels(&self) -> Result<image::RgbaImage> {
        let im = images::decode_file(&self.path)?;
        if (im.width(), im.height()) != (self.size.x as u32, self.size.y as u32) {
            return Err("Source dimensions changed. Add the image again.".into());
        }
        Ok(im
            .crop_imm(
                self.src.left() as _,
                self.src.top() as _,
                self.src.width() as _,
                self.src.height() as _,
            )
            .into_rgba8())
    }
}
#[derive(serde::Serialize, serde::Deserialize, Clone, Default)]
pub struct LayoutEditor {
    pub output_name: String,
    pub feedback: String,
    pub items: Vec<Piece>,
    selected: usize,
    pub incoming: Option<Piece>,
    moving: Option<usize>,
    cut: bool,
    rows: bool,
    percent: f32,
    #[serde(skip)]
    dragging_cut: bool,
}
fn bounds(items: &[Piece]) -> Rect {
    items.iter().fold(Rect::NOTHING, |bounds_rect, piece| {
        bounds_rect.union(piece.rect())
    })
}
fn snap(items: &[Piece], skip: Option<usize>, size: Vec2, point: Pos2) -> Pos2 {
    let others = || {
        items
            .iter()
            .enumerate()
            .filter(|(index, _)| Some(*index) != skip)
            .map(|(_, piece)| piece.rect())
    };
    let mut best = f32::INFINITY;
    let mut pos = Pos2::ZERO;
    for neighbor in others() {
        for at in [
            neighbor.left_top() - vec2(size.x, 0.),
            neighbor.right_top(),
            neighbor.left_top() - vec2(0., size.y),
            neighbor.left_bottom(),
        ] {
            let rect = Rect::from_min_size(at, size);
            let distance =
                rect.distance_sq_to_pos(point) + rect.center().distance_sq(point) * 0.00001;
            if distance < best
                && !others().any(|other_rect| other_rect.intersect(rect).is_positive())
            {
                pos = at;
                best = distance
            }
        }
    }
    pos
}
fn stem(path: &Path) -> String {
    path.file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}
pub fn available_path(path: &Path) -> Result<PathBuf> {
    if !path.try_exists()? {
        return Ok(path.to_owned());
    }
    let base = stem(path);
    for counter in 2..=100000 {
        let candidate = path.with_file_name(format!("{base} ({counter}).png"));
        if !candidate.try_exists()? {
            return Ok(candidate);
        }
    }
    Err("No available filename".into())
}
fn piece_name(piece: &Piece, base: &str, number: usize) -> String {
    let base = base.trim();
    let prefix = if base.is_empty() {
        stem(&piece.path)
    } else {
        base.to_owned()
    };
    format!("{prefix}-{number:03}.png")
}
pub fn export(items: &[Piece], dest: &Path, parts: bool, base: &str) -> Result<Vec<PathBuf>> {
    if parts {
        if base.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|'])
            || base.chars().any(char::is_control)
        {
            return Err(local("Invalid filename").into());
        }
        let mut files = vec![];
        for (index, piece) in items.iter().enumerate() {
            let path = available_path(&dest.join(piece_name(piece, base, index + 1)))?;
            let mut tmp = tempfile::NamedTempFile::new_in(dest)?;
            piece
                .pixels()?
                .write_to(&mut tmp, image::ImageFormat::Png)?;
            files.push((tmp, path));
        }
        let mut saved = Vec::new();
        for (tmp, path) in files {
            tmp.persist_noclobber(&path)?;
            saved.push(path);
        }
        Ok(saved)
    } else {
        let area = bounds(items);
        if area.area() > 200_000_000. {
            return Err("Layout exceeds 200 megapixels. Remove some images.".into());
        }
        let mut out = image::RgbaImage::new(area.width() as _, area.height() as _);
        for piece in items {
            let offset = piece.at - area.min;
            image::imageops::replace(&mut out, &piece.pixels()?, offset.x as _, offset.y as _)
        }
        let mut tmp = tempfile::NamedTempFile::new_in(dest.parent().unwrap())?;
        out.write_to(&mut tmp, image::ImageFormat::Png)?;
        let output = available_path(dest)?;
        tmp.persist_noclobber(&output)?;
        Ok(vec![output])
    }
}
impl LayoutEditor {
    pub fn uses_directory(&self, path: &Path) -> bool {
        self.items
            .iter()
            .chain(&self.incoming)
            .any(|piece| piece.path.starts_with(path))
    }
    pub fn relocate(&mut self, from: &Path, to: &Path) {
        for piece in &mut self.items {
            if let Ok(relative) = piece.path.strip_prefix(from) {
                piece.path = if relative.as_os_str().is_empty() {
                    to.to_owned()
                } else {
                    to.join(relative)
                }
            }
        }
    }
    pub fn add(&mut self, mut piece: Piece) {
        if !self.items.is_empty() {
            piece.at = bounds(&self.items).right_top()
        }
        self.selected = self.items.len();
        self.items.push(piece);
        self.cut = false
    }
    pub fn start_cut(&mut self) {
        self.cut = true;
        self.percent = 50.;
        self.rows = false
    }
    fn offset(&self) -> f32 {
        let size = self.items[self.selected].src.size()[self.rows as usize];
        (size * self.percent / 100.).round().max(1.).min(size - 1.)
    }
    fn split(&mut self) {
        let axis = self.rows as usize;
        let amount = self.offset();
        if amount < 1. {
            return;
        }
        let first_piece = &mut self.items[self.selected];
        let mut second_piece = first_piece.clone();
        first_piece.src.max[axis] = first_piece.src.min[axis] + amount;
        second_piece.src.min[axis] = first_piece.src.max[axis];
        second_piece.at[axis] += amount;
        self.items.insert(self.selected + 1, second_piece);
        self.cut = false
    }
    pub fn show(
        &mut self,
        ui: &mut Ui,
        cache: &mut Cache,
        busy: bool,
        archive: Option<(&Path, &Path)>,
    ) -> Option<(PathBuf, bool)> {
        let mut save = None;

        ui.label(local(
            "Drag from Files or Ctrl-drag an image here. Drop beside an edge to snap.",
        ));
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(!self.items.is_empty(), Button::new(local("Split…")))
                .clicked()
            {
                self.start_cut()
            }
            if ui
                .add_enabled(!self.items.is_empty(), Button::new(local("Remove")))
                .clicked()
            {
                self.items.remove(self.selected);
                self.selected = self.selected.saturating_sub(1);
                self.cut = false
            }
            if ui.button(local("Clear")).clicked() {
                self.items.clear();
                self.output_name.clear();
                self.feedback.clear();
                self.selected = 0;
                self.cut = false
            }
        });
        if self.cut && !self.items.is_empty() {
            ui.horizontal_wrapped(|ui| {
                ui.selectable_value(&mut self.rows, false, local("Left / right"));
                ui.selectable_value(&mut self.rows, true, local("Top / bottom"));
            });
            ui.add(
                Slider::new(&mut self.percent, 0.01..=99.99)
                    .max_decimals(2)
                    .suffix("%"),
            );
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(self.offset() > 0., Button::new(local("Apply split")))
                    .clicked()
                {
                    self.split()
                }
                if ui.button(local("Cancel")).clicked() {
                    self.cut = false
                }
            });
        }
        let source = self.items.get(self.selected).or_else(|| self.items.first());
        let dialog = || {
            let mut picker = FileDialog::new();
            if let Some(piece) = source {
                let origin = archive
                    .filter(|(folder, _)| piece.path.starts_with(folder))
                    .map_or(piece.path.as_path(), |(_, archive)| archive);
                if let Some(parent) = origin.parent() {
                    picker = picker.set_directory(parent);
                }
            }
            picker
        };
        if let Some(first) = self.items.first() {
            ui.horizontal(|ui| {
                ui.label(local("Base name"));
                ui.add(
                    TextEdit::singleline(&mut self.output_name)
                        .hint_text(stem(&first.path))
                        .desired_width(ui.available_width()),
                );
            });
            ui.weak(format!(
                "{}  ·  {}",
                local("Pieces"),
                piece_name(first, &self.output_name, 1)
            ));
        }
        if !self.feedback.is_empty() {
            ui.add(Label::new(&self.feedback).truncate())
                .on_hover_text(&self.feedback);
        }
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(
                    !busy && !self.items.is_empty(),
                    Button::new(local("Save layout…")),
                )
                .on_hover_text(local("Save as a new transparent PNG"))
                .clicked()
            {
                let base = if self.output_name.trim().is_empty() {
                    format!("{}-layout", stem(&self.items[0].path))
                } else {
                    self.output_name.trim().to_owned()
                };
                save = dialog()
                    .add_filter("PNG", &["png"])
                    .set_file_name(format!("{base}.png"))
                    .save_file()
                    .map(|mut piece| {
                        piece.set_extension("png");
                        (piece, false)
                    })
            }
            if ui
                .add_enabled(
                    !busy && !self.items.is_empty(),
                    Button::new(local("Save pieces…")),
                )
                .on_hover_text(local("Save each piece as a separate PNG in a folder"))
                .clicked()
            {
                save = dialog().pick_folder().map(|folder| (folder, true))
            }
        });
        let (view, response) = ui.allocate_exact_size(
            ui.available_size().max(vec2(32., 32.)),
            Sense::click_and_drag(),
        );
        let paint = ui.painter_at(view);
        paint.rect_filled(view, 5., Color32::from_rgb(15, 18, 21));
        let bounds = if self.items.is_empty() {
            Rect::from_center_size(Pos2::ZERO, Vec2::splat(1.))
        } else {
            bounds(&self.items)
        };
        let scale =
            (view.width() / (bounds.width() * 1.7)).min(view.height() / (bounds.height() * 1.7));
        let screen = |bounds_rect: Rect| {
            Rect::from_center_size(
                view.center() + (bounds_rect.center() - bounds.center()) * scale,
                bounds_rect.size() * scale,
            )
        };
        let pointer = ui.input(|input| input.pointer.interact_pos());
        let hit = |pos: Pos2| {
            self.items
                .iter()
                .position(|piece| screen(piece.rect()).contains(pos))
        };
        if response.clicked() {
            if let Some(index) = pointer.and_then(hit) {
                self.selected = index
            }
        }
        if self.cut && !self.items.is_empty() {
            let axis = usize::from(self.rows);
            let rect = screen(self.items[self.selected].rect());
            let mut handle = rect;
            let center = rect.min[axis] + self.offset() * scale;
            handle.min[axis] = center - 7.;
            handle.max[axis] = center + 7.;
            if response.drag_started_by(PointerButton::Primary) {
                self.dragging_cut = ui.input(|input| {
                    input
                        .pointer
                        .press_origin()
                        .is_some_and(|start| handle.contains(start))
                });
            }
            if self.dragging_cut
                || response
                    .hover_pos()
                    .is_some_and(|point| handle.contains(point))
            {
                ui.ctx().set_cursor_icon(if self.rows {
                    CursorIcon::ResizeVertical
                } else {
                    CursorIcon::ResizeHorizontal
                });
            }
            if self.dragging_cut {
                if let Some(point) = pointer {
                    self.percent = ((point[axis] - rect.min[axis]) / rect.size()[axis] * 100.)
                        .clamp(0.01, 99.99);
                }
            }
        }
        if !response.dragged() {
            self.dragging_cut = false;
        }
        if !self.dragging_cut
            && !self.cut
            && self.moving.is_none()
            && ui.input(|input| {
                input.pointer.primary_down()
                    && input.pointer.is_decidedly_dragging()
                    && input
                        .pointer
                        .press_origin()
                        .is_some_and(|position| view.contains(position))
            })
        {
            self.moving = ui.input(|input| input.pointer.press_origin()).and_then(hit);
            if let Some(input) = self.moving {
                self.selected = input
            }
        }
        for (index, piece) in self.items.iter().enumerate() {
            let rect = screen(piece.rect());
            let uv = Rect::from_min_max(
                (piece.src.min.to_vec2() / piece.size).to_pos2(),
                (piece.src.max.to_vec2() / piece.size).to_pos2(),
            );
            if let Some(Ok((tex, _, _))) = cache.get(&piece.path, true) {
                paint.image(tex.id(), rect, uv, Color32::WHITE);
            }
            paint.rect_stroke(
                rect,
                0.,
                Stroke::new(1.0_f32, Color32::GRAY),
                StrokeKind::Inside,
            );
            if index == self.selected {
                paint.rect_stroke(
                    rect,
                    0.,
                    Stroke::new(2.0_f32, Color32::LIGHT_BLUE),
                    StrokeKind::Inside,
                );
                if self.cut {
                    let mut line_start = rect.min;
                    let mut line_end = rect.max;
                    let row_count = self.rows as usize;
                    line_start[row_count] += self.offset() * scale;
                    line_end[row_count] = line_start[row_count];
                    paint.line_segment([line_start, line_end], (2., Color32::YELLOW));
                    paint.circle_filled(
                        line_start + (line_end - line_start) * 0.5,
                        5.,
                        Color32::YELLOW,
                    );
                }
            }
        }
        if let Some(pos) = pointer.filter(|position| view.contains(*position)) {
            if let Some(piece) = self
                .incoming
                .as_ref()
                .or_else(|| self.moving.and_then(|index| self.items.get(index)))
            {
                let size = piece.src.size();
                let at = snap(
                    &self.items,
                    self.moving,
                    size,
                    bounds.center() + (pos - view.center()) / scale,
                );
                let preview = if self.items.is_empty() {
                    view.shrink(8.)
                } else {
                    screen(Rect::from_min_size(at, size))
                };
                paint.rect_filled(
                    preview,
                    2.,
                    Color32::from_rgba_unmultiplied(66, 194, 225, 95),
                );
                if ui.input(|input| input.pointer.primary_released()) {
                    if let Some(piece) = self.incoming.take() {
                        self.add(piece)
                    }
                    self.items[self.selected].at = at;
                    ui.ctx().request_repaint();
                }
            }
        }
        if !ui.input(|input| input.pointer.primary_down()) {
            self.moving = None;
            self.incoming = None
        }
        save
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cut_drag_moves_divider_without_moving_piece() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let source = folder.path().join("page.png");
        image::RgbaImage::new(200, 200).save(&source)?;
        let mut editor = LayoutEditor::default();
        editor.add(Piece::new(source)?);
        editor.start_cut();
        let context = Context::default();
        let (mut cache, _) = crate::images::canvas_tests::fixture();
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(600., 800.));
        let button = |pos, pressed| Event::PointerButton {
            pos,
            pressed,
            button: PointerButton::Primary,
            modifiers: Modifiers::NONE,
        };
        let start = pos2(300., 500.);
        let end = pos2(365., 500.);
        for events in [
            vec![],
            vec![Event::PointerMoved(start), button(start, true)],
            vec![Event::PointerMoved(end)],
            vec![button(end, false)],
        ] {
            let _ = context.run(
                RawInput {
                    screen_rect: Some(screen),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    CentralPanel::default().show(ctx, |ui| {
                        editor.show(ui, &mut cache, false, None);
                    });
                },
            );
        }
        assert!(editor.offset() > 120.);
        assert_eq!(editor.items[0].at, Pos2::ZERO);
        Ok(())
    }
    #[test]
    fn cube_net_and_pages() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let src = dir.path().join("source.png");
        let source = image::RgbaImage::from_fn(11, 11, |column, row| {
            image::Rgba([column as u8, row as u8, 4, 255])
        });
        source.save(&src)?;
        let mut ed = LayoutEditor::default();
        ed.add(Piece::new(src.clone())?);
        for (column, row) in [(0, -1), (-1, 0), (1, 0), (2, 0), (0, 1)] {
            let mut piece = Piece::new(src.clone())?;
            let target = pos2(column as f32 * 11., row as f32 * 11.);
            piece.at = snap(&ed.items, None, piece.size, target + Vec2::splat(5.5));
            assert_eq!(piece.at, target);
            ed.items.push(piece)
        }
        let dest = dir.path().join("cube.png");
        export(&ed.items, &dest, false, "")?;
        let cube = image::open(dest)?.into_rgba8();
        assert_eq!(cube.dimensions(), (44, 33));
        assert_eq!(cube[(0, 0)][3], 0);
        assert_eq!(cube.pixels().filter(|pixel| pixel[3] > 0).count(), 726);
        ed.items.truncate(1);
        ed.start_cut();
        ed.split();
        ed.selected = 1;
        ed.start_cut();
        ed.rows = true;
        ed.split();
        export(&ed.items, dir.path(), true, "")?;
        let copies = export(&ed.items, dir.path(), true, "")?;
        assert_eq!(copies[0], dir.path().join("source-001 (2).png"));
        assert!(copies[0].is_file());
        export(&ed.items, dir.path(), true, "chapter")?;
        assert!(dir.path().join("chapter-003.png").is_file());
        assert!(export(&ed.items, dir.path(), true, "../invalid").is_err());
        for (index, (width, height)) in [(6, 11), (5, 6), (5, 5)].into_iter().enumerate() {
            assert_eq!(
                image::image_dimensions(dir.path().join(format!("source-{:03}.png", index + 1)))?,
                (width, height)
            )
        }
        let joined = dir.path().join("restored.png");
        export(&ed.items, &joined, false, "")?;
        assert_eq!(image::open(joined)?.into_rgba8(), source);
        Ok(())
    }
}
