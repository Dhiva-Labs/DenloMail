//! The list of mails: what is in it, and how it is drawn. Only the lines that
//! can be seen exist, so a long list costs as much as a short one.

use crate::look::{Look, say, tell, title};
use crate::parts::{self, face, file_chip, icon_button, tag, tile};
use crate::present::{self, FileKind};
use crate::shared::{Fetch, Input, Shared};
use crate::{Above, Msg, Place};
use chrono::Local;
use denlomail_core::imap_client::Role;
use denlomail_core::parse::Tag;
use denlomail_core::store::{List, Only, Summary};
use denlomail_core::tabs::Tab;
use denlomail_engine::{Command, Event, View};
use denlomail_kit::node::{El, Len, Pull, Role as Kind, column, icon, row, scroll, scroll_sideways, space, stack};
use denlomail_kit::stage::{Curve, Cx, Keyboard};
use denlomail_kit::text::{Side, key_of};
use denlomail_kit::{Icon, icons};
use std::rc::Rc;

/// Lines fetched at a time while scrolling.
const PAGE: u32 = 200;
/// The height of the line that says what is new in the other tabs.
const OTHERS: f32 = 74.0;
/// The height of the picture on top of an offer.
const POSTER: f32 = 96.0;
/// Drawn above and below what can be seen, in logical pixels.
const SPARE: f32 = 620.0;

/// The first lines of a list that was looked at, and whether there are more.
type Kept = ((Place, Tab), Vec<Rc<Summary>>, bool);

/// Where a line was that is being closed up.
struct Gap {
    /// The line that follows it.
    before: Option<i64>,
    height: f32,
    key: u64,
    until: f64,
}

pub struct Inbox {
    pub place: Place,
    /// Which part of the inbox is shown.
    pub tab: Tab,
    /// Only this account's mail.
    pub account: Option<String>,
    pub words: Input,
    /// The latest change of the words, so only the last one is looked up.
    pub typed: u64,
    only: Only,
    count: u32,
    more: bool,
    asked: bool,
    lines: Vec<Rc<Summary>>,
    /// The lists of places that were looked at, so they are there at once when
    /// someone comes back.
    kept: Vec<Kept>,
    /// Since when the engine is asked for a list that isn't here yet.
    since: Option<f64>,
    gaps: Vec<Gap>,
    /// Whether the engine has answered for this place.
    known: bool,
    pub busy: bool,
    pub synced: Option<i64>,
    pub trouble: Option<String>,
    /// A finger pulled the list down far enough to ask for new mail.
    armed: bool,
    shown_words: String,
    /// The heading of what is at the top of the list now.
    under: String,
}

/// The name the list scrolls under. Each place has its own.
fn scroller(place: &Place, tab: Tab) -> u64 {
    match place {
        Place::Role(role) if tab != Tab::Primary => key_of(("list", role.as_str(), tab.number())),
        Place::Role(role) => key_of(("list", role.as_str())),
        Place::Starred => key_of("starred list"),
        Place::Folder(id) => key_of(("list", *id)),
        Place::Label(id) => key_of(("label list", *id)),
    }
}

/// The measures of a line, for a mouse and for a finger.
struct Sizes {
    face: f32,
    who: f32,
    subject: f32,
    words: f32,
    line1: f32,
    line2: f32,
    line3: f32,
    most_lines: u16,
    strips: bool,
}

impl Sizes {
    fn of(shared: &Shared) -> Self {
        let small = shared.choices.compact;
        let (most_lines, strips) = if small { (1, false) } else { (2, true) };
        if shared.narrow {
            Sizes {
                face: if small { 38.0 } else { 44.0 },
                who: 16.0,
                subject: 15.0,
                words: 14.0,
                line1: 22.0,
                line2: 21.0,
                line3: 19.0,
                most_lines,
                strips,
            }
        } else {
            Sizes {
                face: if small { 34.0 } else { 40.0 },
                who: 14.5,
                subject: 14.0,
                words: 13.0,
                line1: 20.0,
                line2: 20.0,
                line3: 18.0,
                most_lines,
                strips,
            }
        }
    }
}

/// What a line shows besides its words.
#[derive(Default)]
struct Extras {
    pictures: Vec<(usize, String)>,
    more_pictures: usize,
    files: Vec<(String, String, u64)>,
    cover: Option<String>,
    /// Names and colours.
    labels: Vec<(String, u8)>,
    more_labels: usize,
}

impl Inbox {
    pub fn new() -> Self {
        Inbox {
            place: Place::Role("inbox".into()),
            tab: Tab::Primary,
            account: None,
            words: Input::new("search"),
            typed: 0,
            only: Only::All,
            count: PAGE,
            more: false,
            asked: false,
            lines: Vec::new(),
            kept: Vec::new(),
            since: None,
            gaps: Vec::new(),
            known: false,
            busy: false,
            synced: None,
            trouble: None,
            armed: false,
            shown_words: String::new(),
            under: String::new(),
        }
    }

    pub fn only(&self) -> Only {
        self.only
    }

    pub fn is_searching(&self) -> bool {
        !self.shown_words.trim().is_empty()
    }

    fn view_now(&self, shared: &Shared) -> View {
        let list = match self.is_searching() {
            true => List::Search(self.shown_words.trim().to_owned()),
            false if self.has_tabs(shared) => List::Tab(self.tab),
            false => self.place.list(),
        };
        // Drafts and search results are single mails.
        let threads = shared.choices.threads && !self.is_searching() && !self.place.is("drafts");
        View { list, only: self.only, threads, account: self.account.clone() }
    }

    pub fn ask(&mut self, shared: &Shared) {
        shared.engine.send(Command::Show(self.view_now(shared), self.count));
    }

    /// Whether the inbox is shown, and in tabs.
    pub fn has_tabs(&self, shared: &Shared) -> bool {
        shared.choices.tabs && self.place.is("inbox") && !self.is_searching()
    }

    pub fn go(&mut self, place: Place, shared: &Shared, cx: &mut Cx<Msg>) {
        self.go_to(place, Tab::Primary, shared, cx);
    }

