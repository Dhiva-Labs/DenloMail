//! Everything that changes the text.

use std::sync::Arc;

use crate::doc::{
    Body, Format, Image, capped, clean, full_address, linkify, next_grapheme, next_word, plain_text, previous_grapheme,
    previous_word, snap,
};
use crate::history::{Splice, Tag, push};
use crate::{Clip, Colour, Kind, Mark, Mode, Pen, Picture, Pos, Size, Style, html};

fn flag(style: &mut Style, mark: Mark) -> &mut bool {
    match mark {
        Mark::Bold => &mut style.bold,
        Mark::Italic => &mut style.italic,
        Mark::Underline => &mut style.underline,
        Mark::Strike => &mut style.strike,
        Mark::Marked => &mut style.marked,
    }
}

impl Pen {
    pub(crate) fn rich_text(&self) -> bool {
        self.mode == Mode::Rich
    }

    fn one_line(&self) -> bool {
        matches!(self.mode, Mode::Line | Mode::Secret)
    }

    /// Replaces blocks and remembers it for undo.
    pub(crate) fn splice(&mut self, at: usize, remove: usize, new: Vec<Body>) {
        let old = self.put(at, remove, new.clone());
        push(&mut self.open, Splice { at, old, new });
    }

    fn replace(&mut self, at: usize, body: Body) {
        if self.blocks[at].body != body {
            self.splice(at, 1, vec![body]);
        }
    }

    /// Runs one action and records what it changed as one step.
    pub(crate) fn edit(&mut self, tag: Tag, spaced: bool, action: impl FnOnce(&mut Pen)) {
        self.drop_preedit();
        self.composing = None;
        let before = (self.anchor, self.head);
        action(self);
        self.drag = None;
        self.goal_x = None;
        self.upstream = false;
        self.version += 1;
        let splices = std::mem::take(&mut self.open);
        if !splices.is_empty() {
            self.history.record(splices, before, (self.anchor, self.head), tag, spaced);
        }
    }

    pub(crate) fn caret_at(&mut self, pos: Pos) {
        (self.anchor, self.head) = (pos, pos);
    }

    /// The selection's two ends in text order.
    pub(crate) fn ends(&self) -> (Pos, Pos) {
        (self.anchor.min(self.head), self.anchor.max(self.head))
    }

    /// The format typed text gets at the cursor.
    fn insertion(&self) -> Format {
        if let Some(pending) = &self.pending {
            return pending.clone();
        }
        let body = &self.blocks[self.head.block].body;
        let at = self.head.at;
        match body.format_before(at) {
            Some(before) => {
                let mut format = before.clone();
                // Links do not grow at their end.
                if body.format_at(at).is_none_or(|after| after.link != format.link) {
                    format.link = None;
                }
                format
            }
            None => Format { link: None, ..body.format_at(at).cloned().unwrap_or_default() },
        }
    }

    /// The formats of the selected stretches.
    fn selected_formats(&self) -> impl Iterator<Item = &Format> {
        let (start, end) = self.ends();
        (start.block..=end.block).flat_map(move |i| {
            let from = if i == start.block { start.at } else { 0 };
            let to = if i == end.block { end.at } else { usize::MAX };
            self.blocks[i].body.spans().filter(move |(r, _)| r.start < to && r.end > from).map(|(_, f)| f)
        })
    }

    /// What typing over the selection looks like: like its start.
    fn replacing(&self) -> Format {
        let mut format = self.selected_formats().next().cloned().unwrap_or_default();
        if self.selected_formats().any(|f| f.link != format.link) {
            format.link = None;
        }
        format
    }

