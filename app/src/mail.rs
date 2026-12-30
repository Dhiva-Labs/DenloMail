//! Reading: a mail or a whole conversation, each mail the way its sender made
//! it, with its pictures and files.

use crate::look::{Look, say, tell, title};
use crate::pages::{self, Ask, Facts, Pages, Said, Says, Tiles};
use crate::parts::{self, face, icon_button, line, main_button, text_button, tile};
use crate::present::{self, FileKind};
use crate::shared::{Fetch, Shared};
use crate::{Above, Msg, News};
use chrono::Local;
use lightmail_core::imap_client::Role;
use lightmail_core::store::{Message, Summary};
use lightmail_engine::{Command, Conversation};
use lightmail_kit::icons;
use lightmail_kit::node::{
    El, Len, Pointer, Role as Kind, Touch, TouchKind, column, icon, pane, row, scroll, scroll_sideways, space, stack,
};
use lightmail_kit::shell::Waker;
use lightmail_kit::stage::Cx;
use lightmail_kit::text::{FAMILY, Side, key_of};
use lightmail_page::{Look as PageLook, Ready};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::mpsc::{Sender, channel};

/// Text is never set wider than this, so lines stay readable.
const WIDEST: f32 = 700.0;

/// A picture of a mail, unpacked on a thread of its own.
pub struct Unpacked {
    page: u64,
    address: String,
    ready: Ready,
}

/// What waits to be unpacked: for which page, its address there, its bytes and
/// how many pixels across are worth keeping.
type Packed = (u64, String, Option<Arc<Vec<u8>>>, u32);

struct Shown {
    message: Message,
    /// The number of its page at the thread that draws it; 0 before it is
    /// asked for.
    page: u64,
    tiles: Option<Rc<RefCell<Tiles>>>,
    /// What it was laid out for.
    look: Option<PageLook>,
    folded: bool,
    details: bool,
    /// Pictures from the internet were asked for, though that is off.
    fetches: bool,
    /// The engine's names for the pictures the page still waits for, with their
    /// addresses and the room there is for them.
    waits: HashMap<String, (String, u32)>,
    /// Those that came since the last frame.
    came: Vec<(String, Ready)>,
}

impl Shown {
    fn new(message: Message) -> Self {
        Shown {
            message,
            page: 0,
            tiles: None,
            look: None,
            folded: true,
            details: false,
            fetches: false,
            waits: HashMap::new(),
            came: Vec::new(),
        }
    }

    fn facts(&self) -> Option<Facts> {
        self.tiles.as_ref().map(|tiles| tiles.borrow().facts.clone())
    }

    fn designed(&self) -> bool {
        match self.facts() {
            Some(facts) => facts.designed,
            None => self.message.html.as_ref().is_some_and(|h| h.contains("<table") || h.contains("<TABLE")),
        }
    }
}

#[derive(Default)]
pub struct Reader {
    open: Option<i64>,
    /// The line it was opened from, shown until the mail itself is there.
    line: Option<Rc<Summary>>,
    shown: Vec<Shown>,
    pages: Option<Pages>,
    turn: u64,
    /// What the pointer is on: the page, and a link or words.
    over: Option<(u64, Pointer)>,
    selected: Option<i64>,
    resized: f64,
    /// Conversations that are ready though they aren't open: the one that a
    /// finger is on, and the one that was read last.
    kept: Vec<(i64, Vec<Shown>)>,
    /// The mail that will probably be opened next, and the one opened last.
    next: Option<i64>,
    last_open: Option<i64>,
    unpack: Option<Sender<Packed>>,
    /// The mails that the server was told about since this one was opened.
    told: Vec<i64>,
}

fn scroller(id: i64) -> u64 {
    key_of(("mail", id))
}

fn same(a: &PageLook, b: &PageLook) -> bool {
    a.width == b.width && a.scale == b.scale && a.dark == b.dark && a.ink == b.ink && a.link == b.link
}

impl Reader {
    pub fn is_open(&self) -> bool {
        self.open.is_some()
    }

    pub fn open_id(&self) -> Option<i64> {
        self.open
    }

    /// The mail to answer: the newest that isn't my own, or the newest.
    pub fn newest_id(&self) -> Option<i64> {
        self.open?;
        self.shown.last().map(|s| s.message.summary.id)
    }

    /// A finger is on this one.
    pub fn expect(&mut self, id: i64) {
        self.next = Some(id);
    }

    /// Opens a conversation. True when everything for it is already here.
    pub fn open(&mut self, id: i64, line: Option<&Rc<Summary>>, shared: &Shared, cx: &mut Cx<Msg>) -> bool {
        if self.open != Some(id) {
            self.keep();
            self.told.clear();
            self.over = None;
            self.selected = None;
            cx.memory.scroll_to(scroller(id), 0.0, false);
        }
        self.open = Some(id);
        self.next = None;
        if let Some(index) = self.kept.iter().position(|(k, _)| *k == id) {
            self.shown = self.kept.remove(index).1;
            self.line = None;
            self.read(shared);
            return true;
        }
        self.line = line.cloned();
        false
    }

    /// Puts the open conversation aside, for when someone comes back to it.
    fn keep(&mut self) {
        let shown = std::mem::take(&mut self.shown);
        self.line = None;
        if let Some(id) = self.last_open.filter(|_| !shown.is_empty()) {
            self.kept.retain(|(k, _)| *k != id);
            self.kept.push((id, shown));
            if self.kept.len() > 2 {
                self.kept.remove(0);
            }
        }
    }

    pub fn close(&mut self, _cx: &mut Cx<Msg>) {
        self.open = None;
    }

    /// Puts everything aside once it is out of sight.
    pub fn forget(&mut self) {
        if self.open.is_none() && (!self.shown.is_empty() || self.line.is_some()) {
            self.keep();
        }
    }

