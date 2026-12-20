use super::*;
use std::time::Duration;

struct Preview {
    texture: TextureHandle,
    selected: bool,
    millis: u32,
}
type FrameResult = Result<(ColorImage, u32)>;
pub struct Picker {
    path: PathBuf,
    directory: PathBuf,
    previews: Vec<Preview>,
    input: Option<mpsc::Receiver<FrameResult>>,
    saving: Option<mpsc::Receiver<Result<usize>>>,
    note: String,
    resume: bool,
    exported: bool,
}
fn save_frames(source: &Path, directory: &Path, selected: &[bool]) -> Result<usize> {
    let frames = playback::frames(source)?.ok_or("Animation unavailable")?;
    let stem = source.file_stem().unwrap_or_default().to_string_lossy();
    let mut saved = 0;
    for (index, frame) in frames.enumerate() {
        let frame = frame?;
        if !selected.get(index).copied().unwrap_or(false) {
            continue;
        }
        let path = layout::available_path(&directory.join(format!("{stem}-{:04}.png", index + 1)))?;
        let mut temporary = tempfile::NamedTempFile::new_in(directory)?;
        frame
            .into_buffer()
            .write_to(&mut temporary, image::ImageFormat::Png)?;
        temporary.persist_noclobber(path)?;
        saved += 1;
    }
    Ok(saved)
}
impl Picker {
    fn new(ctx: &Context, path: PathBuf, directory: PathBuf, resume: bool) -> Self {
        let (sender, receiver) = mpsc::sync_channel(8);
        let source = path.clone();
        let context = ctx.clone();
        std::thread::spawn(move || {
            let result = (|| -> Result<()> {
                for frame in playback::frames(&source)?.ok_or("Animation unavailable")? {
                    let frame = frame?;
                    let (numerator, denominator) = frame.delay().numer_denom_ms();
                    let preview = image::DynamicImage::ImageRgba8(frame.into_buffer())
                        .thumbnail(112, 94)
                        .into_rgba8();
                    let pixels = ColorImage::from_rgba_unmultiplied(
                        [preview.width() as usize, preview.height() as usize],
                        &preview,
                    );
                    if sender
                        .send(Ok((pixels, numerator / denominator.max(1))))
                        .is_err()
                    {
                        break;
                    }
                    context.request_repaint();
                }
                Ok(())
            })();
            if let Err(error) = result {
                let _ = sender.send(Err(error));
            }
            drop(sender);
            context.request_repaint();
        });
        Self {
            path,
            directory,
            previews: vec![],
            input: Some(receiver),
            saving: None,
            note: String::new(),
            resume,
            exported: false,
        }
    }
    fn show(&mut self, ctx: &Context) -> bool {
        for _ in 0..16 {
            let Some(receiver) = &self.input else { break };
            match receiver.try_recv() {
                Ok(Ok((image, millis))) => self.previews.push(Preview {
                    texture: ctx.load_texture("frame", image, TextureOptions::LINEAR),
                    selected: false,
                    millis,
                }),
                Ok(Err(error)) => self.note = error.to_string(),
                Err(mpsc::TryRecvError::Disconnected) => self.input = None,
                Err(mpsc::TryRecvError::Empty) => break,
            }
        }
        if let Some(receiver) = &self.saving {
            match receiver.try_recv() {
                Ok(result) => {
                    self.exported |= result.is_ok();
                    self.note = result.map_or_else(
                        |error| error.to_string(),
                        |count| {
                            format!(
                                "{} · {count} · {}",
                                local("Saved"),
                                self.directory.display()
                            )
                        },
                    );
                    self.saving = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.saving = None;
                    self.note = local("Export interrupted");
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        let mut close = false;
        let modal = Modal::new(Id::new("animation-frames")).show(ctx, |ui| {
            let columns = ((ctx.screen_rect().width() * 0.8 / 124.) as usize).clamp(1, 6);
            ui.set_width(columns as f32 * 124.);
            ui.horizontal(|ui| {
                ui.heading(local("Animation frames"));
                if self.input.is_some() || self.saving.is_some() {
                    ui.spinner();
                    ctx.request_repaint_after(Duration::from_millis(50));
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    close = ui
                        .add_enabled(self.saving.is_none(), Button::new("×"))
                        .clicked();
                });
            });
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(self.input.is_none(), Button::new(local("Select all")))
                    .clicked()
                {
                    for entry in &mut self.previews {
                        entry.selected = true;
                    }
                }
                if ui.button(local("Clear")).clicked() {
                    for entry in &mut self.previews {
                        entry.selected = false;
                    }
                }
                let count = self.previews.iter().filter(|entry| entry.selected).count();
                ui.label(format!("{count} / {}", self.previews.len()));
                if ui
                    .add_enabled(
                        count > 0 && self.saving.is_none(),
                        Button::new(local("Save frames…")),
                    )
                    .clicked()
                {
                    if let Some(destination) = FileDialog::new()
                        .set_directory(&self.directory)
                        .pick_folder()
                    {
                        self.directory = destination.clone();
                        let selected: Vec<_> =
                            self.previews.iter().map(|entry| entry.selected).collect();
                        let source = self.path.clone();
                        let (sender, receiver) = mpsc::channel();
                        self.saving = Some(receiver);
                        let context = ctx.clone();
                        std::thread::spawn(move || {
                            let _ = sender.send(save_frames(&source, &destination, &selected));
                            context.request_repaint();
                        });
                    }
                }
            });
            ui.add(Label::new(&self.note).truncate())
                .on_hover_text(&self.note);
            ScrollArea::vertical()
                .max_height(ctx.screen_rect().height() * 0.6)
                .show_rows(
                    ui,
                    122.,
                    self.previews.len().div_ceil(columns),
                    |ui, range| {
                        for row in range {
                            ui.horizontal(|ui| {
                                for index in
                                    row * columns..((row + 1) * columns).min(self.previews.len())
                                {
                                    let entry = &mut self.previews[index];
                                    let (rect, response) =
                                        ui.allocate_exact_size(vec2(116., 122.), Sense::click());
                                    if response.clicked() {
                                        entry.selected = !entry.selected;
                                    }
                                    ui.painter().rect_filled(
                                        rect,
                                        6.,
                                        if entry.selected {
                                            ui.visuals().selection.bg_fill
                                        } else {
                                            ui.visuals().widgets.inactive.bg_fill
                                        },
                                    );
                                    let size = entry.texture.size_vec2();
                                    let dst =
                                        Rect::from_center_size(rect.center() - vec2(0., 10.), size);
                                    ui.painter().image(
                                        entry.texture.id(),
                                        dst,
                                        Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                                        Color32::WHITE,
                                    );
                                    ui.painter().text(
                                        rect.center_bottom() - vec2(0., 13.),
                                        Align2::CENTER_CENTER,
                                        format!("#{} · {} ms", index + 1, entry.millis),
                                        FontId::proportional(12.),
                                        ui.visuals().text_color(),
                                    );
                                }
                            });
                        }
                    },
                );
        });
        (close || modal.should_close()) && self.saving.is_none()
    }
}
impl State {
    pub fn gif_controls(&mut self, ctx: &Context, view: Rect) {
        let Some(path) = self
            .current()
            .filter(|path| library::extension(path) == "gif")
        else {
            return;
        };
        if self.board || view.height() < 200. || self.overlay.is_some() {
            return;
        }
        Area::new(Id::new("gif-tools"))
            .pivot(Align2::CENTER_BOTTOM)
            .fixed_pos(view.center_bottom() - vec2(0., 67.))
            .movable(false)
            .show(ctx, |ui| {
                Frame::NONE
                    .fill(Color32::from_rgb(34, 39, 47))
                    .corner_radius(12)
                    .inner_margin(6)
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            if ui
                                .button(local(if self.player.paused { "Play" } else { "Pause" }))
                                .clicked()
                            {
                                self.player.paused = !self.player.paused;
                            }
                            if ui.button("▷|").on_hover_text(local("Next frame")).clicked() {
                                self.player.advance();
                            }
                            if ui.button("↺").on_hover_text(local("Restart")).clicked() {
                                self.player = Default::default();
                                self.player.restart();
                                ctx.request_repaint();
                            }
                            if view.width() > 300. {
                                ui.add(
                                    DragValue::new(&mut self.player.speed)
                                        .speed(0.05)
                                        .range(0.1..=4.)
                                        .suffix("×"),
                                );
                            }
                            if ui.button(local("Frames…")).clicked() {
                                let directory = self
                                    .archive
                                    .as_deref()
                                    .unwrap_or(&path)
                                    .parent()
                                    .unwrap_or(Path::new("."))
                                    .to_owned();
                                self.frames =
                                    Some(Picker::new(ctx, path, directory, !self.player.paused));
                                self.player.paused = true;
                            }
                        });
                    });
            });
    }
    pub fn frame_dialog(&mut self, ctx: &Context) {
        if let Some(picker) = &mut self.frames {
            if picker.show(ctx) {
                if picker.resume {
                    self.player.paused = false;
                }
                let refresh = picker.exported && self.folder.as_ref() == Some(&picker.directory);
                self.frames = None;
                if refresh {
                    self.restart_scan(false);
                }
            }
        }
    }
}

#[test]
fn selected_frames_export_original_pixels_and_keep_existing_files() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let path = temp.path().join("motion.gif");
    let mut encoder = image::codecs::gif::GifEncoder::new(std::fs::File::create(&path)?);
    for value in [0, 255, 0] {
        encoder.encode_frame(image::Frame::new(image::RgbaImage::from_pixel(
            123,
            97,
            image::Rgba([value, 0, 0, 255]),
        )))?;
    }
    drop(encoder);
    for _ in 0..2 {
        assert_eq!(save_frames(&path, temp.path(), &[false, true, false])?, 1);
    }
    let output = image::open(temp.path().join("motion-0002.png"))?.into_rgba8();
    assert_eq!(output.dimensions(), (123, 97));
    assert_eq!(output[(0, 0)][0], 255);
    assert!(temp.path().join("motion-0002 (2).png").exists());
    assert!(!temp.path().join("motion-0001.png").exists());
    Ok(())
}
