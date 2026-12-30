//! Mails as their senders made them, laid out and drawn on a thread of their
//! own. The screen only ever copies finished tiles, so it never waits for one.

use crate::News;
use lightmail_kit::node::{Pointer, Touch, TouchKind};
use lightmail_kit::paint::{Box2, Pane, PaneTile};
use lightmail_kit::shell::Waker;
use lightmail_kit::text::key_of;
use lightmail_page::{Look, Page, Ready, Source};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};

/// The height of a tile, in physical pixels.
const TILE: i32 = 256;
/// Tiles drawn ahead of what can be seen.
const AHEAD: i32 = 2;
/// Tiles of one mail that are kept.
const KEPT: usize = 22;

/// What the screen has to know about a mail that is laid out.
#[derive(Debug, Clone, Default)]
pub struct Facts {
    /// On the screen, in logical pixels.
    pub width: f32,
    pub height: f32,
    pub designed: bool,
    pub backdrop: [u8; 4],
    pub blocked: u32,
    /// Older mail below an answer is folded away.
    pub folded: bool,
    version: u64,
    /// In physical pixels.
    size: (i32, i32),
}

pub enum Ask {
    Build {
        html: Option<String>,
        text: String,
        look: Look,
        fonts: Box<parley::FontContext>,
    },
    Look(Look),
    Give(Vec<(String, Ready)>),
    Paint {
        version: u64,
        index: i32,
    },
    Touch(Touch),
    Unfold,
    SelectAll,
    Unselect,
    /// The words that are selected, for the clipboard.
    Copy,
    Drop,
}

/// What the thread has to say about the mail with this number.
pub enum Says {
    /// It is laid out (again). With the pictures it wants, and for how many
    /// pixels across there is room.
    Laid(Facts, Vec<(String, u32)>),
    Tile {
        version: u64,
        index: i32,
        width: i32,
        pixels: Vec<u8>,
    },
    Follow(String),
    Pointer(Pointer),
    Copied(String),
}

pub struct Said {
    pub id: u64,
    pub what: Says,
}

/// The way to the thread.
#[derive(Clone)]
pub struct Pages(Sender<(u64, Ask)>);

impl Pages {
    pub fn start(waker: Waker<News>) -> Self {
        let (sender, asks) = channel();
        let work = move || run(asks, &waker);
        let _ = std::thread::Builder::new().name("mail-pages".into()).stack_size(16 << 20).spawn(work);
        Pages(sender)
    }

    pub fn ask(&self, id: u64, ask: Ask) {
        let _ = self.0.send((id, ask));
    }
}

struct Laid {
    page: Page,
    look: Look,
    zoom: f32,
    from: Option<(f32, f32)>,
    pointer: Pointer,
}

impl Laid {
    /// A page that is wider than its place is laid out as wide as it wants and
    /// shown smaller.
    fn fit(&mut self) {
        // On a phone, words at their own size matter more than the design.
        if self.look.width < 620.0 {
            self.page.narrow();
        }
        let wide = self.page.size().0.max(1.0);
        let zoom = self.look.width / wide;
        self.zoom = if zoom < 0.98 { zoom.max(0.3) } else { 1.0 };
        if self.zoom < 1.0 {
            let look = Look { width: wide, scale: self.look.scale * self.zoom, ..self.look.clone() };
            self.page.set_look(&look);
        }
    }

    fn facts(&self) -> Facts {
        let (w, h) = self.page.size();
        let scale = self.look.scale * self.zoom;
        Facts {
            width: w * self.zoom,
            height: h * self.zoom,
            designed: self.page.designed(),
            backdrop: self.page.backdrop(),
            blocked: self.page.blocked(),
            folded: self.page.folded(),
            version: self.page.version(),
            size: ((w * scale).round() as i32, (h * scale).ceil() as i32),
        }
    }

    fn say(&mut self) -> Says {
        let wanted = self.page.wanted();
        let wanted = wanted.into_iter().map(|address| (address.clone(), self.page.room(&address))).collect();
        Says::Laid(self.facts(), wanted)
    }

