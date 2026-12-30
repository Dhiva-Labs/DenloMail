//! Words on the screen: the bundled font, line breaking and shortening, and a
//! memory of what was laid out, so a scrolling list costs next to nothing.

use crate::Ink;
use parley::fontique::Blob;
use parley::{
    Alignment, AlignmentOptions, FontContext, FontFamily, FontFamilyName, FontFeature, FontFeatures, FontWeight,
    GenericFamily, Layout, LayoutContext, LineHeight, StyleProperty,
};
use std::borrow::Cow;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

pub const FAMILY: &str = "Instrument Sans";
const FONT: &[u8] = include_bytes!("../fonts/InstrumentSans.ttf");
/// Frames after which words that weren't shown are forgotten.
const KEPT: u32 = 90;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Side {
    #[default]
    Start,
    Middle,
    End,
}

/// How words look. Sizes are in logical pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Type {
    pub size: f32,
    pub weight: f32,
    pub ink: Ink,
    /// The height of a line.
    pub line: f32,
    /// Space between letters, in parts of the size.
    pub tracking: f32,
    /// At most this many lines; more are shortened with "…". 0 means any.
    pub lines: u16,
    pub side: Side,
    pub underline: bool,
}

impl Type {
    pub const fn new(size: f32, weight: f32, ink: Ink) -> Self {
        Type { size, weight, ink, line: size * 1.4, tracking: 0.0, lines: 1, side: Side::Start, underline: false }
    }
}

/// Words that are laid out, in physical pixels.
pub struct Words {
    pub id: u64,
    pub layout: Layout<Ink>,
    pub width: f32,
    pub height: f32,
}

#[derive(PartialEq, Eq, Hash)]
struct Key {
    text: Rc<str>,
    numbers: [u32; 6],
    ink: Ink,
    lines: u16,
    side: Side,
    underline: bool,
    bold: Vec<(usize, usize)>,
}

pub struct Fonts {
    pub fonts: FontContext,
    pub layouts: LayoutContext<Ink>,
    known: HashMap<Key, (Arc<Words>, u32)>,
    turn: u32,
}

/// A number no other thing on the screen has or ever had.
pub(crate) fn new_id() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

pub fn family() -> FontFamily<'static> {
    const LIST: &[FontFamilyName] = &[
        FontFamilyName::named(FAMILY),
        FontFamilyName::Generic(GenericFamily::SystemUi),
        FontFamilyName::Generic(GenericFamily::Emoji),
    ];
    FontFamily::List(Cow::Borrowed(LIST))
}

impl Default for Fonts {
    fn default() -> Self {
        let mut fonts = FontContext::new();
        fonts.collection.register_fonts(Blob::new(Arc::new(FONT)), None);
        Fonts { fonts, layouts: LayoutContext::new(), known: HashMap::new(), turn: 0 }
    }
}

impl Fonts {
    /// Called once for each frame.
    pub(crate) fn next_turn(&mut self) {
        self.turn += 1;
        if self.turn.is_multiple_of(KEPT) {
            let oldest = self.turn - KEPT;
            self.known.retain(|_, (_, used)| *used >= oldest);
        }
    }

    /// `width` is in physical pixels. `bold` are the byte ranges to stress.
    pub fn words(
        &mut self,
        text: &Rc<str>,
        look: &Type,
        scale: f32,
        width: Option<f32>,
        bold: &[(usize, usize)],
    ) -> Arc<Words> {
        let room = width.map_or(f32::MAX, |w| w.max(1.0).ceil());
        let numbers = [look.size, look.weight, look.line, look.tracking, scale, room].map(f32::to_bits);
        let key = Key {
            text: text.clone(),
            numbers,
            ink: look.ink,
            lines: look.lines,
            side: look.side,
            underline: look.underline,
            bold: bold.to_vec(),
        };
        if let Some((words, used)) = self.known.get_mut(&key) {
            *used = self.turn;
            return words.clone();
        }
        // The same words get the same number whenever they are laid out, so what
        // was drawn with them can be used again.
        let id = key_of(&key);
        let words = Arc::new(self.make(id, text, look, scale, width.map(|_| room), bold));
        self.known.insert(key, (words.clone(), self.turn));
        words
    }

    fn make(
        &mut self,
        id: u64,
        text: &str,
        look: &Type,
        scale: f32,
        room: Option<f32>,
        bold: &[(usize, usize)],
    ) -> Words {
        // What nobody can see isn't worth shaping.
        let text = if look.lines > 0 { &text[..text.floor_char_boundary(look.lines as usize * 600)] } else { text };
        let flat: Cow<str> =
            if look.lines == 1 && text.contains('\n') { text.replace('\n', " ").into() } else { text.into() };
        let mut layout = self.shape(&flat, look, scale, bold);
        let wrap = if look.lines == 1 { None } else { room };
        layout.break_all_lines(wrap);
        if let Some(room) = room
            && look.lines > 0
            && (layout.len() > look.lines as usize || layout.width() > room + 0.5)
        {
            let start = match layout.get(look.lines as usize - 1) {
                Some(line) if look.lines > 1 => line.text_range().start,
                _ => 0,
            };
            let rest = flat[start..].replace('\n', " ");
            let short = format!("{}{}", &flat[..start], self.shorten(&rest, look, scale, room));
            layout = self.shape(&short, look, scale, bold);
            layout.break_all_lines(wrap);
        }
        let (width, height) = (layout.width(), layout.height());
        if look.side != Side::Start {
            let side = if look.side == Side::Middle { Alignment::Center } else { Alignment::End };
            layout.break_all_lines(Some(room.unwrap_or(width).max(width)));
            layout.set_alignment(side, AlignmentOptions::default());
        }
        Words { id, layout, width, height }
    }