    /// The conversation came from the store. True when it is the open one.
    pub fn opened(&mut self, conversation: &Conversation, shared: &Shared) -> bool {
        let open = self.open == Some(conversation.id);
        if !open && self.next != Some(conversation.id) {
            return false;
        }
        let kept = self.kept.iter().position(|(k, _)| *k == conversation.id).map(|i| self.kept.remove(i).1);
        let old = if open { std::mem::take(&mut self.shown) } else { kept.unwrap_or_default() };
        let mut before: HashMap<i64, Shown> = old.into_iter().map(|s| (s.message.summary.id, s)).collect();
        let last = conversation.messages.last().map(|m| m.summary.id);
        let mut shown = Vec::with_capacity(conversation.messages.len());
        for message in &conversation.messages {
            let id = message.summary.id;
            let unread = !message.summary.flags.seen();
            shown.push(match before.remove(&id) {
                // The rest of a long mail arrived, or only its marks changed.
                Some(mut old) => {
                    if (&old.message.html, &old.message.text) != (&message.html, &message.text) {
                        old = Shown { folded: old.folded, ..Shown::new(message.clone()) };
                    }
                    Shown { message: message.clone(), ..old }
                }
                None => {
                    let folded = !(Some(id) == last || id == conversation.id || unread);
                    Shown { folded, ..Shown::new(message.clone()) }
                }
            });
        }
        if open {
            (self.shown, self.line, self.last_open) = (shown, None, Some(conversation.id));
            self.read(shared);
        } else {
            self.kept.push((conversation.id, shown));
            if self.kept.len() > 2 {
                self.kept.remove(0);
            }
        }
        open
    }

    /// What is open now counts as read.
    fn read(&mut self, shared: &Shared) {
        self.last_open = self.open;
        let mut unread = Vec::new();
        let told = &mut self.told;
        for s in &mut self.shown {
            let summary = &mut s.message.summary;
            if !summary.flags.seen() {
                summary.flags = summary.flags.with(lightmail_core::store::Flags::SEEN, true);
                // Once is enough, also when the server can't be told.
                if !told.contains(&summary.id) {
                    told.push(summary.id);
                    unread.push(summary.id);
                }
            }
        }
        if !unread.is_empty() {
            shared.engine.send(Command::ReadAll(unread));
        }
    }

    fn find(&mut self, id: i64) -> Option<&mut Shown> {
        let kept = self.kept.iter_mut().flat_map(|(_, shown)| shown);
        self.shown.iter_mut().chain(kept).find(|s| s.message.summary.id == id)
    }

    pub fn message(&self, id: i64) -> Option<&Message> {
        self.shown.iter().find(|s| s.message.summary.id == id).map(|s| &s.message)
    }

    pub fn shows_any(&self, ids: &[i64]) -> bool {
        self.open.is_some_and(|id| ids.contains(&id))
            || (self.open.is_some() && self.shown.iter().any(|s| ids.contains(&s.message.summary.id)))
    }

    pub fn star(&mut self, ids: &[i64], on: bool) {
        for s in self.shown.iter_mut().filter(|s| ids.contains(&s.message.summary.id)) {
            let flags = &mut s.message.summary.flags;
            *flags = flags.with(lightmail_core::store::Flags::FLAGGED, on);
        }
    }

    pub fn label(&mut self, ids: &[i64], change: impl Fn(&mut Vec<i64>)) {
        for s in self.shown.iter_mut().filter(|s| ids.contains(&s.message.summary.id)) {
            change(&mut s.message.summary.labels);
        }
    }

    pub fn fold(&mut self, id: i64) {
        if let Some(shown) = self.find(id) {
            shown.folded = !shown.folded;
        }
    }

    pub fn unquote(&mut self, id: i64) {
        self.ask(id, Ask::Unfold);
    }

    pub fn details(&mut self, id: i64) {
        if let Some(shown) = self.find(id) {
            shown.details = !shown.details;
        }
    }

    pub fn fetch_pictures(&mut self, id: i64, shared: &Shared) {
        if let Some(shown) = self.find(id) {
            shown.fetches = true;
            let held: Vec<(String, u32)> = shown.waits.drain().map(|(_, held)| held).collect();
            ask_pictures(shown, held, shared);
        }
    }

    fn ask(&mut self, id: i64, ask: Ask) {
        if let Some(page) = self.find(id).map(|s| s.page).filter(|p| *p > 0)
            && let Some(pages) = &self.pages
        {
            pages.ask(page, ask);
        }
    }

    fn on_page(&mut self, page: u64) -> Option<&mut Shown> {
        let kept = self.kept.iter_mut().flat_map(|(_, shown)| shown);
        self.shown.iter_mut().chain(kept).find(|s| s.page == page)
    }

    /// A picture came, or never will. It is unpacked on a thread of its own.
    pub fn picture(&mut self, key: &str, bytes: Option<&Arc<Vec<u8>>>, waker: &Waker<News>) {
        let kept = self.kept.iter_mut().flat_map(|(_, shown)| shown);
        for shown in self.shown.iter_mut().chain(kept) {
            let Some((address, wide)) = shown.waits.remove(key) else { continue };
            let packed = (shown.page, address, bytes.cloned(), wide);
            let _ = self.unpack.get_or_insert_with(|| unpacker(waker.clone())).send(packed);
        }
    }

    pub fn unpacked(&mut self, unpacked: Unpacked) {
        if let Some(shown) = self.on_page(unpacked.page) {
            shown.came.push((unpacked.address, unpacked.ready));
        }
    }

    /// The thread that draws mails has something to say. Gives back a link to
    /// follow or words to copy.
    pub fn hear(&mut self, said: Said, shared: &Shared) -> Option<Heard> {
        let page = said.id;
        match said.what {
            Says::Laid(facts, wanted) => {
                let pages = self.pages.clone()?;
                let shown = self.on_page(page)?;
                match &shown.tiles {
                    Some(tiles) => tiles.borrow_mut().laid(facts),
                    None => {
                        let mut tiles = Tiles::new(page, pages, facts);
                        tiles.begin(1600);
                        shown.tiles = Some(Rc::new(RefCell::new(tiles)));
                    }
                }
                ask_pictures(shown, wanted, shared);
            }
            Says::Tile { version, index, width, pixels } => {
                let tiles = self.on_page(page)?.tiles.clone()?;
                tiles.borrow_mut().came(version, index, width, pixels);
            }
            Says::Pointer(pointer) => self.over = Some((page, pointer)),
            Says::Follow(link) => return Some(Heard::Follow(link)),
            Says::Copied(text) => return Some(Heard::Copy(text)),
        }
        None
    }

