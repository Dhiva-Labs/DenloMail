//! From what should be on the screen to pixels. Only what changed is drawn, and
//! what scrolls is drawn once in strips that are then only moved.

use crate::Ink;
use crate::text::{Mix, Words, new_id};
use std::collections::{HashMap, HashSet};
use std::hash::Hasher;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use vello_cpu::color::{AlphaColor, Srgb};
use vello_cpu::kurbo::{Affine, BezPath, Rect as Area, RoundedRect, RoundedRectRadii, Shape, Stroke};
use vello_cpu::peniko::{Extend, ImageAlphaType, ImageQuality, ImageSampler};
use vello_cpu::{
    Glyph, Image, ImageSource, PixelMetadata, Pixmap, PixmapMut, RasterizerSettings, RenderContext, RenderSettings,
};
use vello_cpu::{Resources, TargetInit};

/// The height of the strips scrolling things are drawn in.
const STRIP: i32 = 192;
/// How high the parts are that threads share among each other.
const PIECE: i32 = 96;
/// What changed is looked up in squares of this size.
const CELL: i32 = 64;

/// A box in physical pixels: left, top, right, bottom.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub struct Box2 {
    pub l: i32,
    pub t: i32,
    pub r: i32,
    pub b: i32,
}

impl Box2 {
    pub fn new(l: i32, t: i32, r: i32, b: i32) -> Self {
        Box2 { l, t, r, b }
    }

    pub fn is_empty(&self) -> bool {
        self.r <= self.l || self.b <= self.t
    }

    pub fn and(&self, o: &Box2) -> Box2 {
        Box2 { l: self.l.max(o.l), t: self.t.max(o.t), r: self.r.min(o.r), b: self.b.min(o.b) }
    }

    pub fn moved(&self, dx: i32, dy: i32) -> Box2 {
        Box2 { l: self.l + dx, t: self.t + dy, r: self.r + dx, b: self.b + dy }
    }

    pub fn grown(&self, by: i32) -> Box2 {
        Box2 { l: self.l - by, t: self.t - by, r: self.r + by, b: self.b + by }
    }

    pub fn width(&self) -> i32 {
        (self.r - self.l).max(0)
    }

    pub fn height(&self) -> i32 {
        (self.b - self.t).max(0)
    }

    fn mix(&self, mix: &mut Mix) {
        mix.write_u64((self.l as u32 as u64) << 32 | self.t as u32 as u64);
        mix.write_u64((self.r as u32 as u64) << 32 | self.b as u32 as u64);
    }

    fn area(&self) -> Area {
        Area::new(self.l.into(), self.t.into(), self.r.into(), self.b.into())
    }
}

/// A picture that is ready to be drawn.
pub struct Picture {
    pub id: u64,
    pixels: Arc<Pixmap>,
}

impl Picture {
    /// From rows of red, green, blue and opacity.
    pub fn new(width: u16, height: u16, rgba: Vec<u8>) -> Option<Self> {
        Self::made(width, height, rgba, ImageAlphaType::Alpha)
    }

    /// The same, with the opacity already multiplied in.
    pub fn premultiplied(width: u16, height: u16, rgba: Vec<u8>) -> Option<Self> {
        Self::made(width, height, rgba, ImageAlphaType::AlphaPremultiplied)
    }

    fn made(width: u16, height: u16, rgba: Vec<u8>, kind: ImageAlphaType) -> Option<Self> {
        if width == 0 || height == 0 || rgba.len() != width as usize * height as usize * 4 {
            return None;
        }
        let see_through = rgba.as_chunks::<4>().0.iter().any(|p| p[3] != 255);
        let pixels = Pixmap::from_parts(rgba, width, height, PixelMetadata::new(kind, see_through));
        Some(Picture { id: new_id(), pixels: Arc::new(pixels) })
    }

    pub fn size(&self) -> (f32, f32) {
        (self.pixels.width().into(), self.pixels.height().into())
    }
}

/// Something that draws itself, such as a designed mail.
pub trait Pane {
    /// Changes whenever this part of it would look different. Asked for each
    /// frame and each part that can be seen.
    fn version(&self, area: &Box2) -> u64;
    /// Fills `rows`, the first of which is at the top of `area`, with red,
    /// green, blue and opacity (which has to be full).
    fn paint(&self, area: &Box2, row: &mut dyn FnMut(i32, &mut dyn FnMut(&mut [u8])));
    /// The finished tiles of this part of it, for a graphics chip. Where there
    /// is none yet, what lies below shows.
    fn tiles(&self, area: &Box2) -> Vec<PaneTile>;
}

/// A piece of a [`Pane`] that is ready.
pub struct PaneTile {
    pub print: u64,
    /// Where it lies in the pane.
    pub at: Box2,
    pub pixels: Arc<Vec<u8>>,
}

/// Something that is drawn. All of it can be done by any thread.
#[derive(Clone)]
pub enum Drawn {
    Fill {
        ink: Ink,
        radius: [f32; 4],
    },
    /// A line along the inside of the edge.
    Edge {
        ink: Ink,
        radius: [f32; 4],
        width: f32,
    },
    /// Everything in the box but outside its round corners.
    Corners {
        ink: Ink,
        radius: [f32; 4],
    },
    Shadow {
        ink: Ink,
        radius: f32,
        blur: f32,
        rect: Box2,
    },
    Words {
        words: Arc<Words>,
    },
    /// A drawing on a field of 24 by 24.
    Icon {
        path: Arc<BezPath>,
        id: u64,
        ink: Ink,
        stroke: f32,
        filled: bool,
    },
    Picture {
        picture: Arc<Picture>,
        radius: [f32; 4],
        cover: bool,
        alpha: f32,
    },
}

pub enum What {
    Drawn(Drawn),
    Pane { pane: Rc<dyn Pane> },
    Written(crate::written::Written),
    Layer(Box<Layer>),
}

impl From<Drawn> for What {
    fn from(drawn: Drawn) -> Self {
        What::Drawn(drawn)
    }
}

/// Things that move together.
pub struct Layer {
    pub key: u64,
    /// Where the things' own corner is.
    pub x: i32,
    pub y: i32,
    /// How wide the strips are.
    pub width: i32,
    pub back: Ink,
    pub alpha: f32,
    /// How much black lies on it, from 0 to 1.
    pub shade: f32,
    /// From where to where all things are there, for what is drawn before it
    /// comes into view.
    pub full: (i32, i32),
    pub things: Vec<Thing>,
}

