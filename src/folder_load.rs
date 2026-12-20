use super::*;
use std::collections::HashMap;
use std::os::windows::fs::MetadataExt;
use std::sync::{
    atomic::{AtomicBool, AtomicUsize, Ordering},
    Arc,
};
#[cfg(test)]
use std::time::Duration;
use std::time::SystemTime;

#[derive(Default)]
pub struct FolderLoad {
    job: Option<Job>,
    pub extras: Vec<PathBuf>,
    tail: std::vec::IntoIter<PathBuf>,
    pub parent_selection: Option<PathBuf>,
    pub scroll: ListScroll,
    progress: bool,
    pub changed: bool,
    pub added_dirs: Vec<PathBuf>,
    pub modified: Option<SystemTime>,
}
#[derive(Default)]
pub struct ListScroll {
    pub count: usize,
    pub at_end: bool,
}
impl ListScroll {
    pub fn follow(&self, count: usize) -> bool {
        self.at_end && count > self.count
    }
    pub fn observe(&mut self, count: usize, offset: f32, maximum: f32) {
        self.count = count;
        self.at_end = maximum > 1. && offset >= maximum - 1.;
    }
}
#[derive(Default)]
struct Progress {
    cancelled: AtomicBool,
    found: AtomicUsize,
    sorting: AtomicBool,
}
enum Message {
    Directories(Vec<PathBuf>),
    Ready(Index),
    Neighbor(PathBuf),
}
type ScanResult = std::io::Result<Message>;
struct Job {
    progress: Arc<Progress>,
    receiver: mpsc::Receiver<ScanResult>,
    target: Option<PathBuf>,
    opening: bool,
    refresh: bool,
}
impl Drop for Job {
    fn drop(&mut self) {
        self.progress.cancelled.store(true, Ordering::Relaxed);
    }
}
struct Index {
    modified: Option<SystemTime>,
    files: Vec<PathBuf>,
    ranks: HashMap<PathBuf, usize>,
}
struct Entry {
    kind: String,
    path: PathBuf,
    filename: String,
    size: u64,
    modified: Option<SystemTime>,
}
struct Request {
    dir_sort: library::Sort,
    dir_descending: bool,
    directory: PathBuf,
    hidden: bool,
    sort: library::Sort,
    descending: bool,
    explicit: Option<PathBuf>,
    extras: Vec<PathBuf>,
}
impl Progress {
    fn checkpoint(&self) -> std::io::Result<()> {
        if self.cancelled.load(Ordering::Relaxed) {
            Err(std::io::ErrorKind::Interrupted.into())
        } else {
            Ok(())
        }
    }
}
fn sort_entries(entries: &mut [Entry], sort: library::Sort, descending: bool) {
    entries.sort_unstable_by(|left, right| {
        let primary = match sort {
            library::Sort::Type => left.kind.cmp(&right.kind),
            library::Sort::Name => std::cmp::Ordering::Equal,
            library::Sort::Modified => left.modified.cmp(&right.modified),
            library::Sort::Size => left.size.cmp(&right.size),
        };
        let order = primary
            .then_with(|| natord::compare_ignore_case(&left.filename, &right.filename))
            .then_with(|| left.path.cmp(&right.path));
        if descending {
            order.reverse()
        } else {
            order
        }
    });
}
impl Request {
    fn scan(self, progress: &Progress, sender: &mpsc::Sender<ScanResult>) -> ScanResult {
        let modified = self
            .directory
            .metadata()
            .and_then(|meta| meta.modified())
            .ok();
        let mut dirs = Vec::new();
        let mut images = Vec::new();
        for entry in std::fs::read_dir(&self.directory)?.flatten() {
            progress.checkpoint()?;
            let path = entry.path();
            let filename = entry.file_name().to_string_lossy().into_owned();
            let Ok(metadata) = entry.metadata() else {
                continue;
            };
            if !self.hidden
                && self.explicit.as_ref() != Some(&path)
                && (filename.starts_with('.') || metadata.file_attributes() & 2 != 0)
            {
                continue;
            }
            if metadata.is_dir() || (metadata.is_file() && archives::supported_archive(&path)) {
                dirs.push(Entry {
                    kind: if metadata.is_dir() {
                        String::new()
                    } else {
                        library::extension(&path)
                    },
                    path,
                    filename,
                    size: metadata.len(),
                    modified: metadata.modified().ok(),
                });
            } else if metadata.is_file() && supported(&path) {
                images.push(Entry {
                    kind: library::extension(&path),
                    path,
                    filename,
                    size: metadata.len(),
                    modified: metadata.modified().ok(),
                });
                progress.found.store(images.len(), Ordering::Relaxed);
            }
        }
        for path in self.extras {
            progress.checkpoint()?;
            if let Ok(metadata) = path.metadata() {
                images.push(Entry {
                    kind: library::extension(&path),
                    filename: name(&path),
                    path,
                    size: metadata.len(),
                    modified: metadata.modified().ok(),
                });
            }
        }
        progress.found.store(images.len(), Ordering::Relaxed);
        progress.sorting.store(true, Ordering::Release);
        progress.checkpoint()?;
        sort_entries(&mut dirs, self.dir_sort, self.dir_descending);
        let dirs = dirs.into_iter().map(|entry| entry.path).collect();
        progress.checkpoint()?;
        if sender.send(Ok(Message::Directories(dirs))).is_err() {
            return Err(std::io::ErrorKind::Interrupted.into());
        }
        sort_entries(&mut images, self.sort, self.descending);
        progress.checkpoint()?;
        let mut files = Vec::with_capacity(images.len());
        let mut ranks = HashMap::with_capacity(images.len());
        for entry in images {
            progress.checkpoint()?;
            ranks.insert(entry.path.clone(), files.len());
            files.push(entry.path);
        }
        Ok(Message::Ready(Index {
            modified,
            files,
            ranks,
        }))
    }
}
impl FolderLoad {
    pub fn stop_scan(&mut self) {
        self.job = None;
        self.progress = false;
        self.changed = true;
    }
    pub fn active(&self) -> bool {
        self.job.is_some() || self.tail.len() > 0
    }
    pub fn scanning(&self) -> bool {
        self.job.is_some()
    }
    pub fn remaining(&self) -> usize {
        self.tail.len()
    }
    pub fn badge(&mut self, ctx: &Context, view: Rect, missing: usize) {
        if !self.progress {
            return;
        }
        let caption = if let Some(job) = &self.job {
            let sorting = job.progress.sorting.load(Ordering::Acquire);
            let count = job.progress.found.load(Ordering::Relaxed);
            format!(
                "{} · {count}",
                local(if sorting { "Sorting" } else { "Found" })
            )
        } else {
            let remaining = self.remaining() + missing;
            if remaining == 0 {
                self.progress = false;
                return;
            }
            format!("{} · {remaining}", local("Remaining"))
        };
        let paint = ctx.layer_painter(LayerId::new(Order::Middle, Id::new("folder-progress")));
        let text = paint.layout_no_wrap(caption, FontId::proportional(14.), Color32::WHITE);
        let width = (text.size().x + 36.).max(156.);
        let center = pos2(view.center().x, view.top() + 36.);
        let bounds = Rect::from_center_size(center, vec2(width, 34.));
        paint.rect_filled(
            bounds,
            17.,
            Color32::from_rgba_unmultiplied(28, 36, 47, 232),
        );
        paint.rect_stroke(
            bounds,
            17.,
            Stroke::new(1_f32, Color32::from_gray(94)),
            StrokeKind::Inside,
        );
        paint.galley(center - text.size() * 0.5, text, Color32::WHITE);
    }
}
impl State {
    // Whole-folder actions must also see the sorted paths not yet shown by the UI.
    pub fn finish_batches(&mut self) {
        self.append_batch(usize::MAX);
    }
    pub fn grid_count(&self) -> usize {
        self.files.len() + self.folder_load.remaining()
    }
    pub fn sibling(&mut self, delta: isize) {
        let Some(current) = self.location().cloned() else {
            return;
        };
        let Some(parent) = current.parent().map(Path::to_owned) else {
            return;
        };
        let hidden = self.opts.hidden;
        let sort = self.dir_sort;
        let descending = self.dir_descending;
        let progress = Arc::new(Progress::default());
        let worker = progress.clone();
        let (sender, receiver) = mpsc::channel();
        self.folder_load.job = Some(Job {
            progress,
            receiver,
            target: None,
            opening: false,
            refresh: false,
        });
        self.folder_load.progress = true;
        std::thread::spawn(move || {
            let next = || -> ScanResult {
                let mut dirs = Vec::new();
                for entry in std::fs::read_dir(parent)?.flatten() {
                    worker.checkpoint()?;
                    let path = entry.path();
                    if entry.file_type().is_ok_and(|kind| {
                        kind.is_dir() || (kind.is_file() && archives::supported_archive(&path))
                    }) && browser::visible(&path, hidden)
                    {
                        let Ok(metadata) = entry.metadata() else {
                            continue;
                        };
                        dirs.push(Entry {
                            kind: if metadata.is_dir() {
                                String::new()
                            } else {
                                library::extension(&path)
                            },
                            filename: name(&path),
                            size: metadata.len(),
                            modified: metadata.modified().ok(),
                            path,
                        })
                    }
                }
                sort_entries(&mut dirs, sort, descending);
                let index = dirs
                    .iter()
                    .position(|entry| entry.path == current)
                    .ok_or(std::io::ErrorKind::NotFound)?;
                let position = (index as isize + delta).rem_euclid(dirs.len() as isize);
                Ok(Message::Neighbor(dirs.swap_remove(position as usize).path))
            };
            let _ = sender.send(next());
        });
    }
    pub fn start_scan(&mut self, target: Option<PathBuf>, opening: bool, refresh: bool) {
        let Some(directory) = self.folder.clone() else {
            return;
        };
        let extras = self.folder_load.extras.clone();
        let request = Request {
            dir_sort: self.dir_sort,
            dir_descending: self.dir_descending,
            directory,
            hidden: self.opts.hidden,
            sort: self.sort,
            descending: self.descending,
            explicit: if opening { target.clone() } else { None },
            extras,
        };
        let progress = Arc::new(Progress::default());
        let worker = progress.clone();
        let (sender, receiver) = mpsc::channel();
        self.folder_load.job = Some(Job {
            progress,
            receiver,
            target,
            opening,
            refresh,
        });
        self.folder_load.progress = true;
        if opening {
            self.search = search::Search::default();
        }
        std::thread::spawn(move || {
            let _ = sender.send(request.scan(&worker, &sender));
        });
    }
    pub fn restart_scan(&mut self, refresh: bool) {
        if let Some(job) = &self.folder_load.job {
            self.start_scan(job.target.clone(), job.opening, refresh || job.refresh);
        } else {
            self.start_scan(None, false, refresh);
        }
    }
    fn publish_index(&mut self, job: Job, index: Index) {
        let previous = self.current();
        let mut focus = if job.opening {
            job.target.clone()
        } else {
            previous.clone()
        };
        if job.opening && focus.is_none() && self.opts.jump {
            focus = self.opts.marks.iter().rev().find_map(|mark| {
                let page = if let Some(archive) = &self.archive {
                    self.folder.as_ref()?.join(mark.strip_prefix(archive).ok()?)
                } else {
                    mark.clone()
                };
                index.ranks.contains_key(&page).then_some(page)
            });
        }
        let selected = focus
            .as_ref()
            .and_then(|path| index.ranks.get(path))
            .copied();
        if job.opening {
            self.waiting = selected.is_none() && job.target.is_none() && !self.opts.auto_open;
            if self.opts.consume && selected.is_some() {
                let key = self.persisted_path(focus.as_ref().unwrap());
                self.opts.marks.retain(|mark| mark != &key)
            }
        }
        self.folder_load.modified = index.modified;
        self.manager
            .selection
            .paths
            .retain(|path| index.ranks.contains_key(path) || self.dirs.contains(path));
        let old_index = self.index;
        self.index = selected.unwrap_or_else(|| old_index.min(index.files.len().saturating_sub(1)));
        let same = previous.is_some() && selected.is_some();
        let preserve = !job.opening
            && job.refresh
            && same
            && self.index == old_index
            && (!self.board || index.files.len() == self.grid_count());
        self.canvas_cache.ranks = index.ranks;
        if job.opening && selected.is_none() {
            self.files = Vec::with_capacity(index.files.len());
            self.folder_load.tail = index.files.into_iter();
            self.append_batch(64);
        } else {
            // The worker has already sorted this vector. Swap it in without iterating on the UI thread.
            self.files = index.files;
            self.folder_load.tail = Default::default();
        }
        self.loaded = None;
        self.file_size = None;
        self.status_size = None;
        self.search.reconcile(&self.files);
        self.sources.clear();
        self.drag_origin = None;
        self.folder_load.changed = true;
        if job.refresh {
            self.refresh_textures = true;
            self.player = Default::default();
        }
        if !preserve {
            self.reveal = true;
            self.folder_load.scroll = ListScroll::default();
            if !same {
                self.reset()
            } else {
                self.center_board()
            }
            if let Some(camera) = &mut self.camera {
                camera.0 = usize::MAX
            }
        }
        if self.files.is_empty() && self.waiting {
            self.waiting = false
        }
    }
    fn append_batch(&mut self, count: usize) {
        self.files
            .extend(self.folder_load.tail.by_ref().take(count));
    }
    fn accept_scan(&mut self, job: Job, message: Message) {
        match message {
            Message::Directories(mut dirs) => {
                for created in self.folder_load.added_dirs.drain(..) {
                    if !dirs.contains(&created) {
                        dirs.push(created)
                    }
                }

                self.dirs = dirs;
                if let Some(old) = self
                    .folder_load
                    .parent_selection
                    .take()
                    .filter(|old| self.dirs.contains(old))
                {
                    self.manager
                        .selection
                        .click(&old, &self.dirs, &[], Modifiers::NONE);
                    self.selected_dir = Some(old);
                }
                self.selected_dir = self
                    .selected_dir
                    .take()
                    .filter(|path| self.dirs.contains(path));

                self.folder_load.job = Some(job);
            }
            Message::Ready(index) => self.publish_index(job, index),
            Message::Neighbor(path) => self.open(vec![path]),
        }
    }
    pub fn poll_scan(&mut self, ctx: &Context) {
        if let Some(job) = self.folder_load.job.take() {
            match job.receiver.try_recv() {
                Ok(Ok(message)) => {
                    self.accept_scan(job, message);
                    ctx.request_repaint();
                }
                Ok(Err(error)) => {
                    self.message = error.to_string();
                    self.folder_load.progress = false;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.folder_load.progress = false;
                    self.message = "Folder scan interrupted.".into()
                }
                Err(mpsc::TryRecvError::Empty) => self.folder_load.job = Some(job),
            }
        } else if self.folder_load.remaining() > 0 {
            self.append_batch(128.max(self.grid_count() / 180));
        }
    }
    #[cfg(test)]
    pub fn finish_scan(&mut self) -> Result<()> {
        while let Some(job) = self.folder_load.job.take() {
            let message = job.receiver.recv_timeout(Duration::from_secs(8))??;
            self.accept_scan(job, message);
        }
        self.append_batch(usize::MAX);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn publish_first(state: &mut State) -> Result<()> {
        while let Some(job) = state.folder_load.job.take() {
            let message = job.receiver.recv_timeout(Duration::from_secs(8))??;
            state.accept_scan(job, message);
        }
        Ok(())
    }
    #[test]
    fn directory_sort_is_independent_from_image_sort() -> Result<()> {
        let root = tempfile::tempdir()?;
        std::fs::create_dir(root.path().join("z.folder"))?;
        for entry in ["a.zip", "c.cbz", "b.png", "z.jpg"] {
            std::fs::write(root.path().join(entry), [])?;
        }
        let mut state = State::default();
        state.dir_sort = library::Sort::Type;
        state.sort = library::Sort::Name;
        state.open(vec![root.path().to_owned()]);
        state.finish_scan()?;
        assert_eq!(
            state.dirs.iter().map(|path| name(path)).collect::<Vec<_>>(),
            ["z.folder", "c.cbz", "a.zip"]
        );
        assert_eq!(name(&state.files[0]), "b.png");
        state.dir_descending = true;
        state.sort = library::Sort::Type;
        state.restart_scan(false);
        state.finish_scan()?;
        assert_eq!(name(&state.dirs[0]), "a.zip");
        assert_eq!(name(&state.files[0]), "z.jpg");
        Ok(())
    }
    #[test]
    fn stable_grid_and_scroll() -> Result<()> {
        let root = tempfile::tempdir()?;
        for number in 0..310 {
            std::fs::write(root.path().join(format!("page{number}.png")), [])?;
        }
        let mut state = State::default();
        state.board = true;
        state.open(vec![root.path().to_owned()]);
        assert!(state.files.is_empty());
        publish_first(&mut state)?;
        assert_eq!(state.files.len(), 64);
        assert_eq!(state.grid_count(), 310);
        assert_eq!(name(&state.files[10]), "page10.png");
        let initial = state.pan;
        state.reveal = false;
        state.pan += vec2(102., -56.);
        state.zoom = 1.5;
        let context = Context::default();
        while state.folder_load.active() {
            state.poll_scan(&context);
            assert_eq!(state.grid_count(), 310);
            assert_eq!(state.pan, initial + vec2(102., -56.));
            assert_eq!(state.zoom, 1.5);
            assert!(!state.reveal);
        }
        assert_eq!(state.files.len(), 310);
        let mut scroll = ListScroll::default();
        scroll.observe(4, 0., 0.);
        assert!(!scroll.follow(64));
        scroll.observe(64, 600., 600.);
        assert!(scroll.follow(192));
        scroll.observe(192, 598., 1500.);
        assert!(!scroll.follow(310));
        Ok(())
    }
    #[test]
    fn superseded_scans_cannot_publish() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let root = directory.path();
        for number in 1..=90 {
            std::fs::write(root.join(format!("image{number}.jpg")), vec![0; number])?;
        }
        let mut state = State::default();
        state.open(vec![root.to_path_buf()]);
        let old = state.folder_load.job.as_ref().unwrap().progress.clone();
        state.descending = true;
        state.sort = library::Sort::Size;
        state.restart_scan(false);
        assert!(old.cancelled.load(Ordering::Relaxed));
        publish_first(&mut state)?;
        assert_eq!(name(&state.files[0]), "image90.jpg");
        assert!(state.folder_load.remaining() > 0);
        state.sort = library::Sort::Name;
        state.descending = false;
        state.restart_scan(false);
        let obsolete = state.folder_load.job.as_ref().unwrap().progress.clone();
        let next = root.join("New folder");
        std::fs::create_dir(&next)?;
        std::fs::write(next.join("only.png"), [])?;
        state.open(vec![next.clone()]);
        assert!(obsolete.cancelled.load(Ordering::Relaxed));
        state.finish_scan()?;
        assert_eq!(state.files, vec![next.join("only.png")]);
        assert_eq!(state.grid_count(), 1);
        assert_eq!(state.canvas_cache.ranks.len(), 1);
        Ok(())
    }
}
