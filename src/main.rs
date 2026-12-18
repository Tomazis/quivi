#![windows_subsystem = "windows"]
mod images;
mod meta;
use eframe::egui::*;
use images::*;
use rfd::FileDialog;
use std::{
    path::{Path, PathBuf},
    sync::mpsc,
};
fn main() -> eframe::Result {
    eframe::run_native(
        "Quivi",
        eframe::NativeOptions {
            viewport: ViewportBuilder::default().with_inner_size([1250., 820.]),
            ..Default::default()
        },
        Box::new(|cc| {
            let ctx = &cc.egui_ctx;
            ctx.set_visuals(Visuals::dark());
            ctx.style_mut(|s| {
                s.spacing.button_padding = vec2(8., 6.);
                s.spacing.item_spacing = vec2(6., 5.);
                s.visuals.panel_fill = Color32::from_rgb(28, 31, 36);
                s.visuals.widgets.inactive.bg_fill = Color32::from_rgb(44, 49, 56);
                s.visuals.selection.bg_fill = Color32::from_rgb(34, 99, 125)
            });
            let mut app = Viewer {
                cache: Cache::new(ctx.clone()),
                state: State::default(),
            };
            app.state.zoom_click = preference()
                .and_then(|p| std::fs::read_to_string(p).ok())
                .as_deref()
                == Some("zoom");
            app.state.reset();
            app.state
                .open(std::env::args_os().skip(1).map(PathBuf::from).collect());
            Ok(Box::new(app))
        }),
    )
}
struct Viewer {
    cache: Cache,
    state: State,
}
#[derive(Default)]
struct State {
    files: Vec<PathBuf>,
    index: usize,
    board: bool,
    camera: Option<(usize, f32, Vec2)>,
    zoom_click: bool,
    settings: bool,
    reveal: bool,
    zoom: f32,
    pan: Vec2,
    info: bool,
    tab: usize,
    meta: meta::Meta,
    loaded: Option<PathBuf>,
    join: bool,
    list: Vec<PathBuf>,
    horizontal: bool,
    moving: Option<usize>,
    message: String,
    saving: Option<mpsc::Receiver<String>>,
    archives: Vec<tempfile::TempDir>,
    full: bool,
}
fn name(p: &Path) -> String {
    p.file_name().unwrap_or_default().to_string_lossy().into()
}
fn preference() -> Option<PathBuf> {
    Some(
        PathBuf::from(std::env::var_os("APPDATA")?)
            .join("Quivi")
            .join("double-click.txt"),
    )
}
impl State {
    fn toggle_view(&mut self) {
        if self.board {
            self.camera = Some((self.index, self.zoom, self.pan));
            self.board = false;
            self.reset()
        } else {
            self.board = true;
            if let Some((i, z, p)) = self.camera.take() {
                self.zoom = z;
                self.pan = p;
                if self.index != i {
                    self.center_board()
                }
            } else {
                self.reset()
            }
        }
        self.reveal = true
    }
    fn double_click(&mut self, offset: Vec2) {
        if self.zoom_click {
            if self.zoom > 1.001 {
                self.reset()
            } else {
                self.pan = offset - (offset - self.pan) * (2. / self.zoom);
                self.zoom = 2.
            }
        } else {
            self.toggle_view()
        }
    }
    fn sidebar(&mut self, ui: &mut Ui) {
        ui.add_space(6.);
        ui.horizontal(|ui| {
            ui.strong("Files");
            ui.weak(self.files.len().to_string());
        });
        ui.separator();
        if self.files.is_empty() {
            ui.label("Open a folder to browse its images.");
            return;
        }
        ui.style_mut().wrap_mode = Some(TextWrapMode::Truncate);
        let row = 28.;
        let stride = row + ui.spacing().item_spacing.y;
        let mut area = ScrollArea::vertical().auto_shrink([false, false]);
        if std::mem::take(&mut self.reveal) {
            area = area.vertical_scroll_offset(
                ((self.index as f32 + 0.5) * stride - ui.available_height() / 2.).max(0.),
            );
        }
        area.show_rows(ui, row, self.files.len(), |ui, range| {
            for i in range {
                let path = &self.files[i];
                let r = ui
                    .add_sized(
                        [ui.available_width(), row],
                        SelectableLabel::new(i == self.index, name(path)),
                    )
                    .on_hover_text(path.display().to_string());
                if r.clicked() {
                    self.select(i);
                    self.reveal = false
                }
                if r.double_clicked() && self.board {
                    self.toggle_view()
                }
            }
        });
    }

