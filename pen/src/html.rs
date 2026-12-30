//! A mail as HTML, and HTML back as blocks. What is read is hostile: everything
//! has a limit, and whatever is not understood becomes plain text.

use std::sync::Arc;

use html5gum::{DefaultEmitter, StartTag, Token, Tokenizer};

use crate::doc::{Body, Format, Image, clean, safe_link};
use crate::{Colour, Kind, Size};

/// Longer input is cut.
const MOST_BYTES: usize = 1_000_000;
/// A longer paragraph is broken, so that laying it out stays quick.
const LONGEST: usize = 20_000;
const MOST_BLOCKS: usize = 5_000;
/// Elements nested deeper than this count for nothing.
const DEEPEST: usize = 64;

const FONT: &str = "font-family:-apple-system,BlinkMacSystemFont,'Segoe UI',Roboto,Helvetica,Arial,sans-serif;\
font-size:15px;line-height:1.5;color:#1B1530";
const MARKED: &str = "background-color:#EAF5B4";

fn escape(c: char, out: &mut String) {
    match c {
        '&' => out.push_str("&amp;"),
        '<' => out.push_str("&lt;"),
        '>' => out.push_str("&gt;"),
        '"' => out.push_str("&quot;"),
        c => out.push(c),
    }
}

fn escaped(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    text.chars().for_each(|c| escape(c, &mut out));
    out
}

fn inline(body: &Body, out: &mut String) {
    let mut link: Option<&str> = None;
    let mut space = true;
    for (range, format) in body.spans() {
        if format.link.as_deref() != link {
            if link.is_some() {
                out.push_str("</a>");
            }
            link = format.link.as_deref();
            if let Some(link) = link {
                out.push_str(&format!("<a href=\"{}\">", escaped(link)));
            }
        }
        let mut css = Vec::new();
        if format.colour != Colour::Default {
            let [r, g, b, _] = format.colour.rgb();
            css.push(format!("color:#{r:02X}{g:02X}{b:02X}"));
        }
        if format.style.marked {
            css.push(MARKED.to_string());
        }
        if !css.is_empty() {
            out.push_str(&format!("<span style=\"{}\">", css.join(";")));
        }
        let s = format.style;
        let marks: Vec<&str> = [(s.bold, "b"), (s.italic, "i"), (s.underline, "u"), (s.strike, "s")]
            .into_iter()
            .filter_map(|(on, tag)| on.then_some(tag))
            .collect();
        marks.iter().for_each(|tag| out.push_str(&format!("<{tag}>")));
        for (i, c) in body.text[range.clone()].char_indices() {
            // Spaces that HTML would swallow are written as unbreakable ones.
            if c == ' ' && (space || range.start + i + 1 == body.text.len()) {
                out.push_str("&nbsp;");
                space = false;
            } else {
                escape(c, out);
                space = c == ' ';
            }
        }
        marks.iter().rev().for_each(|tag| out.push_str(&format!("</{tag}>")));
        if !css.is_empty() {
            out.push_str("</span>");
        }
    }
    if link.is_some() {
        out.push_str("</a>");
    }
    if body.text.is_empty() {
        out.push_str("<br>");
    }
}

fn picture(image: &Image, out: &mut String) {
    let (shown, size) = match image.size {
        Size::Small => (image.width.min(240), "small"),
        Size::Fit => (image.width.min(560), "fit"),
        Size::Full => (image.width, "full"),
    };
    let key = escaped(&image.key);
    out.push_str(&format!(
        "<p style=\"margin:0 0 8px\"><img src=\"cid:{key}\" width=\"{shown}\" alt=\"{key}\" data-size=\"{size}\" \
         data-width=\"{}\" data-height=\"{}\" style=\"max-width:100%;height:auto\"></p>\n",
        image.width, image.height
    ));
}

