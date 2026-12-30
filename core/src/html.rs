//! What the app wants to know about the HTML of a mail without showing it: its
//! words, its first picture worth showing, and what kind of mail it is.

use crate::parse::Tag;
use html5gum::{Token, Tokenizer};

const VOID: &[&str] =
    &["br", "img", "hr", "meta", "link", "input", "col", "area", "base", "wbr", "source", "embed", "param", "track"];
const BLOCKS: &[&str] = &[
    "p",
    "div",
    "table",
    "tr",
    "section",
    "article",
    "header",
    "footer",
    "center",
    "ul",
    "ol",
    "li",
    "dl",
    "dt",
    "dd",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "blockquote",
    "pre",
    "br",
    "hr",
    "address",
    "figure",
    "main",
    "nav",
    "aside",
];
/// Where a text stops growing; more is never needed.
const MOST: usize = 512 * 1024;
/// Smaller pictures say nothing in a list.
const SMALL: u32 = 200;

struct Element<'a> {
    name: String,
    void: bool,
    attributes: &'a html5gum::StartTag<()>,
}

impl Element<'_> {
    fn attribute(&self, key: &str) -> Option<String> {
        let found = self.attributes.attributes.iter().find(|(name, _)| name.as_slice() == key.as_bytes());
        found.map(|(_, value)| String::from_utf8_lossy(value).into_owned())
    }

    /// The `style` attribute without spaces, in small letters.
    fn style(&self) -> String {
        self.attribute("style").unwrap_or_default().to_ascii_lowercase().replace([' ', '\n', '\r', '\t'], "")
    }

    /// Not shown to the person, such as the padding newsletters hide at their top.
    /// Not `font-size:0`: layout tools put it on the boxes around whole columns.
    fn unseen(&self) -> bool {
        let style = self.style();
        let none = |what: &str| {
            style.match_indices(what).any(|(at, _)| {
                !style[at + what.len()..].starts_with(|c: char| c == '.' || c.is_ascii_digit())
                    && !style[..at].ends_with('-')
            })
        };
        matches!(self.name.as_str(), "script" | "style" | "head" | "title" | "template" | "noscript" | "svg" | "select")
            || self.attribute("hidden").is_some()
            || ["display:none", "visibility:hidden", "mso-hide:all"].iter().any(|s| style.contains(s))
            || ["max-height:0", "opacity:0"].iter().any(|s| none(s))
    }
}

/// Invisible characters that fill previews.
fn filler(c: char) -> bool {
    matches!(c, '\u{ad}' | '\u{34f}' | '\u{61c}' | '\u{115f}' | '\u{1160}' | '\u{17b4}' | '\u{17b5}' | '\u{180e}'
        | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2064}' | '\u{2800}' | '\u{3164}' | '\u{feff}')
}

/// The words a person would read, with a line for each paragraph. Styles,
/// hidden parts and the addresses of links are left out.
pub fn text_of(html: &str) -> String {
    words(html, false)
}

/// Like [`text_of`], for the line under a subject: the words a sender hides at
/// the top to be read exactly there are wanted, though not their padding.
pub(crate) fn preview_of(html: &str) -> String {
    words(html, true)
}

