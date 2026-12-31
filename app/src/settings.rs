//! The settings: accounts and their proxies, colours, pictures, writing.

#[path = "proxy_form.rs"]
pub mod proxy_form;

use crate::look::{Light, Look, Scheme, say, tell, title};
use crate::parts;
use crate::present;
use crate::shared::{Fetch, Input, Shared, UNDO_SEND};
use denlomail_core::proxy::{Proxy, Way};
use denlomail_core::store::Access;
use denlomail_engine::{AccountInfo, Command, Event};
use denlomail_kit::node::{El, Role, column, icon, row, scroll, space, stack};
use denlomail_kit::stage::Cx;
use denlomail_kit::text::{Side, key_of};
use denlomail_kit::{Icon, Ink, icons};
use denlomail_pen::Pen;
use proxy_form::{Ask, Form, segments};
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

/// The width of the list of pages.
const PAGES: f32 = 248.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Accounts,
    Look,
    Pictures,
    Writing,
    About,
}

impl Page {
    const ALL: [Page; 5] = [Page::Accounts, Page::Look, Page::Pictures, Page::Writing, Page::About];

    fn name(self) -> &'static str {
        match self {
            Page::Accounts => "Accounts and proxy",
            Page::Look => "Look and colours",
            Page::Pictures => "Pictures and privacy",
            Page::Writing => "Writing and signature",
            Page::About => "About Denlo Mail",
        }
    }

    fn sign(self) -> Icon {
        match self {
            Page::Accounts => icons::USER,
            Page::Look => icons::PALETTE,
            Page::Pictures => icons::IMAGE,
            Page::Writing => icons::PEN_LINE,
            Page::About => icons::INFO,
        }
    }
}

#[derive(Debug, Clone)]
pub enum Msg {
    /// Back to the mail, or one page up on a phone.
    Back,
    Page(Page),
    AppProxy(proxy_form::Msg),
    OwnProxy(String, proxy_form::Msg),
    /// How an account is reached: like the app, through its own proxy, directly.
    Way(String, usize),
    AskRemove(String),
    Keep,
    Remove(String),
    Access(String, Access),
    Scheme(Scheme),
    Light(Light),
    Compact,
    Threads,
    Tabs,
    Fetch(Fetch),
    Signature,
}

pub struct Settings {
    /// `None` shows the list of pages, where only one thing fits at a time.
    page: Option<Page>,
    /// Whether the list and the page take turns.
    one_at_a_time: Cell<bool>,
    app_proxy: Form,
    /// The forms of accounts that have, or are getting, a proxy of their own.
    own: HashMap<String, Form>,
    /// The account whose way was changed without a form, and what came of it.
    changing: Option<String>,
    failed: Option<(String, String)>,
    /// Accounts that could not be reached the last time.
    troubles: HashMap<String, String>,
    synced: HashSet<String>,
    removing: Option<String>,
    signature: Input,
    signature_loaded: Cell<bool>,
}

impl Default for Settings {
    fn default() -> Self {
        let signature = Input { pen: Rc::new(RefCell::new(Pen::plain(""))), key: key_of("signature") };
        Settings {
            page: None,
            one_at_a_time: Cell::new(false),
            app_proxy: Form::new("app"),
            own: HashMap::new(),
            changing: None,
            failed: None,
            troubles: HashMap::new(),
            synced: HashSet::new(),
            removing: None,
            signature,
            signature_loaded: Cell::new(false),
        }
    }
}

/// The letter on an account's tile: of the address, or of its domain when an
/// account above has that letter already.
fn letter<'a>(email: &str, above: impl Iterator<Item = &'a str>) -> String {
    let first = |text: &str| text.chars().next().map(|c| c.to_uppercase().to_string()).unwrap_or_default();
    let own = first(email);
    let taken = above.into_iter().any(|other| first(other) == own);
    if taken { first(present::domain(email)) } else { own }
}

/// A heading with a sentence about what follows.
fn section(look: &Look, name: &str, about: &str) -> El<crate::Msg> {
    let head = column().wide().gap(3.0).inset(0.0, 0.0, 0.0, 13.0).with(title(name, 22.0, look.ink, 0));
    if about.is_empty() { head } else { head.with(tell(about, 14.0, 450.0, look.ink2, 20.0, 0)) }
}

