use super::*;
use std::io::Read;
use std::os::windows::process::CommandExt;
use std::process::{Command, Stdio};

pub fn supported_archive(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| {
            matches!(
                ext.to_ascii_lowercase().as_str(),
                "zip" | "cbz" | "rar" | "cbr"
            )
        })
}

fn unpack(archive: &Path, cancelled: &std::sync::atomic::AtomicBool) -> Result<tempfile::TempDir> {
    let extension = archive
        .extension()
        .unwrap_or_default()
        .to_string_lossy()
        .to_lowercase();
    if matches!(extension.as_str(), "zip" | "cbz") {
        return extract(archive);
    }
    let executable = ["ProgramW6432", "ProgramFiles", "ProgramFiles(x86)"]
        .into_iter()
        .filter_map(std::env::var_os)
        .map(|root| PathBuf::from(root).join("7-Zip/7z.exe"))
        .find(|path| path.is_file())
        .ok_or("Install 7-Zip to open RAR and CBR files.")?;
    let run = || {
        let mut command = Command::new(&executable);
        command
            .creation_flags(0x08000000)
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .stdout(Stdio::piped());
        command
    };
    let listing = run()
        .args(["l", "-ba", "-slt", "-sccUTF-8", "--"])
        .arg(archive)
        .output()?;
    if !listing.status.success() {
        return Err("Cannot list this RAR archive.".into());
    }
    let listing = String::from_utf8(listing.stdout)?;
    let directory = tempfile::tempdir()?;
    let mut remaining = 4_000_000_000u64;
    for (index, entry) in listing
        .lines()
        .filter_map(|line| line.strip_prefix("Path = "))
        .enumerate()
    {
        if cancelled.load(std::sync::atomic::Ordering::Relaxed) {
            return Err("Cancelled".into());
        }
        let path = Path::new(entry);
        if !supported(path) {
            continue;
        }
        let filename = path
            .file_name()
            .ok_or("Invalid archive entry")?
            .to_string_lossy();
        if filename.contains([':', '*', '?']) {
            continue;
        }
        let target = directory.path().join(format!("{index}_{filename}"));
        let mut file = std::fs::File::create(target)?;
        // Read a single member on stdout. Archive paths never determine the destination.
        let mut child = run()
            .args(["e", "-so", "-spd", "-y", "--"])
            .arg(archive)
            .arg(entry)
            .spawn()?;
        let copied = std::io::copy(
            &mut child.stdout.take().unwrap().take(remaining + 1),
            &mut file,
        );
        if !matches!(copied,Ok(bytes) if bytes<=remaining) {
            let _ = child.kill();
        }
        let status = child.wait()?;
        remaining = remaining
            .checked_sub(copied?)
            .ok_or("Archive exceeds 4 GB.")?;
        if !status.success() {
            return Err("Cannot decode this RAR page. Check for encryption or damage.".into());
        }
    }
    Ok(directory)
}
#[test]
fn archive_bookmarks_survive_reopening() -> Result<()> {
    use std::io::Write;
    let directory = tempfile::tempdir()?;
    let archive = directory.path().join("comic.cbz");
    let mut writer = zip::ZipWriter::new(std::fs::File::create(&archive)?);
    for filename in ["page01.png", "page02.png"] {
        writer.start_file(filename, zip::write::SimpleFileOptions::default())?;
        writer.write_all(include_bytes!("../tests/sample.png"))?;
    }
    writer.finish()?;
    let mut state = State::default();
    state.open(vec![archive.clone()]);
    state.wait_for_archive()?;
    state.select(1);
    state.command("Add placeholder", &Context::default());
    let saved = state.opts.marks.last().unwrap().clone();
    assert_eq!(saved.parent(), Some(archive.as_path()));
    let mut reopened = State::default();
    reopened.open(vec![saved]);
    reopened.wait_for_archive()?;
    assert_eq!(reopened.index, 1);
    reopened.parent();
    reopened.finish_scan()?;
    assert!(reopened.dirs.contains(&archive));
    Ok(())
}

use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};
pub struct Job {
    archive: PathBuf,
    page: Option<std::ffi::OsString>,
    receiver: mpsc::Receiver<Result<tempfile::TempDir>>,
    cancel: Arc<AtomicBool>,
}
impl Job {
    pub fn start(archive: PathBuf, page: Option<std::ffi::OsString>) -> Self {
        let cancel = Arc::new(AtomicBool::new(false));
        let flag = cancel.clone();
        let (sender, receiver) = mpsc::channel();
        let source = archive.clone();
        std::thread::spawn(move || {
            let _ = sender.send(unpack(&source, &flag));
        });
        Self {
            archive,
            page,
            receiver,
            cancel,
        }
    }
}
impl Drop for Job {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed)
    }
}
impl State {
    fn complete_archive(&mut self, job: Job, dir: tempfile::TempDir) {
        let first = dir.path().to_owned();
        self.archives.push(dir);
        self.open_entries(
            vec![first.clone()],
            first,
            Some(job.archive.clone()),
            job.page.clone(),
        );
    }
    #[cfg(test)]
    fn wait_for_archive(&mut self) -> Result<()> {
        let job = self.loading.take().unwrap();
        let directory = job
            .receiver
            .recv_timeout(std::time::Duration::from_secs(8))??;
        self.complete_archive(job, directory);
        self.finish_scan()
    }
    pub fn archive_progress(&mut self, ctx: &Context, focused: bool) {
        let Some(job) = self.loading.take() else {
            return;
        };
        match job.receiver.try_recv() {
            Ok(Ok(directory)) => self.complete_archive(job, directory),
            Ok(Err(error)) => self.message = error.to_string(),
            Err(mpsc::TryRecvError::Disconnected) => {
                self.message = "Archive reader stopped.".into()
            }
            Err(mpsc::TryRecvError::Empty) => {
                if !focused {
                    self.loading = Some(job);
                    ctx.request_repaint_after(std::time::Duration::from_millis(32));
                    return;
                }
                let mut cancel = false;
                let response = Modal::new(Id::new("archive-progress")).show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(name(&job.archive));
                        cancel = ui.button(local("Cancel")).clicked();
                    });
                });
                if !cancel && !response.should_close() {
                    self.loading = Some(job);
                    ctx.request_repaint_after(std::time::Duration::from_millis(32));
                }
            }
        }
    }
}
#[test]
fn rar_decoding() -> Result<()> {
    let Some(path) = std::env::var_os("QUIVI_TEST_CBR") else {
        return Ok(());
    };
    let mut state = State::default();
    state.open(vec![PathBuf::from(path)]);
    state.wait_for_archive()?;
    assert_eq!(dimensions(&state.current().unwrap())?, (70, 28));
    Ok(())
}
