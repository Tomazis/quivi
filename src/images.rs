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
pub fn decode_file(p: &Path) -> image::ImageResult<image::DynamicImage> {
    let mut decoder = image::ImageReader::open(p)?
        .with_guessed_format()?
        .into_decoder()?;
    let orientation = decoder.orientation().unwrap_or(Orientation::NoTransforms);
    let mut im = image::DynamicImage::from_decoder(decoder)?;
    im.apply_orientation(orientation);
    Ok(im)
}
pub fn dimensions(p: &Path) -> image::ImageResult<(u32, u32)> {
    let mut d = image::ImageReader::open(p)?
        .with_guessed_format()?
        .into_decoder()?;
    let (w, h) = d.dimensions();
    use Orientation::*;
    Ok(match d.orientation() {
        Ok(Rotate90 | Rotate270 | Rotate90FlipH | Rotate270FlipH) => (h, w),
        _ => (w, h),
    })
}
use eframe::egui::*;
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::{mpsc, Arc, Condvar, Mutex},
    thread,
};
pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;
pub fn supported(p: &Path) -> bool {
    matches!(
        p.extension()
            .and_then(|x| x.to_str())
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
    for n in 0..zip.len() {
        let mut entry = zip.by_index(n)?;
        if let Some(name) = entry.enclosed_name().filter(|x| supported(x)) {
            total += entry.size();
            if total > 4_000_000_000u64 {
                return Err("Choose an archive with less than 4 GB of images.".into());
            }
            let path = dir.path().join(format!(
                "{n}_{}",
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
        self.ranks.get(path).map_or(usize::MAX, |&i| {
            if self.backward {
                i
            } else {
                usize::MAX - 1 - i
            }
        })
    }
}
pub struct Cache {
    wake: Arc<Condvar>,
    entries: HashMap<Key, (Loaded, u64)>,
    queue: Arc<Mutex<Vec<Key>>>,
    busy: HashSet<Key>,
    rx: mpsc::Receiver<(Key, Loaded)>,
    clock: u64,
    requested: Vec<Key>,
}
impl Cache {
    pub fn refresh(&mut self) {
        self.entries.clear();
    }
    pub fn new(ctx: Context) -> Self {
        let (tx, rx) = mpsc::channel();
        let queue = Arc::new(Mutex::new(Vec::<Key>::new()));
        let wake = Arc::new(Condvar::new());
        for _ in 0..3 {
            let ready = wake.clone();
            let q = queue.clone();
            let tx = tx.clone();
            let ctx = ctx.clone();
            thread::spawn(move || loop {
                let job = ready
                    .wait_while(q.lock().unwrap(), |jobs| jobs.is_empty())
                    .unwrap()
                    .pop();
                let Some(key) = job else { continue };
                let result = decode_file(&key.0)
                    .map(|im| {
                        let size = vec2(im.width() as f32, im.height() as f32);
                        let max = if key.1 {
                            320
                        } else {
                            ctx.input(|i| i.max_texture_side.min(8192) as u32)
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
                    .map_err(|e| e.to_string());
                if tx.send((key, result)).is_err() {
                    break;
                }
                ctx.request_repaint();
            });
        }
        Self {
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
        while let Ok((key, value)) = self.rx.try_recv() {
            self.busy.remove(&key);
            // A completed job may already be off screen. Only get() pins a texture.
            self.entries.insert(key, (value, self.clock - 1));
        }
    }
    pub fn get(&mut self, p: &Path, small: bool) -> Option<Loaded> {
        let key = (p.to_owned(), small);
        if let Some((v, t)) = self.entries.get_mut(&key) {
            *t = self.clock;
            return Some(v.clone());
        }
        if self.requested.len() < 64 {
            self.requested.push(key)
        }
        None
    }
    pub fn finish(&mut self, canvas: Option<&CanvasCache>) {
        let mut queue = self.queue.lock().unwrap();
        for k in queue.drain(..) {
            self.busy.remove(&k);
        }
        for k in self.requested.drain(..) {
            if self.busy.insert(k.clone()) {
                queue.push(k)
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
        items.sort_by_cached_key(|((p, _), (_, t))| {
            (
                *t != self.clock,
                canvas.map_or(0, |c| c.priority(p)),
                std::cmp::Reverse(*t),
            )
        });
        let mut kept = HashSet::new();
        for ((path, _), (v, t)) in items {
            let size = v.as_ref().map_or(0, |(tex, _)| tex.byte_size());
            let over_limit = canvas.is_some_and(|c| kept.len() >= c.limit && !kept.contains(path));
            if *t != self.clock && (over_limit || bytes + size > 512 * 1024 * 1024) {
                *t = 0;
                continue;
            }
            if canvas.is_some() {
                kept.insert(path);
            }
            bytes += size;
        }
        self.entries.retain(|_, (_, t)| *t != 0);
    }
}

#[cfg(test)]
mod canvas_tests {
    use super::*;
    fn fixture() -> (Cache, CanvasCache) {
        let mut cache = Cache {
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
        for (i, p) in ["z.png", "m.png", "b.png", "a.png"].into_iter().enumerate() {
            canvas.ranks.insert(p.into(), i);
            let tex = ctx.load_texture(
                p,
                ColorImage::new([2, 2], Color32::WHITE),
                TextureOptions::LINEAR,
            );
            cache
                .entries
                .insert((p.into(), true), (Ok((tex, Vec2::splat(2.))), 5 - i as u64));
        }
        (cache, canvas)
    }
    #[test]
    fn forward_evicts_first_in_sort_order_and_counts_file_once() {
        let (mut c, mut policy) = fixture();
        let other = c.entries[&("a.png".into(), true)].clone();
        c.entries.insert(("a.png".into(), false), other);
        policy.pan(vec2(0., -15.));
        c.trim(Some(&policy));
        assert_eq!(c.entries.len(), 3);
        assert!(c.entries.keys().all(|(p, _)| policy.ranks[p] >= 2));
    }
    #[test]
    fn backward_evicts_last_and_protects_visible_images() {
        let (mut c, mut policy) = fixture();
        policy.pan(vec2(16., 0.));
        policy.pan(Vec2::ZERO);
        c.get(Path::new("a.png"), true);
        c.trim(Some(&policy));
        assert_eq!(c.entries.len(), 2);
        assert!(c.entries.contains_key(&("z.png".into(), true)));
        assert!(c.entries.contains_key(&("a.png".into(), true)));
        policy.limit = 1;
        c.get(Path::new("z.png"), true);
        c.trim(Some(&policy));
        assert_eq!(c.entries.len(), 2);
        c.begin();
        c.get(Path::new("z.png"), true);
        c.trim(Some(&policy));
        assert_eq!(c.entries.len(), 1);
    }
}