    fn reset(&mut self) {
        self.zoom = 1.;
        self.pan = Vec2::ZERO;
        self.center_board()
    }
    fn center_board(&mut self) {
        let n = self.files.len();
        if self.board && n > 0 {
            let cols = (n as f32).sqrt().ceil() as usize;
            self.pan = vec2(
                (cols as f32 - 1.) * 0.5 - (self.index % cols) as f32,
                (n.div_ceil(cols) as f32 - 1.) * 0.5 - (self.index / cols) as f32,
            ) * 260.
                * self.zoom;
        }
    }
    fn current(&self) -> Option<PathBuf> {
        self.files.get(self.index).cloned()
    }
    fn select(&mut self, i: usize) {
        self.index = i;
        self.reveal = true;
        if self.board {
            self.center_board()
        } else {
            self.reset()
        }
    }
    fn open(&mut self, mut paths: Vec<PathBuf>) {
        if paths.is_empty() {
            return;
        }
        for path in &mut paths {
            if let Ok(abs) = std::path::absolute(&*path) {
                *path = abs
            }
        }
        let mut first = paths[0].clone();
        if matches!(
            first
                .extension()
                .unwrap_or_default()
                .to_string_lossy()
                .to_lowercase()
                .as_str(),
            "zip" | "cbz"
        ) {
            match extract(&first) {
                Ok(dir) => {
                    first = dir.path().to_owned();
                    self.archives.push(dir)
                }
                Err(e) => {
                    self.message = e.to_string();
                    return;
                }
            }
        }
        if paths.len() == 1 {
            let dir = if first.is_dir() {
                first.as_path()
            } else {
                first.parent().unwrap_or(Path::new("."))
            };
            paths = std::fs::read_dir(if dir.as_os_str().is_empty() {
                Path::new(".")
            } else {
                dir
            })
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .collect();

            paths.sort_by(|a, b| natord::compare_ignore_case(&name(a), &name(b)));
        }
        paths.retain(|p| supported(p) && p.is_file());
        if paths.is_empty() {
            self.message = "No supported images found. Open another folder.".into();
            return;
        }
        self.index = paths
            .iter()
            .position(|p| p.file_name() == first.file_name())
            .unwrap_or(0);
        self.camera = None;
        self.reveal = true;
        self.files = paths;
        self.reset();
        self.loaded = None;
        self.message.clear()
    }
    fn add(&mut self, p: PathBuf) {
        if !self.list.contains(&p) {
            self.list.push(p)
        }
        self.join = true
    }
    fn details(&mut self, ui: &mut Ui) {
        let Some(p) = self.current() else { return };
        if Some(&p) != self.loaded.as_ref() {
            self.meta = meta::read(&p);
            self.loaded = Some(p.clone())
        }
        ui.heading("Metadata");
        ui.label(name(&p));
        ui.weak(&self.meta.dimensions);
        ui.horizontal_wrapped(|u| {
            for (i, s) in ["Summary", "Raw data", "Nodes"].iter().enumerate() {
                u.selectable_value(&mut self.tab, i, *s);
            }
        });
        let m = &self.meta;
        if !m.workflow.is_empty() && ui.button("Save workflow…").clicked() {
            if let Some(f) = FileDialog::new().set_file_name("workflow.json").save_file() {
                if let Err(e) = std::fs::write(f, &m.workflow) {
                    self.message = e.to_string()
                }
            }
        }
        ScrollArea::vertical().id_salt("meta").show(ui, |ui| {
            for (title, s) in match self.tab {
                1 => vec![("JSON", &m.raw)],
                2 => vec![("ComfyUI", &m.nodes)],
                _ => vec![
                    ("Positive", &m.pos),
                    ("Negative", &m.neg),
                    ("Generation settings", &m.summary),
                ],
            } {
                if s.is_empty() {
                    continue;
                }
                ui.separator();
                ui.horizontal(|ui| {
                    ui.strong(title);
                    if ui.small_button("Copy").clicked() {
                        ui.ctx().copy_text(s.clone())
                    }
                });
                ui.add(Label::new(s.as_str()).wrap().selectable(true));
            }
        });
    }
    fn montage(&mut self, ui: &mut Ui, cache: &mut Cache) {
        ui.heading(format!("Combine images · {}", self.list.len()));
        ui.horizontal(|u| {
            u.selectable_value(&mut self.horizontal, false, "Vertical");
            u.selectable_value(&mut self.horizontal, true, "Horizontal");
        });
        ui.horizontal(|ui| {
            if ui.button("Add files…").clicked() {
                for f in FileDialog::new()
                    .pick_files()
                    .unwrap_or_default()
                    .into_iter()
                    .filter(|p| supported(p))
                {
                    self.add(f)
                }
            }
            if ui.button("Add all").clicked() {
                for p in self.files.clone() {
                    self.add(p)
                }
            }
            if ui.button("Clear list").clicked() {
                self.list.clear()
            }
        });
        if ui
            .add_enabled(
                self.list.len() > 1 && self.saving.is_none(),
                Button::new("Save as PNG…"),
            )
            .clicked()
        {
            if let Some(mut f) = FileDialog::new()
                .add_filter("PNG", &["png"])
                .set_file_name("joined.png")
                .save_file()
            {
                if f.extension().is_none() {
                    f.set_extension("png");
                }
                let paths = self.list.clone();
                let vertical = !self.horizontal;
                if paths.contains(&f) {
                    self.message = "Choose a new filename to keep the original image.".into();
                    return;
                }
                let (tx, rx) = mpsc::channel();
                self.saving = Some(rx);
                self.message = "Saving PNG…".into();
                let ctx = ui.ctx().clone();
                std::thread::spawn(move || {
                    let _ = tx.send(
                        stitch(&paths, vertical, &f)
                            .map_or_else(|e| e.to_string(), |_| format!("Saved {}", f.display())),
                    );
                    ctx.request_repaint();
                });
            }
        }
        ui.weak("Drag file names to change the order.");
        let mut remove = None;
        let mut target = None;
        ScrollArea::vertical().show(ui, |ui| {
            for (i, p) in self.list.iter().enumerate() {
                ui.horizontal(|u| {
                    if u.small_button("×")
                        .on_hover_text("Remove from list")
                        .clicked()
                    {
                        remove = Some(i)
                    }
                    if let Some(Ok((tex, _))) = cache.get(p, true) {
                        u.add(Image::new(&tex).max_size(vec2(48., 48.)));
                    }
                    let r = u.add_sized(
                        [u.available_width(), 48.],
                        Button::new(format!("{}   {}", i + 1, name(p)))
                            .sense(Sense::drag())
                            .selected(self.moving == Some(i)),
                    );
                    if r.drag_started() {
                        self.moving = Some(i)
                    }
                    if r.contains_pointer() {
                        target = Some(i)
                    }
                });
            }
        });
        if let Some(i) = remove {
            self.list.remove(i);
        }
        if let (Some(a), Some(b)) = (self.moving, target) {
            if a != b && a < self.list.len() && b < self.list.len() {
                let p = self.list.remove(a);
                self.list.insert(b, p);
                self.moving = Some(b)
            }
        }
        if !ui.input(|i| i.pointer.primary_down()) {
            self.moving = None
        }
    }
}