    pub fn go_to(&mut self, place: Place, tab: Tab, shared: &Shared, cx: &mut Cx<Msg>) {
        let same = place == self.place && tab == self.tab && !self.is_searching();
        if !same && self.known && !self.is_searching() && self.only == Only::All && self.account.is_none() {
            let first = self.lines.iter().take(PAGE as usize).cloned().collect();
            let here = (self.place.clone(), self.tab);
            self.kept.retain(|(there, ..)| *there != here);
            self.kept.push((here, first, self.more || self.lines.len() > PAGE as usize));
            if self.kept.len() > 10 {
                self.kept.remove(0);
            }
        }
        (self.place, self.tab) = (place, tab);
        self.only = Only::All;
        self.words.set("");
        self.shown_words.clear();
        if !same {
            let kept = self.kept.iter().find(|((p, t), ..)| *p == self.place && *t == self.tab);
            let kept = kept.filter(|_| self.account.is_none());
            (self.lines, self.more, self.known) = match kept {
                Some((_, lines, more)) => (lines.clone(), *more, true),
                None => (Vec::new(), false, false),
            };
        }
        (self.count, self.trouble) = (PAGE, None);
        self.gaps.clear();
        cx.memory.scroll_to(scroller(&self.place, self.tab), 0.0, same);
        if shared.narrow && self.has_tabs(shared) {
            // The chosen one in the middle, as far as there are others beside it.
            let wide = |t: &Tab| 62.0 + tab_name(*t).len() as f32 * 8.2;
            let before: f32 = Tab::ALL.iter().take_while(|t| **t != tab).map(wide).sum();
            let middle = before - (cx.size.0 - 40.0 - wide(&tab)) / 2.0;
            cx.memory.scroll_to(key_of("tabs"), middle.max(0.0), true);
        }
        self.ask(shared);
    }

    pub fn narrow(&mut self, only: Only, shared: &Shared, cx: &mut Cx<Msg>) {
        (self.only, self.count, self.known) = (only, PAGE, false);
        cx.memory.scroll_to(scroller(&self.place, self.tab), 0.0, false);
        self.ask(shared);
    }

    pub fn search(&mut self, shared: &Shared, cx: &mut Cx<Msg>) {
        self.shown_words = self.words.text();
        self.count = PAGE;
        cx.memory.scroll_to(scroller(&self.place, self.tab), 0.0, false);
        self.ask(shared);
    }

    pub fn more(&mut self, shared: &Shared) {
        if self.more && !self.asked {
            (self.asked, self.count) = (true, self.count + PAGE);
            self.ask(shared);
        }
    }

    pub fn hear(&mut self, event: &Event, shared: &Shared, cx: &mut Cx<Msg>) {
        let Event::List { view, mails, more } = event else { return };
        // An answer to a question nobody asks any more.
        if *view != self.view_now(shared) {
            return;
        }
        let _ = cx;
        let gone = |m: &Summary| m.mails.iter().chain([&m.id]).any(|id| shared.away.contains_key(id));
        let fresh = mails.iter().filter(|m| !gone(m));
        // What didn't change is kept, so nothing is drawn again for it.
        self.lines = fresh
            .map(|m| match self.lines.iter().find(|old| old.id == m.id) {
                Some(old) if **old == *m => old.clone(),
                _ => Rc::new(m.clone()),
            })
            .collect();
        (self.more, self.asked, self.known) = (*more, false, true);
    }

    pub fn line(&self, id: i64) -> Option<&Rc<Summary>> {
        self.lines.iter().find(|l| l.id == id || l.mails.contains(&id))
    }

    /// The line to show after these are gone.
    pub fn neighbour(&self, ids: &[i64]) -> Option<i64> {
        let index = self.lines.iter().position(|l| ids.contains(&l.id))?;
        let after = self.lines[index..].iter().find(|l| !ids.contains(&l.id));
        after.or_else(|| self.lines[..index].last()).map(|l| l.id)
    }

    /// The line above or below this one, or the first.
    pub fn beside(&self, id: Option<i64>, step: isize) -> Option<i64> {
        let now = id.and_then(|id| self.lines.iter().position(|l| l.id == id || l.mails.contains(&id)));
        let next = now.map_or(Some(0), |i| i.checked_add_signed(step))?;
        self.lines.get(next).map(|l| l.id)
    }

    pub fn now_read(&mut self, id: i64) {
        self.mark(&[id], |line| line.flags = line.flags.with(denlomail_core::store::Flags::SEEN, true));
    }

    pub fn mark(&mut self, ids: &[i64], change: impl Fn(&mut Summary)) {
        for line in &mut self.lines {
            if ids.contains(&line.id) || line.mails.iter().any(|id| ids.contains(id)) {
                change(Rc::make_mut(line));
            }
        }
    }

    pub fn take_away(&mut self, ids: &[i64], cx: &mut Cx<Msg>) {
        let now = cx.now();
        for (i, line) in self.lines.iter().enumerate() {
            if ids.contains(&line.id) || line.mails.iter().any(|id| ids.contains(id)) {
                let before = self.lines[i + 1..].iter().find(|l| !ids.contains(&l.id)).map(|l| l.id);
                self.gaps.push(Gap {
                    before,
                    height: 0.0,
                    key: key_of(("gap", line.id, now.to_bits())),
                    until: now + 0.3,
                });
                let height = LAST_HEIGHTS.with_borrow(|h| h.get(&line.id).copied().unwrap_or(90.0));
                if let Some(gap) = self.gaps.last_mut() {
                    gap.height = height;
                }
            }
        }
        self.lines.retain(|l| !ids.contains(&l.id) && !l.mails.iter().any(|id| ids.contains(id)));
        cx.after(0.32, Msg::EndGap);
    }

    pub fn end_gaps(&mut self, cx: &mut Cx<Msg>) {
        let now = cx.now();
        self.gaps.retain(|g| g.until > now);
    }

    /// Scrolls so that this line can be seen.
    pub fn show(&self, id: i64, cx: &mut Cx<Msg>) {
        let key = scroller(&self.place, self.tab);
        let (offset, view) = cx.memory.scroll_of(key);
        let place = LAST_PLACES.with_borrow(|p| p.get(&id).copied());
        if let Some((top, height)) = place {
            if top < offset + 40.0 {
                cx.memory.scroll_to(key, (top - 40.0).max(0.0), true);
            } else if top + height > offset + view - 20.0 {
                cx.memory.scroll_to(key, top + height - view + 20.0, true);
            }
        }
    }

