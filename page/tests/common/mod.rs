//! Shared by the tests; not every one uses all of it.
#![allow(dead_code)]

use denlomail_page::{Look, Page, Source};

pub const SAMPLES: &[&str] = &[
    include_str!("../samples/shop.html"),
    include_str!("../samples/bg.html"),
    include_str!("../samples/fonts.html"),
    include_str!("../samples/fixed.html"),
    include_str!("../samples/outlook.html"),
    include_str!("../samples/gmail.html"),
    include_str!("../samples/receipt.html"),
    include_str!("../samples/dark.html"),
    include_str!("../samples/juniper.html"),
];

pub fn look(width: f32) -> Look {
    Look {
        width,
        scale: 1.0,
        dark: false,
        ink: [20, 20, 20, 255],
        paper: [255; 4],
        link: [0, 80, 200, 255],
        family: "sans-serif".into(),
        text_size: 15.0,
    }
}

pub fn html(source: &str) -> Page {
    Page::new(Source::Html(source), &look(600.0), Default::default())
}

/// Does everything a window would do with a page.
pub fn use_up(page: &mut Page) {
    for (i, address) in page.wanted().into_iter().enumerate() {
        let bytes: &[u8] = b"not a picture";
        page.give(&address, (i % 2 == 0).then_some(bytes));
    }
    let (width, height) = page.size();
    assert!(width.is_finite() && height.is_finite());
    let mut target = vec![0; 300 * 200 * 4];
    page.paint(&mut target, 300, 200, 0.0, 0.0);
    page.paint(&mut target, 300, 200, 100.0, (height - 100.0).max(0.0));
    page.link_at(10.0, 10.0);
    page.picture_at(50.0, 50.0);
    page.text_at(20.0, 20.0);
    page.select((0.0, 0.0), (width, height));
    page.selected();
    page.select_word((30.0, 20.0));
    page.select_all();
    page.clear_selection();
    page.unfold();
    page.text();
    page.set_look(&look(390.0));
}
