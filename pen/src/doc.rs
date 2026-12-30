//! The text itself: blocks of one kind each, with marks on stretches of them.

use std::ops::Range;
use std::sync::Arc;

use unicode_segmentation::{GraphemeCursor, UnicodeSegmentation};

use crate::{Colour, Kind, Size, Style};

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct Format {
    pub style: Style,
    pub colour: Colour,
    pub link: Option<Arc<str>>,
}

/// `len` bytes that share one format. The runs of a block cover its text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Run {
    pub len: usize,
    pub format: Format,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Image {
    pub key: String,
    pub width: u32,
    pub height: u32,
    pub size: Size,
}

/// More changes of format than a person makes in one paragraph.
const MOST_RUNS: usize = 1_000;
/// Longer pastes are cut, so that nothing takes long or much memory.
const MOST_TEXT: usize = 1_000_000;
const MOST_LINES: usize = 10_000;

/// The start of a text that is within the limits.
pub(crate) fn capped(text: &str) -> &str {
    let mut end = text.len().min(MOST_TEXT);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    let text = &text[..end];
    text.match_indices('\n').nth(MOST_LINES - 1).map_or(text, |(i, _)| &text[..i])
}

/// One paragraph or picture.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct Body {
    pub kind: Kind,
    pub text: String,
    pub runs: Vec<Run>,
    pub image: Option<Image>,
}

impl Body {
    pub fn new(kind: Kind, text: &str, format: Format) -> Body {
        let mut body = Body { kind, ..Body::default() };
        body.insert(0, text, format);
        body
    }

    pub fn picture(image: Image) -> Body {
        Body { kind: Kind::Picture, image: Some(image), ..Body::default() }
    }

    pub fn is_picture(&self) -> bool {
        self.image.is_some()
    }

    /// A picture counts as one letter, so it can be selected like one.
    pub fn len(&self) -> usize {
        if self.is_picture() { 1 } else { self.text.len() }
    }

    /// The runs with where each one lies.
    pub fn spans(&self) -> impl Iterator<Item = (Range<usize>, &Format)> {
        self.runs.iter().scan(0, |at, run| {
            let start = *at;
            *at += run.len;
            Some((start..*at, &run.format))
        })
    }

    /// The format of the letter that starts at `at`.
    pub fn format_at(&self, at: usize) -> Option<&Format> {
        self.spans().find(|(r, _)| r.contains(&at)).map(|(_, f)| f)
    }

    pub fn format_before(&self, at: usize) -> Option<&Format> {
        at.checked_sub(1).and_then(|at| self.format_at(at))
    }

    /// Makes `at` the start of a run and says which one.
    fn cut_at(&mut self, at: usize) -> usize {
        let mut start = 0;
        for i in 0..self.runs.len() {
            if start == at {
                return i;
            }
            let end = start + self.runs[i].len;
            if at < end {
                let rest = Run { len: end - at, format: self.runs[i].format.clone() };
                self.runs[i].len = at - start;
                self.runs.insert(i + 1, rest);
                return i + 1;
            }
            start = end;
        }
        self.runs.len()
    }

    fn tidy(&mut self) {
        self.runs.retain(|r| r.len > 0);
        self.runs.dedup_by(|next, first| {
            let same = next.format == first.format;
            if same {
                first.len += next.len;
            }
            same
        });
    }

    pub fn insert(&mut self, at: usize, text: &str, format: Format) {
        let i = self.cut_at(at);
        self.runs.insert(i, Run { len: text.len(), format });
        self.text.insert_str(at, text);
        self.tidy();
    }

    /// Adds at the end without going over what is there, so long input stays quick.
    /// Past `MOST_RUNS` the last format carries on.
    pub fn push(&mut self, text: &str, format: &Format) {
        let full = self.runs.len() >= MOST_RUNS;
        match self.runs.last_mut() {
            Some(last) if full || last.format == *format => last.len += text.len(),
            _ => self.runs.push(Run { len: text.len(), format: format.clone() }),
        }
        self.text.push_str(text);
    }

    pub fn remove(&mut self, range: Range<usize>) {
        let from = self.cut_at(range.start);
        let to = self.cut_at(range.end);
        self.runs.drain(from..to);
        self.text.replace_range(range, "");
        self.tidy();
    }

    pub fn change(&mut self, range: Range<usize>, mut with: impl FnMut(&mut Format)) {
        let from = self.cut_at(range.start);
        let to = self.cut_at(range.end);
        for run in &mut self.runs[from..to] {
            with(&mut run.format);
        }
        self.tidy();
    }

    /// The part between two places, of the same kind.
    pub fn slice(&self, from: usize, to: usize) -> Body {
        if self.is_picture() {
            return self.clone();
        }
        let mut part = self.clone();
        part.remove(to..part.text.len());
        part.remove(0..from);
        part
    }

    /// Puts the text of `other` at the end; the kind stays.
    pub fn append(&mut self, other: &Body) {
        self.text.push_str(&other.text);
        self.runs.extend(other.runs.iter().cloned());
        self.tidy();
    }

    /// Roughly what it takes in memory, to keep the history small.
    pub fn weight(&self) -> usize {
        64 + self.text.len() + self.runs.len() * 40
    }
}

/// The start of the character cluster at or after `at`.
pub(crate) fn snap(text: &str, at: usize) -> usize {
    let mut at = at.min(text.len());
    while !text.is_char_boundary(at) {
        at += 1;
    }
    let mut cursor = GraphemeCursor::new(at, text.len(), true);
    if cursor.is_boundary(text, 0).unwrap_or(true) { at } else { next_grapheme(text, at) }
}