    fn extras(&self, line: &Summary, shared: &Shared, strips: bool) -> Extras {
        let (mut out, mut all) = (Extras::default(), 0);
        // Everything in the list of a label has it, so it needs no saying there.
        for label in shared.labels.iter().filter(|l| line.labels.contains(&l.id) && self.place != Place::Label(l.id)) {
            all += 1;
            if out.labels.len() < 2 || !strips {
                out.labels.push((label.name.clone(), label.colour));
            }
        }
        out.more_labels = all - out.labels.len();
        if !strips {
            return out;
        }
        for file in &line.attached {
            if present::file(&file.name, &file.kind).1 == FileKind::Picture {
                if out.pictures.len() < 3 {
                    out.pictures.push((file.index, format!("thumb:{}:{}", line.id, file.index)));
                } else {
                    out.more_pictures += 1;
                }
            } else {
                out.files.push((file.name.clone(), file.kind.clone(), file.size));
            }
        }
        let unknown = (line.files as usize).saturating_sub(line.attached.len());
        out.more_pictures += if out.pictures.is_empty() { 0 } else { unknown };
        // A picture from the internet tells its sender that the mail arrived,
        // so junk gets none.
        let inside = line.cover.as_deref().and_then(|c| c.strip_prefix("cid:"));
        out.cover = match (inside, &line.cover) {
            _ if !out.pictures.is_empty() => None,
            (Some(cid), _) => Some(format!("cid:{}:{cid}", line.id)),
            (None, Some(address)) if shared.choices.fetch == Fetch::Always && !self.place.is("junk") => {
                Some(address.clone())
            }
            _ => None,
        };
        out.cover = out.cover.filter(|key| !shared.pictures.is_missing(key));
        out
    }

    /// The list with its title and search field.
    pub fn view(&mut self, shared: &Shared, open: Option<i64>, width: f32, cx: &mut Cx<Msg>) -> El<Msg> {
        let look = &shared.look;
        let head = self.head(shared, cx);
        let key = scroller(&self.place, self.tab);
        let (offset, seen) = cx.memory.scroll_of(key);
        self.pull(key, shared, cx);
        shared.pictures.hold(cx.memory.speed_of(key) > 1800.0);
        let sizes = Sizes::of(shared);
        let waits = !self.known && self.lines.is_empty();
        let since = *self.since.get_or_insert(cx.now());
        if !waits {
            self.since = None;
        }
        let body = if waits && cx.now() - since < 0.15 {
            // Mostly the answer comes with the next frame; shapes would only
            // flicker.
            cx.memory.again();
            column()
        } else if waits {
            self.bones(shared, &sizes, cx)
        } else if self.lines.is_empty() && self.gaps.is_empty() {
            column().wide().maybe(self.others(shared)).with(self.empty(shared))
        } else {
            self.lines_in(shared, open, width, &sizes, (offset, if seen > 0.0 { seen } else { cx.size.1 }), cx)
        };
        shared.pictures.hold(false);
        // With the keyboard open, a phone's room is for what was found.
        let typing = shared.narrow && cx.safe[3] > 100.0;
        let banner = self.trouble.as_ref().filter(|_| !typing).map(|text| trouble(look, text, shared));
        column()
            .wide()
            .tall()
            .fill(look.list)
            .with(head)
            .maybe(banner)
            .with(stack().wide().tall().with(scroll(key, look.list, body)).maybe(self.sign(key, look, cx)))
    }

    /// Where in the list one is, beside the grip, while it goes by too fast to
    /// read.
    fn sign(&self, key: u64, look: &Look, cx: &mut Cx<Msg>) -> Option<El<Msg>> {
        let on = cx.memory.gripped(key).is_some() || cx.memory.speed_of(key) > 4500.0;
        let glide = key_of((key, "sign"));
        let t = cx.memory.glide_from(glide, 0.0, f32::from(u8::from(on)), 0.16, Curve::Standard);
        let (top, height) = cx.memory.grip_of(key).filter(|_| t > 0.0 && !self.under.is_empty())?;
        let sign = row().h(40.0).pads(16.0, 0.0).round(20.0).fill(look.lead).with(say(
            self.under.as_str(),
            15.0,
            700.0,
            look.on_lead,
        ));
        let sign = if t < 1.0 { sign.sheet([0; 4], t, 0.0, 10.0 * (1.0 - t), 0.0) } else { sign };
        Some(sign.place(Side::End, Side::Start).offset(-26.0, (top + height / 2.0 - 20.0).max(4.0)))
    }