fn card(look: &Look) -> El<crate::Msg> {
    column().wide().pads(20.0, 18.0).round(18.0).edge(look.line)
}

fn note(look: &Look, text: &str) -> El<crate::Msg> {
    tell(text, 13.0, 450.0, look.ink2, 19.0, 0)
}

fn msg(msg: Msg) -> crate::Msg {
    crate::Msg::Settings(msg)
}

/// A line with a switch at its end.
fn toggle(look: &Look, name: &str, about: &str, on: bool, then: Msg) -> El<crate::Msg> {
    let words = column().wide().gap(2.0).with(tell(name, 14.5, 600.0, look.ink, 20.0, 0)).with(note(look, about));
    row().wide().gap(14.0).pads(0.0, 10.0).with(words).with(parts::switch(look, on, name, msg(then)))
}

/// A small picture of the window in these colours.
fn drawing(look: &Look, width: f32) -> El<crate::Msg> {
    let bar = |w: f32, h: f32, ink: Ink| stack().size(w.max(2.0), h).round(h / 2.0).fill(ink);
    let side = (width * 0.3).floor();
    let list = (width * 0.36).floor();
    let paper = width - side - list;
    let sidebar = column()
        .size(side, 108.0)
        .pad(7.0)
        .gap(7.0)
        .fill(look.side)
        .with(stack().size(side - 14.0, 14.0).round(5.0).fill(look.lead))
        .with_all((0..3).map(|i| bar((side - 14.0) * [0.8, 0.6, 0.7][i], 4.0, look.side_ink2)));
    let lines = column().size(list, 108.0).pads(4.0, 6.0).gap(3.0).fill(look.list).with_all((0..4).map(|i| {
        let line = column()
            .size(list - 8.0, 22.0)
            .pads(5.0, 5.0)
            .gap(4.0)
            .round(5.0)
            .with(bar((list - 18.0) * 0.55, 4.0, look.ink))
            .with(bar((list - 18.0) * 0.9, 3.0, look.ink2));
        if i == 1 { line.fill(look.lead_soft) } else { line }
    }));
    let mail = column()
        .size(paper, 108.0)
        .pad(8.0)
        .gap(7.0)
        .fill(look.paper)
        .with(bar((paper - 16.0) * 0.8, 6.0, look.ink))
        .with(stack().size(paper - 16.0, 36.0).round(6.0).fill(look.partner))
        .with(bar(paper - 16.0, 3.0, look.ink2))
        .with(bar((paper - 16.0) * 0.7, 3.0, look.ink2))
        .with(stack().size(((paper - 16.0) * 0.6).max(2.0), 12.0).round(6.0).fill(look.lead));
    row().with(sidebar).with(lines).with(mail)
}

fn scheme_card(look: &Look, scheme: Scheme, chosen: bool, width: f32) -> El<crate::Msg> {
    let inside = width - 20.0;
    let half = (inside / 2.0 - 1.0).floor();
    let both = row().gap(2.0).with(drawing(&scheme.look(false), half)).with(drawing(&scheme.look(true), half));
    let frame = stack().size(2.0 * half + 2.0, 108.0).round(10.0).clip().fill(look.line).corners(look.paper).with(both);
    let mark = stack().middle().size(22.0, 22.0).round(11.0);
    let mark = if chosen {
        mark.fill(look.lead).with(icon(icons::CHECK, 14.0, look.on_lead).stroke(2.6))
    } else {
        mark.edge(look.line)
    };
    column()
        .w(width)
        .pad(10.0)
        .gap(9.0)
        .round(16.0)
        .edges(if chosen { 2.0 } else { 1.0 }, if chosen { look.lead_text } else { look.line })
        .with(frame)
        .with(
            row()
                .wide()
                .pads(2.0, 0.0)
                .gap(8.0)
                .with(say(scheme.name(), 14.0, 650.0, look.ink).shrink())
                .with(space())
                .with(mark),
        )
        .on_click(msg(Msg::Scheme(scheme)))
        .role(Role::Switch(chosen))
        .name(scheme.name())
}

