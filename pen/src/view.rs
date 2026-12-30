//! Where everything is: layout, what to draw, and moving by where things look.

use std::borrow::Cow;
use std::ops::Range;

use parley::layout::{Affinity, Cursor};
use parley::style::{FontFamily, FontStyle, FontWeight, LineHeight, OverflowWrap, StyleProperty};
use parley::{Alignment, AlignmentOptions, Layout, Selection};
use unicode_segmentation::UnicodeSegmentation;

use crate::doc::{Body, next_grapheme, next_word, previous_grapheme, previous_word, snap, word_around};
use crate::{
    Brush, Colour, Fonts, Kind, Look, Marker, Mode, Move, Pen, Pos, Rect, Scene, SceneBlock, ScenePicture, Size,
};

const DOT: char = '•';

/// What layout found out about one block.
pub(crate) struct Cache {
    layout: Layout<Brush>,
    /// Where the text starts, past a list marker or quote bar.
    x: f32,
    y: f32,
    height: f32,
    number: u32,
    label: Option<Layout<Brush>>,
    /// The picture's rectangle, measured from the block.
    image: Option<Rect>,
}

fn scale_of(kind: Kind) -> f32 {
    match kind {
        Kind::Title => 1.45,
        Kind::Heading => 1.2,
        _ => 1.0,
    }
}

/// Space above a block, in text sizes.
fn gap(before: Kind, this: Kind) -> f32 {
    let list = |k| matches!(k, Kind::Bullet | Kind::Number);
    match (before, this) {
        (_, Kind::Title | Kind::Heading) => 0.8,
        (Kind::Quote, Kind::Quote) => 0.1,
        (a, b) if list(a) && list(b) => 0.15,
        (Kind::Picture, _) | (_, Kind::Picture) => 0.6,
        _ => 0.35,
    }
}

impl Pen {
    fn shape(
        &self,
        fonts: &mut Fonts,
        look: &Look,
        text: &str,
        body: &Body,
        preedit: Option<Range<usize>>,
    ) -> Layout<Brush> {
        let heading = matches!(body.kind, Kind::Title | Kind::Heading);
        let weight = if heading { look.weight.max(650.0) } else { look.weight };
        let mut b = fonts.layouts.ranged_builder(fonts.fonts, text, look.scale, true);
        b.push_default(StyleProperty::FontFamily(FontFamily::Source(Cow::Borrowed(&look.family))));
        b.push_default(StyleProperty::FontSize(look.size * scale_of(body.kind)));
        b.push_default(StyleProperty::FontWeight(FontWeight::new(weight)));
        b.push_default(StyleProperty::LineHeight(LineHeight::FontSizeRelative(look.line_height)));
        b.push_default(StyleProperty::Brush(if body.kind == Kind::Quote { look.soft } else { look.ink }));
        b.push_default(StyleProperty::OverflowWrap(OverflowWrap::Anywhere));
        if self.mode != Mode::Secret {
            // Text being composed pushes the formats after it along.
            let shift = preedit.unwrap_or(0..0);
            let place = |at: usize| if at > shift.start { at + shift.len() } else { at };
            for (range, format) in body.spans() {
                let range = place(range.start)..place(range.end);
                let s = format.style;
                if s.bold {
                    b.push(
                        StyleProperty::FontWeight(FontWeight::new((weight + 250.0).clamp(650.0, 900.0))),
                        range.clone(),
                    );
                }
                if s.italic {
                    b.push(StyleProperty::FontStyle(FontStyle::Italic), range.clone());
                }
                if format.link.is_some() {
                    b.push(StyleProperty::Brush(look.link), range.clone());
                }
                if format.colour != Colour::Default {
                    b.push(StyleProperty::Brush(format.colour.rgb()), range.clone());
                }
                if s.underline || format.link.is_some() {
                    b.push(StyleProperty::Underline(true), range.clone());
                }
                if s.strike {
                    b.push(StyleProperty::Strikethrough(true), range);
                }
            }
        }
        b.build(text)
    }