impl Layer {
    /// Whether nothing below it can be seen.
    fn hides(&self) -> bool {
        self.back[3] == 255 && self.alpha >= 1.0
    }
}

pub struct Thing {
    /// Where it is, and for a layer the window it is seen through.
    pub at: Box2,
    /// Nothing is drawn outside of this.
    pub clip: Box2,
    pub what: What,
}

impl Thing {
    fn seen(&self) -> Box2 {
        let at = match &self.what {
            What::Drawn(Drawn::Shadow { blur, rect, .. }) => rect.grown((blur * 2.6).ceil() as i32),
            What::Drawn(Drawn::Words { .. }) => self.at.grown(3),
            _ => self.at,
        };
        at.and(&self.clip)
    }

    /// Stands for how this looks in `area`.
    fn mix(&self, area: &Box2) -> u64 {
        let mut mix = Mix(1);
        self.at.mix(&mut mix);
        self.clip.mix(&mut mix);
        let radii = |mix: &mut Mix, radius: &[f32; 4]| radius.iter().for_each(|r| mix.write_u32(r.to_bits()));
        match &self.what {
            What::Drawn(drawn) => match drawn {
                Drawn::Fill { ink, radius } => {
                    mix.write_u32(u32::from_le_bytes(*ink));
                    radii(&mut mix, radius);
                }
                Drawn::Edge { ink, radius, width } => {
                    mix.write_u64(2);
                    mix.write_u32(u32::from_le_bytes(*ink));
                    radii(&mut mix, radius);
                    mix.write_u32(width.to_bits());
                }
                Drawn::Corners { ink, radius } => {
                    mix.write_u64(3);
                    mix.write_u32(u32::from_le_bytes(*ink));
                    radii(&mut mix, radius);
                }
                Drawn::Shadow { ink, radius, blur, rect } => {
                    rect.mix(&mut mix);
                    mix.write_u32(u32::from_le_bytes(*ink));
                    mix.write_u32(radius.to_bits());
                    mix.write_u32(blur.to_bits());
                }
                Drawn::Words { words } => mix.write_u64(words.id),
                Drawn::Icon { id, ink, stroke, filled, .. } => {
                    mix.write_u64(*id);
                    mix.write_u32(u32::from_le_bytes(*ink));
                    mix.write_u32(stroke.to_bits());
                    mix.write_u32(u32::from(*filled));
                }
                Drawn::Picture { picture, radius, cover, alpha } => {
                    mix.write_u64(picture.id);
                    radii(&mut mix, radius);
                    mix.write_u32(u32::from(*cover));
                    mix.write_u32(alpha.to_bits());
                }
            },
            What::Pane { pane } => {
                let part = self.at.and(area).moved(-self.at.l, -self.at.t);
                mix.write_u64(if part.is_empty() { 0 } else { pane.version(&part) });
            }
            What::Written(written) => mix.write_u64(written.print),
            What::Layer(layer) => {
                mix.write_u64(layer.place());
                let inside = self.at.and(area).moved(-layer.x, -layer.y);
                layer.things.iter().for_each(|t| mix.write_u64(t.mix(&inside)));
            }
        }
        mix.0
    }
}

impl Layer {
    fn place(&self) -> u64 {
        let mut mix = Mix(self.key);
        mix.write_i32(self.x);
        mix.write_i32(self.y);
        mix.write_u32(u32::from_le_bytes(self.back));
        mix.write_u32(self.alpha.to_bits());
        mix.write_u32(self.shade.to_bits());
        mix.0
    }

    /// The numbers of the strips that are seen through this window.
    fn strips(&self, window: &Box2) -> std::ops::Range<i32> {
        if window.is_empty() {
            return 0..0;
        }
        (window.t - self.y).div_euclid(STRIP)..(window.b - 1 - self.y).div_euclid(STRIP) + 1
    }
}

struct Strip {
    print: u64,
    width: i32,
    pixels: Vec<u8>,
    used: u64,
}

/// Pixels in rows, of which the first one is at `l`, `t`.
struct Canvas<'a> {
    pixels: &'a mut [u8],
    l: i32,
    t: i32,
    width: i32,
}

impl Canvas<'_> {
    /// The pixels of row `y` from `l` to `r`.
    fn row(&mut self, y: i32, l: i32, r: i32) -> &mut [u8] {
        let start = ((y - self.t) * self.width + l - self.l) as usize * 4;
        &mut self.pixels[start..start + (r - l) as usize * 4]
    }
}

pub struct Painter {
    brush: Brush,
    ahead: Ahead,
    needs: Vec<Need>,
    strips: HashMap<(u64, i32), Strip>,
    /// Room of strips that aren't needed any more, for the next ones.
    spare: Vec<Vec<u8>>,
    /// What each strip should look like in this frame.
    prints: HashMap<(u64, i32), u64>,
    /// How each layer lay in the last frame, and how its strips looked.
    layers: HashMap<u64, (u64, Vec<(i32, u64)>)>,
    cells: Vec<u64>,
    pub width: i32,
    pub height: i32,
    /// Red, green, blue and opacity, row by row.
    pub pixels: Vec<u8>,
    turn: u64,
    /// How many parts had to be drawn while the frame waited, and for how
    /// long, in seconds. For finding out what makes a frame late.
    pub waited: (u32, f64),
}

impl Default for Painter {
    fn default() -> Self {
        Painter {
            brush: Brush::default(),
            ahead: Ahead::default(),
            needs: Vec::new(),
            strips: HashMap::new(),
            spare: Vec::new(),
            prints: HashMap::new(),
            layers: HashMap::new(),
            cells: Vec::new(),
            width: 0,
            height: 0,
            pixels: Vec::new(),
            turn: 0,
            waited: (0, 0.0),
        }
    }
}

/// Where finished parts are kept by whoever puts them on the screen, such as a
/// graphics chip.
pub trait Tiles {
    /// Whether this part is still there. It counts as used now.
    fn has(&mut self, print: u64) -> bool;
    fn put(&mut self, print: u64, width: i32, height: i32, pixels: &[u8]);
}

/// A finished part and its place on the screen.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Quad {
    pub print: u64,
    /// The size of the whole part.
    pub width: i32,
    pub height: i32,
    /// What of it is shown.
    pub from: Box2,
    /// Where the corner of that goes.
    pub x: i32,
    pub y: i32,
    pub alpha: f32,
    pub shade: f32,
    /// Nothing shines through it.
    pub solid: bool,
}

