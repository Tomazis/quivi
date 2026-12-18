use ::image::{metadata::Orientation, ImageDecoder};
#[test]
fn jpeg_aliases_and_webp() -> Result<()> {
    let dir = tempfile::tempdir()?;
    for ext in ["jif", "jfif", "jpe", "webp"] {
        let path = dir.path().join(format!("sample.{ext}"));
        let format = if ext == "webp" {
            image::ImageFormat::WebP
        } else {
            image::ImageFormat::Jpeg
        };
        image::RgbImage::new(8, 4).save_with_format(&path, format)?;
        assert!(supported(&path));
        assert_eq!(dimensions(&path)?, (8, 4));
        assert_eq!(decode_file(&path)?.width(), 8);
    }
    Ok(())
}
pub fn decode_file(path: &Path) -> image::ImageResult<image::DynamicImage> {
    let mut decoder = image::ImageReader::open(path)?
        .with_guessed_format()?
        .into_decoder()?;
    let orientation = decoder.orientation().unwrap_or(Orientation::NoTransforms);
    let mut im = image::DynamicImage::from_decoder(decoder)?;
    im.apply_orientation(orientation);
    Ok(im)
}
pub fn dimensions(path: &Path) -> image::ImageResult<(u32, u32)> {
    let mut decoder = image::ImageReader::open(path)?
        .with_guessed_format()?
        .into_decoder()?;
    let (width, height) = decoder.dimensions();
    use Orientation::*;
    Ok(match decoder.orientation() {
        Ok(Rotate90 | Rotate270 | Rotate90FlipH | Rotate270FlipH) => (height, width),
        _ => (width, height),
    })
}
use eframe::egui::*;
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::{mpsc, Arc, Condvar, Mutex},
    thread,
};
pub type Result<Output> = std::result::Result<Output, Box<dyn std::error::Error + Send + Sync>>;
pub fn supported(path: &Path) -> bool {
    matches!(
        path.extension()
            .and_then(|extension| extension.to_str())
            .unwrap_or("")
            .to_ascii_lowercase()
            .as_str(),
        "jif"
            | "jfif"
            | "jfi"
            | "jpe"
            | "apng"
            | "dib"
            | "pnm"
            | "ppm"
            | "pgm"
            | "pbm"
            | "pam"
            | "hdr"
            | "dds"
            | "ff"
            | "farbfeld"
            | "png"
            | "jpg"
            | "jpeg"
            | "gif"
            | "webp"
            | "bmp"
            | "tif"
            | "tiff"
            | "ico"
            | "tga"
    )
}
pub fn extract(path: &Path) -> Result<tempfile::TempDir> {
    let dir = tempfile::tempdir()?;
    let mut zip = zip::ZipArchive::new(std::fs::File::open(path)?)?;
    let mut total = 0;
    for entry_index in 0..zip.len() {
        let mut entry = zip.by_index(entry_index)?;
        if let Some(name) = entry.enclosed_name().filter(|path| supported(path)) {
            total += entry.size();
            if total > 4_000_000_000u64 {
                return Err("Choose an archive with less than 4 GB of images.".into());
            }
            let path = dir.path().join(format!(
                "{entry_index}_{}",
                name.file_name().unwrap().to_string_lossy()
            ));
            std::io::copy(&mut entry, &mut std::fs::File::create(path)?)?;
        }
    }
    Ok(dir)
}
type Key = (PathBuf, bool);
type Loaded = std::result::Result<(TextureHandle, Vec2), String>;
pub struct CanvasCache {
    pub limit: usize,
    pub backward: bool,
    pub ranks: HashMap<PathBuf, usize>,
}
impl Default for CanvasCache {
    fn default() -> Self {
        Self {
            limit: 256,
            backward: false,
            ranks: HashMap::new(),
        }
    }
}
impl CanvasCache {
    pub fn pan(&mut self, delta: Vec2) {
        // Dragging content up or left advances through the grid.
        let movement = if delta.y.abs() >= delta.x.abs() {
            delta.y
        } else {
            delta.x
        };
        if movement != 0. {
            self.backward = movement > 0.;
        }
    }
    fn priority(&self, path: &Path) -> usize {
        self.ranks.get(path).map_or(usize::MAX, |&index| {
            if self.backward {
                index
            } else {
                usize::MAX - 1 - index
            }
        })
    }
}
use std::sync::atomic::{AtomicU64, Ordering};
pub struct Cache {
    generation: Arc<AtomicU64>,
    missing: HashSet<PathBuf>,
    wake: Arc<Condvar>,
    entries: HashMap<Key, (Loaded, u64)>,
    queue: Arc<Mutex<Vec<(u64, Key)>>>,
    busy: HashSet<Key>,
    rx: mpsc::Receiver<(u64, Key, Loaded)>,
    clock: u64,
    requested: Vec<Key>,
}
impl Cache {
    pub fn refresh(&mut self) {
        self.entries.clear();
    }
    pub fn new(ctx: Context) -> Self {
        let (tx, rx) = mpsc::channel();
        let generation = Arc::new(AtomicU64::new(0));
        let queue = Arc::new(Mutex::new(Vec::<(u64, Key)>::new()));
        let wake = Arc::new(Condvar::new());
        for _ in 0..3 {
            let ready = wake.clone();
            let current = generation.clone();
            let worker_queue = queue.clone();
            let tx = tx.clone();
            let ctx = ctx.clone();
            thread::spawn(move || loop {
                let job = ready
                    .wait_while(worker_queue.lock().unwrap(), |jobs| jobs.is_empty())
                    .unwrap()
                    .pop();
                let Some((ticket, key)) = job else { continue };
                if ticket != current.load(Ordering::Relaxed) {
                    continue;
                }
                let decoded = decode_file(&key.0);
                if ticket != current.load(Ordering::Relaxed) {
                    continue;
                }
                let result = decoded
                    .map(|im| {
                        let size = vec2(im.width() as f32, im.height() as f32);
                        let max = if key.1 {
                            320
                        } else {
                            ctx.input(|input| input.max_texture_side.min(8192) as u32)
                        };
                        let im = if im.width().max(im.height()) > max {
                            im.thumbnail(max, max)
                        } else {
                            im
                        };
                        let pixels = im.into_rgba8();
                        let img = ColorImage::from_rgba_unmultiplied(
                            [pixels.width() as _, pixels.height() as _],
                            &pixels,
                        );
                        (ctx.load_texture("photo", img, TextureOptions::LINEAR), size)
                    })
                    .map_err(|error| error.to_string());
                if tx.send((ticket, key, result)).is_err() {
                    break;
                }
                ctx.request_repaint();
            });
        }
        Self {
            generation,
            missing: Default::default(),
            wake,
            queue,
            rx,
            entries: HashMap::new(),
            busy: HashSet::new(),
            clock: 0,
            requested: vec![],
        }
    }
    pub fn begin(&mut self) {
        self.clock += 1;
        self.missing.clear();
        while let Ok((ticket, key, value)) = self.rx.try_recv() {
            if ticket != self.generation.load(Ordering::Relaxed) {
                continue;
            }
            self.busy.remove(&key);
            // A completed job may already be off screen. Only get() pins a texture.
            self.entries.insert(key, (value, self.clock - 1));
        }
    }
    pub fn get(&mut self, path: &Path, small: bool) -> Option<Loaded> {
        let key = (path.to_owned(), small);
        if let Some((loaded, last_used)) = self.entries.get_mut(&key) {
            *last_used = self.clock;
            return Some(loaded.clone());
        }
        self.missing.insert(path.to_owned());
        if self.requested.len() < 64 {
            self.requested.push(key)
        }
        None
    }
    pub fn cancel_pending(&mut self) {
        self.generation.fetch_add(1, Ordering::Relaxed);
        self.queue.lock().unwrap().clear();
        self.busy.clear();
        self.requested.clear();
    }
    pub fn missing_count(&self) -> usize {
        self.missing.len()
    }
    pub fn finish(&mut self, canvas: Option<&CanvasCache>) {
        let mut queue = self.queue.lock().unwrap();
        for (_, key) in queue.drain(..) {
            self.busy.remove(&key);
        }
        for key in self.requested.drain(..) {
            if self.busy.insert(key.clone()) {
                queue.push((self.generation.load(Ordering::Relaxed), key))
            }
        }
        queue.reverse();
        drop(queue);
        self.wake.notify_all();
        self.trim(canvas);
    }
    fn trim(&mut self, canvas: Option<&CanvasCache>) {
        let mut bytes = 0;
        let mut items = self.entries.iter_mut().collect::<Vec<_>>();
        // Keep visible textures first, then the end of the sorted list we are approaching.
        items.sort_by_cached_key(|((path, _), (_, last_used))| {
            (
                *last_used != self.clock,
                canvas.map_or(0, |policy| policy.priority(path)),
                std::cmp::Reverse(*last_used),
            )
        });
        let mut kept = HashSet::new();
        for ((path, _), (loaded, last_used)) in items {
            let size = loaded.as_ref().map_or(0, |(tex, _)| tex.byte_size());
            let over_limit =
                canvas.is_some_and(|policy| kept.len() >= policy.limit && !kept.contains(path));
            if *last_used != self.clock && (over_limit || bytes + size > 512 * 1024 * 1024) {
                *last_used = 0;
                continue;
            }
            if canvas.is_some() {
                kept.insert(path);
            }
            bytes += size;
        }
        self.entries.retain(|_, (_, last_used)| *last_used != 0);
    }
}