impl Settings {
    /// `area` is the width there is.
    pub fn view(&self, shared: &Shared, area: f32, cx: &mut Cx<crate::Msg>) -> El<crate::Msg> {
        let look = &shared.look;
        if !self.signature_loaded.replace(true) {
            self.signature.set(&shared.choices.signature);
        }
        let single = shared.narrow || area < 640.0;
        self.one_at_a_time.set(single);
        let top = if shared.narrow { cx.safe[1] } else { 0.0 };
        if !single {
            let page = self.page.unwrap_or(Page::Accounts);
            let nav = column()
                .w(PAGES)
                .tall()
                .pads(12.0, 18.0)
                .fill(look.list)
                .line_right(look.line)
                .with(column().inset(8.0, 0.0, 8.0, 14.0).with(title("Settings", 24.0, look.ink, 1)))
                .with_all(Page::ALL.into_iter().map(|p| {
                    let on = p == page;
                    let line = row()
                        .wide()
                        .h(40.0)
                        .gap(11.0)
                        .pads(10.0, 0.0)
                        .round(10.0)
                        .with(icon(p.sign(), 18.0, if on { look.ink } else { look.ink2 }))
                        .with(say(p.name(), 14.0, if on { 650.0 } else { 550.0 }, look.ink))
                        .on_click(msg(Msg::Page(p)))
                        .role(Role::Switch(on))
                        .name(p.name());
                    if on { line.fill(look.lead_soft) } else { line.hover(look.field) }
                }));
            let wide = area - PAGES;
            let pad = if wide >= 640.0 { 40.0 } else { 20.0 };
            let room = wide.min(980.0) - 2.0 * pad;
            let body = self.body(page, shared, cx, room).most_wide(980.0).inset(pad, 26.0, pad, 40.0);
            let scrolled = scroll(key_of(("settings", page.name())), look.paper, body);
            return row().wide().tall().align(Side::Start).fill(look.paper).with(nav).with(scrolled);
        }
        let pad = 20.0;
        let back = |name: &str| parts::icon_button(look, icons::ARROW_LEFT, name, 48.0, msg(Msg::Back));
        let screen = column().wide().tall().fill(look.paper).inset(0.0, top, 0.0, 0.0);
        let Some(page) = self.page else {
            let list =
                column().wide().inset(pad - 8.0, 0.0, pad - 8.0, 24.0).with_all(Page::ALL.into_iter().map(|p| {
                    row()
                        .wide()
                        .h(56.0)
                        .gap(14.0)
                        .pads(8.0, 0.0)
                        .round(14.0)
                        .hover(look.field)
                        .with(icon(p.sign(), 22.0, look.ink2))
                        .with(say(p.name(), 16.0, 550.0, look.ink).shrink())
                        .with(space())
                        .with(icon(icons::CHEVRON_RIGHT, 18.0, look.ink2))
                        .on_click(msg(Msg::Page(p)))
                        .name(p.name())
                }));
            // A phone has the bar below to leave by.
            let way = (!shared.narrow).then(|| row().h(56.0).pads(4.0, 0.0).with(back("Back to mail")));
            return screen
                .maybe(way)
                .with(
                    column()
                        .wide()
                        .inset(pad, if shared.narrow { 16.0 } else { 0.0 }, pad, 12.0)
                        .with(title("Settings", 32.0, look.ink, 1)),
                )
                .with(scroll(key_of("settings pages"), look.paper, list));
        };
        let head = row()
            .wide()
            .h(56.0)
            .gap(4.0)
            .pads(4.0, 0.0)
            .line_bottom(look.line)
            .with(back("Back to settings"))
            .with(say(page.name(), 18.0, 650.0, look.ink).shrink());
        let room = area.min(980.0) - 2.0 * pad;
        let body = self.body(page, shared, cx, room).inset(pad, 20.0, pad, 32.0);
        screen.with(head).with(scroll(key_of(("settings", page.name())), look.paper, body))
    }