    /// Removes what lies between two places and puts the cursor at the join.
    pub(crate) fn delete_range(&mut self, start: Pos, end: Pos) {
        if start == end {
            return;
        }
        let first = &self.blocks[start.block].body;
        let last = &self.blocks[end.block].body;
        let head = match first.is_picture() {
            true => (start.at == 1).then(|| first.clone()),
            false => Some(first.slice(0, start.at)),
        };
        let tail = match last.is_picture() {
            true => (end.at == 0).then(|| last.clone()),
            false => Some(last.slice(end.at, last.len())),
        };
        let mut cursor = Pos { block: start.block, at: start.at };
        // With everything gone nothing is left of what the blocks were.
        let all = start == Pos::default() && end.block + 1 == self.blocks.len() && end.at == last.len();
        let new = match (head, tail) {
            (Some(mut head), Some(tail)) if !head.is_picture() && !tail.is_picture() => {
                // An emptied start takes on what the rest was.
                if head.text.is_empty() && start.block != end.block && tail.text.len() == last.len() {
                    head.kind = tail.kind;
                }
                head.append(&tail);
                if all {
                    head.kind = Kind::Text;
                }
                vec![head]
            }
            (Some(head), Some(tail)) => {
                if head.is_picture() {
                    cursor = Pos { block: start.block + 1, at: 0 };
                }
                vec![head, tail]
            }
            (Some(head), None) => {
                cursor.at = head.len();
                vec![head]
            }
            (None, Some(tail)) => {
                cursor.at = 0;
                vec![tail]
            }
            (None, None) => {
                cursor.at = 0;
                vec![Body::default()]
            }
        };
        self.splice(start.block, end.block - start.block + 1, new);
        let body = &self.blocks[cursor.block].body;
        if !body.is_picture() {
            cursor.at = snap(&body.text, cursor.at);
        }
        self.caret_at(cursor);
    }

    fn delete_selection(&mut self) {
        let (start, end) = self.ends();
        self.delete_range(start, end);
    }

    /// Gives the cursor a text block to type into.
    fn leave_picture(&mut self) {
        let Pos { block, at } = self.head;
        if !self.blocks[block].body.is_picture() {
            return;
        }
        let new = block + usize::from(at > 0);
        self.splice(new, 0, vec![Body::default()]);
        self.caret_at(Pos { block: new, at: 0 });
    }

    /// Types one piece without line ends.
    fn insert(&mut self, text: &str) {
        let format = if self.has_selection() {
            let format = self.pending.take().unwrap_or_else(|| self.replacing());
            self.delete_selection();
            format
        } else {
            self.insertion()
        };
        if text.is_empty() {
            return;
        }
        self.leave_picture();
        let Pos { block, at } = self.head;
        let mut body = self.blocks[block].body.clone();
        body.insert(at, text, format);
        let at = snap(&body.text, at + text.len());
        self.replace(block, body);
        self.caret_at(Pos { block, at });
        self.pending = None;
    }

    pub fn type_text(&mut self, text: &str) {
        let mut text = clean(capped(text));
        if self.one_line() {
            text = text.replace('\n', " ");
        }
        if text.is_empty() {
            self.drop_preedit();
            return;
        }
        let spaced = text.ends_with(' ');
        self.edit(Tag::Typing, spaced, |pen| {
            for (i, piece) in text.split('\n').enumerate() {
                if i > 0 {
                    pen.split();
                }
                pen.insert(piece);
            }
        });
        if spaced {
            self.auto_format();
        }
    }

    /// Lists and links that make themselves once a word is done. Its own undo step.
    fn auto_format(&mut self) {
        if !self.rich_text() || self.has_selection() {
            return;
        }
        let Pos { block, at } = self.head;
        let body = &self.blocks[block].body;
        if body.is_picture() {
            return;
        }
        let kind = match &body.text[..at] {
            "- " | "* " => Some(Kind::Bullet),
            "1. " => Some(Kind::Number),
            _ => None,
        };
        let mut new = body.clone();
        let mut cursor = at;
        if let Some(kind) = kind.filter(|_| body.kind == Kind::Text) {
            new.remove(0..at);
            new.kind = kind;
            cursor = 0;
        } else {
            linkify(&mut new, 0, at);
        }
        if new != *body {
            self.edit(Tag::Other, false, |pen| {
                pen.replace(block, new);
                pen.caret_at(Pos { block, at: cursor });
            });
        }
    }