/// How a layer's things come to lie on the screen.
struct Lie {
    x: i32,
    y: i32,
    clip: Box2,
    width: i32,
    alpha: f32,
    shade: f32,
    full: (i32, i32),
    /// Out of sight, but probably seen in a moment: only gets ready.
    soon: bool,
}

/// A part that the frame waits for.
struct Need {
    print: u64,
    own: Box2,
    back: Ink,
    drawn: Vec<(Box2, Box2, Drawn)>,
    pixels: Vec<u8>,
}

impl Need {
    fn draw(&mut self, brush: &mut Brush) {
        let Need { own, back, drawn, pixels, .. } = self;
        let [r, g, b, a] = *back;
        let of = |v: u8| (u32::from(v) * u32::from(a) / 255) as u8;
        pixels.resize((own.width() * own.height() * 4) as usize, 0);
        pixels.as_chunks_mut::<4>().0.fill([of(r), of(g), of(b), a]);
        brush.draw(own, pixels, |context, resources| {
            for (at, clip, drawn) in drawn.iter() {
                sketch(context, resources, *at, *clip, drawn, own);
            }
        });
    }
}

/// Parts drawn beforehand by other threads.
struct Ahead {
    sender: Sender<Need>,
    done: Receiver<Need>,
    asked: HashSet<u64>,
    ready: HashMap<u64, Need>,
}

impl Default for Ahead {
    fn default() -> Self {
        let (sender, done) = channel();
        Ahead { sender, done, asked: HashSet::new(), ready: HashMap::new() }
    }
}

/// How many strips below and above what is seen are drawn beforehand.
const BELOW: i32 = 4;
const ABOVE: i32 = 3;

impl Painter {
    /// For a graphics chip: which finished parts lie where. Parts that aren't
    /// there yet are drawn and handed over; moving them costs nothing.
    pub fn plan(&mut self, things: &[Thing], back: Ink, width: i32, height: i32, tiles: &mut dyn Tiles) -> Vec<Quad> {
        (self.width, self.height) = (width, height);
        let mut out = Vec::new();
        let clip = Box2::new(0, 0, width, height);
        while let Ok(done) = self.ahead.done.try_recv() {
            self.ahead.asked.remove(&done.print);
            self.ahead.ready.insert(done.print, done);
        }
        let lie = Lie { x: 0, y: 0, clip, width, alpha: 1.0, shade: 0.0, full: (0, 0), soon: false };
        self.spread(things, back, &lie, tiles, &mut out);
        self.meet_needs(tiles);
        // Handing over takes a moment too, so one with each frame.
        if self.ahead.ready.len() > 24 {
            self.ahead.ready.clear();
        }
        if let Some(print) = self.ahead.ready.keys().next().copied()
            && let Some(done) = self.ahead.ready.remove(&print)
            && !tiles.has(print)
        {
            tiles.put(print, done.own.width(), done.own.height(), &done.pixels);
        }
        out
    }

    fn spread(&mut self, things: &[Thing], back: Ink, lie: &Lie, tiles: &mut dyn Tiles, out: &mut Vec<Quad>) {
        let hiding: Vec<Box2> =
            things.iter().filter(|t| matches!(&t.what, What::Layer(l) if l.hides())).map(|t| t.seen()).collect();
        let mut run: Vec<&Thing> = Vec::new();
        let mut back = back;
        // Only what comes later lies above, so it alone can hide something.
        let mut later = hiding.as_slice();
        for thing in things {
            let layer = match &thing.what {
                What::Layer(layer) => layer,
                What::Pane { pane } => {
                    self.tile(&run, back, lie, later, tiles, out);
                    run.clear();
                    back = [0; 4];
                    hand_over(&**pane, thing, lie, tiles, out);
                    continue;
                }
                _ => {
                    run.push(thing);
                    continue;
                }
            };
            self.tile(&run, back, lie, later, tiles, out);
            if layer.hides() {
                later = &later[1..];
            }
            run.clear();
            back = [0; 4];
            let mut clip = thing.seen().moved(lie.x, lie.y).and(&lie.clip);
            let mut soon = lie.soon;
            if clip.is_empty() && thing.at.l >= lie.clip.r && thing.at.width() == lie.clip.width() {
                // Waits just beside the screen, to slide in.
                (clip, soon) = (thing.at.moved(lie.x, lie.y), true);
            }
            if clip.is_empty() || layer.alpha <= 0.0 {
                continue;
            }
            let inside = Lie {
                x: lie.x + layer.x,
                y: lie.y + layer.y,
                clip,
                width: layer.width,
                alpha: lie.alpha * layer.alpha,
                shade: 1.0 - (1.0 - lie.shade) * (1.0 - layer.shade),
                full: layer.full,
                soon,
            };
            self.spread(&layer.things, layer.back, &inside, tiles, out);
        }
        self.tile(&run, back, lie, &[], tiles, out);
    }

    /// Draws all that is missing at once, with every thread there is.
    fn meet_needs(&mut self, tiles: &mut dyn Tiles) {
        if self.needs.is_empty() {
            return;
        }
        let begun = std::time::Instant::now();
        let mut needs = std::mem::take(&mut self.needs);
        if let [one] = needs.as_mut_slice() {
            one.draw(&mut self.brush);
        } else if let Some((mine, others)) = needs.split_first_mut() {
            hands().in_place_scope(|scope| {
                for need in others {
                    scope.spawn(|_| BRUSH.with_borrow_mut(|brush| need.draw(brush)));
                }
                mine.draw(&mut self.brush);
            });
        }
        self.waited = (self.waited.0 + needs.len() as u32, self.waited.1 + begun.elapsed().as_secs_f64());
        for need in needs {
            tiles.put(need.print, need.own.width(), need.own.height(), &need.pixels);
            if self.spare.len() < 6 {
                self.spare.push(need.pixels);
            }
        }
    }

    /// Has the strips next to what is seen drawn by other threads, so they are
    /// there when they come into view.
    fn look_ahead(&mut self, things: &[&Thing], back: Ink, lie: &Lie, seen: &Box2, tiles: &mut dyn Tiles) {
        if lie.full.0 >= lie.full.1 || back[3] != 255 {
            return;
        }
        let (first, last) = (seen.t.div_euclid(STRIP), (seen.b - 1).div_euclid(STRIP));
        let mut near: Vec<i32> = (1..=BELOW).map(|i| last + i).chain((1..=ABOVE).map(|i| first - i)).collect();
        near.sort_by_key(|i| if *i > last { i - last } else { first - i });
        for index in near {
            // A few at a time, or what is needed first would have to wait.
            if self.ahead.asked.len() >= 3 {
                return;
            }
            let own = Box2::new(0, index * STRIP, lie.width, (index + 1) * STRIP);
            if own.t < lie.full.0 || own.b > lie.full.1 {
                continue;
            }
            let inside: Vec<&Thing> = things.iter().copied().filter(|t| !t.seen().and(&own).is_empty()).collect();
            if !inside.is_empty() {
                let print = print_of(&inside, back, lie.width, index).0;
                self.get_ready(print, &inside, own, back, tiles);
            }
        }
    }

