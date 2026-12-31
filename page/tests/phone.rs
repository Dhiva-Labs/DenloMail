//! Mails that were made for a wide window, on a phone. Each one is the kind of
//! layout that went wrong in real mail once.

mod common;

use base64::Engine;
use common::look;
use denlomail_page::{Page, Source};

const WIDTH: f32 = 343.0;
const TABLE: &str = "border=0 cellspacing=0 cellpadding=0";
const OLD: &str = "<!DOCTYPE HTML PUBLIC \"-//W3C//DTD HTML 4.01 Transitional //EN\"><html><body style='margin:0'>";

fn page(source: &str) -> Page {
    let mut page = Page::new(Source::Html(source), &look(WIDTH), Default::default());
    page.narrow();
    page
}

/// Laid out within the phone, with nothing on top of anything else.
fn fine(source: &str) -> Page {
    let page = page(source);
    let m = page.measure();
    assert_eq!((m.outside, m.covered, m.slivers), (0, 0, 0), "{m:?}");
    assert!(page.size().0 <= WIDTH * 1.02, "{} wide", page.size().0);
    page
}

/// The first place, from the left and from the top, that has this colour.
fn first(page: &mut Page, colour: [u8; 3]) -> Option<(usize, usize, usize, usize)> {
    let (w, h) = (WIDTH as usize, page.size().1 as usize);
    let mut pixels = vec![0; w * h * 4];
    page.paint(&mut pixels, w as u16, h as u16, 0.0, 0.0);
    let at = |i: usize| pixels[i * 4..i * 4 + 3].iter().zip(colour).all(|(a, b)| a.abs_diff(b) < 6);
    let all: Vec<usize> = (0..w * h).filter(|i| at(*i)).collect();
    let xs = all.iter().map(|i| i % w);
    let ys = all.iter().map(|i| i / w);
    Some((xs.clone().min()?, ys.clone().min()?, xs.max()?, ys.max()?))
}

#[test]
fn margins_made_of_blocks_stay_beside_the_content() {
    let edge = "<td width=16 style='display:block;width:16px'></td>";
    let mut page = fine(&format!(
        "{OLD}<table {TABLE} width=100%><tr>{edge}<td style='background:#0000ff'>Some words here</td>{edge}</tr></table>"
    ));
    let (left, _, right, _) = first(&mut page, [0, 0, 255]).unwrap();
    assert_eq!((left, right), (16, WIDTH as usize - 17));
}

#[test]
fn a_small_picture_above_does_not_squeeze_the_words_below() {
    let page = fine(&format!(
        "{OLD}<table {TABLE} width=100%><tr><td width=64><div style='width:64px;height:64px;background:#ccc'></div></td></tr>\
         <tr><td width=100% align=center style='padding:0 16px'>And over seven people liked it</td></tr></table>"
    ));
    assert!(page.size().1 < 110.0, "{} high", page.size().1);
}

#[test]
fn what_is_left_over_goes_between_the_ends() {
    let icon = |c| format!("<div style='width:32px;height:32px;background:{c}'></div>");
    let mut page = fine(&format!(
        "{OLD}<table {TABLE} width=100%><tr><td width=32>{}</td><td width=15 style='display:block;width:15px'></td>\
         <td width=32 align=right>{}</td></tr></table>",
        icon("#ff0000"),
        icon("#0000ff")
    ));
    assert_eq!(first(&mut page, [255, 0, 0]).unwrap().0, 0);
    assert_eq!(first(&mut page, [0, 0, 255]).unwrap().2, WIDTH as usize - 1);
}

#[test]
fn a_column_is_as_wide_as_what_is_in_it() {
    let picture = "<div style='width:90px;height:90px;background:#ff0000'></div>";
    let mut page = fine(&format!(
        "{OLD}<table {TABLE} width=100%><tr><td>{picture}</td>\
         <td style='width:100%;padding-left:12px'><div style='width:220px;background:#0000ff'>Words</div></td></tr></table>"
    ));
    assert!(first(&mut page, [0, 0, 255]).unwrap().0 >= 90, "they lie on each other");
}

