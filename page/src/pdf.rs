//! A picture of a PDF's first page, for showing attachments.

use std::sync::Arc;
use std::sync::mpsc;
use std::time::Duration;

use hayro::hayro_interpret::InterpreterSettings;
use hayro::hayro_syntax::Pdf;
use hayro::vello_cpu::color::palette::css::WHITE;
use hayro::{PixmapSettings, RenderCache, RenderSettings};

/// Longer than this and the file is not worth waiting for.
const TIME_LIMIT: Duration = Duration::from_secs(4);
const MAX_FILE: usize = 30_000_000;

/// First page of a PDF as premultiplied RGBA with its width and height, and the number of pages.
pub fn pdf_picture(pdf: &[u8], width: u16) -> Option<(u16, u16, Vec<u8>, usize)> {
    if pdf.len() > MAX_FILE || width == 0 {
        return None;
    }
    let bytes = pdf.to_vec();
    let width = width.min(4000);
    let (send, receive) = mpsc::channel();
    // A broken file must neither take the app down nor keep it waiting. A page that never
    // ends is left to its thread.
    std::thread::Builder::new()
        .name("pdf".into())
        .stack_size(16 << 20)
        .spawn(move || {
            let drawn = std::panic::catch_unwind(move || draw(bytes, width));
            let _ = send.send(drawn.ok().flatten());
        })
        .ok()?;
    receive.recv_timeout(TIME_LIMIT).ok().flatten()
}

fn draw(bytes: Vec<u8>, width: u16) -> Option<(u16, u16, Vec<u8>, usize)> {
    let pdf = Pdf::new(Arc::new(bytes)).ok()?;
    let pages = pdf.pages();
    let count = pages.len();
    let page = pages.first()?;
    let (w, h) = page.render_dimensions();
    if !(w >= 1.0 && h >= 1.0) {
        return None;
    }
    let scale = (f32::from(width) / w).min(4000.0 / h);
    let settings = PixmapSettings { x_scale: scale, y_scale: scale, bg_color: WHITE };
    let pixmap = hayro::render(
        page,
        &RenderCache::new(),
        &InterpreterSettings::default(),
        &RenderSettings::default(),
        &settings,
    );
    Some((pixmap.width(), pixmap.height(), pixmap.data_as_u8_slice().to_vec(), count))
}
