use super::*;
use std::os::windows::fs::MetadataExt;
pub fn visible(path: &Path, hidden: bool) -> bool {
    hidden
        || (!name(path).starts_with('.')
            && path
                .metadata()
                .is_ok_and(|metadata| metadata.file_attributes() & 2 == 0))
}
impl State {
    fn detached_list(&self) -> Box<State> {
        let mut list = Box::<State>::default();
        list.inherit(self, true);
        list.browsing = true;
        list.board = true;
        list.list_focus = true;
        list.sort = self.sort;
        list.descending = self.descending;
        list.dir_sort = self.dir_sort;
        list.dir_descending = self.dir_descending;
        list
    }
    pub fn browse_to(&mut self, path: PathBuf) {
        if self.browsing {
            self.open(vec![path]);
            self.board = true;
            return;
        }
        self.hide_files = false;
        let mut list = self.detached_list();
        list.browse_to(path);
        self.workspace.browser = Some(list);
    }
    pub fn browse_parent(&mut self) {
        if self.browsing {
            self.parent();
            return;
        }
        if let Some(old) = self.location().cloned() {
            if let Some(parent) = old.parent() {
                self.browse_to(parent.to_owned());
                self.workspace
                    .browser
                    .as_mut()
                    .unwrap()
                    .folder_load
                    .parent_selection = Some(old);
            }
        }
    }
    pub fn browse_sibling(&mut self, delta: isize) {
        if self.browsing {
            self.sibling(delta);
            return;
        }
        if let Some(current) = self.location().cloned() {
            self.hide_files = false;
            let mut list = self.detached_list();
            list.folder = Some(current);
            list.sibling(delta);
            self.workspace.browser = Some(list);
        }
    }
    pub fn browser_modal(&self) -> bool {
        self.workspace.browser.as_ref().is_some_and(|list| {
            list.manager.modal() || list.pending.is_some() || list.loading.is_some()
        })
    }
    pub fn poll_browser(&mut self, ctx: &Context, tabs: &tabs::Tabs) {
        let Some(mut list) = self.workspace.browser.take() else {
            return;
        };
        list.inherit(self, false);
        list.archive_progress(ctx, true);
        if list.loading.is_none() {
            list.poll_scan(ctx);
            list.watch(ctx);
        }
        if list.folder_load.active() {
            ctx.request_repaint_after(std::time::Duration::from_millis(16));
        }
        file_drags(ctx, &mut list, tabs);
        list.sources.clear();
        if let Some(path) = list.new_tab.take() {
            self.new_tab = Some(path);
        }
        if let Some(piece) = list.editor.incoming.take() {
            self.editor.incoming = Some(piece);
        }
        if !list.message.is_empty() {
            self.message = std::mem::take(&mut list.message);
        }
        self.workspace.browser = Some(list);
    }
    pub fn file_panel(&mut self, ui: &mut Ui, cache: &mut Cache) {
        if let Some(mut list) = self.workspace.browser.take() {
            list.sidebar(ui, cache);
            if let Some(paths) = list.workspace.dragging.take() {
                self.workspace.dragging = Some(paths);
            }
            self.hide_files = list.hide_files;
            let open = list.open_grid || list.open_image;
            self.workspace.browser = Some(list);
            if open {
                self.open_list_canvas();
                ui.ctx().request_repaint();
            }
        } else {
            self.sidebar(ui, cache);
            if std::mem::take(&mut self.open_grid) {
                self.open_list_canvas();
                ui.ctx().request_repaint();
            }
        }
    }
    pub fn parent(&mut self) {
        if let Some(old) = self.location().cloned() {
            if let Some(dir) = old.parent() {
                self.open(vec![dir.to_owned()]);
                self.folder_load.parent_selection = Some(old);
            }
        }
    }
    fn select_entry(&mut self, path: PathBuf, modifiers: Modifiers, reveal: bool) {
        self.list_focus = true;
        let mut selection = std::mem::take(&mut self.manager.selection);
        if !selection.active
            && !self.waiting
            && (modifiers.command || modifiers.ctrl || modifiers.shift)
        {
            if let Some(current) = self.current() {
                selection.click(&current, &self.dirs, &self.files, Modifiers::NONE)
            }
        }
        selection.click(&path, &self.dirs, &self.files, modifiers);
        if let Some(index) = self.files.iter().position(|file| file == &path) {
            self.select(index);
            self.reveal = reveal;
        } else {
            self.selected_dir = selection.paths.contains(&path).then_some(path);
        }
        self.manager.selection = selection;
    }
    pub fn extend_selection(&mut self, down: bool, additive: bool) {
        let Some(focus) = self.selected_dir.clone().or_else(|| self.current()) else {
            return;
        };
        let entries = self.dirs.iter().chain(&self.files);
        let Some(index) = entries.clone().position(|path| *path == focus) else {
            return;
        };
        let next = if down {
            index + 1
        } else {
            index.saturating_sub(1)
        };
        if let Some(path) = entries.skip(next).next().cloned() {
            self.select_entry(
                path,
                Modifiers {
                    shift: true,
                    ctrl: additive,
                    ..Default::default()
                },
                true,
            );
        }
    }
    pub fn sidebar(&mut self, ui: &mut Ui, cache: &mut Cache) {
        ui.add_space(5.);
        if panel_title(
            ui,
            &if self.manager.selection.active {
                format!(
                    "{} · {}/{}",
                    self.tr("File list"),
                    self.manager.selection.paths.len(),
                    self.files.len() + self.dirs.len()
                )
            } else {
                format!(
                    "{} · {}",
                    self.tr("File list"),
                    self.files.len() + self.dirs.len()
                )
            },
        ) {
            self.hide_files = true
        }
        ui.separator();
        let mut open = None;
        let mut command = None;
        let mut clicked = None;
        let language = self.opts.language;
        let inside_archive = self.archive.is_some();
        let saved_destination = self.opts.move_to.as_ref().is_some_and(|path| path.is_dir());
        let multiple = self.manager.selection.paths.len() > 1;
        let mut new_tab = None;
        let mut row_menu = |response: &Response, path: &Path| {
            if response.middle_clicked() {
                new_tab = Some(path.to_owned());
            }
            if response.clicked() || response.secondary_clicked() {
                clicked = Some((
                    path.to_owned(),
                    response.secondary_clicked(),
                    response.ctx.input(|input| input.modifiers),
                ))
            }
            response.context_menu(|ui| {
                if ui
                    .button(options::tr(language, "Open in new tab"))
                    .clicked()
                {
                    new_tab = Some(path.to_owned());
                    ui.close_menu();
                }
                let labels: &[&str] = if inside_archive {
                    &[
                        "Select all",
                        "Move archive...",
                        "Move archive to last folder",
                        "Delete archive",
                    ]
                } else {
                    &[
                        "New folder",
                        "Rename...",
                        "Select all",
                        "Move...",
                        "Move to last folder",
                        "Delete",
                    ]
                };
                for &label in labels {
                    if label == "Rename..." && (multiple || path.is_dir()) {
                        continue;
                    }
                    if label.ends_with("last folder") && !saved_destination {
                        continue;
                    }
                    if ui.button(options::tr(language, label)).clicked() {
                        command = Some(label);
                        ui.close_menu()
                    }
                }
            });
        };
        ui.horizontal(|ui| {
            if ui
                .add_enabled(
                    self.folder
                        .as_ref()
                        .and_then(|directory| directory.parent())
                        .is_some(),
                    Button::image(Icon::Parent.image(ui)),
                )
                .on_hover_text(self.tr("Open parent"))
                .clicked()
            {
                self.browse_parent()
            }
            if ui
                .add(Button::image_and_text(
                    Icon::Folder.image(ui),
                    self.tr("Browse..."),
                ))
                .clicked()
            {
                open = FileDialog::new().pick_folder()
            }
            if ui
                .add_enabled(
                    self.folder.is_some() && self.archive.is_none(),
                    Button::new("+"),
                )
                .on_hover_text(self.tr("New folder"))
                .clicked()
            {
                self.command("New folder", ui.ctx())
            }
            if ui
                .add_enabled(
                    self.has_selection() && self.archive.is_none(),
                    Button::new("🗑"),
                )
                .on_hover_text(self.tr("Delete"))
                .clicked()
            {
                self.command("Delete", ui.ctx())
            }
        });
        if let Some(dir) = self.location() {
            ui.add(Label::new(dir.display().to_string()).truncate())
                .on_hover_text(dir.display().to_string());
        }

        if self.location().is_some()
            && ui
                .add_enabled(
                    !self.folder_load.scanning() && self.loading.is_none(),
                    Button::new(local("Open canvas")),
                )
                .clicked()
        {
            self.open_grid = true;
        }
        if !self.dirs.is_empty() {
            self.sort_controls(ui, true);
            ScrollArea::vertical()
                .id_salt("directories")
                .max_height((ui.available_height() * 0.32).max(64.))
                .show_rows(ui, 23., self.dirs.len(), |ui, range| {
                    for index in range {
                        let path = &self.dirs[index];
                        let response = ui
                            .add_sized(
                                [ui.available_width(), 23.],
                                Button::image_and_text(
                                    if path.is_dir() {
                                        Icon::Folder
                                    } else {
                                        Icon::View
                                    }
                                    .image(ui),
                                    name(path),
                                )
                                .sense(Sense::click_and_drag())
                                .selected(
                                    self.manager.selection.paths.contains(path)
                                        || (!self.manager.selection.active
                                            && self.selected_dir.as_ref() == Some(path)),
                                )
                                .truncate(),
                            )
                            .on_hover_text(path.display().to_string());
                        if response.drag_started_by(PointerButton::Primary) {
                            self.workspace.dragging =
                                Some(if self.manager.selection.paths.contains(path) {
                                    self.dirs
                                        .iter()
                                        .filter(|entry| {
                                            self.manager.selection.paths.contains(*entry)
                                        })
                                        .cloned()
                                        .collect()
                                } else {
                                    vec![path.clone()]
                                });
                        }
                        row_menu(&response, path);
                        if response.double_clicked() {
                            open = Some(path.clone())
                        }
                    }
                });
            ui.separator();
        }
        if let Some(path) = open {
            self.browse_to(path);
            ui.ctx().request_repaint();
            return;
        }
        if self.folder.is_some() || !self.files.is_empty() {
            self.sort_controls(ui, false);
        }
        if self.files.is_empty() && self.folder_load.scanning() {
            return;
        }
        if self.files.is_empty() {
            ui.label(if self.folder.is_some() {
                local("No images in this folder.")
            } else {
                local("Open a folder to browse its images.")
            });
        } else {
            ui.style_mut().wrap_mode = Some(TextWrapMode::Truncate);
            let row = if self.opts.thumbnails { 68. } else { 28. };
            let stride = row + ui.spacing().item_spacing.y;
            let mut area = ScrollArea::vertical()
                .id_salt("files-scroll")
                .auto_shrink([false, false]);
            let maximum = (stride * self.files.len() as f32
                - ui.spacing().item_spacing.y
                - ui.available_height())
            .max(0.);
            if std::mem::take(&mut self.reveal) {
                area = area.vertical_scroll_offset(
                    ((self.index as f32 + 0.5) * stride - ui.available_height() / 2.).max(0.),
                )
            } else if self.folder_load.scroll.follow(self.files.len()) {
                area = area.vertical_scroll_offset(maximum);
            }
            let output = area.show_rows(ui, row, self.files.len(), |ui, range| {
                for index in range {
                    let path = &self.files[index];
                    let (rect, response) = ui.allocate_exact_size(
                        vec2(ui.available_width(), row),
                        Sense::click_and_drag(),
                    );
                    if self.manager.selection.paths.contains(path)
                        || (!self.manager.selection.active && !self.waiting && self.index == index)
                    {
                        ui.painter()
                            .rect_filled(rect, 3., ui.visuals().selection.bg_fill);
                    } else if response.hovered() {
                        ui.painter()
                            .rect_filled(rect, 3., ui.visuals().widgets.hovered.bg_fill);
                    }
                    let mut text_left = rect.left() + 6.;
                    if self.opts.thumbnails {
                        if let Some(Ok((tex, size, transparent))) = cache.list_thumbnail(path) {
                            let dst = Rect::from_center_size(
                                pos2(text_left + 30., rect.center().y),
                                size * (60. / size.max_elem()),
                            );
                            if self.opts.checkerboard && transparent {
                                presentation::checker(ui.painter(), dst, 4.);
                            }
                            ui.painter().image(
                                tex.id(),
                                dst,
                                Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                                Color32::WHITE,
                            );
                        }
                        text_left += 66.;
                    }
                    let mut text = rect;
                    text.min.x = text_left;
                    ui.painter()
                        .with_clip_rect(text.intersect(ui.clip_rect()))
                        .text(
                            text.left_center(),
                            Align2::LEFT_CENTER,
                            name(path),
                            FontId::proportional(13.),
                            ui.visuals().text_color(),
                        );
                    self.sources.push((
                        rect.intersect(ui.clip_rect()),
                        index,
                        DragSource::FileList,
                    ));
                    let response = response.on_hover_text(path.display().to_string());
                    row_menu(&response, path);
                    if response.double_clicked() && self.browsing {
                        self.open_image = true;
                    } else if response.double_clicked() && self.board {
                        self.toggle_view()
                    }
                }
            });
            self.folder_load.scroll.observe(
                self.files.len(),
                output.state.offset.y,
                output.content_size.y - output.inner_rect.height(),
            );
        }
        if let Some(path) = new_tab {
            self.new_tab = Some(self.persisted_path(&path));
            ui.ctx().request_repaint();
            return;
        }
        if let Some((path, secondary, mut modifiers)) = clicked {
            if !(secondary && self.manager.selection.paths.contains(&path)) {
                if secondary {
                    modifiers = Modifiers::NONE
                }
                self.select_entry(path, modifiers, false);
            }
            ui.ctx().request_repaint();
        }
        if let Some(label) = command {
            self.list_focus = true;
            self.command(label, ui.ctx())
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn selection_from_active_image() {
        let mut state = State::default();
        state.files = ["Page 1", "Page 2", "Page 3"].map(PathBuf::from).to_vec();
        state.select_entry(state.files[1].clone(), Modifiers::CTRL, false);
        assert_eq!(state.selected_paths(), state.files[..2]);
        state.extend_selection(true, false);
        assert_eq!(state.selected_paths(), state.files[1..]);
        state.extend_selection(false, false);
        assert_eq!(state.selected_paths(), state.files[1..2]);
    }
    #[test]
    fn folders_and_hidden() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path();
        for directory in ["one", "two"] {
            std::fs::create_dir(root.join(directory))?
        }
        std::fs::write(root.join(".hidden.jpg"), [])?;
        let mut state = State::default();
        state.open(vec![root.to_owned()]);
        state.finish_scan()?;
        assert_eq!(state.dirs.len(), 2);
        assert!(state.files.is_empty());
        state.open(vec![root.join("one")]);
        state.finish_scan()?;
        state.sibling(1);
        state.finish_scan()?;
        assert_eq!(state.folder, Some(root.join("two")));
        state.parent();
        state.finish_scan()?;
        assert_eq!(state.folder.as_deref(), Some(root));
        assert_eq!(state.selected_paths(), vec![root.join("two")]);
        state.command("Delete", &Context::default());
        assert_eq!(state.manager.deletion, vec![root.join("two")]);
        state.manager.deletion.clear();
        state.opts.hidden = true;
        state.rescan();
        state.finish_scan()?;
        assert_eq!(state.files.len(), 1);
        Ok(())
    }
}