    /// What Enter does, at the cursor.
    fn split(&mut self) {
        self.delete_selection_or_step_past();
        let Pos { block, at } = self.head;
        let mut body = self.blocks[block].body.clone();
        if body.is_picture() {
            self.leave_picture();
            return;
        }
        self.pending = Some(self.insertion()).filter(|f| *f != Format::default());
        if let Some(pending) = &mut self.pending {
            pending.link = None;
        }
        if body.text.is_empty() && matches!(body.kind, Kind::Bullet | Kind::Number | Kind::Quote) {
            body.kind = Kind::Text;
            self.replace(block, body);
            return;
        }
        if self.rich_text() {
            linkify(&mut body, 0, at);
        }
        let mut first = body.slice(0, at);
        let mut second = body.slice(at, body.len());
        if matches!(body.kind, Kind::Title | Kind::Heading) {
            if at == body.len() {
                second.kind = Kind::Text;
            } else if at == 0 {
                first.kind = Kind::Text;
            }
        }
        self.splice(block, 1, vec![first, second]);
        self.caret_at(Pos { block: block + 1, at: 0 });
    }

    /// Enter on a selected picture goes on below it rather than removing it.
    fn delete_selection_or_step_past(&mut self) {
        if self.picture_block().is_some() {
            let (_, end) = self.ends();
            self.caret_at(end);
        } else {
            self.delete_selection();
        }
    }

    pub fn enter(&mut self) {
        if !self.one_line() {
            self.edit(Tag::Other, false, Pen::split);
        }
    }

    pub fn backspace(&mut self, word: bool) {
        self.edit(Tag::Deleting, false, |pen| pen.erase(word, false));
    }

    pub fn delete(&mut self, word: bool) {
        self.edit(Tag::Deleting, false, |pen| pen.erase(word, true));
    }

    fn erase(&mut self, word: bool, forward: bool) {
        self.pending = None;
        if self.picture_block().is_some() {
            return self.take_picture();
        }
        if self.has_selection() {
            return self.delete_selection();
        }
        let Pos { block, at } = self.head;
        let body = &self.blocks[block].body;
        let (text, len) = (&body.text, body.len());
        let secret = self.mode == Mode::Secret;
        if !forward && at > 0 && !body.is_picture() {
            let from = match word {
                true if secret => 0,
                true => previous_word(text, at),
                false => previous_grapheme(text, at),
            };
            return self.delete_range(Pos { block, at: from }, self.head);
        }
        if forward && at < len {
            if body.is_picture() {
                return self.select_picture(block);
            }
            let to = match word {
                true if secret => len,
                true => next_word(text, at),
                false => next_grapheme(text, at),
            };
            return self.delete_range(self.head, Pos { block, at: to });
        }
        if forward {
            self.join_next(block);
        } else {
            self.join_previous(block);
        }
    }

    /// Backspace at the start of a block.
    fn join_previous(&mut self, block: usize) {
        let body = &self.blocks[block].body;
        if !body.is_picture() && body.kind != Kind::Text {
            let mut body = body.clone();
            body.kind = Kind::Text;
            return self.replace(block, body);
        }
        if body.is_picture() && self.head.at > 0 {
            return self.select_picture(block);
        }
        let Some(before) = block.checked_sub(1) else { return };
        let previous = &self.blocks[before].body;
        let end = Pos { block: before, at: previous.len() };
        if body.is_picture() {
            if !previous.is_picture() && previous.text.is_empty() {
                self.splice(before, 1, Vec::new());
                self.caret_at(Pos { block: before, at: 0 });
            } else {
                self.caret_at(end);
            }
        } else if previous.is_picture() {
            if body.text.is_empty() {
                self.splice(block, 1, Vec::new());
            }
            self.select_picture(before);
        } else {
            self.delete_range(end, self.head);
        }
    }

