use super::*;
#[derive(Clone)]
pub struct Piece {
    path: PathBuf,
    src: Rect,
    at: Pos2,
    size: Vec2,
}
impl Piece {
    pub fn new(path: PathBuf) -> Result<Self> {
        let (w, h) = dimensions(&path)?;
        let size = vec2(w as _, h as _);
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
#[derive(Default)]
pub struct LayoutEditor {
    pub items: Vec<Piece>,
    selected: usize,
    pub incoming: Option<Piece>,
    moving: Option<usize>,
    cut: bool,
    rows: bool,
    percent: u32,
}
fn bounds(items: &[Piece]) -> Rect {
    items.iter().fold(Rect::NOTHING, |b, p| b.union(p.rect()))
}
fn snap(items: &[Piece], skip: Option<usize>, size: Vec2, point: Pos2) -> Pos2 {
    let others = || {
        items
            .iter()
            .enumerate()
            .filter(|(i, _)| Some(*i) != skip)
            .map(|(_, p)| p.rect())
    };
    let mut best = f32::INFINITY;
    let mut pos = Pos2::ZERO;
    for r in others() {
        for at in [
            r.left_top() - vec2(size.x, 0.),
            r.right_top(),
            r.left_top() - vec2(0., size.y),
            r.left_bottom(),
        ] {
            let rect = Rect::from_min_size(at, size);
            let d = rect.distance_sq_to_pos(point) + rect.center().distance_sq(point) * 0.00001;
            if d < best && !others().any(|b| b.intersect(rect).is_positive()) {
                pos = at;
                best = d
            }
        }
    }
    pos
}
pub fn export(items: &[Piece], dest: &Path, parts: bool) -> Result<()> {
    if parts {
        let mut files = vec![];
        for (i, p) in items.iter().enumerate() {
            let path = dest.join(format!("page-{:03}.png", i + 1));
            if path.exists() {
                return Err(
                    format!("{} already exists. Choose another folder.", path.display()).into(),
                );
            }
            let mut tmp = tempfile::NamedTempFile::new_in(dest)?;
            p.pixels()?.write_to(&mut tmp, image::ImageFormat::Png)?;
            files.push((tmp, path));
        }
        for (tmp, path) in files {
            tmp.persist_noclobber(path)?;
        }
    } else {
        let b = bounds(items);
        if b.area() > 200_000_000. {
            return Err("Layout exceeds 200 megapixels. Remove some images.".into());
        }
        let mut out = image::RgbaImage::new(b.width() as _, b.height() as _);
        for p in items {
            let offset = p.at - b.min;
            image::imageops::replace(&mut out, &p.pixels()?, offset.x as _, offset.y as _)
        }
        let mut tmp = tempfile::NamedTempFile::new_in(dest.parent().unwrap())?;
        out.write_to(&mut tmp, image::ImageFormat::Png)?;
        tmp.persist_noclobber(dest)?;
    }
    Ok(())
}
impl LayoutEditor {
    pub fn relocate(&mut self, from: &Path, to: &Path) {
        for p in &mut self.items {
            if p.path == from {
                p.path = to.to_owned()
            }
        }
    }
    pub fn add(&mut self, mut p: Piece) {
        if !self.items.is_empty() {
            p.at = bounds(&self.items).right_top()
        }
        self.selected = self.items.len();
        self.items.push(p);
        self.cut = false
    }
    pub fn start_cut(&mut self) {
        self.cut = true;
        self.percent = 50;
        self.rows = false
    }
    fn offset(&self) -> f32 {
        let size = self.items[self.selected].src.size()[self.rows as usize];
        (size * self.percent as f32 / 100.)
            .round()
            .max(1.)
            .min(size - 1.)
    }
    fn split(&mut self) {
        let axis = self.rows as usize;
        let amount = self.offset();
        if amount < 1. {
            return;
        }
        let a = &mut self.items[self.selected];
        let mut b = a.clone();
        a.src.max[axis] = a.src.min[axis] + amount;
        b.src.min[axis] = a.src.max[axis];
        b.at[axis] += amount;
        self.items.insert(self.selected + 1, b);
        self.cut = false
    }
    pub fn show(&mut self, ui: &mut Ui, cache: &mut Cache, busy: bool) -> Option<(PathBuf, bool)> {
        let mut save = None;

        ui.label("Drag from Files or Ctrl-drag an image here. Drop beside an edge to snap.");
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(!self.items.is_empty(), Button::new("Split…"))
                .clicked()
            {
                self.start_cut()
            }
            if ui
                .add_enabled(!self.items.is_empty(), Button::new("Remove"))
                .clicked()
            {
                self.items.remove(self.selected);
                self.selected = self.selected.saturating_sub(1);
                self.cut = false
            }
            if ui.button("Clear").clicked() {
                self.items.clear();
                self.selected = 0;
                self.cut = false
            }
        });
        if self.cut && !self.items.is_empty() {
            ui.horizontal_wrapped(|ui| {
                ui.selectable_value(&mut self.rows, false, "Left / right");
                ui.selectable_value(&mut self.rows, true, "Top / bottom");
            });
            ui.add(Slider::new(&mut self.percent, 1..=99).suffix("%"));
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(self.offset() > 0., Button::new("Apply split"))
                    .clicked()
                {
                    self.split()
                }
                if ui.button("Cancel").clicked() {
                    self.cut = false
                }
            });
        }
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(!busy && !self.items.is_empty(), Button::new("Save layout…"))
                .on_hover_text("Save as a new transparent PNG")
                .clicked()
            {
                save = FileDialog::new()
                    .add_filter("PNG", &["png"])
                    .set_file_name("layout.png")
                    .save_file()
                    .map(|mut p| {
                        p.set_extension("png");
                        (p, false)
                    })
            }
            if ui
                .add_enabled(!busy && !self.items.is_empty(), Button::new("Save pieces…"))
                .on_hover_text("Save each piece as a separate PNG in a folder")
                .clicked()
            {
                save = FileDialog::new().pick_folder().map(|p| (p, true))
            }
        });
        let (view, r) = ui.allocate_exact_size(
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
        let screen = |b: Rect| {
            Rect::from_center_size(
                view.center() + (b.center() - bounds.center()) * scale,
                b.size() * scale,
            )
        };
        let pointer = ui.input(|i| i.pointer.interact_pos());
        let hit = |pos: Pos2| {
            self.items
                .iter()
                .position(|p| screen(p.rect()).contains(pos))
        };
        if r.clicked() {
            if let Some(i) = pointer.and_then(hit) {
                self.selected = i
            }
        }
        if self.moving.is_none()
            && ui.input(|i| {
                i.pointer.primary_down()
                    && i.pointer.is_decidedly_dragging()
                    && i.pointer.press_origin().is_some_and(|p| view.contains(p))
            })
        {
            self.moving = ui.input(|i| i.pointer.press_origin()).and_then(hit);
            if let Some(i) = self.moving {
                self.selected = i
            }
        }
        for (i, p) in self.items.iter().enumerate() {
            let rect = screen(p.rect());
            let uv = Rect::from_min_max(
                (p.src.min.to_vec2() / p.size).to_pos2(),
                (p.src.max.to_vec2() / p.size).to_pos2(),
            );
            if let Some(Ok((tex, _))) = cache.get(&p.path, true) {
                paint.image(tex.id(), rect, uv, Color32::WHITE);
            }
            paint.rect_stroke(
                rect,
                0.,
                Stroke::new(1.0_f32, Color32::GRAY),
                StrokeKind::Inside,
            );
            if i == self.selected {
                paint.rect_stroke(
                    rect,
                    0.,
                    Stroke::new(2.0_f32, Color32::LIGHT_BLUE),
                    StrokeKind::Inside,
                );
                if self.cut {
                    let mut a = rect.min;
                    let mut b = rect.max;
                    let k = self.rows as usize;
                    a[k] += self.offset() * scale;
                    b[k] = a[k];
                    paint.line_segment([a, b], (2., Color32::YELLOW));
                }
            }
        }
        if let Some(pos) = pointer.filter(|p| view.contains(*p)) {
            if let Some(p) = self
                .incoming
                .as_ref()
                .or_else(|| self.moving.and_then(|i| self.items.get(i)))
            {
                let size = p.src.size();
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
                if ui.input(|i| i.pointer.primary_released()) {
                    if let Some(p) = self.incoming.take() {
                        self.add(p)
                    }
                    self.items[self.selected].at = at;
                    ui.ctx().request_repaint();
                }
            }
        }
        if !ui.input(|i| i.pointer.primary_down()) {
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
    fn cube_net_and_pages() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let src = dir.path().join("source.png");
        let source =
            image::RgbaImage::from_fn(11, 11, |x, y| image::Rgba([x as u8, y as u8, 4, 255]));
        source.save(&src)?;
        let mut ed = LayoutEditor::default();
        ed.add(Piece::new(src.clone())?);
        for (x, y) in [(0, -1), (-1, 0), (1, 0), (2, 0), (0, 1)] {
            let mut p = Piece::new(src.clone())?;
            let target = pos2(x as f32 * 11., y as f32 * 11.);
            p.at = snap(&ed.items, None, p.size, target + Vec2::splat(5.5));
            assert_eq!(p.at, target);
            ed.items.push(p)
        }
        let dest = dir.path().join("cube.png");
        export(&ed.items, &dest, false)?;
        let cube = image::open(dest)?.into_rgba8();
        assert_eq!(cube.dimensions(), (44, 33));
        assert_eq!(cube[(0, 0)][3], 0);
        assert_eq!(cube.pixels().filter(|p| p[3] > 0).count(), 726);
        ed.items.truncate(1);
        ed.start_cut();
        ed.split();
        ed.selected = 1;
        ed.start_cut();
        ed.rows = true;
        ed.split();
        export(&ed.items, dir.path(), true)?;
        assert!(export(&ed.items, dir.path(), true).is_err());
        for (i, (w, h)) in [(6, 11), (5, 6), (5, 5)].into_iter().enumerate() {
            assert_eq!(
                image::image_dimensions(dir.path().join(format!("page-{:03}.png", i + 1)))?,
                (w, h)
            )
        }
        let joined = dir.path().join("restored.png");
        export(&ed.items, &joined, false)?;
        assert_eq!(image::open(joined)?.into_rgba8(), source);
        Ok(())
    }
}
