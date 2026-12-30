//! Renders a mail to a PNG and says how long it took and how much memory it needed.
//! `look mail.html|mail.txt width scale out.png [dark] [pictures-folder]`
//! Pictures named `cid:x` or by address are read from the folder under their last path part.

use std::time::Instant;

use lightmail_page::{Look, Page, Source};

fn pss() -> String {
    let all = std::fs::read_to_string("/proc/self/smaps_rollup").unwrap_or_default();
    all.lines().find(|l| l.starts_with("Pss:")).map_or_else(String::new, |l| l[4..].trim().to_string())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [file, width, scale, out, rest @ ..] = &args[..] else {
        return Err("look mail.html width scale out.png [dark] [pictures]".into());
    };
    let dark = rest.first().is_some_and(|a| a == "dark");
    let folder = rest.iter().find(|a| *a != "dark" && *a != "-");
    let raw = std::fs::read_to_string(file)?;
    let scale: f32 = scale.parse()?;
    let look = Look {
        width: width.parse()?,
        scale,
        dark,
        ink: if dark { [232, 232, 234, 255] } else { [28, 28, 30, 255] },
        paper: if dark { [30, 30, 32, 255] } else { [255; 4] },
        link: if dark { [138, 180, 255, 255] } else { [30, 90, 200, 255] },
        family: "sans-serif".into(),
        text_size: 15.0,
    };
    let fonts = parley::FontContext::default();
    let start = Instant::now();
    let source = if file.ends_with(".txt") { Source::Text(&raw) } else { Source::Html(&raw) };
    let mut page = Page::new(source, &look, fonts);
    let before = page.size().0;
    if look.width < 620.0 {
        page.narrow();
    }
    println!("{before} wide, then {}", page.size().0);
    let ready = start.elapsed();
    for address in page.wanted() {
        let name = address.rsplit(['/', ':']).next().unwrap_or("");
        let bytes = folder.and_then(|f| std::fs::read(std::path::Path::new(f).join(name)).ok());
        page.give(&address, bytes.as_deref());
    }
    let pictures = start.elapsed();

    let (w, h) = page.size();
    let pw = (w * scale).ceil().min(4000.0) as u16;
    let ph = (h * scale).ceil().clamp(1.0, 16000.0) as u16;
    let mut buffer = vec![0; usize::from(pw) * usize::from(ph) * 4];

    let part = |page: &mut Page, height: u16, y: f32| {
        let mut part = vec![0; 1200 * usize::from(height) * 4];
        let t = Instant::now();
        page.paint(&mut part, 1200, height, 0.0, y);
        t.elapsed()
    };
    part(&mut page, 900, 0.0);
    let large = part(&mut page, 900, 0.0);
    part(&mut page, 128, 200.0);
    let strip = part(&mut page, 128, 200.0);
    let memory = pss();
    page.paint(&mut buffer, pw, ph, 0.0, 0.0);

    let mut encoder = png::Encoder::new(std::fs::File::create(out)?, pw.into(), ph.into());
    encoder.set_color(png::ColorType::Rgba);
    encoder.write_header()?.write_image_data(&buffer)?;
    println!(
        "size {w}x{h} designed {} folded {} blocked {} ready {ready:?} with-pictures {pictures:?} \
         paint-1200x900 {large:?} strip-128 {strip:?} pss {memory}",
        page.designed(),
        page.folded(),
        page.blocked()
    );
    Ok(())
}
