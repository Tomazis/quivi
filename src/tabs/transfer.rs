use super::*;
use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::os::windows::{
    ffi::OsStringExt,
    io::{AsRawHandle, FromRawHandle},
};
use std::time::{Duration, Instant};
use windows::{
    core::{HSTRING, PWSTR},
    Win32::{
        Foundation::{CloseHandle, ERROR_PIPE_CONNECTED, HANDLE, POINT},
        Storage::FileSystem::PIPE_ACCESS_DUPLEX,
        System::{Pipes::*, Threading::*},
        UI::{
            Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON},
            WindowsAndMessaging::*,
        },
    },
};

pub(super) enum Target {
    Existing(u32, Option<Pos2>),
    New(POINT),
}
pub(super) fn released() -> bool {
    unsafe { GetAsyncKeyState(VK_LBUTTON.0 as i32) >= 0 }
}
fn same_program(process: u32) -> bool {
    unsafe {
        let Ok(handle) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process) else {
            return false;
        };
        let mut path = vec![0u16; 32768];
        let mut length = path.len() as u32;
        let result = QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_FORMAT(0),
            PWSTR(path.as_mut_ptr()),
            &mut length,
        );
        let _ = CloseHandle(handle);
        result.is_ok()
            && std::env::current_exe().is_ok_and(|own| {
                own == PathBuf::from(std::ffi::OsString::from_wide(&path[..length as usize]))
            })
    }
}
pub(super) fn external_target() -> Option<Target> {
    unsafe {
        let mut point = POINT::default();
        GetCursorPos(&mut point).ok()?;
        let mut process = 0;
        let window = GetAncestor(WindowFromPoint(point), GA_ROOT);
        GetWindowThreadProcessId(window, Some(&mut process));
        if process == std::process::id() {
            None
        } else if same_program(process) {
            let client = windows::Win32::Graphics::Gdi::ScreenToClient(window, &mut point)
                .as_bool()
                .then(|| pos2(point.x as f32, point.y as f32));
            Some(Target::Existing(process, client))
        } else {
            Some(Target::New(point))
        }
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
struct Snapshot {
    drop_position: Option<Pos2>,
    files: Vec<PathBuf>,
    dirs: Vec<PathBuf>,
    folder: Option<PathBuf>,
    archive: Option<PathBuf>,
    extras: Vec<PathBuf>,
    temp: Vec<(PathBuf, bool)>,
    deferred: Option<PathBuf>,
    board: bool,
    position: Vec2,
    locked: bool,
    collapsed: bool,
    canvases: Vec<Snapshot>,
    zoom: f32,
    pan: Vec2,
    camera: Option<(usize, f32, Vec2)>,
    index: usize,
    fit: usize,
    rotation: usize,
    columns: usize,
    sort: library::Sort,
    descending: bool,
    dir_sort: library::Sort,
    dir_descending: bool,
    spread: bool,
    rtl: bool,
    webtoon: bool,
    half_width: bool,
    waiting: bool,
    selection: management::Selection,
    editor: LayoutEditor,
    join: bool,
    info: bool,
}
impl Snapshot {
    fn take(document: &State) -> Result<Self> {
        if document.workspace.busy() {
            return Err(local("Wait for loading or saving to finish").into());
        }
        if document.saving.is_some()
            || document.loading.is_some()
            || document.folder_load.scanning()
        {
            return Err(local("Wait for loading or saving to finish").into());
        }
        let temp = document
            .archives
            .iter()
            .map(|dir| (dir.path().to_owned(), true))
            .chain(
                document
                    .clips
                    .iter()
                    .map(|dir| (dir.path().to_owned(), false)),
            )
            .collect();
        Ok(Self {
            drop_position: None,
            files: document.files.clone(),
            dirs: document.dirs.clone(),
            folder: document.folder.clone(),
            extras: document.folder_load.extras.clone(),
            temp,
            archive: document.archive.clone(),
            deferred: document.deferred_open.clone(),
            board: document.board,
            position: document.position,
            locked: document.locked,
            collapsed: document.collapsed,
            canvases: document
                .workspace
                .others
                .iter()
                .map(Self::take)
                .collect::<Result<Vec<_>>>()?,
            zoom: document.zoom,
            pan: document.pan,
            camera: document.camera,
            index: document.index,
            fit: document.fit,
            rotation: document.rotation,
            columns: document.opts.columns,
            sort: document.sort,
            descending: document.descending,
            dir_sort: document.dir_sort,
            dir_descending: document.dir_descending,
            spread: document.opts.spread,
            rtl: document.opts.rtl,
            webtoon: document.opts.webtoon,
            half_width: document.opts.half_width,
            selection: document.manager.selection.clone(),
            editor: document.editor.clone(),
            join: document.join,
            info: document.info,
            waiting: document.waiting,
        })
    }
    fn restore(mut self) -> Result<State> {
        let mut document = State::default();
        for (root, archive) in self.temp {
            let directory = tempfile::tempdir()?;
            let destination = directory.path();
            copy_directory(&root, destination)?;
            let relocate = |path: &mut PathBuf| {
                if let Ok(relative) = path.strip_prefix(&root) {
                    *path = destination.join(relative);
                }
            };
            for path in self
                .files
                .iter_mut()
                .chain(&mut self.dirs)
                .chain(&mut self.folder)
                .chain(&mut self.extras)
                .chain(&mut self.selection.anchor)
                .chain(&mut self.deferred)
            {
                relocate(path);
            }
            self.selection.paths = self
                .selection
                .paths
                .into_iter()
                .map(|mut path| {
                    relocate(&mut path);
                    path
                })
                .collect();
            self.editor.relocate(&root, destination);
            if archive {
                document.archives.push(directory)
            } else {
                document.clips.push(directory)
            }
        }
        if self.index >= self.files.len().max(1) {
            return Err("Invalid tab index".into());
        }
        document.files = self.files;
        document.dirs = self.dirs;
        document.folder = self.folder;
        document.archive = self.archive;
        document.folder_load.extras = self.extras;
        document.folder_load.modified = document
            .folder
            .as_ref()
            .and_then(|path| path.metadata().ok()?.modified().ok());
        document.canvas_cache.ranks = document
            .files
            .iter()
            .cloned()
            .enumerate()
            .map(|(index, path)| (path, index))
            .collect();
        document.deferred_open = self.deferred;
        document.board = self.board;
        document.position = self.position;
        document.locked = self.locked;
        document.collapsed = self.collapsed;
        document.workspace.others = self
            .canvases
            .into_iter()
            .map(Self::restore)
            .collect::<Result<Vec<_>>>()?;
        document.zoom = self.zoom;
        document.pan = self.pan;
        document.camera = self.camera;
        document.index = self.index;
        document.fit = self.fit;
        document.rotation = self.rotation;
        document.opts.columns = self.columns;
        document.sort = self.sort;
        document.descending = self.descending;
        document.dir_sort = self.dir_sort;
        document.dir_descending = self.dir_descending;
        document.opts.spread = self.spread;
        document.opts.rtl = self.rtl;
        document.opts.webtoon = self.webtoon;
        document.opts.half_width = self.half_width;
        document.manager.selection = self.selection;
        document.editor = self.editor;
        document.join = self.join;
        document.info = self.info;
        document.waiting = self.waiting;
        document.reveal = true;
        Ok(document)
    }
}
fn copy_directory(source: &Path, destination: &Path) -> Result<()> {
    for entry in source.read_dir()? {
        let entry = entry?;
        let output = destination.join(entry.file_name());
        let kind = entry.file_type()?;
        if kind.is_file() {
            if std::fs::hard_link(entry.path(), &output).is_err() {
                std::fs::copy(entry.path(), output)?;
            }
        } else if kind.is_dir() {
            std::fs::create_dir(&output)?;
            copy_directory(&entry.path(), &output)?;
        }
    }
    Ok(())
}

fn pipe_path(process: u32) -> String {
    format!(r"\\.\pipe\Quivi.Tab.v1.{process}")
}
const LIMIT: usize = 64 * 1024 * 1024;
type Incoming = (Box<State>, Option<Pos2>, mpsc::Sender<()>);
fn receive(sender: &mpsc::Sender<Incoming>, ctx: &Context) -> Result<()> {
    let name = HSTRING::from(pipe_path(std::process::id()));
    let mut pipe = unsafe {
        let handle = CreateNamedPipeW(
            &name,
            PIPE_ACCESS_DUPLEX,
            PIPE_REJECT_REMOTE_CLIENTS,
            1,
            4096,
            65536,
            0,
            None,
        );
        if handle.is_invalid() {
            return Err(windows::core::Error::from_win32().into());
        }
        let file = File::from_raw_handle(handle.0 as _);
        if let Err(error) = ConnectNamedPipe(handle, None) {
            if error.code() != ERROR_PIPE_CONNECTED.to_hresult() {
                return Err(error.into());
            }
        }
        let mut peer = 0;
        GetNamedPipeClientProcessId(handle, &mut peer)?;
        if !same_program(peer) {
            return Err("Unknown sender".into());
        }
        file
    };
    let mut size = [0; 4];
    pipe.read_exact(&mut size)?;
    let length = u32::from_le_bytes(size) as usize;
    if length > LIMIT {
        return Err("Tab too large".into());
    }
    let mut payload = vec![0; length];
    pipe.read_exact(&mut payload)?;
    let snapshot: Snapshot = serde_json::from_slice(&payload)?;
    let position = snapshot.drop_position;
    let document = snapshot.restore()?;
    let (ack, answer) = mpsc::channel();
    sender
        .send((Box::new(document), position, ack))
        .map_err(|_| "Window closed")?;
    ctx.request_repaint();
    answer.recv_timeout(Duration::from_secs(30))?;
    pipe.write_all(&[1])?;
    Ok(())
}
fn send(snapshot: Snapshot, target: Target) -> Result<()> {
    let payload = serde_json::to_vec(&snapshot)?;
    if payload.len() > LIMIT {
        return Err("Tab too large".into());
    }
    let process = match target {
        Target::Existing(process, _) => process,
        Target::New(point) => std::process::Command::new(std::env::current_exe()?)
            .env("QUIVI_DETACHED", format!("{},{}", point.x, point.y))
            .spawn()?
            .id(),
    };
    let start = Instant::now();
    let mut pipe = loop {
        match OpenOptions::new()
            .read(true)
            .write(true)
            .open(pipe_path(process))
        {
            Ok(file) => break file,
            Err(error) if start.elapsed() > Duration::from_secs(12) => return Err(error.into()),
            Err(_) => std::thread::sleep(Duration::from_millis(50)),
        }
    };
    let mut peer = 0;
    unsafe {
        GetNamedPipeServerProcessId(HANDLE(pipe.as_raw_handle() as isize), &mut peer)?;
    }
    if peer != process || !same_program(peer) {
        return Err("Unknown window".into());
    }
    pipe.write_all(&(payload.len() as u32).to_le_bytes())?;
    pipe.write_all(&payload)?;
    let mut reply = [0];
    pipe.read_exact(&mut reply)?;
    if reply != [1] {
        return Err("Tab was not accepted".into());
    }
    Ok(())
}

#[derive(Default)]
pub(super) struct Transport {
    incoming: Option<mpsc::Receiver<Incoming>>,
    pending: Option<(usize, mpsc::Receiver<Result<()>>)>,
    detached: bool,
    position: Option<Pos2>,
}
impl Transport {
    pub fn busy(&self) -> bool {
        self.pending.is_some()
    }
    pub fn listen(&mut self, ctx: &Context) {
        self.position = std::env::var("QUIVI_DETACHED").ok().and_then(|value| {
            let (left, top) = value.split_once(',')?;
            Some(pos2(
                left.parse::<i32>().ok()? as f32,
                top.parse::<i32>().ok()? as f32,
            ))
        });
        self.detached = self.position.is_some();
        let (sender, receiver) = mpsc::channel();
        self.incoming = Some(receiver);
        let context = ctx.clone();
        std::thread::spawn(move || loop {
            if receive(&sender, &context).is_err() {
                std::thread::sleep(Duration::from_millis(100));
            }
        });
    }
}
impl Tabs {
    pub fn detached_start(&self) -> bool {
        self.transport.detached
    }
    pub(super) fn send_tab(
        &mut self,
        ctx: &Context,
        state: &mut State,
        index: usize,
        target: Target,
    ) {
        let document = self.slots[index].as_mut().unwrap_or(state);
        document.finish_batches();
        match Snapshot::take(document) {
            Ok(mut snapshot) => {
                if let Target::Existing(_, position) = &target {
                    snapshot.drop_position = *position;
                }
                let (sender, receiver) = mpsc::channel();
                self.transport.pending = Some((index, receiver));
                let context = ctx.clone();
                std::thread::spawn(move || {
                    let _ = sender.send(send(snapshot, target));
                    context.request_repaint();
                });
            }
            Err(error) => state.message = error.to_string(),
        }
    }
    pub(super) fn poll_transfers(&mut self, ctx: &Context, state: &mut State) {
        if let Some(position) = self.transport.position.take() {
            let origin = position / ctx.pixels_per_point() - vec2(72., 38.);
            ctx.send_viewport_cmd(ViewportCommand::OuterPosition(origin));
        }
        if let Some((index, receiver)) = self.transport.pending.take() {
            match receiver.try_recv() {
                Ok(Ok(())) => {
                    if self.slots.len() == 1 {
                        ctx.send_viewport_cmd(ViewportCommand::Close);
                    } else {
                        self.apply(state, Action::Close(index));
                    }
                }
                Ok(Err(error)) => {
                    state.message = format!("{} {error}", local("Could not move tab."))
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    state.message = local("Could not move tab.")
                }
                Err(mpsc::TryRecvError::Empty) => {
                    self.transport.pending = Some((index, receiver));
                    Modal::new(Id::new("moving tab")).show(ctx, |ui| {
                        ui.spinner();
                        ui.label(local("Moving tab…"));
                    });
                    ctx.request_repaint_after(Duration::from_millis(50));
                }
            }
        }
        if self.transport.busy() || self.drag.source.is_some() {
            return;
        }
        if let Some((mut incoming, position, answer)) = self
            .transport
            .incoming
            .as_ref()
            .and_then(|receiver| receiver.try_recv().ok())
        {
            incoming.inherit(state, false);
            incoming.load_tab();
            if self.transport.detached
                && self.slots.len() == 1
                && state.files.is_empty()
                && state.folder.is_none()
            {
                *state = *incoming;
            } else {
                self.slots.push(Some(*incoming));
                self.switch(state, self.slots.len() - 1);
                if let Some(point) = position.map(|position| position / ctx.pixels_per_point()) {
                    self.insert_at_pointer(point);
                }
            }
            self.transport.detached = false;
            self.reveal = true;
            ctx.send_viewport_cmd(ViewportCommand::Focus);
            let _ = answer.send(());
            ctx.request_repaint();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tab_transport_across_processes() -> Result<()> {
        if let Ok(target) = std::env::var("QUIVI_TEST_TAB_TARGET") {
            let mut state = State::default();
            let temp = tempfile::tempdir()?;
            let path = temp.path().join("Clipboard 001.png");
            image::RgbaImage::new(12, 8).save(&path)?;
            state.files = vec![path.clone()];
            state.clips.push(temp);
            state.board = true;
            state.zoom = 2.5;
            state.pan = vec2(300., -40.);
            state.opts.columns = 7;
            state.editor.add(Piece::new(path)?);
            return send(
                Snapshot::take(&state)?,
                Target::Existing(target.parse()?, None),
            );
        }
        let context = Context::default();
        let (sender, receiver) = mpsc::channel();
        let listener = std::thread::spawn(move || receive(&sender, &context));
        let mut child = std::process::Command::new(std::env::current_exe()?)
            .args([
                "--exact",
                "tabs::transfer::tests::tab_transport_across_processes",
            ])
            .env("QUIVI_TEST_TAB_TARGET", std::process::id().to_string())
            .spawn()?;
        let (document, _, ack) = receiver.recv_timeout(Duration::from_secs(15))?;
        ack.send(())?;
        listener.join().unwrap()?;
        assert!(child.wait()?.success());
        assert_eq!(document.zoom, 2.5);
        assert_eq!(document.opts.columns, 7);
        assert_eq!(document.pan, vec2(300., -40.));
        assert!(document.board);
        assert!(document.files[0].is_file());
        assert!(document.editor.uses_directory(document.clips[0].path()));
        Ok(())
    }
    #[test]
    fn transfer_requires_confirmation_before_closing() {
        let context = Context::default();
        let mut tabs = Tabs::default();
        let mut state = State::default();
        let (sender, receiver) = mpsc::channel();
        tabs.transport.pending = Some((0, receiver));
        sender.send(Err("cancelled".into())).unwrap();
        let failed = context.run(RawInput::default(), |ctx| {
            tabs.poll_transfers(ctx, &mut state)
        });
        assert!(!failed.viewport_output[&ViewportId::ROOT]
            .commands
            .iter()
            .any(|cmd| matches!(cmd, ViewportCommand::Close)));
        let (sender, receiver) = mpsc::channel();
        tabs.transport.pending = Some((0, receiver));
        sender.send(Ok(())).unwrap();
        let success = context.run(RawInput::default(), |ctx| {
            tabs.poll_transfers(ctx, &mut state)
        });
        assert!(success.viewport_output[&ViewportId::ROOT]
            .commands
            .iter()
            .any(|cmd| matches!(cmd, ViewportCommand::Close)));
    }
}