    /// A page, `room` wide inside its margins.
    fn body(&self, page: Page, shared: &Shared, cx: &mut Cx<crate::Msg>, room: f32) -> El<crate::Msg> {
        let out = column().wide();
        match page {
            Page::Accounts => self.accounts(out, shared, cx, room),
            Page::Look => Self::colours(out, shared, room),
            Page::Pictures => Self::pictures(out, shared),
            Page::Writing => self.writing(out, shared),
            Page::About => Self::about(out, shared, room),
        }
    }

    fn accounts(&self, out: El<crate::Msg>, shared: &Shared, cx: &mut Cx<crate::Msg>, room: f32) -> El<crate::Msg> {
        let look = &shared.look;
        let inside = room - 42.0;
        let app =
            self.app_proxy.view(shared, cx, inside, true, "Mail goes through this proxy.", &|m| msg(Msg::AppProxy(m)));
        let count = shared.accounts.len();
        let list = card(look).pads(20.0, 4.0).with_all(shared.accounts.iter().enumerate().map(|(i, a)| {
            let account = self.account(a, i, shared, cx, inside);
            if i + 1 < count { account.line_bottom(look.line) } else { account }
        }));
        let add = parts::button(look, Some(icons::PLUS), "Add an account", crate::Msg::Show(crate::Screen::Setup));
        out.with(section(
            look,
            "Proxy for the whole app",
            "Every account sends and fetches mail through this route unless it has its own below.",
        ))
        .with(card(look).with(app))
        .with(stack().h(22.0))
        .with(section(look, "Accounts", "Each account can follow the app, use its own proxy, or connect directly."))
        .maybe((count > 0).then_some(list))
        .with(stack().h(if count > 0 { 22.0 } else { 0.0 }))
        .with(row().with(add))
    }

    fn account(
        &self,
        a: &AccountInfo,
        i: usize,
        shared: &Shared,
        cx: &mut Cx<crate::Msg>,
        room: f32,
    ) -> El<crate::Msg> {
        let look = &shared.look;
        let email = a.email.clone();
        let form = self.own.get(&email);
        let chosen = match &a.way {
            _ if form.is_some() => 1,
            Way::App => 0,
            Way::Own(_) => 1,
            Way::Direct => 2,
        };
        let (back, front) = [(look.lead, look.on_lead), (look.partner, look.on_partner), (look.field, look.ink)][i % 3];
        let letter = letter(&email, shared.accounts.iter().take(i).map(|a| a.email.as_str()));
        let tile = stack().middle().size(40.0, 40.0).round(12.0).fill(back).with(say(letter, 15.0, 700.0, front));
        let (dot, status) = self.status(a, shared);
        let who = column().wide().gap(2.0).with(say(email.clone(), 15.0, 650.0, look.ink)).with(
            row()
                .wide()
                .align(Side::Start)
                .gap(6.0)
                // In the middle of the first line.
                .with(column().inset(0.0, 6.0, 0.0, 0.0).with(stack().size(7.0, 7.0).round(3.5).fill(dot)))
                .with(column().wide().with(tell(status, 13.0, 450.0, look.ink2, 18.0, 4))),
        );
        let ways = [("Same as app", None), ("Own proxy", None), ("Direct", None)];
        let way = |small_email: String| {
            segments(look, &ways, Some(chosen), true, move |w| msg(Msg::Way(small_email.clone(), w)))
        };
        let beside = room >= 600.0;
        let indent = if beside { 54.0 } else { 0.0 };
        let head = row().wide().gap(14.0).with(tile).with(who);
        let head = if beside { head.with(way(email.clone())) } else { head };
        let mut out = column().wide().gap(12.0).pads(0.0, 14.0).with(head);
        if !beside {
            out = out.with(row().with(way(email.clone())));
        }
        if let Some(form) = form {
            let pad = if room >= 500.0 { 16.0 } else { 12.0 };
            let name = email.clone();
            let inside =
                form.view(shared, cx, room - indent - 2.0 * pad - 2.0, false, "This account uses it.", &move |m| {
                    msg(Msg::OwnProxy(name.clone(), m))
                });
            let framed = column().wide().pads(pad, 14.0).round(14.0).fill(look.list).edge(look.line).with(inside);
            out = out.with(column().wide().inset(indent, 0.0, 0.0, 0.0).with(framed));
        }
        if let Some((_, text)) = self.failed.as_ref().filter(|(e, _)| *e == email) {
            let words = tell(present::sentence(text), 13.5, 450.0, look.danger, 19.0, 0);
            out = out.with(column().wide().inset(indent, 0.0, 0.0, 0.0).with(words));
        }
        out.with(column().wide().inset(indent, 0.0, 0.0, 0.0).with(self.foot(a, shared, room - indent)))
    }

