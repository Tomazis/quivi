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
            "Rename...",
            "Delete image",
            "Delete archive",
            "Move...",
            "Move archive...",
            "Move archive to last folder",
            "Move to last folder",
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
            "New folder",
            "Select all",
            "Open selected directory",
            "Open canvas",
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
            "Reverse spread",
            "Transparency grid",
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
            "Canvas toolbar",
            "Minimap",
            "Metadata",
            "Combine & split",
        ],
    ),
    ("Reading", &["Single page", "Webtoon", "Manga", "Comics"]),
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
            "Performance",
        ],
    ),
    (
        "Help",
        &[
            "Keyboard & mouse",
            "Check for updates",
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
        if cmd == "Open canvas" {
            self.open_list_canvas();
            ctx.request_repaint();
            return;
        }
        if let Some(list) = self.workspace.browser.as_mut() {
            if matches!(
                cmd,
                "Open selected directory"
                    | "Open parent"
                    | "Open next sibling"
                    | "Open previous sibling"
                    | "Open folder..."
                    | "New folder"
            ) || (list.list_focus
                && matches!(
                    cmd,
                    "Refresh"
                        | "Delete"
                        | "Rename..."
                        | "Select all"
                        | "Move..."
                        | "Move to last folder"
                        | "Copy file path"
                        | "Copy image"
                ))
            {
                list.command(cmd, ctx);
                ctx.request_repaint();
                return;
            }
        }
        let current = self.current().filter(|_| !self.waiting);
        match cmd {
            "Open files..." => {
                if let Some(paths) = FileDialog::new().pick_files() {
                    self.workspace.browser = None;
                    self.open(paths)
                }
            }
            "Open folder..." => {
                if let Some(path) = FileDialog::new().pick_folder() {
                    self.browse_to(path)
                }
            }
            "Open selected directory" => {
                if let Some(dir) = self.selected_dir.clone() {
                    self.browse_to(dir)
                }
            }
            "Open parent" => self.browse_parent(),
            "Open next sibling" => self.browse_sibling(1),
            "Open previous sibling" => self.browse_sibling(-1),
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
            "New folder" if self.folder.is_some() && self.archive.is_none() => {
                self.manager.error.clear();
                self.manager.folder_name = Some(String::new())
            }
            "Select all" => {
                self.finish_batches();
                self.manager.selection.paths = if self.board && !self.list_focus {
                    self.files.iter().cloned().collect()
                } else {
                    self.dirs.iter().chain(&self.files).cloned().collect()
                };
                self.manager.selection.active = true;
                self.manager.selection.anchor = if self.board && !self.list_focus {
                    self.files.first().cloned()
                } else {
                    self.dirs.first().or(self.files.first()).cloned()
                };
            }
            "Delete" => self.request_removal(self.selected_paths()),
            "Delete image" => self.request_removal(current.into_iter().collect()),
            "Delete archive" => self.request_removal(self.archive.clone().into_iter().collect()),
            "Move archive..." | "Move archive to last folder" => self.request_move(
                self.archive.clone().into_iter().collect(),
                cmd.ends_with("last folder"),
            ),
            "Move..." | "Move to last folder" if self.archive.is_none() => {
                self.request_move(self.selected_paths(), cmd == "Move to last folder")
            }
            "Set as wallpaper..." => {
                if let Some(path) = current {
                    self.wallpaper = Some(wallpaper::Wallpaper::new(path))
                }
            }
            "Refresh" => {
                if let Some(archive) = self.archive.clone() {
                    let page = self
                        .current()
                        .map(|path| self.persisted_path(&path))
                        .unwrap_or(archive);
                    self.open(vec![page]);
                } else {
                    self.rescan();
                }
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
                if let Some(list) = self.workspace.browser.as_mut() {
                    list.opts.hidden = self.opts.hidden;
                    list.rescan();
                }
                self.rescan()
            }
            "Metadata" => self.info = !self.info,
            "Combine & split" => self.join = !self.join,
            "Minimap" => self.opts.minimap = !self.opts.minimap,
            "Canvas toolbar" => self.opts.toolbar = !self.opts.toolbar,
            "Performance" => self.performance.open = !self.performance.open,
            "Transparency grid" => self.opts.checkerboard = !self.opts.checkerboard,
            "Reverse spread" => {
                if self.board {
                    self.toggle_view()
                }
                self.opts.webtoon = false;
                self.opts.half_width = false;
                self.opts.spread = true;
                self.opts.rtl = !self.opts.rtl;
                self.reset()
            }
            "Single page" | "Webtoon" | "Manga" | "Comics" => {
                if self.board {
                    self.toggle_view()
                }
                self.waiting = false;
                self.opts.webtoon = cmd == "Webtoon";
                self.opts.spread = matches!(cmd, "Manga" | "Comics");
                self.opts.rtl = cmd == "Manga";
                self.opts.half_width = false;
                self.rotation = 0;
                self.fit = if self.opts.spread { 0 } else { self.opts.fit };
                self.reset()
            }
            "Rename..." => self.begin_rename(),
            "Context menu" => {
                self.reading.context = current.map(|path| {
                    (
                        ctx.pointer_hover_pos()
                            .unwrap_or(ctx.screen_rect().center()),
                        path,
                    )
                })
            }
            label if crate::reading::PAN.contains(&label) => self.move_page(label),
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
            label if options::FIT.contains(&label) => {
                if self.board {
                    self.toggle_view()
                }
                if cmd != "Fit width" {
                    self.opts.half_width = false;
                }
                self.opts.webtoon = false;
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
                self.opts.webtoon = false;
                self.opts.half_width = !self.opts.half_width;
                self.opts.spread = false;
                self.fit = self.opts.initial_fit();
                self.reset()
            }
            "Show spread" => {
                if self.board {
                    self.toggle_view()
                }
                self.opts.webtoon = false;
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
            "Add image to layout" if self.manager.selection.paths.len() > 1 => {
                let paths: Vec<_> = self
                    .files
                    .iter()
                    .filter(|path| self.manager.selection.paths.contains(*path))
                    .cloned()
                    .collect();
                for path in paths {
                    self.add(path);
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
                if let Some(path) = self.location().cloned().or(current) {
                    if !self.opts.favorites.contains(&path) {
                        self.opts.favorites.push(path)
                    }
                }
            }
            "Remove from favorites" => {
                let location = self.location().cloned();
                self.opts.favorites.retain(|path| {
                    Some(path) != location.as_ref() && Some(path) != current.as_ref()
                })
            }
            "Add placeholder" => {
                if let Some(path) = current.map(|path| self.persisted_path(&path)) {
                    if self.opts.single {
                        self.opts.marks.clear()
                    }
                    self.opts.marks.retain(|old| old.parent() != path.parent());
                    self.opts.marks.push(path)
                }
            }
            "Remove placeholder" => {
                if let Some(path) = current.map(|path| self.persisted_path(&path)) {
                    self.opts.marks.retain(|old| old.parent() != path.parent())
                }
            }
            "Open last placeholder" => {
                if let Some(path) = self.opts.marks.last().cloned() {
                    self.open(vec![path])
                }
            }
            "Check for updates" => self.updates.check(ctx, true),
            "About..." => self.about = true,
            "Keyboard & mouse" => self.guide = true,
            "Help (online)..." => ctx.open_url(OpenUrl::new_tab(
                "https://github.com/Tomazis/quivi/blob/master/RUST.md",
            )),
            "Feedback / Support (online)..." => ctx.open_url(OpenUrl::new_tab(
                "https://github.com/Tomazis/quivi/blob/master/RUST.md#feedback",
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
                                "Transparency grid" => self.opts.checkerboard,
                                "Performance" => self.performance.open,
                                "Reverse spread" => self.opts.spread && self.opts.rtl,
                                "Webtoon" => self.opts.webtoon,
                                "Manga" => self.opts.spread && self.opts.rtl,
                                "Comics" => self.opts.spread && !self.opts.rtl,
                                "Single page" => !self.opts.spread && !self.opts.webtoon,
                                "Fit half of wide pages" => self.opts.half_width,
                                "Canvas" => self.board,
                                "Canvas toolbar" => self.opts.toolbar,
                                "Minimap" => self.opts.minimap,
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
                            let list = self.workspace.browser.as_deref().unwrap_or(self);
                            let selection = if list.list_focus { list } else { &*self };
                            let enabled = match label {
                                "Play / pause" => self.player.available(),
                                "Open selected directory" => list.selected_dir.is_some(),
                                "Open canvas" => {
                                    list.location().is_some() && !list.folder_load.scanning()
                                }
                                "Delete" => {
                                    selection.archive.is_none() && selection.has_selection()
                                }
                                "Rename..." => selection.rename_target().is_some(),
                                "Delete image" => {
                                    self.archive.is_none()
                                        && !self.waiting
                                        && !self.files.is_empty()
                                }
                                "Delete archive" | "Move archive..." => self.archive.is_some(),
                                "New folder" => list.folder.is_some() && list.archive.is_none(),
                                "Move to last folder" => {
                                    self.archive.is_none()
                                        && self.has_selection()
                                        && self
                                            .opts
                                            .move_to
                                            .as_ref()
                                            .is_some_and(|path| path.is_dir())
                                }
                                "Move archive to last folder" => {
                                    self.archive.is_some()
                                        && self
                                            .opts
                                            .move_to
                                            .as_ref()
                                            .is_some_and(|path| path.is_dir())
                                }
                                "Move..." => {
                                    selection.archive.is_none() && selection.has_selection()
                                }
                                "Set as wallpaper..."
                                | "Copy image"
                                | "Copy file path"
                                | "Find similar"
                                | "Find duplicates"
                                | "Add placeholder"
                                | "Split image..."
                                | "Add image to layout" => !self.waiting && !self.files.is_empty(),
                                _ => true,
                            };
                            let caption = if label == "Canvas toolbar" {
                                self.tr("Quick toolbar")
                            } else if label == "Options..." && self.opts.language == 0 {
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
                                let heading =
                                    self.tr(if marks { "Placeholders" } else { "Favorites" });
                                let mut entries = |ui: &mut Ui| {
                                    ScrollArea::vertical().id_salt(marks).max_height(190.).show(
                                        ui,
                                        |ui| {
                                            for (idx, path) in list.iter().enumerate() {
                                                ui.horizontal(|ui| {
                                                    if ui
                                                        .small_button("×")
                                                        .on_hover_text(local("Remove saved entry"))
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
                                };
                                if self.opts.separate {
                                    ui.menu_button(heading, entries);
                                } else {
                                    ui.strong(heading);
                                    entries(ui);
                                }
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
            if path.exists()
                || path
                    .parent()
                    .is_some_and(|parent| parent.is_file() && archives::supported_archive(parent))
            {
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
        Window::new(local("About Quivi"))
            .open(&mut self.about)
            .collapsible(false)
            .show(ctx, |ui| {
                ui.heading("Quivi · Rust");
                ui.label(format!("Version {} · Windows", env!("CARGO_PKG_VERSION")));
                ui.label("Based on Quivi by Conrado Porto Lopes Gouvêa and Quivi-64.");
                ui.hyperlink_to(
                    "Source and license",
                    "https://github.com/Tomazis/quivi/tree/master",
                );
            });
        Window::new(local("Keyboard & mouse")).open(&mut self.guide).show(ctx,|ui|{
ui.label(local("Double-click a folder to enter it. Click the up arrow to go up."));
ui.label(local("Scroll to zoom. Drag to pan. Ctrl-drag an image or drag its file name to transfer it."));
ui.label(local("Double-click a canvas image to open it. Click × to return."));
ui.label(local("Use View for thumbnails, hidden files, animation and two-page spreads."));
ui.label(local("Combine & split accepts images from Files and Canvas."));
ui.separator();
ScrollArea::vertical().max_height(300.).show(ui,|ui|{for(shortcut,command)in &self.opts.keys{ui.label(format!("{shortcut}    {}",local(command)));}});
});
    }
}