    /// Has another thread draw this part, unless it is there or on its way.
    fn get_ready(&mut self, print: u64, inside: &[&Thing], own: Box2, back: Ink, tiles: &mut dyn Tiles) {
        let ahead = &mut self.ahead;
        if tiles.has(print) || ahead.asked.contains(&print) || ahead.ready.contains_key(&print) {
            return;
        }
        let Some(drawn) = only_drawn(inside) else { return };
        ahead.asked.insert(print);
        let done = ahead.sender.clone();
        hands().spawn(move || {
            let mut need = Need { print, own, back, drawn, pixels: Vec::new() };
            BRUSH.with_borrow_mut(|brush| need.draw(brush));
            let _ = done.send(need);
        });
    }

    /// Whether parts are on their way or wait to be handed over.
    pub fn is_getting_ready(&self) -> bool {
        !self.ahead.asked.is_empty() || !self.ahead.ready.is_empty()
    }

    /// Cuts things that lie together into strips.
    fn tile(
        &mut self,
        things: &[&Thing],
        back: Ink,
        lie: &Lie,
        hiding: &[Box2],
        tiles: &mut dyn Tiles,
        out: &mut Vec<Quad>,
    ) {
        let seen = lie.clip.moved(-lie.x, -lie.y).and(&Box2 { l: 0, r: lie.width, t: i32::MIN / 2, b: i32::MAX / 2 });
        if seen.is_empty() || (things.is_empty() && back[3] == 0) {
            return;
        }
        for index in seen.t.div_euclid(STRIP)..(seen.b - 1).div_euclid(STRIP) + 1 {
            let own = Box2::new(0, index * STRIP, lie.width, (index + 1) * STRIP);
            let shown = own.and(&seen);
            if hiding.iter().any(|h| h.and(&shown) == shown) {
                continue;
            }
            let inside: Vec<&Thing> = things.iter().copied().filter(|t| !t.seen().and(&own).is_empty()).collect();
            if inside.is_empty() && back[3] == 0 {
                continue;
            }
            let print = print_of(&inside, back, lie.width, index);
            // Where nothing lies below, only what there is takes up room.
            let own = if back[3] == 0 {
                let all = inside.iter().map(|t| t.seen().and(&own)).reduce(|a, b| Box2 {
                    l: a.l.min(b.l),
                    t: a.t.min(b.t),
                    r: a.r.max(b.r),
                    b: a.b.max(b.b),
                });
                all.unwrap_or(own)
            } else {
                own
            };
            let (wide, high) = (own.width(), own.height());
            if lie.soon {
                self.get_ready(print.0, &inside, own, back, tiles);
                continue;
            }
            if !tiles.has(print.0)
                && let Some(done) = self.ahead.ready.remove(&print.0)
            {
                tiles.put(print.0, wide, high, &done.pixels);
            } else if let Some(drawn) = (!tiles.has(print.0)).then(|| only_drawn(&inside)).flatten() {
                if !self.needs.iter().any(|n| n.print == print.0) {
                    let pixels = self.spare.pop().unwrap_or_default();
                    self.needs.push(Need { print: print.0, own, back, drawn, pixels });
                }
            } else if !tiles.has(print.0) {
                let begun = std::time::Instant::now();
                let mut pixels = self.spare.pop().unwrap_or_default();
                pixels.resize((wide * high * 4) as usize, 0);
                let mut canvas = Canvas { pixels: &mut pixels, l: own.l, t: own.t, width: wide };
                self.compose(&inside, &own, back, &mut canvas);
                tiles.put(print.0, wide, high, &pixels);
                self.spare.push(pixels);
                self.waited = (self.waited.0 + 1, self.waited.1 + begun.elapsed().as_secs_f64());
            }
            let shown = shown.and(&own);
            if shown.is_empty() {
                continue;
            }
            out.push(Quad {
                print: print.0,
                width: wide,
                height: high,
                from: shown.moved(-own.l, -own.t),
                x: shown.l + lie.x,
                y: shown.t + lie.y,
                alpha: lie.alpha.clamp(0.0, 1.0),
                shade: lie.shade.clamp(0.0, 1.0),
                solid: back[3] == 255 && lie.alpha >= 1.0,
            });
        }
        if !lie.soon {
            self.look_ahead(things, back, lie, &seen, tiles);
        }
    }

