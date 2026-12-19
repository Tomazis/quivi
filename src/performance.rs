use super::*;
use std::time::{Duration, Instant};
use windows::Win32::{
    Foundation::FILETIME,
    System::{ProcessStatus::*, Threading::*},
};

struct Sample {
    when: Instant,
    cpu: u64,
    ram: usize,
    read: u64,
    written: u64,
}
fn sample() -> windows::core::Result<Sample> {
    let mut memory = PROCESS_MEMORY_COUNTERS::default();
    let mut counters = IO_COUNTERS::default();
    let mut created = FILETIME::default();
    let mut exited = FILETIME::default();
    let mut kernel = FILETIME::default();
    let mut user = FILETIME::default();
    unsafe {
        let process = GetCurrentProcess();
        GetProcessMemoryInfo(
            process,
            &mut memory,
            std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
        )?;
        GetProcessIoCounters(process, &mut counters)?;
        GetProcessTimes(process, &mut created, &mut exited, &mut kernel, &mut user)?;
    }
    let ticks = |time: FILETIME| ((time.dwHighDateTime as u64) << 32) | time.dwLowDateTime as u64;
    Ok(Sample {
        when: Instant::now(),
        cpu: ticks(kernel) + ticks(user),
        ram: memory.WorkingSetSize,
        read: counters.ReadTransferCount,
        written: counters.WriteTransferCount,
    })
}
#[derive(Default)]
pub struct Performance {
    pub open: bool,
    previous: Option<Sample>,
    cpu: f64,
    read: f64,
    written: f64,
}
impl Performance {
    pub fn show(&mut self, ctx: &Context, cache: &Cache) {
        if !self.open {
            self.previous = None;
            return;
        }
        let interval = Duration::from_millis(750);
        if self
            .previous
            .as_ref()
            .is_none_or(|old| old.when.elapsed() >= interval)
        {
            if let Ok(now) = sample() {
                if let Some(old) = &self.previous {
                    let seconds = now.when.duration_since(old.when).as_secs_f64();
                    let cores = std::thread::available_parallelism().map_or(1, usize::from) as f64;
                    self.cpu = now.cpu.saturating_sub(old.cpu) as f64 / 100000. / seconds / cores;
                    self.read = now.read.saturating_sub(old.read) as f64 / 1048576. / seconds;
                    self.written =
                        now.written.saturating_sub(old.written) as f64 / 1048576. / seconds;
                }
                self.previous = Some(now)
            }
        }
        ctx.request_repaint_after(interval);
        let (thumbnails, thumbnail_bytes) = cache.thumbnail_usage();
        let (previews, small_bytes, images, large_bytes, busy) = cache.usage();
        Window::new(local("Performance"))
            .open(&mut self.open)
            .resizable(false)
            .show(ctx, |ui| {
                Grid::new("performance-grid")
                    .striped(true)
                    .spacing(vec2(24., 7.))
                    .show(ui, |ui| {
                        let mut row = |label: &str, value: String| {
                            ui.label(local(label));
                            ui.monospace(value);
                            ui.end_row();
                        };
                        if let Some(snapshot) = &self.previous {
                            row("RAM", format!("{:.1} MiB", snapshot.ram as f64 / 1048576.));
                            row("CPU", format!("{:.1}%", self.cpu));
                            row("Read", format!("{:.2} MiB/s", self.read));
                            row("Write", format!("{:.2} MiB/s", self.written));
                        }
                        row(
                            "Previews",
                            format!("{previews} · {:.1} MiB", small_bytes as f64 / 1048576.),
                        );
                        row(
                            "Full size",
                            format!("{images} · {:.1} MiB", large_bytes as f64 / 1048576.),
                        );
                        row(
                            "Thumbnails",
                            format!(
                                "{thumbnails} · {:.1} MiB",
                                thumbnail_bytes as f64 / 1048576.
                            ),
                        );
                        row("Pending", busy.to_string());
                        row("Decoded", cache.decoded.to_string());
                        row(
                            "Cache hits",
                            format!(
                                "{:.1}%",
                                100. * cache.hits as f64
                                    / (cache.hits + cache.misses).max(1) as f64
                            ),
                        );
                    });
                ui.weak(local("Process I/O includes cached reads."));
            });
    }
}
