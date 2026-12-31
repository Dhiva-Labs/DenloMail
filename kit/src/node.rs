//! What a screen is made of: boxes in rows, columns and stacks, words,
//! drawings, pictures and fields. A screen is described anew for each frame;
//! what stays between frames is in [`Memory`](crate::stage::Memory).

use crate::paint::{Box2, Drawn, Layer, Pane, Picture, Thing, What};
use crate::stage::Memory;
use crate::text::{Fonts, Side, Type, Words, key_of};
use crate::{Icon, Ink};
use denlomail_pen::Pen;
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum Len {
    /// As much as what is inside needs.
    #[default]
    Hug,
    /// A share of what is left.
    Fill(f32),
    Px(f32),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Way {
    Row,
    Column,
    Stack,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Pointer {
    #[default]
    Arrow,
    Hand,
    Text,
    Sideways,
}

/// What a thing is to someone who can't see it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Role {
    #[default]
    None,
    Button,
    Words,
    Heading,
    Field,
    Row,
    Picture,
    Mail,
    /// A button that is on or off.
    Switch(bool),
}

/// Where the pointer or finger is, measured from the corner of what it is on.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Touch {
    pub kind: TouchKind,
    pub x: f32,
    pub y: f32,
    /// How often it was pressed in quick succession.
    pub count: u32,
    pub shift: bool,
    /// Whether it is a finger.
    pub finger: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TouchKind {
    Move,
    Down,
    Drag,
    Up,
    /// Pressed and let go in the same place.
    Tap,
    Hold,
}

type OnTouch<M> = Rc<dyn Fn(Touch) -> Option<M>>;

/// What lies under a row that is pulled aside, and what it does.
#[derive(Clone)]
pub struct Pull<M> {
    pub icon: Icon,
    pub back: Ink,
    pub ink: Ink,
    pub then: M,
}

#[derive(Clone)]
pub struct FieldLook {
    pub words: denlomail_pen::Look,
    pub caret: Ink,
    pub selection: Ink,
    pub hint: Rc<str>,
    pub hint_ink: Ink,
    /// One line that moves sideways, instead of lines that wrap.
    pub one_line: bool,
}

pub struct Field<M> {
    pub pen: Rc<RefCell<Pen>>,
    pub look: FieldLook,
    pub pictures: Option<Pictures>,
    pub changed: Option<M>,
    pub entered: Option<M>,
}

/// Wide enough for anything in one line.
const ENDLESS: f32 = 100_000.0;

pub type Pictures = Rc<dyn Fn(&str) -> Option<Arc<Picture>>>;

enum Inside<M> {
    Box,
    Words { text: Rc<str>, look: Type, bold: Vec<(usize, usize)> },
    Icon { icon: Icon, ink: Ink, stroke: f32, filled: bool },
    Picture { picture: Arc<Picture>, cover: bool, alpha: f32 },
    Pane(Rc<dyn Pane>),
    Field(Field<M>),
    Scroll { sideways: bool },
}

#[derive(Debug, Clone, Copy)]
struct Moved {
    alpha: f32,
    shade: f32,
    x: f32,
    y: f32,
    back: Ink,
}

pub struct El<M> {
    inside: Inside<M>,
    way: Way,
    gap: f32,
    pad: [f32; 4],
    width: Len,
    height: Len,
    least: (f32, f32),
    most: (f32, f32),
    align: Side,
    justify: Side,
    spread: bool,
    shrink: bool,
    fill: Option<Ink>,
    radius: [f32; 4],
    edge: Option<(f32, Ink)>,
    lines: [Option<Ink>; 4],
    corners: Option<Ink>,
    shadow: Option<Ink>,
    hover: Option<Ink>,
    ring: Option<Ink>,
    press: Option<M>,
    click: Option<M>,
    hold: Option<M>,
    menu: Option<M>,
    touch: Option<OnTouch<M>>,
    pull: Option<Box<(Option<Pull<M>>, Option<Pull<M>>)>>,
    pointer: Pointer,
    key: Option<u64>,
    role: Role,
    name: Option<Rc<str>>,
    focus: bool,
    blocks: bool,
    clip: bool,
    place: Option<(Side, Side, f32, f32)>,
    moved: Option<Moved>,
    kids: Vec<El<M>>,
    size: (f32, f32),
    pos: (f32, f32),
    words: Option<Arc<Words>>,
}

fn el<M>(inside: Inside<M>, way: Way) -> El<M> {
    El {
        inside,
        way,
        gap: 0.0,
        pad: [0.0; 4],
        width: Len::Hug,
        height: Len::Hug,
        least: (0.0, 0.0),
        most: (f32::INFINITY, f32::INFINITY),
        align: Side::Start,
        justify: Side::Start,
        spread: false,
        shrink: false,
        fill: None,
        radius: [0.0; 4],
        edge: None,
        lines: [None; 4],
        corners: None,
        shadow: None,
        hover: None,
        ring: None,
        press: None,
        click: None,
        hold: None,
        menu: None,
        touch: None,
        pull: None,
        pointer: Pointer::Arrow,
        key: None,
        role: Role::None,
        name: None,
        focus: false,
        blocks: false,
        clip: false,
        place: None,
        moved: None,
        kids: Vec::new(),
        size: (0.0, 0.0),
        pos: (0.0, 0.0),
        words: None,
    }
}

/// Side by side, in the middle of the height.
pub fn row<M>() -> El<M> {
    let mut e = el(Inside::Box, Way::Row);
    e.align = Side::Middle;
    e
}

pub fn column<M>() -> El<M> {
    el(Inside::Box, Way::Column)
}

/// On top of each other.
pub fn stack<M>() -> El<M> {
    el(Inside::Box, Way::Stack)
}

/// Takes up the room that is left.
pub fn space<M>() -> El<M> {
    el(Inside::Box, Way::Stack).width(Len::Fill(1.0))
}

pub fn words<M>(text: impl Into<Rc<str>>, look: Type) -> El<M> {
    let mut e = el(Inside::Words { text: text.into(), look, bold: Vec::new() }, Way::Stack);
    e.role = Role::Words;
    e
}

pub fn icon<M>(icon: Icon, size: f32, ink: Ink) -> El<M> {
    let stroke = if size < 16.0 { 2.0 } else { 1.75 };
    el(Inside::Icon { icon, ink, stroke, filled: false }, Way::Stack).size(size, size)
}

pub fn picture<M>(picture: Arc<Picture>) -> El<M> {
    el(Inside::Picture { picture, cover: true, alpha: 1.0 }, Way::Stack)
}

pub fn pane<M>(pane: Rc<dyn Pane>) -> El<M> {
    el(Inside::Pane(pane), Way::Stack)
}

pub fn field<M>(field: Field<M>) -> El<M> {
    let mut e = el(Inside::Field(field), Way::Stack);
    e.role = Role::Field;
    e.pointer = Pointer::Text;
    e.focus = true;
    e
}

/// Something taller than its place. `key` names it between frames, `back` is
/// what is behind the things in it.
pub fn scroll<M>(key: u64, back: Ink, inside: El<M>) -> El<M> {
    let mut e = el(Inside::Scroll { sideways: false }, Way::Stack).key(key).fill(back).wide().tall();
    e.kids.push(inside);
    e
}

pub fn scroll_sideways<M>(key: u64, back: Ink, inside: El<M>) -> El<M> {
    let mut e = el(Inside::Scroll { sideways: true }, Way::Stack).key(key).fill(back).wide();
    e.kids.push(inside);
    e
}

impl<M> El<M> {
    pub fn with(mut self, kid: El<M>) -> Self {
        self.kids.push(kid);
        self
    }

    pub fn with_all(mut self, kids: impl IntoIterator<Item = El<M>>) -> Self {
        self.kids.extend(kids);
        self
    }

    /// Leaves it out when there is none.
    pub fn maybe(mut self, kid: Option<El<M>>) -> Self {
        self.kids.extend(kid);
        self
    }

    pub fn gap(mut self, gap: f32) -> Self {
        self.gap = gap;
        self
    }

    pub fn pad(mut self, by: f32) -> Self {
        self.pad = [by; 4];
        self
    }

    /// Left and right, then top and bottom.
    pub fn pads(mut self, x: f32, y: f32) -> Self {
        self.pad = [x, y, x, y];
        self
    }

    pub fn inset(mut self, left: f32, top: f32, right: f32, bottom: f32) -> Self {
        self.pad = [left, top, right, bottom];
        self
    }

    pub fn width(mut self, width: Len) -> Self {
        self.width = width;
        self
    }

    pub fn height(mut self, height: Len) -> Self {
        self.height = height;
        self
    }

    pub fn w(self, width: f32) -> Self {
        self.width(Len::Px(width))
    }

    pub fn h(self, height: f32) -> Self {
        self.height(Len::Px(height))
    }

    pub fn size(self, width: f32, height: f32) -> Self {
        self.w(width).h(height)
    }

    pub fn wide(self) -> Self {
        self.width(Len::Fill(1.0))
    }

    pub fn tall(self) -> Self {
        self.height(Len::Fill(1.0))
    }

    pub fn most_wide(mut self, most: f32) -> Self {
        self.most.0 = most;
        self
    }

    pub fn most_tall(mut self, most: f32) -> Self {
        self.most.1 = most;
        self
    }

    pub fn least_wide(mut self, least: f32) -> Self {
        self.least.0 = least;
        self
    }

    pub fn least_tall(mut self, least: f32) -> Self {
        self.least.1 = least;
        self
    }

    /// Across the direction the things are in.
    pub fn align(mut self, side: Side) -> Self {
        self.align = side;
        self
    }

    /// Along the direction the things are in.
    pub fn justify(mut self, side: Side) -> Self {
        self.justify = side;
        self
    }

    /// The first at the beginning, the last at the end.
    pub fn spread(mut self) -> Self {
        self.spread = true;
        self
    }

    pub fn middle(self) -> Self {
        self.align(Side::Middle).justify(Side::Middle)
    }

    /// Gives way first when there isn't room for everything in a row.
    pub fn shrink(mut self) -> Self {
        self.shrink = true;
        self
    }

    pub fn fill(mut self, ink: Ink) -> Self {
        self.fill = Some(ink);
        self
    }

    pub fn round(mut self, radius: f32) -> Self {
        self.radius = [radius; 4];
        self
    }

    /// Top left, top right, bottom right, bottom left.
    pub fn rounds(mut self, radius: [f32; 4]) -> Self {
        self.radius = radius;
        self
    }

    pub fn edge(mut self, ink: Ink) -> Self {
        self.edge = Some((1.0, ink));
        self
    }

    pub fn edges(mut self, width: f32, ink: Ink) -> Self {
        self.edge = Some((width, ink));
        self
    }

    pub fn line_top(mut self, ink: Ink) -> Self {
        self.lines[1] = Some(ink);
        self
    }

    pub fn line_right(mut self, ink: Ink) -> Self {
        self.lines[2] = Some(ink);
        self
    }

    pub fn line_bottom(mut self, ink: Ink) -> Self {
        self.lines[3] = Some(ink);
        self
    }

    /// Covers what sticks out of the round corners with this colour.
    pub fn corners(mut self, ink: Ink) -> Self {
        self.corners = Some(ink);
        self
    }

    pub fn shadow(mut self, ink: Ink) -> Self {
        self.shadow = Some(ink);
        self
    }

    /// Its colour while the pointer is on it.
    pub fn hover(mut self, ink: Ink) -> Self {
        self.hover = Some(ink);
        self
    }

    /// The colour of the ring that shows where the keyboard is.
    pub fn ring(mut self, ink: Ink) -> Self {
        self.ring = Some(ink);
        self
    }

    pub fn on_click(mut self, then: M) -> Self {
        self.click = Some(then);
        self.focus = true;
        if self.pointer == Pointer::Arrow {
            self.pointer = Pointer::Hand;
        }
        if self.role == Role::None {
            self.role = Role::Button;
        }
        self
    }

    /// As soon as a finger or button is down on it, to get ready for the click
    /// that may follow.
    pub fn on_press(mut self, then: M) -> Self {
        self.press = Some(then);
        self
    }

    pub fn on_hold(mut self, then: M) -> Self {
        self.hold = Some(then);
        self
    }

    /// The second button of a mouse.
    pub fn on_menu(mut self, then: M) -> Self {
        self.menu = Some(then);
        self
    }

    pub fn on_touch(mut self, then: impl Fn(Touch) -> Option<M> + 'static) -> Self {
        self.touch = Some(Rc::new(then));
        self
    }

    /// What happens when it is pulled to the right and to the left.
    pub fn on_pull(mut self, right: Option<Pull<M>>, left: Option<Pull<M>>) -> Self {
        self.pull = Some(Box::new((right, left)));
        self
    }

    pub fn pointer(mut self, pointer: Pointer) -> Self {
        self.pointer = pointer;
        self
    }

    pub fn key(mut self, key: u64) -> Self {
        self.key = Some(key);
        self
    }

    pub fn role(mut self, role: Role) -> Self {
        self.role = role;
        self
    }

    pub fn name(mut self, name: impl Into<Rc<str>>) -> Self {
        self.name = Some(name.into());
        self
    }

    /// Reached with a click only, not with the keyboard.
    pub fn no_focus(mut self) -> Self {
        self.focus = false;
        self
    }

    /// Nothing below it can be clicked.
    pub fn blocks(mut self) -> Self {
        self.blocks = true;
        self
    }

    pub fn clip(mut self) -> Self {
        self.clip = true;
        self
    }

    /// Its place in a stack.
    pub fn place(mut self, x: Side, y: Side) -> Self {
        let (.., dx, dy) = self.place.unwrap_or_default();
        self.place = Some((x, y, dx, dy));
        self
    }

    /// Away from its place in a stack.
    pub fn offset(mut self, dx: f32, dy: f32) -> Self {
        let (x, y, ..) = self.place.unwrap_or_default();
        self.place = Some((x, y, dx, dy));
        self
    }

    /// Drawn as one sheet that can be moved, faded and shaded cheaply. `back`
    /// lies behind it and can be transparent.
    pub fn sheet(mut self, back: Ink, alpha: f32, shade: f32, x: f32, y: f32) -> Self {
        self.moved = Some(Moved { alpha, shade, x, y, back });
        self
    }

    pub fn filled(mut self, on: bool) -> Self {
        if let Inside::Icon { filled, .. } = &mut self.inside {
            *filled = on;
        }
        self
    }

    pub fn stroke(mut self, width: f32) -> Self {
        if let Inside::Icon { stroke, .. } = &mut self.inside {
            *stroke = width;
        }
        self
    }

    /// Shows the whole picture instead of filling its place.
    pub fn whole(mut self) -> Self {
        if let Inside::Picture { cover, .. } = &mut self.inside {
            *cover = false;
        }
        self
    }

    pub fn alpha(mut self, by: f32) -> Self {
        if let Inside::Picture { alpha, .. } = &mut self.inside {
            *alpha = by;
        }
        self
    }

    pub fn bold(mut self, ranges: Vec<(usize, usize)>) -> Self {
        if let Inside::Words { bold, .. } = &mut self.inside {
            *bold = ranges;
        }
        self
    }

    fn measure(&mut self, cx: &mut Measure, room: (f32, f32)) -> (f32, f32) {
        let room = (room.0.min(self.most.0), room.1.min(self.most.1));
        let known = |len: Len, room: f32| match len {
            Len::Px(px) => Some(px),
            Len::Fill(_) if room.is_finite() => Some(room),
            _ => None,
        };
        let (own_w, own_h) = (known(self.width, room.0), known(self.height, room.1));
        let [l, t, r, b] = self.pad;
        let inner = ((own_w.unwrap_or(room.0) - l - r).max(0.0), (own_h.unwrap_or(room.1) - t - b).max(0.0));
        let sideways = matches!(self.inside, Inside::Scroll { sideways: true });
        let content = match &mut self.inside {
            Inside::Words { text, look, bold } => {
                let width = inner.0.is_finite().then_some(inner.0 * cx.scale);
                let words = cx.fonts.words(text, look, cx.scale, width, bold);
                let size = ((words.width / cx.scale).ceil(), words.height / cx.scale);
                self.words = Some(words);
                size
            }
            Inside::Icon { .. } | Inside::Picture { .. } | Inside::Pane(_) => (0.0, 0.0),
            Inside::Field(field) => {
                let width = if field.look.one_line { ENDLESS } else { inner.0 * cx.scale };
                let mut look = field.look.words.clone();
                look.scale = cx.scale;
                let Fonts { fonts, layouts, .. } = &mut *cx.fonts;
                let mut fonts = denlomail_pen::Fonts { fonts, layouts };
                let height = field.pen.borrow_mut().lay_out(&mut fonts, &look, width) / cx.scale;
                if field.pen.borrow().is_empty() && !field.look.hint.is_empty() {
                    let line = look.size * look.line_height;
                    let hint = Type { line, ..Type::new(look.size, look.weight.min(400.0), field.look.hint_ink) };
                    self.words = Some(cx.fonts.words(&field.look.hint, &hint, cx.scale, Some(inner.0 * cx.scale), &[]));
                }
                (if inner.0.is_finite() { inner.0 } else { 0.0 }, height)
            }
            Inside::Scroll { .. } => {
                let endless = if sideways { (f32::INFINITY, inner.1) } else { (inner.0, f32::INFINITY) };
                let mut size = (0.0, 0.0);
                for kid in &mut self.kids {
                    size = kid.measure(cx, endless);
                    kid.pos = (l, t);
                }
                if sideways { (inner.0.min(size.0), size.1) } else { (size.0, inner.1.min(size.1)) }
            }
            Inside::Box => match self.way {
                Way::Row => self.measure_row(cx, inner, own_h.is_some()),
                Way::Column => self.measure_column(cx, inner),
                Way::Stack => self.measure_stack(cx, inner),
            },
        };
        let size = (
            own_w.unwrap_or(content.0 + l + r).clamp(self.least.0, self.most.0.max(self.least.0)),
            own_h.unwrap_or(content.1 + t + b).clamp(self.least.1, self.most.1.max(self.least.1)),
        );
        self.size = size;
        if matches!(self.inside, Inside::Box) {
            self.arrange((size.0 - l - r, size.1 - t - b));
        }
        size
    }

    fn measure_row(&mut self, cx: &mut Measure, inner: (f32, f32), fixed: bool) -> (f32, f32) {
        let gaps = self.gap * self.kids.len().saturating_sub(1) as f32;
        let mut left = inner.0 - gaps;
        let share = |kid: &El<M>| match kid.width {
            Len::Fill(share) if inner.0.is_finite() => share,
            _ => 0.0,
        };
        for shrinks in [false, true] {
            for kid in self.kids.iter_mut().filter(|k| k.shrink == shrinks) {
                if share(kid) == 0.0 {
                    left -= kid.measure(cx, (left.max(0.0), inner.1)).0;
                }
            }
        }
        let shares: f32 = self.kids.iter().map(share).sum();
        for kid in &mut self.kids {
            let part = share(kid);
            if part > 0.0 {
                kid.measure(cx, ((left * part / shares).max(0.0), inner.1));
            }
        }
        // Things as tall as the row can only be measured once that is known.
        let tall = |kid: &El<M>| matches!(kid.height, Len::Fill(_));
        let height = if fixed {
            inner.1
        } else {
            self.kids.iter().filter(|k| !tall(k)).fold(0.0f32, |most, k| most.max(k.size.1))
        };
        for kid in &mut self.kids {
            if tall(kid) {
                kid.measure(cx, (kid.size.0, height));
            }
        }
        (self.kids.iter().map(|k| k.size.0).sum::<f32>() + gaps, height)
    }

    fn measure_column(&mut self, cx: &mut Measure, inner: (f32, f32)) -> (f32, f32) {
        let gaps = self.gap * self.kids.len().saturating_sub(1) as f32;
        let mut left = inner.1 - gaps;
        let share = |kid: &El<M>| match kid.height {
            Len::Fill(share) if inner.1.is_finite() => share,
            _ => 0.0,
        };
        for kid in &mut self.kids {
            if share(kid) == 0.0 {
                left -= kid.measure(cx, (inner.0, left.max(0.0))).1;
            }
        }
        let shares: f32 = self.kids.iter().map(share).sum();
        for kid in &mut self.kids {
            let part = share(kid);
            if part > 0.0 {
                kid.measure(cx, (inner.0, (left * part / shares).max(0.0)));
            }
        }
        let width = self.kids.iter().fold(0.0f32, |most, k| most.max(k.size.0));
        (width, self.kids.iter().map(|k| k.size.1).sum::<f32>() + gaps)
    }

    fn measure_stack(&mut self, cx: &mut Measure, inner: (f32, f32)) -> (f32, f32) {
        let mut size = (0.0f32, 0.0f32);
        for kid in self.kids.iter_mut().filter(|k| k.place.is_none()) {
            let own = kid.measure(cx, inner);
            size = (size.0.max(own.0), size.1.max(own.1));
        }
        let known = |room: f32, len: Len, size: f32| if len == Len::Hug && size > 0.0 { size } else { room };
        let room = (known(inner.0, self.width, size.0), known(inner.1, self.height, size.1));
        for kid in self.kids.iter_mut().filter(|k| k.place.is_some()) {
            let own = kid.measure(cx, room);
            if size == (0.0, 0.0) {
                size = own;
            }
        }
        size
    }

    /// Puts the things inside in their places.
    fn arrange(&mut self, inner: (f32, f32)) {
        let at = |side: Side, room: f32, size: f32| match side {
            Side::Start => 0.0,
            Side::Middle => (room - size) / 2.0,
            Side::End => room - size,
        };
        let [l, t, ..] = self.pad;
        if self.way == Way::Stack {
            for kid in &mut self.kids {
                let (x, y, dx, dy) = kid.place.unwrap_or((self.align, self.justify, 0.0, 0.0));
                kid.pos = (l + at(x, inner.0, kid.size.0) + dx, t + at(y, inner.1, kid.size.1) + dy);
            }
            return;
        }
        let along = |size: (f32, f32)| if self.way == Way::Row { size.0 } else { size.1 };
        let used: f32 = self.kids.iter().map(|k| along(k.size)).sum();
        let count = self.kids.len().saturating_sub(1) as f32;
        let mut gap = self.gap;
        let mut next = at(self.justify, along(inner), used + gap * count);
        if self.spread && count > 0.0 {
            gap = ((along(inner) - used) / count).max(self.gap);
            next = 0.0;
        }
        let is_row = self.way == Way::Row;
        for kid in &mut self.kids {
            kid.pos = if is_row {
                (l + next, t + at(self.align, inner.1, kid.size.1))
            } else {
                (l + at(self.align, inner.0, kid.size.0), t + next)
            };
            next += if is_row { kid.size.0 } else { kid.size.1 } + gap;
        }
    }
}

pub(crate) struct Measure<'a> {
    pub fonts: &'a mut Fonts,
    pub scale: f32,
}

