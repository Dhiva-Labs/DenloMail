//! Picture files made small for the text and for sending, away from the frame.

use image::codecs::jpeg::JpegEncoder;
use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader, Limits};
use lightmail_kit::paint::Picture;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// The widest a picture is sent.
const SENT: u32 = 1600;
/// The widest it is kept for showing.
const SHOWN: u32 = 1120;
const THUMB: u32 = 120;
const LARGEST_FILE: u64 = 40_000_000;

/// A picture ready to stand in the text.
pub struct Ready {
    pub name: String,
    pub kind: &'static str,
    /// What is sent.
    pub bytes: Vec<u8>,
    pub width: u32,
    pub height: u32,
    pub shown: Arc<Picture>,
}

/// What the thread hands back; pictures are only made on the window's thread.
pub struct Made {
    pub name: String,
    pub kind: &'static str,
    pub bytes: Vec<u8>,
    pub width: u32,
    pub height: u32,
    pub pixels: (u32, u32, Vec<u8>),
}

pub enum Done {
    Text { key: String, path: PathBuf, made: Option<Made> },
    Thumb { path: PathBuf, pixels: Option<(u32, u32, Vec<u8>)> },
}

pub fn picture(pixels: (u32, u32, Vec<u8>)) -> Option<Arc<Picture>> {
    let (w, h, rgba) = pixels;
    Some(Arc::new(Picture::new(u16::try_from(w).ok()?, u16::try_from(h).ok()?, rgba)?))
}

impl Made {
    pub fn ready(self) -> Option<Ready> {
        let shown = picture(self.pixels)?;
        let Made { name, kind, bytes, width, height, .. } = self;
        Some(Ready { name, kind, bytes, width, height, shown })
    }
}

pub fn is_picture(path: &Path) -> bool {
    let ending = path.extension().and_then(|e| e.to_str()).unwrap_or_default().to_ascii_lowercase();
    matches!(ending.as_str(), "png" | "jpg" | "jpeg" | "gif" | "webp")
}

/// The file, upright, or `None` when it isn't a picture we can read.
fn open(path: &Path) -> Option<(Vec<u8>, ImageFormat, DynamicImage)> {
    if std::fs::metadata(path).ok()?.len() > LARGEST_FILE {
        return None;
    }
    let bytes = std::fs::read(path).ok()?;
    let mut reader = ImageReader::new(Cursor::new(&bytes)).with_guessed_format().ok()?;
    let format = reader.format()?;
    let mut limits = Limits::default();
    (limits.max_image_width, limits.max_image_height, limits.max_alloc) = (Some(20_000), Some(20_000), Some(300 << 20));
    reader.limits(limits);
    let mut decoder = reader.into_decoder().ok()?;
    let turn = decoder.orientation().ok();
    let mut image = DynamicImage::from_decoder(decoder).ok()?;
    if let Some(turn) = turn {
        image.apply_orientation(turn);
    }
    Some((bytes, format, image))
}

fn at_most(image: &DynamicImage, wide: u32, tall: u32) -> DynamicImage {
    if image.width() <= wide && image.height() <= tall { image.clone() } else { image.thumbnail(wide, tall) }
}

fn pixels(image: DynamicImage) -> (u32, u32, Vec<u8>) {
    let rgba = image.into_rgba8();
    (rgba.width(), rgba.height(), rgba.into_raw())
}

pub fn thumb(path: &Path) -> Option<(u32, u32, Vec<u8>)> {
    let (.., image) = open(path)?;
    Some(pixels(image.thumbnail(THUMB, THUMB)))
}

pub fn prepare(path: &Path) -> Option<Made> {
    let (original, format, image) = open(path)?;
    let small = image.width() <= SENT;
    let see_through = image.color().has_alpha() && image.to_rgba8().pixels().any(|p| p.0[3] != 255);
    let sent = at_most(&image, SENT, 16_000);
    let stem = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    let (kind, ending, bytes) = if small && matches!(format, ImageFormat::Png | ImageFormat::Gif) {
        let (kind, ending) = if format == ImageFormat::Png { ("image/png", "png") } else { ("image/gif", "gif") };
        (kind, ending, original)
    } else if see_through {
        let mut out = Cursor::new(Vec::new());
        sent.write_to(&mut out, ImageFormat::Png).ok()?;
        ("image/png", "png", out.into_inner())
    } else {
        let mut out = Vec::new();
        DynamicImage::from(sent.to_rgb8()).write_with_encoder(JpegEncoder::new_with_quality(&mut out, 85)).ok()?;
        ("image/jpeg", "jpg", out)
    };
    let (width, height) = (sent.width(), sent.height());
    let shown = pixels(at_most(&sent, SHOWN, 4000));
    Some(Made { name: format!("{stem}.{ending}"), kind, bytes, width, height, pixels: shown })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn large_pictures_are_made_smaller() {
        let dir = std::env::temp_dir().join(format!("lm-write-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("folder");
        let path = dir.join("wide.png");
        image::RgbImage::from_pixel(3200, 800, image::Rgb([1, 2, 3])).save(&path).expect("saved");
        let made = prepare(&path).expect("picture");
        assert_eq!((made.width, made.height, made.kind, made.name.as_str()), (1600, 400, "image/jpeg", "wide.jpg"));
        assert_eq!((made.pixels.0, thumb(&path).map(|t| t.0)), (1120, Some(120)));
        std::fs::write(&path, b"not a picture").expect("written");
        assert!(prepare(&path).is_none());
        let _ = std::fs::remove_dir_all(dir);
    }
}