fn words(html: &str, preheader: bool) -> String {
    let mut out = String::new();
    let mut hidden: Option<(String, u32)> = None;
    // What comes before the next word: nothing, a space, or a new line.
    let mut gap = None;
    for token in Tokenizer::new(html).flatten() {
        match token {
            Token::StartTag(tag) => {
                let name = String::from_utf8_lossy(&tag.name).into_owned();
                let element =
                    Element { void: VOID.contains(&name.as_str()) || tag.self_closing, name, attributes: &tag };
                if let Some((inside, depth)) = &mut hidden {
                    if *inside == element.name && !element.void {
                        *depth += 1;
                    }
                    // A head that was never closed must not swallow the body.
                    if element.name != "body" {
                        continue;
                    }
                    hidden = None;
                }
                let announced = preheader && out.is_empty() && matches!(element.name.as_str(), "div" | "span" | "p");
                if element.unseen() && !announced {
                    if !element.void {
                        hidden = Some((element.name, 1));
                    }
                    continue;
                }
                if BLOCKS.contains(&element.name.as_str()) {
                    gap = Some('\n');
                } else if element.name == "td" || element.name == "th" {
                    gap = gap.or(Some(' '));
                }
            }
            Token::EndTag(tag) => {
                let name = String::from_utf8_lossy(&tag.name);
                if let Some((inside, depth)) = &mut hidden {
                    if *inside == name {
                        *depth -= 1;
                        if *depth == 0 {
                            hidden = None;
                        }
                    }
                } else if BLOCKS.contains(&name.as_ref()) {
                    gap = Some('\n');
                }
            }
            Token::String(text) if hidden.is_none() => {
                for c in String::from_utf8_lossy(&text).chars() {
                    if filler(c) {
                        continue;
                    }
                    if c.is_whitespace() || c.is_control() {
                        gap = gap.or(Some(' '));
                        continue;
                    }
                    if let Some(gap) = gap.take()
                        && !out.is_empty()
                    {
                        out.push(gap);
                    }
                    out.push(c);
                }
                if out.len() >= MOST {
                    break;
                }
            }
            _ => {}
        }
    }
    out
}

/// What the HTML tells about itself and its pictures.
#[derive(Default)]
pub(crate) struct Looked {
    /// The source of the first picture worth showing.
    pub cover: Option<String>,
    /// What schema.org markup says the mail is.
    pub tag: Tag,
}

pub(crate) fn look(html: &str) -> Looked {
    let mut looked = Looked { cover: None, tag: schema_tag(html) };
    let mut hidden: Option<(String, u32)> = None;
    for token in Tokenizer::new(html).flatten() {
        match token {
            Token::StartTag(tag) => {
                let name = String::from_utf8_lossy(&tag.name).into_owned();
                let element =
                    Element { void: VOID.contains(&name.as_str()) || tag.self_closing, name, attributes: &tag };
                if let Some((inside, depth)) = &mut hidden {
                    if *inside == element.name && !element.void {
                        *depth += 1;
                    }
                    continue;
                }
                // The head has no pictures, and hidden ones are never shown.
                if element.unseen() && element.name != "head" {
                    if !element.void {
                        hidden = Some((element.name, 1));
                    }
                    continue;
                }
                if element.name == "img"
                    && let Some(source) = worth_showing(&element)
                {
                    looked.cover = Some(source);
                    break;
                }
            }
            Token::EndTag(tag) => {
                if let Some((inside, depth)) = &mut hidden
                    && inside.as_bytes() == tag.name.as_slice()
                {
                    *depth -= 1;
                    if *depth == 0 {
                        hidden = None;
                    }
                }
            }
            _ => {}
        }
    }
    looked
}

fn worth_showing(image: &Element) -> Option<String> {
    let source = image.attribute("src")?.trim().to_owned();
    let start = source.get(..8).unwrap_or(&source).to_ascii_lowercase();
    let remote = start.starts_with("https://") || start.starts_with("http://");
    if !(remote || start.starts_with("cid:") && source.len() > 4) || source.len() > 2048 {
        return None;
    }
    let style = image.style();
    let too_small = |key: &str| {
        let declared = image.attribute(key).and_then(|v| pixels(v.trim()));
        let styled = style.split(';').find_map(|part| pixels(part.strip_prefix(key)?.strip_prefix(':')?));
        declared.into_iter().chain(styled).any(|size| size < SMALL)
    };
    if too_small("width") || too_small("height") {
        return None;
    }
    let mut named =
        format!("{source} {}", ["alt", "class", "id"].map(|k| image.attribute(k).unwrap_or_default()).join(" "));
    named.make_ascii_lowercase();
    // A company's own name is often part of the address, so only the path counts.
    let named = match named.split_once("://") {
        Some((_, rest)) => rest.split_once('/').map_or("", |(_, path)| path),
        None => &named,
    };
    let telling = ["logo", "spacer", "pixel", "tracking", "beacon"].iter().any(|w| named.contains(w))
        || named
            .split(|c: char| !c.is_ascii_alphabetic())
            .any(|w| matches!(w, "small" | "icon" | "icons" | "open" | "track"));
    (!telling).then_some(source)
}