    fn status(&self, a: &AccountInfo, shared: &Shared) -> (Ink, String) {
        let look = &shared.look;
        if let Some(trouble) = self.troubles.get(&a.email) {
            return (look.danger, present::sentence(trouble));
        }
        let unread = match a.unread {
            0 => "No unread mail.".into(),
            n => format!("{n} unread."),
        };
        let fresh = if self.synced.contains(&a.email) { "Up to date. " } else { "" };
        match a.way {
            Way::Direct => (look.ink2, format!("Direct connection. {fresh}{unread}")),
            _ => (look.ok, format!("{fresh}{unread}")),
        }
    }

    /// What an assistant may do with this account, and removing it.
    fn foot(&self, a: &AccountInfo, shared: &Shared, room: f32) -> El<crate::Msg> {
        let look = &shared.look;
        let email = a.email.clone();
        if self.removing.as_ref() == Some(&email) {
            let keep = parts::button(look, None, "Keep", msg(Msg::Keep)).key(key_of(("keep", &email)));
            let remove = parts::button(look, Some(icons::TRASH_2), "Remove", msg(Msg::Remove(email)));
            return column()
                .wide()
                .gap(10.0)
                .pad(14.0)
                .round(12.0)
                .fill(look.field)
                .with(tell("Remove from this device? Your mail stays on the server.", 14.0, 550.0, look.ink, 20.0, 0))
                .with(row().gap(8.0).with(keep).with(remove));
        }
        let remove = parts::text_button(look, None, "Remove account", msg(Msg::AskRemove(email.clone())));
        // Assistants run on a computer, not on a phone.
        if shared.touch {
            return row().with(remove);
        }
        let access = Access::ALL.iter().position(|x| *x == a.access);
        let names = [("Nothing", None), ("Read mail", None), ("Read and write drafts", None)];
        let seg = segments(look, &names, access, true, move |i| msg(Msg::Access(email.clone(), Access::ALL[i])));
        let label = say("AI assistants may", 13.0, 500.0, look.ink2);
        if room >= 640.0 {
            row().wide().gap(10.0).with(label).with(seg).with(space()).with(remove)
        } else if room >= 330.0 {
            column().wide().gap(6.0).with(label).with(seg).with(row().with(remove))
        } else {
            let lines = column().gap(2.0).with_all(Access::ALL.into_iter().enumerate().map(|(i, level)| {
                let name = names[i].0;
                let on = access == Some(i);
                let line = row()
                    .wide()
                    .h(40.0)
                    .gap(8.0)
                    .pads(10.0, 0.0)
                    .round(9.0)
                    .with(say(name, 13.5, 600.0, look.ink))
                    .with(space())
                    .maybe(on.then(|| icon(icons::CHECK, 16.0, look.lead_text).stroke(2.2)))
                    .on_click(msg(Msg::Access(a.email.clone(), level)))
                    .role(Role::Switch(on))
                    .name(name);
                if on { line.fill(look.field) } else { line }
            }));
            column().wide().gap(6.0).with(label).with(lines.wide()).with(row().with(remove))
        }
    }

