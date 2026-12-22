#![windows_subsystem = "windows"]
mod archives;
mod browser;
mod canvas_tools;
mod commands;
mod files;
mod folder_load;
mod fonts;
mod gif;
mod icons;
mod images;
mod management;
mod minimap;
mod performance;
mod presentation;
mod reading;
mod tabs;
mod updates;
mod wallpaper;
mod workspace;
use icons::Icon;
use options::local;
mod layout;
mod library;
mod native_drag;
mod options;
mod pixels;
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
            viewport: ViewportBuilder::default()
                .with_icon(icons::window_icon())
                .with_inner_size([1250., 820.]),
            ..Default::default()
        },
        Box::new(|cc| {
            let ctx = &cc.egui_ctx;
            fonts::install(ctx);
            ctx.set_theme(Theme::Dark);
            ctx.set_visuals(Visuals::dark());
            ctx.style_mut(|style| {
                style.spacing.button_padding = vec2(8., 6.);
                style.spacing.item_spacing = vec2(6., 5.);
                style.visuals.panel_fill = Color32::from_rgb(28, 31, 36);
                style.visuals.widgets.inactive.bg_fill = Color32::from_rgb(44, 49, 56);
                style.visuals.selection.bg_fill = Color32::from_rgb(34, 99, 125)
            });
            let mut app = Viewer {
                tabs: Default::default(),
                cache: Cache::new(ctx.clone()),
                state: State::default(),
            };
            app.tabs.listen(ctx);
            let state = &mut app.state;
            state.opts = options::load();
            state.saved = state.opts.clone();
            state.fit = state.opts.initial_fit();
            state.hide_files = state.opts.hide_files;
            state.zoom_click = state.opts.zoom_click;
            state.canvas_cache.limit = state.opts.cache;
            if state.opts.fullscreen && state.opts.remember {
                state.command("Full screen", ctx)
            }
            state.reset();
            let mut paths: Vec<_> = std::env::args_os().skip(1).map(PathBuf::from).collect();
            if !app.tabs.detached_start() && paths.is_empty() && !state.opts.start.is_empty() {
                paths.push(PathBuf::from(&state.opts.start))
            }
            state.open(paths);
            Ok(Box::new(app))
        }),
    )
}
struct Viewer {
    tabs: tabs::Tabs,
    cache: Cache,
    state: State,
}
#[derive(Default)]
struct State {
    workspace: workspace::Workspace,
    position: Vec2,
    locked: bool,
    collapsed: bool,
    browsing: bool,
    open_grid: bool,
    open_image: bool,
    in_split: bool,
    unsplit: bool,
    pixel_request: bool,
    overlay: Option<pixels::Overlay>,
    controls_since: Option<f64>,
    minimap: minimap::Minimap,
    performance: performance::Performance,
    preview_focus: Option<Pos2>,
    reading: reading::Reading,
    opts: options::Options,
    saved: options::Options,
    dialog: options::Dialog,
    dirs: Vec<PathBuf>,
    selected_dir: Option<PathBuf>,
    archive: Option<PathBuf>,
    manager: management::Manager,
    waiting: bool,
    rotation: usize,
    fit: usize,
    player: playback::Player,
    frames: Option<gif::Picker>,
    about: bool,
    guide: bool,
    wallpaper: Option<wallpaper::Wallpaper>,
    updates: updates::Updates,
    files: Vec<PathBuf>,
    folder: Option<PathBuf>,
    folder_load: folder_load::FolderLoad,
    hide_files: bool,
    pending: Option<(PathBuf, PathBuf)>,
    check_at: f64,
    refresh_textures: bool,
    dir_sort: library::Sort,
    dir_descending: bool,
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
    marquee: Option<Pos2>,
    list_focus: bool,
    new_tab: Option<PathBuf>,
    deferred_open: Option<PathBuf>,
    compare: Option<[PathBuf; 2]>,
    message: String,
    notice_until: Option<f64>,
    saving: Option<mpsc::Receiver<std::result::Result<Vec<PathBuf>, String>>>,
    archives: Vec<tempfile::TempDir>,
    loading: Option<archives::Job>,
    full: bool,
}
fn panel_title(ui: &mut Ui, title: &str) -> bool {
    let mut close = false;
    ui.horizontal(|ui| {
        ui.strong(local(title));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            close = ui
                .small_button("×")
                .on_hover_text(local("Close panel"))
                .clicked()
        });
    });
    close
}
#[derive(Clone, Copy, PartialEq)]
enum DragSource {
    FileList,
    Image,
}