/// "120" or "120px" as a number; percentages and the like say nothing.
fn pixels(value: &str) -> Option<u32> {
    let value = value.trim_end_matches("!important");
    value.strip_suffix("px").unwrap_or(value).parse().ok()
}

/// Looks for the marks of schema.org, as JSON-LD or as attributes.
fn schema_tag(html: &str) -> Tag {
    if !html.contains("schema.org") {
        return Tag::None;
    }
    let mut kinds = Vec::new();
    for mark in ["schema.org/", "\"@type\""] {
        for (at, _) in html.match_indices(mark).take(200) {
            let rest = &html[at + mark.len()..];
            let rest = rest.trim_start_matches(|c: char| c.is_whitespace() || matches!(c, ':' | '"' | '['));
            kinds.push(rest.split(|c: char| !c.is_ascii_alphabetic()).next().unwrap_or_default());
        }
    }
    if kinds.iter().any(|k| k.ends_with("Reservation") || *k == "Ticket") {
        Tag::Ticket
    } else if kinds.iter().any(|k| matches!(*k, "Order" | "Invoice" | "ParcelDelivery")) {
        Tag::Receipt
    } else {
        Tag::None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn designed_mail_reads_as_plain_words() {
        let html = "<html><head><style>.a{color:red}</style></head><body>\
            <div style='display:none; max-height:0'>Secret preheader &nbsp;&zwnj;&nbsp;&#847;</div>\
            <p>&#8203;&nbsp;&nbsp;Hello&nbsp;&nbsp;there &#847; </p>\
            <table><tr><td>Your</td><td><a href='https://example.com/very/long?x=1'>order</a></td></tr></table>\
            <span style='font-size:0.9em'>shipped</span><img src='x' alt='alt'></body></html>";
        assert_eq!(text_of(html), "Hello there\nYour order\nshipped");
        assert_eq!(text_of("<head><body>x"), "x");
        assert!(preview_of(html).starts_with("Secret preheader\nHello there"));
        for cut in 0..html.len() {
            if html.is_char_boundary(cut) {
                text_of(&html[..cut]);
                look(&html[..cut]);
            }
        }
    }

    #[test]
    fn finds_the_first_picture_worth_showing() {
        let cover = |html: &str| look(html).cover;
        let html = "<img src='https://example.com/logo.png'><img src='https://example.com/a.png' width=1 height=1>\
            <img src='https://t.example.com/open?x' ><img src='https://example.com/b.png' style='width: 40px'>\
            <div style='display:none'><img src='https://example.com/hidden.png'></div><img src='data:x'>\
            <img src='https://logos.example.com/hero.jpg' width='100%'>";
        assert_eq!(cover(html).as_deref(), Some("https://logos.example.com/hero.jpg"));
        assert_eq!(cover("<img src='cid:hero@x' width='600'>").as_deref(), Some("cid:hero@x"));
        assert_eq!(cover("<img src='https://example.com/icons/x.png'>"), None);
    }

    #[test]
    fn knows_tickets_and_receipts_from_their_markup() {
        let json = |kind| {
            format!(
                "<script type='application/ld+json'>{{\"@context\":\"http://schema.org\",\"@type\": \"{kind}\"}}</script>"
            )
        };
        assert_eq!(look(&json("FlightReservation")).tag, Tag::Ticket);
        assert_eq!(look(&json("ParcelDelivery")).tag, Tag::Receipt);
        assert_eq!(look("<div itemscope itemtype='https://schema.org/Order'>").tag, Tag::Receipt);
        assert_eq!(look(&json("Person")).tag, Tag::None);
    }
}