    /// Does what a pointer or finger asks for. Says whether it looks different.
    fn touch(&mut self, touch: Touch, tell: &dyn Fn(Says)) -> bool {
        let at = (touch.x / self.zoom, touch.y / self.zoom);
        let page = &mut self.page;
        let before = page.version();
        match touch.kind {
            TouchKind::Move => {
                let pointer = if page.link_at(at.0, at.1).is_some() {
                    Pointer::Hand
                } else if page.text_at(at.0, at.1) {
                    Pointer::Text
                } else {
                    Pointer::Arrow
                };
                if pointer != self.pointer {
                    self.pointer = pointer;
                    tell(Says::Pointer(pointer));
                }
            }
            TouchKind::Down => {
                match touch.count {
                    2 => page.select_word(at),
                    3 => page.select((0.0, at.1), (f32::MAX / 4.0, at.1)),
                    _ if touch.shift && self.from.is_some() => page.select(self.from.unwrap_or(at), at),
                    _ if page.selected().is_some() => page.clear_selection(),
                    _ => {}
                }
                if !touch.shift {
                    self.from = Some(at);
                }
            }
            TouchKind::Drag if touch.count <= 1 => page.select(self.from.unwrap_or(at), at),
            TouchKind::Hold => {
                page.select_word(at);
                self.from = Some(at);
            }
            TouchKind::Tap => {
                let nothing = page.selected().is_none_or(|s| s.is_empty());
                if touch.finger && !nothing {
                    page.clear_selection();
                } else if nothing
                    && touch.count == 1
                    && let Some(link) = page.link_at(at.0, at.1)
                {
                    tell(Says::Follow(link));
                }
            }
            _ => {}
        }
        page.version() != before
    }
}

/// A mail that breaks the viewer is shown as its plain words; the next one gets
/// its own chance.
fn run(asks: Receiver<(u64, Ask)>, waker: &Waker<News>) {
    let mut pages: HashMap<u64, Laid> = HashMap::new();
    while let Ok((id, ask)) = asks.recv() {
        let plain = match &ask {
            Ask::Build { text, look, fonts, .. } => Some((text.clone(), look.clone(), fonts.clone())),
            _ => None,
        };
        let work = || answer(id, ask, &mut pages, waker);
        if std::panic::catch_unwind(std::panic::AssertUnwindSafe(work)).is_ok() {
            continue;
        }
        pages.remove(&id);
        let Some((text, look, fonts)) = plain else { continue };
        let ask = Ask::Build { html: None, text, look, fonts };
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| answer(id, ask, &mut pages, waker)));
    }
}

fn answer(id: u64, ask: Ask, pages: &mut HashMap<u64, Laid>, waker: &Waker<News>) {
    {
        let tell = |what| waker.tell(News::Page(Said { id, what }));
        if let Ask::Build { html, text, look, fonts } = ask {
            let source = match &html {
                Some(html) if !html.trim().is_empty() => Source::Html(html),
                _ => Source::Text(&text),
            };
            let page = Page::new(source, &look, *fonts);
            let mut laid = Laid { page, look, zoom: 1.0, from: None, pointer: Pointer::Arrow };
            laid.fit();
            tell(laid.say());
            pages.insert(id, laid);
            return;
        }
        let Some(laid) = pages.get_mut(&id) else { return };
        let changed = match ask {
            Ask::Look(look) => {
                laid.page.set_look(&look);
                laid.look = look;
                laid.fit();
                true
            }
            Ask::Give(pictures) => {
                laid.page.give_all(pictures);
                laid.fit();
                true
            }
            Ask::Paint { version, index } => {
                let facts = laid.facts();
                if version == facts.version {
                    let (width, height) = (facts.size.0, (facts.size.1 - index * TILE).clamp(0, TILE));
                    let mut pixels = vec![0; (width * height * 4) as usize];
                    laid.page.paint(&mut pixels, width as u16, height as u16, 0.0, (index * TILE) as f32);
                    tell(Says::Tile { version, index, width, pixels });
                }
                false
            }
            Ask::Touch(touch) => laid.touch(touch, &tell),
            Ask::Unfold => {
                laid.page.unfold();
                true
            }
            Ask::SelectAll => {
                laid.page.select_all();
                true
            }
            Ask::Unselect => {
                laid.page.clear_selection();
                true
            }
            Ask::Copy => {
                if let Some(text) = laid.page.selected().filter(|s| !s.is_empty()) {
                    tell(Says::Copied(text));
                }
                false
            }
            Ask::Drop => {
                pages.remove(&id);
                return;
            }
            Ask::Build { .. } => false,
        };
        if changed {
            tell(laid.say());
        }
    }
}

struct Tile {
    version: u64,
    width: i32,
    pixels: Arc<Vec<u8>>,
    used: u64,
}

/// The finished tiles of one mail, on the screen's side.
pub struct Tiles {
    id: u64,
    pages: Pages,
    pub facts: Facts,
    ready: HashMap<i32, Tile>,
    /// What was asked for and isn't here yet.
    asked: HashMap<i32, u64>,
    turn: u64,
}

impl Drop for Tiles {
    fn drop(&mut self) {
        self.pages.ask(self.id, Ask::Drop);
    }
}

impl Tiles {
    pub fn new(id: u64, pages: Pages, facts: Facts) -> Self {
        Tiles { id, pages, facts, ready: HashMap::new(), asked: HashMap::new(), turn: 0 }
    }

