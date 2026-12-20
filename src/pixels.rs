use super::*;
use image::RgbaImage;

pub struct Overlay {
    path: PathBuf,
    texture: TextureHandle,
    fraction: Vec2,
}
impl Overlay {
    pub fn applies(&self, path: &Path) -> bool {
        self.path == path
    }
    pub fn paint(&self, painter: &Painter, rect: Rect, rotation: usize) {
        let mut mesh = Mesh::with_texture(self.texture.id());
        mesh.add_rect_with_uv(
            Rect::from_min_size(rect.min, rect.size() * self.fraction),
            Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
            Color32::WHITE,
        );
        mesh.rotate(
            emath::Rot2::from_angle(rotation as f32 * std::f32::consts::FRAC_PI_2),
            rect.center(),
        );
        painter.add(Shape::mesh(mesh));
    }
}
struct Report {
    mask: ColorImage,
    fractions: [Vec2; 2],
    dimensions: [usize; 2],
    matches: usize,
}
fn matches(first: &image::Rgba<u8>, second: &image::Rgba<u8>, tolerance: u8) -> bool {
    let premultiply = |channel: u8, alpha: u8| ((channel as u16 * alpha as u16 + 127) / 255) as u8;
    first[3].abs_diff(second[3]) <= tolerance
        && (0..3).all(|channel| {
            premultiply(first[channel], first[3]).abs_diff(premultiply(second[channel], second[3]))
                <= tolerance
        })
}
fn compare(first: &RgbaImage, second: &RgbaImage, tolerance: u8) -> Report {
    let width = first.width().min(second.width()) as usize;
    let height = first.height().min(second.height()) as usize;
    let block = width.max(height).div_ceil(2048).max(1);
    let dimensions = [width.div_ceil(block), height.div_ceil(block)];
    let mut mask = ColorImage::new(dimensions, Color32::TRANSPARENT);
    let mut total = 0;
    for row in 0..dimensions[1] {
        for column in 0..dimensions[0] {
            let mut count = 0;
            let mut similar = 0;
            for vertical in row * block..height.min((row + 1) * block) {
                for horizontal in column * block..width.min((column + 1) * block) {
                    let point = (horizontal as u32, vertical as u32);
                    similar += usize::from(matches(&first[point], &second[point], tolerance));
                    count += 1;
                }
            }
            total += similar;
            let coverage = (similar * 255 / count) as u8;
            mask[(column, row)] =
                Color32::from_rgba_unmultiplied(255 - coverage, coverage, 60, 106);
        }
    }
    let fraction = |image: &RgbaImage| {
        vec2(
            width as f32 / image.width() as f32,
            height as f32 / image.height() as f32,
        )
    };
    Report {
        mask,
        fractions: [fraction(first), fraction(second)],
        dimensions: [width, height],
        matches: total,
    }
}
#[derive(Default)]
pub struct Comparison {
    pub open: bool,
    tolerance: u8,
    running: Option<mpsc::Receiver<Result<Report>>>,
    key: Option<([PathBuf; 2], u8)>,
    summary: String,
}
impl Comparison {
    pub fn key_reset(&mut self) {
        self.key = None;
    }
    pub fn show(&mut self, ctx: &Context, first: &mut State, second: &mut State) {
        if first.folder_load.changed {
            self.key_reset();
        }
        if std::mem::take(&mut first.pixel_request) {
            self.open = !self.open;
        }
        if !self.open {
            first.overlay = None;
            second.overlay = None;
            self.key = None;
            return;
        }
        let (Some(left), Some(right)) = (first.current(), second.current()) else {
            self.open = false;
            first.overlay = None;
            second.overlay = None;
            self.key = None;
            first.message = local("Select two images");
            return;
        };
        let paths = [left, right];
        let tolerance = self.tolerance;
        let key = (paths.clone(), tolerance);
        if self.key.as_ref() != Some(&key) {
            first.overlay = None;
            second.overlay = None;
            if self.running.is_none() {
                let (sender, receiver) = mpsc::channel();
                self.running = Some(receiver);
                self.key = Some(key.clone());
                let context = ctx.clone();
                std::thread::spawn(move || {
                    let result = (|| -> Result<Report> {
                        let left = decode_file(&paths[0])?.into_rgba8();
                        let right = decode_file(&paths[1])?.into_rgba8();
                        Ok(compare(&left, &right, tolerance))
                    })();
                    let _ = sender.send(result);
                    context.request_repaint();
                });
            }
        }
        if let Some(result) = self.running.as_ref().map(|receiver| receiver.try_recv()) {
            match result {
                Err(mpsc::TryRecvError::Empty) => {}
                result => {
                    self.running = None;
                    ctx.request_repaint();
                    if self.key.as_ref() == Some(&key) {
                        match result {
                            Ok(Ok(report)) => {
                                let [width, height] = report.dimensions;
                                self.summary = format!(
                                    "{:.2}% · {width} × {height} px",
                                    report.matches as f64 * 100. / (width * height) as f64
                                );
                                let texture = ctx.load_texture(
                                    "pixel matches",
                                    report.mask,
                                    TextureOptions::NEAREST,
                                );
                                for (index, state) in [first, second].into_iter().enumerate() {
                                    state.overlay = Some(Overlay {
                                        path: key.0[index].clone(),
                                        texture: texture.clone(),
                                        fraction: report.fractions[index],
                                    });
                                }
                            }
                            Ok(Err(error)) => self.summary = error.to_string(),
                            Err(_) => self.summary = local("Comparison interrupted"),
                        }
                    }
                }
            }
        }
        Window::new(local("Compare pixels"))
            .id(Id::new("pixel-window"))
            .open(&mut self.open)
            .resizable(false)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.colored_label(Color32::LIGHT_GREEN, local("Matching"));
                    ui.colored_label(Color32::LIGHT_RED, local("Different"));
                    if self.running.is_some() {
                        ui.spinner();
                    } else {
                        ui.strong(&self.summary);
                    }
                });
                ui.add(Slider::new(&mut self.tolerance, 0..=255).text(local("Tolerance")));
                ui.weak(local("Top-left overlap · First frame"));
            });
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_alpha_overlap_and_threshold() {
        let mut first = RgbaImage::new(4, 1);
        let mut second = RgbaImage::new(3, 1);
        first[(0, 0)] = image::Rgba([255, 0, 0, 0]);
        first[(1, 0)] = image::Rgba([0, 5, 0, 255]);
        second[(1, 0)] = image::Rgba([0, 0, 0, 255]);
        second[(2, 0)] = image::Rgba([255; 4]);
        let result = compare(&first, &second, 0);
        assert_eq!(result.matches, 1);
        assert_eq!(result.fractions[0], vec2(0.75, 1.));
        assert_eq!(compare(&first, &second, 5).matches, 2);
    }
}
