use super::*;
use arboard::{Clipboard, ImageData};
#[derive(serde::Serialize, serde::Deserialize, Default, Copy, Clone, PartialEq, Eq, Debug)]
pub enum Sort {
    #[default]
    Name,
    Type,
    Modified,
    Size,
}
pub fn extension(path: &Path) -> String {
    path.extension()
        .unwrap_or_default()
        .to_string_lossy()
        .to_ascii_lowercase()
}
impl Sort {
    fn title(self) -> &'static str {
        match self {
            Self::Name => "Name",
            Self::Type => "Type",
            Self::Modified => "Date modified",
            Self::Size => "File size",
        }
    }
}
impl State {
    pub fn reorder(&mut self, focus: Option<PathBuf>) {
        self.files
            .sort_by(|left, right| natord::compare_ignore_case(&name(left), &name(right)));
        match self.sort {
            Sort::Modified => self.files.sort_by_cached_key(|path| {
                path.metadata()
                    .and_then(|metadata| metadata.modified())
                    .ok()
            }),
            Sort::Size => self
                .files
                .sort_by_cached_key(|path| path.metadata().map(|metadata| metadata.len()).ok()),
            Sort::Type => self.files.sort_by_cached_key(|path| extension(path)),
            Sort::Name => {}
        }
        if self.descending {
            self.files.reverse()
        }
        self.minimap.invalidate();
        self.canvas_cache.ranks = self
            .files
            .iter()
            .cloned()
            .enumerate()
            .map(|(index, path)| (path, index))
            .collect();
        self.status_size = None;
        self.index = focus
            .and_then(|path| self.files.iter().position(|file| *file == path))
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
    pub fn sort_controls(&mut self, ui: &mut Ui, folders: bool) {
        let (mut sort, mut descending) = if folders {
            (self.dir_sort, self.dir_descending)
        } else {
            (self.sort, self.descending)
        };
        let mut refresh = false;
        let old = (sort, descending);
        ui.horizontal(|ui| {
            ComboBox::from_id_salt(("sort", folders))
                .width((ui.available_width() - 78.).clamp(58., 230.))
                .selected_text(local(sort.title()))
                .show_ui(ui, |ui| {
                    for mode in [Sort::Name, Sort::Modified, Sort::Size, Sort::Type] {
                        if ui
                            .selectable_value(&mut sort, mode, local(mode.title()))
                            .changed()
                        {
                            descending = matches!(mode, Sort::Modified | Sort::Size);
                        }
                    }
                });
            let arrow = ui.add_sized([27., 24.], Button::new(""));
            let center = arrow.rect.center();
            let dy = if descending { 3. } else { -3. };
            ui.painter().add(Shape::convex_polygon(
                vec![
                    center + vec2(-5., -dy),
                    center + vec2(5., -dy),
                    center + vec2(0., dy),
                ],
                ui.visuals().text_color(),
                Stroke::NONE,
            ));
            if arrow
                .on_hover_text(if descending {
                    local("Descending · click to reverse")
                } else {
                    local("Ascending · click to reverse")
                })
                .clicked()
            {
                descending = !descending
            }
            refresh = ui
                .add_sized([26., 24.], Button::new("↻"))
                .on_hover_text(format!("{} (F5)", local("Refresh")))
                .clicked();
        });
        if refresh {
            self.command("Refresh", ui.ctx());
        }
        if old != (sort, descending) {
            if folders {
                self.dir_sort = sort;
                self.dir_descending = descending;
            } else {
                self.sort = sort;
                self.descending = descending;
            }
            if self.folder.is_some() {
                self.restart_scan(false)
            } else {
                self.reorder(self.current())
            }
        }
    }
    fn import_pixels(&mut self, img: ImageData<'_>) -> Result<PathBuf> {
        let dir = tempfile::tempdir()?;
        let path = dir
            .path()
            .join(format!("Clipboard {:03}.png", self.clips.len() + 1));
        image::save_buffer(
            &path,
            &img.bytes,
            img.width.try_into()?,
            img.height.try_into()?,
            image::ColorType::Rgba8,
        )?;
        self.clips.push(dir);
        Ok(path)
    }
    fn paste(&mut self) -> Result<()> {
        let mut cb = Clipboard::new()?;
        let mut paths = cb.get().file_list().unwrap_or_default();
        paths.retain(|path| supported(path) && path.is_file());
        if paths.is_empty() {
            let img = cb
                .get_image()
                .map_err(|_| "Copy an image or image files first.")?;
            drop(cb);
            paths.push(self.import_pixels(img)?);
        }
        let focus = paths[0].clone();
        for path in paths {
            if self
                .folder
                .as_deref()
                .is_some_and(|dir| path.parent() != Some(dir))
                && !self.folder_load.extras.contains(&path)
            {
                self.folder_load.extras.push(path.clone());
            }
            if !self.files.contains(&path) {
                self.files.push(path)
            }
        }
        if self.folder.is_some() {
            self.select(
                self.files
                    .iter()
                    .position(|path| path == &focus)
                    .unwrap_or(0),
            );
            self.start_scan(None, false, false);
            return Ok(());
        }
        self.reorder(Some(focus));
        self.search = search::Search::default();
        self.select(self.index);
        Ok(())
    }
    pub fn clipboard_action(&mut self, ctx: &Context, paste: bool) {
        let result = if paste {
            self.paste()
        } else if let Some(path) = self.current() {
            copy_image(&path)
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
                self.notice_until = Some(ctx.input(|input| input.time) + 2.);
                ctx.request_repaint_after(std::time::Duration::from_secs(2))
            }
            Err(error) => self.message = format!("Clipboard: {error}"),
        }
    }
}
fn pixels(path: &Path) -> Result<ImageData<'static>> {
    let im = decode_file(path)?.into_rgba8();
    Ok(ImageData {
        width: im.width() as _,
        height: im.height() as _,
        bytes: im.into_raw().into(),
    })
}
fn copy_image(path: &Path) -> Result<()> {
    let img = pixels(path)?;
    Clipboard::new()?.set_image(img)?;
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn clipboard_and_order() -> Result<()> {
        let mut state = State::default();
        let img = ImageData {
            width: 2,
            height: 1,
            bytes: vec![0, 20, 30, 255, 255, 5, 0, 85].into(),
        };
        let path = state.import_pixels(img.clone())?;
        assert_eq!(pixels(&path)?.bytes, img.bytes);
        let second_path = path.with_file_name("Clipboard 010.png");
        std::fs::write(&second_path, [1, 2])?;
        state.files = vec![second_path.clone(), path.clone()];
        state.reorder(Some(second_path.clone()));
        assert_eq!(state.index, 1);
        state.sort = Sort::Size;
        state.reorder(Some(second_path.clone()));
        assert_eq!(state.index, 0);
        state.descending = true;
        state.reorder(Some(second_path));
        assert_eq!(state.index, 1);
        let current = state.current();
        state.sort = Sort::Modified;
        state.reorder(current.clone());
        assert_eq!(state.current(), current);
        assert!(state.files[0].metadata()?.modified()? >= state.files[1].metadata()?.modified()?);
        Ok(())
    }
}