    pub fn laid(&mut self, facts: Facts) {
        if facts.size.0 != self.facts.size.0 {
            self.ready.clear();
        }
        self.facts = facts;
    }

    pub fn came(&mut self, version: u64, index: i32, width: i32, pixels: Vec<u8>) {
        if self.asked.get(&index) == Some(&version) {
            self.asked.remove(&index);
        }
        if width == self.facts.size.0 {
            self.ready.insert(index, Tile { version, width, pixels: Arc::new(pixels), used: self.turn });
        }
        while self.ready.len() > KEPT {
            let Some(oldest) = self.ready.iter().min_by_key(|(_, t)| t.used).map(|(i, _)| *i) else { break };
            self.ready.remove(&oldest);
        }
    }

    fn need(&mut self, index: i32) {
        let version = self.facts.version;
        let last = (self.facts.size.1 - 1) / TILE;
        let fresh = self.ready.get(&index).is_some_and(|t| t.version == version);
        if index < 0 || index > last || fresh || self.asked.get(&index) == Some(&version) {
            return;
        }
        self.asked.insert(index, version);
        self.pages.ask(self.id, Ask::Paint { version, index });
    }

    /// Has the beginning drawn before anyone sees it.
    pub fn begin(&mut self, height: i32) {
        for index in 0..=height / TILE {
            self.need(index);
        }
    }
}

/// Shows the tiles of a mail.
pub struct Shown(pub Rc<RefCell<Tiles>>);

impl Pane for Shown {
    fn version(&self, area: &Box2) -> u64 {
        let mut tiles = self.0.borrow_mut();
        tiles.turn += 1;
        let turn = tiles.turn;
        let (first, last) = (area.t.div_euclid(TILE), (area.b - 1).div_euclid(TILE));
        let mut print = key_of((tiles.id, tiles.facts.size.0));
        for index in first..=last {
            tiles.need(index);
            let version = tiles.ready.get_mut(&index).map_or(0, |tile| {
                tile.used = turn;
                tile.version + 1
            });
            print = key_of((print, index, version));
        }
        for by in 1..=AHEAD {
            tiles.need(last + by);
        }
        tiles.need(first - 1);
        print
    }

    fn tiles(&self, area: &Box2) -> Vec<PaneTile> {
        // Asks for what is missing, too.
        self.version(area);
        let tiles = self.0.borrow();
        let (first, last) = (area.t.div_euclid(TILE), (area.b - 1).div_euclid(TILE));
        let ready = (first..=last).filter_map(|index| Some((index, tiles.ready.get(&index)?)));
        ready
            .filter(|(_, tile)| tile.width > 0)
            .map(|(index, tile)| {
                let height = tile.pixels.len() as i32 / 4 / tile.width;
                PaneTile {
                    print: key_of((tiles.id, index, tile.version, tile.width, "tile")),
                    at: Box2::new(0, index * TILE, tile.width, index * TILE + height),
                    pixels: tile.pixels.clone(),
                }
            })
            .collect()
    }

    fn paint(&self, area: &Box2, row: &mut dyn FnMut(i32, &mut dyn FnMut(&mut [u8]))) {
        let tiles = self.0.borrow();
        let back = tiles.facts.backdrop;
        for y in area.t..area.b {
            let tile = tiles.ready.get(&y.div_euclid(TILE));
            row(y, &mut |to| {
                // The place can be a pixel wider than the mail, when both were rounded.
                let from = tile.and_then(|tile| {
                    let wide = (tile.width - area.l).clamp(0, area.r - area.l) as usize * 4;
                    let start = (y.rem_euclid(TILE) * tile.width + area.l) as usize * 4;
                    tile.pixels.get(start..start + wide)
                });
                let (there, rest) = to.split_at_mut(from.map_or(0, <[u8]>::len));
                there.copy_from_slice(from.unwrap_or_default());
                rest.as_chunks_mut::<4>().0.fill(back);
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_place_wider_than_the_mail_still_shows_it() {
        let (sender, _asks) = channel();
        let facts = Facts {
            width: 10.0,
            height: 4.0,
            designed: false,
            backdrop: [9; 4],
            blocked: 0,
            folded: false,
            version: 1,
            size: (10, 4),
        };
        let mut tiles = Tiles::new(1, Pages(sender), facts);
        tiles.came(1, 0, 10, vec![5; 10 * 4 * 4]);
        let shown = Shown(Rc::new(RefCell::new(tiles)));
        // What there is, then one column and one line more than that.
        shown.paint(&Box2::new(2, 0, 11, 5), &mut |y, draw| {
            let mut line = vec![0; 9 * 4];
            draw(&mut line);
            let expected = if y < 4 { [vec![5; 8 * 4], vec![9; 4]].concat() } else { vec![9; 9 * 4] };
            assert_eq!(line, expected, "line {y}");
        });
    }
}
