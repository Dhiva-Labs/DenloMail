//! What goes in and out of a pen. Plain values, so a window can keep them around.

use parley::Layout;

/// A colour as red, green, blue and how solid.
pub type Brush = [u8; 4];

/// The shared text machinery; the window owns it and lends it for laying out.
pub struct Fonts<'a> {
    pub fonts: &'a mut parley::FontContext,
    pub layouts: &'a mut parley::LayoutContext<Brush>,
}

/// How the text should look where it is shown.
#[derive(Debug, Clone, PartialEq)]
pub struct Look {
    pub family: String,
    pub size: f32,
    /// Times the size.
    pub line_height: f32,
    pub weight: f32,
    pub ink: Brush,
    /// Quotes and list markers.
    pub soft: Brush,
    pub link: Brush,
    /// The highlight behind marked text.
    pub marker: Brush,
    /// Layouts are made in physical pixels, so everything returned is in them.
    pub scale: f32,
}

/// The marks on a piece of text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Style {
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strike: bool,
    pub marked: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mark {
    Bold,
    Italic,
    Underline,
    Strike,
    Marked,
}

/// What a whole paragraph is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Kind {
    #[default]
    Text,
    Title,
    Heading,
    Bullet,
    Number,
    Quote,
    Picture,
}

/// Text colours that read well on white.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Colour {
    #[default]
    Default,
    Red,
    Orange,
    Green,
    Blue,
    Purple,
    Grey,
}

impl Colour {
    pub const ALL: [Colour; 7] =
        [Self::Default, Self::Red, Self::Orange, Self::Green, Self::Blue, Self::Purple, Self::Grey];

    /// `Default` is the ink of the look; on paper that is near black.
    pub fn rgb(self) -> Brush {
        let [r, g, b] = match self {
            Self::Default => [0x1b, 0x15, 0x30],
            Self::Red => [0xb3, 0x26, 0x1e],
            Self::Orange => [0xa8, 0x50, 0x00],
            Self::Green => [0x2e, 0x6b, 0x1f],
            Self::Blue => [0x1d, 0x5f, 0xb8],
            Self::Purple => [0x6b, 0x3f, 0xa0],
            Self::Grey => [0x6b, 0x66, 0x75],
        };
        [r, g, b, 255]
    }
}

/// Where the cursor should go.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Move {
    Left,
    Right,
    WordLeft,
    WordRight,
    Up,
    Down,
    LineStart,
    LineEnd,
    Start,
    End,
    /// By this many physical pixels.
    PageUp(f32),
    PageDown(f32),
}

/// How wide a picture is shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Size {
    Small,
    #[default]
    Fit,
    Full,
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

/// The selected picture.
#[derive(Debug, Clone, PartialEq)]
pub struct Picture {
    pub key: String,
    /// Its own size in logical pixels.
    pub width: u32,
    pub height: u32,
    pub size: Size,
    /// Where it is shown; empty before the first layout.
    pub rect: Rect,
}

/// What goes to and comes from the clipboard.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Clip {
    pub text: String,
    pub html: Option<String>,
}

/// Everything to draw, measured from the top left of the text.
#[derive(Default)]
pub struct Scene<'a> {
    pub blocks: Vec<SceneBlock<'a>>,
    pub pictures: Vec<ScenePicture<'a>>,
    /// Bars beside quotes.
    pub bars: Vec<Rect>,
    /// Behind marked text; draw first.
    pub highlights: Vec<Rect>,
    /// Behind selected text, over the highlights.
    pub selection: Vec<Rect>,
    /// None while something is selected.
    pub caret: Option<Rect>,
    /// Lines under text an input method is still working on.
    pub composing: Vec<Rect>,
}

pub struct SceneBlock<'a> {
    pub x: f32,
    pub y: f32,
    pub layout: &'a Layout<Brush>,
    pub marker: Option<Marker<'a>>,
}

/// What stands in front of a list item.
pub enum Marker<'a> {
    /// A round dot around this centre.
    Dot {
        x: f32,
        y: f32,
        radius: f32,
    },
    Number {
        x: f32,
        y: f32,
        layout: &'a Layout<Brush>,
    },
}

pub struct ScenePicture<'a> {
    pub key: &'a str,
    pub rect: Rect,
    pub selected: bool,
}