    /// Delete at the end of a block.
    fn join_next(&mut self, block: usize) {
        let Some(next) = self.blocks.get(block + 1).map(|b| &b.body) else { return };
        let body = &self.blocks[block].body;
        let empty = !body.is_picture() && body.text.is_empty();
        if empty {
            self.splice(block, 1, Vec::new());
            self.caret_at(Pos { block, at: 0 });
            if self.blocks[block].body.is_picture() {
                self.select_picture(block);
            }
        } else if next.is_picture() {
            self.select_picture(block + 1);
        } else if body.is_picture() {
            self.caret_at(Pos { block: block + 1, at: 0 });
        } else {
            self.delete_range(self.head, Pos { block: block + 1, at: 0 });
        }
    }

    pub(crate) fn select_picture(&mut self, block: usize) {
        (self.anchor, self.head) = (Pos { block, at: 0 }, Pos { block, at: 1 });
    }

    /// The picture that is selected, and nothing else.
    pub(crate) fn picture_block(&self) -> Option<usize> {
        let (start, end) = self.ends();
        let one = start.block == end.block && start.at != end.at;
        (one && self.blocks[start.block].body.is_picture()).then_some(start.block)
    }

    fn take_picture(&mut self) {
        let Some(block) = self.picture_block() else { return };
        let new = if self.blocks.len() == 1 { vec![Body::default()] } else { Vec::new() };
        self.splice(block, 1, new);
        match self.blocks.get(block) {
            Some(_) => self.caret_at(Pos { block, at: 0 }),
            None => self.caret_at(Pos { block: block - 1, at: self.blocks[block - 1].body.len() }),
        }
    }

    pub fn remove_picture(&mut self) {
        if self.picture_block().is_some() {
            self.edit(Tag::Other, false, Pen::take_picture);
        }
    }

    pub fn insert_picture(&mut self, key: &str, width: u32, height: u32) {
        if !self.rich_text() || key.is_empty() {
            return;
        }
        let image = Image { key: key.into(), width: width.max(1), height: height.max(1), size: Size::Fit };
        self.edit(Tag::Other, false, |pen| {
            pen.delete_selection_or_step_past();
            let Pos { block, at } = pen.head;
            let body = pen.blocks[block].body.clone();
            let picture = Body::picture(image);
            let (index, new, cursor) = if body.is_picture() {
                let index = block + usize::from(at > 0);
                (index, vec![picture, Body::default()], index + 1)
            } else {
                // The text goes on below the picture.
                let first = Some(body.slice(0, at)).filter(|b| !b.text.is_empty());
                let cursor = block + 1 + usize::from(first.is_some());
                let new = first.into_iter().chain([picture, body.slice(at, body.len())]).collect();
                (block, new, cursor)
            };
            pen.splice(index, usize::from(!body.is_picture()), new);
            pen.caret_at(Pos { block: cursor, at: 0 });
        });
    }

    pub fn picture(&self) -> Option<Picture> {
        let block = self.picture_block()?;
        let image = self.blocks[block].body.image.as_ref()?;
        let Image { key, width, height, size } = image.clone();
        Some(Picture { key, width, height, size, rect: self.picture_rect(block).unwrap_or_default() })
    }

    pub fn size_picture(&mut self, size: Size) {
        let Some(block) = self.picture_block() else { return };
        self.edit(Tag::Other, false, |pen| {
            let mut body = pen.blocks[block].body.clone();
            if let Some(image) = &mut body.image {
                image.size = size;
            }
            pen.replace(block, body);
        });
    }

    pub fn style(&self) -> Style {
        if !self.has_selection() {
            return self.insertion().style;
        }
        let mut formats = self.selected_formats().map(|f| f.style);
        let first = formats.next().unwrap_or_default();
        formats.fold(first, |a, b| Style {
            bold: a.bold && b.bold,
            italic: a.italic && b.italic,
            underline: a.underline && b.underline,
            strike: a.strike && b.strike,
            marked: a.marked && b.marked,
        })
    }

    pub fn colour(&self) -> Colour {
        if !self.has_selection() {
            return self.insertion().colour;
        }
        self.selected_formats().next().map_or(Colour::Default, |f| f.colour)
    }

