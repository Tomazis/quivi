use super::*;
pub const MENU: &[(&str, &[&str])] = &[
    (
        "File",
        &[
            "Open files...",
            "Set as wallpaper...",
            "Copy image",
            "Paste image",
            "Copy file path",
            "Delete",
            "Move...",
            "",
            "Options...",
            "Quit",
        ],
    ),
    (
        "Folder",
        &[
            "Next image",
            "Previous image",
            "First image",
            "Last image",
            "",
            "Open selected directory",
            "Open parent",
            "Open next sibling",
            "Open previous sibling",
            "Refresh",
            "Open folder...",
        ],
    ),
    (
        "View",
        &[
            "Zoom in",
            "Zoom out",
            "Zoom 100%",
            "Fit width",
            "Fit height",
            "Fit window",
            "Reset zoom and position",
            "Show spread",
            "Fit half of wide pages",
            "Rotate clockwise",
            "Rotate counter clockwise",
            "Play / pause",
            "",
            "Full screen",
            "File list",
            "Thumbnails",
            "Hidden files",
            "Canvas",
            "Metadata",
            "Combine & split",
        ],
    ),
    (
        "Favorites",
        &[
            "Add to favorites",
            "Add placeholder",
            "Remove from favorites",
            "Remove placeholder",
            "Open last placeholder",
        ],
    ),
    (
        "Tools",
        &[
            "Add image to layout",
            "Split image...",
            "Find similar",
            "Find duplicates",
        ],
    ),
    (
        "Help",
        &[
            "Keyboard & mouse",
            "Help (online)...",
            "Feedback / Support (online)...",
            "About...",
        ],
    ),
];
impl State {
    pub fn go(&mut self, step: isize) {
        let file_count = self.files.len();
        if file_count == 0 {
            return;
        }
        let stride = if self.opts.spread && !self.board {
            2
        } else {
            1
        };
        let next = if self.waiting {
            0
        } else if step > 0 {
            if self.index + stride >= file_count {
                0
            } else {
                self.index + stride
            }
        } else if self.index == 0 {
            (file_count - 1) / stride * stride
        } else {
            self.index.saturating_sub(stride)
        };
        self.select(next)
    }
    fn toggle_full(&mut self, ctx: &Context) {
        self.full = !self.full;
        ctx.send_viewport_cmd(ViewportCommand::Fullscreen(self.full))
    }
    pub fn command(&mut self, cmd: &str, ctx: &Context) {
        let current = self.current();
        match cmd {
            "Open files..." => self.open(FileDialog::new().pick_files().unwrap_or_default()),
            "Open folder..." => {
                if let Some(path) = FileDialog::new().pick_folder() {
                    self.open(vec![path])
                }
            }
            "Open selected directory" => {
                if let Some(dir) = self.selected_dir.clone() {
                    self.open(vec![dir])
                }
            }
            "Open parent" => self.parent(),
            "Open next sibling" => self.sibling(1),
            "Open previous sibling" => self.sibling(-1),
            "Next image" => self.go(1),
            "Previous image" => self.go(-1),
            "First image" if !self.files.is_empty() => self.select(0),
            "Last image" if !self.files.is_empty() => self.select(self.files.len() - 1),
            "Options..." => self.settings = true,
            "Quit" => ctx.send_viewport_cmd(ViewportCommand::Close),
            "Copy image" => self.clipboard_action(ctx, false),
            "Paste image" => self.clipboard_action(ctx, true),
            "Copy file path" => {
                if let Some(path) = current {
                    ctx.copy_text(path.display().to_string())
                }
            }
            "Move..." => {
                if let Some(path) = current {
                    if let Some(dir) = FileDialog::new().pick_folder() {
                        self.pending = Some((path, dir))
                    }
                }
            }
            "Delete" | "Set as wallpaper..." => {
                if let Some(path) = current {
                    self.confirm_file = Some((path, cmd == "Delete"))
                }
            }
            "Refresh" => {
                self.rescan();
                self.player = Default::default()
            }
            "Full screen" => self.toggle_full(ctx),
            "Canvas" => {
                self.waiting = false;
                self.toggle_view()
            }
            "File list" => self.hide_files = !self.hide_files,
            "Thumbnails" => {
                self.opts.thumbnails = !self.opts.thumbnails;
                self.hide_files = false;
                self.reveal = true
            }
            "Hidden files" => {
                self.opts.hidden = !self.opts.hidden;
                self.rescan()
            }
            "Metadata" => self.info = !self.info,
            "Combine & split" => self.join = !self.join,
            "Zoom in" | "Zoom out" => {
                let previous_zoom = self.zoom;
                self.zoom = (previous_zoom * if cmd == "Zoom in" { 1.25 } else { 0.8 })
                    .clamp(if self.board { 0.25 } else { 0.03 }, 64.);
                self.pan *= self.zoom / previous_zoom
            }
            "Reset zoom and position" => {
                self.fit = self.opts.initial_fit();
                self.reset()
            }
            "Fit window" | "Fit width" | "Fit height" | "Zoom 100%" => {
                if self.board {
                    self.toggle_view()
                }
                if cmd != "Fit width" {
                    self.opts.half_width = false;
                }
                self.fit = options::FIT
                    .iter()
                    .position(|fit_label| *fit_label == cmd)
                    .unwrap_or(0);
                self.reset()
            }
            "Rotate clockwise" | "Rotate counter clockwise" => {
                if self.board {
                    self.toggle_view()
                }
                self.rotation = (self.rotation + if cmd == "Rotate clockwise" { 1 } else { 3 }) % 4;
                self.reset()
            }
            "Fit half of wide pages" => {
                if self.board {
                    self.toggle_view()
                }
                self.opts.half_width = !self.opts.half_width;
                self.opts.spread = false;
                self.fit = self.opts.initial_fit();
                self.reset()
            }
            "Show spread" => {
                if self.board {
                    self.toggle_view()
                }
                self.opts.spread = !self.opts.spread;
                if self.opts.half_width {
                    self.opts.half_width = false;
                    self.fit = self.opts.initial_fit();
                }
                self.reset()
            }
            "Play / pause" => {
                if self.board {
                    self.toggle_view()
                }
                self.player.paused = !self.player.paused
            }
            "Find similar" | "Find duplicates" => {
                if current.is_some() {
                    self.find(ctx, cmd == "Find similar")
                }
            }
            "Add image to layout" | "Split image..." => {
                if let Some(path) = current {
                    let item_count = self.editor.items.len();
                    self.add(path);
                    if self.editor.items.len() > item_count && cmd == "Split image..." {
                        self.editor.start_cut()
                    }
                }
            }
            "Add to favorites" => {
                if let Some(path) = self.folder.clone().or(current) {
                    if !self.opts.favorites.contains(&path) {
                        self.opts.favorites.push(path)
                    }
                }
            }
            "Remove from favorites" => self.opts.favorites.retain(|path| {
                Some(path) != self.folder.as_ref() && Some(path) != current.as_ref()
            }),
            "Add placeholder" => {
                if let Some(path) = current {
                    if self.opts.single {
                        self.opts.marks.clear()
                    }
                    self.opts.marks.retain(|old| old.parent() != path.parent());
                    self.opts.marks.push(path)
                }
            }
            "Remove placeholder" => {
                if let Some(path) = current {
                    self.opts.marks.retain(|old| old.parent() != path.parent())
                }
            }
            "Open last placeholder" => {
                if let Some(path) = self.opts.marks.last().cloned() {
                    self.open(vec![path])
                }
            }
            "About..." => self.about = true,
            "Keyboard & mouse" => self.guide = true,
            "Help (online)..." => ctx.open_url(OpenUrl::new_tab(
                "https://github.com/Tomazis/quivi/blob/rust-viewer/RUST.md",
            )),
            "Feedback / Support (online)..." => ctx.open_url(OpenUrl::new_tab(
                "https://github.com/Tomazis/quivi/blob/rust-viewer/RUST.md#feedback",
            )),
            _ => {}
        }
        ctx.request_repaint()
    }
    pub fn menu(&mut self, ctx: &Context) {
        let mut action = None;
        let mut open = None;
        let mut forget = None;
        TopBottomPanel::top("tools").show(ctx, |ui| {
            ui.spacing_mut().button_padding = vec2(6., 3.);
            menu::bar(ui, |ui| {
                for &(group, commands) in MENU {
                    ui.menu_button(self.tr(group), |ui| {
                        for &label in commands {
                            if label.is_empty() {
                                ui.separator();
                                continue;
                            }
                            let selected = match label {
                                "Thumbnails" => self.opts.thumbnails,
                                "Hidden files" => self.opts.hidden,
                                "File list" => !self.hide_files,
                                "Full screen" => self.full,
                                "Show spread" => self.opts.spread,
                                "Fit half of wide pages" => self.opts.half_width,
                                "Canvas" => self.board,
                                "Metadata" => self.info,
                                "Combine & split" => self.join,
                                "Play / pause" => self.player.available() && !self.player.paused,
                                _ => false,
                            };
                            let key = self
                                .opts
                                .keys
                                .iter()
                                .filter(|(_, cmd)| *cmd == label)
                                .map(|(key, _)| key.clone())
                                .collect::<Vec<_>>()
                                .join(", ");
                            let enabled = match label {
                                "Play / pause" => self.player.available(),
                                "Open selected directory" => self.selected_dir.is_some(),
                                "Delete"
                                | "Move..."
                                | "Set as wallpaper..."
                                | "Copy image"
                                | "Copy file path"
                                | "Find similar"
                                | "Find duplicates"
                                | "Add placeholder"
                                | "Split image..."
                                | "Add image to layout" => !self.files.is_empty(),
                                _ => true,
                            };
                            let caption = if label == "Options..." && self.opts.language == 0 {
                                "Settings…".into()
                            } else {
                                self.tr(label)
                            };
                            let button = match label {
                                "Add to favorites" => {
                                    Button::image_and_text(Icon::AddFavorite.image(ui), caption)
                                }
                                "Remove from favorites" => {
                                    Button::image_and_text(Icon::RemoveFavorite.image(ui), caption)
                                }
                                "File list" => {
                                    Button::image_and_text(Icon::View.image(ui), caption)
                                }
                                _ => Button::new(caption),
                            };
                            if ui
                                .add_enabled(enabled, button.shortcut_text(key).selected(selected))
                                .clicked()
                            {
                                action = Some(label);
                                ui.close_menu()
                            }
                        }
                        if group == "Favorites" {
                            for (marks, list) in
                                [(false, &self.opts.favorites), (true, &self.opts.marks)]
                            {
                                if list.is_empty() {
                                    continue;
                                }
                                ui.separator();
                                ui.strong(self.tr(if marks {
                                    "Placeholders"
                                } else {
                                    "Favorites"
                                }));
                                ScrollArea::vertical().id_salt(marks).max_height(190.).show(
                                    ui,
                                    |ui| {
                                        for (idx, path) in list.iter().enumerate() {
                                            ui.horizontal(|ui| {
                                                if ui
                                                    .small_button("×")
                                                    .on_hover_text("Remove saved entry")
                                                    .clicked()
                                                {
                                                    forget = Some((marks, idx))
                                                }
                                                if ui
                                                    .button(name(path))
                                                    .on_hover_text(path.display().to_string())
                                                    .clicked()
                                                {
                                                    open = Some(path.clone());
                                                    ui.close_menu()
                                                }
                                            });
                                        }
                                    },
                                );
                            }
                        }
                    });
                }
            });
        });
        if let Some((marks, index)) = forget {
            if marks {
                self.opts.marks.remove(index);
            } else {
                self.opts.favorites.remove(index);
            }
        }
        if let Some(path) = open {
            if path.exists() {
                self.open(vec![path])
            } else {
                self.message = "Saved location no longer exists.".into()
            }
        }
        if let Some(cmd) = action {
            self.command(cmd, ctx)
        }
    }
    pub fn help_windows(&mut self, ctx: &Context) {
        Window::new("About Quivi")
            .open(&mut self.about)
            .collapsible(false)
            .show(ctx, |ui| {
                ui.heading("Quivi · Rust");
                ui.label(format!("Version {} · Windows", env!("CARGO_PKG_VERSION")));
                ui.label("Based on Quivi by Conrado Porto Lopes Gouvêa and Quivi-64.");
                ui.hyperlink_to(
                    "Source and license",
                    "https://github.com/Tomazis/quivi/tree/rust-viewer",
                );
            });
        Window::new("Keyboard & mouse").open(&mut self.guide).show(ctx,|ui|{
ui.label("Double-click a folder to enter it. Click the up arrow to go up.");
ui.label("Scroll to zoom. Drag to pan. Ctrl-drag an image or drag its file name to transfer it.");
ui.label("Double-click a canvas image to open it. Click × to return.");
ui.label("Use View for thumbnails, hidden files, animation and two-page spreads.");
ui.label("Combine & split accepts images from Files and Canvas.");
ui.separator();
ScrollArea::vertical().max_height(300.).show(ui,|ui|{for(shortcut,command)in &self.opts.keys{ui.label(format!("{shortcut}    {command}"));}});
});
        if let Some((path, delete)) = self.confirm_file.clone() {
            let mut accept = false;
            let response = Modal::new(Id::new("confirm-file")).show(ctx, |ui| {
                ui.set_max_width(450.);
                ui.heading(if delete {
                    "Delete this image?"
                } else {
                    "Set this image as your desktop wallpaper?"
                });
                ui.label(path.display().to_string());
                if delete {
                    ui.label(
                        "Windows may permanently delete files on drives without a Recycle Bin.",
                    );
                }
                ui.horizontal(|ui| {
                    if ui.button("Cancel").clicked() {
                        self.confirm_file = None
                    }
                    accept = ui
                        .button(if delete { "Delete" } else { "Set wallpaper" })
                        .clicked();
                });
            });
            if response.should_close() {
                self.confirm_file = None
            }
            if accept {
                self.confirm_file = None;
                match shell_action(&path, delete) {
                    Ok(()) => {
                        if delete {
                            self.rescan()
                        }
                    }
                    Err(error) => self.message = error.to_string(),
                }
            }
        }
    }
}
fn shell_action(path: &Path, delete: bool) -> Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows::{
        core::PCWSTR,
        Win32::UI::{Shell::*, WindowsAndMessaging::*},
    };
    if !path.is_file() {
        return Err("Image no longer exists.".into());
    }
    if delete {
        let wide = path
            .as_os_str()
            .encode_wide()
            .chain([0, 0])
            .collect::<Vec<_>>();
        let mut op = SHFILEOPSTRUCTW {
            wFunc: FO_DELETE,
            pFrom: PCWSTR(wide.as_ptr()),
            fFlags: FOF_ALLOWUNDO.0 as _,
            ..Default::default()
        };
        if unsafe { SHFileOperationW(&mut op) } != 0 {
            return Err("Windows could not delete this image.".into());
        }
    } else {
        let out = preference()
            .ok_or("Missing preferences directory")?
            .with_file_name("wallpaper.bmp");
        std::fs::create_dir_all(out.parent().unwrap())?;
        decode_file(path)?.into_rgb8().save(&out)?;
        let mut wide = out.as_os_str().encode_wide().chain([0]).collect::<Vec<_>>();
        unsafe {
            SystemParametersInfoW(
                SPI_SETDESKWALLPAPER,
                0,
                Some(wide.as_mut_ptr().cast()),
                SPIF_UPDATEINIFILE | SPIF_SENDCHANGE,
            )?
        }
    }
    Ok(())
}
