//! Everything the app embeds comes from the drawings in `brand` and from the
//! synthesizer in `sound`.
use std::{fs, path::Path};

use anyhow::Context as _;
use image::{
    ExtendedColorType, ImageEncoder as _, RgbaImage,
    codecs::{
        ico::{IcoEncoder, IcoFrame},
        png::{CompressionType, FilterType, PngEncoder},
    },
};
use resvg::{tiny_skia, usvg};
use tracel_xtask::prelude::*;

use super::workspace_root;

mod sound;

const BRAND: &str = "brand";
const ASSETS: &str = "crates/wideshift/assets";
const APP_ICON_SIZE: u32 = 256;
const TRAY_SIZE: u32 = 32;
const ICO_SIZES: [u32; 9] = [16, 20, 24, 32, 40, 48, 64, 128, 256];
/// The tile around the logo leaves too few pixels for it below this size.
const TILE_SIZE: u32 = 32;

/// The game frame of the tray icon takes the color of the mode.
const FRAME_COLOR: &str = "#5dffab";
const TRAY_ICONS: [(&str, &str); 4] = [
    ("tray-desktop.png", "#8f8aa8"),
    ("tray-gaming.png", FRAME_COLOR),
    ("tray-activating.png", "#ff9b47"),
    ("tray-activating-dim.png", "#6b4a2a"),
];

#[macros::declare_command_args(None, None)]
pub struct AssetsCmdArgs {}

pub fn handle_command(_args: AssetsCmdArgs) -> anyhow::Result<()> {
    generate()
}

pub(crate) fn generate() -> anyhow::Result<()> {
    let root = workspace_root();
    let assets = root.join(ASSETS);
    fs::create_dir_all(&assets)?;
    let write = |name: &str, bytes: Vec<u8>| {
        let path = assets.join(name);
        println!("  {}", path.display());
        fs::write(&path, bytes).with_context(|| format!("write {}", path.display()))
    };

    println!("Generated assets:");
    for (name, image) in images(&root)? {
        write(name, encode_png(&image)?)?;
    }
    write("app.ico", encode_ico(&root)?)?;
    for cue in sound::Cue::ALL {
        write(cue.file_name(), sound::wav_bytes(cue))?;
    }
    Ok(())
}

fn images(root: &Path) -> anyhow::Result<Vec<(&'static str, RgbaImage)>> {
    let icon = drawing(root, "icon.svg")?;
    let tray = drawing(root, "tray.svg")?;
    let mut images = vec![("app.png", render(&icon, APP_ICON_SIZE)?)];
    for (name, color) in TRAY_ICONS {
        images.push((name, render(&tray.replace(FRAME_COLOR, color), TRAY_SIZE)?));
    }
    Ok(images)
}

fn drawing(root: &Path, name: &str) -> anyhow::Result<String> {
    let path = root.join(BRAND).join(name);
    fs::read_to_string(&path).with_context(|| format!("read {}", path.display()))
}

/// Renders a drawing into a transparent square, centered.
fn render(svg: &str, size: u32) -> anyhow::Result<RgbaImage> {
    let tree = usvg::Tree::from_str(svg, &usvg::Options::default())?;
    let mut pixmap = tiny_skia::Pixmap::new(size, size).context("empty image")?;
    let (width, height) = (tree.size().width(), tree.size().height());
    let side = size as f32;
    let scale = side / width.max(height);
    let transform = tiny_skia::Transform::from_scale(scale, scale)
        .post_translate((side - width * scale) / 2., (side - height * scale) / 2.);
    resvg::render(&tree, transform, &mut pixmap.as_mut());
    let pixels = pixmap.pixels().iter().flat_map(|pixel| {
        let color = pixel.demultiply();
        [color.red(), color.green(), color.blue(), color.alpha()]
    });
    RgbaImage::from_raw(size, size, pixels.collect()).context("image size")
}

fn encode_png(image: &RgbaImage) -> anyhow::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    PngEncoder::new_with_quality(&mut bytes, CompressionType::Best, FilterType::Adaptive)
        .write_image(
            image.as_raw(),
            image.width(),
            image.height(),
            ExtendedColorType::Rgba8,
        )?;
    Ok(bytes)
}

fn encode_ico(root: &Path) -> anyhow::Result<Vec<u8>> {
    let icon = drawing(root, "icon.svg")?;
    let small = drawing(root, "tray.svg")?;
    let frames = ICO_SIZES
        .iter()
        .map(|&size| {
            let svg = if size < TILE_SIZE { &small } else { &icon };
            let png = encode_png(&render(svg, size)?)?;
            Ok(IcoFrame::with_encoded(
                png,
                size,
                size,
                ExtendedColorType::Rgba8,
            )?)
        })
        .collect::<anyhow::Result<Vec<_>>>()?;
    let mut bytes = Vec::new();
    IcoEncoder::new(&mut bytes).encode_images(&frames)?;
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Floating point rounds a little differently between processors.
    const TOLERANCE: u8 = 3;

    #[test]
    fn the_icon_contains_every_size() {
        let ico = encode_ico(&workspace_root()).unwrap();
        assert_eq!(ico[..6], [0, 0, 1, 0, ICO_SIZES.len() as u8, 0]);
        for (entry, size) in ico[6..].chunks(16).zip(ICO_SIZES) {
            // The format writes 256 as 0.
            assert_eq!(entry[..2], [size as u8; 2]);
        }
    }

    #[test]
    fn the_tray_icon_shows_each_mode() {
        let images = images(&workspace_root()).unwrap();
        for (name, color) in TRAY_ICONS {
            let (_, image) = images.iter().find(|(found, _)| *found == name).unwrap();
            let [red, green, blue, alpha] = image.get_pixel(16, 16).0;
            assert_eq!(format!("#{red:02x}{green:02x}{blue:02x}"), color);
            assert_eq!(alpha, 255);
            assert_eq!(image.get_pixel(0, 0)[3], 0);
        }
    }

    #[test]
    fn committed_assets_are_current() {
        let root = workspace_root();
        for (name, expected) in images(&root).unwrap() {
            let actual = image::open(root.join(ASSETS).join(name))
                .unwrap()
                .into_rgba8();
            assert_eq!(actual.dimensions(), expected.dimensions());
            let is_same = actual
                .iter()
                .zip(expected.iter())
                .all(|(a, b)| a.abs_diff(*b) <= TOLERANCE);
            assert!(is_same, "{name} is out of date, run cargo xtask assets");
        }
        for cue in sound::Cue::ALL {
            let actual = fs::read(root.join(ASSETS).join(cue.file_name())).unwrap();
            assert!(actual == sound::wav_bytes(cue), "{cue:?} is out of date");
        }
    }
}