    /// Lays out the mails that can be seen, or will be in a moment, for this
    /// width.
    pub fn prepare(&mut self, shared: &Shared, waker: &Waker<News>, room: f32, cx: &mut Cx<Msg>) {
        let now = cx.now();
        let next = self.next;
        let kept = self.kept.iter_mut().filter(|(id, _)| Some(*id) == next).map(|(_, shown)| shown);
        let all = [&mut self.shown].into_iter().chain(kept);
        let all = all.flat_map(|shown| {
            let many = shown.len() > 1;
            shown.iter_mut().filter(|s| !s.folded).map(move |s| (many, s))
        });
        for (many, shown) in all {
            let pages = self.pages.get_or_insert_with(|| Pages::start(waker.clone()));
            if !shown.came.is_empty() {
                pages.ask(shown.page, Ask::Give(std::mem::take(&mut shown.came)));
            }
            let designed = shown.designed();
            let side = if shared.narrow { 20.0 } else { 28.0 };
            let width = if designed {
                room - if shared.narrow { 20.0 } else { 40.0 }
            } else {
                (room - 2.0 * side - if many && !shared.narrow { 48.0 } else { 0.0 }).min(WIDEST)
            };
            let look = &shared.look;
            let wanted = PageLook {
                width: width.floor().max(200.0),
                scale: cx.scale,
                dark: look.dark,
                ink: look.ink,
                paper: look.paper,
                link: look.lead_text,
                family: FAMILY.into(),
                text_size: if shared.narrow { 16.0 } else { 15.0 },
            };
            match &shown.look {
                Some(is) if same(is, &wanted) => {}
                None => {
                    self.turn += 1;
                    shown.page = self.turn;
                    shown.look = Some(wanted.clone());
                    let (html, text) = (shown.message.html.clone(), shown.message.text.clone());
                    let fonts = Box::new(cx.fonts.fonts.clone());
                    pages.ask(shown.page, Ask::Build { html, text, look: wanted, fonts });
                }
                Some(_) => {
                    // While the window is being resized it isn't worth it.
                    if self.resized == 0.0 {
                        self.resized = now;
                    }
                    if now - self.resized > 0.12 {
                        pages.ask(shown.page, Ask::Look(wanted.clone()));
                        shown.look = Some(wanted);
                        self.resized = 0.0;
                    } else {
                        cx.memory.again();
                    }
                }
            }
        }
    }

    /// What a pointer or finger does on a mail. The thread that draws it knows
    /// what lies there.
    pub fn touched(&mut self, id: i64, touch: Touch, above: &mut Option<Above>, cx: &mut Cx<Msg>) {
        match touch.kind {
            TouchKind::Down => {
                if let Some(other) = self.selected.replace(id).filter(|other| *other != id) {
                    self.ask(other, Ask::Unselect);
                }
            }
            TouchKind::Hold => {
                self.selected = Some(id);
                let (x, y) = cx.memory.at;
                *above = Some(Above::Selected(id, x, y));
            }
            TouchKind::Tap if touch.finger => *above = None,
            _ => {}
        }
        self.ask(id, Ask::Touch(touch));
    }

    /// The mail in which words may be selected.
    pub fn with_selection(&self) -> Option<i64> {
        self.selected
    }

    /// Asks for the selected words; they come through [`Reader::hear`].
    pub fn copy(&mut self, id: i64) {
        self.ask(id, Ask::Copy);
    }

    pub fn clear_selection(&mut self) {
        if let Some(id) = self.selected.take() {
            self.ask(id, Ask::Unselect);
        }
    }

    pub fn select_all(&mut self, id: i64) {
        self.selected = Some(id);
        self.ask(id, Ask::SelectAll);
    }

    /// The mail a finger is on, as it will look, when it is ready.
    pub fn next_view(&mut self, shared: &Shared, width: f32, waker: &Waker<News>, cx: &mut Cx<Msg>) -> Option<El<Msg>> {
        let next = self.next.filter(|_| self.open.is_none())?;
        let index = self.kept.iter().position(|(id, _)| *id == next)?;
        let (id, shown) = self.kept.remove(index);
        let before = std::mem::replace(&mut self.shown, shown);
        self.open = Some(id);
        let view = self.view(shared, width, waker, cx);
        self.open = None;
        self.kept.push((id, std::mem::replace(&mut self.shown, before)));
        Some(view)
    }

    /// The labels of a mail. A click on one takes it off or adds others.
    fn labels(&self, shared: &Shared, head: &lightmail_core::store::Summary, ids: &[i64]) -> Option<El<Msg>> {
        let mine = self.shown.iter().flat_map(|s| &s.message.summary.labels);
        let mine: Vec<i64> = if self.shown.is_empty() { head.labels.clone() } else { mine.copied().collect() };
        let all: Vec<_> = shared.labels.iter().filter(|l| mine.contains(&l.id)).collect();
        (!all.is_empty()).then(|| {
            // As many as fit on the line; the menu has all of them.
            let most = if shared.narrow { 3 } else { 6 };
            let more = (all.len() > most).then(|| say(format!("+{}", all.len() - most), 13.0, 600.0, shared.look.ink2));
            row()
                .wide()
                .gap(6.0)
                .inset(0.0, 10.0, 0.0, 0.0)
                .with_all(all.into_iter().take(most).map(|l| {
                    parts::label_chip(&shared.look, &l.name, l.colour, 26.0)
                        .shrink()
                        .on_click(Msg::Above(Above::Labels(ids.to_vec(), 0.0, 0.0)))
                        .name(format!("Label {}", l.name))
                }))
                .maybe(more)
        })
    }

