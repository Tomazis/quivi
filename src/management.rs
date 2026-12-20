use super::*;
use std::collections::BTreeSet;

#[derive(serde::Serialize, serde::Deserialize, Clone, Default)]
pub struct Selection {
    pub paths: BTreeSet<PathBuf>,
    pub anchor: Option<PathBuf>,
    pub active: bool,
}
impl Selection {
    pub fn click(
        &mut self,
        path: &Path,
        dirs: &[PathBuf],
        files: &[PathBuf],
        modifiers: Modifiers,
    ) {
        let control = modifiers.command || modifiers.ctrl;
        if !control {
            self.paths.clear();
        }
        self.active = true;
        if modifiers.shift {
            let entries = dirs.iter().chain(files);
            let start = entries
                .clone()
                .position(|item| Some(item) == self.anchor.as_ref())
                .unwrap_or(0);
            let end = entries
                .clone()
                .position(|item| item == path)
                .unwrap_or(start);
            self.paths.extend(
                entries
                    .skip(start.min(end))
                    .take(start.abs_diff(end) + 1)
                    .cloned(),
            );
        } else {
            if !self.paths.insert(path.to_owned()) && control {
                self.paths.remove(path);
            }
            self.anchor = Some(path.to_owned());
        }
    }
}
#[derive(Default)]
pub struct Manager {
    pub selection: Selection,
    pub folder_name: Option<String>,
    rename: Option<(PathBuf, String, bool)>,
    pub deletion: Vec<PathBuf>,
    pub moving: Vec<PathBuf>,
    pub destination: Option<PathBuf>,
    pub error: String,
}
impl Manager {
    pub fn modal(&self) -> bool {
        self.rename.is_some()
            || self.folder_name.is_some()
            || !self.deletion.is_empty()
            || self.destination.is_some()
    }
}
fn create_folder(parent: &Path, value: &str) -> Result<PathBuf> {
    let value = value.trim();
    if value.is_empty()
        || value.ends_with('.')
        || value.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|'])
    {
        return Err("Enter a valid folder name.".into());
    }
    let folder = parent.join(value);
    std::fs::create_dir(&folder)?;
    Ok(folder)
}
fn validate_move(paths: &[PathBuf], destination: &Path) -> Result<()> {
    if !destination.is_dir() {
        return Err("Destination folder is no longer available.".into());
    }
    let directory = destination.canonicalize()?;
    let mut names = BTreeSet::new();
    for source in paths {
        let filename = source.file_name().ok_or("Missing file name")?;
        if !names.insert(filename.to_string_lossy().to_lowercase())
            || destination.join(filename).try_exists()?
        {
            return Err(format!("Already exists: {}", filename.to_string_lossy()).into());
        }
        let resolved = source.canonicalize()?;
        if directory.starts_with(&resolved) {
            return Err("Cannot move a folder into itself.".into());
        }
    }
    Ok(())
}
fn recycle(paths: &[PathBuf]) -> Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows::{core::PCWSTR, Win32::UI::Shell::*};
    let mut names = Vec::new();
    for path in paths {
        if !path.is_absolute() || path.parent().is_none() || !path.exists() {
            return Err(format!("Cannot delete {}", path.display()).into());
        }
        names.extend(path.as_os_str().encode_wide());
        names.push(0);
    }
    names.push(0);
    let mut operation = SHFILEOPSTRUCTW {
        wFunc: FO_DELETE,
        pFrom: PCWSTR(names.as_ptr()),
        fFlags: FOF_ALLOWUNDO.0 as _,
        ..Default::default()
    };
    if unsafe { SHFileOperationW(&mut operation) } != 0 || operation.fAnyOperationsAborted.as_bool()
    {
        return Err("Deletion cancelled or incomplete.".into());
    }
    Ok(())
}
impl State {
    pub fn clear_selection(&mut self) {
        self.manager.selection = Selection::default();
        self.selected_dir = None;
    }
    pub fn has_selection(&self) -> bool {
        if self.manager.selection.active {
            !self.manager.selection.paths.is_empty()
        } else {
            !self.waiting && !self.files.is_empty()
        }
    }
    pub fn selected_paths(&self) -> Vec<PathBuf> {
        if self.manager.selection.active {
            self.manager.selection.paths.iter().cloned().collect()
        } else if self.waiting {
            vec![]
        } else {
            self.current().into_iter().collect()
        }
    }
    pub fn request_removal(&mut self, targets: Vec<PathBuf>) {
        if targets.iter().any(|path| {
            self.archive.is_some()
                && self
                    .folder
                    .as_ref()
                    .is_some_and(|dir| path.starts_with(dir))
        }) {
            self.message =
                "Archive pages are read-only. Use Delete archive to remove the entire archive."
                    .into();
            return;
        }
        self.manager.error.clear();
        self.manager.deletion = targets;
    }
    pub fn request_move(&mut self, paths: Vec<PathBuf>, saved: bool) {
        if paths.is_empty() {
            return;
        }
        let destination = if saved {
            self.opts.move_to.clone()
        } else {
            FileDialog::new().pick_folder()
        };
        if let Some(dir) = destination {
            if let Err(error) = validate_move(&paths, &dir) {
                self.message = error.to_string();
                return;
            }
            self.manager.moving = paths;
            self.manager.destination = Some(dir);
            self.manager.error.clear();
        }
    }
    pub fn location(&self) -> Option<&PathBuf> {
        self.archive.as_ref().or(self.folder.as_ref())
    }
    pub fn persisted_path(&self, path: &Path) -> PathBuf {
        if let (Some(archive), Some(folder)) = (&self.archive, &self.folder) {
            if let Ok(page) = path.strip_prefix(folder) {
                return archive.join(page);
            }
        }
        path.to_owned()
    }
    fn finish_changes(&mut self) {
        self.clear_selection();
        if let Some(archive) = &self.archive {
            if !archive.exists() {
                self.parent();
                return;
            }
        }
        self.rescan();
    }
    pub fn rename_target(&self) -> Option<PathBuf> {
        if self.archive.is_some() || self.waiting {
            return None;
        }
        if self.manager.selection.active && self.manager.selection.paths.len() != 1 {
            return None;
        }
        self.current().filter(|path| {
            !self.manager.selection.active || self.manager.selection.paths.contains(path)
        })
    }
    pub fn begin_rename(&mut self) {
        if let Some(path) = self.rename_target() {
            let stem = path
                .file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            self.manager.error.clear();
            self.manager.rename = Some((path, stem, true));
        }
    }
    fn rename_image(&mut self, source: &Path, stem: &str) -> Result<()> {
        let stem = stem.trim();
        if stem.is_empty()
            || stem.ends_with('.')
            || stem.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|'])
            || stem.chars().any(char::is_control)
        {
            return Err(local("Invalid filename").into());
        }
        let mut filename = std::ffi::OsString::from(stem);
        filename.push(".");
        filename.push(source.extension().ok_or("Missing extension")?);
        let target = source.with_file_name(filename);
        if source.as_os_str() == target.as_os_str() {
            return Ok(());
        }
        if self.current().as_deref() != Some(source) || self.archive.is_some() || !source.is_file()
        {
            return Err("Image no longer selected".into());
        }
        native_drag::move_file(source, &target)?;
        self.editor.relocate(source, &target);
        for path in self
            .opts
            .marks
            .iter_mut()
            .chain(&mut self.opts.favorites)
            .chain(&mut self.folder_load.extras)
        {
            if path == source {
                *path = target.clone()
            }
        }
        self.clear_selection();
        self.files[self.index] = target.clone();
        self.loaded = None;
        self.file_size = None;
        self.player = Default::default();
        if self.folder.is_some() {
            self.restart_scan(true)
        } else {
            self.reorder(Some(target))
        }
        Ok(())
    }
    pub fn manage(&mut self, ctx: &Context) {
        if let Some((source, mut stem, focus)) = self.manager.rename.take() {
            let mut accept = false;
            let mut cancel = false;
            let response = Modal::new(Id::new("rename-image")).show(ctx, |ui| {
                ui.heading(local("Rename image"));
                ui.horizontal(|ui| {
                    let mut editor = TextEdit::singleline(&mut stem).show(ui);
                    if focus {
                        editor.response.request_focus();
                        editor
                            .state
                            .cursor
                            .set_char_range(Some(text::CCursorRange::two(
                                text::CCursor::new(0),
                                text::CCursor::new(stem.chars().count()),
                            )));
                        editor.state.store(ui.ctx(), editor.response.id);
                    }
                    ui.label(format!(
                        ".{}",
                        source.extension().unwrap_or_default().to_string_lossy()
                    ));
                });
                if !self.manager.error.is_empty() {
                    ui.colored_label(Color32::LIGHT_RED, &self.manager.error);
                }
                ui.horizontal(|ui| {
                    accept = ui.button(local("Rename")).clicked()
                        || ui.input(|input| input.key_pressed(Key::Enter));
                    cancel = ui.button(local("Cancel")).clicked();
                });
            });
            if cancel || response.should_close() {
                return;
            }
            if accept {
                match self.rename_image(&source, &stem) {
                    Ok(()) => return,
                    Err(error) => self.manager.error = error.to_string(),
                }
            }
            self.manager.rename = Some((source, stem, false));
            return;
        }
        let mut accept = false;
        let mut cancel = false;
        if let Some(mut value) = self.manager.folder_name.take() {
            let response = Modal::new(Id::new("new-folder")).show(ctx, |ui| {
                ui.heading(self.tr("New folder"));
                let field = ui.text_edit_singleline(&mut value);
                field.request_focus();
                ui.colored_label(Color32::LIGHT_RED, &self.manager.error);
                ui.horizontal(|ui| {
                    accept = ui.button(self.tr("Create")).clicked()
                        || ui.input(|input| input.key_pressed(Key::Enter));
                    cancel = ui.button(self.tr("Cancel")).clicked();
                });
            });
            if cancel || response.should_close() {
                return;
            }
            if accept {
                if let Some(parent) = self.folder.as_ref().filter(|_| self.archive.is_none()) {
                    match create_folder(parent, &value) {
                        Ok(created) => {
                            if browser::visible(&created, self.opts.hidden) {
                                if self.folder_load.scanning() {
                                    self.folder_load.added_dirs.push(created.clone());
                                }
                                let position = if self.dir_sort != library::Sort::Name {
                                    self.restart_scan(false);
                                    self.dirs.len()
                                } else {
                                    self.dirs.partition_point(|entry| {
                                        let order = natord::compare_ignore_case(
                                            &name(entry),
                                            &name(&created),
                                        );
                                        if self.dir_descending {
                                            order.is_gt()
                                        } else {
                                            order.is_lt()
                                        }
                                    })
                                };
                                self.dirs.insert(position, created.clone());
                            }
                            self.clear_selection();
                            if self.dirs.contains(&created) {
                                self.manager.selection.click(
                                    &created,
                                    &self.dirs,
                                    &self.files,
                                    Modifiers::NONE,
                                );
                                self.selected_dir = Some(created);
                            }
                            return;
                        }
                        Err(error) => self.manager.error = error.to_string(),
                    }
                }
            }
            self.manager.folder_name = Some(value);
            return;
        }
        if !self.manager.modal() {
            return;
        }
        let moving = self.manager.destination.is_some();
        let paths = if moving {
            &self.manager.moving
        } else {
            &self.manager.deletion
        };
        let warning="Folders include all contents. Windows may permanently delete items if the Recycle Bin is unavailable.";
        let response = Modal::new(Id::new("manage-selection")).show(ctx, |ui| {
            ui.set_max_width(520.);
            ui.heading(format!(
                "{} ({})",
                self.tr(if moving { "Move" } else { "Delete" }),
                paths.len()
            ));
            ScrollArea::vertical().max_height(240.).show(ui, |ui| {
                for path in paths {
                    ui.label(path.display().to_string());
                }
            });
            if let Some(dir) = &self.manager.destination {
                ui.strong(dir.display().to_string());
            } else {
                ui.label(self.tr(warning));
            }
            ui.horizontal(|ui| {
                cancel = ui.button(self.tr("Cancel")).clicked();
                accept = ui
                    .button(self.tr(if moving { "Move" } else { "Delete" }))
                    .clicked();
            });
        });
        if accept && !cancel && !response.should_close() {
            let mut failure = None;
            if let Some(dir) = self.manager.destination.take() {
                if let Err(error) = validate_move(&self.manager.moving, &dir) {
                    self.message = error.to_string();
                    self.manager.moving.clear();
                    return;
                }
                for source in std::mem::take(&mut self.manager.moving) {
                    match files::transfer(&source, &dir, true) {
                        Ok(target) => {
                            self.editor.relocate(&source, &target);
                            for entry in self.opts.favorites.iter_mut().chain(&mut self.opts.marks)
                            {
                                if let Ok(relative) = entry.strip_prefix(&source) {
                                    *entry = if relative.as_os_str().is_empty() {
                                        target.clone()
                                    } else {
                                        target.join(relative)
                                    };
                                }
                            }
                            self.opts.move_to = Some(dir.clone());
                        }
                        Err(error) => {
                            failure = Some(error.to_string());
                            break;
                        }
                    }
                }
            } else if let Err(error) = recycle(&self.manager.deletion) {
                failure = Some(error.to_string())
            }
            self.finish_changes();
            if let Some(error) = failure {
                self.message = error
            }
        }
        if cancel || accept || response.should_close() {
            self.manager.destination = None;
            self.manager.moving.clear();
            self.manager.deletion.clear();
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rename_keeps_extension_and_bookmark() -> Result<()> {
        let root = tempfile::tempdir()?;
        let source = root.path().join("page.png");
        let taken = root.path().join("taken.png");
        std::fs::write(&source, [])?;
        std::fs::write(&taken, [42])?;
        let mut state = State::default();
        state.open(vec![source.clone()]);
        state.finish_scan()?;
        state.opts.marks.push(source.clone());
        assert!(state.rename_image(&source, "../bad").is_err());
        assert!(state.rename_image(&source, "taken").is_err());
        assert_eq!(std::fs::read(taken)?, [42]);
        state.rename_image(&source, "Chapter 1")?;
        state.finish_scan()?;
        let target = root.path().join("Chapter 1.png");
        assert_eq!(state.current(), Some(target.clone()));
        assert_eq!(state.opts.marks, vec![target]);
        Ok(())
    }
    #[test]
    fn selection_and_new_folder() -> Result<()> {
        let dir = tempfile::tempdir()?;
        assert!(create_folder(dir.path(), "../escape").is_err());
        let created = create_folder(dir.path(), "New folder")?;
        assert!(created.is_dir());
        let nested = create_folder(&created, "nested")?;
        assert!(validate_move(std::slice::from_ref(&created), &nested).is_err());
        let first = dir.path().join("first.jpg");
        let second = dir.path().join("second.jpg");
        for path in [&first, &second, &created.join("second.jpg")] {
            std::fs::write(path, [])?;
        }
        assert!(validate_move(&[first.clone(), second], &created).is_err());
        assert!(first.is_file());
        let mut state = State::default();
        state.waiting = true;
        state.files.push(first);
        state.command("Delete image", &Context::default());
        assert!(state.manager.deletion.is_empty());
        assert!(create_folder(dir.path(), "New folder").is_err());
        let files = ["one", "two", "three", "four"].map(PathBuf::from);
        let mut selection = Selection::default();
        selection.click(&files[1], &[], &files, Modifiers::NONE);
        selection.click(&files[3], &[], &files, Modifiers::SHIFT);
        assert_eq!(selection.paths.len(), 3);
        selection.click(&files[2], &[], &files, Modifiers::CTRL);
        assert!(!selection.paths.contains(&files[2]));
        selection.click(&files[0], &[], &files, Modifiers::CTRL | Modifiers::SHIFT);
        assert_eq!(selection.paths.len(), 4);
        Ok(())
    }
}