    fn colours(out: El<crate::Msg>, shared: &Shared, room: f32) -> El<crate::Msg> {
        let look = &shared.look;
        let columns = if room >= 560.0 { 2 } else { 1 };
        let width = if columns == 2 { ((room.min(760.0) - 14.0) / 2.0).floor() } else { room.min(440.0) };
        let grid = column().gap(14.0).with_all(Scheme::ALL.chunks(columns).map(|pair| {
            row().gap(14.0).with_all(pair.iter().map(|s| scheme_card(look, *s, shared.choices.scheme == *s, width)))
        }));
        let names: Vec<&str> = Light::ALL
            .into_iter()
            .map(|l| match l {
                Light::System if room < 420.0 => "System",
                l => l.name(),
            })
            .collect();
        let chosen = Light::ALL.iter().position(|l| *l == shared.choices.light).unwrap_or(0);
        let light = parts::choices(look, &names, chosen, |i| msg(Msg::Light(Light::ALL[i])));
        let list = card(look)
            .pads(20.0, 8.0)
            .with(
                toggle(look, "Compact lines", "More mails fit into the list.", shared.choices.compact, Msg::Compact)
                    .line_bottom(look.line),
            )
            .with(
                toggle(
                    look,
                    "Group mails into conversations",
                    "Answers to a mail stay with it, as one line.",
                    shared.choices.threads,
                    Msg::Threads,
                )
                .line_bottom(look.line),
            )
            .with(toggle(
                look,
                "Tabs in the inbox",
                "Mail from people apart from offers, news and lists. It is sorted on this device.",
                shared.choices.tabs,
                Msg::Tabs,
            ));
        out.with(section(look, "Colours", "Each comes light and dark."))
            .with(grid)
            .with(stack().h(26.0))
            .with(section(look, "Light or dark", ""))
            .with(row().with(light))
            .with(stack().h(26.0))
            .with(section(look, "The list", ""))
            .with(list)
    }

    fn pictures(out: El<crate::Msg>, shared: &Shared) -> El<crate::Msg> {
        let look = &shared.look;
        let choices = card(look).pads(8.0, 8.0).gap(4.0).with_all(Fetch::ALL.into_iter().map(|fetch| {
            let (name, about) = match fetch {
                Fetch::Always => (
                    "Always",
                    "Also previews in the list. Senders can't tell whether you read a mail, only that it arrived.",
                ),
                Fetch::Opened => {
                    ("When a mail is opened", "Only when you open a mail. The sender can then see that you did.")
                }
                Fetch::Never => ("Never", "No pictures from the internet."),
            };
            let on = shared.choices.fetch == fetch;
            let dot =
                stack().middle().size(20.0, 20.0).round(10.0).edges(2.0, if on { look.lead_text } else { look.ink2 });
            let dot = if on { dot.with(stack().size(10.0, 10.0).round(5.0).fill(look.lead_text)) } else { dot };
            let words = column().wide().gap(2.0).with(say(name, 14.5, 650.0, look.ink)).with(tell(
                about,
                13.0,
                450.0,
                if on { look.ink } else { look.ink2 },
                19.0,
                0,
            ));
            let line = row()
                .wide()
                .align(Side::Start)
                .gap(12.0)
                .pads(12.0, 12.0)
                .round(12.0)
                .with(dot)
                .with(words)
                .on_click(msg(Msg::Fetch(fetch)))
                .role(Role::Switch(on))
                .name(name);
            if on { line.fill(look.lead_soft) } else { line.hover(look.field) }
        }));
        let tracking = row()
            .wide()
            .gap(8.0)
            .inset(2.0, 14.0, 0.0, 0.0)
            .with(icon(icons::SHIELD_CHECK, 16.0, look.ok).stroke(2.0))
            .with(column().wide().with(note(look, "Tracking pictures are always left out.")));
        out.with(section(look, "Pictures from the internet", "When the pictures in your mail are fetched."))
            .with(choices)
            .with(tracking)
    }

    fn writing(&self, out: El<crate::Msg>, shared: &Shared) -> El<crate::Msg> {
        let look = &shared.look;
        let words = parts::writing(
            look,
            &self.signature,
            15.0,
            "Your name, and what else belongs below a mail",
            None,
            Some(msg(Msg::Signature)),
        )
        .name("Signature");
        let undo = format!("After you send a mail, you have {UNDO_SEND:.0} seconds to undo it.");
        out.with(section(look, "Signature", "Put under every new mail."))
            .with(
                column()
                    .wide()
                    .least_tall(132.0)
                    .pads(14.0, 12.0)
                    .round(14.0)
                    .fill(look.paper)
                    .edge(look.line)
                    .with(words),
            )
            .with(stack().h(26.0))
            .with(section(look, "Sending", ""))
            .with(tell(undo, 14.0, 450.0, look.ink, 20.0, 0))
    }