    fn head(&self, shared: &Shared, cx: &mut Cx<Msg>) -> El<Msg> {
        let look = &shared.look;
        cx.memory.set_keyboard(self.words.key, Keyboard::Search);
        let name = self.name(shared);
        let unread: u32 = match &self.account {
            Some(email) => shared.accounts.iter().find(|a| a.email == *email).map_or(0, |a| a.unread),
            None => shared.unread(Role::Inbox),
        };
        let unread = if self.place.is("inbox") && !self.is_searching() { unread } else { 0 };
        let tabs = self.has_tabs(shared);
        let in_tab: u32 = shared.in_tab(self.tab, self.account.as_deref()).map(|n| n.unread).sum();
        let unread = if tabs { in_tab } else { unread };
        let note = match (unread, shared.accounts.len(), shared.narrow) {
            (0, ..) => String::new(),
            (n, ..) if tabs => format!("{n} unread in {}", tab_name(self.tab)),
            (n, many, true) if many > 1 && self.account.is_none() => format!("{n} unread in {many} accounts"),
            (n, ..) => format!("{n} unread"),
        };
        let note = match (self.is_searching(), self.lines.len()) {
            (true, _) if !self.known => String::new(),
            (true, n) if self.more => format!("More than {n} found"),
            (true, n) => format!("{n} found"),
            _ if shared.narrow && note.is_empty() && self.place.is("inbox") => self.checked(),
            _ => note,
        };
        let spin = if self.busy {
            cx.memory.again();
            0.45 + 0.55 * ((cx.now() * 4.0).sin().abs() as f32)
        } else {
            1.0
        };
        let quiet = denlomail_kit::node::blend(look.list, look.ink2, spin);
        let refresh = |size: f32| {
            stack()
                .middle()
                .size(size, size)
                .round(size / 2.0)
                .hover(look.field)
                .with(icon(icons::REFRESH_CW, if size > 40.0 { 20.0 } else { 16.0 }, quiet))
                .on_click(Msg::Refresh)
                .name(if self.busy { "Checking for mail" } else { "Check for mail" })
        };
        let (tall, words, round) = if shared.narrow { (48.0, 16.0, 16.0) } else { (40.0, 14.0, 12.0) };
        let typed = !self.words.is_empty();
        let mut search = row()
            .wide()
            .h(tall)
            .round(round)
            .fill(look.field)
            .gap(9.0)
            .pads(if shared.narrow { 14.0 } else { 12.0 }, 0.0)
            .with(icon(icons::SEARCH, if shared.narrow { 20.0 } else { 17.0 }, look.ink2))
            .with(
                parts::bare_field(
                    look,
                    &self.words,
                    words,
                    450.0,
                    "Search mail, people and files",
                    Some(Msg::Searched),
                    None,
                )
                .name("Search mail"),
            );
        if typed {
            search = search.with(icon_button(look, icons::X, "Clear the search", 28.0, Msg::ClearSearch));
        } else if tabs {
            let on = self.only != Only::All;
            let size = if shared.narrow { 40.0 } else { 30.0 };
            let one = stack()
                .middle()
                .size(size, size)
                .round(12.0)
                .hover(if on { look.lead } else { look.list })
                .with(icon(icons::SLIDERS_HORIZONTAL, 20.0, if on { look.on_lead } else { look.ink }))
                .on_click(Msg::Above(Above::Filter(0.0, 0.0)))
                .role(Kind::Switch(on))
                .name("Show only some mails");
            search = search.with(if on { one.fill(look.lead) } else { one }.offset(6.0, 0.0));
        } else if !shared.narrow && !shared.touch {
            search = search.with(
                row()
                    .h(20.0)
                    .pads(6.0, 0.0)
                    .round(6.0)
                    .fill(look.paper)
                    .edge(look.line)
                    .with(say("Ctrl K", 11.5, 600.0, look.ink2)),
            );
        }
        if cx.memory.focus == Some(self.words.key) {
            search = search.edges(2.0, look.focus);
        }
        let options = [
            (Only::All, "All", None),
            (Only::Unread, "Unread", None),
            (Only::Starred, "Starred", Some(icons::STAR)),
            (Only::WithFiles, "Files", Some(icons::PAPERCLIP)),
        ];
        let (chip, chip_words) = if shared.narrow { (36.0, 14.0) } else { (30.0, 13.0) };
        let strip = tabs.then(|| self.strip_of_tabs(shared, &options));
        let chips = row().gap(6.0).with_all(options.into_iter().map(|(only, name, sign)| {
            let on = only == self.only;
            let (back, front) = if on { (look.ink, look.paper) } else { (look.paper, look.ink2) };
            row()
                .h(chip)
                .pads(if shared.narrow { 14.0 } else { 12.0 }, 0.0)
                .round(chip / 2.0)
                .gap(6.0)
                .fill(back)
                .edge(if on { look.ink } else { look.line })
                .hover(if on { look.ink } else { look.field })
                .maybe(sign.map(|s| icon(s, 14.0, front).stroke(2.0)))
                .with(say(name, chip_words, 600.0, front))
                .on_click(Msg::Narrow(only))
                .role(Kind::Switch(on))
                .name(name)
        }));
        if shared.narrow {
            let me = shared.accounts.first();
            let own = me.map(|a| {
                stack()
                    .middle()
                    .size(50.0, 50.0)
                    .with(stack().size(48.0, 48.0).round(24.0).edges(2.0, look.lead))
                    .with(face(shared, &a.name, &a.email, &a.email, false, 40.0))
                    .on_click(Msg::Above(Above::Accounts(0.0, 0.0)))
                    .name("Accounts")
            });
            // A long name gets smaller letters before it is cut.
            let size = match name.chars().count() {
                ..=10 => 32.0,
                11..=14 => 26.0,
                _ => 21.0,
            };
            let side = icon_button(look, icons::MENU, "Accounts and folders", 44.0, Msg::Above(Above::Side));
            return column()
                .wide()
                .inset(20.0, cx.safe[1] + 8.0, 20.0, 10.0)
                .with(
                    row()
                        .wide()
                        .h(58.0)
                        .with(stack().w(40.0).h(44.0).with(side.place(Side::Start, Side::Middle).offset(-10.0, 0.0)))
                        .with(
                            column()
                                .wide()
                                .with(title(name.as_str(), size, look.ink, 1).role(Kind::Heading))
                                .maybe((!note.is_empty()).then(|| say(note, 14.0, 500.0, look.ink2))),
                        )
                        .with(refresh(44.0))
                        .maybe(own),
                )
                .with(stack().h(12.0))
                .with(search)
                .with(stack().h(12.0))
                .with(match strip {
                    Some(strip) => scroll_sideways(key_of("tabs"), look.list, strip),
                    None => scroll_sideways(key_of("narrower"), look.list, chips),
                });
        }
        column()
            .wide()
            .inset(20.0, 16.0, 20.0, 10.0)
            .with(
                row()
                    .wide()
                    .gap(10.0)
                    .with(title(name.as_str(), 24.0, look.ink, 1).shrink().role(Kind::Heading))
                    .with(stack().inset(0.0, 6.0, 0.0, 0.0).with(say(note, 13.0, 450.0, look.ink2)))
                    .with(space())
                    .with(refresh(32.0)),
            )
            .with(stack().h(12.0))
            .with(search)
            .with(stack().h(12.0))
            .with(strip.unwrap_or(chips))
    }

    /// The tabs beside each other. Where there is little room, only the chosen
    /// one says its name.
    fn strip_of_tabs(&self, shared: &Shared, filters: &[(Only, &str, Option<Icon>)]) -> El<Msg> {
        let look = &shared.look;
        let (high, words) = if shared.narrow { (42.0, 15.0) } else { (36.0, 13.5) };
        let filter = filters.iter().find(|(only, ..)| *only == self.only && *only != Only::All).map(|(_, name, _)| {
            row()
                .h(high)
                .inset(14.0, 0.0, 10.0, 0.0)
                .round(high / 2.0)
                .gap(6.0)
                .fill(look.lead)
                .with(say(*name, words, 650.0, look.on_lead))
                .with(icon(icons::X, 16.0, look.on_lead).stroke(2.2))
                .on_click(Msg::Narrow(Only::All))
                .name(format!("Not only {name}"))
        });
        row().gap(if shared.narrow { 4.0 } else { 6.0 }).maybe(filter).with_all(Tab::ALL.into_iter().map(|tab| {
            let on = tab == self.tab;
            let new: u32 = shared.in_tab(tab, self.account.as_deref()).map(|n| n.new).sum();
            let ink = if on { look.paper } else { look.ink2 };
            let count = (new > 0 && !on).then(|| {
                let text = if new > 99 { "99+".to_owned() } else { new.to_string() };
                stack()
                    .middle()
                    .h(20.0)
                    .least_wide(20.0)
                    .pads(6.0, 0.0)
                    .round(10.0)
                    .fill(look.lead_soft)
                    .with(say(text, 12.0, 700.0, look.ink))
            });
            let name = (on || shared.narrow).then(|| say(tab_name(tab), words, if on { 650.0 } else { 550.0 }, ink));
            let one = row()
                .h(high)
                .pads(if shared.narrow { 13.0 } else { 11.0 }, 0.0)
                .round(high / 2.0)
                .gap(7.0)
                .hover(if on { look.ink } else { look.field })
                .with(icon(tab_icon(tab), if shared.narrow { 20.0 } else { 18.0 }, ink))
                .maybe(name)
                .maybe(count)
                .on_click(Msg::Tab(tab))
                .role(Kind::Switch(on))
                .name(if new > 0 { format!("{}, {new} new", tab_name(tab)) } else { tab_name(tab).to_owned() });
            if on { one.fill(look.ink) } else { one }
        }))
    }