fn scroll_horizontal(pan: f32, delta: f32, limit: f32, page_shift: f32) -> f32 {
    (pan + delta + page_shift).clamp(-limit, limit) - page_shift
}
fn rotated(size: Vec2, rotation: usize) -> Vec2 {
    if rotation % 2 == 1 {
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
fn name(path: &Path) -> String {
    path.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into()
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
            .map(|(_, index, _)| (pos, *index))
    }
    fn toggle_view(&mut self) {
        self.workspace.finish();
        if self.board {
            self.camera = Some((self.index, self.zoom, self.pan));
            self.board = false;
            self.reset()
        } else {
            self.board = true;
            if let Some((index, zoom, pan)) = self.camera.take() {
                self.zoom = zoom;
                self.pan = pan;
                if self.index != index {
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
        self.reading.start = true;
        self.reading.edge_steps = 0;
        self.preview_focus = None;
        self.zoom = 1.;
        self.pan = Vec2::ZERO;
        self.center_board()
    }
    fn controls_visible(&mut self, ctx: &Context) -> bool {
        let now = ctx.input(|input| input.time);
        if ctx.input(|input| {
            input.pointer.any_down()
                || input.events.iter().any(|event| {
                    matches!(
                        event,
                        Event::PointerMoved(_)
                            | Event::PointerButton { .. }
                            | Event::MouseWheel { .. }
                    )
                })
        }) {
            self.controls_since = Some(now)
        }
        let delay = self.opts.controls_delay;
        if delay == 0 {
            return true;
        }
        let remaining = *self.controls_since.get_or_insert(now) + delay as f64 - now;
        if remaining <= 0. {
            return false;
        }
        ctx.request_repaint_after(std::time::Duration::from_secs_f64(remaining));
        true
    }
    fn canvas_select(&mut self, index: usize, modifiers: Modifiers) {
        self.list_focus = false;
        let selection = &mut self.manager.selection;
        if !modifiers.ctrl && !modifiers.command && !modifiers.shift {
            self.clear_selection();
        } else {
            for folder in &self.dirs {
                selection.paths.remove(folder);
            }
            if !selection.active
                || !selection
                    .anchor
                    .as_ref()
                    .is_some_and(|path| self.files.contains(path))
            {
                selection.click(&self.files[self.index], &[], &self.files, Modifiers::NONE);
            }
            selection.click(&self.files[index], &[], &self.files, modifiers);
        }
        self.selected_dir = None;
        self.index = index;
        self.reveal = true;
    }
    fn center_board(&mut self) {
        let file_count = self.grid_count();
        if self.board && file_count > 0 {
            let cols = self.column_count(file_count);
            self.pan = vec2(
                (cols as f32 - 1.) * 0.5 - (self.index % cols) as f32,
                (file_count.div_ceil(cols) as f32 - 1.) * 0.5 - (self.index / cols) as f32,
            ) * 260.
                * self.zoom;
        }
    }
    fn current(&self) -> Option<PathBuf> {
        self.files.get(self.index).cloned()
    }
    fn select(&mut self, index: usize) {
        self.clear_selection();
        self.waiting = false;
        self.rotation = 0;
        self.fit = self.opts.initial_fit();
        if index != self.index {
            self.canvas_cache.backward = index < self.index;
        }
        self.index = index;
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
        if self.files.is_empty() && self.folder.is_none() {
            self.board = paths[0].is_dir();
        }
        for path in &mut paths {
            if let Ok(abs) = std::path::absolute(&*path) {
                *path = abs
            }
        }
        let mut first = paths[0].clone();
        self.loading = None;
        let mut page = None;
        if let Some(parent) = first
            .parent()
            .filter(|parent| archives::supported_archive(parent) && parent.is_file())
        {
            page = first.file_name().map(|name| name.to_owned());
            first = parent.to_owned();
        }
        if archives::supported_archive(&first) && first.is_file() {
            self.folder_load.stop_scan();
            self.loading = Some(archives::Job::start(first, page));
            return;
        }
        self.open_entries(paths, first, None, None)
    }
    fn open_entries(
        &mut self,
        mut paths: Vec<PathBuf>,
        first: PathBuf,
        archive: Option<PathBuf>,
        page: Option<std::ffi::OsString>,
    ) {
        let single = paths.len() == 1;
        let opening_dir = single && first.is_dir();
        if !single {
            paths.retain(|path| supported(path) && path.is_file());
            if paths.is_empty() {
                self.message = "No supported images found.".into();
                return;
            }
        }
        self.folder_load = Default::default();
        self.folder_load.changed = true;
        self.camera = None;
        self.reveal = true;
        self.clear_selection();
        self.archive = archive;
        self.rotation = 0;
        self.fit = self.opts.initial_fit();
        self.waiting = false;
        self.index = 0;
        self.search = search::Search::default();
        self.sources.clear();
        self.drag_origin = None;
        self.files.clear();
        self.dirs.clear();
        self.canvas_cache.ranks.clear();
        self.file_size = None;
        self.status_size = None;
        self.loaded = None;
        self.message.clear();
        self.reset();
        if single {
            let target = if opening_dir {
                page.map(|page| first.join(page))
            } else {
                Some(first.clone())
            };
            self.folder = if opening_dir {
                Some(first)
            } else {
                first.parent().map(Path::to_owned)
            };
            self.start_scan(target, true, false);
        } else {
            self.folder = None;
            self.files = paths;
            self.reorder(Some(first));
        }
    }
    fn add(&mut self, path: PathBuf) {
        match Piece::new(path) {
            Ok(piece) => {
                self.editor.add(piece);
                self.join = true
            }
            Err(error) => self.message = error.to_string(),
        }
    }
    fn details(&mut self, ui: &mut Ui) {
        if panel_title(ui, &local("Metadata")) {
            self.info = false
        }
        let Some(path) = self.current() else { return };
        if Some(&path) != self.loaded.as_ref() {
            self.meta = meta::read(&path);
            self.loaded = Some(path.clone())
        }

        ui.label(name(&path));
        ui.weak(&self.meta.dimensions);
        ui.horizontal_wrapped(|panel| {
            for (index, label) in ["Summary", "Raw data", "Nodes"].iter().enumerate() {
                panel.selectable_value(&mut self.tab, index, local(label));
            }
        });
        let metadata = &self.meta;
        if !metadata.workflow.is_empty() && ui.button(local("Save workflow…")).clicked() {
            if let Some(destination) = FileDialog::new().set_file_name("workflow.json").save_file()
            {
                if let Err(error) = std::fs::write(destination, &metadata.workflow) {
                    self.message = error.to_string()
                }
            }
        }
        ScrollArea::vertical().id_salt("meta").show(ui, |ui| {
            for (title, value) in match self.tab {
                1 => vec![("JSON", &metadata.raw)],
                2 => vec![("ComfyUI", &metadata.nodes)],
                _ => vec![
                    ("Positive", &metadata.pos),
                    ("Negative", &metadata.neg),
                    ("Generation settings", &metadata.summary),
                ],
            } {
                if value.is_empty() {
                    continue;
                }
                ui.separator();
                ui.horizontal(|ui| {
                    ui.strong(local(title));
                    if ui.small_button(local("Copy")).clicked() {
                        ui.ctx().copy_text(value.clone())
                    }
                });
                ui.add(Label::new(value.as_str()).wrap().selectable(true));
            }
        });
    }
    fn montage(&mut self, ui: &mut Ui, cache: &mut Cache) {
        if panel_title(
            ui,
            &format!(
                "{}  ·  {}",
                local("Combine & split"),
                self.editor.items.len()
            ),
        ) {
            self.join = false
        }
        if let Some((dest, parts)) = self.editor.show(
            ui,
            cache,
            self.saving.is_some(),
            self.folder.as_deref().zip(self.archive.as_deref()),
        ) {
            let items = self.editor.items.clone();
            let base = self.editor.output_name.clone();
            self.editor.feedback = local("Saving…");
            let (tx, rx) = mpsc::channel();
            self.saving = Some(rx);
            self.message = "Saving…".into();
            let ctx = ui.ctx().clone();
            std::thread::spawn(move || {
                let msg =
                    layout::export(&items, &dest, parts, &base).map_err(|error| error.to_string());
                let _ = tx.send(msg);
                ctx.request_repaint();
            });
        }
    }
}
fn draw_document(
    ui: &mut Ui,
    ctx: &Context,
    state: &mut State,
    cache: &mut Cache,
    focused: bool,
) -> bool {
    let file_count = state.files.len();
    let animated = if !state.board && !state.waiting {
        state.files.get(state.index)
    } else {
        None
    };
    let frame_index = state.index;
    let frame_id = state.player.tick(ctx, animated, state.opts.autoplay);
    let mut mouse_command = None;
    let mut adjusting_columns = false;
    ui.scope(|ui| {
        let view = ui.max_rect();
        let response = ui.allocate_rect(view, Sense::click_and_drag());
        if response.clicked() || response.drag_started() || response.secondary_clicked() {
            state.list_focus = false;
            if let Some(list) = state.workspace.browser.as_mut() {
                list.list_focus = false;
            }
        }
        state.reading.viewport = view.size();
        if focused {
            state.finish_canvas_drop(ctx, view);
        }
        if focused && state.board && state.folder_menu(ctx, view) {
            return;
        }
        let visible = focused && (state.controls_visible(ctx) || state.workspace.arranging());
        if visible {
            state.gif_controls(ctx, view);
            if let Some(action) = canvas_tools::toolbar(ctx, view, state) {
                mouse_command = Some(action)
            }
        }
        if focused {
            state.idle_pointer(ctx, response.hovered());
        }
        let paint = ui.painter();
        let grid_visible = state.board
            && (!state.workspace.others.is_empty() || (state.folder.is_some() && !state.waiting));
        if state.board
            && (state.workspace.arranging()
                || (!grid_visible && (file_count == 0 || state.waiting)))
            && state.workspace_ui(&response, paint, view, cache, focused)
        {
            return;
        }
        if !grid_visible && file_count == 0 && state.folder_load.scanning() {
            return;
        }
        if !grid_visible && (file_count == 0 || state.waiting) {
            if file_count == 0 && focused {
                let top = view.center() + vec2(-125., 28.);
                if ui
                    .put(
                        Rect::from_min_size(top, vec2(120., 30.)),
                        Button::new(local("Open files...")),
                    )
                    .clicked()
                {
                    state.board = false;
                    state.command("Open files...", ctx);
                }
                if ui
                    .put(
                        Rect::from_min_size(top + vec2(130., 0.), vec2(120., 30.)),
                        Button::new(local("Open folder...")),
                    )
                    .clicked()
                {
                    state.board = true;
                    state.command("Open folder...", ctx);
                }
            }
            ui.painter().text(
                view.center(),
                Align2::CENTER_CENTER,
                if state.waiting {
                    local("Select an image in Files")
                } else {
                    local("Drop images, a folder or a ZIP archive here")
                },
                FontId::proportional(22.),
                Color32::LIGHT_GRAY,
            );
            return;
        }
        let moving_grid = focused && state.move_header(&response, view);
        if visible && !state.collapsed {
            adjusting_columns = canvas_tools::column_slider(ctx, view, state);
        }
        if state.board
            && !moving_grid
            && response.drag_started_by(PointerButton::Primary)
            && ctx.input(|input| input.modifiers.shift)
        {
            state.marquee = ctx.input(|input| input.pointer.press_origin());
        }
        if !response.dragged() && !response.drag_stopped() {
            state.marquee = None;
        }
        if !response.dragged() {
            state.reading.panning = false
        }
        if !state.reading.panning && response.dragged() {
            state.reading.panning = ctx.input(|input| {
                input
                    .pointer
                    .press_origin()
                    .zip(input.pointer.interact_pos())
                    .is_some_and(|(start, position)| {
                        start.distance(position) >= state.opts.threshold
                    })
            });
        }
        if !moving_grid
            && state.marquee.is_none()
            && state.reading.panning
            && (response.dragged_by(PointerButton::Middle)
                || (state.opts.left_pan
                    && response.dragged_by(PointerButton::Primary)
                    && state.drag_origin.is_none()))
            && state.editor.incoming.is_none()
        {
            if state.board {
                state.preview_focus = None;
                state.canvas_cache.pan(response.drag_delta())
            }
            ctx.set_cursor_icon(CursorIcon::Grabbing);
            state.pan += response.drag_delta()
        }
        let mut page_scroll = 0.;
        let mut horizontal = 0.;
        let mut wheel = 0.;
        if let Some(mouse) = response.hover_pos().filter(|_| !moving_grid) {
            let old = state.zoom;
            let factor = ui.input(|input| {
                if input.modifiers.ctrl {
                    input.zoom_delta()
                } else if !state.board && state.opts.webtoon {
                    page_scroll = input.smooth_scroll_delta.y;
                    horizontal = input.smooth_scroll_delta.x;
                    1.
                } else if !state.board && input.modifiers.shift {
                    horizontal = input.smooth_scroll_delta.x + input.smooth_scroll_delta.y;
                    1.
                } else if !state.board && state.opts.scroll_across {
                    wheel = input.raw_scroll_delta.y;
                    horizontal = input.smooth_scroll_delta.x;
                    page_scroll = input.smooth_scroll_delta.y;
                    1.
                } else {
                    (input.smooth_scroll_delta.y * 0.004).exp()
                }
            });
            state.zoom = (old * factor).clamp(if state.board { 0.25 } else { 0.03 }, 64.);
            if state.board && factor != 1. {
                state.preview_focus = Some(mouse);
            }
            let cursor_offset = mouse
                - if !state.board && state.opts.webtoon {
                    view.center_top()
                } else {
                    view.center()
                };
            state.pan = cursor_offset - (cursor_offset - state.pan) * (state.zoom / old);
        }
        let strip = !state.board && state.opts.webtoon;
        let pages = if strip {
            let visible = state.webtoon_pages(view, cache, vec2(horizontal, page_scroll));
            if state.index != frame_index {
                ctx.request_repaint();
            }
            visible
        } else {
            vec![]
        };
        let rotation = if state.board { 0 } else { state.rotation };
        let spread = !strip && !state.board && state.opts.spread && state.index + 1 < file_count;
        let mut cells = [view; 2];
        if !state.board && !strip {
            let mut sizes = [Vec2::ZERO; 2];
            for page_index in 0..=spread as usize {
                let path = &state.files[state.index + page_index];
                if let Some(Ok((_, size, _))) =
                    cache.get(path, false).or_else(|| cache.get(path, true))
                {
                    sizes[page_index] = rotated(size, rotation)
                }
            }
            if spread {
                for page_index in 0..2 {
                    if sizes[page_index] == Vec2::ZERO {
                        sizes[page_index] = if sizes[1 - page_index] == Vec2::ZERO {
                            vec2(400., 600.)
                        } else {
                            sizes[1 - page_index]
                        };
                    }
                }
            }
            if spread && state.fit != 3 {
                let height = sizes[0].y.max(sizes[1].y);
                for size in &mut sizes {
                    *size *= height / size.y;
                }
            }
            let total = vec2(sizes[0].x + sizes[1].x, sizes[0].y.max(sizes[1].y));
            if total.x > 0. {
                let half_page =
                    state.fit == 1 && state.opts.half_width && !spread && total.x > total.y;
                let page_shift = if half_page {
                    view.width() * 0.5 * state.zoom * if state.opts.rtl { -1. } else { 1. }
                } else {
                    0.
                };
                let scale = reading::fit_scale(
                    state.fit,
                    total,
                    view.size(),
                    ctx.pixels_per_point(),
                    state.opts.width,
                    half_page,
                ) * state.zoom;
                let limits = ((total * scale - view.size()) * 0.5).max(Vec2::ZERO);
                state.adjust_page(limits, page_shift, page_scroll, horizontal, wheel);
                for page_index in 0..=spread as usize {
                    let offset = if page_index == 0 {
                        -sizes[1].x
                    } else {
                        sizes[0].x
                    } * scale
                        * 0.5
                        * if state.opts.rtl { -1. } else { 1. };
                    if sizes[page_index].x > 0. {
                        cells[page_index] = Rect::from_center_size(
                            view.center() + state.pan + vec2(offset + page_shift, 0.),
                            sizes[page_index] * scale,
                        )
                    }
                }
            }
        }
        if state.board
            && (state.workspace_ui(&response, paint, view, cache, focused) || state.collapsed)
        {
            return;
        }
        if visible {
            state.show_minimap(ctx, view, cache);
        }
        let center = view.center() + state.pan;
        let grid_count = state.grid_count().max(1);
        let cols = state.column_count(grid_count);
        let step = 260. * state.zoom;
        let origin = center - vec2(cols as f32, grid_count.div_ceil(cols) as f32) * step * 0.5;
        let selection_rect = state
            .marquee
            .zip(ctx.input(|input| input.pointer.interact_pos()))
            .map(|(start, end)| Rect::from_two_pos(start, end).intersect(view));
        let mut marked = Vec::new();
        let mut chosen = None;
        let mut over = None;

        let range = if state.board {
            presentation::visible_cells(
                view,
                origin,
                step,
                cols,
                file_count,
                if state.opts.nearest_first {
                    Some(state.preview_focus.unwrap_or(view.center()))
                } else {
                    None
                },
            )
        } else if strip {
            pages.iter().map(|(index, _)| *index).collect()
        } else {
            (state.index..state.index + 1 + spread as usize).collect()
        };
        for (offset, index) in range.into_iter().enumerate() {
            let path = &state.files[index];
            let cell = if state.board {
                Rect::from_center_size(
                    origin + vec2((index % cols) as f32 + 0.5, (index / cols) as f32 + 0.5) * step,
                    Vec2::splat(step * 0.955),
                )
            } else {
                if strip {
                    pages[offset].1
                } else {
                    cells[index - state.index]
                }
            };
            if state.board {
                if !view.intersects(cell) {
                    continue;
                }
                paint.rect_filled(cell, 4., Color32::from_gray(34));
                let inside = selection_rect.is_some_and(|rect| rect.intersects(cell));
                if inside {
                    marked.push(index);
                }
                if response
                    .interact_pointer_pos()
                    .is_some_and(|position| cell.contains(position))
                    && (response.clicked() || response.double_clicked())
                {
                    chosen = Some(index)
                }
            }
            if response
                .interact_pointer_pos()
                .is_some_and(|pos| cell.contains(pos))
            {
                over = Some(index)
            }

            let image = if state.board {
                cache.canvas_image(path, state.zoom, state.opts.full_zoom_percent)
            } else {
                cache.get(path, false).or_else(|| cache.get(path, true))
            };
            match image {
                Some(Ok((tex, size, transparent))) => {
                    let size = rotated(size, rotation);
                    let scale = (cell.width() / size.x).min(cell.height() / size.y);
                    state.sources.push((
                        Rect::from_center_size(cell.center(), size * scale).intersect(view),
                        index,
                        DragSource::Image,
                    ));
                    if state.opts.checkerboard && transparent {
                        presentation::checker(
                            paint,
                            Rect::from_center_size(cell.center(), size * scale),
                            if state.board { 6. } else { 10. },
                        );
                    }
                    let overlay = state
                        .overlay
                        .as_ref()
                        .filter(|overlay| overlay.applies(path));
                    let id = if index == frame_index && overlay.is_none() {
                        frame_id.unwrap_or(tex.id())
                    } else {
                        tex.id()
                    };
                    let mut mesh = Mesh::with_texture(id);
                    mesh.add_rect_with_uv(
                        Rect::from_center_size(cell.center(), rotated(size, rotation) * scale),
                        Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                        Color32::WHITE,
                    );
                    mesh.rotate(
                        emath::Rot2::from_angle(rotation as f32 * std::f32::consts::FRAC_PI_2),
                        cell.center(),
                    );
                    paint.add(Shape::mesh(mesh));
                    if let Some(overlay) = overlay {
                        overlay.paint(
                            paint,
                            Rect::from_center_size(cell.center(), rotated(size, rotation) * scale),
                            rotation as usize,
                        );
                    }
                }
                result => {
                    let msg = match result {
                        Some(Err(error)) => {
                            if state.board || spread {
                                "Cannot open image".into()
                            } else {
                                error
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
            if state.board {
                let selected = if let Some(rect) = selection_rect {
                    rect.intersects(cell)
                } else if state.manager.selection.active {
                    state.manager.selection.paths.contains(path)
                } else {
                    index == state.index
                };
                if selected {
                    paint.rect_stroke(
                        cell,
                        4.,
                        Stroke::new(2_f32, Color32::LIGHT_BLUE),
                        StrokeKind::Inside,
                    );
                    if state.manager.selection.active || selection_rect.is_some() {
                        paint.circle_filled(
                            cell.left_top() + vec2(10., 10.),
                            5.,
                            Color32::LIGHT_BLUE,
                        );
                    }
                }
            }
        }
        if let Some(rect) = selection_rect {
            paint.rect_filled(rect, 1., Color32::from_rgba_unmultiplied(100, 170, 255, 42));
            paint.rect_stroke(
                rect,
                1.,
                Stroke::new(1_f32, Color32::LIGHT_BLUE),
                StrokeKind::Inside,
            );
        }
        if response.drag_stopped() && state.marquee.take().is_some() {
            state.clear_selection();
            marked.sort_unstable();
            if let Some(&first) = marked.first() {
                state.index = first;
                state.reveal = true;
                state.manager.selection.active = true;
                state.manager.selection.anchor = Some(state.files[first].clone());
                state.manager.selection.paths = marked
                    .into_iter()
                    .map(|index| state.files[index].clone())
                    .collect();
            }
            ctx.request_repaint();
        }
        if state.board
            && cache.missing_count() == 0
            && view.intersects(Rect::from_min_size(
                origin,
                vec2(cols as f32, grid_count.div_ceil(cols) as f32) * step,
            ))
        {
            let nearby = presentation::visible_cells(
                view.expand(step),
                origin,
                step,
                cols,
                file_count,
                None,
            );
            cache.prefetch_neighbors(
                &state.files,
                nearby.into_iter().filter(|index| {
                    let corner = origin + vec2((index % cols) as f32, (index / cols) as f32) * step;
                    !view
                        .intersect(Rect::from_min_size(corner, Vec2::splat(step)))
                        .is_positive()
                }),
            );
        }
        for (idx, button) in [
            PointerButton::Primary,
            PointerButton::Middle,
            PointerButton::Secondary,
            PointerButton::Extra1,
            PointerButton::Extra2,
        ]
        .into_iter()
        .enumerate()
        {
            if response.clicked_by(button)
                && !response.double_clicked()
                && (!state.board || idx != 0 || state.opts.mouse[idx] != "None")
            {
                let action = state.opts.mouse[idx].clone();
                if matches!(
                    action.as_str(),
                    "Context menu"
                        | "Rename..."
                        | "Delete"
                        | "Delete image"
                        | "Move..."
                        | "Move to last folder"
                        | "Copy image"
                        | "Copy file path"
                        | "Set as wallpaper..."
                        | "Metadata"
                        | "Add image to layout"
                        | "Split image..."
                        | "Find similar"
                        | "Add placeholder"
                ) {
                    let Some(index) = over else { continue };
                    if action == "Context menu" {
                        state.reading.context = response
                            .interact_pointer_pos()
                            .map(|position| (position, state.files[index].clone()));
                        continue;
                    }
                    if strip && index != state.index {
                        state.pan.y = 0.;
                    }
                    state.clear_selection();
                    state.index = index;
                    state.reveal = true;
                }
                if action != "None" {
                    mouse_command = Some(action)
                }
            }
        }
        if let Some(index) = chosen {
            ctx.request_repaint();
            state.canvas_select(index, ui.input(|input| input.modifiers));
            if response.double_clicked()
                && !ui.input(|input| {
                    input.modifiers.shift || input.modifiers.ctrl || input.modifiers.command
                })
            {
                state.toggle_view()
            }
        } else if state.board && response.clicked() {
            state.clear_selection();
        } else if !state.board {
            let close = visible
                && ui
                    .put(
                        Rect::from_min_size(view.right_top() + vec2(-49., 19.), vec2(34., 34.)),
                        Button::new(RichText::new("×").size(23.).color(Color32::WHITE))
                            .fill(Color32::from_gray(48)),
                    )
                    .on_hover_text(local("Return to canvas"))
                    .clicked();
            if close || response.double_clicked() {
                ctx.request_repaint()
            }
            if close {
                state.toggle_view()
            } else if response.double_clicked() {
                state.double_click(
                    response.interact_pointer_pos().unwrap_or(view.center())
                        - if strip {
                            view.center_top()
                        } else {
                            view.center()
                        },
                )
            }
            for index in [
                (state.index + 1) % file_count,
                (state.index + file_count - 1) % file_count,
            ] {
                cache.get(&state.files[index], false);
            }
        }
    });
    if let Some(cmd) = mouse_command {
        if !matches!(cmd.as_str(), "None" | "Context menu") {
            match cmd.as_str() {
                "Arrange canvases" => {
                    state.toggle_arrange();
                    ctx.request_repaint();
                }
                "Single view" => state.unsplit = true,
                "Pixel comparison" => {
                    state.pixel_request = true;
                    ctx.request_repaint();
                }
                _ => state.command(&cmd, ctx),
            }
        }
    }
    adjusting_columns
}
fn file_drags(ctx: &Context, state: &mut State, tabs: &tabs::Tabs) {
    if state.loading.is_none()
        && state.frames.is_none()
        && !state.manager.modal()
        && state.pending.is_none()
        && !state.settings
        && state.wallpaper.is_none()
    {
        let events = ctx.input(|input| input.events.clone());
        for event in events {
            match event {
                Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed: true,
                    modifiers,
                    ..
                } => {
                    state.drag_origin = if ctx.layer_id_at(pos).is_some_and(|layer| {
                        [
                            "canvas-folders",
                            "canvas-minimap",
                            "canvas-columns",
                            "canvas-tools",
                            "zoom-tools",
                            "page-tools",
                            "gif-tools",
                        ]
                        .iter()
                        .any(|name| layer.id == Id::new(*name))
                    }) {
                        None
                    } else {
                        state.file_drag_at(pos, modifiers.ctrl && !modifiers.shift)
                    };
                }
                Event::PointerMoved(pos)
                | Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed: false,
                    ..
                } => {
                    if let Some((start, index)) = state.drag_origin {
                        if pos.distance(start) > state.opts.threshold {
                            ctx.set_cursor_icon(CursorIcon::Grabbing);
                            if let Some(path) = state.files.get(index).cloned() {
                                if tabs.over_strip(pos) {
                                    state.editor.incoming = None;
                                    tabs.highlight_drop(ctx);
                                    ctx.set_cursor_icon(CursorIcon::Copy);
                                    if !ctx.input(|input| input.pointer.primary_down()) {
                                        state.new_tab = Some(state.persisted_path(&path));
                                        state.drag_origin = None;
                                        ctx.request_repaint();
                                    }
                                } else if ctx.input(|input| {
                                    input.pointer.primary_down()
                                        && !input.screen_rect().contains(pos)
                                }) {
                                    state.drag_origin = None;
                                    state.editor.incoming = None;
                                    match native_drag::start(&path) {
                                        Ok(Some(dir)) => {
                                            state.pending = Some((path, dir));
                                            ctx.send_viewport_cmd(ViewportCommand::Focus);
                                        }
                                        Ok(None) => {}
                                        Err(error) => state.message = error.to_string(),
                                    }
                                    ctx.input_mut(|input| input.pointer = Default::default());
                                    ctx.stop_dragging();
                                    ctx.request_repaint();
                                    break;
                                } else if state.join && state.editor.incoming.is_none() {
                                    match Piece::new(path) {
                                        Ok(piece) => state.editor.incoming = Some(piece),
                                        Err(error) => state.message = error.to_string(),
                                    }
                                }
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        if !ctx.input(|index| index.pointer.primary_down()) {
            state.drag_origin = None
        }
    } else {
        state.drag_origin = None;
        state.editor.incoming = None
    }
}
impl eframe::App for Viewer {
    fn update(&mut self, ctx: &Context, _frame: &mut eframe::Frame) {
        options::set_language(self.state.opts.language);
        self.tabs.bar(ctx, &mut self.state);
        let state = &mut self.state;
        let cache = &mut self.cache;
        options::set_language(state.opts.language);
        state.appearance(ctx);
        cache.configure(state.opts.preview_side, state.opts.preview_mib);
        cache.begin();
        state.archive_progress(ctx, true);
        if state.loading.is_none() {
            state.poll_scan(ctx);
        }
        state.poll_workspace(ctx, cache);
        state.watch(ctx);
        state.poll_browser(ctx, &self.tabs);
        file_drags(ctx, state, &self.tabs);
        state.sources.clear();
        if state
            .notice_until
            .is_some_and(|deadline| ctx.input(|input| input.time) >= deadline)
        {
            state.notice_until = None;
            if state.message.starts_with("Moved to ")
                || state.message.starts_with("Copied to ")
                || state.message.starts_with("Saved to ")
                || matches!(state.message.as_str(), "Image pasted" | "Image copied")
            {
                state.message.clear()
            }
        }
        if let Some(result) = state.saving.as_ref().map(|receiver| receiver.try_recv()) {
            match result {
                Err(mpsc::TryRecvError::Empty) => {}
                result => {
                    state.saving = None;
                    let message = match result {
                        Ok(Ok(files)) => {
                            if files
                                .first()
                                .is_some_and(|path| path.parent() == state.folder.as_deref())
                            {
                                state.restart_scan(false);
                            }
                            state.notice_until = Some(ctx.input(|input| input.time) + 3.);
                            ctx.request_repaint_after(std::time::Duration::from_secs(3));
                            format!(
                                "Saved to {}",
                                files
                                    .iter()
                                    .map(|path| path.display().to_string())
                                    .collect::<Vec<_>>()
                                    .join(", ")
                            )
                        }
                        Ok(Err(error)) => format!("Could not save. {error}"),
                        Err(_) => local("Export interrupted"),
                    };
                    state.editor.feedback = message.clone();
                    state.message = message;
                }
            }
        }
        let mut dropped: Vec<_> = ctx.input(|input| {
            input
                .raw
                .dropped_files
                .iter()
                .filter_map(|file| file.path.clone())
                .collect()
        });
        if !dropped.is_empty()
            && ctx
                .pointer_hover_pos()
                .is_some_and(|point| self.tabs.over_strip(point))
        {
            self.tabs.open_dropped(state, std::mem::take(&mut dropped));
            ctx.request_repaint();
        }
        let (folders, images): (Vec<_>, Vec<_>) = dropped
            .into_iter()
            .partition(|path| path.is_dir() || archives::supported_archive(path));
        let dropped = images;
        if state.files.is_empty() && !dropped.is_empty() {
            state.board = dropped[0].is_dir();
        }
        if !dropped.is_empty() {
            state.workspace.browser = None;
            state.collapsed = false;
        }
        state.open(dropped);
        state.add_canvases(folders, ctx);
        let shortcuts = !state.browser_modal()
            && state.loading.is_none()
            && state.frames.is_none()
            && !state.manager.modal()
            && state.pending.is_none()
            && state.wallpaper.is_none()
            && !state.settings
            && !ctx.wants_keyboard_input();
        let copy = shortcuts
            && ctx.input(|input| {
                input
                    .events
                    .iter()
                    .any(|event| matches!(event, Event::Copy))
            });
        let paste=shortcuts&&ctx.input(|input|input.events.iter().any(|event|matches!(event,Event::Key{key:Key::V,pressed:false,modifiers,..} if modifiers.command)));
        if paste {
            state.clipboard_action(ctx, true)
        }
        if shortcuts {
            let keys = ctx.input(|input| {
                input
                    .events
                    .iter()
                    .filter_map(|event| {
                        if let Event::Key {
                            key,
                            modifiers,
                            pressed: true,
                            ..
                        } = event
                        {
                            Some(options::chord(*key, *modifiers))
                        } else {
                            None
                        }
                    })
                    .collect::<Vec<_>>()
            });
            for shortcut in keys {
                if shortcut == "Escape" && state.workspace.arranging() {
                    state.toggle_arrange();
                } else if shortcut == "Escape" && state.updates.open {
                    state.updates.open = false;
                } else if shortcut == "Escape" && state.reading.context.is_some() {
                    state.reading.context = None;
                } else if shortcut == "Escape" && state.manager.selection.active {
                    state.clear_selection()
                } else if shortcut == "Escape" {
                    if state.guide || state.about {
                        state.guide = false;
                        state.about = false
                    } else if !state.board && state.camera.is_some() {
                        state.toggle_view()
                    } else if state.full {
                        state.command("Full screen", ctx)
                    } else if state.board {
                        state.toggle_view()
                    } else {
                        state.info = false;
                        state.join = false
                    }
                } else if let Some(cmd) = state.opts.keys.get(&shortcut).cloned() {
                    state.command(&cmd, ctx)
                } else if !state.hide_files
                    && matches!(
                        shortcut.as_str(),
                        "Shift+Down" | "Shift+Up" | "Ctrl+Shift+Down" | "Ctrl+Shift+Up"
                    )
                {
                    state
                        .extend_selection(shortcut.ends_with("Down"), shortcut.starts_with("Ctrl"));
                }
            }
        } else if state.settings && ctx.input(|input| input.key_pressed(Key::Escape)) {
            state.settings = false
        }
        let bars = !(state.full && state.opts.hide_bars);
        if bars {
            state.menu(ctx)
        }
        let file_count = state.files.len();
        if std::mem::take(&mut state.refresh_textures) {
            cache.refresh();
        }
        if bars {
            TopBottomPanel::bottom("status").show(ctx, |ui| {
                ui.horizontal(|ui| {
                    if let Some(path) = state.current().filter(|_| !state.waiting) {
                        ui.strong(format!("{} / {file_count}", state.index + 1));
                        // The status bar must not keep an off-screen image resident.
                        let size = state
                            .status_size
                            .filter(|(index, _)| *index == state.index)
                            .map(|(_, size)| size);
                        let dimensions = match size {
                            Some(size) => format!("{} × {} px", size.x, size.y),
                            None => match if state.board {
                                cache.list_thumbnail(&path)
                            } else {
                                cache.get(&path, false)
                            } {
                                Some(Ok((_, size, _))) => {
                                    state.status_size = Some((state.index, size));
                                    format!("{} × {} px", size.x, size.y)
                                }
                                Some(Err(_)) => "—".into(),
                                None => "…".into(),
                            },
                        };
                        ui.label(dimensions)
                            .on_hover_text(local("Image width × height"));
                        if state.file_size.as_ref().map(|(index, _)| *index) != Some(state.index) {
                            let size = path
                                .metadata()
                                .map(|metadata| format_file_size(metadata.len()))
                                .unwrap_or_else(|_| "—".into());
                            state.file_size = Some((state.index, size));
                        }
                        if let Some((_, size)) = &state.file_size {
                            ui.label(size).on_hover_text(local("File size"));
                        }
                        ui.separator();
                        ui.label(format!("{:.0}%", state.zoom * 100.));
                        if state.message.is_empty() {
                            ui.add(Label::new(name(&path)).truncate())
                                .on_hover_text(path.display().to_string());
                            if ui.available_width() > 230. {
                                ui.weak(local("Drag to pan    Ctrl-drag to move a file"));
                            }
                        }
                    }
                    if !state.message.is_empty() {
                        if ui
                            .small_button("×")
                            .on_hover_text(local("Dismiss message"))
                            .clicked()
                        {
                            state.message.clear()
                        }
                        ui.add(Label::new(&state.message).truncate())
                            .on_hover_text(&state.message);
                    }
                });
            });
        }
        state.options_dialog(ctx);
        state.help_windows(ctx);
        state.updates.show(ctx, &mut state.opts);
        state.wallpaper_dialog(ctx, cache);
        if !state.hide_files {
            SidePanel::left("files")
                .default_width(216.)
                .width_range(145.0..=410.)
                .show(ctx, |ui| state.file_panel(ui, cache));
        }
        if state.info {
            SidePanel::right("info")
                .default_width(370.)
                .show(ctx, |panel| state.details(panel));
        }
        if state.join {
            SidePanel::right("montage")
                .width_range(290.0..=850.0)
                .default_width(390.)
                .show(ctx, |panel| state.montage(panel, cache));
        }
        let bg = if state.opts.custom {
            Color32::from_rgb(
                state.opts.background[0],
                state.opts.background[1],
                state.opts.background[2],
            )
        } else {
            if ctx.style().visuals.dark_mode {
                Color32::from_rgb(17, 19, 23)
            } else {
                Color32::from_gray(237)
            }
        };
        let (adjusting_columns, progress_rect) = CentralPanel::default()
            .frame(Frame::NONE.fill(bg))
            .show(ctx, |ui| self.tabs.panes(ui, ctx, state, cache))
            .inner;
        state.image_context(ctx);
        state.performance.show(ctx, cache);
        state.results(ctx, cache);
        if copy
            && !ctx.output(|output| {
                output
                    .commands
                    .iter()
                    .any(|command| matches!(command, OutputCommand::CopyText(_)))
            })
        {
            state.clipboard_action(ctx, false)
        }
        state.confirm_drop(ctx);
        state.manage(ctx);
        if let Some(browser) = state.workspace.browser.as_mut() {
            browser.manage(ctx);
            browser.confirm_drop(ctx);
        }
        state.frame_dialog(ctx);
        if state.saving.is_none() && !state.archives.is_empty() {
            state.archives.retain(|directory| {
                state.folder.as_deref() == Some(directory.path())
                    || state.editor.uses_directory(directory.path())
                    || state
                        .files
                        .iter()
                        .any(|path| path.starts_with(directory.path()))
            });
        }
        state.opts.hide_files = state.hide_files;
        if !adjusting_columns {
            state.persist();
        }
        if std::mem::take(&mut state.folder_load.changed) {
            state.minimap.invalidate();
            cache.cancel_pending();
            ctx.request_repaint();
        }
        state
            .folder_load
            .badge(ctx, progress_rect, cache.missing_count());
        if state.folder_load.active() {
            ctx.request_repaint_after(std::time::Duration::from_millis(16));
        }
        cache.finish(state.board.then_some(&state.canvas_cache));
    }
}
#[cfg(test)]
mod navigation {
    #[test]
    fn image_drag_pans_at_any_zoom_in_both_views() {
        let mut state = canvas();
        state.toggle_view();
        let image = pos2(300., 200.);
        let row = pos2(60., 80.);
        state.sources = vec![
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
            state.board = board;
            for zoom in [0.5, 1., 2.] {
                state.zoom = zoom;
                for join in [false, true] {
                    state.join = join;
                    assert!(state.file_drag_at(image, false).is_none());
                    assert!(state.file_drag_at(pos2(500., 500.), false).is_none());
                    assert_eq!(state.file_drag_at(image, true), Some((image, 0)));
                    assert_eq!(state.file_drag_at(row, false), Some((row, 0)));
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
    #[test]
    fn half_page_navigation() {
        let mut state = canvas();
        let context = Context::default();
        state.command("Fit half of wide pages", &context);
        state.go(1);
        assert_eq!(state.fit, 1);
        let saved = serde_json::to_string(&state.opts).unwrap();
        let restored: options::Options = serde_json::from_str(&saved).unwrap();
        assert_eq!(restored.initial_fit(), 1);
        for direction in [-1., 1.] {
            let shift = direction * 500.;
            let end = scroll_horizontal(0., -direction * 1500., 500., shift);
            assert_eq!(end + shift, -shift);
            assert_eq!(scroll_horizontal(end, direction * 1500., 500., shift), 0.);
        }
        state.command("Fit height", &context);
        assert!(!state.opts.half_width);
    }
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
    fn hidden_controls_wake_on_mouse_motion() {
        let mut state = canvas();
        state.opts.controls_delay = 3;
        let context = Context::default();
        for (time, events, expected) in [
            (0., vec![], true),
            (3.1, vec![], false),
            (4., vec![Event::PointerMoved(pos2(24., 36.))], true),
            (7.2, vec![], false),
        ] {
            let _ = context.run(
                RawInput {
                    time: Some(time),
                    events,
                    ..Default::default()
                },
                |ctx| assert_eq!(state.controls_visible(ctx), expected),
            );
        }
        state.opts.controls_delay = 0;
        assert!(state.controls_visible(&context));
    }
    #[test]
    fn canvas_range_toggle_preserves_position() {
        let mut state = canvas();
        let pan = state.pan;
        state.canvas_select(1, Modifiers::NONE);
        state.canvas_select(3, Modifiers::SHIFT);
        assert_eq!(state.selected_paths(), state.files[1..]);
        state.canvas_select(2, Modifiers::CTRL);
        assert_eq!(
            state.selected_paths(),
            vec![state.files[1].clone(), state.files[3].clone()]
        );
        assert_eq!(state.pan, pan);
        state.canvas_select(0, Modifiers::NONE);
        assert_eq!(state.selected_paths(), state.files[..1]);
    }
    #[test]
    fn return_restores_camera() {
        let mut state = canvas();
        let pan = state.pan;
        state.toggle_view();
        assert!(!state.board);
        state.double_click(Vec2::ZERO);
        assert!(state.board);
        assert_eq!(state.pan, pan);
        assert_eq!(state.zoom, 1.5);
    }
    #[test]
    fn selecting_files_centers_the_camera() {
        let mut state = canvas();
        state.select(3);
        assert_eq!(state.pan, vec2(-195., -195.));
        state.toggle_view();
        state.select(0);
        state.toggle_view();
        assert_eq!(state.pan, vec2(195., 195.));
    }
    #[test]
    fn zoom_at_cursor_and_fit() {
        let mut state = canvas();
        state.zoom_click = true;
        state.toggle_view();
        let pos = vec2(43., -15.);
        state.double_click(pos);
        assert_eq!(state.pan, -pos);
        assert_eq!(state.zoom, 2.);
        state.double_click(pos);
        assert_eq!(state.pan, Vec2::ZERO);
        assert_eq!(state.zoom, 1.);
        assert!(!state.board);
        state.toggle_view();
        assert!(state.board);
    }
}