    fn shorten(&mut self, text: &str, look: &Type, scale: f32, room: f32) -> String {
        let mut line = self.shape(text, look, scale, &[]);
        line.break_all_lines(None);
        if line.width() <= room {
            return text.to_owned();
        }
        let mut dots = self.shape("…", look, scale, &[]);
        dots.break_all_lines(None);
        let mut end = parley::Cursor::from_point(&line, room - dots.width(), 1.0).index();
        loop {
            let short = format!("{}…", text[..text.floor_char_boundary(end)].trim_end());
            let mut tried = self.shape(&short, look, scale, &[]);
            tried.break_all_lines(None);
            if tried.width() <= room || end == 0 {
                return short;
            }
            end = text.floor_char_boundary(end - 1);
        }
    }

    fn shape(&mut self, text: &str, look: &Type, scale: f32, bold: &[(usize, usize)]) -> Layout<Ink> {
        // Figures of the same width, so times and sizes don't jump.
        const FIGURES: &[FontFeature] = &[FontFeature::new(parley::setting::Tag::new(b"tnum"), 1)];
        let mut builder = self.layouts.ranged_builder(&mut self.fonts, text, scale, true);
        builder.push_default(family());
        builder.push_default(StyleProperty::FontSize(look.size));
        builder.push_default(StyleProperty::FontWeight(FontWeight::new(look.weight)));
        builder.push_default(StyleProperty::Brush(look.ink));
        builder.push_default(StyleProperty::LineHeight(LineHeight::Absolute(look.line)));
        builder.push_default(StyleProperty::LetterSpacing(look.tracking * look.size));
        builder.push_default(StyleProperty::FontFeatures(FontFeatures::List(Cow::Borrowed(FIGURES))));
        builder.push_default(StyleProperty::Underline(look.underline));
        // A word wider than its place is broken rather than cut off.
        builder.push_default(StyleProperty::OverflowWrap(parley::OverflowWrap::BreakWord));
        for (start, end) in bold {
            let end = text.floor_char_boundary((*end).min(text.len()));
            let start = text.floor_char_boundary((*start).min(end));
            if start < end {
                builder.push(StyleProperty::FontWeight(FontWeight::new(700.0)), start..end);
            }
        }
        builder.build(text)
    }
}

/// Mixes numbers into one that stands for all of them.
#[derive(Clone, Copy, Default)]
pub(crate) struct Mix(pub u64);

impl Hasher for Mix {
    fn finish(&self) -> u64 {
        self.0
    }

    fn write(&mut self, bytes: &[u8]) {
        for part in bytes.chunks(8) {
            let mut whole = [0; 8];
            whole[..part.len()].copy_from_slice(part);
            self.write_u64(u64::from_le_bytes(whole));
        }
    }

    fn write_u64(&mut self, n: u64) {
        self.0 = (self.0.rotate_left(23) ^ n).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    }

    fn write_u32(&mut self, n: u32) {
        self.write_u64(n.into());
    }

    fn write_i32(&mut self, n: i32) {
        self.write_u64(n as u64);
    }
}

pub fn key_of(what: impl Hash) -> u64 {
    let mut mix = Mix(17);
    what.hash(&mut mix);
    mix.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_words_are_shortened_to_the_room_there_is() {
        let mut fonts = Fonts::default();
        let text: Rc<str> = "Three pieces left our workshop this morning, wrapped in paper".into();
        let mut look = Type::new(13.0, 400.0, [0, 0, 0, 255]);
        for lines in [1, 2, 3] {
            look.lines = lines;
            for room in [40.0, 90.0, 200.0, 500.0] {
                let words = fonts.words(&text, &look, 1.5, Some(room), &[]);
                assert!(words.layout.len() <= lines as usize, "{} lines in {room}", words.layout.len());
                assert!(words.width <= room + 1.0, "{} in {room}", words.width);
            }
        }
        let same = fonts.words(&text, &look, 1.5, Some(500.0), &[]);
        assert_eq!(same.id, fonts.words(&text, &look, 1.5, Some(500.0), &[]).id);
        for text in ["", "\n", "שלום עולם", "あいうえお", "👩‍👩‍👧 family", "a\nb\nc"] {
            fonts.words(&text.into(), &look, 2.0, Some(10.0), &[(0, 99)]);
        }
    }
}
