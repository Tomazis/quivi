use super::*;

// Keep the standard UI and monospace fonts first. Ask Windows fonts for
// characters missing in both, without changing how paths are encoded.
pub fn install(ctx: &Context) {
    let directory =
        PathBuf::from(std::env::var_os("WINDIR").unwrap_or_else(|| "C:\\Windows".into()))
            .join("Fonts");
    let mut fonts = FontDefinitions::default();
    for choices in [
        &[
            "meiryo.ttc",
            "NotoSansJP-VF.ttf",
            "YuGothR.ttc",
            "msgothic.ttc",
        ][..],
        &["msyh.ttc", "simsun.ttc"][..],
        &["malgun.ttf"][..],
        &["seguihis.ttf"][..],
    ] {
        for &filename in choices {
            if let Ok(bytes) = std::fs::read(directory.join(filename)) {
                fonts
                    .font_data
                    .insert(filename.to_owned(), FontData::from_owned(bytes).into());
                for family in fonts.families.values_mut() {
                    family.push(filename.to_owned());
                }
                break;
            }
        }
    }
    ctx.set_fonts(fonts);
}
#[test]
fn japanese_paths_and_labels() -> Result<()> {
    let ctx = Context::default();
    install(&ctx);
    let _ = ctx.run(RawInput::default(), |ctx| {
        ctx.fonts(|fonts| {
            for font in [FontId::proportional(14.), FontId::monospace(14.)] {
                assert!(fonts.has_glyphs(&font, "日本語の画像カタカナ漫画・Привет"));
            }
        });
    });
    let root = tempfile::tempdir()?;
    let directory = root.path().join("東京・マンガ");
    std::fs::create_dir(&directory)?;
    let path = directory.join("第１話_あいうえお.png");
    image::RgbaImage::new(8, 10).save(&path)?;
    let mut document = State::default();
    document.open(vec![directory]);
    document.finish_scan()?;
    assert_eq!(document.current(), Some(path.clone()));
    assert_eq!(decode_file(&path)?.width(), 8);
    Ok(())
}
