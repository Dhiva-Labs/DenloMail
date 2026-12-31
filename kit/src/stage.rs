//! What happens between a window and an app: fingers, mouse and keys go in,
//! messages go to the app, and frames come out. Knows no window, so it can be
//! tested without one.

use crate::Ink;
use crate::node::{El, Hit, HitField, Named, Pointer, Pull, Screen, Touch, TouchKind, build};
use crate::paint::{Box2, Painter, Quad, Thing, Tiles};
use crate::text::{Fonts, key_of};
use denlomail_pen::{Clip, Mark, Move, Pen, Rect};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

/// The program behind the window.
pub trait App {
    type Msg: Clone + 'static;
    /// What comes from other threads.
    type News: Send + 'static;

    fn view(&mut self, cx: &mut Cx<Self::Msg>) -> El<Self::Msg>;
    fn update(&mut self, msg: Self::Msg, cx: &mut Cx<Self::Msg>);
    fn hear(&mut self, news: Self::News, cx: &mut Cx<Self::Msg>);
    /// A key was pressed. True when that is dealt with. `typing` says that a
    /// field would get it otherwise.
    fn key(&mut self, key: &Key, mods: Mods, typing: bool, cx: &mut Cx<Self::Msg>) -> bool;
    /// Files were dropped on the window.
    fn dropped(&mut self, _files: Vec<std::path::PathBuf>, _cx: &mut Cx<Self::Msg>) {}
    /// The window is hidden or shown again.
    fn away(&mut self, _away: bool, _cx: &mut Cx<Self::Msg>) {}
}

/// What only the system can do.
pub trait Host {
    fn copy(&mut self, clip: &Clip);
    fn paste(&mut self) -> Option<Clip>;
    fn browse(&mut self, address: &str) -> bool;
    fn title(&mut self, _title: &str) {}
    /// What is being typed, for the keyboard of a phone. `None` puts it away.
    fn keyboard(&mut self, _typing: Option<&Typing>) {}
}

