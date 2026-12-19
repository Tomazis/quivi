use super::*;
use image::Pixel;
use std::os::windows::ffi::OsStrExt;
use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXSCREEN, SM_CYSCREEN};

pub struct Wallpaper {
    pub path: PathBuf,
    mode: usize,
    zoom: f32,
    pan: Vec2,
    color: [u8; 3],
    screen: Vec2,
}
impl Wallpaper {
    pub fn new(path: PathBuf) -> Self {
        let screen = unsafe {
            vec2(
                GetSystemMetrics(SM_CXSCREEN) as f32,
                GetSystemMetrics(SM_CYSCREEN) as f32,
            )
        };
        Self {
            path,
            mode: 0,
            zoom: 1.,
            pan: Vec2::ZERO,
            color: [24, 24, 24],
            screen,
        }
    }
    fn rect(&self, size: Vec2) -> Rect {
        let ratios = self.screen / size;
        let scale = match self.mode {
            0 => ratios.min_elem(),
            1 => ratios.max_elem(),
            _ => 1.,
        };
        let extent = if self.mode == 4 {
            self.screen
        } else {
            size * scale
        } * self.zoom;
        Rect::from_center_size(Pos2::ZERO + self.screen * 0.5 + self.pan, extent)
    }
    fn preview(&mut self, ui: &mut Ui, texture: TextureId, size: Vec2) {
        let factor = (442. / self.screen.x).min(270. / self.screen.y);
        let (view, response) = ui.allocate_exact_size(self.screen * factor, Sense::drag());
        if response.dragged() {
            self.pan += response.drag_delta() / factor
        }
        if response.hovered() {
            self.zoom = (self.zoom * (ui.input(|input| input.smooth_scroll_delta.y) * 0.004).exp())
                .clamp(0.1, 8.);
        }
        let paint = ui.painter_at(view);
        paint.rect_filled(
            view,
            0.,
            Color32::from_rgb(self.color[0], self.color[1], self.color[2]),
        );
        let rect = self.rect(size);
        let origin = view.min + rect.min.to_vec2() * factor;
        let extent = rect.size() * factor;
        let uv = Rect::from_min_max(Pos2::ZERO, pos2(1., 1.));
        if self.mode == 3 {
            if extent.min_elem() < 2. {
                paint.text(
                    view.center(),
                    Align2::CENTER_CENTER,
                    "…",
                    FontId::default(),
                    Color32::WHITE,
                );
                return;
            }
            let start = vec2(
                (origin.x - view.left()).rem_euclid(extent.x),
                (origin.y - view.top()).rem_euclid(extent.y),
            ) - extent;
            for row in 0..=(view.height() / extent.y).ceil() as usize {
                for column in 0..=(view.width() / extent.x).ceil() as usize {
                    paint.image(
                        texture,
                        Rect::from_min_size(
                            view.min + start + extent * vec2(column as f32, row as f32),
                            extent,
                        ),
                        uv,
                        Color32::WHITE,
                    );
                }
            }
        } else {
            paint.image(
                texture,
                Rect::from_min_size(origin, extent),
                uv,
                Color32::WHITE,
            );
        }
    }
    fn render(&self) -> Result<image::RgbImage> {
        let source = decode_file(&self.path)?.into_rgba8();
        let size = vec2(source.width() as f32, source.height() as f32);
        let rect = self.rect(size);
        let background = image::Rgba([self.color[0], self.color[1], self.color[2], 255]);
        Ok(image::RgbImage::from_fn(
            self.screen.x as u32,
            self.screen.y as u32,
            |column, row| {
                let mut relative =
                    (pos2(column as f32 + 0.5, row as f32 + 0.5) - rect.min) / rect.size();
                if self.mode == 3 {
                    relative = vec2(relative.x.rem_euclid(1.), relative.y.rem_euclid(1.));
                }
                let mut pixel = background;
                if relative.min_elem() >= 0. && relative.max_elem() < 1. {
                    let position = (relative * size - Vec2::splat(0.5))
                        .clamp(Vec2::ZERO, size - Vec2::splat(1.));
                    if let Some(sample) =
                        image::imageops::interpolate_bilinear(&source, position.x, position.y)
                    {
                        pixel.blend(&sample);
                    }
                }
                pixel.to_rgb()
            },
        ))
    }
    fn apply(&self) -> Result<()> {
        use windows::{
            core::PCWSTR,
            Win32::{System::Com::*, UI::Shell::*},
        };
        let out = preference()
            .ok_or("Settings directory unavailable")?
            .with_file_name("wallpaper.bmp");
        std::fs::create_dir_all(out.parent().unwrap())?;
        self.render()?.save(&out)?;
        let wide = out.as_os_str().encode_wide().chain([0]).collect::<Vec<_>>();
        unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED)?;
            let result = (|| -> windows::core::Result<()> {
                let desktop: IDesktopWallpaper =
                    CoCreateInstance(&DesktopWallpaper, None, CLSCTX_ALL)?;
                desktop.SetWallpaper(PCWSTR::null(), PCWSTR(wide.as_ptr()))?;
                desktop.SetPosition(DWPOS_CENTER)
            })();
            CoUninitialize();
            result?;
        }
        Ok(())
    }
}
impl State {
    pub fn wallpaper_dialog(&mut self, ctx: &Context, cache: &mut Cache) {
        let Some(mut wallpaper) = self.wallpaper.take() else {
            return;
        };
        let mut accept = false;
        let mut cancel = false;
        let modal = Modal::new(Id::new("wallpaper")).show(ctx, |ui| {
            ui.set_max_width(470.);
            ui.heading(self.tr("Set as wallpaper..."));
            let ready = match cache.get(&wallpaper.path, false) {
                Some(Ok((texture, size, _))) => {
                    wallpaper.preview(ui, texture.id(), size);
                    true
                }
                Some(Err(error)) => {
                    ui.label(error);
                    false
                }
                None => {
                    ui.spinner();
                    false
                }
            };
            ui.horizontal_wrapped(|ui| {
                for (index, title) in ["Fit", "Fill", "Center", "Tile", "Stretch"]
                    .iter()
                    .enumerate()
                {
                    if ui
                        .selectable_value(&mut wallpaper.mode, index, self.tr(title))
                        .clicked()
                    {
                        wallpaper.pan = Vec2::ZERO;
                        wallpaper.zoom = 1.;
                    }
                }
            });
            ui.horizontal(|ui| {
                ui.color_edit_button_srgb(&mut wallpaper.color);
                ui.add(
                    Slider::new(&mut wallpaper.zoom, 0.1..=8.)
                        .logarithmic(true)
                        .text(self.tr("Zoom")),
                );
                if ui.button(self.tr("Reset")).clicked() {
                    wallpaper.pan = Vec2::ZERO;
                    wallpaper.zoom = 1.;
                }
            });
            ui.horizontal(|ui| {
                cancel = ui.button(self.tr("Cancel")).clicked();
                accept = ui
                    .add_enabled(ready, Button::new(self.tr("Set wallpaper")))
                    .clicked();
            });
        });
        if accept {
            if let Err(error) = wallpaper.apply() {
                self.message = error.to_string()
            }
        } else if !cancel && !modal.should_close() {
            self.wallpaper = Some(wallpaper)
        }
    }
}
#[test]
fn preview_layout() -> Result<()> {
    let mut wallpaper = Wallpaper::new("tests/sample.png".into());
    wallpaper.screen = vec2(100., 100.);
    let fit = wallpaper.render()?;
    assert_eq!(fit.get_pixel(0, 0).0, wallpaper.color);
    wallpaper.mode = 3;
    assert_eq!(wallpaper.render()?.dimensions(), (100, 100));
    Ok(())
}
