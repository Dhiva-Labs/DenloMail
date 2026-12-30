//! What the window relies on.

mod common;

use common::{html, look};
use lightmail_page::{Page, Source, clean};

/// A red picture of the given size.
fn png(width: u32, height: u32) -> Vec<u8> {
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, width, height);
    encoder.set_color(png::ColorType::Rgba);
    let mut writer = encoder.write_header().unwrap();
    writer.write_image_data(&[255, 0, 0, 255].repeat((width * height) as usize)).unwrap();
    writer.finish().unwrap();
    out
}

fn pixel(page: &mut Page, x: f32, y: f32) -> [u8; 4] {
    let mut target = [0; 4];
    page.paint(&mut target, 1, 1, x, y);
    target
}

#[test]
fn pictures_are_wanted_once_and_shown() {
    let mut page = html(
        "<body style='margin:0;background:#eee'><img src='https://example.com/a.png' width=40 height=40>\
         <img src='https://example.com/a.png' width=40><img src='cid:b@x'>\
         <img src='https://example.com/t.gif' width=1 height=1><img src='https://example.com/open?id=3'></body>",
    );
    assert_eq!(page.wanted(), ["cid:b@x", "https://example.com/a.png"]);
    assert!(page.wanted().is_empty());
    assert_eq!(page.blocked(), 2);
    page.give("https://example.com/a.png", Some(&png(400, 400)));
    assert_eq!(pixel(&mut page, 20.0, 20.0), [255, 0, 0, 255]);
    let height = page.size().1;
    assert!(page.give("cid:b@x", Some(&png(300, 200))));
    assert!(page.size().1 > height + 150.0);
    assert!(!page.give("cid:unknown", None));
}

#[test]
fn a_picture_that_turns_out_to_be_a_dot_is_counted() {
    let mut page = html("<table><tr><td><img src='https://example.com/x.png'></td></tr></table>");
    page.wanted();
    page.give("https://example.com/x.png", Some(&png(1, 1)));
    assert_eq!(page.blocked(), 1);
}

#[test]
fn links_and_text() {
    let mut page = Page::new(Source::Text("Hello\nsee https://example.com/a\n"), &look(400.0), Default::default());
    assert!(!page.designed());
    let found = (0..400).step_by(4).find_map(|x| (0..80).step_by(4).find_map(|y| page.link_at(x as f32, y as f32)));
    assert_eq!(found.as_deref(), Some("https://example.com/a"));
    assert_eq!(page.text(), "Hello\nsee https://example.com/a");
    page.select_all();
    assert_eq!(page.selected().as_deref(), Some("Hello\nsee https://example.com/a"));
    let version = page.version();
    page.clear_selection();
    assert!(page.version() > version);
    assert_eq!(page.selected(), None);
}

#[test]
fn scripts_and_their_addresses_do_nothing() {
    let page = html("<a href='javascript:alert(1)'>click me now please</a><script>x()</script><p>text</p>");
    assert!((0..200).step_by(4).all(|x| page.link_at(x as f32, 12.0).is_none()));
    assert!(!page.text().contains("x()"));
}

#[test]
fn history_unfolds() {
    let mut page = Page::new(Source::Text("Yes.\n\n> Lunch?\n> At one?"), &look(400.0), Default::default());
    assert!(page.folded());
    assert!(!page.text().contains("Lunch"));
    let height = page.size().1;
    page.unfold();
    assert!(!page.folded());
    assert!(page.text().contains("Lunch"));
    assert!(page.size().1 > height);
}

#[test]
fn a_wide_design_says_so_and_a_new_look_applies() {
    let mut page = html("<body style='margin:0'><table width=800 bgcolor=red><tr><td>x</td></tr></table></body>");
    assert!(page.designed());
    page.set_look(&look(390.0));
    assert!(page.size().0 >= 800.0);
    let mut plain = Page::new(Source::Text("hi"), &look(390.0), Default::default());
    let mut dark = look(390.0);
    dark.dark = true;
    dark.paper = [10, 10, 10, 255];
    plain.set_look(&dark);
    assert_eq!(plain.backdrop(), dark.paper);
    assert_eq!(pixel(&mut plain, 300.0, 1.0), dark.paper);
}

#[test]
fn designed_mails_stay_light_in_the_dark() {
    let mut dark = look(390.0);
    dark.dark = true;
    let page = Page::new(Source::Html("<table><tr><td>x</td></tr></table>"), &dark, Default::default());
    assert_eq!(page.backdrop(), [255; 4]);
}

#[test]
fn stacked_cells_on_a_phone_do_not_vanish() {
    let page = Page::new(
        Source::Html(
            "<style>@media (max-width:480px){td{display:block;width:100%}}</style>\
             <table width=100%><tr><td width=50%>left</td><td width=50%>right</td></tr></table>",
        ),
        &look(390.0),
        Default::default(),
    );
    assert_eq!(page.text(), "left\nright");
}

#[test]
fn quoting_keeps_the_look_and_drops_what_acts() {
    let out = clean(
        "<head><style>@import 'https://example.com/a.css'; p{color:red}</style><base href=x></head>\
         <body onload=x()><p style='color:blue;position:fixed' onclick='y()'>a &lt; b</p>\
         <form action=x><input></form><iframe src=x></iframe><a href='JavaScript:z()'>l</a></body>",
    );
    for gone in ["@import", "onload", "onclick", "<form", "<input", "iframe", "avaScript", "<base", "fixed"] {
        assert!(!out.contains(gone), "{gone} in {out}");
    }
    assert!(out.contains("color:blue") && out.contains("p{color:red}") && out.contains("a &lt; b"));
}

#[cfg(feature = "pdf")]
#[test]
fn pdf_pictures() {
    let pdf = b"%PDF-1.4\n1 0 obj<</Type/Catalog/Pages 2 0 R>>endobj 2 0 obj<</Type/Pages/Kids[3 0 R]/Count 1>>endobj \
                3 0 obj<</Type/Page/Parent 2 0 R/MediaBox[0 0 200 100]>>endobj trailer<</Root 1 0 R>>\n%%EOF";
    let (width, height, rgba, pages) = lightmail_page::pdf_picture(pdf, 100).expect("a page");
    assert_eq!((width, height, pages), (100, 50, 1));
    assert_eq!(rgba.len(), 100 * 50 * 4);
    for cut in 0..pdf.len() {
        lightmail_page::pdf_picture(&pdf[..cut], 100);
    }
}
