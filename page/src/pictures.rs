//! Turns picture bytes into pixels no larger than they are shown, with limits against bombs.

use std::io::Cursor;
use std::sync::Arc;

use base64::Engine;
use blitz_dom::node::RasterImageData;

/// Bytes of one picture file.
const MAX_FILE: usize = 20_000_000;
/// Pixels a picture may have before it is refused.
const MAX_PIXELS: u64 = 40_000_000;

pub struct Raster {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// The pictures's own size, read from its header only.
pub fn size_of(bytes: &[u8]) -> Option<(u32, u32)> {
    image::ImageReader::new(Cursor::new(bytes)).with_guessed_format().ok()?.into_dimensions().ok()
}

pub fn decode(bytes: &[u8]) -> Option<Raster> {
    let (width, height) = size_of(bytes)?;
    if bytes.len() > MAX_FILE || u64::from(width) * u64::from(height) > MAX_PIXELS {
        return None;
    }
    let mut reader = image::ImageReader::new(Cursor::new(bytes)).with_guessed_format().ok()?;
    let mut limits = image::Limits::default();
    limits.max_alloc = Some(192_000_000);
    reader.limits(limits);
    let rgba = reader.decode().ok()?.into_rgba8();
    Some(Raster { width: rgba.width(), height: rgba.height(), rgba: rgba.into_raw() })
}

/// Scales down to `width` pixels; never up.
pub fn shrink(raster: Raster, width: u32) -> Raster {
    if width >= raster.width || width == 0 {
        return raster;
    }
    let height = (u64::from(raster.height) * u64::from(width) / u64::from(raster.width)).max(1) as u32;
    let Some(full) = image::RgbaImage::from_raw(raster.width, raster.height, raster.rgba) else {
        return Raster { width: 1, height: 1, rgba: vec![0; 4] };
    };
    let small = image::imageops::thumbnail(&full, width, height);
    Raster { width, height, rgba: small.into_raw() }
}

pub fn image_data(raster: Raster, natural: (u32, u32)) -> RasterImageData {
    let mut data = RasterImageData::new(raster.width, raster.height, Arc::new(raster.rgba));
    (data.natural_width, data.natural_height) = natural;
    data
}

pub fn looks_like_svg(bytes: &[u8]) -> bool {
    // Compressed SVG is refused: it can unpack to anything.
    let start = &bytes[..bytes.len().min(1000)];
    let text = String::from_utf8_lossy(start);
    text.trim_start_matches('\u{feff}').trim_start().starts_with('<') && text.contains("<svg")
}

/// Drawings from outside are kept small and may not carry pictures of their own.
pub fn safe_svg(bytes: &[u8]) -> bool {
    bytes.len() < 1_000_000 && !bytes.windows(6).any(|w| w == b"<image" || w == b"<!ENTI")
}

/// The bytes inside a `data:` address.
pub fn data_bytes(address: &str) -> Option<Vec<u8>> {
    let (head, body) = address.strip_prefix("data:")?.split_once(',')?;
    if body.len() > MAX_FILE {
        return None;
    }
    let body: Vec<u8> = percent_encoding::percent_decode_str(body).collect();
    if !head.to_ascii_lowercase().ends_with(";base64") {
        return Some(body);
    }
    let packed: Vec<u8> = body.into_iter().filter(|b| !b.is_ascii_whitespace() && *b != b'=').collect();
    base64::engine::general_purpose::STANDARD_NO_PAD.decode(packed).ok()
}

/// A neutral tile with the alt text, shown where a picture will never be.
pub fn missing_tile(width: f32, height: f32, alt: &str, family: &str) -> String {
    let (width, height) = (width.clamp(16.0, 2000.0), height.clamp(16.0, 2000.0));
    let size = (height - 4.0).min(12.0);
    let fits = ((width - 12.0) / (size * 0.55)).max(0.0) as usize;
    let mut text: String = alt.chars().filter(|c| !c.is_control()).take(fits).collect();
    if text.len() < alt.len() && text.chars().count() > 1 {
        text.pop();
        text.push('…');
    }
    let text = text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    let family: String = family.chars().filter(|c| c.is_alphanumeric() || *c == ' ').collect();
    format!(
        "<svg xmlns='http://www.w3.org/2000/svg' width='{width}' height='{height}'>\
         <rect width='100%' height='100%' rx='4' fill='#808080' fill-opacity='0.13'/>\
         <text x='50%' y='50%' text-anchor='middle' dominant-baseline='central' font-size='{size}' \
         font-family='{family}, sans-serif' fill='#808080'>{text}</text></svg>"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn data_addresses() {
        assert_eq!(data_bytes("data:text/plain;base64,aGk=").unwrap(), b"hi");
        assert_eq!(data_bytes("data:image/svg+xml,%3Csvg%3E").unwrap(), b"<svg>");
        assert!(data_bytes("data:broken").is_none());
    }

    #[test]
    fn shrinking_keeps_shape() {
        let small = shrink(Raster { width: 400, height: 200, rgba: vec![255; 400 * 200 * 4] }, 100);
        assert_eq!((small.width, small.height, small.rgba.len()), (100, 50, 100 * 50 * 4));
    }
}