/// A place on the screen that does something, in logical pixels.
pub(crate) struct Hit<M> {
    pub id: u64,
    pub at: [f32; 4],
    pub seen: [f32; 4],
    pub press: Option<M>,
    pub click: Option<M>,
    pub hold: Option<M>,
    pub menu: Option<M>,
    pub touch: Option<OnTouch<M>>,
    pub pulls: Option<(Option<Pull<M>>, Option<Pull<M>>)>,
    pub pointer: Pointer,
    pub focus: bool,
    pub hovers: bool,
    pub scrolls: Option<bool>,
    pub field: Option<HitField<M>>,
    /// The scrolling thing it is in, to bring it into view.
    pub inside: Option<u64>,
}

pub(crate) struct HitField<M> {
    pub pen: Rc<RefCell<Pen>>,
    pub one_line: bool,
    pub shift: f32,
    /// How it was laid out, to do that again as soon as it changes.
    pub look: denlomail_pen::Look,
    pub width: f32,
    pub changed: Option<M>,
    pub entered: Option<M>,
}

/// What a thing is called and where it is, for screen readers and tests.
#[derive(Debug, Clone)]
pub struct Named {
    pub id: u64,
    pub role: Role,
    pub name: Rc<str>,
    pub at: [f32; 4],
    /// The part of it that isn't cut off.
    pub part: [f32; 4],
    pub seen: bool,
}

