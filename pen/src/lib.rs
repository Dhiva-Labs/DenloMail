//! Writing with formatting: the text, the cursor and what a mail is made of.
//! It knows nothing about windows or drawing; it says where things are.

mod doc;
mod edit;
mod history;
mod html;
mod types;
mod view;

#[cfg(test)]
mod tests;

pub use types::*;

use doc::{Body, Format, capped, clean, plain_text};
use history::{History, Splice};

/// A place in the text: a block and a byte in it (0 or 1 for a picture).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
struct Pos {
    block: usize,
    at: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    Line,
    Secret,
    Plain,
    Rich,
}

struct Block {
    body: Body,
    /// Gone as soon as the block changes.
    cache: Option<Box<view::Cache>>,
}

/// Text an input method is still working on; it is shown but not yet written.
struct Preedit {
    pos: Pos,
    text: String,
    cursor: usize,
}

/// One text field or mail being written.
pub struct Pen {
    mode: Mode,
    /// Never empty.
    blocks: Vec<Block>,
    anchor: Pos,
    head: Pos,
    /// The cursor belongs to the end of a wrapped line, not the start of the next.
    upstream: bool,
    /// Marks chosen for what is typed next.
    pending: Option<Format>,
    preedit: Option<Preedit>,
    /// What the phone keyboard is composing.
    composing: Option<(usize, std::ops::Range<usize>)>,
    /// The column that up and down aim for.
    goal_x: Option<f32>,
    /// The piece a press took, and by how many clicks.
    drag: Option<(Pos, Pos, u32)>,
    history: History,
    /// Changes of the action under way.
    open: Vec<Splice>,
    setup: Option<(Look, f32)>,
    version: u64,
}

impl Pen {
    fn new(mode: Mode, bodies: Vec<Body>) -> Pen {
        let mut pen = Pen {
            mode,
            blocks: Vec::new(),
            anchor: Pos::default(),
            head: Pos::default(),
            upstream: false,
            pending: None,
            preedit: None,
            composing: None,
            goal_x: None,
            drag: None,
            history: History::default(),
            open: Vec::new(),
            setup: None,
            version: 0,
        };
        pen.fill(bodies);
        pen
    }

    /// Starts over with these blocks; the cursor goes to the end of a field.
    fn fill(&mut self, mut bodies: Vec<Body>) {
        if bodies.is_empty() {
            bodies.push(Body::default());
        }
        self.blocks = bodies.into_iter().map(|body| Block { body, cache: None }).collect();
        self.history = History::default();
        self.moved();
        let last = self.blocks.len() - 1;
        let end = Pos { block: last, at: self.blocks[last].body.len() };
        let pos = if self.mode == Mode::Rich { Pos::default() } else { end };
        (self.anchor, self.head) = (pos, pos);
    }

    /// Replaces blocks without remembering it, and hands back what was there.
    fn put(&mut self, at: usize, remove: usize, new: Vec<Body>) -> Vec<Body> {
        let new = new.into_iter().map(|body| Block { body, cache: None });
        self.blocks.splice(at..at + remove, new).map(|b| b.body).collect()
    }

    fn drop_preedit(&mut self) {
        if let Some(p) = self.preedit.take() {
            if let Some(block) = self.blocks.get_mut(p.pos.block) {
                block.cache = None;
            }
            self.version += 1;
        }
    }

    /// The cursor is about to go elsewhere.
    fn moved(&mut self) {
        self.drop_preedit();
        self.composing = None;
        self.pending = None;
        self.goal_x = None;
        self.drag = None;
        self.upstream = false;
        self.version += 1;
    }

    fn bodies(&self) -> impl Iterator<Item = &Body> {
        self.blocks.iter().map(|b| &b.body)
    }

    fn lines(mode: Mode, text: &str) -> Vec<Body> {
        let mut text = clean(capped(text));
        if matches!(mode, Mode::Line | Mode::Secret) {
            text = text.replace('\n', " ");
        }
        text.split('\n').map(|line| Body::new(Kind::Text, line, Format::default())).collect()
    }

    /// One line without formatting: a field.
    pub fn line(text: &str) -> Pen {
        Pen::new(Mode::Line, Self::lines(Mode::Line, text))
    }

    /// A field shown as dots that never copies out.
    pub fn secret(text: &str) -> Pen {
        Pen::new(Mode::Secret, Self::lines(Mode::Secret, text))
    }

    /// Several lines without formatting.
    pub fn plain(text: &str) -> Pen {
        Pen::new(Mode::Plain, Self::lines(Mode::Plain, text))
    }

    /// A mail.
    pub fn rich() -> Pen {
        Pen::new(Mode::Rich, Vec::new())
    }

    /// A saved draft.
    pub fn from_html(html: &str) -> Pen {
        Pen::new(Mode::Rich, html::read(html))
    }

    pub fn set_text(&mut self, text: &str) {
        self.fill(Self::lines(self.mode, text));
    }

    /// Text an input method is working on; `type_text` or an empty text ends it.
    pub fn compose(&mut self, text: &str, cursor: Option<(usize, usize)>) {
        let text = clean(capped(text)).replace('\n', " ");
        if !text.is_empty() && self.has_selection() {
            self.backspace(false);
        }
        if self.blocks[self.head.block].body.is_picture() {
            return;
        }
        self.drop_preedit();
        if text.is_empty() {
            return;
        }
        let mut at = cursor.map_or(text.len(), |c| c.1.min(text.len()));
        while !text.is_char_boundary(at) {
            at -= 1;
        }
        self.blocks[self.head.block].cache = None;
        self.preedit = Some(Preedit { pos: self.head, text, cursor: at });
        self.version += 1;
    }

    pub fn has_selection(&self) -> bool {
        self.anchor != self.head
    }

    pub fn text(&self) -> String {
        plain_text(self.bodies(), self.mode == Mode::Rich)
    }

    pub fn is_empty(&self) -> bool {
        let first = &self.blocks[0].body;
        self.blocks.len() == 1 && !first.is_picture() && first.text.is_empty() && first.kind == Kind::Text
    }

    /// Changes whenever something looks different.
    pub fn version(&self) -> u64 {
        self.version
    }

    /// The mail for sending.
    pub fn html(&self) -> String {
        html::write(self.bodies())
    }
}