/// The paragraph a phone's keyboard works on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Typing {
    pub field: u64,
    pub text: String,
    /// In UTF-16 units.
    pub start: usize,
    pub end: usize,
    pub one_line: bool,
    pub kind: Keyboard,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Keyboard {
    #[default]
    Text,
    Address,
    Number,
    Secret,
    Search,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Key {
    Enter,
    Tab,
    Escape,
    Backspace,
    Delete,
    Left,
    Right,
    Up,
    Down,
    Home,
    End,
    PageUp,
    PageDown,
    F(u8),
    /// The back button of a phone.
    Back,
    /// A key with a letter or sign on it, in lower case.
    Char(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Mods {
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
}

/// What an app asks for while it handles a message.
enum Ask<M> {
    After(f64, M),
    Copy(Clip),
    Browse(String),
    Title(String),
    Close,
}

/// An app's view of the window.
pub struct Cx<'a, M> {
    pub memory: &'a mut Memory,
    pub fonts: &'a mut Fonts,
    /// Of the window, in logical pixels.
    pub size: (f32, f32),
    pub scale: f32,
    /// Fingers instead of a mouse.
    pub touch: bool,
    /// What the system covers at the left, top, right and bottom.
    pub safe: [f32; 4],
    asks: &'a mut Vec<Ask<M>>,
}

impl<M> Cx<'_, M> {
    /// Sends the message to the app itself, some seconds later.
    pub fn after(&mut self, seconds: f64, msg: M) {
        self.asks.push(Ask::After(seconds, msg));
    }

    pub fn copy(&mut self, text: String) {
        self.asks.push(Ask::Copy(Clip { text, html: None }));
    }

    pub fn browse(&mut self, address: impl Into<String>) {
        self.asks.push(Ask::Browse(address.into()));
    }

    pub fn title(&mut self, title: impl Into<String>) {
        self.asks.push(Ask::Title(title.into()));
    }

    pub fn close(&mut self) {
        self.asks.push(Ask::Close);
    }

    pub fn now(&self) -> f64 {
        self.memory.now
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Curve {
    Standard,
    Enter,
    Leave,
    /// Goes a little too far and comes back.
    Spring,
    Even,
}

impl Curve {
    fn at(self, t: f32) -> f32 {
        let (x1, y1, x2, y2) = match self {
            Curve::Standard => (0.2, 0.0, 0.0, 1.0),
            Curve::Enter => (0.05, 0.7, 0.1, 1.0),
            Curve::Leave => (0.3, 0.0, 0.8, 0.15),
            Curve::Spring => (0.3, 1.3, 0.5, 1.0),
            Curve::Even => return t,
        };
        let bezier = |a: f32, b: f32, t: f32| {
            let u = 1.0 - t;
            3.0 * u * u * t * a + 3.0 * u * t * t * b + t * t * t
        };
        let (mut low, mut high) = (0.0, 1.0);
        for _ in 0..14 {
            let middle = (low + high) / 2.0;
            if bezier(x1, x2, middle) < t { low = middle } else { high = middle }
        }
        bezier(y1, y2, (low + high) / 2.0)
    }
}

struct Glide {
    from: f32,
    to: f32,
    start: f64,
    seconds: f32,
    curve: Curve,
    seen: u64,
}

#[derive(Default)]
struct Scroller {
    offset: f32,
    /// Where a wheel or key is taking it.
    goal: Option<f32>,
    /// Pixels in a second, after a finger let go.
    speed: f32,
    held: bool,
    most: f32,
    view: f32,
    moved: f64,
    seen: u64,
    /// How fast it still was when a finger stopped it, and when that was.
    carry: (f32, f64),
    /// Where the grip beside it is: top and height.
    grip: Option<(f32, f32)>,
    /// A finger or the mouse holds that grip.
    gripped: bool,
}

/// What stays from one frame to the next.
pub struct Memory {
    pub now: f64,
    /// When the last frame was.
    before: f64,
    frame: u64,
    /// Something still moves, so another frame is needed.
    pub(crate) again: bool,
    pub focus: Option<u64>,
    by_keyboard: bool,
    hover: Option<u64>,
    press: Option<u64>,
    pull: Option<(u64, f32)>,
    glides: HashMap<u64, Glide>,
    scrollers: HashMap<u64, Scroller>,
    shifts: HashMap<u64, f32>,
    typed: f64,
    /// Show without movement, for people who asked their system for that.
    pub calm: bool,
    /// The colour of the ring around what the keyboard is on.
    pub ring: Ink,
    pub bar_ink: Ink,
    /// The colour behind rows that are pulled aside.
    pub back: Ink,
    /// Where a finger selected something, for the small menu there.
    pub menu_at: Option<(f32, f32)>,
    /// Where the pointer or finger was last pressed.
    pub at: (f32, f32),
}

impl Default for Memory {
    fn default() -> Self {
        Memory {
            now: 0.0,
            before: 0.0,
            frame: 0,
            again: false,
            focus: None,
            by_keyboard: false,
            hover: None,
            press: None,
            pull: None,
            glides: HashMap::new(),
            scrollers: HashMap::new(),
            shifts: HashMap::new(),
            typed: 0.0,
            calm: false,
            ring: [0, 0, 0, 255],
            bar_ink: [0, 0, 0, 90],
            back: [255; 4],
            menu_at: None,
            at: (0.0, 0.0),
        }
    }
}

impl Memory {
    /// A number on its way to `to`. It starts there the first time it is seen.
    pub fn glide(&mut self, key: u64, to: f32, seconds: f32, curve: Curve) -> f32 {
        self.glide_from(key, to, to, seconds, curve)
    }

    /// The same, but beginning at `from` the first time.
    pub fn glide_from(&mut self, key: u64, from: f32, to: f32, seconds: f32, curve: Curve) -> f32 {
        let (now, frame) = (self.now, self.frame);
        let seconds = if self.calm { seconds.min(0.12) } else { seconds };
        let curve = if self.calm && curve == Curve::Spring { Curve::Standard } else { curve };
        let glide = self.glides.entry(key).or_insert(Glide { from, to: from, start: now, seconds, curve, seen: frame });
        let at = |g: &Glide| {
            let t = ((now - g.start) as f32 / g.seconds.max(0.001)).clamp(0.0, 1.0);
            g.from + (g.to - g.from) * if t >= 1.0 { 1.0 } else { g.curve.at(t) }
        };
        let value = at(glide);
        if glide.to != to {
            *glide = Glide { from: value, to, start: now, seconds, curve, seen: frame };
        }
        glide.seen = frame;
        let moving = (now - glide.start) < f64::from(glide.seconds) && glide.from != glide.to;
        self.again |= moving;
        if moving { value } else { glide.to }
    }

    /// Whether something is pressed that may be clicked in a moment.
    pub fn is_pressing(&self) -> bool {
        self.press.is_some()
    }

    /// Whether this number is still moving.
    pub fn gliding(&self, key: u64) -> bool {
        self.glides.get(&key).is_some_and(|g| (self.now - g.start) < f64::from(g.seconds) && g.from != g.to)
    }

    pub fn forget(&mut self, key: u64) {
        self.glides.remove(&key);
    }

    /// What still moves, for finding out why there is no rest.
    pub fn moving(&self) -> Vec<String> {
        let glides = self
            .glides
            .iter()
            .filter(|(k, g)| **k != u64::MAX && (self.now - g.start) < f64::from(g.seconds) && g.from != g.to);
        let scrolls = self.scrollers.iter().filter(|(_, s)| s.speed != 0.0 || s.goal.is_some() || s.held);
        glides
            .map(|(k, g)| format!("glide {k:x} from {} to {}", g.from, g.to))
            .chain(scrolls.map(|(k, s)| {
                format!("scroll {k:x} at {} of {} speed {} goal {:?}", s.offset, s.most, s.speed, s.goal)
            }))
            .collect()
    }

    /// Asks for another frame.
    pub fn again(&mut self) {
        self.again = true;
    }

    /// Where something is scrolled to and how much of it can be seen.
    pub fn scroll_of(&self, key: u64) -> (f32, f32) {
        self.scrollers.get(&key).map_or((0.0, 0.0), |s| (s.offset, s.view))
    }

    /// The top and height of the grip beside it while someone holds it.
    pub fn gripped(&self, key: u64) -> Option<(f32, f32)> {
        self.scrollers.get(&key).filter(|s| s.gripped)?.grip
    }

    /// The same while it can be seen.
    pub fn grip_of(&self, key: u64) -> Option<(f32, f32)> {
        self.scrollers.get(&key)?.grip
    }

    /// How fast it glides, in logical pixels in a second.
    pub fn speed_of(&self, key: u64) -> f32 {
        self.scrollers.get(&key).map_or(0.0, |s| if s.held { 0.0 } else { s.speed.abs() })
    }

    pub fn scroll_to(&mut self, key: u64, offset: f32, smooth: bool) {
        let scroller = self.scrollers.entry(key).or_default();
        scroller.speed = 0.0;
        if smooth {
            scroller.goal = Some(offset);
        } else {
            scroller.offset = offset;
            scroller.goal = None;
        }
        self.again = true;
    }

    /// How far a finger pulls it beyond its beginning.
    pub fn pulled_down(&self, key: u64) -> f32 {
        self.scrollers.get(&key).map_or(0.0, |s| (-s.offset).max(0.0))
    }

    pub fn is_held(&self, key: u64) -> bool {
        self.scrollers.get(&key).is_some_and(|s| s.held)
    }

    pub fn set_focus(&mut self, key: Option<u64>) {
        self.focus = key;
        self.by_keyboard = false;
        self.typed = self.now;
        self.again = true;
    }

    pub(crate) fn hovered(&mut self, id: u64) -> f32 {
        let on = self.hover == Some(id);
        if !on && !self.glides.contains_key(&key_of((id, "hover"))) {
            return 0.0;
        }
        self.glide_from(key_of((id, "hover")), 0.0, f32::from(u8::from(on)), 0.12, Curve::Standard)
    }

    pub(crate) fn pressed(&mut self, id: u64) -> f32 {
        let on = self.press == Some(id);
        if !on && !self.glides.contains_key(&key_of((id, "press"))) {
            return 0.0;
        }
        self.glide_from(key_of((id, "press")), 0.0, f32::from(u8::from(on)), 0.09, Curve::Standard)
    }

    pub(crate) fn shows_ring(&self, id: u64) -> bool {
        self.by_keyboard && self.focus == Some(id)
    }

    pub(crate) fn pulled(&mut self, id: u64) -> f32 {
        let key = key_of((id, "pull"));
        match self.pull {
            Some((on, by)) if on == id => {
                self.glides.insert(
                    key,
                    Glide { from: by, to: by, start: self.now, seconds: 0.0, curve: Curve::Standard, seen: self.frame },
                );
                by
            }
            _ if self.glides.contains_key(&key) => self.glide(key, 0.0, 0.2, Curve::Standard),
            _ => 0.0,
        }
    }

    pub(crate) fn scrolled(&mut self, id: u64, sideways: bool, view: (f32, f32), inside: (f32, f32)) -> f32 {
        let (now, frame) = (self.now, self.frame);
        let scroller = self.scrollers.entry(id).or_default();
        (scroller.view, scroller.most) =
            if sideways { (view.0, (inside.0 - view.0).max(0.0)) } else { (view.1, (inside.1 - view.1).max(0.0)) };
        if scroller.offset > scroller.most && !scroller.held && scroller.speed == 0.0 && scroller.goal.is_none() {
            scroller.offset = scroller.most;
        }
        scroller.seen = frame;
        self.again |= !scroller.held && (scroller.speed != 0.0 || scroller.goal.is_some());
        let _ = now;
        scroller.offset
    }

    /// The bar beside something that scrolls: top, height and colour.
    pub(crate) fn bar(&mut self, id: u64, view: f32, inside: f32) -> Option<(f32, f32, Ink)> {
        let (offset, moved) = self.scrollers.get(&id).map(|s| (s.offset, s.moved))?;
        let gripped = self.scrollers.get(&id).is_some_and(|s| s.gripped);
        if inside <= view + 1.0 || moved == 0.0 {
            return None;
        }
        let shows = gripped || self.now - moved < 1.4;
        let alpha = self.glide(key_of((id, "bar")), f32::from(u8::from(shows)), 0.25, Curve::Standard);
        if shows {
            self.wake_at(moved + 1.41);
        }
        let height = (view * view / inside).max(36.0).min(view - 8.0);
        let top = 4.0 + (offset / (inside - view)).clamp(0.0, 1.0) * (view - 8.0 - height);
        let mut ink = self.bar_ink;
        if gripped {
            ink[3] = ink[3].saturating_add(90);
        }
        if let Some(s) = self.scrollers.get_mut(&id) {
            s.grip = (alpha > 0.3).then_some((top, height));
        }
        (alpha > 0.01).then_some((top, height, [ink[0], ink[1], ink[2], (f32::from(ink[3]) * alpha) as u8]))
    }

    fn wake_at(&mut self, at: f64) {
        let next = self.glides.entry(u64::MAX).or_insert(Glide {
            from: 0.0,
            to: 0.0,
            start: f64::MAX,
            seconds: 0.0,
            curve: Curve::Even,
            seen: u64::MAX,
        });
        next.start = next.start.min(at);
    }

    fn wakes_at(&self) -> Option<f64> {
        self.glides.get(&u64::MAX).map(|g| g.start).filter(|at| *at < f64::MAX)
    }

    pub(crate) fn caret_shows(&mut self) -> bool {
        let since = (self.now - self.typed).max(0.0);
        let phase = (since / 0.53) as u64;
        // After a while of nothing it stays, so nothing has to run.
        if since > 20.0 {
            return true;
        }
        self.wake_at(self.typed + (phase + 1) as f64 * 0.53 + 0.005);
        phase.is_multiple_of(2)
    }

    /// How far a field of one line has to move so that the cursor is seen.
    pub(crate) fn keep_in_view(&mut self, id: u64, caret: Rect, width: f32, focused: bool) -> f32 {
        let shift = self.shifts.entry(id).or_default();
        if !focused {
            *shift = 0.0;
        } else if caret.x - *shift > width - 2.0 {
            *shift = caret.x - width + 2.0;
        } else if caret.x < *shift {
            *shift = (caret.x - width * 0.2).max(0.0);
        }
        *shift
    }

    fn begin(&mut self, now: f64) {
        // Not `self.now`: that also moves on with every touch between frames.
        let step = if self.frame == 0 { 0.0 } else { ((now - self.before) as f32).clamp(0.0, 0.05) };
        self.before = now;
        self.now = self.now.max(now);
        self.frame += 1;
        self.again = false;
        self.glides.remove(&u64::MAX);
        for s in self.scrollers.values_mut() {
            if s.held {
                continue;
            }
            let end = s.offset.clamp(0.0, s.most);
            if let Some(goal) = s.goal {
                let goal = goal.clamp(0.0, s.most);
                s.offset += (goal - s.offset) * (1.0 - (-step * 20.0).exp());
                s.moved = now;
                if (goal - s.offset).abs() < 0.4 {
                    (s.offset, s.goal) = (goal, None);
                }
            } else if end != s.offset {
                // Beyond the end: it slows down hard and springs back.
                s.offset += s.speed * step;
                s.speed *= (-step * 24.0).exp();
                if s.speed.abs() < 60.0 {
                    s.offset += (s.offset.clamp(0.0, s.most) - s.offset) * (1.0 - (-step * 14.0).exp());
                    s.speed = 1.0;
                    if (s.offset - s.offset.clamp(0.0, s.most)).abs() < 0.5 {
                        (s.offset, s.speed) = (s.offset.clamp(0.0, s.most), 0.0);
                    }
                }
                s.moved = now;
            } else if s.speed != 0.0 {
                s.offset += s.speed * step;
                // A strong push runs on for longer than a gentle one.
                let brake = if s.speed.abs() > 5000.0 { 1.15 } else { 2.1 };
                s.speed *= (-step * brake).exp();
                s.moved = now;
                if s.speed.abs() < 24.0 {
                    s.speed = 0.0;
                }
            }
        }
        if self.frame.is_multiple_of(600) {
            let old = self.frame - 600;
            self.glides.retain(|_, g| g.seen >= old);
        }
    }
}

/// A finger on the glass, or a pressed button.
struct Grip {
    id: Option<u64>,
    start: (f32, f32),
    last: (f32, f32),
    since: f64,
    does: Does,
    /// The latest movements, to know how fast it is when it lets go.
    trail: Vec<(f64, f32, f32)>,
    finger: bool,
    count: u32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Does {
    /// Not clear yet.
    Waits,
    Scrolls {
        key: u64,
        sideways: bool,
    },
    Pulls(u64),
    /// Moves the grip beside a list, held so far below its top.
    Grips {
        key: u64,
        below: f32,
    },
    /// Selects words, or whatever the thing does with it.
    Drags,
    /// A drag along the bar beside something.
    Nothing,
}

/// Where the next frame is needed.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Next {
    Now,
    At(f64),
    Never,
}

pub struct Stage<A: App> {
    pub app: A,
    pub host: Box<dyn Host>,
    pub fonts: Fonts,
    pub memory: Memory,
    pub painter: Painter,
    screen: Option<Screen<A::Msg>>,
    asks: Vec<Ask<A::Msg>>,
    timers: Vec<(f64, A::Msg)>,
    pub size: (f32, f32),
    pub scale: f32,
    pub touch: bool,
    /// The parts at the edges that a phone covers with its own bars.
    pub safe: [f32; 4],
    dirty: bool,
    pub closed: bool,
    /// How long the last frame took to describe and to draw, in seconds.
    pub times: (f64, f64),
    mouse: Option<(f32, f32)>,
    grip: Option<Grip>,
    clicks: (f64, f32, f32, u32),
    told: Option<Typing>,
    /// What was typed in and how much room there was, when that was last put in sight.
    followed: (Option<u64>, [f32; 4], (f32, f32)),
    pub mods: Mods,
}

type Handler<M> = Rc<dyn Fn(Touch) -> Option<M>>;

impl<A: App> Stage<A> {
    pub fn new(app: A, host: Box<dyn Host>, touch: bool) -> Self {
        Stage {
            app,
            host,
            fonts: Fonts::default(),
            memory: Memory::default(),
            painter: Painter::default(),
            screen: None,
            asks: Vec::new(),
            timers: Vec::new(),
            size: (0.0, 0.0),
            scale: 1.0,
            touch,
            safe: [0.0; 4],
            dirty: true,
            closed: false,
            times: (0.0, 0.0),
            mouse: None,
            grip: None,
            clicks: (-1.0, 0.0, 0.0, 0),
            told: None,
            followed: (None, [0.0; 4], (0.0, 0.0)),
            mods: Mods::default(),
        }
    }

    pub fn resize(&mut self, width: f32, height: f32, scale: f32) {
        if (width, height) != self.size || scale != self.scale {
            (self.size, self.scale, self.dirty) = ((width, height), scale, true);
        }
    }

    /// The next frame has to be drawn, whatever it is for.
    pub fn touch_up(&mut self) {
        self.dirty = true;
    }

    fn cx<T>(&mut self, work: impl FnOnce(&mut A, &mut Cx<A::Msg>) -> T) -> T {
        let mut cx = Cx {
            memory: &mut self.memory,
            fonts: &mut self.fonts,
            size: self.size,
            scale: self.scale,
            touch: self.touch,
            safe: self.safe,
            asks: &mut self.asks,
        };
        let done = work(&mut self.app, &mut cx);
        self.dirty = true;
        self.answer();
        done
    }

    fn answer(&mut self) {
        for ask in std::mem::take(&mut self.asks) {
            match ask {
                Ask::After(seconds, msg) => self.timers.push((self.memory.now + seconds, msg)),
                Ask::Copy(clip) => self.host.copy(&clip),
                Ask::Browse(address) => {
                    self.host.browse(&address);
                }
                Ask::Title(title) => self.host.title(&title),
                Ask::Close => self.closed = true,
            }
        }
    }

    pub fn send(&mut self, msg: A::Msg) {
        self.cx(|app, cx| app.update(msg, cx));
    }

    pub fn hear(&mut self, news: A::News) {
        self.cx(|app, cx| app.hear(news, cx));
    }

    pub fn dropped(&mut self, files: Vec<std::path::PathBuf>) {
        self.cx(|app, cx| app.dropped(files, cx));
    }

    pub fn away(&mut self, away: bool) {
        self.cx(|app, cx| app.away(away, cx));
    }

    /// When the next frame is needed.
    pub fn next(&self) -> Next {
        if self.dirty || self.memory.again || self.painter.is_getting_ready() {
            return Next::Now;
        }
        let timers = self.timers.iter().map(|(at, _)| *at);
        let hold = self.grip.iter().filter(|g| g.does == Does::Waits && g.finger).map(|g| g.since + HOLD);
        match timers.chain(hold).chain(self.memory.wakes_at()).min_by(f64::total_cmp) {
            Some(at) => Next::At(at),
            None => Next::Never,
        }
    }

    /// Draws the next frame and says which parts of it are new.
    pub fn frame(&mut self, now: f64) -> Vec<Box2> {
        let back = |stage: &Self| stage.memory.back;
        self.next_frame(now, |stage, things, w, h| stage.painter.draw(things, back(stage), w, h))
    }

    /// The same for a graphics chip: finished parts and where they lie.
    pub fn frame_on(&mut self, now: f64, tiles: &mut dyn Tiles) -> Vec<Quad> {
        self.next_frame(now, |stage, things, w, h| {
            let back = stage.memory.back;
            stage.painter.plan(things, back, w, h, tiles)
        })
    }

    fn next_frame<T>(&mut self, now: f64, draw: impl FnOnce(&mut Self, &[Thing], i32, i32) -> T) -> T {
        self.memory.now = self.memory.now.max(now);
        while let Some(index) = self.timers.iter().position(|(at, _)| *at <= now) {
            let (_, msg) = self.timers.swap_remove(index);
            self.send(msg);
        }
        self.maybe_hold(now);
        self.memory.begin(now);
        self.fonts.next_turn();
        self.dirty = false;
        let mut cx = Cx {
            memory: &mut self.memory,
            fonts: &mut self.fonts,
            size: self.size,
            scale: self.scale,
            touch: self.touch,
            safe: self.safe,
            asks: &mut self.asks,
        };
        let begun = std::time::Instant::now();
        let root = self.app.view(&mut cx);
        self.answer();
        let screen = build(root, &mut self.fonts, &mut self.memory, self.size, self.scale);
        let (w, h) = ((self.size.0 * self.scale).round() as i32, (self.size.1 * self.scale).round() as i32);
        let described = begun.elapsed().as_secs_f64();
        let drawn = draw(self, &screen.things, w.max(1), h.max(1));
        self.times = (described, begun.elapsed().as_secs_f64() - described);
        let known = |id: u64| screen.hits.iter().any(|hit| hit.id == id);
        if self.memory.hover.is_some_and(|id| !known(id)) {
            self.memory.hover = None;
        }
        self.screen = Some(Screen { things: Vec::new(), ..screen });
        if self.grip.is_none()
            && let Some((x, y)) = self.mouse
        {
            self.hover(x, y);
        }
        // A phone's keyboard has come up, or something else is typed in now.
        let follow = (self.memory.focus, self.safe, self.size);
        if self.touch && self.followed != follow {
            self.followed = follow;
            if self.is_typing() {
                self.show_focus();
            }
        }
        self.tell_keyboard();
        drawn
    }

    pub fn named(&self) -> &[Named] {
        self.screen.as_ref().map_or(&[], |s| &s.named)
    }

    fn hits(&self) -> &[Hit<A::Msg>] {
        self.screen.as_ref().map_or(&[], |s| &s.hits)
    }

    /// The topmost thing here that wants to know.
    fn top(&self, x: f32, y: f32) -> Option<&Hit<A::Msg>> {
        self.hits().iter().rev().find(|hit| hit.hovers && inside(hit, x, y))
    }

    /// What a finger means. A button too small for it counts as larger, unless
    /// the finger is on another small one.
    fn meant(&self, x: f32, y: f32) -> Option<&Hit<A::Msg>> {
        let hits = self.hits();
        let on = hits.iter().rposition(|hit| hit.hovers && inside(hit, x, y));
        if on.is_some_and(|i| small(&hits[i])) {
            return on.map(|i| &hits[i]);
        }
        let far = |hit: &Hit<A::Msg>| {
            let [l, t, r, b] = hit.seen;
            ((l + r) / 2.0 - x).hypot((t + b) / 2.0 - y)
        };
        let above =
            hits.iter().skip(on.map_or(0, |i| i + 1)).filter(|hit| hit.hovers && small(hit) && reaches(hit, x, y));
        above.min_by(|a, b| far(a).total_cmp(&far(b))).or(on.map(|i| &hits[i]))
    }

    fn scroller(&self, x: f32, y: f32, sideways: bool) -> Option<u64> {
        for hit in self.hits().iter().rev().filter(|hit| inside(hit, x, y)) {
            if hit.scrolls == Some(sideways) {
                let most = self.memory.scrollers.get(&hit.id).map_or(0.0, |s| s.most);
                if !sideways || most > 0.0 {
                    return Some(hit.id);
                }
            } else if hit.click.is_none() && hit.touch.is_none() && hit.scrolls.is_none() && hit.field.is_none() {
                // Something that covers what is below.
                if hit.seen[2] - hit.seen[0] >= self.size.0 - 1.0 {
                    return None;
                }
            }
        }
        None
    }

    fn hover(&mut self, x: f32, y: f32) {
        let hover = self.top(x, y).map(|hit| hit.id);
        if hover != self.memory.hover {
            self.memory.hover = hover;
            self.memory.again = true;
        }
    }

    /// The shape the mouse pointer should have.
    pub fn pointer(&self) -> Pointer {
        let Some((x, y)) = self.mouse else { return Pointer::Arrow };
        self.top(x, y).map_or(Pointer::Arrow, |hit| hit.pointer)
    }

    fn touched(&mut self, id: u64, kind: TouchKind, x: f32, y: f32, count: u32) -> bool {
        let Some(hit) = self.hits().iter().find(|hit| hit.id == id) else { return false };
        let Some(then) = hit.touch.clone() else { return false };
        let then: Handler<A::Msg> = then;
        let finger = self.grip.as_ref().is_some_and(|g| g.finger);
        let touch = Touch { kind, x: x - hit.at[0], y: y - hit.at[1], count, shift: self.mods.shift, finger };
        if let Some(msg) = then(touch) {
            self.send(msg);
        }
        true
    }

    pub fn mouse_moved(&mut self, x: f32, y: f32) {
        self.mouse = Some((x, y));
        let Some(grip) = &mut self.grip else {
            self.hover(x, y);
            if let Some(id) = self.memory.hover {
                self.touched(id, TouchKind::Move, x, y, 0);
            }
            return;
        };
        grip.last = (x, y);
        match (grip.does, grip.id) {
            (Does::Grips { key, below }, _) => self.move_grip(key, below, y),
            (Does::Drags, Some(id)) => self.drag(id, x, y),
            _ => {}
        }
    }

    pub fn mouse_left(&mut self) {
        self.mouse = None;
        self.memory.hover = None;
        self.memory.again = true;
    }

    fn drag(&mut self, id: u64, x: f32, y: f32) {
        if let Some((pen, px, py)) = self.on_field(id, x, y) {
            pen.borrow_mut().drag(px, py);
            self.memory.typed = self.memory.now;
            self.dirty = true;
        } else {
            let count = self.grip.as_ref().map_or(1, |g| g.count);
            self.touched(id, TouchKind::Drag, x, y, count);
        }
    }

    /// The field with this name and the place in it, in physical pixels.
    fn on_field(&self, id: u64, x: f32, y: f32) -> Option<(Rc<RefCell<Pen>>, f32, f32)> {
        let hit = self.hits().iter().find(|hit| hit.id == id)?;
        let field = hit.field.as_ref()?;
        Some((field.pen.clone(), (x - hit.at[0] + field.shift) * self.scale, (y - hit.at[1]) * self.scale))
    }

    /// Counts clicks that follow each other in the same place.
    fn count(&mut self, x: f32, y: f32, now: f64) -> u32 {
        let (at, cx, cy, count) = self.clicks;
        let again = now - at < 0.4 && (x - cx).abs() < 5.0 && (y - cy).abs() < 5.0;
        let count = if again { count % 3 + 1 } else { 1 };
        self.clicks = (now, x, y, count);
        count
    }

    pub fn mouse_down(&mut self, x: f32, y: f32, now: f64) {
        self.memory.now = self.memory.now.max(now);
        self.mouse = Some((x, y));
        self.memory.menu_at = None;
        self.memory.at = (x, y);
        let count = self.count(x, y, now);
        let id = self.top(x, y).map(|hit| hit.id);
        let drags =
            id.is_some_and(|id| self.hits().iter().any(|h| h.id == id && (h.field.is_some() || h.touch.is_some())));
        let grips = self.on_grip(x, y, 14.0);
        let id = id.filter(|_| grips.is_none());
        let does = grips.unwrap_or(if drags { Does::Drags } else { Does::Waits });
        self.grip =
            Some(Grip { id, start: (x, y), last: (x, y), since: now, does, trail: Vec::new(), finger: false, count });
        self.memory.press = id;
        self.memory.by_keyboard = false;
        self.memory.again = true;
        let Some(id) = id else { return };
        self.get_ready(id);
        if self.hits().iter().any(|hit| hit.id == id && hit.focus) {
            self.memory.set_focus(Some(id));
        }
        if let Some((pen, px, py)) = self.on_field(id, x, y) {
            pen.borrow_mut().press(px, py, count, self.mods.shift);
        } else {
            self.touched(id, TouchKind::Down, x, y, count);
        }
    }

    pub fn mouse_up(&mut self, x: f32, y: f32, now: f64) {
        self.memory.now = self.memory.now.max(now);
        self.memory.press = None;
        self.memory.again = true;
        let Some(grip) = self.grip.take() else { return };
        if let Does::Grips { key, .. } = grip.does {
            return self.let_go_of_grip(key);
        }
        let Some(id) = grip.id else { return };
        self.touched(id, TouchKind::Up, x, y, grip.count);
        if (x - grip.start.0).abs() < 4.0 && (y - grip.start.1).abs() < 4.0 {
            self.touched(id, TouchKind::Tap, x, y, grip.count);
        }
        let click = self.hits().iter().find(|hit| hit.id == id && inside(hit, x, y)).and_then(|hit| hit.click.clone());
        if let Some(msg) = click {
            self.send(msg);
        }
    }

    pub fn mouse_menu(&mut self, x: f32, y: f32) {
        let menu = self.hits().iter().rev().filter(|hit| inside(hit, x, y)).find_map(|hit| hit.menu.clone());
        self.mouse = Some((x, y));
        self.memory.at = (x, y);
        if let Some(msg) = menu {
            self.send(msg);
        } else if self.top(x, y).is_some_and(|hit| hit.field.is_some()) {
            self.memory.menu_at = Some((x, y));
            self.dirty = true;
        }
    }

    /// A wheel moves in steps, a touch pad smoothly.
    pub fn wheel(&mut self, dx: f32, dy: f32, smooth: bool, now: f64) {
        self.memory.now = self.memory.now.max(now);
        let Some((x, y)) = self.mouse else { return };
        let sideways = dx.abs() > dy.abs() || self.mods.shift;
        let by = if dx.abs() > dy.abs() { dx } else { dy };
        let Some(key) = self.scroller(x, y, sideways).or_else(|| self.scroller(x, y, false)) else { return };
        let Some(s) = self.memory.scrollers.get_mut(&key) else { return };
        s.speed = 0.0;
        s.moved = now;
        if smooth {
            s.offset = (s.offset - by).clamp(0.0, s.most);
            s.goal = None;
        } else {
            s.goal = Some((s.goal.unwrap_or(s.offset) - by).clamp(0.0, s.most));
        }
        self.memory.again = true;
        self.memory.menu_at = None;
    }

    pub fn finger_down(&mut self, x: f32, y: f32, now: f64) {
        self.memory.now = self.memory.now.max(now);
        self.mouse = None;
        self.memory.menu_at = None;
        self.memory.at = (x, y);
        let count = self.count(x, y, now);
        let id = self.meant(x, y).map(|hit| hit.id);
        // A finger on something that still moves only stops it.
        let mut does = Does::Waits;
        for sideways in [false, true] {
            if let Some(key) = self.scroller(x, y, sideways)
                && let Some(s) = self.memory.scrollers.get_mut(&key)
                && (s.speed.abs() > 40.0 || s.goal.is_some())
            {
                s.carry = (s.speed, now);
                (s.speed, s.goal) = (0.0, None);
                does = Does::Scrolls { key, sideways };
                s.held = true;
            }
        }
        if let Some(grips) = self.on_grip(x, y, 34.0) {
            does = grips;
        }
        self.memory.press = id.filter(|_| does == Does::Waits);
        self.memory.by_keyboard = false;
        self.grip = Some(Grip {
            id,
            start: (x, y),
            last: (x, y),
            since: now,
            does,
            trail: vec![(now, x, y)],
            finger: true,
            count,
        });
        self.memory.again = true;
        if let Some(id) = id.filter(|_| does == Does::Waits) {
            self.get_ready(id);
        }
    }

    /// Whether the grip of a list is here, and takes hold of it.
    fn on_grip(&mut self, x: f32, y: f32, reach: f32) -> Option<Does> {
        let key = self.scroller(x, y, false)?;
        let at = self.hits().iter().find(|hit| hit.id == key)?.at;
        let s = self.memory.scrollers.get_mut(&key)?;
        let (top, height) = s.grip?;
        let below = y - at[1] - top;
        if x < at[2] - reach || below < -14.0 || below > height + 14.0 {
            return None;
        }
        (s.gripped, s.held, s.speed, s.goal) = (true, true, 0.0, None);
        Some(Does::Grips { key, below })
    }

    fn move_grip(&mut self, key: u64, below: f32, y: f32) {
        let Some(top) = self.hits().iter().find(|hit| hit.id == key).map(|hit| hit.at[1]) else { return };
        let now = self.memory.now;
        if let Some(s) = self.memory.scrollers.get_mut(&key)
            && let Some((_, height)) = s.grip
        {
            let part = (y - below - top - 4.0) / (s.view - 8.0 - height).max(1.0);
            s.offset = part.clamp(0.0, 1.0) * s.most;
            s.moved = now;
        }
        self.memory.again = true;
    }

    fn let_go_of_grip(&mut self, key: u64) {
        let now = self.memory.now;
        if let Some(s) = self.memory.scrollers.get_mut(&key) {
            (s.gripped, s.held, s.moved) = (false, false, now);
        }
        self.memory.again = true;
    }

    fn get_ready(&mut self, id: u64) {
        let press = self.hits().iter().find(|hit| hit.id == id).and_then(|hit| hit.press.clone());
        if let Some(msg) = press {
            self.send(msg);
        }
    }

    fn maybe_hold(&mut self, now: f64) {
        let Some(grip) = &mut self.grip else { return };
        if !grip.finger || grip.does != Does::Waits || now - grip.since < HOLD {
            return;
        }
        let (id, (x, y)) = (grip.id, grip.last);
        grip.does = Does::Drags;
        self.memory.press = None;
        let Some(id) = id else { return };
        if let Some((pen, px, py)) = self.on_field(id, x, y) {
            self.memory.set_focus(Some(id));
            pen.borrow_mut().press(px, py, 2, false);
            self.memory.menu_at = Some((x, y));
            self.dirty = true;
        } else if let Some(msg) = self.hits().iter().find(|hit| hit.id == id).and_then(|hit| hit.hold.clone()) {
            self.send(msg);
            if let Some(grip) = &mut self.grip {
                grip.does = Does::Nothing;
            }
        } else {
            self.touched(id, TouchKind::Hold, x, y, 1);
        }
    }

    pub fn finger_moved(&mut self, x: f32, y: f32, now: f64) {
        self.memory.now = self.memory.now.max(now);
        self.maybe_hold(now);
        let Some(grip) = &mut self.grip else { return };
        let (dx, dy) = (x - grip.last.0, y - grip.last.1);
        let (far_x, far_y) = (x - grip.start.0, y - grip.start.1);
        grip.trail.push((now, x, y));
        grip.trail.retain(|(at, ..)| now - at < 0.1);
        let (id, start) = (grip.id, grip.start);
        if grip.does == Does::Waits {
            if far_x.abs() < 8.0 && far_y.abs() < 8.0 {
                return;
            }
            self.memory.press = None;
            let sideways = far_x.abs() > far_y.abs();
            let pulls =
                sideways && id.is_some_and(|id| self.hits().iter().any(|hit| hit.id == id && hit.pulls.is_some()));
            let does = if pulls {
                Does::Pulls(id.unwrap_or_default())
            } else if let Some(key) = self.scroller(start.0, start.1, sideways) {
                Does::Scrolls { key, sideways }
            } else {
                Does::Nothing
            };
            if let Some(grip) = &mut self.grip {
                (grip.does, grip.last) = (does, (x, y));
            }
            if let Does::Scrolls { key, .. } = does
                && let Some(s) = self.memory.scrollers.get_mut(&key)
            {
                (s.held, s.goal, s.speed) = (true, None, 0.0);
            }
            self.memory.again = true;
            return;
        }
        grip.last = (x, y);
        match grip.does {
            Does::Scrolls { key, sideways } => {
                if let Some(s) = self.memory.scrollers.get_mut(&key) {
                    let by = if sideways { dx } else { dy };
                    // Beyond the end it follows only half as far.
                    let beyond = s.offset < 0.0 || s.offset > s.most;
                    s.offset -= if beyond { by * 0.45 } else { by };
                    s.moved = now;
                    if sideways {
                        s.offset = s.offset.clamp(0.0, s.most);
                    }
                }
                self.memory.again = true;
            }
            Does::Grips { key, below } => self.move_grip(key, below, y),
            Does::Pulls(id) => {
                let allowed = self.pull_of(id, far_x).is_some();
                let start = if far_x > 0.0 { 8.0 } else { -8.0 };
                let by = if allowed { far_x - start } else { (far_x - start) * 0.12 };
                self.memory.pull = Some((id, by));
                self.memory.again = true;
            }
            Does::Drags => {
                if let Some(id) = id {
                    self.drag(id, x, y);
                }
            }
            Does::Waits | Does::Nothing => {}
        }
    }

    fn pull_of(&self, id: u64, by: f32) -> Option<Pull<A::Msg>> {
        let (right, left) = self.hits().iter().find(|hit| hit.id == id)?.pulls.as_ref()?;
        if by > 0.0 { right.clone() } else { left.clone() }
    }

    pub fn finger_up(&mut self, x: f32, y: f32, now: f64) {
        self.memory.now = self.memory.now.max(now);
        self.memory.press = None;
        self.memory.again = true;
        let Some(grip) = self.grip.take() else { return };
        let speed = |get: fn(&(f64, f32, f32)) -> f32| {
            let trail: Vec<_> = grip.trail.iter().filter(|(at, ..)| now - at < 0.1).collect();
            match (trail.first(), trail.last()) {
                (Some(a), Some(b)) if b.0 - a.0 > 0.008 => (get(b) - get(a)) / (b.0 - a.0) as f32,
                _ => 0.0,
            }
        };
        match grip.does {
            Does::Scrolls { key, sideways } => {
                let speed = if sideways { speed(|t| t.1) } else { speed(|t| t.2) };
                if let Some(s) = self.memory.scrollers.get_mut(&key) {
                    s.held = false;
                    let mut speed = if speed.abs() > 60.0 { -speed * 1.05 } else { 0.0 };
                    // Pushed again while it still ran: each push adds to the
                    // ones before, so a long list is crossed in a few flicks.
                    let (carry, since) = s.carry;
                    if now - since < 0.45 && carry * speed > 0.0 && speed.abs() > 500.0 {
                        speed = speed * 1.25 + carry;
                    }
                    s.carry = (0.0, 0.0);
                    s.speed = speed.clamp(-45_000.0, 45_000.0);
                    if s.offset < 0.0 || s.offset > s.most {
                        s.speed = 1.0;
                    }
                }
            }
            Does::Grips { key, .. } => self.let_go_of_grip(key),
            Does::Pulls(id) => {
                self.memory.pull = None;
                let far = x - grip.start.0;
                let width = self.hits().iter().find(|hit| hit.id == id).map_or(300.0, |h| h.at[2] - h.at[0]);
                let quick = speed(|t| t.1);
                let enough = far.abs() > width * 0.4 || (quick.abs() > 700.0 && quick * far > 0.0 && far.abs() > 40.0);
                if enough && let Some(pull) = self.pull_of(id, far) {
                    self.memory.forget(key_of((id, "pull")));
                    self.send(pull.then);
                }
            }
            Does::Waits => {
                let Some(id) = grip.id else { return };
                if let Some((pen, px, py)) = self.on_field(id, x, y) {
                    pen.borrow_mut().press(px, py, grip.count, false);
                    self.memory.set_focus(Some(id));
                    // Shows the keyboard again when it was put away.
                    self.told = None;
                    return;
                }
                if self.touched(id, TouchKind::Tap, x, y, grip.count) {
                    return;
                }
                let hit = self
                    .hits()
                    .iter()
                    .find(|hit| hit.id == id && (inside(hit, x, y) || (small(hit) && reaches(hit, x, y))));
                let click = hit.and_then(|hit| hit.click.clone());
                if let Some(msg) = click {
                    self.send(msg);
                }
            }
            Does::Drags => {
                if let Some(id) = grip.id {
                    self.touched(id, TouchKind::Up, x, y, grip.count);
                }
            }
            Does::Nothing => {}
        }
    }

    pub fn finger_lost(&mut self) {
        match self.grip.take().map(|g| g.does) {
            Some(Does::Scrolls { key, .. }) => {
                if let Some(s) = self.memory.scrollers.get_mut(&key) {
                    (s.held, s.speed) = (false, 1.0);
                }
            }
            Some(Does::Grips { key, .. }) => self.let_go_of_grip(key),
            _ => {}
        }
        (self.memory.pull, self.memory.press, self.memory.again) = (None, None, true);
    }

    fn focused(&self) -> Option<&Hit<A::Msg>> {
        let id = self.memory.focus?;
        self.hits().iter().find(|hit| hit.id == id)
    }

    fn focused_field(&self) -> Option<(&HitField<A::Msg>, &Hit<A::Msg>)> {
        let hit = self.focused()?;
        Some((hit.field.as_ref()?, hit))
    }

    /// `text` is what the key would write.
    pub fn key(&mut self, key: &Key, mods: Mods, text: Option<&str>, now: f64) {
        self.memory.now = self.memory.now.max(now);
        self.mods = mods;
        self.memory.menu_at = None;
        let typing = self.focused_field().is_some();
        if self.cx(|app, cx| app.key(key, mods, typing, cx)) {
            return;
        }
        if *key == Key::Tab && !mods.ctrl && !mods.alt {
            return self.next_focus(mods.shift);
        }
        if typing {
            let writes = matches!(key, Key::Char(_)) && (!mods.ctrl || mods.alt);
            return match text.filter(|t| writes && !t.chars().any(char::is_control)) {
                Some(text) => self.typed(text, now),
                None => self.edit(key, mods),
            };
        }
        if (matches!(key, Key::Enter) || *key == Key::Char(" ".into()))
            && let Some(msg) = self.focused().filter(|_| self.memory.by_keyboard).and_then(|hit| hit.click.clone())
        {
            return self.send(msg);
        }
        let Some((x, y)) = self.mouse.or(Some((self.size.0 / 2.0, self.size.1 / 2.0))) else { return };
        let page = match key {
            Key::PageDown => 0.9,
            Key::Char(space) if space == " " => {
                if mods.shift {
                    -0.9
                } else {
                    0.9
                }
            }
            Key::PageUp => -0.9,
            Key::Home => -1e6,
            Key::End => 1e6,
            _ => return,
        };
        if let Some(id) = self.scroller(x, y, false)
            && let Some(s) = self.memory.scrollers.get_mut(&id)
        {
            s.goal = Some((s.goal.unwrap_or(s.offset) + page * s.view).clamp(0.0, s.most));
            self.memory.again = true;
        }
    }

    fn next_focus(&mut self, back: bool) {
        let hits = self.hits();
        // What a sheet covers can't be reached.
        let width = self.size.0 - 1.0;
        let from = hits.iter().rposition(|h| {
            h.click.is_none()
                && !h.focus
                && h.scrolls.is_none()
                && h.touch.is_none()
                && h.menu.is_none()
                && h.hovers
                && h.seen[2] - h.seen[0] >= width
        });
        let ids: Vec<u64> = hits[from.unwrap_or(0)..].iter().filter(|h| h.focus).map(|h| h.id).collect();
        if ids.is_empty() {
            return;
        }
        let now = self.memory.focus.and_then(|id| ids.iter().position(|i| *i == id));
        let next = match (now, back) {
            (None, false) => 0,
            (None, true) => ids.len() - 1,
            (Some(i), false) => (i + 1) % ids.len(),
            (Some(i), true) => (i + ids.len() - 1) % ids.len(),
        };
        self.memory.set_focus(Some(ids[next]));
        self.memory.by_keyboard = true;
        if let Some((field, _)) = self.focused_field()
            && field.one_line
        {
            field.pen.borrow_mut().select_all();
        }
        self.show_focus();
    }

    /// Scrolls so that what has the keyboard can be seen.
    fn show_focus(&mut self) {
        let Some(hit) = self.focused() else { return };
        let (at, Some(key)) = (hit.at, hit.inside) else { return };
        let Some(outer) = self.hits().iter().find(|h| h.id == key).map(|h| h.at) else { return };
        let (mut top, mut bottom) = (at[1], at[3]);
        if let Some((field, _)) = self.focused_field()
            && !field.one_line
        {
            let caret = field.pen.borrow().caret();
            top = at[1] + caret.y / self.scale;
            bottom = top + caret.h / self.scale;
        }
        let Some(s) = self.memory.scrollers.get_mut(&key) else { return };
        let offset = s.goal.unwrap_or(s.offset);
        let gone = offset - s.offset;
        let (above, below) = (top - gone - outer[1] - 16.0, bottom - gone - outer[3] + 24.0);
        if above < 0.0 {
            s.goal = Some((offset + above).max(0.0));
        } else if below > 0.0 {
            // The new height isn't known yet when a line was just added.
            s.most = s.most.max(offset + below);
            s.goal = Some(offset + below);
        }
        self.memory.again = true;
    }

    fn edit(&mut self, key: &Key, mods: Mods) {
        let Some((field, hit)) = self.focused_field() else { return };
        let (pen, one_line) = (field.pen.clone(), field.one_line);
        let (changed, entered) = (field.changed.clone(), field.entered.clone());
        let view = (hit.seen[3] - hit.seen[1]).max(100.0) * self.scale;
        let before = pen.borrow().version();
        {
            let mut pen = pen.borrow_mut();
            let word = mods.ctrl || (cfg!(target_vendor = "apple") && mods.alt);
            match key {
                Key::Enter if one_line => {
                    drop(pen);
                    if let Some(msg) = entered {
                        self.send(msg);
                    }
                    return;
                }
                Key::Enter => pen.enter(),
                Key::Backspace => pen.backspace(word),
                Key::Delete => pen.delete(word),
                Key::Left => pen.step(if word { Move::WordLeft } else { Move::Left }, mods.shift),
                Key::Right => pen.step(if word { Move::WordRight } else { Move::Right }, mods.shift),
                Key::Up => pen.step(Move::Up, mods.shift),
                Key::Down => pen.step(Move::Down, mods.shift),
                Key::Home => pen.step(if mods.ctrl { Move::Start } else { Move::LineStart }, mods.shift),
                Key::End => pen.step(if mods.ctrl { Move::End } else { Move::LineEnd }, mods.shift),
                Key::PageUp => pen.step(Move::PageUp(view), mods.shift),
                Key::PageDown => pen.step(Move::PageDown(view), mods.shift),
                Key::Escape => {
                    drop(pen);
                    self.memory.set_focus(None);
                    return;
                }
                Key::Char(c) if mods.ctrl && !mods.alt => match c.as_str() {
                    "a" => pen.select_all(),
                    "c" => {
                        if let Some(clip) = pen.copy() {
                            self.host.copy(&clip);
                        }
                    }
                    "x" => {
                        if let Some(clip) = pen.cut() {
                            self.host.copy(&clip);
                        }
                    }
                    "v" => {
                        if let Some(clip) = self.host.paste() {
                            pen.paste(&clip);
                        }
                    }
                    "z" if mods.shift => pen.redo(),
                    "z" => pen.undo(),
                    "y" => pen.redo(),
                    "b" => pen.toggle(Mark::Bold),
                    "i" => pen.toggle(Mark::Italic),
                    "u" => pen.toggle(Mark::Underline),
                    _ => return,
                },
                _ => return,
            }
        }
        self.after_edit(&pen, before, changed);
    }

    fn after_edit(&mut self, pen: &Rc<RefCell<Pen>>, before: u64, changed: Option<A::Msg>) {
        self.memory.typed = self.memory.now;
        self.dirty = true;
        // Laid out right away, so the cursor's new place is known.
        let hits = self.screen.as_ref().map_or(&[][..], |s| &s.hits);
        let field = self.memory.focus.and_then(|id| hits.iter().find(|h| h.id == id)?.field.as_ref());
        if let Some(field) = field {
            let Fonts { fonts, layouts, .. } = &mut self.fonts;
            pen.borrow_mut().lay_out(&mut denlomail_pen::Fonts { fonts, layouts }, &field.look, field.width);
        }
        self.show_focus();
        if pen.borrow().version() != before
            && let Some(msg) = changed
        {
            self.send(msg);
        }
    }

    /// Does something to the focused field, such as pasting.
    pub fn with_field(&mut self, work: impl FnOnce(&mut Pen, &mut dyn Host)) {
        let Some((field, _)) = self.focused_field() else { return };
        let (pen, changed) = (field.pen.clone(), field.changed.clone());
        let before = pen.borrow().version();
        work(&mut pen.borrow_mut(), &mut *self.host);
        self.after_edit(&pen, before, changed);
    }

    pub fn typed(&mut self, text: &str, now: f64) {
        self.memory.now = self.memory.now.max(now);
        self.with_field(|pen, _| pen.type_text(text));
    }

    pub fn composing(&mut self, text: &str, cursor: Option<(usize, usize)>) {
        self.with_field(|pen, _| pen.compose(text, cursor));
    }

    /// A phone's keyboard changed the paragraph it works on.
    pub fn keyboard_says(&mut self, field: u64, text: &str, start: usize, end: usize, part: Option<(usize, usize)>) {
        if self.memory.focus != Some(field) {
            return;
        }
        let entered = self.focused_field().filter(|(f, _)| f.one_line).and_then(|(f, _)| f.entered.clone());
        if text.contains('\n')
            && let Some(msg) = entered
        {
            return self.send(msg);
        }
        self.with_field(|pen, _| pen.replace_paragraph(text, start, end, part));
        if let (Some(told), Some((field, _))) = (
            &mut self.told,
            self.screen
                .as_ref()
                .and_then(|s| s.hits.iter().find(|h| h.id == field).and_then(|h| h.field.as_ref().map(|f| (f, h)))),
        ) {
            // It knows this already, so it isn't told again.
            (told.text, told.start, told.end) = field.pen.borrow().paragraph();
            if told.text != text {
                told.text.push('\u{0}');
            }
        }
    }

    fn tell_keyboard(&mut self) {
        if !self.touch {
            return;
        }
        let typing = self.focused_field().map(|(field, hit)| {
            let (text, start, end) = field.pen.borrow().paragraph();
            let kind = self.memory.keyboards(hit.id);
            Typing { field: hit.id, text, start, end, one_line: field.one_line, kind }
        });
        if typing != self.told {
            self.host.keyboard(typing.as_ref());
            self.told = typing;
        }
    }

    /// Where the cursor is on the screen, for the windows of input methods.
    pub fn caret(&self) -> Option<[f32; 4]> {
        let (field, hit) = self.focused_field()?;
        let caret = field.pen.borrow().caret();
        let x = hit.at[0] + caret.x / self.scale - field.shift;
        let y = hit.at[1] + caret.y / self.scale;
        Some([x, y, caret.w.max(1.0) / self.scale, caret.h / self.scale])
    }

    pub fn is_typing(&self) -> bool {
        self.focused_field().is_some()
    }

    /// For screen readers: what a click on this would do.
    pub fn click(&mut self, id: u64) {
        let Some(hit) = self.hits().iter().find(|hit| hit.id == id) else { return };
        let click = hit.click.clone();
        if hit.focus {
            self.memory.set_focus(Some(id));
        }
        if let Some(msg) = click {
            self.send(msg);
        }
        self.dirty = true;
    }
}

/// How long a finger rests before that means something else than a tap.
const HOLD: f64 = 0.42;

/// As large as the tip of a finger.
const FINGER: f32 = 48.0;

/// Whether this is a button that is hard to hit with a finger.
fn small<M>(hit: &Hit<M>) -> bool {
    let [l, t, r, b] = hit.at;
    hit.click.is_some() && hit.field.is_none() && (r - l < FINGER || b - t < FINGER)
}

/// Whether the finger is on it, taken as at least as large as a finger.
fn reaches<M>(hit: &Hit<M>, x: f32, y: f32) -> bool {
    let [l, t, r, b] = hit.seen;
    let (more_x, more_y) = (((FINGER - (r - l)) / 2.0).max(0.0), ((FINGER - (b - t)) / 2.0).max(0.0));
    r > l && b > t && x >= l - more_x && x < r + more_x && y >= t - more_y && y < b + more_y
}

fn inside<M>(hit: &Hit<M>, x: f32, y: f32) -> bool {
    x >= hit.seen[0] && y >= hit.seen[1] && x < hit.seen[2] && y < hit.seen[3]
}

thread_local! {
    static KINDS: RefCell<HashMap<u64, Keyboard>> = RefCell::default();
}

impl Memory {
    /// Says which kind of keyboard a phone should show for a field.
    pub fn set_keyboard(&mut self, field: u64, kind: Keyboard) {
        KINDS.with_borrow_mut(|kinds| kinds.insert(field, kind));
    }

    fn keyboards(&self, field: u64) -> Keyboard {
        KINDS.with_borrow(|kinds| kinds.get(&field).copied().unwrap_or_default())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::node::{Len, column, row, scroll, stack, words};
    use crate::text::Type;

    /// A list of forty lines, and what was clicked in it.
    struct Lines(Vec<usize>);

    struct Nobody;

    impl Host for Nobody {
        fn copy(&mut self, _clip: &Clip) {}

        fn paste(&mut self) -> Option<Clip> {
            None
        }

        fn browse(&mut self, _address: &str) -> bool {
            false
        }
    }

    impl App for Lines {
        type Msg = usize;
        type News = ();

        fn view(&mut self, _cx: &mut Cx<usize>) -> El<usize> {
            let line = |i: usize| {
                let text = words(format!("Line {i}"), Type::new(14.0, 400.0, [0, 0, 0, 255]));
                let pull = Pull { icon: crate::icons::ARCHIVE, back: [0; 4], ink: [0; 4], then: 100 + i };
                row().wide().h(50.0).with(text).on_click(i).on_pull(Some(pull), None)
            };
            let all = column().wide().with_all((0..40).map(line));
            stack().width(Len::Fill(1.0)).tall().with(scroll(7, [255; 4], all))
        }

        fn update(&mut self, msg: usize, _cx: &mut Cx<usize>) {
            self.0.push(msg);
        }

        fn hear(&mut self, _news: (), _cx: &mut Cx<usize>) {}

        fn key(&mut self, _key: &Key, _mods: Mods, _typing: bool, _cx: &mut Cx<usize>) -> bool {
            false
        }
    }

    fn stage() -> Stage<Lines> {
        let mut stage = Stage::new(Lines(Vec::new()), Box::new(Nobody), true);
        stage.resize(300.0, 500.0, 1.0);
        stage.frame(0.0);
        stage
    }

    /// Frames until nothing moves any more. Returns when that was.
    fn settle(stage: &mut Stage<Lines>, mut now: f64) -> f64 {
        for _ in 0..2000 {
            now += 0.008;
            stage.frame(now);
            if stage.next() != Next::Now {
                return now;
            }
        }
        panic!("it never comes to rest");
    }

    fn push(stage: &mut Stage<Lines>, from: (f32, f32), step: (f32, f32), steps: u32, start: f64) -> f64 {
        stage.finger_down(from.0, from.1, start);
        for i in 1..=steps {
            let now = start + 0.008 * f64::from(i);
            stage.finger_moved(from.0 + step.0 * i as f32, from.1 + step.1 * i as f32, now);
            stage.frame(now);
        }
        let end = start + 0.008 * f64::from(steps) + 0.001;
        stage.finger_up(from.0 + step.0 * steps as f32, from.1 + step.1 * steps as f32, end);
        end
    }

    #[test]
    fn a_push_glides_on_and_comes_to_rest() {
        let mut stage = stage();
        let end = push(&mut stage, (100.0, 400.0), (0.0, -20.0), 10, 1.0);
        let (let_go, _) = stage.memory.scroll_of(7);
        assert!((150.0..=200.0).contains(&let_go), "{let_go}");
        settle(&mut stage, end);
        let (rest, _) = stage.memory.scroll_of(7);
        assert!(rest > let_go + 300.0, "from {let_go} to {rest}");
        assert!(stage.app.0.is_empty(), "nothing was clicked");
    }

    #[test]
    fn quick_pushes_add_up() {
        let far = |pushes: u32| {
            let mut stage = Stage::new(Lines(Vec::new()), Box::new(Nobody), true);
            stage.resize(300.0, 500.0, 1.0);
            stage.frame(0.0);
            let mut now = 1.0;
            for _ in 0..pushes {
                now = push(&mut stage, (100.0, 300.0), (0.0, -6.0), 6, now) + 0.05;
                stage.frame(now);
            }
            stage.memory.speed_of(7)
        };
        assert!(far(3) > 2.6 * far(1), "{} and {}", far(1), far(3));
    }

    #[test]
    fn the_grip_leads_from_top_to_end() {
        let mut stage = stage();
        let end = push(&mut stage, (100.0, 400.0), (0.0, -20.0), 10, 1.0);
        let now = settle(&mut stage, end);
        let (top, height) = stage.memory.grip_of(7).expect("the grip is there after moving");
        stage.finger_down(290.0, top + height / 2.0, now);
        assert!(stage.memory.gripped(7).is_some());
        stage.finger_moved(290.0, 499.0, now + 0.01);
        stage.frame(now + 0.02);
        assert_eq!(stage.memory.scroll_of(7).0, 1500.0);
        stage.finger_moved(290.0, 1.0, now + 0.03);
        stage.finger_up(290.0, 1.0, now + 0.04);
        stage.frame(now + 0.05);
        assert_eq!(stage.memory.scroll_of(7).0, 0.0);
        assert!(stage.memory.gripped(7).is_none() && stage.app.0.is_empty());
    }

    #[test]
    fn beyond_the_end_it_springs_back() {
        let mut stage = stage();
        let end = push(&mut stage, (100.0, 100.0), (0.0, 20.0), 12, 1.0);
        assert!(stage.memory.pulled_down(7) > 40.0);
        settle(&mut stage, end);
        assert_eq!(stage.memory.scroll_of(7).0, 0.0);
        let end = push(&mut stage, (100.0, 450.0), (0.0, -40.0), 10, 5.0);
        let end = settle(&mut stage, end);
        push(&mut stage, (100.0, 450.0), (0.0, -40.0), 10, end);
        settle(&mut stage, end + 0.1);
        assert_eq!(stage.memory.scroll_of(7).0, 1500.0);
    }

    #[test]
    fn a_wheel_glides_to_its_goal() {
        let mut stage = stage();
        stage.mouse_moved(100.0, 100.0);
        stage.wheel(0.0, -144.0, false, 1.0);
        settle(&mut stage, 1.0);
        assert_eq!(stage.memory.scroll_of(7).0, 144.0);
    }

    #[test]
    fn taps_click_and_pulls_do_what_lies_below() {
        let mut stage = stage();
        stage.finger_down(100.0, 120.0, 1.0);
        stage.finger_up(101.0, 121.0, 1.05);
        assert_eq!(stage.app.0, [2]);
        let end = push(&mut stage, (50.0, 20.0), (20.0, 0.0), 10, 2.0);
        settle(&mut stage, end);
        assert_eq!(stage.app.0, [2, 100]);
        // A short pull does nothing and goes back.
        let end = push(&mut stage, (50.0, 70.0), (2.0, 0.0), 10, 4.0);
        settle(&mut stage, end);
        assert_eq!(stage.app.0, [2, 100]);
    }

    #[test]
    fn what_scrolls_looks_the_same_as_drawn_afresh() {
        let mut stage = stage();
        push(&mut stage, (100.0, 400.0), (0.0, -13.0), 11, 1.0);
        let now = settle(&mut stage, 1.2);
        let moved = stage.painter.pixels.clone();
        stage.painter = Painter::default();
        stage.touch_up();
        stage.frame(now + 2.0);
        assert!(moved == stage.painter.pixels);
    }

    /// A graphics chip made of plain memory.
    #[derive(Default)]
    struct Memo(HashMap<u64, (i32, Vec<u8>)>);

    impl Tiles for Memo {
        fn has(&mut self, print: u64) -> bool {
            self.0.contains_key(&print)
        }

        fn put(&mut self, print: u64, width: i32, _height: i32, pixels: &[u8]) {
            self.0.insert(print, (width, pixels.to_vec()));
        }
    }

    impl Memo {
        fn show(&self, quads: &[Quad], width: i32, height: i32) -> Vec<u8> {
            let mut out = vec![0u8; (width * height * 4) as usize];
            for quad in quads {
                let (wide, pixels) = &self.0[&quad.print];
                for y in 0..quad.from.height() {
                    for x in 0..quad.from.width() {
                        let from = (((quad.from.t + y) * wide + quad.from.l + x) * 4) as usize;
                        let to = (((quad.y + y) * width + quad.x + x) * 4) as usize;
                        let rest = 255 - u32::from(pixels[from + 3]);
                        for i in 0..4 {
                            let below = (u32::from(out[to + i]) * rest + 127) / 255;
                            out[to + i] = (u32::from(pixels[from + i]) + below).min(255) as u8;
                        }
                    }
                }
            }
            out
        }
    }

    #[test]
    fn the_chip_shows_the_same_as_the_processor() {
        let (mut plain, mut chip) = (stage(), stage());
        let mut memo = Memo::default();
        let mut now = 1.0;
        for stage in [&mut plain, &mut chip] {
            stage.finger_down(100.0, 400.0, now);
        }
        for i in 1..90 {
            now += 0.008;
            for stage in [&mut plain, &mut chip] {
                match i {
                    ..=8 => stage.finger_moved(100.0, 400.0 - 23.0 * i as f32, now),
                    9 => stage.finger_up(100.0, 216.0, now),
                    _ => {}
                }
            }
            plain.frame(now);
            let quads = chip.frame_on(now, &mut memo);
            let shown = memo.show(&quads, 300, 500);
            let far = shown.iter().zip(&plain.painter.pixels).map(|(a, b)| a.abs_diff(*b)).max();
            assert!(far <= Some(2), "frame {i} differs by {far:?}");
        }
        assert!(plain.memory.scroll_of(7).0 > 400.0);
    }

    /// The list with a side bar above it that scrolls too, and shade between.
    struct Covered(Lines);

    impl App for Covered {
        type Msg = usize;
        type News = ();

        fn view(&mut self, cx: &mut Cx<usize>) -> El<usize> {
            let inside = column().wide().h(700.0).with(words("Side", Type::new(14.0, 400.0, [255; 4])));
            let side =
                column().w(200.0).tall().pad(10.0).fill([40, 30, 60, 255]).with(stack().wide().h(60.0)).with(scroll(
                    8,
                    [40, 30, 60, 255],
                    inside,
                ));
            let shade = stack().wide().tall().fill([0, 0, 0, 120]);
            stack().wide().tall().with(self.0.view(cx)).with(shade).with(side)
        }

        fn update(&mut self, _msg: usize, _cx: &mut Cx<usize>) {}

        fn hear(&mut self, _news: (), _cx: &mut Cx<usize>) {}

        fn key(&mut self, _key: &Key, _mods: Mods, _typing: bool, _cx: &mut Cx<usize>) -> bool {
            false
        }
    }

    #[test]
    fn what_lies_above_a_list_is_shown_on_the_chip_too() {
        let new = || {
            let mut stage = Stage::new(Covered(Lines(Vec::new())), Box::new(Nobody), true);
            stage.resize(300.0, 900.0, 1.0);
            stage
        };
        let (mut plain, mut chip, mut memo) = (new(), new(), Memo::default());
        plain.frame(1.0);
        let quads = chip.frame_on(1.0, &mut memo);
        let shown = memo.show(&quads, 300, 900);
        let far = shown.iter().zip(&plain.painter.pixels).map(|(a, b)| a.abs_diff(*b)).max();
        assert!(far <= Some(2), "it differs by {far:?}");
    }
}
