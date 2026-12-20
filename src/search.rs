use super::*;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Arc,
};
struct Print {
    hash: u64,
    size: (u32, u32),
    edges: u64,
    colors: Vec<u8>,
}
impl Print {
    fn load(path: &Path) -> Result<Self> {
        let im = decode_file(path)?.into_rgba8();
        let mut hasher = DefaultHasher::new();
        im.as_raw().hash(&mut hasher);
        let tiny = image::imageops::thumbnail(&im, 9, 8);
        let mut edges = 0;
        for row in tiny.rows() {
            let mut prev = None;
            for px in row {
                let luminance = (px[0] as i32 * 3 + px[1] as i32 * 6 + px[2] as i32) * px[3] as i32;
                if let Some(previous) = prev {
                    edges = (edges << 1) | u64::from(previous > luminance)
                }
                prev = Some(luminance);
            }
        }
        Ok(Self {
            hash: hasher.finish(),
            size: im.dimensions(),
            edges,
            colors: tiny.into_raw(),
        })
    }
    fn distance(&self, other: &Self) -> f32 {
        let color = self
            .colors
            .iter()
            .zip(&other.colors)
            .map(|(left, right)| left.abs_diff(*right) as f32)
            .sum::<f32>()
            / (self.colors.len() as f32 * 255.);
        let shape = (self.edges ^ other.edges).count_ones() as f32 / 64.;
        0.55 * color + 0.45 * shape
    }
}
type Row = (String, PathBuf);
fn scan(
    files: Vec<PathBuf>,
    target: Option<PathBuf>,
    progress: Arc<AtomicUsize>,
) -> Result<(Vec<Row>, usize)> {
    let reference = target.as_deref().map(Print::load).transpose()?;
    let mut groups = std::collections::HashMap::new();
    let mut ranked = vec![];
    let mut skipped = 0;
    for (index, path) in files.into_iter().enumerate() {
        if Arc::strong_count(&progress) == 1 {
            return Ok((vec![], skipped));
        }
        progress.store(index + 1, Ordering::Relaxed);
        if Some(&path) == target.as_ref() {
            continue;
        }
        let Ok(fp) = Print::load(&path) else {
            skipped += 1;
            continue;
        };
        if let Some(base) = &reference {
            ranked.push((base.distance(&fp), path))
        } else {
            groups
                .entry((fp.size, fp.hash))
                .or_insert_with(Vec::new)
                .push(path)
        }
    }
    let mut rows = vec![];
    if reference.is_some() {
        ranked.sort_by(|left, right| left.0.total_cmp(&right.0));
        for (distance, path) in ranked
            .into_iter()
            .filter(|(distance, _)| *distance <= 0.26)
            .take(100)
        {
            rows.push((format!("{:.1}% match", 100. - 100. * distance), path))
        }
    } else {
        let mut sets: Vec<_> = groups
            .into_values()
            .filter(|group| group.len() > 1)
            .collect();
        sets.sort_by(|left, right| left[0].cmp(&right[0]));
        for (index, set) in sets.into_iter().enumerate() {
            let base = decode_file(&set[0])?.into_rgba8();
            let mut verified = vec![set[0].clone()];
            for path in set.into_iter().skip(1) {
                if Arc::strong_count(&progress) == 1 {
                    return Ok((vec![], skipped));
                }
                if decode_file(&path)?.into_rgba8() == base {
                    verified.push(path)
                }
            }
            if verified.len() > 1 {
                for path in verified {
                    rows.push((format!("Group {}", index + 1), path))
                }
            }
        }
    }
    Ok((rows, skipped))
}

