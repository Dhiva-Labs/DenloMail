//! Takes out of a mail everything that acts instead of showing: scripts, forms, frames, loads
//! of style from elsewhere and pictures that only watch the reader.

use crate::parse::{Kind, Tree};

/// Bytes of CSS kept in one mail.
const MAX_CSS: usize = 500_000;

/// Elements that go together with everything in them.
const DROPPED: &[&str] = &[
    "script",
    "object",
    "embed",
    "iframe",
    "frame",
    "frameset",
    "applet",
    "input",
    "select",
    "textarea",
    "button",
    "link",
    "base",
    "audio",
    "video",
    "source",
    "track",
    "canvas",
    "template",
    "portal",
    "math",
    "dialog",
    "foreignobject",
    "foreignObject",
    "animate",
    "animateTransform",
    "set",
    "image",
    "feImage",
    "noembed",
    "param",
];

/// Parts of picture addresses that are only ever used to see whether a mail was opened.
const TRACKERS: &[&str] = &[
    "/track/open",
    "/wf/open",
    "/open.aspx",
    "/open.php",
    "/o.gif",
    "/open.gif",
    "/pixel.gif",
    "/pixel.png",
    "/beacon",
    "/trk?",
    "/track?",
    "/tracking/",
    "google-analytics.com/",
    "doubleclick.net/",
    "mailtrack.io/",
    "bat.bing.com/",
    "facebook.com/tr",
    "list-manage.com/track",
    "mandrillapp.com/track",
    "/email/open",
    "/e/o/",
    "/pixel?",
    "/open?",
];

pub fn is_tracker(address: &str) -> bool {
    let lower = address.to_ascii_lowercase();
    lower.starts_with("http") && TRACKERS.iter().any(|t| lower.contains(t))
}

/// The value of one declaration in a `style` attribute, lower case and without spaces.
pub fn style_value(style: &str, property: &str) -> Option<String> {
    style.split(';').rev().find_map(|part| {
        let (key, value) = part.split_once(':')?;
        if !key.trim().eq_ignore_ascii_case(property) {
            return None;
        }
        let value = value.to_ascii_lowercase().replace("!important", "");
        Some(value.split_whitespace().collect())
    })
}

fn tiny(value: &str) -> bool {
    value.trim().trim_end_matches("px").parse::<f32>().is_ok_and(|v| v <= 2.0)
}

/// Whether this `img` is there to watch rather than to be seen.
fn is_tracking_picture(tree: &Tree, id: usize) -> bool {
    let style = tree.attr(id, "style").unwrap_or("");
    let size = |key: &str| style_value(style, key).or_else(|| tree.attr(id, key).map(str::to_string));
    let (width, height) = (size("width"), size("height"));
    if width.as_deref().is_some_and(tiny) || height.as_deref().is_some_and(tiny) {
        return true;
    }
    let hidden = style_value(style, "display").is_some_and(|v| v == "none")
        || style_value(style, "visibility").is_some_and(|v| v == "hidden")
        || style_value(style, "opacity").is_some_and(|v| v.parse::<f32>().is_ok_and(|v| v == 0.0));
    let src = tree.attr(id, "src").unwrap_or("");
    // A large hidden picture with a class is usually the one a phone layout swaps in.
    let swapped = tree.attr(id, "class").is_some() && width.is_some();
    (hidden && !swapped) || (width.is_none() && height.is_none() && is_tracker(src))
}

/// Rewrites CSS so it cannot load other sheets or pin boxes to the window.
pub fn css(source: &str) -> String {
    let lower = source.to_ascii_lowercase();
    let mut out = String::with_capacity(source.len());
    let mut at = 0;
    while at < source.len() {
        let rest = &lower[at..];
        let import = rest.find("@import");
        let position = rest.find("position");
        match (import, position) {
            (Some(i), p) if p.is_none_or(|p| i < p) => {
                out.push_str(&source[at..at + i]);
                // The rule ends at the first `;` that is not inside quotes or `url()`.
                let mut quote = None;
                let mut depth = 0;
                let end = rest[i..].char_indices().find(|&(_, c)| {
                    match c {
                        '"' | '\'' if quote == Some(c) => quote = None,
                        '"' | '\'' if quote.is_none() => quote = Some(c),
                        '(' if quote.is_none() => depth += 1,
                        ')' if quote.is_none() => depth -= 1,
                        ';' if quote.is_none() && depth <= 0 => return true,
                        _ => {}
                    }
                    false
                });
                at += i + end.map_or(rest.len() - i, |(e, _)| e + 1);
            }
            (_, Some(p)) => {
                let after = &rest[p + "position".len()..];
                let value = after.trim_start().strip_prefix(':').map(str::trim_start);
                let skip = value.and_then(|v| {
                    ["fixed", "sticky", "-webkit-sticky"].iter().find(|w| v.starts_with(**w)).map(|w| (v, w.len()))
                });
                match skip {
                    Some((value, len)) => {
                        out.push_str(&source[at..at + p]);
                        out.push_str("position:static");
                        at = lower.len() - value.len() + len;
                    }
                    None => {
                        out.push_str(&source[at..at + p + "position".len()]);
                        at += p + "position".len();
                    }
                }
            }
            _ => {
                out.push_str(&source[at..]);
                break;
            }
        }
    }
    out
}

