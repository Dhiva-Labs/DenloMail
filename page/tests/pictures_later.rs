//! A picture that arrives after the page was built, painted in strips as the window does it.

mod common;

use common::look;
use denlomail_page::{Look, Page, Source};

const MAIL: &str = include_str!("samples/juniper.html");

fn png(width: u32, height: u32) -> Vec<u8> {
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, width, height);
    encoder.set_color(png::ColorType::Rgba);
    let mut writer = encoder.write_header().unwrap();
    writer.write_image_data(&[120, 80, 60, 255].repeat((width * height) as usize)).unwrap();
    writer.finish().unwrap();
    out
}

fn part(page: &mut Page, width: u16, height: u16, y: f32) -> Vec<u8> {
    let mut target = vec![0; usize::from(width) * usize::from(height) * 4];
    page.paint(&mut target, width, height, 0.0, y);
    target
}

/// The whole page in one piece and in strips, which must agree. Returns the whole.
fn painted(page: &mut Page, look: &Look) -> (Vec<u8>, usize) {
    let (w, h) = page.size();
    let width = (w * look.scale).ceil() as u16;
    let height = (h * look.scale).ceil() as u16;
    let whole = part(page, width, height, 0.0);
    let mut strips = Vec::new();
    for y in (0..height).step_by(192) {
        strips.extend(part(page, width, 192.min(height - y), f32::from(y)));
    }
    let differing =
        whole.chunks(4).zip(strips.chunks(4)).filter(|(a, b)| a.iter().zip(*b).any(|(a, b)| a.abs_diff(*b) > 8));
    let count = differing.count();
    assert!(count * 1000 < whole.len() / 4, "{count} pixels differ between strips and whole");
    (whole, usize::from(width))
}

/// Rows of the painted page that hold something dark (text, button) below `from`.
fn inked_rows(whole: &[u8], width: usize, from: usize) -> usize {
    whole.chunks(width * 4).skip(from).filter(|row| row.chunks(4).any(|p| p[0] < 80 && p[1] < 120)).count()
}

fn send<T: Send + 'static>(make: impl FnOnce() -> T + Send + 'static) -> T {
    std::thread::spawn(make).join().unwrap()
}

#[test]
fn everything_below_a_late_picture_stays() {
    for (width, scale) in [(740.0, 1.0), (392.0, 2.0)] {
        let mut look = look(width);
        look.scale = scale;
        let built = look.clone();
        let mut page = send(move || Page::new(Source::Html(MAIL), &built, Default::default()));
        let before = page.size().1;
        assert_eq!(page.wanted(), ["cid:table@juniper"]);
        page.give("cid:table@juniper", Some(&png(1200, 472)));
        let after = page.size().1;
        assert!((after - before).abs() <= 1.0, "the place was not held: {before} then {after}");
        let (whole, across) = painted(&mut page, &look);
        let below = (before * scale * 0.55) as usize;
        assert!(inked_rows(&whole, across, below) > 100, "blank below the picture at {width}");
        assert!(page.text().contains("Track your parcel") && page.text().contains("Mail settings"));
    }
}

#[test]
fn pictures_in_steps_and_a_new_look() {
    let mail = "<table width=100% bgcolor=white><tr><td><img src=cid:a></td></tr><tr><td>first words</td></tr>\
                <tr><td><table width=100%><tr><td><img src=cid:b></td><td>beside</td></tr></table></td></tr>\
                <tr><td>last words</td></tr></table>";
    let mut look = look(500.0);
    let mut page = Page::new(Source::Html(mail), &look, Default::default());
    assert_eq!(page.wanted().len(), 2);
    let mut height = page.size().1;
    for address in ["cid:a", "cid:b"] {
        page.give(address, Some(&png(200, 300)));
        assert!(page.size().1 > height + 200.0);
        height = page.size().1;
        let (whole, across) = painted(&mut page, &look);
        assert!(inked_rows(&whole, across, height as usize - 40) > 5, "last line gone after {address}");
    }
    look.width = 360.0;
    look.scale = 2.0;
    page.set_look(&look);
    let (whole, across) = painted(&mut page, &look);
    assert!(inked_rows(&whole, across, (page.size().1 as usize - 40) * 2) > 10);
}