pub(crate) struct Screen<M> {
    pub things: Vec<Thing>,
    pub hits: Vec<Hit<M>>,
    pub named: Vec<Named>,
}

struct Place {
    /// Where the corner of the layer is on the screen, in logical pixels.
    screen: (f32, f32),
    /// What can be seen, on the screen, in logical pixels.
    seen: [f32; 4],
    /// What is drawn, in the pixels of the layer.
    clip: Box2,
    inside: Option<u64>,
}

/// Lays a screen out and turns it into things to draw and to click.
pub(crate) fn build<M: Clone>(
    mut root: El<M>,
    fonts: &mut Fonts,
    memory: &mut Memory,
    size: (f32, f32),
    scale: f32,
) -> Screen<M> {
    root.measure(&mut Measure { fonts, scale }, size);
    let mut screen = Screen { things: Vec::new(), hits: Vec::new(), named: Vec::new() };
    let clip = Box2::new(0, 0, (size.0 * scale).ceil() as i32, (size.1 * scale).ceil() as i32);
    let place = Place { screen: (0.0, 0.0), seen: [0.0, 0.0, size.0, size.1], clip, inside: None };
    let mut build = Build { memory, scale, hits: &mut screen.hits, named: &mut screen.named };
    build.lay(root, 1, (0.0, 0.0), &place, &mut screen.things);
    screen
}