impl eframe::App for Viewer {
    fn update(&mut self, ctx: &Context, frame: &mut eframe::Frame) {
        let s = &mut self.state;
        let cache = &mut self.cache;
        cache.begin();
        if let Some(Ok(msg)) = s.saving.as_ref().map(|r| r.try_recv()) {
            s.message = msg;
            s.saving = None
        }
        s.open(ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .filter_map(|f| f.path.clone())
                .collect()
        }));
        let key = |k| ctx.input(|i| i.key_pressed(k));
        let mut next = key(Key::ArrowRight) || key(Key::Space);
        let mut prev = key(Key::ArrowLeft);
        let mut toggle = key(Key::C);
        let mut fullscreen = key(Key::F11);
        if key(Key::M) {
            s.info = !s.info
        }
        if key(Key::Escape) {
            if s.settings {
                s.settings = false
            } else if !s.board && s.camera.is_some() {
                toggle = true
            } else if s.full {
                fullscreen = true
            } else if s.board {
                toggle = true
            } else {
                s.info = false;
                s.join = false
            }
        }
        TopBottomPanel::top("tools").show(ctx, |ui| {
            ui.add_space(4.);
            ui.horizontal_wrapped(|ui| {
                ui.strong(
                    RichText::new("QUIVI")
                        .color(Color32::from_rgb(99, 212, 230))
                        .size(18.),
                );
                if ui.button("Open files…").clicked()
                    || ctx.input(|i| i.modifiers.ctrl) && key(Key::O)
                {
                    s.open(FileDialog::new().pick_files().unwrap_or_default())
                }
                if ui.button("Open folder…").clicked() {
                    if let Some(p) = FileDialog::new().pick_folder() {
                        s.open(vec![p])
                    }
                }
                ui.separator();
                prev |= ui
                    .button("◀")
                    .on_hover_text("Previous image (Left)")
                    .clicked();
                next |= ui.button("▶").on_hover_text("Next image (Right)").clicked();
                toggle |= ui
                    .selectable_label(s.board, "Canvas")
                    .on_hover_text("Switch between image and canvas (C)")
                    .clicked();
                if ui
                    .button(if s.board { "Reset view" } else { "Fit image" })
                    .on_hover_text("Reset zoom and position (0)")
                    .clicked()
                    || key(Key::Num0)
                {
                    s.reset()
                }
                ui.separator();
                ui.toggle_value(&mut s.info, "Metadata")
                    .on_hover_text("Show image metadata (M)");
                ui.toggle_value(&mut s.join, "Combine");
                if ui
                    .add_enabled(!s.files.is_empty(), Button::new("Add to combine list"))
                    .on_hover_text("Add the selected image to the combine list (A)")
                    .clicked()
                    || key(Key::A)
                {
                    if let Some(p) = s.current() {
                        s.add(p)
                    }
                }
                if let Some(p) = s.current() {
                    let r = ui
                        .add(Button::new("Drag file").sense(Sense::drag()))
                        .on_hover_text("Drag the selected file to another app or folder");
                    if r.drag_started() {
                        if let Err(e) = drag::start_drag(
                            frame,
                            drag::DragItem::Files(vec![p]),
                            drag::Image::Raw(Vec::new()),
                            |_, _| {},
                            Default::default(),
                        ) {
                            s.message = e.to_string()
                        }
                    }
                }
                ui.separator();
                fullscreen |= ui
                    .button(if s.full {
                        "Exit full screen"
                    } else {
                        "Full screen"
                    })
                    .on_hover_text("F11")
                    .clicked();
                ui.toggle_value(&mut s.settings, "Settings");
            });
            ui.add_space(4.);
        });
        if fullscreen {
            s.full = !s.full;
            ctx.send_viewport_cmd(ViewportCommand::Fullscreen(s.full))
        }
        if toggle {
            s.toggle_view()
        }
        let n = s.files.len();
        if n > 0 {
            if next {
                s.select((s.index + 1) % n)
            }
            if prev {
                s.select((s.index + n - 1) % n)
            }
            if key(Key::Home) {
                s.select(0)
            }
            if key(Key::End) {
                s.select(n - 1)
            }
        }
        TopBottomPanel::bottom("status").show(ctx, |ui| {
            ui.horizontal(|ui| {
                if !s.message.is_empty() {
                    if ui
                        .small_button("×")
                        .on_hover_text("Dismiss message")
                        .clicked()
                    {
                        s.message.clear()
                    }
                    ui.label(&s.message);
                } else if let Some(p) = s.current() {
                    ui.strong(format!("{} / {n}", s.index + 1));
                    ui.add(Label::new(name(&p)).truncate())
                        .on_hover_text(p.display().to_string());
                    ui.separator();
                    ui.weak(format!(
                        "{:.0}%    Scroll to zoom    Drag to pan",
                        s.zoom * 100.
                    ));
                }
            });
        });
        if s.settings {
            let previous = s.zoom_click;
            Window::new("Settings")
                .open(&mut s.settings)
                .collapsible(false)
                .resizable(false)
                .show(ctx, |ui| {
                    ui.strong("Double-click an open image to");
                    ui.radio_value(&mut s.zoom_click, false, "Return to canvas");
                    ui.radio_value(&mut s.zoom_click, true, "Toggle between 2× and fit");
                    ui.weak("Use × to return to the canvas at any time.");
                });
            if previous != s.zoom_click {
                let result = preference()
                    .ok_or_else(|| std::io::Error::other("Missing AppData folder"))
                    .and_then(|path| {
                        std::fs::create_dir_all(path.parent().unwrap())?;
                        std::fs::write(path, if s.zoom_click { "zoom" } else { "canvas" })
                    });
                if let Err(e) = result {
                    s.message = format!("Could not save settings. {e}")
                }
            }
        }
        SidePanel::left("files")
            .default_width(216.)
            .width_range(145.0..=410.)
            .show(ctx, |ui| s.sidebar(ui));
        if s.info {
            SidePanel::right("info")
                .default_width(370.)
                .show(ctx, |u| s.details(u));
        }
        if s.join {
            SidePanel::left("montage")
                .default_width(270.)
                .show(ctx, |u| s.montage(u, cache));
        }
        CentralPanel::default()
            .frame(Frame::NONE.fill(Color32::from_rgb(17, 19, 23)))
            .show(ctx, |ui| {
                let view = ui.max_rect();
                let r = ui.allocate_rect(view, Sense::click_and_drag());
                let paint = ui.painter();
                if n == 0 {
                    paint.text(
                        view.center(),
                        Align2::CENTER_CENTER,
                        "Drop images, a folder or a ZIP archive here",
                        FontId::proportional(22.),
                        Color32::LIGHT_GRAY,
                    );
                    return;
                }
                if r.dragged() {
                    s.pan += r.drag_delta()
                }
                if let Some(mouse) = r.hover_pos() {
                    let old = s.zoom;
                    s.zoom = (old * (ui.input(|i| i.smooth_scroll_delta.y) * 0.004).exp())
                        .clamp(if s.board { 0.25 } else { 0.03 }, 64.);
                    let d = mouse - view.center();
                    s.pan = d - (d - s.pan) * (s.zoom / old);
                }
                let center = view.center() + s.pan;
                let cols = (n as f32).sqrt().ceil() as usize;
                let step = 260. * s.zoom;
                let origin = center - vec2(cols as f32, n.div_ceil(cols) as f32) * step * 0.5;
                let mut chosen = None;
                let range = if s.board {
                    let row = |y: f32| {
                        (((y - origin.y) / step).floor().max(0.) as usize).min(n.div_ceil(cols))
                    };
                    (row(view.top()) * cols).min(n)..((row(view.bottom()) + 1) * cols).min(n)
                } else {
                    s.index..s.index + 1
                };
                for i in range {
                    let p = &s.files[i];
                    let cell = if s.board {
                        Rect::from_center_size(
                            origin + vec2((i % cols) as f32 + 0.5, (i / cols) as f32 + 0.5) * step,
                            Vec2::splat(step * 0.955),
                        )
                    } else {
                        Rect::from_center_size(center, view.size() * s.zoom)
                    };
                    if s.board {
                        if !view.intersects(cell) {
                            continue;
                        }
                        paint.rect_filled(cell, 4., Color32::from_gray(34));
                        if i == s.index {
                            paint.rect_stroke(
                                cell,
                                4.,
                                Stroke::new(2_f32, Color32::LIGHT_BLUE),
                                StrokeKind::Inside,
                            );
                        }
                        if r.interact_pointer_pos().is_some_and(|x| cell.contains(x))
                            && (r.clicked() || r.double_clicked())
                        {
                            chosen = Some(i)
                        }
                    }
                    let small = s.board && step <= 420.;
                    match cache.get(p, small).or_else(|| {
                        if !small {
                            cache.get(p, true)
                        } else {
                            None
                        }
                    }) {
                        Some(Ok((tex, size))) => {
                            let scale = (cell.width() / size.x).min(cell.height() / size.y);
                            paint.image(
                                tex.id(),
                                Rect::from_center_size(cell.center(), size * scale),
                                Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                                Color32::WHITE,
                            );
                        }
                        v => {
                            let msg = match v {
                                Some(Err(e)) => e,
                                None => "…".into(),
                                _ => unreachable!(),
                            };
                            paint.with_clip_rect(cell.intersect(view)).text(
                                cell.center(),
                                Align2::CENTER_CENTER,
                                msg,
                                FontId::proportional(14.),
                                Color32::GRAY,
                            );
                        }
                    }
                }
                if let Some(i) = chosen {
                    ctx.request_repaint();
                    s.index = i;
                    s.reveal = true;
                    if r.double_clicked() {
                        s.toggle_view()
                    }
                } else if !s.board {
                    let close = ui
                        .put(
                            Rect::from_min_size(view.right_top() + vec2(-44., 10.), vec2(34., 34.)),
                            Button::new(RichText::new("×").size(23.)).fill(Color32::from_gray(48)),
                        )
                        .on_hover_text("Return to canvas");
                    if close.clicked() || r.double_clicked() {
                        ctx.request_repaint()
                    }
                    if close.clicked() {
                        s.toggle_view()
                    } else if r.double_clicked() {
                        s.double_click(
                            r.interact_pointer_pos().unwrap_or(view.center()) - view.center(),
                        )
                    }
                    for i in [(s.index + 1) % n, (s.index + n - 1) % n] {
                        cache.get(&s.files[i], false);
                    }
                }
            });
        cache.finish();
    }
}
#[cfg(test)]
mod navigation {
    use super::*;
    fn canvas() -> State {
        State {
            files: vec![
                "a.png".into(),
                "b.png".into(),
                "c.png".into(),
                "d.png".into(),
            ],
            board: true,
            zoom: 1.5,
            pan: vec2(37., -98.),
            ..Default::default()
        }
    }
    #[test]
    fn return_restores_camera() {
        let mut s = canvas();
        let pan = s.pan;
        s.toggle_view();
        assert!(!s.board);
        s.double_click(Vec2::ZERO);
        assert!(s.board);
        assert_eq!(s.pan, pan);
        assert_eq!(s.zoom, 1.5);
    }
    #[test]
    fn selecting_files_centers_the_camera() {
        let mut s = canvas();
        s.select(3);
        assert_eq!(s.pan, vec2(-195., -195.));
        s.toggle_view();
        s.select(0);
        s.toggle_view();
        assert_eq!(s.pan, vec2(195., 195.));
    }
    #[test]
    fn zoom_at_cursor_and_fit() {
        let mut s = canvas();
        s.zoom_click = true;
        s.toggle_view();
        let pos = vec2(43., -15.);
        s.double_click(pos);
        assert_eq!(s.pan, -pos);
        assert_eq!(s.zoom, 2.);
        s.double_click(pos);
        assert_eq!(s.pan, Vec2::ZERO);
        assert_eq!(s.zoom, 1.);
        assert!(!s.board);
        s.toggle_view();
        assert!(s.board);
    }
}