    /// Draws what changed since the last time and says where that was.
    pub fn draw(&mut self, things: &[Thing], back: Ink, width: i32, height: i32) -> Vec<Box2> {
        self.turn += 1;
        let across = (width + CELL - 1) / CELL;
        let down = (height + CELL - 1) / CELL;
        let fresh = (width, height) != (self.width, self.height);
        if fresh {
            (self.width, self.height) = (width, height);
            self.pixels = vec![0; (width * height * 4) as usize];
            self.cells.clear();
        }
        self.prints.clear();
        let mut cells = vec![u64::from(u32::from_le_bytes(back)); (across * down) as usize];
        let window = Box2::new(0, 0, width, height);
        let mut moved = Vec::new();
        let mut layers = HashMap::new();
        for thing in things {
            let seen = thing.seen().and(&window);
            if seen.is_empty() {
                continue;
            }
            let print = match &thing.what {
                What::Layer(layer) => {
                    self.print(layer, &seen);
                    let strips: Vec<(i32, u64)> =
                        layer.strips(&seen).map(|i| (i, self.prints[&(layer.key, i)])).collect();
                    let mut place = Mix(layer.place());
                    seen.mix(&mut place);
                    match self.layers.get(&layer.key) {
                        // It lies where it lay: only strips that look new count.
                        Some((before, looked)) if *before == place.0 => {
                            for (i, print) in &strips {
                                if !looked.contains(&(*i, *print)) {
                                    let top = i * STRIP + layer.y;
                                    moved.push(Box2 { t: top, b: top + STRIP, ..seen }.and(&seen));
                                }
                            }
                        }
                        _ => moved.push(seen),
                    }
                    layers.insert(layer.key, (place.0, strips));
                    let mut mix = Mix(layer.key);
                    seen.mix(&mut mix);
                    mix.0
                }
                _ => thing.mix(&seen),
            };
            for y in seen.t / CELL..=(seen.b - 1) / CELL {
                for x in seen.l / CELL..=(seen.r - 1) / CELL {
                    let cell = &mut cells[(y * across + x) as usize];
                    let mut mix = Mix(*cell);
                    mix.write_u64(print);
                    *cell = mix.0;
                }
            }
        }
        self.layers = layers;
        let mut changed = changed(&self.cells, &cells, across, down, &window);
        self.cells = cells;
        // What moves counts exactly, not by squares, so nothing beside it is
        // drawn again with every step.
        for area in moved {
            if !changed.iter().any(|c| c.and(&area) == area) {
                changed.retain(|c| c.and(&area) != *c);
                changed.push(area);
            }
        }
        let mut pixels = std::mem::take(&mut self.pixels);
        let all: Vec<&Thing> = things.iter().collect();
        for area in &changed {
            let mut canvas = Canvas { pixels: &mut pixels, l: 0, t: 0, width };
            self.compose(&all, area, back, &mut canvas);
        }
        self.pixels = pixels;
        let turn = self.turn;
        let old: Vec<(u64, i32)> =
            self.strips.iter().filter(|(_, strip)| strip.used + 1 < turn).map(|(key, _)| *key).collect();
        for key in old {
            if let Some(strip) = self.strips.remove(&key)
                && self.spare.len() < 3
            {
                self.spare.push(strip.pixels);
            }
        }
        changed
    }

    /// Works out how the strips that can be seen should look.
    fn print(&mut self, layer: &Layer, seen: &Box2) {
        let strips = layer.strips(seen);
        let mut prints = vec![Mix(u64::from(u32::from_le_bytes(layer.back))); strips.len()];
        for thing in &layer.things {
            let at = thing.seen();
            if at.is_empty() {
                continue;
            }
            let from = at.t.div_euclid(STRIP).max(strips.start);
            let to = (at.b - 1).div_euclid(STRIP).min(strips.end - 1);
            if from > to {
                continue;
            }
            // A mail looks different in each part; the rest is the same in all.
            let whole = if let What::Pane { .. } = &thing.what { None } else { Some(thing.mix(&at)) };
            for i in from..=to {
                let own = || Box2::new(i32::MIN / 2, i * STRIP, i32::MAX / 2, (i + 1) * STRIP);
                prints[(i - strips.start) as usize].write_u64(whole.unwrap_or_else(|| thing.mix(&own())));
            }
        }
        for (i, print) in strips.zip(prints) {
            self.prints.insert((layer.key, i), print.0);
            if let Some(strip) = self.strips.get_mut(&(layer.key, i)) {
                strip.used = self.turn;
            }
        }
    }

    /// Draws the part `area` of these things. Layers are only copied; what is
    /// drawn over them costs no more than the room it takes.
    fn compose(&mut self, things: &[&Thing], area: &Box2, back: Ink, canvas: &mut Canvas) {
        // Nothing below a layer that hides everything has to be drawn.
        let hides = |t: &&Thing| match &t.what {
            What::Layer(l) => l.back[3] == 255 && l.alpha >= 1.0 && l.shade <= 0.0 && t.seen().and(area) == *area,
            _ => false,
        };
        let first = things.iter().rposition(hides);
        if first.is_none() {
            let [r, g, b, a] = back;
            let of = |v: u8| (u32::from(v) * u32::from(a) / 255) as u8;
            let one = [of(r), of(g), of(b), a];
            for y in area.t..area.b {
                canvas.row(y, area.l, area.r).as_chunks_mut::<4>().0.fill(one);
            }
        }
        // Things that touch each other are drawn together, others apart.
        let mut groups: Vec<(Box2, Vec<&Thing>)> = Vec::new();
        for thing in things[first.unwrap_or(0)..].iter().copied() {
            let seen = thing.seen().and(area);
            if seen.is_empty() {
                continue;
            }
            match &thing.what {
                What::Layer(layer) => {
                    self.draw_groups(&mut groups, canvas);
                    self.lay(layer, &seen, canvas);
                }
                What::Pane { pane } => {
                    self.draw_groups(&mut groups, canvas);
                    let (x, y) = (thing.at.l, thing.at.t);
                    pane.paint(&seen.moved(-x, -y), &mut |line, fill| fill(canvas.row(line + y, seen.l, seen.r)));
                }
                _ => {
                    // Boxes of groups never overlap, so each can be drawn by
                    // itself. One that touches several joins them.
                    let (mut bounds, mut members) = (seen, Vec::new());
                    while let Some(i) = groups.iter().position(|(other, _)| !other.and(&bounds).is_empty()) {
                        let (b, mut others) = groups.remove(i);
                        bounds = Box2 {
                            l: bounds.l.min(b.l),
                            t: bounds.t.min(b.t),
                            r: bounds.r.max(b.r),
                            b: bounds.b.max(b.b),
                        };
                        members.append(&mut others);
                    }
                    members.push(thing);
                    groups.push((bounds, members));
                }
            }
        }
        self.draw_groups(&mut groups, canvas);
    }

