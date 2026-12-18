#![windows_subsystem = "windows"]
mod browser;
mod commands;
mod files;
mod images;
mod layout;
mod library;
mod native_drag;
mod options;
mod playback;
mod search;
use layout::*;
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
            ctx.set_theme(Theme::Dark);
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
            let s = &mut app.state;
            s.opts = options::load();
            s.saved = s.opts.clone();
            s.fit = s.opts.fit;
            s.hide_files = s.opts.hide_files;
            s.zoom_click = s.opts.zoom_click;
            s.canvas_cache.limit = s.opts.cache;
            if s.opts.fullscreen && s.opts.remember {
                s.command("Full screen", ctx)
            }
            s.reset();
            let mut paths: Vec<_> = std::env::args_os().skip(1).map(PathBuf::from).collect();
            if paths.is_empty() && !s.opts.start.is_empty() {
                paths.push(PathBuf::from(&s.opts.start))
            }
            s.open(paths);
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
    opts: options::Options,
    saved: options::Options,
    dialog: options::Dialog,
    dirs: Vec<PathBuf>,
    selected_dir: Option<PathBuf>,
    waiting: bool,
    rotation: usize,
    fit: usize,
    player: playback::Player,
    about: bool,
    guide: bool,
    confirm_file: Option<(PathBuf, bool)>,
    files: Vec<PathBuf>,
    folder: Option<PathBuf>,
    hide_files: bool,
    pending: Option<(PathBuf, PathBuf)>,
    check_at: f64,
    refresh_textures: bool,
    sort: library::Sort,
    descending: bool,
    clips: Vec<tempfile::TempDir>,
    search: search::Search,
    index: usize,
    board: bool,
    canvas_cache: CanvasCache,
    status_size: Option<(usize, Vec2)>,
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
    file_size: Option<(usize, String)>,
    join: bool,
    editor: LayoutEditor,
    sources: Vec<(Rect, usize, DragSource)>,
    drag_origin: Option<(Pos2, usize)>,
    message: String,
    notice_until: Option<f64>,
    saving: Option<mpsc::Receiver<String>>,
    archives: Vec<tempfile::TempDir>,
    full: bool,
}
fn panel_title(ui: &mut Ui, title: &str) -> bool {
    let mut close = false;
    ui.horizontal(|ui| {
        ui.strong(title);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            close = ui.small_button("×").on_hover_text("Close panel").clicked()
        });
    });
    close
}
#[derive(Clone, Copy, PartialEq)]
enum DragSource {
    FileList,
    Image,
}

