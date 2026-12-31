//! Mail made to hurt: nothing may panic or take more than a few seconds.

mod common;

use std::time::{Duration, Instant};

use common::{SAMPLES, html, look, use_up};
use denlomail_page::{Page, Source, clean};

const LIMIT: Duration = Duration::from_secs(10);

fn survive(name: &str, source: &str) {
    eprintln!("{name}");
    let start = Instant::now();
    use_up(&mut html(source));
    clean(source);
    eprintln!("{name}: {:?}", start.elapsed());
    assert!(start.elapsed() < LIMIT, "{name} took {:?}", start.elapsed());
}

#[test]
fn deep_nesting() {
    for tag in ["div", "span", "b", "table", "table><tr><td", "ul><li", "blockquote", "svg><g", "font size=7"] {
        survive(tag, &format!("{}x", format!("<{tag}>").repeat(100_000)));
    }
    survive("closed", &format!("{}x{}", "<div>".repeat(5_000), "</div>".repeat(5_000)));
}

#[test]
fn many_things() {
    survive("rows", &format!("<table>{}</table>", "<tr><td>a</td><td>b</td></tr>".repeat(20_000)));
    survive("cells", &format!("<table><tr>{}</tr></table>", "<td>a</td>".repeat(70_000)));
    survive("spans", "<table><tr><td colspan=999999999 rowspan=999999999>a</td><td>b</td></tr></table>");
    survive("colspans", &format!("<table><tr>{}</tr></table>", "<td colspan=60000>a</td>".repeat(50)));
    survive("col", "<table><col span=999999999><tr><td>a</td></tr></table>");
    survive("floats", &"<div style='float:left'>a</div>".repeat(5_000));
    survive("leaked", &"<p><b id=1><i class=2></p>".repeat(20_000));
    survive("adoption", &"<a><p></a>".repeat(20_000));
    let attributes: String = (0..200_000).map(|i| format!(" a{i}=1")).collect();
    survive("attributes", &format!("<div{attributes}>x</div>"));
    survive("one long value", &format!("<div title='{}'>x</div>", "y".repeat(4_000_000)));
    survive("one long word", &"w".repeat(1_000_000));
}

#[test]
fn broken_text() {
    survive("entities", &"&#x110000;&#0;&#99999999999;&amp&ampx;&bogus;&#xd800;".repeat(5_000));
    survive("open", "<div style=\"a: url('<table <td <img src=//");
    survive("zero", "<p>\0\u{feff}\u{202e}abc\u{2066}\u{10ffff}</p>");
    survive("empty", "");
    survive("only comment", "<!--");
}

#[test]
fn hostile_css() {
    let mut vars = String::from("--v0:aaaaaaaaaaaaaaaaaaaaaaaa;");
    for i in 1..30 {
        vars.push_str(&format!("--v{i}:var(--v{0}) var(--v{0});", i - 1));
    }
    survive("laughs", &format!("<style>p{{{vars}content:var(--v29);font-family:var(--v29)}}</style><p>x</p>"));
    survive("cycle", "<style>p{--a:var(--b);--b:var(--a);width:var(--a)}</style><p>x</p>");
    survive("huge", "<div style='width:1e30px;height:1e30px;margin:-1e30px;font-size:1e9px'>x</div>");
    survive(
        "negative",
        "<table cellpadding=-5 cellspacing=999999 width=-1><tr><td height=999999999>x</td></tr></table>",
    );
    survive("selectors", &format!("<style>{}a{{color:red}}</style><a>x</a>", "a ".repeat(100_000)));
    survive("nested rules", &format!("<style>{}</style>x", "@media screen{a{".repeat(20_000)));
    survive("calc", &format!("<div style='width:{}1px{}'>x</div>", "calc(".repeat(3_000), ")".repeat(3_000)));
    survive("grid", "<div style='display:grid;grid-template-columns:repeat(100000,1px)'><i>x</i></div>");
    survive("gradient", "<div style='height:99999px;background:repeating-linear-gradient(red 0,blue 0.001px)'>x</div>");
    survive("shadow", "<div style='box-shadow:0 0 100000px 100000px red;filter:blur(100000px)'>x</div>");
    survive("transform", "<div style='transform:scale(1e20) rotate(3deg)'>x</div>");
}

#[test]
fn bombs() {
    // Pictures that claim or ask to be enormous.
    let mut page = html("<img src=cid:a width=10><img src=cid:b width=10><img src=cid:c width=10>");
    page.wanted();
    let huge_header = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR\0\x01\x86\xa0\0\x01\x86\xa0\x08\x06\0\0\0\x1f\x15\xc4\x89";
    page.give("cid:a", Some(huge_header));
    let svg =
        b"<svg xmlns='http://www.w3.org/2000/svg' width='1e9' height='1e9'><rect width='1e9' height='1e9'/></svg>";
    page.give("cid:b", Some(svg));
    page.give("cid:c", Some(&[0x1f, 0x8b, 8, 0, 0, 0, 0, 0]));
    use_up(&mut page);
    survive(
        "data",
        "<img src='data:image/png;base64,!!!!'><img src='data:'><div style=\"background:url(data:x,%zz)\">x</div>",
    );
    let uses: String = (1..30).map(|i| format!("<g id=g{i}><use href=#g{0}/><use href=#g{0}/></g>", i - 1)).collect();
    survive("svg laughs", &format!("<svg width=10 height=10><g id=g0><rect width=1 height=1/></g>{uses}</svg>"));
}

#[test]
fn plain_text_bombs() {
    for text in [">".repeat(100_000), "> a\n".repeat(100_000), "a@b.c ".repeat(100_000), "http://x ".repeat(100_000)] {
        let start = Instant::now();
        use_up(&mut Page::new(Source::Text(&text), &look(400.0), Default::default()));
        assert!(start.elapsed() < LIMIT, "took {:?}", start.elapsed());
    }
}

/// Cuts and twists the samples in many places.
#[test]
fn damaged_samples() {
    const PIECES: &[&str] = &[
        "<table>",
        "</table>",
        "<td>",
        "</div>",
        "<",
        ">",
        "\"",
        "'",
        "&#",
        "<!--",
        "<style>",
        "}",
        "{",
        "<svg>",
        "<a href=",
        "position:fixed;",
        "display:block;",
        "colspan=0 ",
        "width:100%;",
        "<col>",
        "float:left;",
    ];
    let mut seed = 0x9e37_79b9_u64;
    let mut random = move |below: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % below.max(1) as u64) as usize
    };
    for round in 0..40 {
        for sample in SAMPLES {
            let mut text = sample.to_string();
            for _ in 0..=random(8) {
                let mut at = random(text.len());
                while !text.is_char_boundary(at) {
                    at -= 1;
                }
                match random(3) {
                    0 => text.truncate(at.max(text.len() / 2)),
                    1 => text.insert_str(at, PIECES[random(PIECES.len())]),
                    _ => {
                        let mut end = (at + random(200)).min(text.len());
                        while !text.is_char_boundary(end) {
                            end += 1;
                        }
                        text.replace_range(at..end, "");
                    }
                }
            }
            let start = Instant::now();
            let result = std::panic::catch_unwind(|| use_up(&mut html(&text)));
            assert!(result.is_ok(), "round {round} panicked on:\n{text}");
            assert!(start.elapsed() < LIMIT, "round {round} took {:?}:\n{text}", start.elapsed());
        }
    }
}