    /// Everything about the mail that is open, with its buttons.
    pub fn view(&mut self, shared: &Shared, width: f32, waker: &Waker<News>, cx: &mut Cx<Msg>) -> El<Msg> {
        let look = &shared.look;
        self.prepare(shared, waker, width, cx);
        if self.open.is_none() && self.shown.is_empty() && self.line.is_none() {
            return nothing(shared);
        }
        let head = self.shown.first().map(|s| &s.message.summary).or(self.line.as_deref());
        let Some(head) = head else {
            return column().wide().tall().fill(look.paper);
        };
        let ids: Vec<i64> = match &self.line {
            Some(line) if self.shown.is_empty() => line.mails.clone(),
            _ => self.shown.iter().map(|s| s.message.summary.id).collect(),
        };
        let starred = self.shown.iter().any(|s| s.message.summary.flags.flagged())
            || (self.shown.is_empty() && head.flags.flagged());
        let last = self.shown.last().map_or(head.id, |s| s.message.summary.id);
        let subject = if head.subject.is_empty() { "(no subject)" } else { head.subject.as_str() };
        let key = scroller(self.open.unwrap_or(head.id));
        let side = if shared.narrow { 20.0 } else { 28.0 };
        let mut body = column().wide().with(
            column()
                .wide()
                .inset(side, if shared.narrow { 4.0 } else { 6.0 }, side, 12.0)
                .with(title(subject, if shared.narrow { 23.0 } else { 27.0 }, look.ink, 0).role(Kind::Heading))
                .maybe(self.labels(shared, head, &ids)),
        );
        if self.shown.is_empty() {
            body = body.with(self.waiting(shared, head, side, cx));
        } else if self.shown.len() == 1 {
            body = body.with(self.alone(&self.shown[0], shared, width, side, cx));
        } else {
            body = body.with(self.together(shared, width, side, cx));
        }
        body = body.with(stack().h(if shared.narrow { 24.0 } else { 40.0 }));
        let bar = if shared.narrow {
            self.phone_bar(shared, ids.clone(), starred, last, cx)
        } else {
            self.bar(shared, ids.clone(), starred, last, width)
        };
        let below = if shared.narrow {
            self.phone_answers(shared, last, cx)
        } else if self.shown.len() > 1 {
            self.quick_answer(shared, last)
        } else {
            stack().h(0.0)
        };
        column().wide().tall().fill(look.paper).with(bar).with(scroll(key, look.paper, body)).with(below)
    }

    /// In a small window only what is needed most; the menu has the rest.
    fn bar(&self, shared: &Shared, ids: Vec<i64>, starred: bool, last: i64, width: f32) -> El<Msg> {
        let look = &shared.look;
        let (roomy, some) = (width >= 560.0, width >= 440.0);
        let button = |sign, name: &str, then| icon_button(look, sign, name, 40.0, then);
        row()
            .wide()
            .h(56.0)
            .inset(16.0, 0.0, if width >= 560.0 { 28.0 } else { 16.0 }, 0.0)
            .gap(2.0)
            .with(button(icons::ARCHIVE, "Archive", Msg::Put(Role::Archive, ids.clone())))
            .with(button(icons::TRASH_2, "Move to Trash", Msg::Put(Role::Trash, ids.clone())))
            .maybe(some.then(|| {
                button(icons::FOLDER_INPUT, "Move to a folder", Msg::Above(Above::Folders(ids.clone(), 0.0, 0.0)))
            }))
            .maybe(some.then(|| button(icons::TAG, "Labels", Msg::Above(Above::Labels(ids.clone(), 0.0, 0.0)))))
            .maybe(some.then(|| button(icons::MAIL, "Mark as unread", Msg::Seen(ids.clone(), false))))
            .with(star(look, starred, ids, 40.0))
            .with(space())
            .maybe(roomy.then(|| button(icons::REPLY_ALL, "Reply to all", Msg::Reply(last, true))))
            .maybe(roomy.then(|| button(icons::FORWARD, "Forward", Msg::Forward(last))))
            .with(button(icons::ELLIPSIS, "More", Msg::Above(Above::More(last, 0.0, 0.0))))
            .with(stack().w(8.0))
            .with(main_button(look, Some(icons::REPLY), "Reply", Msg::Reply(last, false)))
    }

    fn phone_bar(&self, shared: &Shared, ids: Vec<i64>, starred: bool, last: i64, cx: &Cx<Msg>) -> El<Msg> {
        let look = &shared.look;
        let button = |sign, name: &str, then| icon_button(look, sign, name, 48.0, then);
        column().wide().inset(6.0, cx.safe[1], 6.0, 0.0).with(
            row()
                .wide()
                .h(56.0)
                .with(button(icons::ARROW_LEFT, "Back", Msg::Back))
                .with(space())
                .with(button(icons::ARCHIVE, "Archive", Msg::Put(Role::Archive, ids.clone())))
                .with(button(icons::TRASH_2, "Move to Trash", Msg::Put(Role::Trash, ids.clone())))
                .with(star(look, starred, ids, 48.0))
                .with(button(icons::ELLIPSIS_VERTICAL, "More", Msg::Above(Above::More(last, 0.0, 0.0)))),
        )
    }

    fn phone_answers(&self, shared: &Shared, last: i64, cx: &Cx<Msg>) -> El<Msg> {
        let look = &shared.look;
        let other = |sign, name: &str, then| {
            stack()
                .middle()
                .size(54.0, 48.0)
                .round(14.0)
                .edge(look.line)
                .fill(look.paper)
                .hover(look.field)
                .with(icon(sign, 20.0, look.ink))
                .on_click(then)
                .name(name)
        };
        row()
            .wide()
            .gap(8.0)
            .inset(20.0, 10.0, 20.0, 10.0 + cx.safe[3])
            .fill(look.paper)
            .line_top(look.line)
            .with(
                row()
                    .wide()
                    .h(48.0)
                    .round(14.0)
                    .gap(8.0)
                    .justify(Side::Middle)
                    .fill(look.lead)
                    .with(icon(icons::REPLY, 20.0, look.on_lead).stroke(2.0))
                    .with(say("Reply", 15.0, 650.0, look.on_lead))
                    .on_click(Msg::Reply(last, false))
                    .name("Reply"),
            )
            .with(other(icons::REPLY_ALL, "Reply to all", Msg::Reply(last, true)))
            .with(other(icons::FORWARD, "Forward", Msg::Forward(last)))
    }