    fn draw_groups(&mut self, groups: &mut Vec<(Box2, Vec<&Thing>)>, canvas: &mut Canvas) {
        let mut pieces: Vec<Piece> = Vec::new();
        for (bounds, things) in groups.drain(..) {
            // One plain box needs no more than a fill.
            if let [Thing { what: What::Drawn(Drawn::Fill { ink, radius }), .. }] = things.as_slice()
                && ink[3] == 255
                && radius.iter().all(|r| *r <= 0.0)
            {
                for y in bounds.t..bounds.b {
                    canvas.row(y, bounds.l, bounds.r).as_chunks_mut::<4>().0.fill(*ink);
                }
                continue;
            }
            let written = things.iter().any(|t| matches!(t.what, What::Written(_)));
            let high = if written { 256 } else { PIECE };
            for top in (bounds.t..bounds.b).step_by(high as usize) {
                let area = Box2 { t: top, b: (top + high).min(bounds.b), ..bounds };
                let mut pixels = Vec::with_capacity((area.width() * area.height() * 4) as usize);
                for y in area.t..area.b {
                    pixels.extend_from_slice(canvas.row(y, area.l, area.r));
                }
                let inside = || things.iter().filter(|t| !t.seen().and(&area).is_empty());
                if written {
                    self.brush.draw(&area, &mut pixels, |context, resources| {
                        for thing in inside() {
                            match &thing.what {
                                What::Drawn(drawn) => sketch(context, resources, thing.at, thing.clip, drawn, &area),
                                What::Written(written) => write(context, resources, thing, written, &area),
                                _ => {}
                            }
                        }
                    });
                    put_back(&area, &pixels, canvas);
                    continue;
                }
                let drawn = inside().filter_map(|t| match &t.what {
                    What::Drawn(drawn) => Some((t.at, t.clip, drawn)),
                    _ => None,
                });
                pieces.push(Piece { area, pixels, drawn: drawn.collect() });
            }
        }
        let size: i32 = pieces.iter().map(|p| p.area.width() * p.area.height()).sum();
        if pieces.len() < 2 || size < 60_000 {
            pieces.iter_mut().for_each(|piece| self.brush.piece(piece));
        } else {
            hands().scope(|scope| {
                for piece in &mut pieces {
                    scope.spawn(|_| BRUSH.with_borrow_mut(|brush| brush.piece(piece)));
                }
            });
        }
        for piece in &pieces {
            put_back(&piece.area, &piece.pixels, canvas);
        }
    }

    /// Puts the strips of a layer where they belong.
    fn lay(&mut self, layer: &Layer, seen: &Box2, canvas: &mut Canvas) {
        if layer.alpha <= 0.0 {
            return;
        }
        let alpha = (layer.alpha.min(1.0) * 256.0) as u32;
        let shade = (layer.shade.clamp(0.0, 1.0) * 256.0) as u32;
        for index in layer.strips(seen) {
            let key = (layer.key, index);
            let print = match self.prints.get(&key) {
                Some(print) => *print,
                // A layer inside of a layer is asked for by a strip of that one.
                None => {
                    let top = index * STRIP + layer.y;
                    self.print(layer, &Box2 { t: top, b: top + 1, ..*seen });
                    self.prints[&key]
                }
            };
            let mut strip = match self.strips.remove(&key) {
                Some(strip) if strip.width == layer.width => strip,
                _ => {
                    let mut pixels = self.spare.pop().unwrap_or_default();
                    pixels.resize((layer.width * STRIP * 4) as usize, 0);
                    Strip { print: !print, width: layer.width, pixels, used: 0 }
                }
            };
            strip.used = self.turn;
            let own = Box2::new(0, index * STRIP, layer.width, (index + 1) * STRIP);
            if strip.print != print {
                let mut on = Canvas { pixels: &mut strip.pixels, l: 0, t: own.t, width: layer.width };
                let things: Vec<&Thing> = layer.things.iter().collect();
                self.compose(&things, &own, layer.back, &mut on);
                strip.print = print;
            }
            let on = own.moved(layer.x, layer.y).and(seen);
            if !on.is_empty() {
                let plain = alpha == 256 && shade == 0 && layer.back[3] == 255;
                for y in on.t..on.b {
                    let from = ((y - layer.y - own.t) * layer.width + on.l - layer.x) as usize * 4;
                    let from = &strip.pixels[from..from + on.width() as usize * 4];
                    let to = canvas.row(y, on.l, on.r);
                    if plain { to.copy_from_slice(from) } else { over(from, to, alpha, shade) }
                }
            }
            self.strips.insert(key, strip);
        }
    }
}

fn sketch(context: &mut RenderContext, resources: &mut Resources, place: Box2, clip: Box2, what: &Drawn, area: &Box2) {
    let move_by = Affine::translate((-f64::from(area.l), -f64::from(area.t)));
    context.set_transform(move_by);
    let at = place.area();
    let clipped = clip.and(&place) != place;
    if clipped {
        context.push_clip_rect(&clip.area());
    }
    match what {
        Drawn::Fill { ink, radius } => {
            context.set_paint(colour(*ink, 1.0));
            if radius.iter().all(|r| *r <= 0.0) {
                context.fill_rect(&at);
            } else {
                context.fill_path(&round(at, radius).to_path(0.1));
            }
        }
        Drawn::Edge { ink, radius, width } => {
            context.set_paint(colour(*ink, 1.0));
            context.set_stroke(Stroke::new((*width).into()));
            let half = width / 2.0;
            let radius = radius.map(|r| (r - half).max(0.0));
            context.stroke_path(&round(at.inset(-f64::from(half)), &radius).to_path(0.1));
        }
        Drawn::Corners { ink, radius } => {
            context.set_paint(colour(*ink, 1.0));
            let mut path = at.to_path(0.1);
            path.extend(round(at, radius).to_path(0.1));
            context.set_fill_rule(vello_cpu::peniko::Fill::EvenOdd);
            context.fill_path(&path);
            context.set_fill_rule(vello_cpu::peniko::Fill::NonZero);
        }
        Drawn::Shadow { ink, radius, blur, rect } => {
            context.set_paint(colour(*ink, 1.0));
            context.fill_blurred_rounded_rect(&rect.area(), *radius, *blur);
        }
        Drawn::Words { words } => {
            draw_words(context, resources, &words.layout, place.l as f32, place.t as f32, move_by);
        }
        Drawn::Icon { path, ink, stroke, filled, .. } => {
            context.set_paint(colour(*ink, 1.0));
            let size = f64::from(place.width()) / 24.0;
            context.set_transform(move_by * Affine::translate((at.x0, at.y0)) * Affine::scale(size));
            if *filled {
                context.fill_path(path);
            }
            let line = Stroke::new((*stroke).into())
                .with_caps(vello_cpu::kurbo::Cap::Round)
                .with_join(vello_cpu::kurbo::Join::Round);
            context.set_stroke(line);
            context.stroke_path(path);
        }
        Drawn::Picture { picture, radius, cover, alpha } => {
            draw_picture(context, picture, at, radius, *cover, *alpha);
        }
    }
    if clipped {
        context.pop_clip();
    }
}