pub(crate) fn write<'a>(blocks: impl Iterator<Item = &'a Body>) -> String {
    let mut out = format!("<div style=\"{FONT}\">\n");
    let mut group: Option<Kind> = None;
    for body in blocks {
        let next = matches!(body.kind, Kind::Bullet | Kind::Number | Kind::Quote).then_some(body.kind);
        if next != group {
            match group {
                Some(Kind::Bullet) => out.push_str("</ul>\n"),
                Some(Kind::Number) => out.push_str("</ol>\n"),
                Some(_) => out.push_str("</blockquote>\n"),
                None => {}
            }
            match next {
                Some(Kind::Bullet) => out.push_str("<ul style=\"margin:0 0 8px;padding-left:24px\">\n"),
                Some(Kind::Number) => out.push_str("<ol style=\"margin:0 0 8px;padding-left:24px\">\n"),
                Some(_) => out.push_str(
                    "<blockquote style=\"margin:0 0 8px;padding-left:12px;border-left:3px solid #C9C5D6;\
                     color:#5C556F\">\n",
                ),
                None => {}
            }
            group = next;
        }
        if let Some(image) = &body.image {
            picture(image, &mut out);
            continue;
        }
        let (tag, css) = match body.kind {
            Kind::Title => ("h2", "margin:8px 0;font-size:22px;line-height:1.3"),
            Kind::Heading => ("h3", "margin:8px 0;font-size:18px;line-height:1.3"),
            Kind::Bullet | Kind::Number => ("li", "margin:0 0 4px"),
            _ => ("p", "margin:0 0 8px"),
        };
        out.push_str(&format!("<{tag} dir=\"auto\" style=\"{css}\">"));
        inline(body, &mut out);
        out.push_str(&format!("</{tag}>\n"));
    }
    match group {
        Some(Kind::Bullet) => out.push_str("</ul>\n"),
        Some(Kind::Number) => out.push_str("</ol>\n"),
        Some(_) => out.push_str("</blockquote>\n"),
        None => {}
    }
    out.push_str("</div>\n");
    out
}

fn attribute(tag: &StartTag<()>, name: &str) -> Option<String> {
    let value = tag.attributes.get(name.as_bytes())?;
    Some(String::from_utf8_lossy(value).into_owned())
}

/// The palette colour a value names exactly, if any.
fn colour(value: &str) -> Option<Colour> {
    let value = value.trim();
    let rgb: Vec<u8> = if let Some(hex) = value.strip_prefix('#').filter(|h| h.len() == 6) {
        (0..3).filter_map(|i| u8::from_str_radix(hex.get(2 * i..2 * i + 2)?, 16).ok()).collect()
    } else {
        let list = value.strip_prefix("rgb(")?.strip_suffix(')')?;
        list.split(',').filter_map(|n| n.trim().parse().ok()).collect()
    };
    Colour::ALL.into_iter().find(|c| rgb[..] == c.rgb()[..3])
}

/// Applies the inline CSS of an element; false when it hides its content.
fn css(style: &str, format: &mut Format) -> bool {
    for part in style.split(';').take(64) {
        let Some((name, value)) = part.split_once(':') else { continue };
        let value = value.trim().to_ascii_lowercase();
        match name.trim().to_ascii_lowercase().as_str() {
            "display" if value == "none" => return false,
            "font-weight" => {
                format.style.bold = value.starts_with("bold") || value.parse::<u16>().is_ok_and(|w| w >= 600);
            }
            "font-style" => format.style.italic = value == "italic" || value == "oblique",
            "text-decoration" | "text-decoration-line" => {
                format.style.underline |= value.contains("underline");
                format.style.strike |= value.contains("line-through");
            }
            "background" | "background-color" => {
                let none = ["transparent", "none", "white", "#fff", "#ffffff", "inherit", "initial"];
                format.style.marked = !none.contains(&value.as_str()) && value != "rgb(255, 255, 255)";
            }
            "color" => {
                if let Some(found) = colour(&value) {
                    format.colour = found;
                }
            }
            _ => {}
        }
    }
    true
}

struct Open {
    name: Vec<u8>,
    format: Format,
    kind: Kind,
    hidden: bool,
    preformatted: bool,
}

#[derive(Default)]
struct Reader {
    out: Vec<Body>,
    current: Option<Body>,
    open: Vec<Open>,
}

impl Reader {
    fn format(&self) -> Format {
        self.open.last().map(|o| o.format.clone()).unwrap_or_default()
    }

    fn kind(&self) -> Kind {
        self.open.last().map_or(Kind::Text, |o| o.kind)
    }