    /// Changes the format of the selection, or of what is typed next.
    fn reformat(&mut self, change: impl Fn(&mut Format)) {
        if !self.rich_text() {
            return;
        }
        if !self.has_selection() {
            let mut pending = self.insertion();
            change(&mut pending);
            self.drop_preedit();
            self.pending = Some(pending);
            self.version += 1;
            return;
        }
        self.edit(Tag::Other, false, |pen| pen.change_selected(&change));
    }

    fn change_selected(&mut self, change: &impl Fn(&mut Format)) {
        let (start, end) = self.ends();
        for i in start.block..=end.block {
            let mut body = self.blocks[i].body.clone();
            if body.is_picture() {
                continue;
            }
            let from = if i == start.block { start.at } else { 0 };
            let to = if i == end.block { end.at } else { body.len() };
            body.change(from..to, change);
            self.replace(i, body);
        }
    }

    pub fn toggle(&mut self, what: Mark) {
        let mut style = self.style();
        let on = !*flag(&mut style, what);
        self.reformat(|f| *flag(&mut f.style, what) = on);
    }

    pub fn set_colour(&mut self, c: Colour) {
        self.reformat(|f| f.colour = c);
    }

    /// The blocks a paragraph action is for.
    fn selected_blocks(&self) -> std::ops::RangeInclusive<usize> {
        let (start, end) = self.ends();
        // A selection that ends before the first letter of a block leaves it out.
        let back = usize::from(end.block > start.block && end.at == 0);
        start.block..=end.block - back
    }

    pub fn kind(&self) -> Kind {
        self.blocks[self.head.block].body.kind
    }

    pub fn set_kind(&mut self, k: Kind) {
        if !self.rich_text() || k == Kind::Picture {
            return;
        }
        let range = self.selected_blocks();
        let mut texts = self.blocks[range.clone()].iter().filter(|b| !b.body.is_picture()).peekable();
        let same = texts.peek().is_some() && texts.all(|b| b.body.kind == k);
        let kind = if same { Kind::Text } else { k };
        self.edit(Tag::Other, false, |pen| {
            for i in range {
                let mut body = pen.blocks[i].body.clone();
                if !body.is_picture() {
                    body.kind = kind;
                    pen.replace(i, body);
                }
            }
        });
    }

    /// The whole link that holds the cursor or the start of the selection.
    fn link_around(&self) -> Option<(Pos, Pos, Arc<str>)> {
        let (start, _) = self.ends();
        let body = &self.blocks[start.block].body;
        let link = body
            .format_at(start.at)
            .and_then(|f| f.link.clone())
            .or_else(|| (!self.has_selection()).then(|| body.format_before(start.at)?.link.clone()).flatten())?;
        let (mut from, mut to) = (0, 0);
        for (range, format) in body.spans() {
            if format.link.as_ref() == Some(&link) {
                to = range.end;
            } else if range.end <= start.at {
                (from, to) = (range.end, range.end);
            } else if to >= start.at {
                break;
            } else {
                from = range.end;
            }
        }
        Some((Pos { block: start.block, at: from }, Pos { block: start.block, at: to }, link))
    }

    pub fn link(&self) -> Option<String> {
        self.link_around().map(|(_, _, link)| link.to_string())
    }

    pub fn set_link(&mut self, address: Option<&str>) {
        if !self.rich_text() {
            return;
        }
        let link: Option<Arc<str>> = match address {
            Some(typed) => match full_address(typed) {
                Some(link) => Some(link.into()),
                None => return,
            },
            None => None,
        };
        if let Some((from, to, _)) = self.link_around() {
            let (start, end) = self.ends();
            if end <= to {
                (self.anchor, self.head) = (from.min(start), to);
            }
        }
        if self.has_selection() {
            self.reformat(|f| f.link = link.clone());
        } else if let (Some(link), Some(typed)) = (link, address) {
            self.edit(Tag::Other, false, |pen| {
                let format = pen.insertion();
                pen.pending = Some(Format { link: Some(link), ..format.clone() });
                pen.insert(&clean(typed.trim()).replace('\n', ""));
                pen.pending = Some(format);
            });
        }
    }