/// Gives the finished tiles of a pane to the chip as they are.
fn hand_over(pane: &dyn Pane, thing: &Thing, lie: &Lie, tiles: &mut dyn Tiles, out: &mut Vec<Quad>) {
    let (x, y) = (thing.at.l + lie.x, thing.at.t + lie.y);
    let seen = thing.seen().moved(lie.x, lie.y).and(&lie.clip);
    if seen.is_empty() {
        return;
    }
    for tile in pane.tiles(&seen.moved(-x, -y)) {
        let (width, height) = (tile.at.width(), tile.at.height());
        let shown = tile.at.moved(x, y).and(&seen);
        if shown.is_empty() || tile.pixels.len() < (width * height * 4) as usize {
            continue;
        }
        if !tiles.has(tile.print) {
            tiles.put(tile.print, width, height, &tile.pixels);
            if lie.soon {
                // One with each frame is soon enough.
                return;
            }
        }
        if !lie.soon {
            out.push(Quad {
                print: tile.print,
                width,
                height,
                from: shown.moved(-x - tile.at.l, -y - tile.at.t),
                x: shown.l,
                y: shown.t,
                alpha: lie.alpha.clamp(0.0, 1.0),
                shade: lie.shade.clamp(0.0, 1.0),
                solid: lie.alpha >= 1.0,
            });
        }
    }
}

/// The things, if any thread can draw them.
fn only_drawn(things: &[&Thing]) -> Option<Vec<(Box2, Box2, Drawn)>> {
    let one = |t: &&Thing| if let What::Drawn(d) = &t.what { Some((t.at, t.clip, d.clone())) } else { None };
    things.iter().map(one).collect()
}

/// Stands for how a strip looks.
fn print_of(inside: &[&Thing], back: Ink, width: i32, index: i32) -> Mix {
    let own = Box2::new(0, index * STRIP, width, (index + 1) * STRIP);
    let mut print = Mix(u64::from(u32::from_le_bytes(back)));
    print.write_i32(width);
    print.write_i32(index);
    inside.iter().for_each(|t| print.write_u64(t.mix(&own)));
    print
}

/// Draws a field with what is written in it.
fn write(
    context: &mut RenderContext,
    resources: &mut Resources,
    thing: &Thing,
    written: &crate::written::Written,
    area: &Box2,
) {
    let move_by = Affine::translate((-f64::from(area.l), -f64::from(area.t)));
    context.set_transform(move_by);
    context.push_clip_rect(&thing.clip.area());
    written.draw(context, resources, (thing.at.l as f32, thing.at.t as f32), move_by);
    context.pop_clip();
}

fn put_back(area: &Box2, pixels: &[u8], canvas: &mut Canvas) {
    for (i, line) in pixels.chunks_exact(area.width() as usize * 4).enumerate() {
        canvas.row(area.t + i as i32, area.l, area.r).copy_from_slice(line);
    }
}

/// A part of the picture that one thread draws.
struct Piece<'a> {
    area: Box2,
    pixels: Vec<u8>,
    drawn: Vec<(Box2, Box2, &'a Drawn)>,
}

/// What a thread needs for drawing, kept for the next time.
#[derive(Default)]
struct Brush {
    resources: Option<Resources>,
    contexts: Vec<RenderContext>,
}

thread_local! {
    static BRUSH: std::cell::RefCell<Brush> = std::cell::RefCell::default();
}

/// Someone waits for what this thread does, so it comes before others. Phones
/// also choose their faster cores by this.
pub(crate) fn hurry() {
    #[cfg(target_os = "android")]
    {
        unsafe extern "C" {
            fn setpriority(which: i32, who: u32, priority: i32) -> i32;
        }
        // SAFETY: a plain call about this thread only.
        unsafe { setpriority(0, 0, -8) };
    }
}

/// The threads that help with drawing. They sleep when there is nothing to do.
fn hands() -> &'static rayon::ThreadPool {
    static HANDS: std::sync::OnceLock<rayon::ThreadPool> = std::sync::OnceLock::new();
    HANDS.get_or_init(|| {
        let cores = std::thread::available_parallelism().map_or(2, |n| n.get());
        let named = rayon::ThreadPoolBuilder::new().thread_name(|i| format!("draw-{i}"));
        named
            .num_threads((cores / 2).clamp(1, 4))
            .stack_size(1 << 20)
            .start_handler(|_| hurry())
            .build()
            .expect("threads can be started")
    })
}

impl Brush {
    /// Draws over what is in `pixels`, which show `area`.
    fn draw(&mut self, area: &Box2, pixels: &mut [u8], work: impl FnOnce(&mut RenderContext, &mut Resources)) {
        let (width, height) = (area.width() as u16, area.height() as u16);
        let known = self.contexts.iter().position(|c| (c.width(), c.height()) == (width, height));
        let mut context = known.map_or_else(
            || RenderContext::new_with(width, height, RenderSettings { num_threads: 0, ..Default::default() }),
            |index| self.contexts.swap_remove(index),
        );
        let resources = self.resources.get_or_insert_with(Resources::new);
        work(&mut context, resources);
        context.flush();
        let settings = RasterizerSettings { target_init: TargetInit::SrcOver, ..Default::default() };
        if let Some(target) = PixmapMut::new(width, height, pixels) {
            context.render_with(target, resources, settings);
        }
        context.reset();
        self.contexts.push(context);
        if self.contexts.len() > 4 {
            self.contexts.remove(0);
        }
    }

    fn piece(&mut self, piece: &mut Piece) {
        let Piece { area, pixels, drawn } = piece;
        self.draw(area, pixels, |context, resources| {
            for (at, clip, drawn) in drawn {
                sketch(context, resources, *at, *clip, drawn, area);
            }
        });
    }
}

pub(crate) fn draw_picture(
    context: &mut RenderContext,
    picture: &Picture,
    at: Area,
    radius: &[f32; 4],
    cover: bool,
    alpha: f32,
) {
    let (w, h) = picture.size();
    let (w, h) = (f64::from(w), f64::from(h));
    let (across, down) = (at.width() / w, at.height() / h);
    let scale = if cover { across.max(down) } else { across.min(down) };
    let (x, y) = (at.x0 + (at.width() - w * scale) / 2.0, at.y0 + (at.height() - h * scale) / 2.0);
    // Pictures come in the size they are shown in, give or take a pixel.
    let scale = if (scale - 1.0).abs() < 0.02 && cover { scale.max(1.0) } else { scale };
    let quality = if (scale - 1.0).abs() < 0.02 { ImageQuality::Low } else { ImageQuality::Medium };
    let sampler = ImageSampler { x_extend: Extend::Pad, y_extend: Extend::Pad, quality, alpha };
    context.set_paint(Image { image: ImageSource::Pixmap(picture.pixels.clone()), sampler });
    context.set_paint_transform(Affine::translate((x, y)) * Affine::scale(scale));
    let shown = if cover { at } else { Area::new(x, y, x + w * scale, y + h * scale) };
    context.fill_path(&round(shown, radius).to_path(0.1));
    context.reset_paint_transform();
}

