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
    fn load(p: &Path) -> Result<Self> {
        let im = decode_file(p)?.into_rgba8();
        let mut h = DefaultHasher::new();
        im.as_raw().hash(&mut h);
        let tiny = image::imageops::thumbnail(&im, 9, 8);
        let mut edges = 0;
        for row in tiny.rows() {
            let mut prev = None;
            for px in row {
                let y = (px[0] as i32 * 3 + px[1] as i32 * 6 + px[2] as i32) * px[3] as i32;
                if let Some(x) = prev {
                    edges = (edges << 1) | u64::from(x > y)
                }
                prev = Some(y);
            }
        }
        Ok(Self {
            hash: h.finish(),
            size: im.dimensions(),
            edges,
            colors: tiny.into_raw(),
        })
    }
    fn distance(&self, b: &Self) -> f32 {
        let color = self
            .colors
            .iter()
            .zip(&b.colors)
            .map(|(x, y)| x.abs_diff(*y) as f32)
            .sum::<f32>()
            / (self.colors.len() as f32 * 255.);
        let shape = (self.edges ^ b.edges).count_ones() as f32 / 64.;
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
    for (i, p) in files.into_iter().enumerate() {
        if Arc::strong_count(&progress) == 1 {
            return Ok((vec![], skipped));
        }
        progress.store(i + 1, Ordering::Relaxed);
        if Some(&p) == target.as_ref() {
            continue;
        }
        let Ok(fp) = Print::load(&p) else {
            skipped += 1;
            continue;
        };
        if let Some(base) = &reference {
            ranked.push((base.distance(&fp), p))
        } else {
            groups
                .entry((fp.size, fp.hash))
                .or_insert_with(Vec::new)
                .push(p)
        }
    }
    let mut rows = vec![];
    if reference.is_some() {
        ranked.sort_by(|a, b| a.0.total_cmp(&b.0));
        for (d, p) in ranked.into_iter().filter(|(d, _)| *d <= 0.26).take(100) {
            rows.push((format!("{:.1}% match", 100. - 100. * d), p))
        }
    } else {
        let mut sets: Vec<_> = groups.into_values().filter(|g| g.len() > 1).collect();
        sets.sort_by(|a, b| a[0].cmp(&b[0]));
        for (i, set) in sets.into_iter().enumerate() {
            let base = decode_file(&set[0])?.into_rgba8();
            let mut verified = vec![set[0].clone()];
            for p in set.into_iter().skip(1) {
                if Arc::strong_count(&progress) == 1 {
                    return Ok((vec![], skipped));
                }
                if decode_file(&p)?.into_rgba8() == base {
                    verified.push(p)
                }
            }
            if verified.len() > 1 {
                for p in verified {
                    rows.push((format!("Group {}", i + 1), p))
                }
            }
        }
    }
    Ok((rows, skipped))
}

#[test]
fn duplicates_and_resized_matches() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let paths = ["original.png", "copy.png", "small.png", "other.png"].map(|n| dir.path().join(n));
    let original =
        image::RgbaImage::from_fn(90, 80, |x, _| image::Rgba([255 - (x * 2) as u8, 0, 0, 255]));
    original.save(&paths[0])?;
    std::fs::copy(&paths[0], &paths[1])?;
    image::imageops::thumbnail(&original, 45, 40).save(&paths[2])?;
    image::RgbaImage::from_pixel(90, 80, image::Rgba([0, 255, 255, 255])).save(&paths[3])?;
    let progress = Arc::new(AtomicUsize::new(0));
    let (duplicates, _) = scan(paths.to_vec(), None, progress.clone())?;
    assert_eq!(
        duplicates.iter().map(|r| &r.1).collect::<Vec<_>>(),
        vec![&paths[0], &paths[1]]
    );
    let (similar, _) = scan(paths.to_vec(), Some(paths[0].clone()), progress.clone())?;
    assert_eq!(
        similar.iter().map(|r| &r.1).collect::<Vec<_>>(),
        vec![&paths[1], &paths[2]]
    );
    Ok(())
}
#[derive(Default)]
pub struct Search {
    open: bool,
    title: String,
    rows: Vec<Row>,
    note: String,
    total: usize,
    progress: Arc<AtomicUsize>,
    rx: Option<mpsc::Receiver<Result<(Vec<Row>, usize)>>>,
}
impl State {
    pub fn find(&mut self, ctx: &Context, similar: bool) {
        let files = self.files.clone();
        let target = if similar { self.current() } else { None };
        let (tx, rx) = mpsc::channel();
        self.search = Search {
            title: target.as_ref().map_or_else(
                || "Duplicate images".into(),
                |p| format!("Similar to {}", name(p)),
            ),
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
        let s = &mut self.search;
        if !s.open {
            return;
        }
        if let Some(Ok(result)) = s.rx.as_ref().map(|r| r.try_recv()) {
            s.rx = None;
            match result {
                Ok((rows, n)) => {
                    s.rows = rows;
                    s.note = format!("{} results · {n} skipped", s.rows.len())
                }
                Err(e) => s.note = e.to_string(),
            }
        }
        let mut pick = None;
        Window::new(&s.title)
            .id(Id::new("search"))
            .open(&mut s.open)
            .default_pos(pos2(230., 85.))
            .default_width(345.)
            .show(ctx, |ui| {
                if s.rx.is_some() {
                    ui.label(format!(
                        "Scanning {} of {}",
                        s.progress.load(Ordering::Relaxed),
                        s.total
                    ));
                    ctx.request_repaint_after(std::time::Duration::from_millis(150));
                    return;
                }
                ui.label(&s.note);
                ScrollArea::vertical().max_height(450.).show_rows(
                    ui,
                    54.,
                    s.rows.len(),
                    |ui, range| {
                        for i in range {
                            let (tag, p) = &s.rows[i];
                            ui.horizontal(|ui| {
                                if let Some(Ok((tex, _))) = cache.get(p, true) {
                                    ui.add(Image::new(&tex).max_size(vec2(50., 50.)));
                                }
                                if ui
                                    .add_sized(
                                        [ui.available_width(), 54.],
                                        Button::new(format!("{tag}   {}", name(p)))
                                            .selected(self.files.get(self.index) == Some(p)),
                                    )
                                    .on_hover_text(p.display().to_string())
                                    .clicked()
                                {
                                    pick = Some(p.clone())
                                }
                            });
                        }
                    },
                );
            });
        if !s.open {
            *s = Search::default()
        }
        if let Some(p) = pick {
            if let Some(i) = self.files.iter().position(|f| *f == p) {
                self.select(i)
            }
        }
    }
}
