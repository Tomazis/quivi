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
type Loaded = std::result::Result<(TextureHandle, Vec2, bool), String>;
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
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
type Thumbnail = (TextureHandle, Vec2, bool);
#[derive(Default)]
struct Thumbnails {
    tiles: HashMap<PathBuf, ColorImage>,
    textures: HashMap<PathBuf, (Thumbnail, u64)>,
    bytes: usize,
}
impl Thumbnails {
    fn insert(&mut self, path: PathBuf, thumbnail: Thumbnail, clock: u64) {
        self.bytes += thumbnail.0.byte_size();
        if let Some((old, _)) = self.textures.insert(path, (thumbnail, clock)) {
            self.bytes -= old.0.byte_size();
        }
    }
    fn trim(&mut self, budget: usize) {
        if self.bytes <= budget && self.textures.len() <= 16384 {
            return;
        }
        // Batch eviction avoids walking the entire thumbnail map on every frame.
        let mut oldest = self
            .textures
            .iter()
            .map(|(path, (_, used))| (*used, path.clone()))
            .collect::<Vec<_>>();
        oldest.sort_unstable_by_key(|(used, _)| *used);
        for (_, path) in oldest {
            if self.bytes <= budget * 15 / 16 && self.textures.len() <= 15360 {
                break;
            }
            if let Some((thumbnail, _)) = self.textures.remove(&path) {
                self.tiles.remove(&path);
                self.bytes -= thumbnail.0.byte_size();
            }
        }
    }
}
// Sample the already premultiplied texture on the decoder thread. Work is bounded
// by the thumbnail dimensions even when the source is a very large scan.
fn reduced_pixels(source: &ColorImage, limit: usize) -> ColorImage {
    let [width, height] = source.size;
    let longest = width.max(height);
    let scaled = |side: usize| (side * limit / longest).max(1);
    let mut output = ColorImage::new([scaled(width), scaled(height)], Color32::TRANSPARENT);
    let [columns, rows] = output.size;
    for row in 0..rows {
        for column in 0..columns {
            let mut sums = [0u16; 4];
            for vertical in [1, 3] {
                let source_row = (row * 4 + vertical) * height / (4 * rows);
                for horizontal in [1, 3] {
                    let source_column = (column * 4 + horizontal) * width / (4 * columns);
                    for (sum, channel) in sums
                        .iter_mut()
                        .zip(source[(source_column, source_row)].to_array())
                    {
                        *sum += channel as u16;
                    }
                }
            }
            let [red, green, blue, alpha] = sums.map(|sum| ((sum + 2) / 4) as u8);
            output[(column, row)] = Color32::from_rgba_premultiplied(red, green, blue, alpha);
        }
    }
    output
}
pub struct Cache {
    thumbnails: Thumbnails,
    preview_side: Arc<AtomicU32>,
    preview_budget: usize,
    preview_bytes: usize,
    pub hits: u64,
    pub misses: u64,
    pub decoded: u64,
    generation: Arc<AtomicU64>,
    missing: HashSet<PathBuf>,
    failed_previews: HashSet<PathBuf>,
    wake: Arc<Condvar>,
    entries: HashMap<Key, (Loaded, u64)>,
    queue: Arc<Mutex<Vec<(u64, Key, bool)>>>,
    busy: HashSet<Key>,
    rx: mpsc::Receiver<(
        u64,
        Key,
        Loaded,
        Option<(Thumbnail, ColorImage)>,
        Option<Thumbnail>,
    )>,
    clock: u64,
    requested: Vec<Key>,
}
fn prepare_image(image: image::DynamicImage, limit: u32) -> (ColorImage, bool) {
    let mut pixels = image.into_rgba8();
    let transparent = pixels.pixels().any(|pixel| pixel[3] != 255);
    if pixels.width().max(pixels.height()) > limit {
        // Resize premultiplied colours so hidden RGB cannot bleed into translucent edges.
        if transparent {
            for pixel in pixels.pixels_mut() {
                let alpha = pixel[3] as u16;
                for channel in &mut pixel.0[..3] {
                    *channel = ((*channel as u16 * alpha + 127) / 255) as u8;
                }
            }
        }
        pixels = image::DynamicImage::ImageRgba8(pixels)
            .thumbnail(limit, limit)
            .into_rgba8();
        let size = [pixels.width() as usize, pixels.height() as usize];
        return (
            ColorImage::from_rgba_premultiplied(size, &pixels),
            transparent,
        );
    }
    (
        ColorImage::from_rgba_unmultiplied(
            [pixels.width() as usize, pixels.height() as usize],
            &pixels,
        ),
        transparent,
    )
}
impl Cache {
    pub fn configure(&mut self, side: u32, budget: usize) {
        self.preview_budget = budget * 1024 * 1024;
        if self.preview_side.swap(side, Ordering::Relaxed) != side {
            self.cancel_pending();
            self.entries.retain(|(_, small), _| !*small);
            self.preview_bytes = 0;
        }
    }
    pub fn usage(&self) -> (usize, usize, usize, usize, usize) {
        let mut previews = 0;
        let mut preview_bytes = 0;
        let mut full = 0;
        let mut full_bytes = 0;
        for ((_, small), (loaded, _)) in &self.entries {
            if let Ok((texture, _, _)) = loaded {
                if *small {
                    previews += 1;
                    preview_bytes += texture.byte_size()
                } else {
                    full += 1;
                    full_bytes += texture.byte_size()
                }
            }
        }
        (previews, preview_bytes, full, full_bytes, self.busy.len())
    }
    pub fn refresh(&mut self) {
        self.cancel_pending();
        self.entries.clear();
        self.preview_bytes = 0;
        self.thumbnails = Default::default();
    }
    pub fn new(ctx: Context) -> Self {
        let (tx, rx) = mpsc::channel();
        let preview_side = Arc::new(AtomicU32::new(320));
        let generation = Arc::new(AtomicU64::new(0));
        let queue = Arc::new(Mutex::new(Vec::<(u64, Key, bool)>::new()));
        let wake = Arc::new(Condvar::new());
        for _ in 0..3 {
            let ready = wake.clone();
            let current = generation.clone();
            let side = preview_side.clone();
            let worker_queue = queue.clone();
            let tx = tx.clone();
            let ctx = ctx.clone();
            thread::spawn(move || loop {
                let job = ready
                    .wait_while(worker_queue.lock().unwrap(), |jobs| jobs.is_empty())
                    .unwrap()
                    .pop();
                let Some((ticket, key, build_preview)) = job else {
                    continue;
                };
                if ticket != current.load(Ordering::Relaxed) {
                    continue;
                }
                let decoded = decode_file(&key.0);
                if ticket != current.load(Ordering::Relaxed) {
                    continue;
                }
                let mut thumbnail = None;
                let mut companion = None;
                let result = decoded
                    .map(|im| {
                        let size = vec2(im.width() as f32, im.height() as f32);
                        let max = if key.1 {
                            side.load(Ordering::Relaxed)
                        } else {
                            ctx.input(|input| input.max_texture_side.min(8192) as u32)
                        };
                        let (pixels, transparent) = prepare_image(im, max);
                        let compact = (pixels.size[0].max(pixels.size[1]) > 64).then(|| {
                            ctx.load_texture(
                                "navigation",
                                reduced_pixels(&pixels, 64),
                                TextureOptions::LINEAR,
                            )
                        });
                        let limit = side.load(Ordering::Relaxed) as usize;
                        if build_preview && pixels.size[0].max(pixels.size[1]) > limit {
                            let preview = ctx.load_texture(
                                "preview",
                                reduced_pixels(&pixels, limit),
                                TextureOptions::LINEAR,
                            );
                            companion = Some((preview, size, transparent));
                        }
                        let tile = reduced_pixels(&pixels, 16);
                        let texture = ctx.load_texture("photo", pixels, TextureOptions::LINEAR);
                        if build_preview && companion.is_none() {
                            companion = Some((texture.clone(), size, transparent));
                        }
                        thumbnail = Some((
                            (
                                compact.unwrap_or_else(|| texture.clone()),
                                size,
                                transparent,
                            ),
                            tile,
                        ));
                        (texture, size, transparent)
                    })
                    .map_err(|error| error.to_string());
                if tx
                    .send((ticket, key, result, thumbnail, companion))
                    .is_err()
                {
                    break;
                }
                ctx.request_repaint();
            });
        }
        Self {
            preview_side,
            thumbnails: Default::default(),
            preview_bytes: 0,
            preview_budget: 128 * 1024 * 1024,
            hits: 0,
            misses: 0,
            decoded: 0,
            generation,
            missing: Default::default(),
            failed_previews: Default::default(),
            wake,
            queue,
            rx,
            entries: HashMap::new(),
            busy: HashSet::new(),
            clock: 0,
            requested: vec![],
        }
    }
    fn store_texture(&mut self, key: Key, value: Loaded, used: u64) {
        if key.1 {
            if let Some((Ok((texture, _, _)), _)) = self.entries.get(&key) {
                self.preview_bytes -= texture.byte_size();
            }
            if let Ok((texture, _, _)) = &value {
                self.preview_bytes += texture.byte_size();
            }
        }
        self.entries.insert(key, (value, used));
    }
    pub fn begin(&mut self) {
        self.clock += 1;
        self.missing.clear();
        while let Ok((ticket, key, value, thumbnail, companion)) = self.rx.try_recv() {
            if ticket != self.generation.load(Ordering::Relaxed) {
                continue;
            }
            if key.1 && value.is_err() {
                self.failed_previews.insert(key.0.clone());
            }
            if let Some((texture, tile)) = thumbnail {
                self.thumbnails.tiles.insert(key.0.clone(), tile);
                self.failed_previews.remove(&key.0);
                self.thumbnails.insert(key.0.clone(), texture, self.clock);
            }
            self.decoded += 1;
            self.busy.remove(&key);
            // A completed job may already be off screen. Only get() pins a texture.
            if let Some(preview) = companion {
                let preview_key = (key.0.clone(), true);
                if !matches!(self.entries.get(&preview_key), Some((Ok(_), _))) {
                    self.store_texture(preview_key, Ok(preview), self.clock - 1);
                }
            }
            self.store_texture(key, value, self.clock - 1);
        }
    }
    pub fn get(&mut self, path: &Path, small: bool) -> Option<Loaded> {
        let key = (path.to_owned(), small);
        if let Some((loaded, last_used)) = self.entries.get_mut(&key) {
            self.hits += 1;
            *last_used = self.clock;
            return Some(loaded.clone());
        }
        self.misses += 1;
        self.missing.insert(path.to_owned());
        if self.requested.len() < 64 && !self.requested.contains(&key) {
            self.requested.push(key)
        }
        None
    }
    pub fn map_texture(&self, path: &Path) -> Option<&Thumbnail> {
        self.entries
            .get(&(path.to_owned(), true))
            .and_then(|(loaded, _)| loaded.as_ref().ok())
            .or_else(|| {
                self.entries
                    .get(&(path.to_owned(), false))
                    .and_then(|(loaded, _)| loaded.as_ref().ok())
            })
            .or_else(|| {
                self.thumbnails
                    .textures
                    .get(path)
                    .map(|(thumbnail, _)| thumbnail)
            })
    }
    pub fn map_tile(&self, path: &Path) -> Option<&ColorImage> {
        self.thumbnails.tiles.get(path)
    }
    pub fn thumbnail_usage(&self) -> (usize, usize) {
        (self.thumbnails.textures.len(), self.thumbnails.bytes)
    }
    fn thumbnail(&mut self, path: &Path) -> Option<Loaded> {
        let (texture, used) = self.thumbnails.textures.get_mut(path)?;
        *used = self.clock;
        Some(Ok(texture.clone()))
    }
    pub fn list_thumbnail(&mut self, path: &Path) -> Option<Loaded> {
        self.thumbnail(path).or_else(|| self.get(path, true))
    }
    pub fn canvas_image(&mut self, path: &Path, zoom: f32, threshold: u32) -> Option<Loaded> {
        let small = zoom < threshold as f32 / 100.;
        if small && zoom <= 0.5 {
            return self.list_thumbnail(path);
        }
        // A list request and the canvas share the same preview job. Never open
        // the file twice in parallel when crossing the full-resolution threshold.
        if !small
            && !self.entries.contains_key(&(path.to_owned(), false))
            && !self.entries.contains_key(&(path.to_owned(), true))
            && !self.thumbnails.textures.contains_key(path)
            && (self.busy.contains(&(path.to_owned(), true))
                || self.requested.contains(&(path.to_owned(), true)))
        {
            return self.get(path, true);
        }
        self.get(path, small)
            .or_else(|| {
                if small {
                    self.resident_full(path)
                } else {
                    self.entries
                        .get(&(path.to_owned(), true))
                        .and_then(|(loaded, _)| loaded.as_ref().ok().cloned().map(Ok))
                }
            })
            .or_else(|| self.thumbnail(path))
    }
    pub fn prefetch_neighbors(
        &mut self,
        files: &[PathBuf],
        neighbors: impl Iterator<Item = usize>,
    ) {
        // Leave the workers free for visible cells. Do not count speculative
        // reads as visible misses or pin the preview in the main texture cache.
        if !self.requested.is_empty()
            || self.thumbnails.bytes >= self.preview_budget * 7 / 16
            || self.thumbnails.textures.len() >= 15360
        {
            return;
        }
        for index in neighbors {
            let path = &files[index];
            if self.thumbnails.textures.contains_key(path) || self.failed_previews.contains(path) {
                continue;
            }
            let key = (path.clone(), true);
            if self.entries.contains_key(&key) || self.busy.contains(&(path.clone(), false)) {
                continue;
            }
            self.requested.push(key);
            if self.requested.len() >= 3 {
                break;
            }
        }
    }
    fn resident_full(&self, path: &Path) -> Option<Loaded> {
        self.entries
            .get(&(path.to_owned(), false))
            .filter(|(result, _)| result.is_ok())
            .map(|(result, _)| result.clone())
    }
    pub fn cancel_pending(&mut self) {
        self.generation.fetch_add(1, Ordering::Relaxed);
        self.queue.lock().unwrap().clear();
        self.busy.clear();
        self.failed_previews.clear();
        self.requested.clear();
    }
    pub fn missing_count(&self) -> usize {
        self.missing.len()
    }
    pub fn finish(&mut self, canvas: Option<&CanvasCache>) {
        let mut queue = self.queue.lock().unwrap();
        for (_, key, _) in queue.drain(..) {
            self.busy.remove(&key);
        }
        for key in self.requested.drain(..) {
            if self.busy.insert(key.clone()) {
                let build_preview =
                    !key.1 && !matches!(self.entries.get(&(key.0.clone(), true)), Some((Ok(_), _)));
                queue.push((self.generation.load(Ordering::Relaxed), key, build_preview))
            }
        }
        queue.reverse();
        drop(queue);
        self.wake.notify_all();
        self.trim(canvas);
    }
    fn trim(&mut self, canvas: Option<&CanvasCache>) {
        self.thumbnails.trim(self.preview_budget / 2);
        let budget = self.preview_budget.saturating_sub(self.thumbnails.bytes);
        let prune_previews = self.preview_bytes > budget;
        let mut originals = Vec::new();
        let mut previews = Vec::new();
        for ((path, small), (loaded, used)) in &mut self.entries {
            if *small {
                if prune_previews && *used != self.clock {
                    previews.push((loaded, used));
                }
            } else {
                originals.push((path, loaded, used));
            }
        }
        previews.sort_unstable_by_key(|(_, used)| **used);
        for (loaded, used) in previews {
            if self.preview_bytes <= budget {
                break;
            }
            if let Ok((texture, _, _)) = loaded {
                self.preview_bytes -= texture.byte_size();
            }
            *used = 0;
        }
        originals.sort_by_cached_key(|(path, _, used)| {
            (
                **used != self.clock,
                canvas.map_or(0, |policy| policy.priority(path)),
                std::cmp::Reverse(**used),
            )
        });
        let mut bytes = 0;
        let mut kept = 0;
        for (_, loaded, used) in originals {
            let size = loaded
                .as_ref()
                .map_or(0, |(texture, _, _)| texture.byte_size());
            if *used != self.clock
                && (canvas.is_some_and(|policy| kept >= policy.limit)
                    || bytes + size > 512 * 1024 * 1024)
            {
                *used = 0;
            } else {
                kept += 1;
                bytes += size;
            }
        }
        self.entries.retain(|_, (_, used)| *used != 0);
    }
}

