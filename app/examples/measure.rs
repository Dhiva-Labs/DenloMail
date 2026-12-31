//! Measures how well every stored mail is laid out at a width, and says only
//! numbers, nothing of what is in the mails:
//!     measure <data folder> <width> [number of one mail]

use denlomail_core::pictures::Pictures;
use denlomail_core::store::{Store, Viewer};
use denlomail_page::{Look, Page, Ready, Source};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().collect();
    let folder = std::path::Path::new(&args[1]);
    let width: f32 = args[2].parse()?;
    let one: Option<i64> = args.get(3).and_then(|a| a.parse().ok());
    let store = Store::open(&folder.join("mail.db"))?;
    let pictures = Pictures::open(&folder.join("pictures.db"))?;
    let look = Look {
        width,
        scale: 1.0,
        dark: false,
        ink: [28, 28, 30, 255],
        paper: [255; 4],
        link: [30, 90, 200, 255],
        family: "sans-serif".into(),
        text_size: 16.0,
    };
    let mut fonts = denlomail_kit::text::Fonts::default();
    for id in one.map_or(1..=20_000, |id| id..=id) {
        let Some(message) = store.message(Viewer::Person, id)? else { continue };
        let Some(html) = message.html.filter(|h| !h.trim().is_empty()) else { continue };
        let mut page = Page::new(Source::Html(&html), &look, fonts.fonts.clone());
        if !page.designed() {
            continue;
        }
        let before = page.size().0;
        page.narrow();
        let (mut asked, mut had) = (0, 0);
        for _ in 0..3 {
            let wanted = page.wanted();
            if wanted.is_empty() {
                break;
            }
            let got = wanted.into_iter().map(|address| {
                asked += 1;
                let key = match address.strip_prefix("cid:") {
                    Some(name) => format!("cid:{id}:{name}"),
                    None => address.clone(),
                };
                let bytes = pictures.get(&key).ok().flatten().flatten();
                had += usize::from(bytes.is_some());
                let ready = bytes.map(|b| Ready::unpack(&b, page.room(&address))).unwrap_or_default();
                (address, ready)
            });
            let got: Vec<_> = got.collect();
            page.give_all(got);
            page.narrow();
        }
        let m = page.measure();
        println!(
            "{id}\t{before:.0}\t{:.0}\t{:.2}\t{:.0}\t{}\t{}\t{}\t{}\t{}\t{}\t{:.1}\t{:.0}\t{had}/{asked}\t{}",
            m.width,
            (width / m.width).min(1.0),
            m.height,
            m.texts,
            m.outside,
            m.covered,
            m.slivers,
            m.stretched,
            m.cut,
            m.smallest,
            m.gap,
            html.len() / 1000
        );
    }
    let _ = &mut fonts;
    Ok(())
}