#[test]
fn duplicates_and_resized_matches() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let paths = ["original.png", "copy.png", "small.png", "other.png"]
        .map(|filename| dir.path().join(filename));
    let original = image::RgbaImage::from_fn(90, 80, |column, _| {
        image::Rgba([255 - (column * 2) as u8, 0, 0, 255])
    });
    original.save(&paths[0])?;
    std::fs::copy(&paths[0], &paths[1])?;
    image::imageops::thumbnail(&original, 45, 40).save(&paths[2])?;
    image::RgbaImage::from_pixel(90, 80, image::Rgba([0, 255, 255, 255])).save(&paths[3])?;
    let progress = Arc::new(AtomicUsize::new(0));
    let (duplicates, _) = scan(paths.to_vec(), None, progress.clone())?;
    assert_eq!(
        duplicates.iter().map(|row| &row.1).collect::<Vec<_>>(),
        vec![&paths[0], &paths[1]]
    );
    let (similar, _) = scan(paths.to_vec(), Some(paths[0].clone()), progress.clone())?;
    assert_eq!(
        similar.iter().map(|row| &row.1).collect::<Vec<_>>(),
        vec![&paths[1], &paths[2]]
    );
    Ok(())
}
#[derive(Default)]
pub struct Search {
    open: bool,
    original: Option<PathBuf>,
    skipped: usize,
    title: String,
    rows: Vec<Row>,
    note: String,
    total: usize,
    progress: Arc<AtomicUsize>,
    rx: Option<mpsc::Receiver<Result<(Vec<Row>, usize)>>>,
}
impl Search {
    pub fn reconcile(&mut self, files: &[PathBuf]) {
        if !self.open {
            return;
        }
        let present: std::collections::HashSet<_> = files.iter().collect();
        self.rows.retain(|(_, path)| present.contains(path));
        if self.original.is_none() {
            let mut counts = std::collections::HashMap::new();
            for (group, _) in &self.rows {
                *counts.entry(group.clone()).or_insert(0usize) += 1;
            }
            self.rows.retain(|(group, _)| counts[group] > 1);
        }
        self.note = format!("{} results · {} skipped", self.rows.len(), self.skipped);
    }
}
impl State {
    pub fn find(&mut self, ctx: &Context, similar: bool) {
        self.finish_batches();
        let files = self.files.clone();
        let target = if similar { self.current() } else { None };
        let (tx, rx) = mpsc::channel();
        self.search = Search {
            title: target.as_ref().map_or_else(
                || "Duplicate images".into(),
                |path| format!("Similar to {}", name(path)),
            ),
            original: target.clone(),
            total: files.len(),
            rx: Some(rx),
            open: true,
            ..Default::default()
        };
        let progress = self.search.progress.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(scan(files, target, progress));
            ctx.request_repaint();
        });
    }
    pub fn results(&mut self, ctx: &Context, cache: &mut Cache) {
        let search = &mut self.search;
        if !search.open {
            return;
        }
        if let Some(Ok(result)) = search.rx.as_ref().map(|receiver| receiver.try_recv()) {
            search.rx = None;
            match result {
                Ok((rows, skipped)) => {
                    search.rows = rows;
                    search.skipped = skipped;
                    search.note = format!("{} results · {skipped} skipped", search.rows.len())
                }
                Err(error) => search.note = error.to_string(),
            }
        }
        let mut pick = None;
        let mut remove = None;
        Window::new(&search.title)
            .id(Id::new("search"))
            .open(&mut search.open)
            .default_pos(pos2(230., 85.))
            .default_width(420.)
            .show(ctx, |ui| {
                if let Some(path) = &search.original {
                    ui.strong(local("Original"));
                    if self.files.contains(path) {
                        if let Some(Ok((texture, _, _))) =
                            cache.get(path, false).or_else(|| cache.get(path, true))
                        {
                            let size = texture.size_vec2();
                            let scale = (ui.available_width() / size.x).min(180. / size.y).min(1.);
                            if ui
                                .add(
                                    Image::new(&texture)
                                        .fit_to_exact_size(size * scale)
                                        .sense(Sense::click()),
                                )
                                .clicked()
                            {
                                pick = Some(path.clone());
                            }
                        }
                        ui.label(name(path))
                            .on_hover_text(path.display().to_string());
                    } else {
                        ui.weak(local("Original unavailable"));
                    }
                    ui.separator();
                }
                if search.rx.is_some() {
                    ui.label(format!(
                        "Scanning {} of {}",
                        search.progress.load(Ordering::Relaxed),
                        search.total
                    ));
                    ctx.request_repaint_after(std::time::Duration::from_millis(150));
                    return;
                }
                ui.label(&search.note);
                ScrollArea::vertical().max_height(450.).show_rows(
                    ui,
                    54.,
                    search.rows.len(),
                    |ui, range| {
                        for index in range {
                            let (tag, path) = &search.rows[index];
                            ui.horizontal(|ui| {
                                if let Some(Ok((tex, _, _))) = cache.get(path, true) {
                                    ui.add(Image::new(&tex).max_size(vec2(50., 50.)));
                                }
                                if ui
                                    .add_sized(
                                        [
                                            (ui.available_width()
                                                - if self.archive.is_none() { 72. } else { 0. })
                                            .max(40.),
                                            54.,
                                        ],
                                        Button::new(format!("{tag}   {}", name(path)))
                                            .selected(self.files.get(self.index) == Some(path)),
                                    )
                                    .on_hover_text(path.display().to_string())
                                    .clicked()
                                {
                                    pick = Some(path.clone())
                                }
                                if self.archive.is_none()
                                    && ui.small_button(local("Delete")).clicked()
                                {
                                    remove = Some(path.clone());
                                }
                            });
                        }
                    },
                );
            });
        if !search.open {
            *search = Search::default()
        }
        if let Some(path) = remove {
            self.request_removal(vec![path]);
        }
        if let Some(path) = pick {
            if let Some(index) = self.files.iter().position(|file| *file == path) {
                self.select(index)
            }
        }
    }
}

#[test]
fn deletion_keeps_remaining_groups_open() {
    let mut search = Search {
        open: true,
        ..Default::default()
    };
    search.rows = vec![
        ("one".into(), "copy".into()),
        ("one".into(), "original".into()),
        ("two".into(), "first".into()),
        ("two".into(), "second".into()),
    ];
    search.reconcile(&["original".into(), "first".into(), "second".into()]);
    assert!(search.open);
    assert_eq!(search.rows.len(), 2);
    search.reconcile(&["original".into(), "first".into()]);
    assert!(search.open && search.rows.is_empty());
}