    fn about(out: El<crate::Msg>, shared: &Shared, room: f32) -> El<crate::Msg> {
        let look = &shared.look;
        let stored = match denlomail_core::Mail::data_folder() {
            Ok(folder) if !shared.touch => format!("Stored in {}", folder.display()),
            _ => "Stored in the app's own space on this device.".into(),
        };
        let about = card(look)
            .gap(6.0)
            .with(say("Denlo Mail", 17.0, 650.0, look.ink))
            .with(say(concat!("Version ", env!("CARGO_PKG_VERSION")), 13.0, 500.0, look.ink2))
            .with(tell(
                "Your mail is kept on this device and at your mail provider, nowhere else.",
                14.0,
                450.0,
                look.ink,
                20.0,
                0,
            ))
            .with(note(look, &stored));
        let out = out.with(section(look, "About Denlo Mail", "")).with(about);
        if shared.touch {
            return out;
        }
        const KEYS: [(&str, &str); 16] = [
            ("C or Ctrl N", "Write a mail"),
            ("Ctrl Enter", "Send"),
            ("R", "Reply"),
            ("A", "Reply to all"),
            ("F", "Forward"),
            ("E", "Archive"),
            ("Delete", "Move to trash"),
            ("S", "Star"),
            ("U", "Mark as unread"),
            ("Z", "Undo"),
            ("Up and Down", "Previous and next mail"),
            ("/ or Ctrl K", "Search"),
            ("Ctrl R or F5", "Get new mail"),
            ("Ctrl C", "Copy what is selected"),
            ("Ctrl ,", "Settings"),
            ("Esc", "Back"),
        ];
        let line = |(keys, does): &(&str, &str)| {
            let key = row().h(24.0).pads(8.0, 0.0).round(7.0).fill(look.field).with(say(*keys, 12.0, 650.0, look.ink));
            row()
                .wide()
                .h(32.0)
                .gap(10.0)
                .with(row().w(112.0).with(key))
                .with(say(*does, 13.5, 500.0, look.ink).shrink())
        };
        let columns = if room >= 560.0 { 2 } else { 1 };
        let keys = card(look).with(row().wide().gap(20.0).align(Side::Start).with_all(
            KEYS.chunks(KEYS.len().div_ceil(columns)).map(|part| column().wide().with_all(part.iter().map(line))),
        ));
        out.with(stack().h(26.0)).with(section(look, "Keyboard shortcuts", "")).with(keys)
    }

    /// False when it should close.
    pub fn update(&mut self, message: Msg, shared: &mut Shared, cx: &mut Cx<crate::Msg>) -> bool {
        match message {
            Msg::Back => {
                self.removing = None;
                cx.memory.set_focus(None);
                let up = self.one_at_a_time.get() && self.page.is_some();
                self.page = None;
                return up;
            }
            Msg::Page(page) => {
                self.page = Some(page);
                self.removing = None;
                cx.memory.set_focus(None);
            }
            Msg::AppProxy(message) => match self.app_proxy.update(message, cx) {
                Some(Ask::Try(proxy)) => shared.engine.send(Command::AppProxy(Some(proxy))),
                Some(Ask::Off) => shared.engine.send(Command::AppProxy(None)),
                None => {}
            },
            Msg::OwnProxy(email, message) => {
                let ask = self.own.get_mut(&email).and_then(|form| form.update(message, cx));
                if let Some(Ask::Try(proxy)) = ask {
                    self.failed = None;
                    shared.engine.send(Command::SetWay(email, Way::Own(proxy)));
                }
            }
            Msg::Way(email, way) => self.way(email, way, shared, cx),
            Msg::AskRemove(email) => {
                cx.memory.set_focus(Some(key_of(("keep", &email))));
                self.removing = Some(email);
            }
            Msg::Keep => self.removing = None,
            Msg::Remove(email) => {
                self.removing = None;
                self.own.remove(&email);
                shared.engine.send(Command::Remove(email));
            }
            Msg::Access(email, access) => shared.engine.send(Command::SetAccess(email, access)),
            Msg::Scheme(scheme) => {
                shared.choices.scheme = scheme;
                // Black and greys are chosen for being dark.
                if scheme == Scheme::Graphite && shared.choices.light != Light::Dark {
                    shared.choices.light = Light::Dark;
                    shared.choose("light", Light::Dark.word());
                }
                shared.dress();
                shared.choose("scheme", scheme.word());
            }
            Msg::Light(light) => {
                shared.choices.light = light;
                shared.dress();
                shared.choose("light", light.word());
            }
            Msg::Compact => {
                shared.choices.compact = !shared.choices.compact;
                shared.choose("compact", shared.choices.compact);
            }
            Msg::Threads => {
                shared.choices.threads = !shared.choices.threads;
                shared.choose("threads", shared.choices.threads);
            }
            Msg::Tabs => {
                shared.choices.tabs = !shared.choices.tabs;
                shared.choose("tabs", shared.choices.tabs);
            }
            Msg::Fetch(fetch) => {
                shared.choices.fetch = fetch;
                shared.choose("pictures", fetch.word());
                shared.pictures.try_again();
            }
            Msg::Signature => {
                shared.choices.signature = self.signature.text();
                shared.choose("signature", shared.choices.signature.clone());
            }
        }
        true
    }