fn rotated(size: Vec2, r: usize) -> Vec2 {
    if r % 2 == 1 {
        vec2(size.y, size.x)
    } else {
        size
    }
}
fn format_file_size(bytes: u64) -> String {
    let kb = bytes as f64 / 1024.;
    if kb >= 1024. {
        format!("{:.2} MB", kb / 1024.)
    } else if bytes > 0 && kb < 0.1 {
        "< 0.1 KB".into()
    } else {
        format!("{kb:.1} KB")
    }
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
    fn file_drag_at(&self, pos: Pos2, ctrl: bool) -> Option<(Pos2, usize)> {
        self.sources
            .iter()
            .find(|(rect, _, source)| {
                rect.contains(pos) && (*source == DragSource::FileList || ctrl)
            })
            .map(|(_, i, _)| (pos, *i))
    }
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
        self.waiting = false;
        self.rotation = 0;
        self.fit = self.opts.fit;
        if i != self.index {
            self.canvas_cache.backward = i < self.index;
        }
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
        let mut folder = None;
        let opening_dir = first.is_dir();
        if paths.len() == 1 {
            let dir = if first.is_dir() {
                first.as_path()
            } else {
                first.parent().unwrap_or(Path::new("."))
            };
            folder = Some(dir.to_path_buf());
            let entries = match std::fs::read_dir(dir) {
                Ok(entries) => entries,
                Err(e) => {
                    self.message = e.to_string();
                    return;
                }
            };
            paths = entries
                .flatten()
                .map(|e| e.path())
                .filter(|p| p == &first || browser::visible(p, self.opts.hidden))
                .collect();
        }
        paths.retain(|p| supported(p) && p.is_file());
        if paths.is_empty() && folder.is_none() {
            self.message = "No supported images found. Open another folder.".into();
            return;
        }
        self.camera = None;
        self.reveal = true;
        self.folder = folder;
        self.files = paths;
        self.load_dirs();
        self.rotation = 0;
        self.fit = self.opts.fit;
        if opening_dir && self.opts.jump {
            if let Some(mark) = self.opts.marks.iter().find(|p| self.files.contains(p)) {
                first = mark.clone()
            }
        }
        self.waiting = opening_dir && !self.opts.auto_open && first.is_dir();
        if self.opts.consume {
            self.opts.marks.retain(|m| m != &first)
        }
        self.search = search::Search::default();
        self.reorder(Some(first));
        self.file_size = None;
        self.reset();
        self.loaded = None;
        self.message.clear()
    }
    fn add(&mut self, p: PathBuf) {
        match Piece::new(p) {
            Ok(p) => {
                self.editor.add(p);
                self.join = true
            }
            Err(e) => self.message = e.to_string(),
        }
    }
    fn details(&mut self, ui: &mut Ui) {
        if panel_title(ui, "Metadata") {
            self.info = false
        }
        let Some(p) = self.current() else { return };
        if Some(&p) != self.loaded.as_ref() {
            self.meta = meta::read(&p);
            self.loaded = Some(p.clone())
        }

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
        if panel_title(
            ui,
            &format!("Combine & split  ·  {}", self.editor.items.len()),
        ) {
            self.join = false
        }
        if let Some((dest, parts)) = self.editor.show(ui, cache, self.saving.is_some()) {
            let items = self.editor.items.clone();
            let (tx, rx) = mpsc::channel();
            self.saving = Some(rx);
            self.message = "Saving…".into();
            let ctx = ui.ctx().clone();
            std::thread::spawn(move || {
                let msg = layout::export(&items, &dest, parts).map_or_else(
                    |e| format!("Could not save. {e}"),
                    |_| format!("Saved to {}", dest.display()),
                );
                let _ = tx.send(msg);
                ctx.request_repaint();
            });
        }
    }
}
impl eframe::App for Viewer {
    fn update(&mut self, ctx: &Context, _frame: &mut eframe::Frame) {
        let s = &mut self.state;
        let cache = &mut self.cache;
        cache.begin();
        s.watch(ctx);
        if s.pending.is_none() && !s.settings && s.confirm_file.is_none() {
            let events = ctx.input(|i| i.events.clone());
            for e in events {
                match e {
                    Event::PointerButton {
                        pos,
                        button: PointerButton::Primary,
                        pressed: true,
                        modifiers,
                        ..
                    } => {
                        s.drag_origin = s.file_drag_at(pos, modifiers.ctrl);
                    }
                    Event::PointerMoved(pos)
                    | Event::PointerButton {
                        pos,
                        button: PointerButton::Primary,
                        pressed: false,
                        ..
                    } => {
                        if let Some((start, i)) = s.drag_origin {
                            if pos.distance(start) > s.opts.threshold {
                                ctx.set_cursor_icon(CursorIcon::Grabbing);
                                if let Some(p) = s.files.get(i).cloned() {
                                    if ctx.input(|input| {
                                        input.pointer.primary_down()
                                            && !input.screen_rect().contains(pos)
                                    }) {
                                        s.drag_origin = None;
                                        s.editor.incoming = None;
                                        match native_drag::start(&p) {
                                            Ok(Some(dir)) => {
                                                s.pending = Some((p, dir));
                                                ctx.send_viewport_cmd(ViewportCommand::Focus);
                                            }
                                            Ok(None) => {}
                                            Err(e) => s.message = e.to_string(),
                                        }
                                        ctx.input_mut(|input| input.pointer = Default::default());
                                        ctx.stop_dragging();
                                        ctx.request_repaint();
                                        break;
                                    } else if s.join && s.editor.incoming.is_none() {
                                        match Piece::new(p) {
                                            Ok(piece) => s.editor.incoming = Some(piece),
                                            Err(e) => s.message = e.to_string(),
                                        }
                                    }
                                }
                            }
                        }
                    }
                    _ => {}
                }
            }
            if !ctx.input(|i| i.pointer.primary_down()) {
                s.drag_origin = None
            }
        } else {
            s.drag_origin = None;
            s.editor.incoming = None
        }
        s.sources.clear();
        if s.notice_until.is_some_and(|t| ctx.input(|i| i.time) >= t) {
            s.notice_until = None;
            if s.message.starts_with("Moved to ")
                || s.message.starts_with("Copied to ")
                || s.message.starts_with("Saved to ")
                || matches!(s.message.as_str(), "Image pasted" | "Image copied")
            {
                s.message.clear()
            }
        }
        if let Some(Ok(msg)) = s.saving.as_ref().map(|r| r.try_recv()) {
            if msg.starts_with("Saved to ") {
                s.notice_until = Some(ctx.input(|i| i.time) + 3.);
                ctx.request_repaint_after(std::time::Duration::from_secs(3));
            }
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
        let shortcuts = s.pending.is_none()
            && s.confirm_file.is_none()
            && !s.settings
            && !ctx.wants_keyboard_input();
        let mut copy =
            shortcuts && ctx.input(|i| i.events.iter().any(|e| matches!(e, Event::Copy)));
        let paste=shortcuts&&ctx.input(|i|i.events.iter().any(|e|matches!(e,Event::Key{key:Key::V,pressed:false,modifiers,..} if modifiers.command)));
        if paste {
            s.clipboard_action(ctx, true)
        }
        if shortcuts {
            let keys = ctx.input(|i| {
                i.events
                    .iter()
                    .filter_map(|e| {
                        if let Event::Key {
                            key,
                            modifiers,
                            pressed: true,
                            ..
                        } = e
                        {
                            Some(options::chord(*key, *modifiers))
                        } else {
                            None
                        }
                    })
                    .collect::<Vec<_>>()
            });
            for k in keys {
                if k == "Escape" {
                    if s.guide || s.about {
                        s.guide = false;
                        s.about = false
                    } else if !s.board && s.camera.is_some() {
                        s.toggle_view()
                    } else if s.full {
                        s.command("Full screen", ctx)
                    } else if s.board {
                        s.toggle_view()
                    } else {
                        s.info = false;
                        s.join = false
                    }
                } else if let Some(cmd) = s.opts.keys.get(&k).cloned() {
                    s.command(&cmd, ctx)
                }
            }
        } else if s.settings && ctx.input(|i| i.key_pressed(Key::Escape)) {
            s.settings = false
        }
        let bars = !(s.full && s.opts.hide_bars);
        if bars {
            s.menu(ctx)
        }
        let n = s.files.len();
        if std::mem::take(&mut s.refresh_textures) {
            cache.refresh();
        }
        if bars {
            TopBottomPanel::bottom("status").show(ctx, |ui| {
                ui.horizontal(|ui| {
                    if let Some(p) = s.current().filter(|_| !s.waiting) {
                        ui.strong(format!("{} / {n}", s.index + 1));
                        // The status bar must not keep an off-screen image resident.
                        let size = s
                            .status_size
                            .filter(|(i, _)| *i == s.index)
                            .map(|(_, size)| size);
                        let dimensions = match size {
                            Some(size) => format!("{} × {} px", size.x, size.y),
                            None => match cache.get(&p, s.board) {
                                Some(Ok((_, size))) => {
                                    s.status_size = Some((s.index, size));
                                    format!("{} × {} px", size.x, size.y)
                                }
                                Some(Err(_)) => "—".into(),
                                None => "…".into(),
                            },
                        };
                        ui.label(dimensions).on_hover_text("Image width × height");
                        if s.file_size.as_ref().map(|(i, _)| *i) != Some(s.index) {
                            let size = p
                                .metadata()
                                .map(|m| format_file_size(m.len()))
                                .unwrap_or_else(|_| "—".into());
                            s.file_size = Some((s.index, size));
                        }
                        if let Some((_, size)) = &s.file_size {
                            ui.label(size).on_hover_text("File size");
                        }
                        ui.separator();
                        ui.label(format!("{:.0}%", s.zoom * 100.));
                        if s.message.is_empty() {
                            ui.add(Label::new(name(&p)).truncate())
                                .on_hover_text(p.display().to_string());
                            if ui.available_width() > 230. {
                                ui.weak("Drag to pan    Ctrl-drag to move a file");
                            }
                        }
                    }
                    if !s.message.is_empty() {
                        if ui
                            .small_button("×")
                            .on_hover_text("Dismiss message")
                            .clicked()
                        {
                            s.message.clear()
                        }
                        ui.add(Label::new(&s.message).truncate())
                            .on_hover_text(&s.message);
                    }
                });
            });
        }
        s.options_dialog(ctx);
        s.help_windows(ctx);
        if !s.hide_files {
            SidePanel::left("files")
                .default_width(216.)
                .width_range(145.0..=410.)
                .show(ctx, |ui| s.sidebar(ui, cache));
        }
        if s.info {
            SidePanel::right("info")
                .default_width(370.)
                .show(ctx, |u| s.details(u));
        }
        if s.join {
            SidePanel::right("montage")
                .width_range(290.0..=850.0)
                .default_width(390.)
                .show(ctx, |u| s.montage(u, cache));
        }
        let n = s.files.len();
        let animated = if !s.board && !s.waiting {
            s.files.get(s.index)
        } else {
            None
        };
        let frame_id = s.player.tick(ctx, animated, s.opts.autoplay);
        let mut mouse_command = None;
        let bg = if s.opts.custom {
            Color32::from_rgb(
                s.opts.background[0],
                s.opts.background[1],
                s.opts.background[2],
            )
        } else {
            Color32::from_rgb(17, 19, 23)
        };
        CentralPanel::default()
            .frame(Frame::NONE.fill(bg))
            .show(ctx, |ui| {
                let view = ui.max_rect();
                let r = ui.allocate_rect(view, Sense::click_and_drag());
                let paint = ui.painter();
                if n == 0 || s.waiting {
                    paint.text(
                        view.center(),
                        Align2::CENTER_CENTER,
                        if s.waiting {
                            "Select an image in Files"
                        } else {
                            "Drop images, a folder or a ZIP archive here"
                        },
                        FontId::proportional(22.),
                        Color32::LIGHT_GRAY,
                    );
                    return;
                }
                if (r.dragged_by(PointerButton::Middle)
                    || (s.opts.left_pan
                        && r.dragged_by(PointerButton::Primary)
                        && s.drag_origin.is_none()))
                    && s.editor.incoming.is_none()
                {
                    if s.board {
                        s.canvas_cache.pan(r.drag_delta())
                    }
                    ctx.set_cursor_icon(CursorIcon::Grabbing);
                    s.pan += r.drag_delta()
                }
                let mut page_scroll = 0.;
                if let Some(mouse) = r.hover_pos() {
                    let old = s.zoom;
                    let factor = ui.input(|i| {
                        if i.modifiers.ctrl {
                            i.zoom_delta()
                        } else if !s.board && s.opts.scroll_across {
                            page_scroll = i.smooth_scroll_delta.y;
                            1.
                        } else {
                            (i.smooth_scroll_delta.y * 0.004).exp()
                        }
                    });
                    s.zoom = (old * factor).clamp(if s.board { 0.25 } else { 0.03 }, 64.);
                    let d = mouse - view.center();
                    s.pan = d - (d - s.pan) * (s.zoom / old);
                }
                let rotation = if s.board { 0 } else { s.rotation };
                let spread = !s.board && s.opts.spread && s.index + 1 < n;
                let mut cells = [view; 2];
                if !s.board {
                    let mut sizes = [Vec2::ZERO; 2];
                    for k in 0..=spread as usize {
                        let p = &s.files[s.index + k];
                        if let Some(Ok((_, size))) =
                            cache.get(p, false).or_else(|| cache.get(p, true))
                        {
                            sizes[k] = rotated(size, rotation)
                        }
                    }
                    if spread {
                        for k in 0..2 {
                            if sizes[k] == Vec2::ZERO {
                                sizes[k] = if sizes[1 - k] == Vec2::ZERO {
                                    vec2(400., 600.)
                                } else {
                                    sizes[1 - k]
                                };
                            }
                        }
                    }
                    if spread && s.fit != 3 {
                        let height = sizes[0].y.max(sizes[1].y);
                        for size in &mut sizes {
                            *size *= height / size.y;
                        }
                    }
                    let total = vec2(sizes[0].x + sizes[1].x, sizes[0].y.max(sizes[1].y));
                    if total.x > 0. {
                        let scale = match s.fit {
                            1 => view.width() / total.x,
                            2 => view.height() / total.y,
                            3 => 1. / ctx.pixels_per_point(),
                            4 => s.opts.width as f32 / ctx.pixels_per_point() / total.x,
                            _ => (view.width() / total.x).min(view.height() / total.y),
                        } * s.zoom;
                        if page_scroll != 0. {
                            let limit = ((total * scale - view.size()) * 0.5).max(Vec2::ZERO);
                            let y = s.pan.y.clamp(-limit.y, limit.y) + page_scroll;
                            s.pan.y = y.clamp(-limit.y, limit.y);
                            let dx = (y - s.pan.y) * if s.opts.rtl { -1. } else { 1. };
                            if dx != 0. && limit.x > 0. {
                                s.pan.x = (s.pan.x + dx).clamp(-limit.x, limit.x);
                            }
                        }
                        for k in 0..=spread as usize {
                            let offset = if k == 0 { -sizes[1].x } else { sizes[0].x }
                                * scale
                                * 0.5
                                * if s.opts.rtl { -1. } else { 1. };
                            if sizes[k].x > 0. {
                                cells[k] = Rect::from_center_size(
                                    view.center() + s.pan + vec2(offset, 0.),
                                    sizes[k] * scale,
                                )
                            }
                        }
                    }
                }
                let center = view.center() + s.pan;
                let cols = (n as f32).sqrt().ceil() as usize;
                let step = 260. * s.zoom;
                let origin = center - vec2(cols as f32, n.div_ceil(cols) as f32) * step * 0.5;
                let mut chosen = None;
                let mut over = None;

                let range = if s.board {
                    let row = |y: f32| {
                        (((y - origin.y) / step).floor().max(0.) as usize).min(n.div_ceil(cols))
                    };
                    (row(view.top()) * cols).min(n)..((row(view.bottom()) + 1) * cols).min(n)
                } else {
                    s.index..s.index + 1 + spread as usize
                };
                for i in range {
                    let p = &s.files[i];
                    let cell = if s.board {
                        Rect::from_center_size(
                            origin + vec2((i % cols) as f32 + 0.5, (i / cols) as f32 + 0.5) * step,
                            Vec2::splat(step * 0.955),
                        )
                    } else {
                        cells[i - s.index]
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
                    if r.interact_pointer_pos()
                        .is_some_and(|pos| cell.contains(pos))
                    {
                        over = Some(i)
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
                            let size = rotated(size, rotation);
                            let scale = (cell.width() / size.x).min(cell.height() / size.y);
                            s.sources.push((
                                Rect::from_center_size(cell.center(), size * scale).intersect(view),
                                i,
                                DragSource::Image,
                            ));
                            let id = if i == s.index {
                                frame_id.unwrap_or(tex.id())
                            } else {
                                tex.id()
                            };
                            let mut mesh = Mesh::with_texture(id);
                            mesh.add_rect_with_uv(
                                Rect::from_center_size(
                                    cell.center(),
                                    rotated(size, rotation) * scale,
                                ),
                                Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                                Color32::WHITE,
                            );
                            mesh.rotate(
                                emath::Rot2::from_angle(
                                    rotation as f32 * std::f32::consts::FRAC_PI_2,
                                ),
                                cell.center(),
                            );
                            paint.add(Shape::mesh(mesh));
                        }
                        v => {
                            let msg = match v {
                                Some(Err(e)) => {
                                    if s.board || spread {
                                        "Cannot open image".into()
                                    } else {
                                        e
                                    }
                                }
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
                if r.secondary_clicked() {
                    if let Some(i) = over {
                        s.index = i;
                        s.reveal = true
                    }
                }
                if s.opts.mouse[2] == "Context menu" && (over.is_some() || r.context_menu_opened())
                {
                    r.context_menu(|ui| {
                        if ui
                            .button(if s.board {
                                "Open image"
                            } else {
                                "Return to canvas"
                            })
                            .clicked()
                        {
                            s.toggle_view();
                            ui.close_menu()
                        }
                        if ui.button("Show metadata").clicked() {
                            s.info = true;
                            ui.close_menu()
                        }
                        if ui.button("Add to layout").clicked() {
                            s.add(s.files[s.index].clone());
                            ui.close_menu()
                        }
                        if ui.button("Split image…").clicked() {
                            let count = s.editor.items.len();
                            s.add(s.files[s.index].clone());
                            if count < s.editor.items.len() {
                                s.editor.start_cut()
                            }
                            ui.close_menu()
                        }
                        if ui.button("Find similar").clicked() {
                            s.find(ctx, true);
                            ui.close_menu()
                        }
                        if ui.button("Copy image").clicked() {
                            copy = true;
                            ui.close_menu()
                        }
                        if ui.button("Paste image").clicked() {
                            s.clipboard_action(ctx, true);
                            ui.close_menu()
                        }
                        if ui.button("Copy file path").clicked() {
                            ui.ctx().copy_text(s.files[s.index].display().to_string());
                            ui.close_menu()
                        }
                    });
                }
                for (idx, b) in [
                    PointerButton::Primary,
                    PointerButton::Middle,
                    PointerButton::Secondary,
                    PointerButton::Extra1,
                    PointerButton::Extra2,
                ]
                .into_iter()
                .enumerate()
                {
                    if r.clicked_by(b) && !r.double_clicked() && (!s.board || idx != 0) {
                        mouse_command = Some(s.opts.mouse[idx].clone())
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
                            Button::new(RichText::new("×").size(23.).color(Color32::WHITE))
                                .fill(Color32::from_gray(48)),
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
        if let Some(cmd) = mouse_command {
            if !matches!(cmd.as_str(), "None" | "Context menu") {
                s.command(&cmd, ctx)
            }
        }
        s.results(ctx, cache);
        if copy
            && !ctx.output(|o| {
                o.commands
                    .iter()
                    .any(|c| matches!(c, OutputCommand::CopyText(_)))
            })
        {
            s.clipboard_action(ctx, false)
        }
        s.confirm_drop(ctx);
        s.opts.hide_files = s.hide_files;
        s.persist();
        cache.finish(s.board.then_some(&s.canvas_cache));
    }
}
#[cfg(test)]
mod navigation {
    #[test]
    fn image_drag_pans_at_any_zoom_in_both_views() {
        let mut s = canvas();
        s.toggle_view();
        let image = pos2(300., 200.);
        let row = pos2(60., 80.);
        s.sources = vec![
            (
                Rect::from_center_size(image, Vec2::splat(100.)),
                0,
                DragSource::Image,
            ),
            (
                Rect::from_center_size(row, Vec2::splat(20.)),
                0,
                DragSource::FileList,
            ),
        ];
        for board in [false, true] {
            s.board = board;
            for zoom in [0.5, 1., 2.] {
                s.zoom = zoom;
                for join in [false, true] {
                    s.join = join;
                    assert!(s.file_drag_at(image, false).is_none());
                    assert!(s.file_drag_at(pos2(500., 500.), false).is_none());
                    assert_eq!(s.file_drag_at(image, true), Some((image, 0)));
                    assert_eq!(s.file_drag_at(row, false), Some((row, 0)));
                }
            }
        }
    }
    #[test]
    fn status_file_sizes() {
        assert_eq!(super::format_file_size(48), "< 0.1 KB");
        assert_eq!(super::format_file_size(1536), "1.5 KB");
        assert_eq!(super::format_file_size(1048576), "1.00 MB");
        assert_eq!(super::format_file_size(1572864), "1.50 MB");
    }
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