    /// The selected part as blocks.
    fn fragment(&self) -> Vec<Body> {
        let (start, end) = self.ends();
        let mut out = Vec::new();
        for i in start.block..=end.block {
            let body = &self.blocks[i].body;
            let from = if i == start.block { start.at } else { 0 };
            let to = if i == end.block { end.at } else { body.len() };
            if !body.is_picture() || (from == 0 && to == 1) {
                out.push(body.slice(from, to));
            }
        }
        // A few words out of a list or heading are just words.
        if start.block == end.block
            && let Some(one) = out.first_mut()
            && !one.is_picture()
            && one.len() < self.blocks[start.block].body.len()
        {
            one.kind = Kind::Text;
        }
        out
    }

    pub fn selected(&self) -> Option<String> {
        (self.has_selection() && self.mode != Mode::Secret).then(|| plain_text(self.fragment().iter(), false))
    }

    pub fn copy(&self) -> Option<Clip> {
        if !self.has_selection() || self.mode == Mode::Secret {
            return None;
        }
        let fragment = self.fragment();
        let text = plain_text(fragment.iter(), self.rich_text());
        let html = self.rich_text().then(|| html::write(fragment.iter()));
        Some(Clip { text, html })
    }

    pub fn cut(&mut self) -> Option<Clip> {
        let clip = self.copy()?;
        self.edit(Tag::Other, false, |pen| match pen.picture_block() {
            Some(_) => pen.take_picture(),
            None => pen.delete_selection(),
        });
        Some(clip)
    }

    pub fn paste(&mut self, clip: &Clip) {
        let read = clip.html.as_deref().filter(|_| self.rich_text()).map(html::read);
        let blocks = match read.filter(|blocks| !blocks.is_empty()) {
            Some(blocks) => blocks,
            None => {
                let mut text = clean(capped(&clip.text));
                if self.one_line() {
                    text = text.trim_end_matches('\n').replace('\n', " ");
                }
                if text.is_empty() {
                    return;
                }
                let format = Format { link: None, ..self.insertion() };
                let mut blocks: Vec<Body> =
                    text.split('\n').map(|line| Body::new(Kind::Text, line, format.clone())).collect();
                if self.rich_text() {
                    blocks.iter_mut().for_each(|b| linkify(b, 0, b.text.len()));
                }
                blocks
            }
        };
        self.edit(Tag::Other, false, |pen| pen.insert_blocks(blocks));
    }

    fn insert_blocks(&mut self, mut blocks: Vec<Body>) {
        self.delete_selection();
        self.pending = None;
        let Pos { block, at } = self.head;
        let body = self.blocks[block].body.clone();
        let count = blocks.len();
        if body.is_picture() {
            let index = block + usize::from(at > 0);
            let end = Pos { block: index + count - 1, at: blocks[count - 1].len() };
            self.splice(index, 0, blocks);
            return self.caret_at(end);
        }
        let inline = count == 1 && blocks[0].kind == Kind::Text;
        let head = body.slice(0, at);
        let tail = body.slice(at, body.len());
        // The first and last pieces run on into the text around them.
        if !head.text.is_empty() || inline {
            if blocks[0].kind == Kind::Text {
                let mut joined = head;
                if joined.text.is_empty() {
                    joined.kind = body.kind;
                }
                joined.append(&blocks[0]);
                blocks[0] = joined;
            } else {
                blocks.insert(0, head);
            }
        }
        let last = blocks.len() - 1;
        let mut end = Pos { block: block + last, at: blocks[last].len() };
        if !tail.text.is_empty() {
            if blocks[last].is_picture() {
                blocks.push(tail);
                end = Pos { block: block + last + 1, at: 0 };
            } else {
                blocks[last].append(&tail);
            }
        }
        if let Some(body) = blocks.get(end.block - block).filter(|b| !b.is_picture()) {
            end.at = snap(&body.text, end.at);
        }
        self.splice(block, 1, blocks);
        self.caret_at(end);
    }

