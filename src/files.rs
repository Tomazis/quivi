use super::*;
use std::fs;

pub fn transfer(source: &Path, dir: &Path, moving: bool) -> Result<PathBuf> {
    let target = dir.join(source.file_name().ok_or("Missing file name")?);
    if target.try_exists()? {
        return Err("A file with this name already exists. Choose another folder.".into());
    }
    if moving {
        native_drag::move_file(source, &target)?
    } else {
        let mut src = fs::File::open(source)?;
        let mut temp = tempfile::NamedTempFile::new_in(dir)?;
        std::io::copy(&mut src, &mut temp)?;
        temp.persist_noclobber(&target)?;
    }
    Ok(target)
}
impl State {
    pub fn rescan(&mut self) {
        let focus = self.current();
        let old = self.index;
        let mut paths = Vec::new();
        if let Some(dir) = &self.folder {
            match fs::read_dir(dir) {
                Ok(entries) => {
                    paths.extend(entries.flatten().map(|entry| entry.path()).filter(|path| {
                        supported(path)
                            && path.is_file()
                            && browser::visible(path, self.opts.hidden)
                    }))
                }
                Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                    self.message = error.to_string();
                    return;
                }
                _ => {}
            }
        }
        paths.extend(
            self.files
                .iter()
                .filter(|path| {
                    (self.folder.is_none() || path.parent() != self.folder.as_deref())
                        && path.is_file()
                })
                .cloned(),
        );
        let missing = focus.as_ref().is_some_and(|path| !paths.contains(path));
        self.files = paths;
        self.load_dirs();
        self.manager
            .selection
            .paths
            .retain(|path| self.dirs.contains(path) || self.files.contains(path));
        if missing {
            self.clear_selection();
        }
        self.player = Default::default();
        self.refresh_textures = true;
        self.loaded = None;
        self.search = search::Search::default();
        self.reorder(focus);
        if missing {
            self.index = old.min(self.files.len().saturating_sub(1));
            self.reset()
        }
        if self.files.is_empty() {
            self.message = "No images left in this folder.".into()
        } else if self.message == "No images left in this folder." {
            self.message.clear()
        }
    }
    pub fn watch(&mut self, ctx: &Context) {
        if self.files.is_empty() && self.folder.is_none() {
            return;
        }
        let now = ctx.input(|input| input.time);
        if now >= self.check_at {
            self.check_at = now + 0.8;
            if self.archive.as_ref().is_some_and(|path| !path.is_file()) {
                self.parent()
            } else if self.current().map_or(true, |path| !path.is_file()) {
                self.rescan()
            }
        }
        ctx.request_repaint_after(std::time::Duration::from_millis(850));
    }
    pub fn confirm_drop(&mut self, ctx: &Context) {
        let Some((source, dir)) = self.pending.clone() else {
            return;
        };
        let mut choice = None;
        let response = Modal::new(Id::new("folder drop")).show(ctx, |ui| {
            ui.set_max_width(430.);
            ui.heading(local("Copy or move image?"));
            ui.label(source.display().to_string());
            ui.strong(local("Destination"));
            ui.label(dir.display().to_string());
            ui.add_space(8.);
            ui.horizontal(|ui| {
                if ui.button(local("Copy")).clicked() {
                    choice = Some(false)
                }
                if !self
                    .archives
                    .iter()
                    .any(|directory| source.starts_with(directory.path()))
                    && ui.button(local("Move")).clicked()
                {
                    choice = Some(true)
                }
                if ui.button(local("Cancel")).clicked() {
                    self.pending = None
                }
            });
        });
        if response.should_close() {
            self.pending = None
        }
        if let Some(moving) = choice {
            self.pending = None;
            match transfer(&source, &dir, moving) {
                Ok(target) => {
                    if moving {
                        self.editor.relocate(&source, &target);
                        self.rescan()
                    }
                    self.message = format!(
                        "{} {}",
                        if moving { "Moved to" } else { "Copied to" },
                        target.display()
                    );
                    self.notice_until = Some(ctx.input(|input| input.time) + 3.);
                }
                Err(error) => self.message = error.to_string(),
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn moving_and_removing_current_refreshes_directory() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let out = tempfile::tempdir()?;
        let first = dir.path().join("1.png");
        let next = dir.path().join("2.png");
        fs::write(&first, b"one")?;
        let mut state = State::default();
        state.open(vec![first.clone()]);
        fs::write(&next, b"two")?;
        let dest = transfer(&first, out.path(), false)?;
        assert!(first.exists());
        assert_eq!(fs::read(dest)?, b"one");
        assert!(transfer(&first, out.path(), true).is_err());
        assert!(first.exists());
        fs::remove_file(first)?;
        state.rescan();
        assert_eq!(state.current(), Some(next.clone()));
        transfer(&next, out.path(), true)?;
        state.rescan();
        assert!(state.current().is_none());
        fs::write(&next, b"new")?;
        state.rescan();
        assert_eq!(state.current(), Some(next));
        Ok(())
    }
}