    fn quick_answer(&self, shared: &Shared, last: i64) -> El<Msg> {
        let look = &shared.look;
        let mut names: Vec<String> = Vec::new();
        for s in self.shown.iter().rev() {
            let from = &s.message.summary;
            if !shared.is_me(&from.from_address) {
                let name = present::first_name(present::called(&from.from_name, &from.from_address)).to_owned();
                if !names.contains(&name) {
                    names.push(name);
                }
            }
        }
        names.truncate(3);
        let to = match names.as_slice() {
            [] => "Reply".into(),
            [one] => format!("Reply to {one}"),
            [first @ .., last] => format!("Reply to {} and {last}", first.join(", ")),
        };
        let me = shared.accounts.first();
        column().wide().inset(20.0, 10.0, 20.0, 14.0).fill(look.paper).line_top(look.line).with(
            row()
                .wide()
                .h(48.0)
                .round(14.0)
                .fill(look.list)
                .edge(look.line)
                .hover(look.field)
                .gap(10.0)
                .inset(14.0, 0.0, 10.0, 0.0)
                .maybe(me.map(|a| face(shared, &a.name, &a.email, &a.email, false, 30.0)))
                .with(say(to.as_str(), 14.5, 450.0, look.ink2))
                .with(space())
                .with(icon(icons::REPLY_ALL, 18.0, look.ink2))
                .on_click(Msg::Reply(last, true))
                .name(to),
        )
    }

    /// Who it is from, and the shapes of what is still on its way.
    fn waiting(&self, shared: &Shared, head: &Summary, side: f32, cx: &mut Cx<Msg>) -> El<Msg> {
        let look = &shared.look;
        let pulse = (cx.now() * std::f64::consts::PI / 0.9).sin().abs() as f32;
        cx.memory.again();
        let bone = |w: Len| parts::bone(look, w, 12.0, pulse);
        column().wide().inset(side, 0.0, side, 0.0).with(who(shared, head, 44.0, &[], &[], None)).with(
            column()
                .wide()
                .gap(12.0)
                .inset(0.0, 34.0, 0.0, 0.0)
                .with(bone(Len::Fill(1.0)))
                .with(bone(Len::Fill(1.0)))
                .with(bone(Len::Px(220.0)))
                .with(stack().h(8.0))
                .with(parts::bone(look, Len::Fill(1.0), 180.0, pulse).round(16.0)),
        )
    }

    /// The only mail of its conversation. A designed one gets the whole width.
    fn alone(&self, shown: &Shown, shared: &Shared, width: f32, side: f32, cx: &mut Cx<Msg>) -> El<Msg> {
        let look = &shared.look;
        let m = &shown.message;
        let designed = shown.designed();
        let notes = quiet(shown, shared, m);
        let pictures = photos(m, shared, (width - 2.0 * side).min(560.0));
        let chips = designed.then(|| chips(m, shared));
        let mut out = column().wide().with(
            column()
                .wide()
                .inset(side, 0.0, side, 14.0)
                .with(who(shared, &m.summary, 44.0, &m.to, &m.cc, Some(shown.details)))
                .maybe(shown.details.then(|| details(m, look)))
                .maybe(notes)
                .maybe(chips.flatten()),
        );
        let page = self.page(shown, shared, cx);
        if designed {
            let back = shown.facts().map_or(look.field, |f| f.backdrop);
            let edge = if shared.narrow { 10.0 } else { 20.0 };
            out =
                out.with(column().wide().inset(edge, 0.0, edge, 0.0).with(
                    framed(column().wide().fill(back).round(20.0).clip().corners(look.paper), shared).with(page),
                ));
            return out.maybe(pictures.map(|p| stack().wide().inset(side, 16.0, side, 0.0).with(p)));
        }
        out.with(
            column()
                .wide()
                .inset(side, 6.0, side, 0.0)
                .with(page)
                .maybe(pictures)
                .maybe(files(m, shared))
                .maybe(older(shown, look)),
        )
    }