    pub fn paragraph(&self) -> (String, usize, usize) {
        let body = &self.blocks[self.head.block].body;
        if body.is_picture() {
            return (String::new(), 0, 0);
        }
        let units = |pos: Pos| {
            let at = match pos.block.cmp(&self.head.block) {
                std::cmp::Ordering::Less => 0,
                std::cmp::Ordering::Equal => pos.at,
                std::cmp::Ordering::Greater => body.len(),
            };
            body.text[..at].encode_utf16().count()
        };
        let (start, end) = self.ends();
        (body.text.clone(), units(start), units(end))
    }

    pub fn replace_paragraph(&mut self, text: &str, start: usize, end: usize, composing: Option<(usize, usize)>) {
        let mut text = clean(capped(text));
        if self.one_line() {
            text = text.replace('\n', " ");
        }
        let byte = |text: &str, units: usize| {
            let mut seen = 0;
            let found = text.char_indices().find(|(_, c)| {
                seen += c.len_utf16();
                seen > units
            });
            found.map_or(text.len(), |(i, _)| i)
        };
        let (from, to) = (byte(&text, start.min(end)), byte(&text, start.max(end)));
        let block = self.head.block;
        let body = &self.blocks[block].body;
        let old = if body.is_picture() { "" } else { body.text.as_str() };
        // The change ends where the cursor is, which settles "aa" becoming "aaa".
        let same = |a: &mut dyn Iterator<Item = (char, char)>| {
            a.take_while(|(x, y)| x == y).map(|(x, _)| x.len_utf8()).sum::<usize>()
        };
        let suffix = same(&mut old.chars().rev().zip(text[to..].chars().rev()));
        let prefix = same(&mut old[..old.len() - suffix].chars().zip(text[..text.len() - suffix].chars()));
        let (removed, added) = (prefix..old.len() - suffix, text[prefix..text.len() - suffix].to_string());
        let changed = !removed.is_empty() || !added.is_empty();
        let spaced = added.ends_with(' ');
        let tag = if added.is_empty() { Tag::Deleting } else { Tag::Typing };
        // Lines the keyboard adds become blocks of their own, from this one on.
        let first = block + usize::from(changed && body.is_picture());
        let apply = |pen: &mut Pen| {
            if changed {
                if pen.blocks[block].body.is_picture() {
                    pen.caret_at(Pos { block, at: 1 });
                    pen.leave_picture();
                } else {
                    (pen.anchor, pen.head) = (Pos { block, at: removed.start }, Pos { block, at: removed.end });
                }
                for (i, piece) in added.split('\n').enumerate() {
                    if i > 0 {
                        pen.split();
                    }
                    pen.insert(piece);
                }
            }
            let place = |pen: &Pen, at: usize| {
                let (mut index, mut at) = (first, at);
                while at > pen.blocks[index].body.len() && index < pen.head.block {
                    at -= pen.blocks[index].body.len() + 1;
                    index += 1;
                }
                let body = &pen.blocks[index].body;
                let at = if body.is_picture() { at.min(1) } else { snap(&body.text, at) };
                Pos { block: index, at }
            };
            (pen.anchor, pen.head) = (place(pen, from), place(pen, to));
        };
        if changed {
            self.edit(tag, spaced, apply);
        } else {
            let before = (self.anchor, self.head);
            apply(self);
            // A keyboard only saying where it is keeps the marks chosen for typing.
            if before != (self.anchor, self.head) {
                let ends = (self.anchor, self.head);
                self.moved();
                (self.anchor, self.head) = ends;
            }
        }
        let composed = self.composing.take();
        self.composing = composing.and_then(|(a, b)| {
            let body = &self.blocks[self.head.block].body;
            let (a, b) = (byte(&body.text, a.min(b)), byte(&body.text, a.max(b)));
            (a < b).then_some((self.head.block, a..b))
        });
        if composed != self.composing {
            self.version += 1;
        }
        if changed && spaced && self.composing.is_none() {
            self.auto_format();
        }
    }
}
