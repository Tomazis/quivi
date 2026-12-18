use eframe::egui::*;

pub fn window_icon() -> IconData {
    let pixels = image::load_from_memory(include_bytes!("../resources/icons/256x256/quivi.png"))
        .expect("Bundled Quivi logo")
        .into_rgba8();
    IconData {
        width: pixels.width(),
        height: pixels.height(),
        rgba: pixels.into_raw(),
    }
}

#[derive(Clone, Copy)]
pub enum Icon {
    Parent,
    Folder,
    AddFavorite,
    RemoveFavorite,
    View,
}

impl Icon {
    pub fn image(self, ui: &Ui) -> Image<'static> {
        let bytes: &[u8] = match self {
            Self::Parent => include_bytes!("../resources/folder_green_up.png"),
            Self::Folder => include_bytes!("../resources/folder_yellow_open.png"),
            Self::AddFavorite => include_bytes!("../resources/folder_yellow_add_favorite.png"),
            Self::RemoveFavorite => {
                include_bytes!("../resources/folder_yellow_remove_favorite.png")
            }
            Self::View => include_bytes!("../resources/view_icon.png"),
        };
        let key = Id::new(("quivi_icon", self as usize));
        let texture = ui
            .ctx()
            .data(|data| data.get_temp::<TextureHandle>(key))
            .unwrap_or_else(|| {
                let pixels = image::load_from_memory(bytes)
                    .expect("Bundled menu icon")
                    .into_rgba8();
                let size = [pixels.width() as usize, pixels.height() as usize];
                let texture = ui.ctx().load_texture(
                    "quivi_icon",
                    ColorImage::from_rgba_unmultiplied(size, &pixels),
                    TextureOptions::LINEAR,
                );
                ui.ctx()
                    .data_mut(|data| data.insert_temp(key, texture.clone()));
                texture
            });
        Image::new((texture.id(), Vec2::splat(16.)))
    }
}