    fn together(&self, shared: &Shared, width: f32, side: f32, cx: &mut Cx<Msg>) -> El<Msg> {
        let look = &shared.look;
        let mut names: Vec<&str> = Vec::new();
        for s in &self.shown {
            let from = &s.message.summary;
            let name = if shared.is_me(&from.from_address) {
                "you"
            } else {
                present::first_name(present::called(&from.from_name, &from.from_address))
            };
            if !names.contains(&name) {
                names.push(name);
            }
        }
        // "you" reads better at the end.
        names.sort_by_key(|n| *n == "you");
        let between = match names.as_slice() {
            [] => String::new(),
            [one] => format!("from {one}"),
            [first @ .., last] => format!("between {} and {last}", first.join(", ")),
        };
        let note = format!("{} mails {between}", self.shown.len());
        let indent = if shared.narrow { 0.0 } else { 48.0 };
        let mut out = column()
            .wide()
            .inset(side, 0.0, side, 0.0)
            .with(row().wide().inset(0.0, 0.0, 0.0, 12.0).with(say(note, 13.0, 450.0, look.ink2)));
        for shown in &self.shown {
            let m = &shown.message;
            let id = m.summary.id;
            out = out.with(line(look));
            if shown.folded {
                let when = match present::local(m.summary.date) {
                    Some(time) if shared.narrow => present::short_time(time, Local::now()),
                    _ => present::time_and_day(m.summary.date, Local::now()),
                };
                let name = name_of(&m.summary, shared);
                out = out.with(
                    row()
                        .wide()
                        .h(62.0)
                        .gap(12.0)
                        .round(12.0)
                        .hover(look.list)
                        .with(face(
                            shared,
                            &m.summary.from_name,
                            &m.summary.from_address,
                            &m.summary.account,
                            m.summary.bulk,
                            36.0,
                        ))
                        .with(say(name.as_str(), 14.5, 650.0, look.ink).most_wide(if shared.narrow {
                            140.0
                        } else {
                            240.0
                        }))
                        .with(say(m.summary.snippet.as_str(), 13.5, 400.0, look.ink2).wide().shrink())
                        .with(say(when, 13.0, 450.0, look.ink2))
                        .on_click(Msg::Fold(id))
                        .name(format!("Show the mail from {name}")),
                );
                continue;
            }
            let designed = shown.designed();
            let page = self.page(shown, shared, cx);
            let page = if designed {
                let back = shown.facts().map_or(look.field, |f| f.backdrop);
                // The frame reaches further out than the words around it.
                let reach = side - if shared.narrow { 10.0 } else { 20.0 };
                stack().wide().h(page_height(shown) + 12.0).with(
                    column()
                        .w(width - 2.0 * (side - reach))
                        .fill(back)
                        .round(16.0)
                        .clip()
                        .corners(look.paper)
                        .with(page)
                        .place(Side::Start, Side::Start)
                        .offset(-reach, 8.0),
                )
            } else {
                column().wide().inset(indent, 6.0, 0.0, 0.0).with(page)
            };
            let room = (width - 2.0 * side - indent).min(560.0);
            let rest = column()
                .wide()
                .inset(indent, 0.0, 0.0, 14.0)
                .maybe(photos(m, shared, room))
                .maybe(files(m, shared))
                .maybe(older(shown, look));
            out = out.with(
                column()
                    .wide()
                    .inset(0.0, 13.0, 0.0, 0.0)
                    .with(
                        who(shared, &m.summary, 36.0, &m.to, &m.cc, Some(shown.details))
                            .on_click(Msg::Fold(id))
                            .role(Kind::None)
                            .pointer(Pointer::Arrow)
                            .no_focus(),
                    )
                    .maybe(shown.details.then(|| stack().wide().inset(indent, 0.0, 0.0, 0.0).with(details(m, look))))
                    .maybe(quiet(shown, shared, m).map(|q| stack().wide().inset(indent, 0.0, 0.0, 0.0).with(q)))
                    .with(page)
                    .with(rest),
            );
        }
        out
    }

    /// The mail itself.
    fn page(&self, shown: &Shown, shared: &Shared, cx: &mut Cx<Msg>) -> El<Msg> {
        let look = &shared.look;
        let id = shown.message.summary.id;
        let Some(tiles) = &shown.tiles else {
            let pulse = (cx.now() * std::f64::consts::PI / 0.9).sin().abs() as f32;
            cx.memory.again();
            let bone = |w: Len| parts::bone(look, w, 12.0, pulse);
            return column()
                .wide()
                .gap(12.0)
                .pad(if shown.designed() { 24.0 } else { 0.0 })
                .h(200.0)
                .with(bone(Len::Fill(1.0)))
                .with(bone(Len::Fill(1.0)))
                .with(bone(Len::Px(200.0)));
        };
        let (width, height) = (tiles.borrow().facts.width, tiles.borrow().facts.height);
        let pointer = self.over.filter(|(on, _)| *on == shown.page).map_or(Pointer::Arrow, |(_, p)| p);
        pane(Rc::new(pages::Shown(tiles.clone())))
            .size(width, height)
            .on_touch(move |touch| Some(Msg::OnPage(id, touch)))
            .pointer(pointer)
            .key(key_of(("page", id)))
            .role(Kind::Mail)
            .name(shown.message.text.chars().take(2000).collect::<String>())
    }
}

/// A thin line around a mail, where there is room to spare.
fn framed(frame: El<Msg>, shared: &Shared) -> El<Msg> {
    if shared.narrow { frame } else { frame.edge(shared.look.line) }
}

fn page_height(shown: &Shown) -> f32 {
    shown.facts().map_or(200.0, |f| f.height)
}

/// What the app has to do for a mail.
pub enum Heard {
    Follow(String),
    Copy(String),
}

fn unpacker(waker: Waker<News>) -> Sender<Packed> {
    let (sender, packed) = channel::<Packed>();
    let work = move || {
        for (page, address, bytes, wide) in packed {
            let ready = bytes.map(|b| Ready::unpack(&b, wide)).unwrap_or_default();
            waker.tell(News::Unpacked(Unpacked { page, address, ready }));
        }
    };
    let _ = std::thread::Builder::new().name("mail-pictures".into()).stack_size(4 << 20).spawn(work);
    sender
}

/// Asks the engine for the pictures of a page. Those from the internet only
/// when that is wanted, and never by itself for junk.
fn ask_pictures(shown: &mut Shown, wanted: Vec<(String, u32)>, shared: &Shared) {
    let id = shown.message.summary.id;
    let outside = shown.fetches || (shared.choices.fetch != Fetch::Never && !is_junk(&shown.message.summary, shared));
    for (address, wide) in wanted {
        let key = match address.strip_prefix("cid:") {
            Some(cid) => format!("cid:{id}:{cid}"),
            None => address.clone(),
        };
        if key.starts_with("cid:") || outside {
            let account = shown.message.summary.account.clone();
            shared.engine.send(Command::Picture { key: key.clone(), account });
        }
        shown.waits.insert(key, (address, wide));
    }
}

fn is_junk(summary: &Summary, shared: &Shared) -> bool {
    shared.folders.iter().any(|f| f.account == summary.account && f.display == summary.folder && f.role == "junk")
}

fn star(look: &Look, on: bool, ids: Vec<i64>, size: f32) -> El<Msg> {
    let drawn = if size > 44.0 { 22.0 } else { 18.0 };
    let ink = if on {
        look.star
    } else if size > 44.0 {
        look.ink
    } else {
        look.ink2
    };
    stack()
        .middle()
        .size(size, size)
        .round(if size > 44.0 { size / 2.0 } else { 10.0 })
        .hover(look.field)
        .with(icon(icons::STAR, drawn, ink).filled(on))
        .on_click(Msg::Star(ids, !on))
        .role(Kind::Switch(on))
        .name("Star")
}

fn name_of(summary: &Summary, shared: &Shared) -> String {
    if shared.is_me(&summary.from_address) {
        "You".into()
    } else {
        present::called(&summary.from_name, &summary.from_address).to_owned()
    }
}