struct Build<'a, M> {
    memory: &'a mut Memory,
    scale: f32,
    hits: &'a mut Vec<Hit<M>>,
    named: &'a mut Vec<Named>,
}

fn and(a: [f32; 4], b: [f32; 4]) -> [f32; 4] {
    [a[0].max(b[0]), a[1].max(b[1]), a[2].min(b[2]), a[3].min(b[3])]
}

/// One colour on the way to another.
pub fn blend(from: Ink, to: Ink, part: f32) -> Ink {
    let mut out = from;
    for i in 0..4 {
        out[i] = (f32::from(from[i]) + (f32::from(to[i]) - f32::from(from[i])) * part).round() as u8;
    }
    out
}

impl<M: Clone> Build<'_, M> {
    fn px(&self, x: f32, y: f32, w: f32, h: f32) -> Box2 {
        let on = |v: f32| (v * self.scale).round() as i32;
        Box2::new(on(x), on(y), on(x + w), on(y + h))
    }

    fn lay(&mut self, e: El<M>, id: u64, at: (f32, f32), place: &Place, out: &mut Vec<Thing>) {
        let id = e.key.unwrap_or(id);
        let (w, h) = e.size;
        if let Some(moved) = e.moved {
            return self.lay_sheet(e, moved, id, at, place, out);
        }
        let (mut x, y) = at;
        let own = self.px(x, y, w, h);
        let scale = self.scale;
        let screen = [x + place.screen.0, y + place.screen.1, x + place.screen.0 + w, y + place.screen.1 + h];
        let seen = and(screen, place.seen);
        let visible = seen[2] > seen[0] && seen[3] > seen[1];
        let radius = e.radius.map(|r| r * scale);
        let clip = place.clip;
        let add = |out: &mut Vec<Thing>, at: Box2, what: Drawn| {
            let around =
                if let Drawn::Shadow { .. } | Drawn::Words { .. } | Drawn::Edge { .. } = what { 120 } else { 0 };
            if at.grown(around).and(&clip).is_empty() {
                return;
            }
            // Of a large frame only the corners are round; the rest is cheap.
            let (radius, line) = match &what {
                Drawn::Edge { radius, width, .. } => (radius, Some(*width)),
                Drawn::Corners { radius, .. } => (radius, None),
                _ => return out.push(Thing { at, clip, what: what.into() }),
            };
            let r = radius.iter().fold(0.0f32, |a, b| a.max(*b)).ceil() as i32 + 1;
            if at.width() < 4 * r || at.height() < 4 * r || at.height() < 300 {
                return out.push(Thing { at, clip, what: what.into() });
            }
            let corners = [
                Box2 { r: at.l + r, b: at.t + r, ..at },
                Box2 { l: at.r - r, b: at.t + r, ..at },
                Box2 { r: at.l + r, t: at.b - r, ..at },
                Box2 { l: at.r - r, t: at.b - r, ..at },
            ];
            if let (Some(width), Drawn::Edge { ink, .. }) = (line, &what) {
                let w = width.round().max(1.0) as i32;
                let sides = [
                    Box2 { l: at.l + r, r: at.r - r, b: at.t + w, ..at },
                    Box2 { l: at.l + r, r: at.r - r, t: at.b - w, ..at },
                    Box2 { t: at.t + r, b: at.b - r, r: at.l + w, ..at },
                    Box2 { t: at.t + r, b: at.b - r, l: at.r - w, ..at },
                ];
                for side in sides {
                    if !side.and(&clip).is_empty() {
                        out.push(Thing { at: side, clip, what: Drawn::Fill { ink: *ink, radius: [0.0; 4] }.into() });
                    }
                }
            }
            for corner in corners {
                let clip = clip.and(&corner);
                if !clip.is_empty() {
                    out.push(Thing { at, clip, what: what.clone().into() });
                }
            }
        };
        if let Some(pulls) = &e.pull {
            let dx = self.memory.pulled(id);
            if dx != 0.0 {
                let pull = if dx > 0.0 { &pulls.0 } else { &pulls.1 };
                if let Some(pull) = pull {
                    add(out, own, Drawn::Fill { ink: pull.back, radius });
                    let size = 22.0;
                    let left = if dx > 0.0 { x + 24.0 } else { x + w - 24.0 - size };
                    let on = self.px(left, y + (h - size) / 2.0, size, size);
                    let what = Drawn::Icon {
                        path: pull.icon.path(),
                        id: pull.icon.id(),
                        ink: pull.ink,
                        stroke: 2.0,
                        filled: false,
                    };
                    add(out, on, what);
                }
                x += dx;
                let back = e.fill.unwrap_or(self.memory.back);
                add(out, self.px(x, y, w, h), Drawn::Fill { ink: back, radius });
            }
        }
        let own = if x == at.0 { own } else { self.px(x, y, w, h) };
        if let Some(ink) = e.shadow {
            let near = own.moved(0, (2.0 * scale) as i32);
            let rect = Box2 {
                t: own.t + (12.0 * scale) as i32,
                l: own.l + (8.0 * scale) as i32,
                r: own.r - (8.0 * scale) as i32,
                b: own.b + (4.0 * scale) as i32,
            };
            add(out, own, Drawn::Shadow { ink, radius: radius[0], blur: 14.0 * scale, rect });
            let ink = [ink[0], ink[1], ink[2], (f32::from(ink[3]) * 0.4) as u8];
            add(out, own, Drawn::Shadow { ink, radius: radius[0], blur: 3.0 * scale, rect: near });
        }
        let hover = if e.hover.is_some() || e.click.is_some() { self.memory.hovered(id) } else { 0.0 };
        let press = if e.click.is_some() { self.memory.pressed(id) } else { 0.0 };
        let fill = match (e.fill, e.hover) {
            (Some(fill), Some(ink)) if hover > 0.0 => Some(blend(fill, ink, hover)),
            (None, Some(ink)) if hover > 0.0 => Some(blend([ink[0], ink[1], ink[2], 0], ink, hover)),
            (fill, _) => fill,
        };
        if let Some(ink) = fill
            && ink[3] > 0
            && !matches!(e.inside, Inside::Scroll { .. })
        {
            // A button gives a little when it is pressed.
            let give = if h < 80.0 { (press * h * 0.03 * scale).round() as i32 } else { 0 };
            add(out, own.grown(-give), Drawn::Fill { ink, radius });
        }
        if e.focus && self.memory.shows_ring(id) {
            let ink = e.ring.unwrap_or(self.memory.ring);
            let by = (4.0 * scale) as i32;
            add(out, own.grown(by), Drawn::Edge { ink, radius: radius.map(|r| r + by as f32), width: 2.0 * scale });
        }
        let acts = e.click.is_some() || e.touch.is_some() || e.menu.is_some() || e.blocks || e.focus;
        let is_scroll = if let Inside::Scroll { sideways } = &e.inside { Some(*sideways) } else { None };
        // Someone may go on typing in a field that is out of sight for a moment.
        let typed_in = matches!(e.inside, Inside::Field(_)) && self.memory.focus == Some(id);
        if (visible || typed_in) && (acts || e.hover.is_some() || is_scroll.is_some()) {
            let field = match &e.inside {
                Inside::Field(field) => Some(HitField {
                    pen: field.pen.clone(),
                    one_line: field.look.one_line,
                    shift: 0.0,
                    look: denlomail_pen::Look { scale, ..field.look.words.clone() },
                    width: if field.look.one_line { ENDLESS } else { w * scale },
                    changed: field.changed.clone(),
                    entered: field.entered.clone(),
                }),
                _ => None,
            };
            self.hits.push(Hit {
                id,
                at: screen,
                seen,
                press: e.press.clone(),
                click: e.click.clone(),
                hold: e.hold.clone(),
                menu: e.menu.clone(),
                touch: e.touch.clone(),
                pulls: e.pull.as_deref().cloned(),
                pointer: e.pointer,
                focus: e.focus,
                hovers: acts || e.hover.is_some(),
                scrolls: is_scroll,
                field,
                inside: place.inside,
            });
        }
        if e.role != Role::None {
            let name = match (&e.name, &e.inside) {
                (Some(name), _) => name.clone(),
                (None, Inside::Words { text, .. }) => text.clone(),
                _ => all_words(&e.kids).into(),
            };
            self.named.push(Named { id, role: e.role, name, at: screen, part: seen, seen: visible });
        }
        let kid_place = Place {
            screen: place.screen,
            seen: if e.clip { seen } else { place.seen },
            clip: if e.clip { clip.and(&own) } else { clip },
            inside: place.inside,
        };
        match e.inside {
            Inside::Box => {}
            Inside::Words { .. } => {
                if let Some(words) = e.words {
                    let free = (h * scale - words.height).max(0.0) / 2.0;
                    let at = Box2 { t: own.t + if e.height == Len::Hug { 0 } else { free as i32 }, ..own };
                    add(out, at, Drawn::Words { words });
                }
            }
            Inside::Icon { icon, ink, stroke, filled } => {
                add(out, own, Drawn::Icon { path: icon.path(), id: icon.id(), ink, stroke, filled });
            }
            Inside::Picture { picture, cover, alpha } => {
                add(out, own, Drawn::Picture { picture, radius, cover, alpha });
            }
            Inside::Pane(pane) => {
                if !own.and(&clip).is_empty() {
                    out.push(Thing { at: own, clip, what: What::Pane { pane } });
                }
            }
            Inside::Field(field) => {
                if let Some(words) = e.words {
                    add(out, own, Drawn::Words { words });
                }
                self.lay_field(field, id, (x, y, w, h), &kid_place, out);
            }
            Inside::Scroll { sideways } => {
                let inner = e
                    .kids
                    .first()
                    .map_or((0.0, 0.0), |k| (k.size.0 + e.pad[0] + e.pad[2], k.size.1 + e.pad[1] + e.pad[3]));
                let offset = self.memory.scrolled(id, sideways, (w, h), inner);
                let (dx, dy) = if sideways { (offset, 0.0) } else { (0.0, offset) };
                let shift = ((dx * scale).round() as i32, (dy * scale).round() as i32);
                let window = own.and(&clip);
                // Whole strips are drawn, so what is next to the window counts.
                let room = window.moved(shift.0 - own.l, shift.1 - own.t).grown(if sideways { 200 } else { 1000 });
                let width = own.width().max(if sideways { (inner.0 * scale).ceil() as i32 } else { 0 });
                let inside = Place {
                    screen: (screen[0] - shift.0 as f32 / scale, screen[1] - shift.1 as f32 / scale),
                    seen,
                    clip: room,
                    inside: Some(id),
                };
                let mut things = Vec::new();
                for (i, kid) in e.kids.into_iter().enumerate() {
                    let pos = kid.pos;
                    self.lay(kid, key_of((id, i)), pos, &inside, &mut things);
                }
                // The edge of what is drawn moves with the window; it must not
                // make things look changed that aren't.
                let all = Box2::new(-10_000, -10_000, i32::MAX / 4, i32::MAX / 4);
                for thing in &mut things {
                    if thing.clip == room {
                        thing.clip = all;
                    }
                }
                let back = e.fill.unwrap_or([0; 4]);
                let full = if sideways { (0, 0) } else { (room.t.max(0), room.b.min((inner.1 * scale) as i32)) };
                let corner = (own.l - shift.0, own.t - shift.1);
                let layer =
                    Layer { key: id, x: corner.0, y: corner.1, width, back, alpha: 1.0, shade: 0.0, full, things };
                if !window.is_empty() {
                    out.push(Thing { at: own, clip, what: What::Layer(Box::new(layer)) });
                }
                if !sideways && let Some((top, height, ink)) = self.memory.bar(id, h, inner.1) {
                    let wide = if self.memory.gripped(id).is_some() { 9.0 } else { 5.0 };
                    let bar = self.px(x + w - 3.0 - wide, y + top, wide, height);
                    add(out, bar, Drawn::Fill { ink, radius: [wide / 2.0 * scale; 4] });
                }
                if let Some(ink) = e.corners {
                    add(out, own, Drawn::Corners { ink, radius });
                }
                if let Some((width, ink)) = e.edge {
                    add(out, own, Drawn::Edge { ink, radius, width: (width * scale).round().max(1.0) });
                }
                return;
            }
        }
        for (i, kid) in e.kids.into_iter().enumerate() {
            let pos = (x + kid.pos.0, y + kid.pos.1);
            self.lay(kid, key_of((id, i)), pos, &kid_place, out);
        }
        if let Some(ink) = e.corners {
            add(out, own, Drawn::Corners { ink, radius });
        }
        if let Some((width, ink)) = e.edge.filter(|(width, _)| *width > 0.0) {
            add(out, own, Drawn::Edge { ink, radius, width: (width * scale).round().max(1.0) });
        }
        let hair = scale.round().max(1.0) as i32;
        let lines = [
            Box2 { r: own.l + hair, ..own },
            Box2 { b: own.t + hair, ..own },
            Box2 { l: own.r - hair, ..own },
            Box2 { t: own.b - hair, ..own },
        ];
        for (line, ink) in lines.into_iter().zip(e.lines) {
            if let Some(ink) = ink {
                add(out, line, Drawn::Fill { ink, radius: [0.0; 4] });
            }
        }
    }

    fn lay_sheet(&mut self, mut e: El<M>, moved: Moved, id: u64, at: (f32, f32), place: &Place, out: &mut Vec<Thing>) {
        e.moved = None;
        let (w, h) = e.size;
        let margin = if e.shadow.is_some() { 48.0 } else { 0.0 };
        let (x, y) = (at.0 + moved.x - margin, at.1 + moved.y - margin);
        let own = self.px(x, y, w + 2.0 * margin, h + 2.0 * margin);
        let window = own.and(&place.clip);
        let inside = Place {
            screen: (place.screen.0 + x, place.screen.1 + y),
            seen: if moved.alpha < 0.5 { [0.0; 4] } else { place.seen },
            clip: Box2::new(0, 0, own.width(), own.height()),
            inside: place.inside,
        };
        let mut things = Vec::new();
        self.lay(e, id, (margin, margin), &inside, &mut things);
        if window.is_empty() || moved.alpha <= 0.0 {
            return;
        }
        let layer = Layer {
            key: key_of((id, "sheet")),
            x: own.l,
            y: own.t,
            width: own.width(),
            back: moved.back,
            alpha: moved.alpha,
            shade: moved.shade,
            full: (0, 0),
            things,
        };
        out.push(Thing { at: own, clip: place.clip, what: What::Layer(Box::new(layer)) });
    }

    fn lay_field(&mut self, field: Field<M>, id: u64, at: (f32, f32, f32, f32), place: &Place, out: &mut Vec<Thing>) {
        let (x, y, w, h) = at;
        let own = self.px(x, y, w, h);
        let focused = self.memory.focus == Some(id);
        let pen = field.pen.borrow();
        let mut shift = 0.0;
        if field.look.one_line {
            shift = self.memory.keep_in_view(id, pen.caret(), own.width() as f32, focused);
            if let Some(hit) = self.hits.last_mut().filter(|hit| hit.id == id).and_then(|hit| hit.field.as_mut()) {
                hit.shift = shift / self.scale;
            }
        }
        let caret = focused && self.memory.caret_shows();
        let room = if field.look.one_line { place.clip.and(&own.grown(2)) } else { place.clip };
        let mut print = crate::text::Mix(pen.version());
        std::hash::Hasher::write_u64(&mut print, u64::from(focused) * 2 + u64::from(caret));
        std::hash::Hasher::write_u32(&mut print, shift.to_bits());
        std::hash::Hasher::write_u64(&mut print, key_of((field.look.words.ink, field.look.caret)));
        if let Some(pictures) = &field.pictures {
            for p in pen.scene().pictures {
                std::hash::Hasher::write_u64(&mut print, pictures(p.key).map_or(0, |p| p.id));
            }
        }
        drop(pen);
        let written = crate::written::Written {
            pen: field.pen,
            print: print.0,
            caret: caret.then_some(field.look.caret),
            selection: if focused {
                field.look.selection
            } else {
                blend(field.look.selection, [128, 128, 128, 60], 0.6)
            },
            soft: field.look.words.soft,
            marker: field.look.words.marker,
            ring: self.memory.ring,
            pictures: field.pictures,
            shift,
        };
        out.push(Thing { at: own, clip: room, what: What::Written(written) });
    }
}

fn all_words<M>(kids: &[El<M>]) -> String {
    let mut out = String::new();
    for kid in kids {
        let own = match (&kid.name, &kid.inside) {
            (Some(name), _) => name.to_string(),
            (None, Inside::Words { text, .. }) => text.to_string(),
            _ => all_words(&kid.kids),
        };
        if !own.is_empty() {
            if !out.is_empty() {
                out.push_str(", ");
            }
            out.push_str(&own);
        }
    }
    out
}