/// Addresses that may stay on a link.
pub fn is_safe_link(address: &str) -> bool {
    let lower = address.trim_start().to_ascii_lowercase();
    ["http:", "https:", "mailto:", "tel:"].iter().any(|s| lower.starts_with(s))
}

/// Cleans the tree in place and returns how many watching pictures were left out.
pub fn clean(tree: &mut Tree) -> u32 {
    let mut blocked = 0;
    let mut css_left = MAX_CSS;
    for id in tree.walk(0) {
        let Some(tag) = tree.tag(id) else { continue };
        let refresh = tag == "meta" && tree.attr(id, "http-equiv").is_some();
        if DROPPED.contains(&tag) || refresh {
            tree.detach(id);
            continue;
        }
        if tag == "img" && is_tracking_picture(tree, id) {
            blocked += 1;
            tree.detach(id);
            continue;
        }
        if tag == "style" {
            let mut text = css(&tree.text_of(id, css_left + 1));
            if text.len() > css_left {
                text.clear();
            }
            css_left -= text.len();
            tree.nodes[id].children.clear();
            tree.text(id, &text);
        }
        attributes(tree, id);
    }
    blocked
}

fn attributes(tree: &mut Tree, id: usize) {
    let Kind::Element { attrs, .. } = &mut tree.nodes[id].kind else { return };
    attrs.retain_mut(|a| {
        let key = &*a.name.local;
        let value = a.value.trim().to_string();
        let value = value.as_str();
        let link = matches!(key, "href" | "action" | "formaction" | "xlink:href");
        if key.starts_with("on") || matches!(key, "action" | "formaction" | "srcdoc" | "srcset" | "ping" | "autofocus")
        {
            return false;
        }
        if key.starts_with("data-lm") {
            return false;
        }
        // Inline drawings may point inside themselves; anything else must be a plain link.
        if link && !is_safe_link(value) && !value.starts_with('#') {
            return false;
        }
        if matches!(key, "src" | "background")
            && let Some(rest) = value.strip_prefix("//")
        {
            a.value = format!("https://{rest}").into();
        }
        if key == "style" {
            a.value = css(value).into();
        }
        true
    });
}

fn escape(out: &mut String, text: &str, quoted: bool) {
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' if quoted => out.push_str("&quot;"),
            _ => out.push(c),
        }
    }
}

/// Writes the body and the styles of a cleaned tree back out.
pub fn write(tree: &Tree, id: usize, out: &mut String) {
    match &tree.nodes[id].kind {
        Kind::Text(text) => {
            if tree.tag(tree.nodes[id].parent) == Some("style") {
                out.push_str(&text.replace("</", "<\\/"));
            } else {
                escape(out, text, false);
            }
        }
        Kind::Root => tree.nodes[id].children.iter().for_each(|&c| write(tree, c, out)),
        Kind::Element { name, attrs } => {
            let tag = &*name.local;
            if matches!(tag, "title" | "meta") {
                return;
            }
            let wrapper = matches!(tag, "html" | "head" | "body" | "form");
            if !wrapper {
                out.push('<');
                out.push_str(tag);
                for a in attrs {
                    out.push(' ');
                    if let Some(prefix) = &a.name.prefix {
                        out.push_str(prefix);
                        out.push(':');
                    }
                    out.push_str(&a.name.local);
                    out.push_str("=\"");
                    escape(out, &a.value, true);
                    out.push('"');
                }
                out.push('>');
                if matches!(tag, "br" | "img" | "hr" | "col" | "wbr" | "area") {
                    return;
                }
            }
            tree.nodes[id].children.iter().for_each(|&c| write(tree, c, out));
            if !wrapper {
                out.push_str("</");
                out.push_str(tag);
                out.push('>');
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn css_is_disarmed() {
        let out = css("@import url('http://x/a.css');a{position : FIXED;color:red}b{position:relative}");
        assert_eq!(out, "a{position:static;color:red}b{position:relative}");
        assert_eq!(css("@import 'x"), "");
    }

    #[test]
    fn declarations_are_read() {
        assert_eq!(style_value("Width: 1px !important; a:b", "width").as_deref(), Some("1px"));
        assert_eq!(style_value("max-width:600px", "width"), None);
    }
}