/// The sender, the receivers and the time.
fn who(
    shared: &Shared,
    s: &Summary,
    size: f32,
    to: &[(String, String)],
    cc: &[(String, String)],
    details: Option<bool>,
) -> El<Msg> {
    let look = &shared.look;
    let all: Vec<(String, String)> = to.iter().chain(cc).cloned().collect();
    let me = shared.my_addresses();
    let receivers = present::receivers(&all, &me);
    let large = size > 40.0;
    let name = name_of(s, shared);
    let address = (large && !shared.narrow && !s.from_name.is_empty())
        .then(|| say(s.from_address.as_str(), 13.0, 400.0, look.ink2).shrink());
    let sign = if details == Some(true) { icons::CHEVRON_UP } else { icons::CHEVRON_DOWN };
    let to = details.map(|_| {
        row()
            .gap(4.0)
            .round(6.0)
            .hover(look.field)
            .with(say(format!("to {receivers}"), 13.0, 400.0, look.ink2).shrink())
            .with(icon(sign, 13.0, look.ink2))
            .on_click(Msg::Details(s.id))
            .name("Who it is from and to")
    });
    let files = s.attached.len();
    let clip = (!large && files > 0).then(|| {
        row().gap(3.0).with(icon(icons::PAPERCLIP, 14.0, look.ink2)).with(say(
            files.to_string(),
            13.0,
            450.0,
            look.ink2,
        ))
    });
    row()
        .wide()
        .gap(12.0)
        .with(parts::face_of(shared, &s.from_name, &s.from_address, &s.account, s.bulk, size, !is_junk(s, shared)))
        .with(
            column()
                .wide()
                .shrink()
                .with(
                    row()
                        .wide()
                        .gap(6.0)
                        .with(say(name, if large { 15.0 } else { 14.5 }, 650.0, look.ink).shrink())
                        .maybe(address),
                )
                .maybe(to),
        )
        .maybe(clip)
        .with(say(present::time_and_day(s.date, Local::now()), 13.0, 450.0, look.ink2))
}

fn details(m: &Message, look: &Look) -> El<Msg> {
    let list = |people: &[(String, String)]| {
        let each = people.iter().map(|(n, a)| if n.is_empty() { a.clone() } else { format!("{n} <{a}>") });
        each.collect::<Vec<_>>().join(", ")
    };
    let s = &m.summary;
    let from = list(&[(s.from_name.clone(), s.from_address.clone())]);
    let lines = [
        ("From", from),
        ("To", list(&m.to)),
        ("Cc", list(&m.cc)),
        ("Date", present::long_time(s.date)),
        ("In", format!("{} at {}", present::folder(&s.folder), s.account)),
    ];
    column().wide().inset(0.0, 10.0, 0.0, 0.0).with(
        column().wide().gap(4.0).pad(14.0).round(12.0).fill(look.list).edge(look.line).with_all(
            lines.into_iter().filter(|(_, text)| !text.is_empty()).map(|(name, text)| {
                row()
                    .wide()
                    .align(Side::Start)
                    .gap(12.0)
                    .with(stack().w(44.0).with(say(name, 13.0, 600.0, look.ink2)))
                    .with(tell(text, 13.0, 450.0, look.ink, 18.0, 0).wide())
            }),
        ),
    )
}

/// One quiet line about pictures.
fn quiet(shown: &Shown, shared: &Shared, m: &Message) -> Option<El<Msg>> {
    let look = &shared.look;
    let blocked = shown.facts()?.blocked;
    let outside = shown.waits.values().any(|(a, _)| a.starts_with("http"));
    let held = outside && !shown.fetches && (shared.choices.fetch == Fetch::Never || is_junk(&m.summary, shared));
    if m.partial {
        return Some(note(look, icons::CLOCK, "This mail is long. The rest is on its way."));
    }
    if held {
        return Some(note(look, icons::IMAGE, "Pictures from the internet are not shown.").with(text_button(
            look,
            None,
            "Show them",
            Msg::ShowPictures(m.summary.id),
        )));
    }
    let text = match blocked {
        0 => return None,
        1 => "Pictures shown. 1 tracking picture blocked.".into(),
        n => format!("Pictures shown. {n} tracking pictures blocked."),
    };
    Some(note(look, icons::SHIELD_CHECK, &text))
}

fn note(look: &Look, sign: lightmail_kit::Icon, text: &str) -> El<Msg> {
    row()
        .wide()
        .gap(7.0)
        .inset(0.0, 12.0, 0.0, 0.0)
        .with(icon(sign, 15.0, look.ok).stroke(2.0))
        .with(say(text, 12.5, 450.0, look.ink2).shrink())
}

fn is_photo(file: &lightmail_core::parse::Attachment) -> bool {
    !file.inline && present::file(&file.name, &file.kind).1 == FileKind::Picture
}