    /// One line in the first tab that says what is new in the others.
    fn others(&self, shared: &Shared) -> Option<El<Msg>> {
        if !self.has_tabs(shared) || self.tab != Tab::Primary || self.only != Only::All {
            return None;
        }
        let look = &shared.look;
        let mut news: Vec<_> = Tab::ALL[1..]
            .iter()
            .flat_map(|tab| shared.in_tab(*tab, self.account.as_deref()))
            .filter(|n| n.new > 0)
            .collect();
        news.sort_by_key(|n| std::cmp::Reverse(n.latest));
        let first = news.first()?.tab;
        let count: u32 = news.iter().map(|n| n.new).sum();
        let mut tabs: Vec<Tab> = news.iter().map(|n| n.tab).collect();
        let mut seen = Vec::new();
        tabs.retain(|t| {
            !seen.contains(t) && {
                seen.push(*t);
                true
            }
        });
        let mut names: Vec<&str> = Vec::new();
        for name in news.iter().flat_map(|n| &n.from) {
            if names.len() < 4 && !names.contains(&name.as_str()) {
                names.push(name);
            }
        }
        let side = if shared.narrow { 20.0 } else { 16.0 };
        let what = if count == 1 { "1 new in another tab".to_owned() } else { format!("{count} new in other tabs") };
        Some(
            column().wide().h(OTHERS).inset(side, 2.0, side, 10.0).with(
                row()
                    .wide()
                    .h(OTHERS - 12.0)
                    .pads(14.0, 0.0)
                    .gap(13.0)
                    .round(18.0)
                    .fill(look.paper)
                    .edge(look.line)
                    .hover(look.field)
                    .with(
                        row().gap(7.0).with_all(tabs.iter().take(3).map(|t| icon(tab_icon(*t), 19.0, look.lead_text))),
                    )
                    .with(column().wide().gap(1.0).with(say(what.clone(), 14.5, 650.0, look.ink)).with(tell(
                        names.join(", "),
                        13.5,
                        450.0,
                        look.ink2,
                        18.0,
                        1,
                    )))
                    .on_click(Msg::Tab(first))
                    .name(what),
            ),
        )
    }

    fn name(&self, shared: &Shared) -> String {
        if self.is_searching() {
            return "Search".into();
        }
        match &self.place {
            Place::Role(role) => crate::main_view::role_name(role).into(),
            Place::Starred => "Starred".into(),
            Place::Folder(id) => shared.folder(*id).map_or("Mail", |f| present::folder(&f.display)).to_owned(),
            Place::Label(id) => shared.label(*id).map_or("Mail", |l| l.name.as_str()).to_owned(),
        }
    }

    fn checked(&self) -> String {
        match self.synced.and_then(present::local) {
            _ if self.busy => "Checking for mail…".into(),
            Some(at) => format!("Checked at {}", at.format("%H:%M")),
            None => String::new(),
        }
    }

    /// Pulling the list down with a finger asks for new mail.
    fn pull(&mut self, key: u64, shared: &Shared, cx: &mut Cx<Msg>) {
        if !shared.touch {
            return;
        }
        let by = cx.memory.pulled_down(key);
        if cx.memory.is_held(key) {
            self.armed = by > 56.0;
        } else if std::mem::take(&mut self.armed) {
            self.busy = true;
            shared.engine.send(Command::Sync);
        }
    }

    fn lines_in(
        &mut self,
        shared: &Shared,
        open: Option<i64>,
        width: f32,
        sizes: &Sizes,
        (offset, seen): (f32, f32),
        cx: &mut Cx<Msg>,
    ) -> El<Msg> {
        let look = &shared.look;
        let now = Local::now();
        let today = now.date_naive();
        let (from, to) = (offset - SPARE, offset + seen + SPARE);
        let mut out = column().wide();
        let (mut y, mut skipped) = (0.0f32, 0.0f32);
        let mut heading = String::new();
        let mut place = |out: El<Msg>, y: &mut f32, height: f32, make: &mut dyn FnMut() -> El<Msg>| {
            let visible = *y + height > from && *y < to;
            *y += height;
            if visible {
                let out = if skipped > 0.0 { out.with(stack().h(skipped)) } else { out };
                skipped = 0.0;
                out.with(make())
            } else {
                skipped += height;
                out
            }
        };
        let mut under = String::new();
        // Nobody can read what flies past, so shapes will do.
        let flies = cx.memory.speed_of(scroller(&self.place, self.tab)) > 9000.0;
        let mut places = Vec::with_capacity(self.lines.len());
        if let Some(others) = self.others(shared) {
            let mut others = Some(others);
            out = place(out, &mut y, OTHERS, &mut || others.take().unwrap_or_else(stack));
        }
        let posters = self.has_tabs(shared) && self.tab == Tab::Promotions && sizes.strips;
        for (i, line) in self.lines.iter().enumerate() {
            for gap in self.gaps.iter().filter(|g| g.before == Some(line.id)) {
                let height = cx.memory.glide_from(gap.key, gap.height, 0.0, 0.24, Curve::Standard);
                out = place(out, &mut y, height, &mut || stack().h(height));
            }
            let day = present::local(line.date).map(|t| present::heading(t.date_naive(), today)).unwrap_or_default();
            if day != heading && !self.is_searching() {
                let (height, size) = if shared.narrow { (30.0, 13.0) } else { (31.0, 12.0) };
                let name: Rc<str> = day.as_str().into();
                out = place(out, &mut y, height, &mut || {
                    row()
                        .h(height)
                        .pads(if shared.narrow { 24.0 } else { 26.0 }, 0.0)
                        .with(say(name.clone(), size, 600.0, look.ink2).role(Kind::Heading))
                });
                heading = day;
            }
            let mut extras = self.extras(line, shared, sizes.strips);
            // In a small window there is room for fewer pictures.
            let fits = ((width - sizes.face - 60.0 - if extras.files.is_empty() { 62.0 } else { 122.0 }) / 62.0)
                .max(1.0) as usize;
            if extras.pictures.len() > fits {
                extras.more_pictures += extras.pictures.len() - fits;
                extras.pictures.truncate(fits);
            }
            let lines = words_lines(line, sizes, width, extras.cover.is_some(), cx);
            // A desk shows more mails when those with files say less.
            let strip = !extras.files.is_empty() || !extras.pictures.is_empty();
            let lines = if !shared.narrow && strip && extras.cover.is_none() { lines.min(1) } else { lines };
            let poster = posters && extras.cover.is_some();
            let height = if poster {
                POSTER + 24.0 + sizes.line1 + 1.0 + sizes.line2 + 12.0
            } else {
                line_height(sizes, lines, &extras)
            };
            if y <= offset + 40.0 {
                under = present::local(line.date).map(|t| present::heading(t.date_naive(), today)).unwrap_or_default();
            }
            places.push((line.id, y, height));
            out = place(out, &mut y, height, &mut || {
                if flies {
                    shape(look, sizes, height, line.id)
                } else {
                    self.one(i, line, &extras, lines, height, poster.then_some(width), open, shared, sizes, now)
                }
            });
        }
        for gap in self.gaps.iter().filter(|g| g.before.is_none()) {
            let height = cx.memory.glide_from(gap.key, gap.height, 0.0, 0.24, Curve::Standard);
            out = place(out, &mut y, height, &mut || stack().h(height));
        }
        if self.more && y < to + 1500.0 {
            self.more(shared);
        }
        self.under = under;
        LAST_HEIGHTS.with_borrow_mut(|h| {
            h.clear();
            h.extend(places.iter().map(|(id, _, height)| (*id, *height)));
        });
        LAST_PLACES.with_borrow_mut(|p| {
            p.clear();
            p.extend(places.iter().map(|(id, top, height)| (*id, (*top, *height))));
        });
        // Room so that the last line isn't covered by the button above it.
        out.with(stack().h(skipped + if shared.narrow { 96.0 } else { 24.0 }))
    }

