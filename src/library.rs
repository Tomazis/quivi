use super::*;
use arboard::{Clipboard, ImageData};
#[derive(Default, Copy, Clone, PartialEq, Eq, Debug)]
pub enum Sort {
    #[default]
    Name,
    Modified,
    Size,
}
impl Sort {
    fn title(self) -> &'static str {
        match self {
            Self::Name => "Name",
            Self::Modified => "Date modified",
            Self::Size => "File size",
        }
    }
}
impl State {
    pub fn reorder(&mut self, focus: Option<PathBuf>) {
        self.files
            .sort_by(|a, b| natord::compare_ignore_case(&name(a), &name(b)));
        match self.sort {
            Sort::Modified => self
                .files
                .sort_by_cached_key(|p| p.metadata().and_then(|m| m.modified()).ok()),
            Sort::Size => self
                .files
                .sort_by_cached_key(|p| p.metadata().map(|m| m.len()).ok()),
            Sort::Name => {}
        }
        if self.descending {
            self.files.reverse()
        }
        self.canvas_cache.ranks = self
            .files
            .iter()
            .cloned()
            .enumerate()
            .map(|(i, p)| (p, i))
            .collect();
        self.status_size = None;
        self.index = focus
            .and_then(|p| self.files.iter().position(|f| *f == p))
            .unwrap_or(0);
        self.file_size = None;
        self.reveal = true;
        self.sources.clear();
        self.drag_origin = None;
        if let Some(camera) = &mut self.camera {
            camera.0 = usize::MAX
        }
        self.center_board();
    }
    pub fn sort_controls(&mut self, ui: &mut Ui) {
        let old = (self.sort, self.descending);
        ui.horizontal(|ui| {
            ComboBox::from_id_salt("sort")
                .width((ui.available_width() - 40.).clamp(95., 230.))
                .selected_text(self.sort.title())
                .show_ui(ui, |ui| {
                    for mode in [Sort::Name, Sort::Modified, Sort::Size] {
                        if ui
                            .selectable_value(&mut self.sort, mode, mode.title())
                            .changed()
                        {
                            self.descending = mode != Sort::Name;
                        }
                    }
                });
            let arrow = ui.add_sized([27., 24.], Button::new(""));
            let c = arrow.rect.center();
            let dy = if self.descending { 3. } else { -3. };
            ui.painter().add(Shape::convex_polygon(
                vec![c + vec2(-5., -dy), c + vec2(5., -dy), c + vec2(0., dy)],
                ui.visuals().text_color(),
                Stroke::NONE,
            ));
            if arrow
                .on_hover_text(if self.descending {
                    "Descending · click to reverse"
                } else {
                    "Ascending · click to reverse"
                })
                .clicked()
            {
                self.descending = !self.descending
            }
        });
        if old != (self.sort, self.descending) {
            self.reorder(self.current())
        }
    }
    fn import_pixels(&mut self, img: ImageData<'_>) -> Result<PathBuf> {
        let dir = tempfile::tempdir()?;
        let p = dir
            .path()
            .join(format!("Clipboard {:03}.png", self.clips.len() + 1));
        image::save_buffer(
            &p,
            &img.bytes,
            img.width.try_into()?,
            img.height.try_into()?,
            image::ColorType::Rgba8,
        )?;
        self.clips.push(dir);
        Ok(p)
    }
    fn paste(&mut self) -> Result<()> {
        let mut cb = Clipboard::new()?;
        let mut paths = cb.get().file_list().unwrap_or_default();
        paths.retain(|p| supported(p) && p.is_file());
        if paths.is_empty() {
            let img = cb
                .get_image()
                .map_err(|_| "Copy an image or image files first.")?;
            drop(cb);
            paths.push(self.import_pixels(img)?);
        }
        let focus = paths[0].clone();
        for p in paths {
            if !self.files.contains(&p) {
                self.files.push(p)
            }
        }
        self.reorder(Some(focus));
        self.search = search::Search::default();
        self.select(self.index);
        Ok(())
    }
    pub fn clipboard_action(&mut self, ctx: &Context, paste: bool) {
        let result = if paste {
            self.paste()
        } else if let Some(p) = self.current() {
            copy_image(&p)
        } else {
            return;
        };
        match result {
            Ok(()) => {
                self.message = if paste {
                    "Image pasted"
                } else {
                    "Image copied"
                }
                .into();
                self.notice_until = Some(ctx.input(|i| i.time) + 2.);
                ctx.request_repaint_after(std::time::Duration::from_secs(2))
            }
            Err(e) => self.message = format!("Clipboard: {e}"),
        }
    }
}
fn pixels(p: &Path) -> Result<ImageData<'static>> {
    let im = decode_file(p)?.into_rgba8();
    Ok(ImageData {
        width: im.width() as _,
        height: im.height() as _,
        bytes: im.into_raw().into(),
    })
}
fn copy_image(p: &Path) -> Result<()> {
    let img = pixels(p)?;
    Clipboard::new()?.set_image(img)?;
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn clipboard_and_order() -> Result<()> {
        let mut s = State::default();
        let img = ImageData {
            width: 2,
            height: 1,
            bytes: vec![0, 20, 30, 255, 255, 5, 0, 85].into(),
        };
        let p = s.import_pixels(img.clone())?;
        assert_eq!(pixels(&p)?.bytes, img.bytes);
        let q = p.with_file_name("Clipboard 010.png");
        std::fs::write(&q, [1, 2])?;
        s.files = vec![q.clone(), p.clone()];
        s.reorder(Some(q.clone()));
        assert_eq!(s.index, 1);
        s.sort = Sort::Size;
        s.reorder(Some(q.clone()));
        assert_eq!(s.index, 0);
        s.descending = true;
        s.reorder(Some(q));
        assert_eq!(s.index, 1);
        let current = s.current();
        s.sort = Sort::Modified;
        s.reorder(current.clone());
        assert_eq!(s.current(), current);
        assert!(s.files[0].metadata()?.modified()? >= s.files[1].metadata()?.modified()?);
        Ok(())
    }
}