/// The attached pictures as one tile, the first one largest.
fn photos(m: &Message, shared: &Shared, room: f32) -> Option<El<Msg>> {
    let look = &shared.look;
    let id = m.summary.id;
    let all: Vec<(usize, u64)> =
        m.attachments.iter().enumerate().filter(|(_, f)| is_photo(f)).map(|(i, f)| (i, f.size)).collect();
    if all.is_empty() {
        return None;
    }
    let gap = 6.0;
    let account = &m.summary.account;
    let show = |nth: usize, w: f32, h: f32| {
        let (index, _) = all[nth];
        let kind = if w > 200.0 { "file" } else { "thumb" };
        let mut one = tile(shared, &format!("{kind}:{id}:{index}"), account, w, h, 0.0);
        if nth == 4 && all.len() > 5 {
            one = one.with(stack().size(w, h).middle().fill([10, 6, 16, 148]).with(say(
                format!("+{}", all.len() - 4),
                20.0,
                650.0,
                [255; 4],
            )));
        }
        one.on_click(Msg::Above(Above::Gallery(id, index)))
            .name(m.attachments[index].name.as_str())
            .pointer(Pointer::Hand)
    };
    let half = (room - gap) / 2.0;
    let grid: El<Msg> = match all.len() {
        1 => show(0, room.min(420.0), (room.min(420.0) * 0.62).round()),
        2 => row().gap(gap).with(show(0, half, 176.0)).with(show(1, half, 176.0)),
        3 => row()
            .gap(gap)
            .align(Side::Start)
            .with(show(0, half, 176.0))
            .with(column().gap(gap).with(show(1, half, 85.0)).with(show(2, half, 85.0))),
        4 => {
            let high = (half * 0.66).round().clamp(130.0, 200.0);
            column()
                .gap(gap)
                .with(row().gap(gap).with(show(0, half, high)).with(show(1, half, high)))
                .with(row().gap(gap).with(show(2, half, high)).with(show(3, half, high)))
        }
        _ => {
            let small = ((room - 2.0 * gap) / 4.0).floor();
            let large = room - 2.0 * gap - 2.0 * small;
            row()
                .gap(gap)
                .align(Side::Start)
                .with(show(0, large, 176.0))
                .with(column().gap(gap).with(show(1, small, 85.0)).with(show(3, small, 85.0)))
                .with(column().gap(gap).with(show(2, small, 85.0)).with(show(4, small, 85.0)))
        }
    };
    let bytes: u64 = all.iter().map(|(_, size)| size).sum();
    let count = if all.len() == 1 { "1 photo".into() } else { format!("{} photos", all.len()) };
    let below = row()
        .gap(4.0)
        .inset(0.0, 6.0, 0.0, 0.0)
        .with(say(format!("{count}, {}", present::size(bytes)), 13.0, 450.0, look.ink2))
        .with(text_button(look, Some(icons::IMAGES), "Open", Msg::Above(Above::Gallery(id, all[0].0))))
        .with(text_button(
            look,
            Some(icons::DOWNLOAD),
            if all.len() > 1 { "Save all" } else { "Save" },
            Msg::SaveAll(id),
        ));
    let grid = column().round(14.0).clip().corners(look.paper).with(grid);
    Some(column().wide().inset(0.0, 12.0, 0.0, 0.0).with(grid).with(below))
}

/// The other files, with a look at the first page where that is possible.
fn files(m: &Message, shared: &Shared) -> Option<El<Msg>> {
    let look = &shared.look;
    let id = m.summary.id;
    let all: Vec<usize> =
        (0..m.attachments.len()).filter(|i| !m.attachments[*i].inline && !is_photo(&m.attachments[*i])).collect();
    if all.is_empty() {
        return None;
    }
    let one = |index: usize| {
        let file = &m.attachments[index];
        let (_, kind) = present::file(&file.name, &file.kind);
        let sheet = if kind == FileKind::Pdf && file.size < 12_000_000 {
            let key = format!("file:{id}:{index}");
            stack().size(88.0, 112.0).round(4.0).fill([255; 4]).edge(look.line).middle().with(
                if shared.pictures.is_missing(&key) {
                    parts::file_sign(&file.name, &file.kind)
                } else {
                    tile(shared, &key, &m.summary.account, 86.0, 110.0, 3.0)
                },
            )
        } else {
            stack()
                .size(56.0, 56.0)
                .round(10.0)
                .fill(look.field)
                .middle()
                .with(parts::file_sign(&file.name, &file.kind))
        };
        row().wide().most_wide(560.0).gap(16.0).pad(12.0).round(14.0).fill(look.list).edge(look.line).with(sheet).with(
            column()
                .wide()
                .with(tell(file.name.as_str(), 14.5, 650.0, look.ink, 20.0, 2))
                .with(say(present::size(file.size), 13.0, 450.0, look.ink2))
                .with(stack().h(8.0))
                .with(
                    row()
                        .gap(8.0)
                        .with(parts::button(look, None, "Open", Msg::OpenFile(id, index)).h(34.0))
                        .with(text_button(look, Some(icons::DOWNLOAD), "Save", Msg::SaveFile(id, index))),
                ),
        )
    };
    Some(column().wide().gap(8.0).inset(0.0, 12.0, 0.0, 0.0).with_all(all.into_iter().map(one)))
}

/// The files of a designed mail, as small labels above it.
fn chips(m: &Message, shared: &Shared) -> Option<El<Msg>> {
    let look = &shared.look;
    let id = m.summary.id;
    let all: Vec<El<Msg>> = (0..m.attachments.len())
        .filter(|i| !m.attachments[*i].inline && !is_photo(&m.attachments[*i]))
        .map(|i| {
            let f = &m.attachments[i];
            row()
                .gap(2.0)
                .with(
                    parts::file_chip(look, &f.name, &f.kind, &present::size(f.size), 260.0)
                        .hover(look.field)
                        .on_click(Msg::OpenFile(id, i))
                        .name(format!("Open {}", f.name)),
                )
                .with(icon_button(look, icons::DOWNLOAD, &format!("Save {}", f.name), 28.0, Msg::SaveFile(id, i)))
        })
        .collect();
    if all.is_empty() {
        return None;
    }
    let all = row().gap(8.0).with_all(all);
    Some(column().wide().inset(0.0, 12.0, 0.0, 0.0).with(scroll_sideways(key_of(("files of", id)), look.paper, all)))
}

/// Opens the older mail that an answer repeats.
fn older(shown: &Shown, look: &Look) -> Option<El<Msg>> {
    let folded = shown.facts()?.folded;
    folded.then(|| {
        row().inset(0.0, 10.0, 0.0, 0.0).with(
            row()
                .h(26.0)
                .pads(10.0, 0.0)
                .round(13.0)
                .fill(look.field)
                .hover(look.line)
                .with(icon(icons::ELLIPSIS, 16.0, look.ink2))
                .on_click(Msg::Unquote(shown.message.summary.id))
                .name("Show the earlier mail"),
        )
    })
}

/// When no mail is open.
fn nothing(shared: &Shared) -> El<Msg> {
    let look = &shared.look;
    column().wide().tall().fill(look.paper).middle().with(crate::inbox::envelope(look)).with(stack().h(18.0)).with(say(
        "Choose a mail to read",
        15.0,
        500.0,
        look.ink2,
    ))
}
