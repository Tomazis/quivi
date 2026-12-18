use super::*;
use std::os::windows::fs::MetadataExt;
pub fn visible(p: &Path, hidden: bool) -> bool {
    hidden
        || (!name(p).starts_with('.') && p.metadata().is_ok_and(|m| m.file_attributes() & 2 == 0))
}
fn children(dir: &Path, hidden: bool) -> Vec<PathBuf> {
    let mut list = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .map(|e| e.path())
        .filter(|p| visible(p, hidden))
        .collect::<Vec<_>>();
    list.sort_by(|a, b| natord::compare_ignore_case(&name(a), &name(b)));
    list
}
impl State {
    pub fn load_dirs(&mut self) {
        self.dirs = self
            .folder
            .as_deref()
            .map(|dir| children(dir, self.opts.hidden))
            .unwrap_or_default();
        self.selected_dir = self.selected_dir.take().filter(|p| self.dirs.contains(p));
    }
    pub fn parent(&mut self) {
        if let Some(old) = self.folder.clone() {
            if let Some(dir) = old.parent() {
                self.open(vec![dir.to_owned()]);
                self.selected_dir = Some(old);
            }
        }
    }
    pub fn sibling(&mut self, delta: isize) {
        let Some(dir) = &self.folder else { return };
        let Some(parent) = dir.parent() else { return };
        let dirs = children(parent, self.opts.hidden);
        if let Some(index) = dirs.iter().position(|p| p == dir) {
            let next = (index as isize + delta).rem_euclid(dirs.len() as isize);
            self.open(vec![dirs[next as usize].clone()])
        }
    }
    pub fn sidebar(&mut self, ui: &mut Ui, cache: &mut Cache) {
        ui.add_space(5.);
        if panel_title(
            ui,
            &format!("{}  ·  {}", self.tr("File list"), self.files.len()),
        ) {
            self.hide_files = true
        }
        ui.separator();
        let mut open = None;
        ui.horizontal(|ui| {
            if ui
                .add_enabled(
                    self.folder.as_ref().and_then(|d| d.parent()).is_some(),
                    Button::new(".."),
                )
                .on_hover_text(self.tr("Open parent"))
                .clicked()
            {
                self.parent()
            }
            if ui.button(self.tr("Browse...")).clicked() {
                open = FileDialog::new().pick_folder()
            }
        });
        if let Some(dir) = &self.folder {
            ui.add(Label::new(dir.display().to_string()).truncate())
                .on_hover_text(dir.display().to_string());
        }
        if !self.dirs.is_empty() {
            ScrollArea::vertical()
                .id_salt("directories")
                .max_height((ui.available_height() * 0.32).max(64.))
                .show_rows(ui, 23., self.dirs.len(), |ui, range| {
                    for i in range {
                        let p = &self.dirs[i];
                        let r = ui
                            .add_sized(
                                [ui.available_width(), 23.],
                                Button::new(format!("📁  {}", name(p)))
                                    .selected(self.selected_dir.as_ref() == Some(p))
                                    .truncate(),
                            )
                            .on_hover_text(p.display().to_string());
                        if r.clicked() {
                            self.selected_dir = Some(p.clone())
                        }
                        if r.double_clicked() {
                            open = Some(p.clone())
                        }
                    }
                });
            ui.separator();
        }
        if let Some(p) = open {
            self.open(vec![p]);
            ui.ctx().request_repaint();
            return;
        }
        if self.files.is_empty() {
            ui.label(if self.folder.is_some() {
                "No images in this folder."
            } else {
                "Open a folder to browse its images."
            });
            return;
        }
        self.sort_controls(ui);
        ui.style_mut().wrap_mode = Some(TextWrapMode::Truncate);
        let row = if self.opts.thumbnails { 68. } else { 28. };
        let stride = row + ui.spacing().item_spacing.y;
        let mut area = ScrollArea::vertical()
            .id_salt("files-scroll")
            .auto_shrink([false, false]);
        if std::mem::take(&mut self.reveal) {
            area = area.vertical_scroll_offset(
                ((self.index as f32 + 0.5) * stride - ui.available_height() / 2.).max(0.),
            )
        }
        area.show_rows(ui, row, self.files.len(), |ui, range| {
            for i in range {
                let p = &self.files[i];
                let (rect, r) = ui
                    .allocate_exact_size(vec2(ui.available_width(), row), Sense::click_and_drag());
                if !self.waiting && self.index == i {
                    ui.painter()
                        .rect_filled(rect, 3., ui.visuals().selection.bg_fill);
                } else if r.hovered() {
                    ui.painter()
                        .rect_filled(rect, 3., ui.visuals().widgets.hovered.bg_fill);
                }
                let mut x = rect.left() + 6.;
                if self.opts.thumbnails {
                    if let Some(Ok((tex, size))) = cache.get(p, true) {
                        let dst = Rect::from_center_size(
                            pos2(x + 30., rect.center().y),
                            size * (60. / size.max_elem()),
                        );
                        ui.painter().image(
                            tex.id(),
                            dst,
                            Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                            Color32::WHITE,
                        );
                    }
                    x += 66.;
                }
                let mut text = rect;
                text.min.x = x;
                ui.painter()
                    .with_clip_rect(text.intersect(ui.clip_rect()))
                    .text(
                        text.left_center(),
                        Align2::LEFT_CENTER,
                        name(p),
                        FontId::proportional(13.),
                        ui.visuals().text_color(),
                    );
                self.sources
                    .push((rect.intersect(ui.clip_rect()), i, DragSource::FileList));
                let r = r.on_hover_text(p.display().to_string());
                if r.clicked() {
                    self.selected_dir = None;
                    self.select(i);
                    self.reveal = false;
                    ui.ctx().request_repaint()
                }
                if r.double_clicked() && self.board {
                    self.toggle_view()
                }
            }
        });
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn folders_and_hidden() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path();
        for d in ["one", "two"] {
            std::fs::create_dir(root.join(d))?
        }
        std::fs::write(root.join(".hidden.jpg"), [])?;
        let mut s = State::default();
        s.open(vec![root.to_owned()]);
        assert_eq!(s.dirs.len(), 2);
        assert!(s.files.is_empty());
        s.open(vec![root.join("one")]);
        s.sibling(1);
        assert_eq!(s.folder, Some(root.join("two")));
        s.parent();
        assert_eq!(s.folder.as_deref(), Some(root));
        s.opts.hidden = true;
        s.rescan();
        assert_eq!(s.files.len(), 1);
        Ok(())
    }
}