    #[allow(clippy::too_many_arguments)]
    fn one(
        &self,
        index: usize,
        line: &Rc<Summary>,
        extras: &Extras,
        words: u16,
        height: f32,
        // The width of the list, when the mail is shown with its picture on top.
        poster: Option<f32>,
        open: Option<i64>,
        shared: &Shared,
        sizes: &Sizes,
        now: chrono::DateTime<Local>,
    ) -> El<Msg> {
        let look = &shared.look;
        let to = self.place.is("sent") || self.place.is("drafts");
        let unread = !line.flags.seen();
        let chosen = !shared.narrow && open.is_some_and(|id| id == line.id || line.mails.contains(&id));
        let (who, name, address) = self.who(line, to, shared);
        let strong = if unread { 700.0 } else { 500.0 };
        // Below the heading "Yesterday" the time says more.
        let time = match present::local(line.date) {
            Some(t) if !self.is_searching() && t.date_naive().succ_opt() == Some(now.date_naive()) => {
                t.format("%H:%M").to_string()
            }
            Some(t) => present::short_time(t, now),
            None => String::new(),
        };
        let tags = match line.tag {
            Tag::None => None,
            Tag::Receipt => Some("Receipt"),
            Tag::Ticket => Some("Ticket"),
            Tag::Newsletter => Some("Newsletter"),
        };
        let time_ink = if unread { look.ink } else { look.ink2 };
        let first = row()
            .wide()
            .h(sizes.line1)
            .gap(8.0)
            .maybe((unread && poster.is_some()).then(|| stack().size(8.0, 8.0).round(4.0).fill(look.dot)))
            .with(say(who.clone(), sizes.who, strong, look.ink).shrink())
            .maybe((line.count > 1).then(|| say(line.count.to_string(), 12.0, 600.0, look.ink2)))
            .maybe(
                tags.filter(|_| poster.is_none() && (!shared.narrow || (line.count < 2 && !line.flags.flagged())))
                    .map(|name| tag(look, name)),
            )
            .with(space())
            .with_all(
                extras
                    .labels
                    .iter()
                    .filter(|_| !sizes.strips || poster.is_some())
                    .take(4)
                    .map(|(_, colour)| stack().size(8.0, 8.0).round(4.0).fill(crate::look::label_ink(*colour))),
            )
            .maybe(line.flags.flagged().then(|| icon(icons::STAR, 14.0, look.star).filled(true)))
            .with(say(time, sizes.words - 1.0, if unread { 650.0 } else { 450.0 }, time_ink));
        // That these are answers is said by their number.
        let subject = if line.count > 1 { present::without_re(&line.subject) } else { line.subject.as_str() };
        let subject = if subject.is_empty() { "(no subject)" } else { subject };
        let texts = column()
            .wide()
            .with(stack().wide().h(sizes.line2).with(tell(subject, sizes.subject, strong, look.ink, sizes.line2, 1)))
            .with(stack().h(1.0))
            .maybe((words > 0).then(|| tell(line.snippet.as_str(), sizes.words, 400.0, look.ink2, sizes.line3, words)));
        let account = &line.account;
        let cover = extras
            .cover
            .as_ref()
            .map(|key| stack().inset(0.0, 3.0, 0.0, 0.0).with(tile(shared, key, account, 76.0, 58.0, 8.0)));
        let second = row().wide().align(Side::Start).gap(12.0).with(texts).maybe(cover);
        let strip = self.strip(extras, account, shared);
        let labels = (sizes.strips && !extras.labels.is_empty()).then(|| {
            let more =
                (extras.more_labels > 0).then(|| say(format!("+{}", extras.more_labels), 12.0, 600.0, look.ink2));
            row()
                .wide()
                .gap(6.0)
                .inset(0.0, 6.0, 0.0, 0.0)
                .with_all(
                    extras.labels.iter().map(|(name, colour)| parts::label_chip(look, name, *colour, 21.0).shrink()),
                )
                .maybe(more)
        });
        let account_face = parts::face_of(
            shared,
            &name,
            &address,
            account,
            line.bulk,
            if poster.is_some() { 42.0 } else { sizes.face },
            !self.place.is("junk"),
        );
        let side = match (poster.is_some(), shared.narrow) {
            (true, true) => 20.0,
            (true, false) => 16.0,
            (false, true) => 6.0,
            (false, false) => 8.0,
        };
        let inside = match (poster, &extras.cover) {
            (Some(width), Some(key)) => column()
                .wide()
                .h(height - 12.0)
                .round(20.0)
                .fill(look.paper)
                .edge(if chosen { look.lead } else { look.line })
                .with(parts::poster(shared, key, account, width - 2.0 * side, POSTER, 20.0))
                .with(row().wide().gap(12.0).inset(14.0, 12.0, 14.0, 12.0).with(account_face).with(
                    column().wide().with(first).with(stack().h(1.0)).with(stack().wide().h(sizes.line2).with(tell(
                        subject,
                        sizes.subject,
                        strong,
                        look.ink,
                        sizes.line2,
                        1,
                    ))),
                )),
            _ => row()
                .wide()
                .align(Side::Start)
                .gap(12.0)
                .inset(18.0, 12.0, 12.0, 12.0)
                .with(account_face)
                .with(column().wide().with(first).with(stack().h(1.0)).with(second).maybe(labels).maybe(strip)),
        };
        let dot = (unread && poster.is_none()).then(|| {
            stack()
                .size(8.0, 8.0)
                .round(4.0)
                .fill(look.dot)
                .place(Side::Start, Side::Start)
                .offset(5.0, 12.0 + sizes.face / 2.0 - 4.0)
        });
        let ids = if line.mails.is_empty() { vec![line.id] } else { line.mails.clone() };
        let archive = Pull {
            icon: icons::ARCHIVE,
            back: look.lead,
            ink: look.on_lead,
            then: Msg::Put(Role::Archive, ids.clone()),
        };
        let trash = Pull {
            icon: icons::TRASH_2,
            back: look.danger,
            ink: if look.dark { look.list } else { look.paper },
            then: Msg::Put(Role::Trash, ids),
        };
        let mut own = stack()
            .wide()
            .h(height - if poster.is_some() { 12.0 } else { 2.0 })
            .round(if poster.is_some() { 20.0 } else { 16.0 })
            .hover(if chosen { look.lead_soft } else { look.field })
            .with(inside)
            .maybe(dot)
            .on_click(Msg::Open(line.id))
            .on_press(Msg::Ahead(line.id))
            .on_hold(Msg::Above(Above::Line(index, 0.0, 0.0)))
            .on_menu(Msg::Above(Above::Line(index, 0.0, 0.0)))
            .role(Kind::Row)
            .key(key_of(("line", line.id)))
            .name(format!("{}{who}, {subject}", if unread { "Unread, " } else { "" }));
        if shared.touch {
            own = own.on_pull(Some(archive), Some(trash));
        }
        if chosen {
            own = own.fill(look.lead_soft);
        }
        column().wide().h(height).pads(side, 0.0).with(own)
    }