    fn push(&mut self, body: Body) {
        if self.out.len() < MOST_BLOCKS {
            self.out.push(body);
        }
    }

    /// Ends the block being read, restoring the spaces that were written as unbreakable.
    fn flush(&mut self) {
        let Some(mut body) = self.current.take() else { return };
        let mut out = Body { kind: body.kind, ..Body::default() };
        // A space at the end only separated this from the next element.
        let end = body.text.trim_end_matches(' ').len();
        body.text.truncate(end);
        let mut space = true;
        for (range, format) in body.spans() {
            for (i, c) in body.text[range.start.min(end)..range.end.min(end)].char_indices() {
                let at = range.start + i;
                if c == '\u{a0}' && (space || at + c.len_utf8() == end) {
                    out.push(" ", format);
                    space = false;
                } else {
                    out.push(&body.text[at..at + c.len_utf8()], format);
                    space = c == ' ';
                }
            }
        }
        self.push(out);
    }

    fn text(&mut self, text: &str) {
        if self.open.last().is_some_and(|o| o.hidden) {
            return;
        }
        let preformatted = self.open.last().is_some_and(|o| o.preformatted);
        let (format, kind) = (self.format(), self.kind());
        let text = clean(text);
        if !preformatted {
            // Any run of white space is one space, and none starts a block.
            let mut space = self.current.as_ref().is_none_or(|b| b.text.ends_with(' '));
            let mut words = String::with_capacity(text.len());
            for c in text.chars() {
                if c.is_ascii_whitespace() {
                    if !space {
                        words.push(' ');
                    }
                    space = true;
                } else {
                    words.push(c);
                    space = false;
                }
            }
            return self.add(&words, kind, format);
        }
        for (line, part) in text.split('\n').enumerate() {
            if line > 0 {
                self.current.get_or_insert_with(|| Body { kind, ..Body::default() });
                self.flush();
            }
            self.add(part, kind, format.clone());
        }
    }

    fn add(&mut self, words: &str, kind: Kind, format: Format) {
        let mut rest = words;
        while !rest.is_empty() && self.out.len() < MOST_BLOCKS {
            let body = self.current.get_or_insert_with(|| Body { kind, ..Body::default() });
            let mut fits = rest.len().min(LONGEST.saturating_sub(body.text.len()));
            while !rest.is_char_boundary(fits) {
                fits -= 1;
            }
            body.push(&rest[..fits], &format);
            rest = &rest[fits..];
            if !rest.is_empty() {
                self.flush();
            }
        }
    }

    fn image(&mut self, tag: &StartTag<()>) {
        let number = |name: &str| attribute(tag, name).and_then(|v| v.parse::<u32>().ok()).map(|n| n.min(20_000));
        let source = attribute(tag, "src").unwrap_or_default();
        let key = source
            .strip_prefix("cid:")
            .filter(|k| !k.is_empty() && k.len() <= 200 && !k.chars().any(|c| c.is_whitespace() || c.is_control()));
        let Some(key) = key else {
            if let Some(alt) = attribute(tag, "alt").filter(|a| !a.trim().is_empty()) {
                self.text(&format!("[{}]", alt.trim()));
            }
            return;
        };
        let width = number("data-width").or_else(|| number("width")).unwrap_or(560).max(1);
        let height = number("data-height").or_else(|| number("height")).unwrap_or(width / 4 * 3).max(1);
        let size = match attribute(tag, "data-size").as_deref() {
            Some("small") => Size::Small,
            Some("full") => Size::Full,
            _ => Size::Fit,
        };
        self.flush();
        self.push(Body::picture(Image { key: key.to_string(), width, height, size }));
    }