#[cfg(test)]
mod canvas_tests {
    use super::*;
    #[test]
    fn old_decode_results_do_not_repopulate_the_cache() {
        let (mut cache, _) = fixture();
        let (sender, receiver) = mpsc::channel();
        cache.rx = receiver;
        let key = (PathBuf::from("obsolete.png"), true);
        cache.get(&key.0, true);
        cache.get(&key.0, false);
        assert_eq!(cache.missing_count(), 1);
        cache.finish(None);
        assert!(!cache.queue.lock().unwrap().is_empty());
        cache.cancel_pending();
        assert!(cache.queue.lock().unwrap().is_empty());
        sender
            .send((0, key.clone(), Err("Old folder".into())))
            .unwrap();
        cache.begin();
        assert!(!cache.entries.contains_key(&key));
        assert_eq!(cache.missing_count(), 0);
    }
    fn fixture() -> (Cache, CanvasCache) {
        let mut cache = Cache {
            generation: Default::default(),
            missing: Default::default(),
            wake: Default::default(),
            entries: HashMap::new(),
            queue: Default::default(),
            busy: Default::default(),
            rx: mpsc::channel().1,
            clock: 8,
            requested: vec![],
        };
        let mut canvas = CanvasCache {
            limit: 2,
            ..Default::default()
        };
        let ctx = Context::default();
        for (index, path) in ["z.png", "m.png", "b.png", "a.png"].into_iter().enumerate() {
            canvas.ranks.insert(path.into(), index);
            let tex = ctx.load_texture(
                path,
                ColorImage::new([2, 2], Color32::WHITE),
                TextureOptions::LINEAR,
            );
            cache.entries.insert(
                (path.into(), true),
                (Ok((tex, Vec2::splat(2.))), 5 - index as u64),
            );
        }
        (cache, canvas)
    }
    #[test]
    fn forward_evicts_first_in_sort_order_and_counts_file_once() {
        let (mut cache, mut policy) = fixture();
        let other = cache.entries[&("a.png".into(), true)].clone();
        cache.entries.insert(("a.png".into(), false), other);
        policy.pan(vec2(0., -15.));
        cache.trim(Some(&policy));
        assert_eq!(cache.entries.len(), 3);
        assert!(cache
            .entries
            .keys()
            .all(|(path, _)| policy.ranks[path] >= 2));
    }
    #[test]
    fn backward_evicts_last_and_protects_visible_images() {
        let (mut cache, mut policy) = fixture();
        policy.pan(vec2(16., 0.));
        policy.pan(Vec2::ZERO);
        cache.get(Path::new("a.png"), true);
        cache.trim(Some(&policy));
        assert_eq!(cache.entries.len(), 2);
        assert!(cache.entries.contains_key(&("z.png".into(), true)));
        assert!(cache.entries.contains_key(&("a.png".into(), true)));
        policy.limit = 1;
        cache.get(Path::new("z.png"), true);
        cache.trim(Some(&policy));
        assert_eq!(cache.entries.len(), 2);
        cache.begin();
        cache.get(Path::new("z.png"), true);
        cache.trim(Some(&policy));
        assert_eq!(cache.entries.len(), 1);
    }
}