    /// Who to name: everyone in a conversation, or whom it was sent to.
    fn who(&self, line: &Summary, to: bool, shared: &Shared) -> (String, String, String) {
        if to {
            let people = denlomail_core::send::named(&line.recipients);
            let Some((name, address)) = people.first().cloned() else {
                return ("No recipient yet".into(), String::new(), line.from_address.clone());
            };
            let more = if people.len() > 1 { format!(" and {} more", people.len() - 1) } else { String::new() };
            return (format!("To {}{more}", present::called(&name, &address)), name, address);
        }
        let others: Vec<&(String, String)> = line.people.iter().filter(|(_, a)| !shared.is_me(a)).collect();
        let (name, address) = match others.first() {
            Some((name, address)) => (name.clone(), address.clone()),
            None => (line.from_name.clone(), line.from_address.clone()),
        };
        let who = if others.len() > 1 {
            let names: Vec<&str> = others.iter().map(|(n, a)| present::first_name(present::called(n, a))).collect();
            names.join(", ")
        } else if shared.is_me(&address) {
            "Me".into()
        } else {
            present::called(&name, &address).to_owned()
        };
        (who, name, address)
    }

    /// Small pictures and files below the words.
    fn strip(&self, extras: &Extras, account: &str, shared: &Shared) -> Option<El<Msg>> {
        let look = &shared.look;
        if extras.pictures.is_empty() && extras.files.is_empty() {
            return None;
        }
        let mut out = row().gap(6.0).wide();
        for (_, key) in &extras.pictures {
            out = out.with(tile(shared, key, account, 56.0, 42.0, 8.0));
        }
        if extras.more_pictures > 0 {
            out = out.with(stack().middle().size(56.0, 42.0).round(8.0).fill(look.field).with(say(
                format!("+{}", extras.more_pictures),
                12.5,
                650.0,
                look.ink2,
            )));
        }
        match extras.files.as_slice() {
            [] => {}
            files if !extras.pictures.is_empty() => {
                let (name, kind, _) = &files[0];
                out = out.with(
                    row()
                        .h(28.0)
                        .inset(6.0, 0.0, 9.0, 0.0)
                        .gap(6.0)
                        .round(8.0)
                        .fill(look.paper)
                        .edge(look.line)
                        .with(parts::file_sign(name, kind))
                        .with(say(files.len().to_string(), 12.5, 600.0, look.ink)),
                );
            }
            files => {
                let (name, kind, size) = &files[0];
                out = out.with(file_chip(look, name, kind, &present::size(*size), 220.0).shrink());
                if files.len() > 1 {
                    out = out.with(say(format!("+{}", files.len() - 1), 12.5, 600.0, look.ink2));
                }
            }
        }
        Some(column().wide().inset(0.0, 8.0, 0.0, 0.0).with(out))
    }

    /// Shapes in the places where the lines will be.
    fn bones(&self, shared: &Shared, sizes: &Sizes, cx: &mut Cx<Msg>) -> El<Msg> {
        let look = &shared.look;
        let pulse = (cx.now() * std::f64::consts::PI / 0.9).sin().abs() as f32;
        cx.memory.again();
        column().wide().inset(0.0, 30.0, 0.0, 0.0).with_all((0..7).map(|i| {
            let part = |w: f32| Len::Px(w);
            row()
                .wide()
                .align(Side::Start)
                .gap(12.0)
                .inset(26.0, 12.0, 20.0, 22.0)
                .with(stack().size(sizes.face, sizes.face).round(sizes.face / 2.0).fill(denlomail_kit::node::blend(
                    look.field,
                    look.list,
                    pulse * 0.6,
                )))
                .with(
                    column()
                        .wide()
                        .gap(9.0)
                        .inset(0.0, 4.0, 0.0, 0.0)
                        .with(parts::bone(look, part(90.0 + (i * 37 % 60) as f32), 12.0, pulse))
                        .with(parts::bone(look, part(150.0 + (i * 53 % 80) as f32), 11.0, pulse))
                        .with(parts::bone(look, Len::Fill(1.0), 10.0, pulse)),
                )
        }))
    }

    fn empty(&self, shared: &Shared) -> El<Msg> {
        let look = &shared.look;
        let (head, text) = if self.is_searching() {
            ("Nothing found", "Try fewer words, or the beginning of a name.")
        } else if self.only == Only::Unread {
            ("You have read everything", "New mail appears here as it arrives.")
        } else if self.has_tabs(shared) && self.tab != Tab::Primary {
            let text = match self.tab {
                Tab::Social => "Mail from networks of people appears here.",
                Tab::Promotions => "Offers and newsletters appear here.",
                Tab::Updates => "Orders, bills, codes and reminders appear here.",
                _ => "Mail from lists and groups appears here.",
            };
            ("Nothing in this tab", text)
        } else if self.place.is("inbox") && self.only == Only::All {
            ("Your inbox is empty", "New mail appears here as it arrives.")
        } else if self.place == Place::Starred || self.only == Only::Starred {
            ("No stars yet", "Give a mail a star to find it here again.")
        } else {
            ("Nothing in here", "Mail you put here is kept here.")
        };
        column()
            .wide()
            .align(Side::Middle)
            .inset(28.0, 90.0, 28.0, 40.0)
            .with(envelope(look))
            .with(stack().h(18.0))
            .with(title(head, 19.0, look.ink, 2))
            .with(stack().h(4.0))
            .with(tell(text, 14.0, 400.0, look.ink2, 20.0, 3))
    }
}