    fn start(&mut self, tag: &StartTag<()>) {
        let name: &[u8] = &tag.name;
        let hidden = self.open.last().is_some_and(|o| o.hidden);
        match name {
            b"br" if !hidden => {
                let kind = self.kind();
                self.current.get_or_insert_with(|| Body { kind, ..Body::default() });
                self.flush();
                return;
            }
            b"img" if !hidden => return self.image(tag),
            b"br" | b"img" | b"hr" | b"meta" | b"link" | b"input" | b"base" | b"col" | b"wbr" | b"area" => {
                if name == b"hr" {
                    self.flush();
                }
                return;
            }
            b"p" | b"li" => self.close(name, &[b"ul", b"ol", b"blockquote", b"div", b"table", b"td"]),
            _ => {}
        }
        let mut open = Open {
            name: name.to_vec(),
            format: self.format(),
            kind: self.kind(),
            hidden,
            preformatted: self.open.last().is_some_and(|o| o.preformatted),
        };
        let f = &mut open.format;
        match name {
            b"p" | b"div" | b"tr" | b"table" | b"section" | b"article" | b"header" | b"footer" => self.flush(),
            b"h1" | b"h2" | b"h3" | b"h4" | b"h5" | b"h6" => {
                self.flush();
                open.kind = if matches!(name, b"h1" | b"h2") { Kind::Title } else { Kind::Heading };
            }
            b"ul" | b"ol" => {
                self.flush();
                open.kind = if name == b"ul" { Kind::Bullet } else { Kind::Number };
            }
            b"li" => {
                self.flush();
                if !matches!(open.kind, Kind::Bullet | Kind::Number) {
                    open.kind = Kind::Bullet;
                }
            }
            b"blockquote" => {
                self.flush();
                open.kind = Kind::Quote;
            }
            b"pre" => {
                self.flush();
                open.preformatted = true;
            }
            b"td" | b"th" => self.text(" "),
            b"b" | b"strong" => f.style.bold = true,
            b"i" | b"em" => f.style.italic = true,
            b"u" | b"ins" => f.style.underline = true,
            b"s" | b"strike" | b"del" => f.style.strike = true,
            b"mark" => f.style.marked = true,
            b"a" => f.link = attribute(tag, "href").and_then(|h| safe_link(&h)).map(Arc::from),
            b"font" => f.colour = attribute(tag, "color").and_then(|c| colour(&c)).unwrap_or(f.colour),
            b"script" | b"style" | b"head" | b"title" | b"template" | b"noscript" | b"svg" => open.hidden = true,
            _ => {}
        }
        // The style of a whole block is how the page looks, not what was marked.
        let inline = matches!(name, b"span" | b"font" | b"a" | b"b" | b"strong" | b"i" | b"em" | b"u" | b"s" | b"mark");
        if let Some(style) = attribute(tag, "style") {
            let mut unused = Format::default();
            open.hidden |= !css(&style, if inline { &mut open.format } else { &mut unused });
        }
        if !tag.self_closing && self.open.len() < DEEPEST {
            self.open.push(open);
        }
    }

    /// Closes the nearest open element of this name, not looking past `walls`.
    fn close(&mut self, name: &[u8], walls: &[&[u8]]) {
        for i in (0..self.open.len()).rev() {
            if self.open[i].name == name {
                self.open.truncate(i);
                return;
            }
            if walls.contains(&self.open[i].name.as_slice()) {
                return;
            }
        }
    }

    fn end(&mut self, name: &[u8]) {
        let block: [&[u8]; 16] = [
            b"p",
            b"div",
            b"tr",
            b"table",
            b"h1",
            b"h2",
            b"h3",
            b"h4",
            b"h5",
            b"h6",
            b"ul",
            b"ol",
            b"li",
            b"blockquote",
            b"pre",
            b"section",
        ];
        if block.contains(&name) {
            self.flush();
        }
        self.close(name, &[]);
    }
}

/// Reads HTML into blocks; there may be none.
pub(crate) fn read(html: &str) -> Vec<Body> {
    let mut end = html.len().min(MOST_BYTES);
    while !html.is_char_boundary(end) {
        end -= 1;
    }
    let mut emitter = DefaultEmitter::<()>::default();
    emitter.naively_switch_states(true);
    let mut reader = Reader::default();
    for token in Tokenizer::new_with_emitter(&html[..end], emitter).flatten() {
        match token {
            Token::StartTag(tag) => reader.start(&tag),
            Token::EndTag(tag) => reader.end(&tag.name),
            Token::String(text) => reader.text(&String::from_utf8_lossy(&text)),
            _ => {}
        }
        if reader.out.len() >= MOST_BLOCKS {
            break;
        }
    }
    reader.flush();
    reader.out
}
