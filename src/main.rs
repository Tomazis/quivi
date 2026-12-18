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
                s.spacing.button_padding = vec2(10., 6.);
                s.visuals.selection.bg_fill = Color32::from_rgb(34, 99, 125)
            });
            let mut app = Viewer {
                cache: Cache::new(ctx.clone()),
                state: State::default(),
            };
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
impl State {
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
            self.message = "Не найдено изображений".into();
            return;
        }
        self.index = paths
            .iter()
            .position(|p| p.file_name() == first.file_name())
            .unwrap_or(0);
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
        ui.heading("Метаданные");
        ui.label(name(&p));
        ui.weak(&self.meta.dimensions);
        ui.horizontal_wrapped(|u| {
            for (i, s) in ["Сводка", "Исходные", "Узлы"].iter().enumerate() {
                u.selectable_value(&mut self.tab, i, *s);
            }
        });
        let m = &self.meta;
        if !m.workflow.is_empty() && ui.button("Сохранить workflow.json").clicked() {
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
                    ("Параметры", &m.summary),
                ],
            } {
                if s.is_empty() {
                    continue;
                }
                ui.separator();
                ui.horizontal(|ui| {
                    ui.strong(title);
                    if ui.small_button("Копировать").clicked() {
                        ui.ctx().copy_text(s.clone())
                    }
                });
                ui.add(Label::new(s.as_str()).wrap().selectable(true));
            }
        });
    }
    fn montage(&mut self, ui: &mut Ui, cache: &mut Cache) {
        ui.heading(format!("Склейка · {}", self.list.len()));
        ui.horizontal(|u| {
            u.selectable_value(&mut self.horizontal, false, "Вертикально");
            u.selectable_value(&mut self.horizontal, true, "Горизонтально");
        });
        ui.horizontal(|ui| {
            if ui.button("+ Файлы").clicked() {
                for f in FileDialog::new()
                    .pick_files()
                    .unwrap_or_default()
                    .into_iter()
                    .filter(|p| supported(p))
                {
                    self.add(f)
                }
            }
            if ui.button("Все").clicked() {
                for p in self.files.clone() {
                    self.add(p)
                }
            }
            if ui.button("Очистить").clicked() {
                self.list.clear()
            }
        });
        if ui
            .add_enabled(
                self.list.len() > 1 && self.saving.is_none(),
                Button::new("Сохранить PNG"),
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
                    self.message = "Выберите другое имя".into();
                    return;
                }
                let (tx, rx) = mpsc::channel();
                self.saving = Some(rx);
                self.message = "Сохранение…".into();
                let ctx = ui.ctx().clone();
                std::thread::spawn(move || {
                    let _ = tx.send(
                        stitch(&paths, vertical, &f)
                            .map_or_else(|e| e.to_string(), |_| format!("Готово: {}", f.display())),
                    );
                    ctx.request_repaint();
                });
            }
        }
        ui.weak("Тяните за имя, чтобы изменить порядок");
        let mut remove = None;
        let mut target = None;
        ScrollArea::vertical().show(ui, |ui| {
            for (i, p) in self.list.iter().enumerate() {
                ui.horizontal(|u| {
                    if u.small_button("×").clicked() {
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
            if s.full {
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
                if ui.button("Открыть").clicked() || ctx.input(|i| i.modifiers.ctrl) && key(Key::O)
                {
                    s.open(FileDialog::new().pick_files().unwrap_or_default())
                }
                if ui.button("Папка").clicked() {
                    if let Some(p) = FileDialog::new().pick_folder() {
                        s.open(vec![p])
                    }
                }
                ui.separator();
                prev |= ui.button("◀").clicked();
                next |= ui.button("▶").clicked();
                toggle |= ui.selectable_label(s.board, "Холст  C").clicked();
                if ui.button("Вписать").clicked() || key(Key::Num0) {
                    s.reset()
                }
                ui.toggle_value(&mut s.info, "Метаданные  M");
                ui.toggle_value(&mut s.join, "Склейка");
                if ui.button("+ В склейку").clicked() || key(Key::A) {
                    if let Some(p) = s.current() {
                        s.add(p)
                    }
                }
                if let Some(p) = s.current() {
                    let r = ui
                        .add(Button::new("↗ Файл").sense(Sense::drag()))
                        .on_hover_text("Перетащите в Проводник или другую программу");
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
                fullscreen |= ui.button("F11").clicked();
            });
            ui.add_space(4.);
        });
        if fullscreen {
            s.full = !s.full;
            ctx.send_viewport_cmd(ViewportCommand::Fullscreen(s.full))
        }
        if toggle {
            s.board = !s.board;
            s.reset()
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
                    if ui.small_button("×").clicked() {
                        s.message.clear()
                    }
                    ui.label(&s.message);
                } else if let Some(p) = s.current() {
                    ui.strong(format!("{} / {n}", s.index + 1));
                    ui.label(name(&p));
                    ui.separator();
                    ui.weak(format!(
                        "{:.0}%    Колесо — масштаб    ЛКМ — перемещение    A — добавить",
                        s.zoom * 100.
                    ));
                }
            });
        });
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
                        "Перетащите изображения, папку или ZIP",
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
                    s.index = i;
                    if r.double_clicked() {
                        s.board = false;
                        s.reset()
                    }
                } else if !s.board {
                    if r.double_clicked() {
                        s.reset()
                    }
                    for i in [(s.index + 1) % n, (s.index + n - 1) % n] {
                        cache.get(&s.files[i], false);
                    }
                }
            });
        cache.finish();
    }
}