#[test]
fn a_button_made_of_a_block_keeps_its_round_corners() {
    let mut page = fine(&format!(
        "{OLD}<table {TABLE} width=100%><tr><td style='display:block;background:#0000ff;border-radius:12px;padding:12px'>\
         <center><font color=white>Open</font></center></td></tr></table>"
    ));
    let height = page.size().1 as usize;
    let mut pixels = vec![0; WIDTH as usize * height * 4];
    page.paint(&mut pixels, WIDTH as u16, height as u16, 0.0, 0.0);
    assert!(pixels[2] < 200 || pixels[0] > 200 || pixels[3] < 200, "the corner is filled: {:?}", &pixels[..4]);
}

#[test]
fn rows_draw_their_lines_and_words_keep_their_distance() {
    let mut page = fine(&format!(
        "{OLD}<table {TABLE} width=100% style='border-collapse:collapse'><tr style='border-bottom:solid 6px #ff0000'>\
         <td>Above</td></tr><tr><td>One<span style='padding:0 40px'><b style='background:#0000ff'>x</b></span>two</td></tr></table>"
    ));
    let (left, _, right, _) = first(&mut page, [255, 0, 0]).unwrap();
    assert!(left == 0 && right == WIDTH as usize - 1);
    assert!(first(&mut page, [0, 0, 255]).unwrap().0 > 62, "no room before it");
}

#[test]
fn cards_beside_each_other_go_below_each_other() {
    let card = "<td width=300 style='padding:20px'><p>Some words about a thing that is worth reading</p></td>";
    let page = fine(&format!("{OLD}<table {TABLE} width=600><tr>{card}{card}</tr></table>"));
    assert!(page.measure().smallest >= 15.0);
}

#[test]
fn a_table_that_is_shown_as_a_block_keeps_its_rows() {
    let page = fine(
        "<!DOCTYPE html><style>.m,.m th,.m td{display:block!important}.m td,.m th{width:calc(100vw - 64px)}</style>\
         <table class=m width=100%><tr><th>Name</th></tr><tr><td>Alex Morgan</td></tr></table>",
    );
    assert!(page.size().1 > 34.0, "both rows are in one line");
}

#[test]
fn a_wide_picture_that_comes_later_does_not_make_the_words_small() {
    let mut page = page(&format!(
        "{OLD}<table {TABLE}><tr><td><p>Words</p><img src='https://example.com/a.png'></td></tr></table>"
    ));
    let picture = {
        let mut out = std::io::Cursor::new(Vec::new());
        image::RgbImage::new(900, 300).write_to(&mut out, image::ImageFormat::Png).unwrap();
        out.into_inner()
    };
    page.wanted();
    page.give("https://example.com/a.png", Some(&picture));
    page.narrow();
    assert!(page.size().0 <= WIDTH * 1.02, "{} wide", page.size().0);
}

#[test]
fn a_card_is_as_wide_as_the_mail() {
    let mut page = fine(&format!(
        "{OLD}<table {TABLE}><tr><td><table {TABLE}><tr><td style='width:100%;background:#0000ff;padding:16px'>\
         <table {TABLE} style='width:100%'><tr><td style='width:20px'>1</td><td style='width:100%'>Some words</td></tr></table>\
         </td></tr></table></td></tr></table>"
    ));
    let (left, _, right, _) = first(&mut page, [0, 0, 255]).unwrap();
    assert_eq!((left, right), (0, WIDTH as usize - 1));
}

#[test]
fn pictures_beside_each_other_stay_beside_each_other() {
    let picture = |c| {
        let colour = image::Rgb(c);
        let mut out = std::io::Cursor::new(Vec::new());
        image::RgbImage::from_pixel(200, 200, colour).write_to(&mut out, image::ImageFormat::Png).unwrap();
        let data = base64::engine::general_purpose::STANDARD.encode(out.into_inner());
        format!(
            "<td width=200><table {TABLE} width=200><tr><td><img width=200 height=200 src='data:image/png;base64,{data}'></td></tr></table></td>"
        )
    };
    let mut page = fine(&format!(
        "{OLD}<table {TABLE} width=600><tr>{}{}{}</tr></table>",
        picture([255, 0, 0]),
        picture([0, 255, 0]),
        picture([0, 0, 255])
    ));
    let (red, blue) = (first(&mut page, [255, 0, 0]).unwrap(), first(&mut page, [0, 0, 255]).unwrap());
    assert!((110..=118).contains(&(red.2 - red.0 + 1)), "{red:?}");
    assert_eq!((red.1, red.3), (blue.1, blue.3), "not in one row");
    assert!(((red.3 - red.1) as i32 - (red.2 - red.0) as i32).abs() <= 1, "out of proportion: {red:?}");
}
