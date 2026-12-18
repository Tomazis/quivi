use ::image::{metadata::Orientation, ImageDecoder};
pub fn decode_file(p: &Path) -> image::ImageResult<image::DynamicImage> {
    let mut decoder = image::ImageReader::open(p)?.into_decoder()?;
    let orientation = decoder.orientation().unwrap_or(Orientation::NoTransforms);
    let mut im = image::DynamicImage::from_decoder(decoder)?;
    im.apply_orientation(orientation);
    Ok(im)
}
pub fn dimensions(p: &Path) -> image::ImageResult<(u32, u32)> {
    let mut d = image::ImageReader::open(p)?.into_decoder()?;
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
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "tif" | "tiff" | "ico" | "tga"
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
            self.entries.insert(key, (value, self.clock));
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
    pub fn finish(&mut self) {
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
        let mut bytes = 0;
        let mut items = self.entries.iter_mut().collect::<Vec<_>>();
        items.sort_by_key(|(_, (_, t))| std::cmp::Reverse(*t));
        for (_, (v, t)) in items {
            if let Ok((tex, _)) = v {
                bytes += tex.byte_size()
            }
            if bytes > 512 * 1024 * 1024 && *t < self.clock {
                *t = 0
            }
        }
        self.entries.retain(|_, (_, t)| *t != 0);
    }
}