    /// What is shown for a block: dots for a secret, with any text being composed.
    fn shown<'a>(&'a self, index: usize) -> Cow<'a, str> {
        let text = &self.blocks[index].body.text;
        let mut shown = Cow::Borrowed(text.as_str());
        if let Some(p) = self.preedit.as_ref().filter(|p| p.pos.block == index) {
            shown.to_mut().insert_str(p.pos.at, &p.text);
        }
        if self.mode == Mode::Secret {
            shown = Cow::Owned(shown.graphemes(true).map(|_| DOT).collect());
        }
        shown
    }

    /// A place in the text as a place in what is shown.
    fn to_shown(&self, pos: Pos) -> usize {
        let text = &self.blocks[pos.block].body.text;
        let mut at = pos.at;
        if let Some(p) = self.preedit.as_ref().filter(|p| p.pos.block == pos.block && pos.at > p.pos.at) {
            at += p.text.len();
        }
        if self.mode != Mode::Secret {
            return at;
        }
        let mut whole = Cow::Borrowed(text.as_str());
        if let Some(p) = self.preedit.as_ref().filter(|p| p.pos.block == pos.block) {
            whole.to_mut().insert_str(p.pos.at, &p.text);
        }
        whole[..at].graphemes(true).count() * DOT.len_utf8()
    }

    fn to_text(&self, block: usize, shown: usize) -> usize {
        let text = &self.blocks[block].body.text;
        if self.mode == Mode::Secret {
            let nth = text.grapheme_indices(true).nth(shown / DOT.len_utf8());
            return nth.map_or(text.len(), |(i, _)| i);
        }
        let mut at = shown;
        if let Some(p) = self.preedit.as_ref().filter(|p| p.pos.block == block && shown > p.pos.at) {
            at = shown.saturating_sub(p.text.len()).max(p.pos.at);
        }
        snap(text, at)
    }

    pub fn lay_out(&mut self, fonts: &mut Fonts, look: &Look, width: f32) -> f32 {
        if self.setup.as_ref().is_none_or(|(l, w)| l != look || *w != width) {
            self.blocks.iter_mut().for_each(|b| b.cache = None);
            self.setup = Some((look.clone(), width));
        }
        let em = look.size * look.scale;
        let (mut y, mut number, mut before) = (0.0f32, 0, None);
        for i in 0..self.blocks.len() {
            let kind = self.blocks[i].body.kind;
            number = if kind == Kind::Number { number + 1 } else { 0 };
            if self.blocks[i].cache.as_ref().is_none_or(|c| c.number != number) {
                let cache = self.build(fonts, look, width, i, number);
                self.blocks[i].cache = Some(Box::new(cache));
            }
            if let Some(before) = before {
                y += (gap(before, kind) * em).round();
            }
            before = Some(kind);
            if let Some(cache) = &mut self.blocks[i].cache {
                cache.y = y;
                y += cache.height;
            }
        }
        y.ceil()
    }

    fn build(&self, fonts: &mut Fonts, look: &Look, width: f32, index: usize, number: u32) -> Cache {
        let body = &self.blocks[index].body;
        let em = look.size * look.scale;
        let mut cache =
            Cache { layout: Layout::default(), x: 0.0, y: 0.0, height: 0.0, number, label: None, image: None };
        if let Some(image) = &body.image {
            let own = image.width as f32 * look.scale;
            let most = match image.size {
                Size::Small => 240.0 * look.scale,
                Size::Fit => 560.0 * look.scale,
                Size::Full => f32::MAX,
            };
            let w = own.min(most).min(width).max(1.0).round();
            let h = (w * image.height as f32 / image.width as f32).clamp(1.0, 100_000.0).round();
            cache.image = Some(Rect { x: 0.0, y: 0.0, w, h });
            cache.height = h;
            return cache;
        }
        cache.x = match body.kind {
            Kind::Bullet => 1.35 * em,
            Kind::Number => 1.6 * em,
            Kind::Quote => 1.0 * em,
            _ => 0.0,
        }
        .round();
        if body.kind == Kind::Number {
            let text = format!("{number}.");
            let format = Body { kind: Kind::Quote, ..Body::default() };
            let mut label = self.shape(fonts, look, &text, &format, None);
            label.break_all_lines(None);
            cache.x = cache.x.max((label.full_width() + 0.4 * em).ceil());
            cache.label = Some(label);
        }
        let shown = self.shown(index);
        let preedit = self.preedit.as_ref().filter(|p| p.pos.block == index).map(|p| p.pos.at..p.pos.at + p.text.len());
        let mut layout = self.shape(fonts, look, &shown, body, preedit);
        let wraps = matches!(self.mode, Mode::Plain | Mode::Rich);
        let room = wraps.then(|| (width - cache.x).max(em));
        layout.break_all_lines(room);
        if wraps {
            layout.set_alignment(Alignment::Start, AlignmentOptions::default());
        }
        let line = look.size * scale_of(body.kind) * look.line_height * look.scale;
        cache.height = if shown.is_empty() { layout.height().max(line.round()) } else { layout.height() };
        cache.layout = layout;
        cache
    }

    fn cache(&self, block: usize) -> Option<&Cache> {
        self.blocks[block].cache.as_deref()
    }

    pub(crate) fn picture_rect(&self, block: usize) -> Option<Rect> {
        let cache = self.cache(block)?;
        cache.image.map(|r| Rect { y: cache.y, ..r })
    }

    /// The rectangles behind a stretch of one block, in shown places.
    fn stretch(cache: &Cache, range: Range<usize>, out: &mut Vec<Rect>) {
        if range.is_empty() {
            return;
        }
        let from = Cursor::from_byte_index(&cache.layout, range.start, Affinity::Downstream);
        let to = Cursor::from_byte_index(&cache.layout, range.end, Affinity::Upstream);
        Selection::new(from, to).geometry_with(&cache.layout, |r, _| {
            out.push(Rect {
                x: cache.x + r.x0 as f32,
                y: cache.y + r.y0 as f32,
                w: (r.x1 - r.x0) as f32,
                h: (r.y1 - r.y0) as f32,
            });
        });
    }

    fn selection_in(&self, blocks: Range<usize>, out: &mut Vec<Rect>) {
        if !self.has_selection() {
            return;
        }
        let (start, end) = self.ends();
        let stub = self.setup.as_ref().map_or(0.0, |(l, _)| l.size * l.scale * 0.3);
        for i in start.block.max(blocks.start)..(end.block + 1).min(blocks.end) {
            let Some(cache) = self.cache(i) else { continue };
            if cache.image.is_some() {
                continue;
            }
            let from = if i == start.block { start.at } else { 0 };
            let to = if i == end.block { end.at } else { self.blocks[i].body.len() };
            Self::stretch(
                cache,
                self.to_shown(Pos { block: i, at: from })..self.to_shown(Pos { block: i, at: to }),
                out,
            );
            // A little more says the line end is selected too.
            if i < end.block {
                let at = Cursor::from_byte_index(&cache.layout, cache.layout.text_len(), Affinity::Upstream);
                let r = at.geometry(&cache.layout, 0.0);
                let (x, y) = (cache.x + r.x0 as f32, cache.y + r.y0 as f32);
                out.push(Rect { x, y, w: stub, h: (r.y1 - r.y0) as f32 });
            }
        }
    }

    pub fn selection_rects(&self) -> Vec<Rect> {
        let mut out = Vec::new();
        self.selection_in(0..self.blocks.len(), &mut out);
        out
    }

    /// Empty until the text has been laid out.
    pub fn caret(&self) -> Rect {
        let block = self.head.block;
        let (Some(cache), Some((look, _))) = (self.cache(block), &self.setup) else { return Rect::default() };
        let width = (1.5 * look.scale).round().max(1.0);
        if let Some(image) = cache.image {
            let x = if self.head.at == 0 { image.x - width } else { image.x + image.w };
            return Rect { x: x.max(0.0), y: cache.y, w: width, h: image.h };
        }
        let mut at = self.to_shown(self.head);
        if let Some(p) = self.preedit.as_ref().filter(|p| p.pos == self.head) {
            let inside = p.cursor.min(p.text.len());
            at = match self.mode {
                Mode::Secret => at + p.text[..inside].graphemes(true).count() * DOT.len_utf8(),
                _ => at + inside,
            };
        }
        let affinity = if self.upstream { Affinity::Upstream } else { Affinity::Downstream };
        let r = Cursor::from_byte_index(&cache.layout, at, affinity).geometry(&cache.layout, width);
        let h = if r.y1 > r.y0 { (r.y1 - r.y0) as f32 } else { cache.height };
        Rect { x: cache.x + r.x0 as f32, y: cache.y + r.y0 as f32, w: width, h }
    }

    /// What to draw. Blocks edited since the last layout are left out.
    pub fn scene(&self) -> Scene<'_> {
        self.visible(f32::MIN, f32::MAX)
    }

    /// The part of the scene between two heights, for long mails.
    pub fn visible(&self, top: f32, bottom: f32) -> Scene<'_> {
        let mut scene = Scene::default();
        let Some((look, _)) = &self.setup else { return scene };
        let em = look.size * look.scale;
        let (first, mut past) =
            (self.blocks.partition_point(|b| b.cache.as_ref().is_some_and(|c| c.y + c.height < top)), 0);
        let selected = self.picture_block();
        let (start, end) = self.ends();
        for i in first..self.blocks.len() {
            let Some(cache) = self.cache(i) else { continue };
            if cache.y > bottom {
                break;
            }
            past = i + 1;
            let body = &self.blocks[i].body;
            if let (Some(image), Some(rect)) = (&body.image, self.picture_rect(i)) {
                let inside = start <= (Pos { block: i, at: 0 }) && end >= (Pos { block: i, at: 1 });
                let selected = selected == Some(i) || (self.has_selection() && inside);
                scene.pictures.push(ScenePicture { key: &image.key, rect, selected });
                continue;
            }
            let marker = match (body.kind, cache.layout.get(0), &cache.label) {
                (Kind::Bullet, Some(line), _) => {
                    let m = line.metrics();
                    let y = cache.y + (m.block_min_coord + m.block_max_coord) / 2.0;
                    Some(Marker::Dot { x: cache.x - 0.85 * em, y, radius: 0.17 * em })
                }
                (Kind::Number, _, Some(label)) => {
                    let x = cache.x - label.full_width() - 0.4 * em;
                    Some(Marker::Number { x: x.round(), y: cache.y, layout: label })
                }
                _ => None,
            };
            if body.kind == Kind::Quote {
                let w = (3.0 * look.scale).round();
                let joined = i > first && self.blocks[i - 1].body.kind == Kind::Quote;
                match scene.bars.last_mut().filter(|_| joined) {
                    Some(bar) => bar.h = cache.y + cache.height - bar.y,
                    None => scene.bars.push(Rect { x: 0.0, y: cache.y, w, h: cache.height }),
                }
            }
            for (range, _) in body.spans().filter(|(_, f)| f.style.marked) {
                let range =
                    self.to_shown(Pos { block: i, at: range.start })..self.to_shown(Pos { block: i, at: range.end });
                Self::stretch(cache, range, &mut scene.highlights);
            }
            let mut composing = Vec::new();
            if let Some(p) = self.preedit.as_ref().filter(|p| p.pos.block == i) {
                let from = self.to_shown(p.pos);
                let to = match self.mode {
                    Mode::Secret => from + p.text.graphemes(true).count() * DOT.len_utf8(),
                    _ => from + p.text.len(),
                };
                Self::stretch(cache, from..to, &mut composing);
            }
            if let Some((_, range)) = self.composing.as_ref().filter(|(block, _)| *block == i) {
                let range =
                    self.to_shown(Pos { block: i, at: range.start })..self.to_shown(Pos { block: i, at: range.end });
                Self::stretch(cache, range, &mut composing);
            }
            let line = look.scale.round().max(1.0);
            scene.composing.extend(composing.into_iter().map(|r| Rect { y: r.y + r.h - 2.0 * line, h: line, ..r }));
            scene.blocks.push(SceneBlock { x: cache.x, y: cache.y, layout: &cache.layout, marker });
        }
        self.selection_in(first..past, &mut scene.selection);
        scene.caret = (!self.has_selection()).then(|| self.caret());
        scene
    }

    /// Whether the block reads from right to left.
    fn right_to_left(&self, block: usize) -> bool {
        self.cache(block).is_some_and(|c| c.layout.is_rtl())
    }

    fn end_of_text(&self) -> Pos {
        Pos { block: self.blocks.len() - 1, at: self.blocks[self.blocks.len() - 1].body.len() }
    }

    /// One letter or word on from a place, across blocks.
    fn along(&self, pos: Pos, forward: bool, word: bool) -> Pos {
        let Pos { block, at } = pos;
        let body = &self.blocks[block].body;
        let secret = word && self.mode == Mode::Secret;
        if forward && at < body.len() {
            let at = match () {
                _ if body.is_picture() || secret => body.len(),
                _ if word => next_word(&body.text, at),
                _ => next_grapheme(&body.text, at),
            };
            Pos { block, at }
        } else if !forward && at > 0 {
            let at = match () {
                _ if body.is_picture() || secret => 0,
                _ if word => previous_word(&body.text, at),
                _ => previous_grapheme(&body.text, at),
            };
            Pos { block, at }
        } else if forward && block + 1 < self.blocks.len() {
            let next = Pos { block: block + 1, at: 0 };
            if word { self.along(next, true, true) } else { next }
        } else if !forward && block > 0 {
            let previous = Pos { block: block - 1, at: self.blocks[block - 1].body.len() };
            if word { self.along(previous, false, true) } else { previous }
        } else {
            pos
        }
    }

    /// The place nearest to a point, and whether it belongs to the line above a wrap.
    fn hit(&self, x: f32, y: f32) -> Option<(Pos, bool)> {
        let after = self.blocks.partition_point(|b| b.cache.as_ref().is_some_and(|c| c.y <= y));
        let mut block = after.saturating_sub(1);
        // Between two blocks the nearer one counts.
        if let (Some(this), Some(next)) = (self.cache(block), self.blocks.get(block + 1).and_then(|b| b.cache.as_ref()))
            && y - (this.y + this.height) > next.y - y
        {
            block += 1;
        }
        let cache = self.cache(block)?;
        if let Some(image) = cache.image {
            let at = usize::from(x >= image.x + image.w / 2.0);
            return Some((Pos { block, at }, false));
        }
        let cursor = Cursor::from_point(&cache.layout, x - cache.x, y - cache.y);
        let at = self.to_text(block, cursor.index());
        Some((Pos { block, at }, cursor.affinity() == Affinity::Upstream))
    }

    fn on_picture(&self, x: f32, y: f32) -> Option<usize> {
        let block = self.hit(x, y)?.0.block;
        let r = self.picture_rect(block)?;
        (x >= r.x && x < r.x + r.w && y >= r.y && y < r.y + r.h).then_some(block)
    }

    /// The piece a click takes: a place, a word or a paragraph.
    fn unit(&self, pos: Pos, clicks: u32) -> (Pos, Pos) {
        let body = &self.blocks[pos.block].body;
        let range = match clicks {
            0 | 1 => return (pos, pos),
            _ if body.is_picture() || clicks > 2 || self.mode == Mode::Secret => 0..body.len(),
            _ => word_around(&body.text, pos.at),
        };
        let at = |at| Pos { block: pos.block, at };
        if body.is_picture() {
            (at(0), at(1))
        } else {
            (at(snap(&body.text, range.start)), at(snap(&body.text, range.end)))
        }
    }

    pub fn press(&mut self, x: f32, y: f32, clicks: u32, keep: bool) {
        let Some((pos, upstream)) = self.hit(x, y) else { return };
        self.moved();
        self.upstream = upstream;
        if let Some(block) = self.on_picture(x, y).filter(|_| !keep) {
            self.select_picture(block);
            self.drag = Some((self.anchor, self.head, clicks.max(1)));
        } else if keep {
            self.head = pos;
            self.drag = Some((self.anchor, self.anchor, 1));
        } else {
            (self.anchor, self.head) = self.unit(pos, clicks);
            self.drag = Some((self.anchor, self.head, clicks.max(1)));
        }
    }

    pub fn drag(&mut self, x: f32, y: f32) {
        let (Some((from, to, clicks)), Some((mut pos, upstream))) = (self.drag, self.hit(x, y)) else { return };
        // Over a picture, take it whole.
        if let Some(block) = self.on_picture(x, y) {
            pos = Pos { block, at: usize::from(block >= from.block) };
        }
        let (start, end) = self.unit(pos, clicks);
        let next = if pos < from { (to, start) } else { (from, end.max(to)) };
        if next != (self.anchor, self.head) {
            (self.anchor, self.head) = next;
            self.upstream = upstream;
            self.pending = None;
            self.version += 1;
        }
    }

    pub fn select_all(&mut self) {
        self.moved();
        (self.anchor, self.head) = (Pos::default(), self.end_of_text());
    }

    /// The shown range of the cursor's line, if it is laid out.
    fn visual_line(&self) -> Option<(Range<usize>, bool)> {
        let cache = self.cache(self.head.block).filter(|c| c.image.is_none())?;
        let caret = self.caret();
        let middle = caret.y + caret.h / 2.0 - cache.y;
        let lines = cache.layout.len();
        let mut found = (0..lines).filter_map(|i| Some((i, cache.layout.get(i)?)));
        let (i, line) = found.find(|(_, l)| middle < l.metrics().block_max_coord)?;
        Some((line.text_range(), i + 1 < lines))
    }

    /// The place some lines up or down, at the remembered column.
    fn vertical(&self, down: bool, x: f32) -> Option<(Pos, bool)> {
        let block = self.head.block;
        let cache = self.cache(block)?;
        let caret = self.caret();
        if cache.image.is_none() {
            let middle = caret.y + caret.h / 2.0 - cache.y;
            let lines = cache.layout.len();
            let now = (0..lines)
                .find(|i| cache.layout.get(*i).is_some_and(|l| middle < l.metrics().block_max_coord))
                .unwrap_or(lines.saturating_sub(1));
            let next = if down { Some(now + 1) } else { now.checked_sub(1) };
            if let Some(line) = next.and_then(|n| cache.layout.get(n)) {
                let m = line.metrics();
                return self.hit(x, cache.y + (m.block_min_coord + m.block_max_coord) / 2.0);
            }
        }
        let next = if down { Some(block + 1) } else { block.checked_sub(1) };
        let Some(other) = next.filter(|n| *n < self.blocks.len()).and_then(|n| Some((n, self.cache(n)?))) else {
            let end = if down { self.end_of_text() } else { Pos::default() };
            return Some((end, false));
        };
        let (index, cache) = other;
        let inset = (cache.height / 2.0).min(4.0);
        self.hit(x, if down { cache.y + inset } else { cache.y + cache.height - inset }).map(|(mut pos, up)| {
            if pos.block != index {
                pos = Pos { block: index, at: 0 };
            }
            (pos, up)
        })
    }

    pub fn step(&mut self, to: Move, keep: bool) {
        let (start, end) = self.ends();
        let collapse = !keep && self.has_selection();
        let mut upstream = false;
        let mut goal = None;
        let pos = match to {
            Move::Left | Move::Right | Move::WordLeft | Move::WordRight => {
                let right = matches!(to, Move::Right | Move::WordRight);
                let forward = right != self.right_to_left(self.head.block);
                let word = matches!(to, Move::WordLeft | Move::WordRight);
                if collapse && !word { if forward { end } else { start } } else { self.along(self.head, forward, word) }
            }
            Move::Up | Move::Down | Move::PageUp(_) | Move::PageDown(_) => {
                let down = matches!(to, Move::Down | Move::PageDown(_));
                if collapse {
                    self.head = if down { end } else { start };
                    self.anchor = self.head;
                }
                let caret = self.caret();
                let x = self.goal_x.unwrap_or(caret.x);
                goal = Some(x);
                let found = match to {
                    Move::PageUp(by) => self.hit(x, caret.y + caret.h / 2.0 - by.max(0.0)),
                    Move::PageDown(by) => self.hit(x, caret.y + caret.h / 2.0 + by.max(0.0)),
                    _ => self.vertical(down, x),
                };
                // Before the first layout only whole blocks can be told apart.
                let found = found.unwrap_or_else(|| {
                    let last = self.blocks.len() - 1;
                    let block = if down { (self.head.block + 1).min(last) } else { self.head.block.saturating_sub(1) };
                    let body = &self.blocks[block].body;
                    let at = if body.is_picture() { 0 } else { snap(&body.text, self.head.at) };
                    (Pos { block, at }, false)
                });
                upstream = found.1;
                found.0
            }
            Move::LineStart | Move::LineEnd => {
                let block = self.head.block;
                let last = to == Move::LineEnd;
                match self.visual_line() {
                    Some((range, wraps)) => {
                        upstream = last && wraps;
                        Pos { block, at: self.to_text(block, if last { range.end } else { range.start }) }
                    }
                    None => Pos { block, at: if last { self.blocks[block].body.len() } else { 0 } },
                }
            }
            Move::Start => Pos::default(),
            Move::End => self.end_of_text(),
        };
        self.moved();
        self.head = pos;
        if !keep {
            self.anchor = pos;
        }
        self.upstream = upstream;
        self.goal_x = goal;
    }
}