pub fn tab_name(tab: Tab) -> &'static str {
    match tab {
        Tab::Primary => "Primary",
        Tab::Social => "Social",
        Tab::Promotions => "Promotions",
        Tab::Updates => "Updates",
        Tab::Forums => "Forums",
    }
}

pub fn tab_icon(tab: Tab) -> Icon {
    match tab {
        Tab::Primary => icons::INBOX,
        Tab::Social => icons::USERS,
        Tab::Promotions => icons::TAG,
        Tab::Updates => icons::BELL,
        Tab::Forums => icons::MESSAGES,
    }
}

/// A line of the list that goes by too fast to be read.
fn shape(look: &Look, sizes: &Sizes, height: f32, id: i64) -> El<Msg> {
    let bar = |w: f32, h: f32| stack().size(w, h).round(h / 2.0).fill(look.field);
    row()
        .wide()
        .h(height)
        .align(Side::Start)
        .gap(12.0)
        .inset(24.0, 13.0, 20.0, 0.0)
        .with(stack().size(sizes.face, sizes.face).round(sizes.face / 2.0).fill(look.field))
        .with(
            column()
                .gap(9.0)
                .inset(0.0, 4.0, 0.0, 0.0)
                .with(bar(90.0 + (id % 7) as f32 * 12.0, 12.0))
                .with(bar(150.0 + (id % 5) as f32 * 18.0, 11.0))
                .with(bar(230.0, 10.0)),
        )
}

/// A letter with the sun behind it.
pub fn envelope<M>(look: &Look) -> El<M> {
    stack()
        .size(120.0, 96.0)
        .with(stack().size(60.0, 60.0).round(30.0).fill(look.lead).place(Side::Middle, Side::Start))
        .with(
            stack().size(104.0, 62.0).round(10.0).fill(look.paper).edges(2.5, look.ink).place(Side::Middle, Side::End),
        )
        .with(icon(icons::CHEVRON_DOWN, 84.0, look.ink).stroke(0.75).place(Side::Middle, Side::End).offset(0.0, 1.0))
}

/// Why no new mail comes, in one line where that is enough, and what helps.
fn trouble(look: &Look, text: &str, shared: &Shared) -> El<Msg> {
    let account = shared.accounts.iter().find(|a| text.starts_with(&a.email)).map(|a| a.email.as_str());
    let refused = text.to_lowercase().contains("sign-in was refused");
    let (words, does, then) = match account.or(shared.accounts.first().map(|a| a.email.as_str())) {
        Some(email) if refused => (format!("{email} needs its password"), "Sign in", Msg::SignIn(email.to_owned())),
        _ => (text.to_owned(), "Try again", Msg::Refresh),
    };
    column().wide().inset(20.0, 0.0, 20.0, 8.0).with(
        row()
            .wide()
            .gap(10.0)
            .inset(14.0, 8.0, 8.0, 8.0)
            .round(14.0)
            .fill(look.ink)
            .with(icon(icons::CLOUD_OFF, 18.0, look.paper).stroke(2.0))
            .with(column().wide().with(tell(words, 13.5, 550.0, look.paper, 18.0, 2)))
            .with(
                row()
                    .h(36.0)
                    .pads(12.0, 0.0)
                    .round(10.0)
                    .fill(look.lead)
                    .with(say(does, 13.5, 700.0, look.on_lead))
                    .on_click(then)
                    .name(does),
            ),
    )
}

/// How many lines the first words of a mail get, so the height of a line is
/// known without drawing it. Mostly their number says enough; near the limit
/// they are measured, once.
fn words_lines(line: &Summary, sizes: &Sizes, width: f32, cover: bool, cx: &mut Cx<Msg>) -> u16 {
    if line.snippet.is_empty() || sizes.most_lines < 2 {
        return u16::from(!line.snippet.is_empty() || cover).min(sizes.most_lines);
    }
    let side = if cx.touch || cx.size.0 < 760.0 { 12.0 } else { 16.0 };
    let room = (width - side - 18.0 - sizes.face - 12.0 - 12.0 - if cover { 88.0 } else { 0.0 }).max(80.0);
    let guess = line.snippet.chars().count() as f32 * sizes.words * 0.455 / room;
    if !(0.8..1.25).contains(&guess) {
        return if guess < 1.0 { 1 } else { 2 };
    }
    let key = key_of((line.id, room.to_bits(), line.snippet.len()));
    if let Some(lines) = MEASURED.with_borrow(|m| m.get(&key).copied()) {
        return lines;
    }
    let look = denlomail_kit::text::Type::new(sizes.words, 400.0, [0, 0, 0, 255]);
    let words = cx.fonts.words(&line.snippet.as_str().into(), &look, cx.scale, None, &[]);
    let lines = if words.width / cx.scale > room - 1.0 { 2 } else { 1 };
    MEASURED.with_borrow_mut(|m| m.insert(key, lines));
    lines
}

fn line_height(sizes: &Sizes, words: u16, extras: &Extras) -> f32 {
    let texts = sizes.line2 + 1.0 + sizes.line3 * f32::from(words);
    let beside = if extras.cover.is_some() { texts.max(61.0) } else { texts };
    let strip = match (extras.pictures.is_empty(), extras.files.is_empty()) {
        (true, true) => 0.0,
        (true, false) => 36.0,
        (false, _) => 50.0,
    };
    let labels = if sizes.strips && !extras.labels.is_empty() { 27.0 } else { 0.0 };
    (24.0 + sizes.line1 + 1.0 + beside + labels + strip).max(sizes.face + 24.0) + 2.0
}

thread_local! {
    static MEASURED: std::cell::RefCell<std::collections::HashMap<u64, u16>> = std::cell::RefCell::default();
    static LAST_HEIGHTS: std::cell::RefCell<std::collections::HashMap<i64, f32>> = std::cell::RefCell::default();
    static LAST_PLACES: std::cell::RefCell<std::collections::HashMap<i64, (f32, f32)>> = std::cell::RefCell::default();
}

impl Inbox {
    /// The line with this number in the list.
    pub fn line_at(&self, index: usize) -> Option<&Rc<Summary>> {
        self.lines.get(index)
    }
}