pub(crate) fn next_grapheme(text: &str, at: usize) -> usize {
    let mut cursor = GraphemeCursor::new(at, text.len(), true);
    cursor.next_boundary(text, 0).ok().flatten().unwrap_or(text.len())
}

pub(crate) fn previous_grapheme(text: &str, at: usize) -> usize {
    let mut cursor = GraphemeCursor::new(at, text.len(), true);
    cursor.prev_boundary(text, 0).ok().flatten().unwrap_or(0)
}

fn blank(word: &str) -> bool {
    word.chars().all(char::is_whitespace)
}

/// The end of the next word.
pub(crate) fn next_word(text: &str, at: usize) -> usize {
    let found = text[at..].split_word_bound_indices().find(|(_, w)| !blank(w));
    found.map_or(text.len(), |(i, w)| snap(text, at + i + w.len()))
}

/// The start of the word before.
pub(crate) fn previous_word(text: &str, at: usize) -> usize {
    let found = text[..at].split_word_bound_indices().rev().find(|(_, w)| !blank(w));
    found.map_or(0, |(i, _)| snap(text, i).min(at))
}

/// The word, or the gap, that holds `at`.
pub(crate) fn word_around(text: &str, at: usize) -> Range<usize> {
    let mut last = 0..0;
    for (i, word) in text.split_word_bound_indices() {
        last = i..i + word.len();
        if at < last.end {
            break;
        }
    }
    last
}

/// Takes out what a mail must not hold: line ends of other systems and controls.
pub(crate) fn clean(text: &str) -> String {
    let text = text.replace("\r\n", "\n").replace('\t', "    ");
    text.chars()
        .filter_map(|c| match c {
            '\n' | '\r' | '\u{2028}' | '\u{2029}' => Some('\n'),
            c if c.is_control() => None,
            c => Some(c),
        })
        .collect()
}

/// Only addresses that lead to a page or a mail.
pub(crate) fn safe_link(address: &str) -> Option<String> {
    let address = address.trim();
    let start = address.get(..8).unwrap_or(address).to_ascii_lowercase();
    let known = start.starts_with("http://") || start.starts_with("https://") || start.starts_with("mailto:");
    let odd = address.len() > 2000
        || address.chars().any(|c| c.is_control() || c.is_whitespace() || matches!(c, '<' | '>' | '"'));
    (known && !odd).then(|| address.to_string())
}

/// What a person typed as an address, with the start they left out.
pub(crate) fn full_address(typed: &str) -> Option<String> {
    let typed = typed.trim();
    if let Some(link) = safe_link(typed) {
        return Some(link);
    }
    if typed.is_empty() || typed.split(['/', '.']).next().is_some_and(|s| s.contains(':')) {
        return None;
    }
    let start = if typed.contains('@') && !typed.contains('/') { "mailto:" } else { "https://" };
    safe_link(&format!("{start}{typed}"))
}

/// The web address in a word, and where it lies in it.
fn web_address(word: &str) -> Option<(Range<usize>, String)> {
    let start = word.len() - word.trim_start_matches(['(', '[', '"', '\'', '<']).len();
    let found = word[start..].trim_end_matches(['.', ',', ';', ':', '!', '?', ')', ']', '"', '\'', '>']);
    let low = found.to_ascii_lowercase();
    let full = if low.starts_with("http://") && low.len() > 7 || low.starts_with("https://") && low.len() > 8 {
        found.to_string()
    } else if low.starts_with("www.") && low[4..].contains('.') {
        format!("https://{found}")
    } else {
        return None;
    };
    Some((start..start + found.len(), safe_link(&full)?))
}

/// Turns the web addresses that end before `upto` into links.
pub(crate) fn linkify(body: &mut Body, from: usize, upto: usize) {
    let mut found = Vec::new();
    let mut at = from;
    for word in body.text[from..upto].split(char::is_whitespace) {
        if let Some((range, link)) = web_address(word) {
            found.push((at + range.start..at + range.end, link));
        }
        at += word.len();
        at += body.text[at..].chars().next().map_or(0, char::len_utf8);
    }
    for (range, link) in found.into_iter().take(200) {
        if body.spans().all(|(r, f)| f.link.is_none() || r.end <= range.start || r.start >= range.end) {
            let link: Arc<str> = link.into();
            body.change(range, |f| f.link = Some(link.clone()));
        }
    }
}

/// Blocks as plain text, the way a mail without formatting would say it.
pub(crate) fn plain_text<'a>(blocks: impl Iterator<Item = &'a Body>, mail: bool) -> String {
    let mut out = String::new();
    let mut number = 0;
    for (i, body) in blocks.enumerate() {
        if i > 0 {
            out.push('\n');
        }
        number = if body.kind == Kind::Number { number + 1 } else { 0 };
        if let Some(image) = &body.image {
            out.push('[');
            out.push_str(&image.key);
            out.push(']');
            continue;
        }
        match body.kind {
            Kind::Bullet if mail => out.push_str("- "),
            Kind::Number if mail => out.push_str(&format!("{number}. ")),
            Kind::Quote if mail => out.push_str("> "),
            _ => {}
        }
        let mut spans = body.spans().peekable();
        let mut words = String::new();
        while let Some((range, format)) = spans.next() {
            words.push_str(&body.text[range]);
            if spans.peek().is_some_and(|(_, next)| next.link == format.link) {
                continue;
            }
            out.push_str(&words);
            if let Some(link) = format.link.as_deref().filter(|_| mail) {
                let short = link.trim_start_matches("mailto:");
                if words != link && words != short && format!("https://{words}") != link {
                    out.push_str(&format!(" ({short})"));
                }
            }
            words.clear();
        }
    }
    out
}
