use super::*;
use image::{
    codecs::{gif::GifDecoder, png::PngDecoder, webp::WebPDecoder},
    AnimationDecoder,
};
use std::{fs::File, io::BufReader, time::Duration};

pub fn frames(path: &Path) -> Result<Option<image::Frames<'static>>> {
    let reader = BufReader::new(File::open(path)?);
    Ok(
        match path
            .extension()
            .unwrap_or_default()
            .to_string_lossy()
            .to_ascii_lowercase()
            .as_str()
        {
            "gif" => Some(GifDecoder::new(reader)?.into_frames()),
            "webp" => {
                let decoder = WebPDecoder::new(reader)?;
                decoder.has_animation().then(|| decoder.into_frames())
            }
            "png" | "apng" => {
                let decoder = PngDecoder::new(reader)?;
                if decoder.is_apng()? {
                    Some(decoder.apng()?.into_frames())
                } else {
                    None
                }
            }
            _ => None,
        },
    )
}
fn stream(path: PathBuf, ctx: Context, tx: mpsc::SyncSender<(ColorImage, f64)>) -> Result<()> {
    let max = ctx.input(|input| input.max_texture_side.min(8192) as u32);
    loop {
        let Some(seq) = frames(&path)? else {
            return Ok(());
        };
        let mut count = 0;
        for frame in seq {
            let frame = frame?;
            let (numerator, denominator) = frame.delay().numer_denom_ms();
            let delay = (numerator as f64 / denominator.max(1) as f64 / 1000.).max(0.01);
            let mut im = frame.into_buffer();
            if im.width().max(im.height()) > max {
                im = image::DynamicImage::ImageRgba8(im)
                    .thumbnail(max, max)
                    .into_rgba8()
            }
            let pixels =
                ColorImage::from_rgba_unmultiplied([im.width() as _, im.height() as _], &im);
            if tx.send((pixels, delay)).is_err() {
                return Ok(());
            }
            ctx.request_repaint();
            count += 1;
        }
        if count < 2 {
            return Ok(());
        }
    }
}
#[derive(Default)]
pub struct Player {
    file: Option<PathBuf>,
    rx: Option<mpsc::Receiver<(ColorImage, f64)>>,
    texture: Option<TextureHandle>,
    due: f64,
    pub paused: bool,
    pub speed: f64,
    step: bool,
    restart: bool,
}
impl Player {
    pub fn advance(&mut self) {
        self.paused = true;
        self.step = true;
    }
    pub fn restart(&mut self) {
        self.restart = true;
    }
    pub fn available(&self) -> bool {
        self.rx.is_some()
    }
    pub fn tick(
        &mut self,
        ctx: &Context,
        file: Option<&PathBuf>,
        autoplay: bool,
    ) -> Option<TextureId> {
        let file = file.filter(|path| {
            matches!(
                path.extension()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .to_ascii_lowercase()
                    .as_str(),
                "gif" | "webp" | "png" | "apng"
            )
        });
        if self.file.as_ref() != file {
            let replay = self.restart;
            *self = Self::default();
            self.speed = 1.;
            if let Some(path) = file {
                self.paused = !autoplay && !replay;
                self.file = Some(path.clone());
                let path = path.clone();
                let ctx = ctx.clone();
                let (tx, rx) = mpsc::sync_channel(2);
                self.rx = Some(rx);
                std::thread::spawn(move || {
                    let _ = stream(path, ctx, tx);
                });
            }
        }
        if !self.paused || self.step || self.texture.is_none() {
            let now = ctx.input(|input| input.time);
            if let Some(rx) = &self.rx {
                if self.step || now >= self.due {
                    match rx.try_recv() {
                        Ok((pixels, delay)) => {
                            if let Some(texture) = &mut self.texture {
                                texture.set(pixels, TextureOptions::LINEAR)
                            } else {
                                self.texture = Some(ctx.load_texture(
                                    "animation",
                                    pixels,
                                    TextureOptions::LINEAR,
                                ))
                            }
                            self.due = now + delay / self.speed.max(0.1);
                            self.step = false;
                        }
                        Err(mpsc::TryRecvError::Disconnected) => self.rx = None,
                        Err(_) => {}
                    }
                }
                if self.due > now {
                    ctx.request_repaint_after(Duration::from_secs_f64(self.due - now))
                }
            }
        }
        self.texture.as_ref().map(|texture| texture.id())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn gif_frames_advance() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("test.gif");
        let mut enc = image::codecs::gif::GifEncoder::new(File::create(&path)?);
        for value in [0, 255] {
            enc.encode_frame(image::Frame::from_parts(
                image::RgbaImage::from_pixel(2, 2, image::Rgba([value, 0, 0, 255])),
                0,
                0,
                image::Delay::from_numer_denom_ms(90, 1),
            ))?
        }
        drop(enc);
        let decoded = frames(&path)?.unwrap().collect_frames()?;
        assert_eq!(decoded.len(), 2);
        assert_ne!(decoded[0].buffer(), decoded[1].buffer());
        assert_eq!(decoded[0].delay().numer_denom_ms(), (90, 1));
        let (tx, rx) = mpsc::sync_channel(2);
        let worker = std::thread::spawn(move || stream(path, Context::default(), tx));
        let (first, delay) = rx.recv_timeout(Duration::from_secs(2))?;
        assert_eq!(delay, 0.09);
        assert_ne!(
            first.pixels,
            rx.recv_timeout(Duration::from_secs(2))?.0.pixels
        );
        assert_eq!(
            first.pixels,
            rx.recv_timeout(Duration::from_secs(2))?.0.pixels
        );
        drop(rx);
        worker.join().unwrap()?;
        Ok(())
    }
}