/// Draws laid out text with its corner at `x`, `y`.
pub(crate) fn draw_words(
    context: &mut RenderContext,
    resources: &mut Resources,
    layout: &parley::Layout<Ink>,
    x: f32,
    y: f32,
    move_by: Affine,
) {
    use parley::PositionedLayoutItem;
    for line in layout.lines() {
        for item in line.items() {
            let PositionedLayoutItem::GlyphRun(glyphs) = item else { continue };
            let run = glyphs.run();
            let style = glyphs.style();
            context.set_transform(move_by * Affine::translate((x.into(), y.into())));
            context.set_paint(colour(style.brush, 1.0));
            let mut builder = context
                .glyph_run(resources, run.font())
                .font_size(run.font_size())
                .hint(false)
                .normalized_coords(bytemuck::cast_slice(run.normalized_coords()));
            if let Some(slant) = run.synthesis().skew() {
                builder = builder.glyph_transform(Affine::skew(f64::from(slant.to_radians().tan()), 0.0));
            }
            // A font that can't be read leaves a gap, not a broken window.
            let _ = builder.fill_glyphs(glyphs.positioned_glyphs().map(|g| Glyph { id: g.id, x: g.x, y: g.y }));
            let metrics = run.font_metrics();
            let mut stroke = |offset: f32, size: f32, ink: Ink| {
                let top = f64::from(glyphs.baseline() - offset);
                let left = f64::from(glyphs.offset());
                context.set_paint(colour(ink, 1.0));
                let size = f64::from(size.max(1.0));
                context.fill_rect(&Area::new(left, top, left + f64::from(glyphs.advance()), top + size));
            };
            if let Some(line) = &style.underline {
                let offset = line.offset.unwrap_or(metrics.underline_offset);
                stroke(offset, line.size.unwrap_or(metrics.underline_size), line.brush);
            }
            if let Some(line) = &style.strikethrough {
                let offset = line.offset.unwrap_or(metrics.strikethrough_offset);
                stroke(offset, line.size.unwrap_or(metrics.strikethrough_size), line.brush);
            }
        }
    }
    context.set_transform(move_by);
}

pub(crate) fn colour(ink: Ink, alpha: f32) -> AlphaColor<Srgb> {
    let [r, g, b, a] = ink;
    AlphaColor::from_rgba8(r, g, b, a).multiply_alpha(alpha)
}

pub(crate) fn round(area: Area, radius: &[f32; 4]) -> RoundedRect {
    let most = area.width().min(area.height()) / 2.0;
    let [a, b, c, d] = radius.map(|r| f64::from(r).clamp(0.0, most.max(0.0)));
    RoundedRect::from_rect(area, RoundedRectRadii::new(a, b, c, d))
}

/// Lays pixels over others. `alpha` and `shade` go up to 256.
fn over(from: &[u8], to: &mut [u8], alpha: u32, shade: u32) {
    let light = 256 - shade;
    for (from, to) in from.as_chunks::<4>().0.iter().zip(to.as_chunks_mut::<4>().0) {
        let a = (u32::from(from[3]) * alpha) >> 8;
        let rest = 255 - a;
        for i in 0..3 {
            let mine = (((u32::from(from[i]) * light) >> 8) * alpha) >> 8;
            to[i] = (mine + (u32::from(to[i]) * rest + 127) / 255).min(255) as u8;
        }
        to[3] = (a + (u32::from(to[3]) * rest + 127) / 255).min(255) as u8;
    }
}

/// The boxes around the squares that differ.
fn changed(before: &[u64], now: &[u64], across: i32, down: i32, window: &Box2) -> Vec<Box2> {
    if before.len() != now.len() {
        return vec![*window];
    }
    let mut out: Vec<Box2> = Vec::new();
    for y in 0..down {
        let mut x = 0;
        while x < across {
            let differs = |x: i32| before[(y * across + x) as usize] != now[(y * across + x) as usize];
            if !differs(x) {
                x += 1;
                continue;
            }
            let from = x;
            while x < across && differs(x) {
                x += 1;
            }
            let run = Box2::new(from * CELL, y * CELL, x * CELL, (y + 1) * CELL);
            match out.iter_mut().find(|b| b.b == run.t && b.l == run.l && b.r == run.r) {
                Some(above) => above.b = run.b,
                None => out.push(run),
            }
        }
    }
    out.iter().map(|b| b.and(window)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fill(l: i32, t: i32, r: i32, b: i32, ink: Ink, radius: f32) -> Thing {
        let all = Box2::new(-1000, -1000, 5000, 5000);
        Thing { at: Box2::new(l, t, r, b), clip: all, what: Drawn::Fill { ink, radius: [radius; 4] }.into() }
    }

    /// Plain drawing of everything in one go, to compare with.
    fn simple(things: &[Thing], back: Ink, width: i32, height: i32) -> Vec<u8> {
        let area = Box2::new(0, 0, width, height);
        let mut pixels: Vec<u8> = (0..width * height).flat_map(|_| back).collect();
        let mut brush = Brush::default();
        brush.draw(&area, &mut pixels, |context, resources| {
            for thing in things {
                if let What::Drawn(drawn) = &thing.what {
                    sketch(context, resources, thing.at, thing.clip, drawn, &area);
                }
            }
        });
        pixels
    }

    #[test]
    fn groups_look_like_everything_drawn_at_once() {
        // Boxes that touch, cover and bridge each other, from a small generator.
        let mut seed = 7u64;
        let mut next = |most: i32| {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            ((seed >> 33) % most as u64) as i32
        };
        let back = [250, 250, 252, 255];
        for round in 0..60 {
            let things: Vec<Thing> = (0..3 + next(14))
                .map(|_| {
                    let (l, t) = (next(360), next(560));
                    let ink = [next(256) as u8, next(256) as u8, next(256) as u8, 60 + next(196) as u8];
                    fill(l, t, l + 4 + next(160), t + 4 + next(120), ink, next(3) as f32 * 6.0)
                })
                .collect();
            let mut painter = Painter::default();
            painter.draw(&things, back, 400, 600);
            let plain = simple(&things, back, 400, 600);
            let far = painter.pixels.iter().zip(&plain).map(|(a, b)| a.abs_diff(*b)).max();
            assert!(far <= Some(3), "round {round} differs by {far:?}");
        }
    }
}