    fn way(&mut self, email: String, way: usize, shared: &mut Shared, cx: &mut Cx<crate::Msg>) {
        let Some(account) = shared.accounts.iter().find(|a| a.email == email) else { return };
        self.failed = None;
        let to = match way {
            0 => Way::App,
            2 => Way::Direct,
            _ => {
                // Nothing changes until the proxy that is entered has worked.
                self.own.entry(email.clone()).or_insert_with(|| {
                    let mut form = Form::new(&email);
                    form.update(proxy_form::Msg::Via(Some(denlomail_core::proxy::Via::Ssh)), cx);
                    form
                });
                return;
            }
        };
        self.own.remove(&email);
        if account.way != to {
            self.changing = Some(email.clone());
            shared.engine.send(Command::SetWay(email, to));
        }
    }

    pub fn hear(&mut self, event: &Event, shared: &mut Shared, _cx: &mut Cx<crate::Msg>) {
        match event {
            Event::Proxy(proxy) => self.app_proxy.load(proxy.as_ref()),
            Event::Accounts(accounts) => {
                self.own.retain(|email, _| accounts.iter().any(|a| a.email == *email));
                for account in accounts {
                    if let Way::Own(proxy) = &account.way {
                        self.load_own(&account.email, proxy);
                    }
                }
            }
            Event::Synced(_) => {
                self.troubles.clear();
                self.synced = shared.accounts.iter().map(|a| a.email.clone()).collect();
            }
            Event::Syncing(true) => self.troubles.clear(),
            Event::Failed(text) => {
                if let Some(account) =
                    shared.accounts.iter().find(|a| text.strip_prefix(&a.email).is_some_and(|t| t.starts_with(": ")))
                {
                    let trouble = text[account.email.len() + 2..].to_owned();
                    self.synced.remove(&account.email);
                    self.troubles.insert(account.email.clone(), trouble);
                }
            }
            Event::Way(result) => {
                if let (Some(email), Err(text)) = (self.changing.take(), result) {
                    self.failed = Some((email, text.clone()));
                }
            }
            Event::UnknownKey(_) => {
                // Only a proxy that was trusted before is used without a form.
                if let Some(email) = self.changing.take() {
                    self.failed = Some((email, "the proxy server's key is not the one that was trusted".into()));
                }
            }
            _ => {}
        }
        let mut worked = self.app_proxy.hear(event).is_some();
        for form in self.own.values_mut() {
            worked |= form.hear(event).is_some();
        }
        if worked {
            shared.engine.send(Command::Sync);
        }
    }

    fn load_own(&mut self, email: &str, proxy: &Proxy) {
        self.own.entry(email.to_owned()).or_insert_with(|| Form::new(email)).load(Some(proxy));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accounts_get_letters_that_tell_them_apart() {
        assert_eq!(letter("alex@example.com", [].into_iter()), "A");
        assert_eq!(letter("alex@studio.example", ["alex@example.com"].into_iter()), "S");
        assert_eq!(letter("", [].into_iter()), "");
    }
}