#[cfg(test)]
pub(crate) mod canvas_tests {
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
            .send((0, key.clone(), Err("Old folder".into()), None, None))
            .unwrap();
        cache.begin();
        assert!(!cache.entries.contains_key(&key));
        assert_eq!(cache.missing_count(), 0);
    }
    #[test]
    fn translucent_thumbnail_has_no_hidden_blue() {
        let pixels = image::RgbaImage::from_raw(2, 1, vec![255, 0, 0, 255, 0, 0, 255, 0]).unwrap();
        let (preview, transparent) = prepare_image(image::DynamicImage::ImageRgba8(pixels), 1);
        assert!(transparent);
        let [red, _, blue, alpha] = preview.pixels[0].to_array();
        assert_eq!(blue, 0);
        assert_eq!(red, alpha);
        assert!((127..=128).contains(&alpha));
    }
    #[test]
    fn continuous_strip_clamps_both_ends() {
        let (mut cache, _) = fixture();
        let mut state = crate::State::default();
        state.files = ["z.png", "m.png", "b.png", "a.png"]
            .map(PathBuf::from)
            .to_vec();
        state.zoom = 1.;
        let view = Rect::from_min_size(Pos2::ZERO, vec2(100., 180.));
        for (delta, anchor) in [(-120., 1), (-500., 2), (500., 0)] {
            let pages = state.webtoon_pages(view, &mut cache, vec2(0., delta));
            assert_eq!(state.index, anchor);
            assert!(pages[0].1.top() <= 0.);
            assert!(pages.last().unwrap().1.bottom() >= 180.);
            assert!(pages
                .windows(2)
                .all(|pair| pair[0].1.bottom() == pair[1].1.top()));
        }
    }
    #[test]
    fn list_thumbnail_survives_canvas_eviction_until_replaced() {
        let (mut cache, mut policy) = fixture();
        let path = PathBuf::from("m.png");
        let preview = cache.entries[&(path.clone(), true)].0.clone().unwrap();
        let original_id = preview.0.id();
        cache.thumbnails.insert(path.clone(), preview, cache.clock);
        policy.limit = 1;
        cache.preview_budget = 32;
        cache.get(Path::new("z.png"), true);
        cache.trim(Some(&policy));
        assert!(!cache.entries.contains_key(&(path.clone(), true)));
        assert_eq!(
            cache.list_thumbnail(&path).unwrap().unwrap().0.id(),
            original_id
        );
        assert!(cache.requested.is_empty());
        for small in [true, false] {
            let placeholder = cache
                .canvas_image(&path, if small { 1. } else { 2. }, 150)
                .unwrap()
                .unwrap();
            assert_eq!(placeholder.0.id(), original_id);
            assert!(cache.requested.contains(&(path.clone(), small)));
        }
        let upgraded = cache.entries[&("z.png".into(), true)].clone();
        cache.entries.insert((path.clone(), false), upgraded);
        assert_ne!(
            cache.canvas_image(&path, 2., 150).unwrap().unwrap().0.id(),
            original_id
        );
        cache.refresh();
        assert_eq!(cache.thumbnail_usage(), (0, 0));
        assert!(cache.canvas_image(&path, 1., 150).is_none());
    }
    #[test]
    fn thumbnail_budget_keeps_recent_paths_and_counts_replacements_once() {
        let (mut cache, _) = fixture();
        for (used, name) in ["z.png", "m.png", "m.png", "a.png"].into_iter().enumerate() {
            let texture = cache.entries[&(name.into(), true)].0.clone().unwrap();
            cache.thumbnails.insert(name.into(), texture, used as u64);
        }
        assert_eq!(cache.thumbnail_usage(), (3, 48));
        cache.thumbnails.trim(36);
        assert_eq!(cache.thumbnail_usage(), (2, 32));
        assert!(cache.thumbnail(Path::new("z.png")).is_none());
    }
    #[test]
    fn navigation_preserves_aspect_and_premultiplied_alpha() {
        let color = Color32::from_rgba_premultiplied(100, 50, 0, 128);
        for (source, target) in [([512, 128], [64, 16]), ([1, 1000], [1, 64])] {
            let thumbnail = reduced_pixels(&ColorImage::new(source, color), 64);
            assert_eq!(thumbnail.size, target);
            assert!(thumbnail.pixels.iter().all(|pixel| *pixel == color));
        }
    }
    #[test]
    fn canvas_reuses_list_result_on_arrival_and_upgrades_at_threshold() {
        let (mut cache, _) = fixture();
        let path = PathBuf::from("new.png");
        let preview = cache.entries[&("z.png".into(), true)].0.clone().unwrap();
        let (sender, receiver) = mpsc::channel();
        cache.rx = receiver;
        assert!(cache.list_thumbnail(&path).is_none());
        assert!(cache.canvas_image(&path, 2., 150).is_none());
        assert_eq!(cache.requested, vec![(path.clone(), true)]);
        cache.finish(None);
        sender
            .send((
                0,
                (path.clone(), true),
                Ok(preview.clone()),
                Some((preview.clone(), ColorImage::new([2, 2], Color32::WHITE))),
                None,
            ))
            .unwrap();
        cache.begin();
        for zoom in [0.25, 0.5, 1.49, 1.5] {
            let shown = cache.canvas_image(&path, zoom, 150).unwrap().unwrap();
            assert_eq!(shown.0.id(), preview.0.id());
            assert_eq!(cache.requested.len(), usize::from(zoom >= 1.5));
        }
        assert_eq!(cache.requested, vec![(path.clone(), false)]);
        cache.cancel_pending();
        cache.entries.clear();
        assert!(cache.canvas_image(&path, 0.4, 200).unwrap().is_ok());
        assert!(cache.requested.is_empty());
    }
    #[test]
    fn neighbors_only_queue_idle_previews() {
        let (mut cache, _) = fixture();
        let files = [
            "z.png",
            "broken.png",
            "new.png",
            "more.png",
            "extra.png",
            "last.png",
        ]
        .map(PathBuf::from);
        cache.failed_previews.insert(files[1].clone());
        cache.prefetch_neighbors(&files, 0..files.len());
        assert_eq!(cache.missing_count(), 0);
        assert_eq!(
            cache.requested,
            files[2..5]
                .iter()
                .map(|path| (path.clone(), true))
                .collect::<Vec<_>>()
        );
        cache.cancel_pending();
        cache.get(&files[5], false);
        cache.prefetch_neighbors(&files, 0..files.len());
        assert_eq!(cache.requested, vec![(files[5].clone(), false)]);
    }
    #[test]
    fn full_decode_keeps_preview_after_original_eviction() {
        let (mut cache, mut policy) = fixture();
        let path = PathBuf::from("large.png");
        let preview = cache.entries[&("z.png".into(), true)].0.clone().unwrap();
        let original = cache.entries[&("a.png".into(), true)].0.clone().unwrap();
        let (sender, receiver) = mpsc::channel();
        cache.rx = receiver;
        sender
            .send((
                0,
                (path.clone(), false),
                Ok(original),
                None,
                Some(preview.clone()),
            ))
            .unwrap();
        cache.begin();
        policy.limit = 0;
        cache.trim(Some(&policy));
        assert!(cache.resident_full(&path).is_none());
        let shown = cache.canvas_image(&path, 1., 150).unwrap().unwrap();
        assert_eq!(shown.0.id(), preview.0.id());
        assert!(cache.requested.is_empty());
        cache.get(&path, false);
        cache.finish(Some(&policy));
        assert!(!cache.queue.lock().unwrap()[0].2);
        cache.configure(256, 128);
        assert_eq!(cache.preview_bytes, 0);
    }
    #[test]
    fn minimap_click_drag_and_idle_do_not_queue_decodes() {
        let (cache, _) = fixture();
        let context = Context::default();
        let view = Rect::from_min_size(Pos2::ZERO, vec2(1000., 800.));
        let mut state = crate::State::default();
        state.board = true;
        state.zoom = 1.;
        state.files = vec![PathBuf::from("m.png"); 100];
        let frame = |state: &mut crate::State, events: Vec<Event>| {
            let input = RawInput {
                screen_rect: Some(view),
                events,
                ..Default::default()
            };
            let _ = context.run(input, |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    ui.allocate_rect(view, Sense::click_and_drag());
                    state.show_minimap(ctx, view, &cache);
                });
            });
        };
        let button = |pos, pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        for columns in [10, 1] {
            state.opts.columns = columns;
            state.pan = Vec2::ZERO;
            for _ in 0..3 {
                frame(&mut state, vec![]);
            }
            let bounds = context
                .memory(|memory| memory.area_rect(Id::new("canvas-minimap")))
                .unwrap();
            let point = bounds.center() + vec2(0., bounds.height() * 0.32);
            frame(
                &mut state,
                vec![Event::PointerMoved(point), button(point, true)],
            );
            frame(&mut state, vec![button(point, false)]);
            assert!(state.pan.y < 0.);
            let original = state.pan;
            frame(&mut state, vec![button(point, true)]);
            frame(&mut state, vec![Event::PointerMoved(bounds.center())]);
            assert!(state.pan.y > original.y);
            frame(&mut state, vec![button(bounds.center(), false)]);
            assert_eq!(state.zoom, 1.);
            assert_eq!(state.index, 0);
        }
        assert_eq!(cache.missing_count(), 0);
        assert!(cache.requested.is_empty());
    }
    pub(crate) fn fixture() -> (Cache, CanvasCache) {
        let mut cache = Cache {
            preview_side: Arc::new(AtomicU32::new(320)),
            thumbnails: Default::default(),
            preview_bytes: 0,
            preview_budget: 128 * 1024 * 1024,
            hits: 0,
            misses: 0,
            decoded: 0,
            generation: Default::default(),
            missing: Default::default(),
            failed_previews: Default::default(),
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
            cache.store_texture(
                (path.into(), true),
                Ok((tex, Vec2::splat(2.), false)),
                5 - index as u64,
            );
        }
        (cache, canvas)
    }
    #[test]
    fn forward_evicts_originals_but_retains_all_previews() {
        let (mut cache, mut policy) = fixture();
        for (key, value) in cache.entries.clone() {
            cache.entries.insert((key.0, false), value);
        }
        policy.pan(vec2(0., -15.));
        cache.trim(Some(&policy));
        assert_eq!(cache.entries.len(), 6);
        for ((path, small), _) in &cache.entries {
            assert!(*small || policy.ranks[path] >= 2);
        }
        assert_eq!(cache.preview_bytes, 64);
        cache.preview_budget = 32;
        cache.trim(Some(&policy));
        assert_eq!(cache.preview_bytes, 32);
        assert!(cache.entries.contains_key(&("z.png".into(), true)));
    }
    #[test]
    fn backward_evicts_last_and_protects_visible_images() {
        let (mut cache, mut policy) = fixture();
        cache.entries = cache
            .entries
            .drain()
            .map(|((path, _), value)| ((path, false), value))
            .collect();
        cache.preview_bytes = 0;
        policy.pan(vec2(16., 0.));
        policy.pan(Vec2::ZERO);
        cache.get(Path::new("a.png"), false);
        cache.trim(Some(&policy));
        assert_eq!(cache.entries.len(), 2);
        assert!(cache.entries.contains_key(&("z.png".into(), false)));
        assert!(cache.entries.contains_key(&("a.png".into(), false)));
        policy.limit = 1;
        cache.get(Path::new("z.png"), false);
        cache.trim(Some(&policy));
        assert_eq!(cache.entries.len(), 2);
        cache.begin();
        cache.get(Path::new("z.png"), false);
        cache.trim(Some(&policy));
        assert_eq!(cache.entries.len(), 1);
    }
}
