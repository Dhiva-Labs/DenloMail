//! How the screens lie beside and above each other: the sidebar, the list and
//! the mail on a desk; one at a time on a phone.

use crate::look::{SHADOW, say, tell, title};
use crate::parts::{self, Choice, cover, face, icon_button, long_menu};
use crate::present;
use crate::{Above, DenloMail, Msg, Place, Screen, inbox};
use denlomail_core::imap_client::Role;
use denlomail_core::store::Only;
use denlomail_core::tabs::Tab;
use denlomail_kit::icons;
use denlomail_kit::node::{El, Role as Kind, blend, column, icon, row, scroll, space, stack};
use denlomail_kit::stage::{Curve, Cx};
use denlomail_kit::text::{Side, key_of};
use denlomail_kit::{Icon, thin};

pub fn role_name(role: &str) -> &'static str {
    match role {
        "inbox" => "Inbox",
        "sent" => "Sent",
        "drafts" => "Drafts",
        "archive" => "Archive",
        "all" => "All mail",
        "junk" => "Junk",
        "trash" => "Trash",
        _ => "Mail",
    }
}

fn role_icon(role: &str) -> Icon {
    match role {
        "inbox" => icons::INBOX,
        "sent" => icons::SEND,
        "drafts" => icons::FILE_TEXT,
        "junk" => icons::SHIELD_ALERT,
        "trash" => icons::TRASH_2,
        _ => icons::ARCHIVE,
    }
}

/// One line of the sidebar or of the folders on a phone.
struct Entry {
    place: Place,
    name: String,
    sign: Icon,
    unread: u32,
    /// The colour of a label.
    ink: Option<denlomail_kit::Ink>,
}

impl DenloMail {
    fn usual(&self) -> Vec<Entry> {
        let folders = &self.shared.folders;
        let mine = |f: &&denlomail_core::store::FolderInfo| self.inbox.account.as_ref().is_none_or(|a| f.account == *a);
        let unread = |role: &str| folders.iter().filter(mine).filter(|f| f.role == role).map(|f| f.unread).sum();
        let one = |role: &str, unread| Entry {
            place: Place::Role(role.into()),
            name: role_name(role).into(),
            sign: role_icon(role),
            unread,
            ink: None,
        };
        let mut out = vec![
            one("inbox", unread("inbox")),
            Entry { place: Place::Starred, name: "Starred".into(), sign: icons::STAR, unread: 0, ink: None },
        ];
        for role in ["sent", "drafts", "archive", "all", "junk", "trash"] {
            if folders.iter().filter(mine).any(|f| f.role == role) {
                // Unread mail matters in Junk, where good mail can end up.
                out.push(one(role, if role == "junk" { unread(role) } else { 0 }));
            }
        }
        out
    }

    /// Each account has a colour of its own, to tell them apart.
    fn colour_of(&self, email: &str) -> denlomail_kit::Ink {
        let look = &self.shared.look;
        let index = self.shared.accounts.iter().position(|a| a.email == email).unwrap_or(0);
        [look.lead, look.partner, look.star, look.ok][index % 4]
    }

    fn own_folders(&self, account: Option<&str>) -> Vec<Entry> {
        let folders = self.shared.folders.iter().filter(|f| f.role.is_empty());
        let mine = folders.filter(|f| account.is_none_or(|a| f.account == a));
        mine.map(|f| Entry {
            place: Place::Folder(f.id),
            name: present::folder(&f.display).into(),
            sign: icons::FOLDER,
            unread: f.unread,
            ink: None,
        })
        .collect()
    }

    fn labels(&self) -> Vec<Entry> {
        let one = |l: &denlomail_core::labels::Label| Entry {
            place: Place::Label(l.id),
            name: l.name.clone(),
            sign: icons::TAG,
            unread: l.unread,
            ink: Some(crate::look::label_ink(l.colour)),
        };
        self.shared.labels.iter().map(one).collect()
    }

    pub fn main_view(&mut self, cx: &mut Cx<Msg>) -> El<Msg> {
        if !self.ready {
            return column().wide().tall().fill(self.shared.look.side);
        }
        let below = if self.shared.narrow { self.phone(cx) } else { self.desk(cx) };
        let writing = self.write.is_shown().then(|| self.write.view(&self.shared, cx));
        let above = self.above_view(cx);
        stack().wide().tall().with(below).maybe(writing).maybe(above).maybe(self.toast(cx))
    }

    fn desk(&mut self, cx: &mut Cx<Msg>) -> El<Msg> {
        if self.screen == Screen::Setup {
            return self.setup.view(&self.shared, cx);
        }
        let (side, list) = match cx.size.0 {
            w if w >= 1240.0 => (228.0, 420.0),
            w if w >= 1060.0 => (212.0, 372.0),
            _ => (68.0, 340.0),
        };
        let sidebar = self.sidebar(side, cx);
        let rest = cx.size.0 - side;
        if self.screen == Screen::Settings {
            let settings = self.settings.view(&self.shared, rest, cx);
            return row().wide().tall().align(Side::Start).with(sidebar).with(stack().w(rest).tall().with(settings));
        }
        let look = self.shared.look;
        self.mail.forget();
        let open = self.mail.open_id();
        let inbox = self.inbox.view(&self.shared, open, list, cx);
        let mail = self.mail.view(&self.shared, rest - list, &self.waker, cx);
        row()
            .wide()
            .tall()
            .align(Side::Start)
            .with(sidebar)
            .with(stack().w(list).tall().line_right(look.line).with(inbox))
            .with(stack().w(rest - list).tall().with(mail))
    }

    fn entry(&self, e: &Entry, wide: bool) -> El<Msg> {
        let look = &self.shared.look;
        let on = self.screen == Screen::Mail && self.inbox.place == e.place && !self.inbox.is_searching();
        let ink = if on { look.side_sel_ink } else { look.side_ink };
        let sign = icon(e.sign, 18.0, e.ink.unwrap_or(blend(look.side, ink, if on { 1.0 } else { 0.85 })));
        let sign = if e.ink.is_some() { sign.filled(true) } else { sign };
        let hover = blend(look.side, look.side_sel, 0.55);
        let tall = if self.shared.touch { 44.0 } else { 33.0 };
        let base =
            row().h(tall).round(10.0).hover(if on { look.side_sel } else { hover }).on_click(Msg::Go(e.place.clone()));
        let base = match e.place {
            Place::Label(id) => {
                let menu = Msg::Above(Above::LabelMenu(id, 0.0, 0.0));
                base.on_hold(menu.clone()).on_menu(menu)
            }
            _ => base,
        };
        let base = if on { base.fill(look.side_sel) } else { base };
        let name = if e.unread > 0 { format!("{}, {} unread", e.name, e.unread) } else { e.name.clone() };
        let base = base.name(name);
        if !wide {
            return base.w(44.0).justify(Side::Middle).with(sign);
        }
        let count = (e.unread > 0).then(|| {
            let text = e.unread.to_string();
            if on {
                row().h(20.0).pads(8.0, 0.0).round(10.0).fill(look.lead).with(say(text, 12.5, 700.0, look.on_lead))
            } else {
                say(text, 12.5, 600.0, look.side_ink2)
            }
        });
        base.wide()
            .gap(11.0)
            .pads(10.0, 0.0)
            .with(sign)
            .with(say(e.name.as_str(), 14.0, if on { 650.0 } else { 550.0 }, ink).shrink())
            .with(space())
            .maybe(count)
            .maybe(if let Place::Label(id) = e.place { Some(self.label_more(id, &e.name)) } else { None })
    }

    /// The colour of a label, and removing it.
    fn label_more(&self, id: i64, name: &str) -> El<Msg> {
        let look = &self.shared.look;
        let size = if self.shared.narrow { 40.0 } else { 26.0 };
        stack()
            .middle()
            .size(size, size)
            .round(8.0)
            .hover(look.side_sel)
            .with(icon(icons::ELLIPSIS, 16.0, look.side_ink2))
            .on_click(Msg::Above(Above::LabelMenu(id, 0.0, 0.0)))
            .name(format!("Change the label {name}"))
    }

    fn sidebar(&mut self, width: f32, _cx: &mut Cx<Msg>) -> El<Msg> {
        let look = &self.shared.look;
        let wide = width > 100.0;
        let shared = &self.shared;
        let me = shared.accounts.iter().find(|a| self.inbox.account.as_ref().is_none_or(|e| a.email == *e));
        let (name, address, picture) = match me {
            Some(a) => (shared.my_name(), a.email.clone(), a.name.clone()),
            None => Default::default(),
        };
        let note = match (&self.inbox.account, shared.accounts.len()) {
            (Some(account), _) => account.clone(),
            (None, 1) => address.clone(),
            _ => "All accounts".into(),
        };
        let my_face = face(shared, &picture, &address, &address, false, 32.0);
        let hover = blend(look.side, look.side_sel, 0.55);
        let account = row()
            .h(48.0)
            .round(12.0)
            .gap(10.0)
            .hover(hover)
            .on_click(Msg::Above(Above::Accounts(0.0, 0.0)))
            .name("Accounts");
        let account = if wide {
            account
                .wide()
                .pads(8.0, 0.0)
                .with(my_face)
                .with(column().wide().with(say(name, 14.0, 650.0, look.side_ink)).with(say(
                    note,
                    12.0,
                    450.0,
                    look.side_ink2,
                )))
                .with(icon(icons::CHEVRONS_UP_DOWN, 16.0, look.side_ink2))
        } else {
            account.w(44.0).justify(Side::Middle).with(my_face)
        };
        let write = row()
            .h(44.0)
            .round(12.0)
            .justify(Side::Middle)
            .gap(8.0)
            .fill(look.lead)
            .hover(blend(look.lead, if look.dark { [255; 4] } else { [0, 0, 0, 255] }, 0.07))
            .with(icon(icons::SQUARE_PEN, 18.0, look.on_lead).stroke(2.0))
            .on_click(Msg::WriteNew)
            .name("Write");
        let write = if wide { write.wide().with(say("Write", 14.5, 650.0, look.on_lead)) } else { write.w(44.0) };
        let tall = if shared.touch { 44.0 } else { 33.0 };
        let mut places = column().wide().align(if wide { Side::Start } else { Side::Middle });
        for e in self.usual() {
            places = places.with(self.entry(&e, wide));
        }
        let heading = |text: &str| {
            let tall = if shared.touch { 40.0 } else { 26.0 };
            row().wide().h(tall).inset(10.0, 0.0, 4.0, 0.0).with(say(text, 12.5, 600.0, look.side_ink2)).with(space())
        };
        let add = |name: &str, above: Above| {
            let size = if shared.narrow { 40.0 } else { 26.0 };
            stack()
                .middle()
                .size(size, size)
                .round(8.0)
                .hover(hover)
                .with(icon(icons::PLUS, if shared.narrow { 19.0 } else { 15.0 }, look.side_ink).stroke(2.0))
                .on_click(Msg::Above(above))
                .name(name)
        };
        let labels = self.labels();
        if wide {
            places = places
                .with(stack().h(12.0))
                .with(heading("Labels").with(add("New label", Above::NewLabel(Vec::new()))));
        } else if !labels.is_empty() {
            places = places.with(stack().h(10.0));
        }
        for e in &labels {
            places = places.with(self.entry(e, wide));
        }
        if wide && labels.is_empty() {
            let first = row()
                .wide()
                .h(tall)
                .gap(11.0)
                .pads(10.0, 0.0)
                .round(10.0)
                .hover(hover)
                .with(icon(icons::TAG, 18.0, look.side_ink2))
                .with(say("Create a label", 14.0, 550.0, look.side_ink2))
                .on_click(Msg::Above(Above::NewLabel(Vec::new())))
                .name("Create a label");
            places = places.with(first);
        }
        let each = shared.accounts.len() > 1 && self.inbox.account.is_none();
        if !wide {
            // Without names they would all look the same.
            if shared.folders.iter().any(|f| f.role.is_empty()) {
                let all = stack()
                    .middle()
                    .size(44.0, tall)
                    .round(10.0)
                    .hover(hover)
                    .with(icon(icons::FOLDER, 18.0, look.side_ink))
                    .on_click(Msg::Above(Above::Side))
                    .name("Folders");
                places = places.with(stack().h(10.0)).with(all);
            }
        } else if each {
            // Each account with its own folders below it.
            for a in &shared.accounts {
                let dot = stack().size(10.0, 10.0).round(5.0).fill(self.colour_of(&a.email)).edge(look.side_ink2);
                let line = row()
                    .wide()
                    .h(tall)
                    .gap(10.0)
                    .round(10.0)
                    .inset(10.0, 0.0, 4.0, 0.0)
                    .hover(hover)
                    .with(dot)
                    .with(say(a.email.as_str(), 12.5, 600.0, look.side_ink2).shrink())
                    .with(space())
                    .maybe((a.unread > 0).then(|| say(a.unread.to_string(), 12.5, 600.0, look.side_ink2)))
                    .with(add("New folder", Above::NewFolder(Some(a.email.clone()))))
                    .on_click(Msg::Account(Some(a.email.clone())))
                    .name(a.email.as_str());
                places = places.with(stack().h(12.0)).with(line);
                for e in self.own_folders(Some(&a.email)) {
                    places = places.with(self.entry(&e, wide));
                }
            }
        } else {
            places =
                places.with(stack().h(12.0)).with(heading("Folders").with(add("New folder", Above::NewFolder(None))));
            for e in self.own_folders(self.inbox.account.as_deref()) {
                places = places.with(self.entry(&e, wide));
            }
        }
        let route =
            shared.app_proxy.as_ref().or_else(|| shared.accounts.iter().find_map(|a| shared.proxy_of(&a.email)));
        let route = route.filter(|_| wide).map(|proxy| {
            row()
                .h(26.0)
                .gap(8.0)
                .pads(10.0, 0.0)
                .with(stack().size(7.0, 7.0).round(3.5).fill([88, 199, 119, 255]))
                .with(say(format!("Through your {} proxy", proxy.via.name()), 12.0, 450.0, look.side_ink2))
        });
        let on = self.screen == Screen::Settings;
        let settings = row()
            .h(tall.max(36.0))
            .round(10.0)
            .hover(if on { look.side_sel } else { hover })
            .on_click(Msg::Show(Screen::Settings))
            .name("Settings");
        let settings = if on { settings.fill(look.side_sel) } else { settings };
        let sign = icon(icons::SETTINGS, 18.0, look.side_ink);
        let settings = if wide {
            settings.wide().gap(11.0).pads(10.0, 0.0).with(sign).with(say(
                "Settings",
                14.0,
                if on { 650.0 } else { 550.0 },
                look.side_ink,
            ))
        } else {
            settings.w(44.0).justify(Side::Middle).with(sign)
        };
        column()
            .w(width)
            .tall()
            .fill(look.side)
            .inset(12.0, 14.0, 12.0, 12.0)
            .align(if wide { Side::Start } else { Side::Middle })
            .with(account)
            .with(stack().h(10.0))
            .with(write)
            .with(stack().h(14.0))
            .with(scroll(key_of("sidebar"), look.side, places))
            .with(stack().wide().h(1.0).fill(look.side_line))
            .with(stack().h(8.0))
            .maybe(route)
            .with(settings)
    }

    fn phone(&mut self, cx: &mut Cx<Msg>) -> El<Msg> {
        if self.screen == Screen::Setup {
            return self.setup.view(&self.shared, cx);
        }
        let look = self.shared.look;
        let width = cx.size.0;
        let open = self.mail.is_open() && self.screen == Screen::Mail;
        let key = key_of("mail comes in");
        let (seconds, curve) = if open { (0.32, Curve::Enter) } else { (0.2, Curve::Standard) };
        let t = cx.memory.glide_from(key, 0.0, f32::from(u8::from(open)), seconds, curve);
        if t == 0.0 {
            self.mail.forget();
            self.mail.prepare(&self.shared, &self.waker, width, cx);
        }
        let list = (t < 1.0).then(|| {
            let page = if self.screen == Screen::Settings {
                self.settings.view(&self.shared, width, cx)
            } else {
                let id = self.mail.open_id();
                self.inbox.view(&self.shared, id, width, cx)
            };
            // The keyboard leaves little room, so nothing but the list gets any.
            let typing = cx.safe[3] > 100.0;
            let write = (self.screen == Screen::Mail && !typing).then(|| self.write_button());
            let page = stack().wide().tall().with(page).maybe(write);
            let tabs = if typing { stack().wide().h(cx.safe[3]) } else { self.tabs(cx) };
            column().wide().tall().fill(look.list).with(page).with(tabs)
        });
        let mail = if t > 0.0 {
            Some(self.mail.view(&self.shared, width, &self.waker, cx))
        } else if cx.memory.is_pressing() {
            // Gets ready beside the screen while the finger is still down.
            self.mail.next_view(&self.shared, width, &self.waker, cx)
        } else {
            None
        };
        let moving = t > 0.0 && t < 1.0;
        let list = list.map(|l| if moving { l.sheet(look.list, 1.0, 0.3 * t, -0.24 * width * t, 0.0) } else { l });
        let mail =
            mail.map(|m| if moving || t == 0.0 { m.sheet(look.paper, 1.0, 0.0, width * (1.0 - t), 0.0) } else { m });
        stack().wide().tall().fill(look.list).maybe(list).maybe(mail)
    }

    fn write_button(&self) -> El<Msg> {
        let look = &self.shared.look;
        // Only its sign, so that it covers as little of the mails as it can.
        stack()
            .middle()
            .size(56.0, 56.0)
            .round(18.0)
            .fill(look.lead)
            .shadow(SHADOW)
            .with(icon(icons::SQUARE_PEN, 24.0, look.on_lead))
            .on_click(Msg::WriteNew)
            .name("Write")
            .place(Side::End, Side::End)
            .offset(-16.0, -16.0)
    }

    /// The bar at the bottom of a phone.
    fn tabs(&self, cx: &Cx<Msg>) -> El<Msg> {
        let look = &self.shared.look;
        let place = &self.inbox.place;
        let mail = self.screen == Screen::Mail;
        let places = self.above == Some(Above::Side);
        let tabs = [
            ("Inbox", icons::INBOX, Msg::Go(Place::role("inbox")), mail && place.is("inbox") && !places),
            ("Starred", icons::STAR, Msg::Go(Place::Starred), mail && *place == Place::Starred && !places),
            (
                "Folders",
                icons::FOLDER,
                Msg::Above(Above::Side),
                places || (mail && *place != Place::Starred && !place.is("inbox")),
            ),
            ("Settings", icons::SETTINGS, Msg::Show(Screen::Settings), !mail && !places),
        ];
        row().wide().inset(8.0, 6.0, 8.0, 8.0 + cx.safe[3]).fill(look.paper).line_top(look.line).with_all(
            tabs.into_iter().map(|(name, sign, then, on)| {
                let (back, ink) = if on { (look.lead, look.on_lead) } else { (thin(look.lead, 0), look.ink2) };
                column()
                    .wide()
                    .align(Side::Middle)
                    .gap(2.0)
                    .with(stack().middle().size(60.0, 30.0).round(15.0).fill(back).with(icon(sign, 22.0, ink)))
                    .with(say(name, 12.0, 600.0, if on { look.ink } else { look.ink2 }))
                    .on_click(then)
                    .role(Kind::Switch(on))
                    .name(name)
            }),
        )
    }

    fn toast(&self, cx: &mut Cx<Msg>) -> Option<El<Msg>> {
        let look = &self.shared.look;
        let toast = self.shared.toast.as_ref()?;
        let key = key_of(("toast", toast.number));
        let t = cx.memory.glide_from(key, 0.0, 1.0, 0.24, Curve::Enter);
        let undo = toast.undo.is_some().then(|| {
            row()
                .h(36.0)
                .pads(12.0, 0.0)
                .round(9.0)
                .gap(6.0)
                .fill(look.lead)
                .with(icon(icons::UNDO_2, 16.0, look.on_lead).stroke(2.0))
                .with(say("Undo", 14.0, 700.0, look.on_lead))
                .on_click(Msg::Undo)
                .no_focus()
                .name("Undo")
        });
        let right = if undo.is_some() { 6.0 } else { 16.0 };
        // On a phone above the bar at the bottom and the button there.
        let list = !self.mail.is_open() && !self.write.is_open() && self.screen == Screen::Mail;
        let up = match self.shared.narrow {
            true if cx.safe[3] > 100.0 => -(16.0 + cx.safe[3]),
            true if list => -(164.0 + cx.safe[3]),
            true => -(84.0 + cx.safe[3]),
            false => -24.0,
        };
        let bar = row()
            .h(48.0)
            .round(14.0)
            .gap(12.0)
            .inset(16.0, 0.0, right, 0.0)
            .most_wide(cx.size.0 - 32.0)
            .fill(look.ink)
            .shadow(SHADOW)
            .blocks()
            .with(say(toast.text.clone(), 14.0, 550.0, look.paper).shrink())
            .maybe(undo);
        let bar = if t < 1.0 { bar.sheet([0; 4], t, 0.0, 0.0, 20.0 * (1.0 - t)) } else { bar };
        Some(bar.place(Side::Middle, Side::End).offset(0.0, up))
    }

    /// Menus and small sheets.
    fn above_view(&mut self, cx: &mut Cx<Msg>) -> Option<El<Msg>> {
        // What closes is drawn until it is gone.
        let opens = self.above.is_some();
        if opens {
            self.closing.clone_from(&self.above);
        }
        let above = self.closing.clone()?;
        let look = self.shared.look;
        let (w, h) = cx.size;
        let narrow = self.shared.narrow;
        let key = key_of(("above", std::mem::discriminant(&above)));
        let (seconds, curve) = match (opens, narrow) {
            (true, true) => (0.24, Curve::Enter),
            (true, false) => (0.12, Curve::Enter),
            _ => (0.15, Curve::Standard),
        };
        let t = cx.memory.glide_from(key, 0.0, f32::from(u8::from(opens)), seconds, curve);
        if !opens && t <= 0.0 {
            cx.memory.forget(key);
            self.closing = None;
            return None;
        }
        // A menu opens where it was asked for; on a phone it rises from below.
        let put = |menu: El<Msg>, x: f32, y: f32, width: f32, height: f32| {
            if narrow {
                let sheet = menu
                    .w(w)
                    .inset(8.0, 14.0, 8.0, 10.0 + cx_safe(cx))
                    .rounds([24.0, 24.0, 0.0, 0.0])
                    .edges(0.0, [0; 4]);
                let sheet = if t < 1.0 { sheet.sheet([0; 4], 1.0, 0.0, 0.0, 320.0 * (1.0 - t)) } else { sheet };
                stack()
                    .wide()
                    .tall()
                    .with(cover((118.0 * t) as u8, Msg::CloseAbove))
                    .with(sheet.place(Side::Start, Side::End))
            } else {
                let x = x.min(w - width - 12.0).max(12.0);
                let y = y.min(h - height - 12.0).max(12.0);
                let menu = if t < 1.0 { menu.sheet([0; 4], t, 0.0, 0.0, -6.0 * (1.0 - t)) } else { menu };
                stack()
                    .wide()
                    .tall()
                    .with(cover(0, Msg::CloseAbove))
                    .with(menu.place(Side::Start, Side::Start).offset(x, y))
            }
        };
        let tall = |count: usize| count as f32 * 38.0 + 52.0;
        // In the middle of the window, and above the keyboard.
        let up = if narrow { -cx.safe[3] / 2.0 } else { -40.0 };
        let dialog = |name: &str, inside: Vec<El<Msg>>, (does, then): (&str, Msg)| {
            let sheet = column()
                .w(340.0_f32.min(w - 32.0))
                .pad(20.0)
                .gap(16.0)
                .round(20.0)
                .fill(look.paper)
                .shadow(SHADOW)
                .blocks()
                .with(title(name, 18.0, look.ink, 2))
                .with_all(inside)
                .with(
                    row()
                        .wide()
                        .gap(8.0)
                        .justify(Side::End)
                        .with(parts::button(&look, None, "Cancel", Msg::CloseAbove))
                        .with(parts::main_button(&look, None, does, then)),
                );
            let sheet = if t < 1.0 { sheet.sheet([0; 4], t, 0.0, 0.0, 12.0 * (1.0 - t)) } else { sheet };
            stack()
                .wide()
                .tall()
                .with(cover((118.0 * t) as u8, Msg::CloseAbove))
                .with(sheet.place(Side::Middle, Side::Middle).offset(0.0, up))
        };
        Some(match above {
            Above::Accounts(..) => {
                let mut items = Vec::new();
                if self.shared.accounts.len() > 1 {
                    let mut all = Choice::new(icons::USERS, "All accounts", Msg::Account(None));
                    all.on = self.inbox.account.is_none();
                    items.push(all);
                }
                for a in &self.shared.accounts {
                    let mut one = Choice::new(icons::USER, a.email.as_str(), Msg::Account(Some(a.email.clone())));
                    one.on = self.inbox.account.as_ref() == Some(&a.email);
                    if a.unread > 0 {
                        one.note = a.unread.to_string().into();
                    }
                    items.push(one);
                }
                items.push(Choice::new(icons::PLUS, "Add an account", Msg::Show(Screen::Setup)));
                items.push(Choice::new(icons::SETTINGS, "Settings", Msg::Show(Screen::Settings)));
                let height = tall(items.len());
                put(long_menu(&look, "", if narrow { w } else { 300.0 }, h * 0.7, items), 12.0, 66.0, 300.0, height)
            }
            Above::Folders(ids, x, y) => {
                let account = self.inbox.line(ids[0]).map(|l| l.account.clone());
                let folders = self.shared.folders.iter().filter(|f| account.as_ref().is_none_or(|a| f.account == *a));
                let mut items: Vec<Choice<Msg>> = Vec::new();
                // Not where it already is.
                let here = |f: &denlomail_core::store::FolderInfo| match &self.inbox.place {
                    Place::Role(role) => f.role == *role,
                    Place::Folder(id) => f.id == *id,
                    Place::Starred | Place::Label(_) => false,
                };
                for f in folders.filter(|f| !matches!(f.role.as_str(), "sent" | "drafts" | "all") && !here(f)) {
                    let (name, sign) = match f.role.as_str() {
                        "" => (present::folder(&f.display), icons::FOLDER),
                        role => (role_name(role), role_icon(role)),
                    };
                    items.push(Choice::new(sign, name, Msg::MoveTo(ids.clone(), f.id)));
                }
                let height = tall(items.len());
                put(
                    long_menu(&look, "Move to", if narrow { w } else { 260.0 }, h * 0.7, items),
                    x,
                    y + 12.0,
                    260.0,
                    height,
                )
            }
            Above::More(id, x, y) => {
                let ids = self.open_ids(id);
                let mut items = vec![
                    Choice::new(icons::REPLY_ALL, "Reply to all", Msg::Reply(id, true)),
                    Choice::new(icons::FORWARD, "Forward", Msg::Forward(id)),
                    Choice::new(icons::MAIL, "Mark as unread", Msg::Seen(ids.clone(), false)),
                    Choice::new(icons::FOLDER_INPUT, "Move to a folder", Msg::Above(Above::Folders(ids.clone(), x, y))),
                    Choice::new(icons::TAG, "Labels", Msg::Above(Above::Labels(ids.clone(), x, y))),
                    Choice::new(icons::USER, "Who it is from and to", Msg::Details(id)),
                ];
                if self.inbox.has_tabs(&self.shared) {
                    items.insert(
                        4,
                        Choice::new(icons::INBOX, "Move to a tab", Msg::Above(Above::Tabs(ids.clone(), x, y))),
                    );
                }
                items.push(if self.inbox.place.is("junk") {
                    Choice::new(icons::INBOX, "This isn't junk", Msg::Put(Role::Inbox, ids))
                } else {
                    Choice::new(icons::SHIELD_ALERT, "Move to Junk", Msg::Put(Role::Junk, ids))
                });
                let height = tall(items.len());
                put(
                    long_menu(&look, "", if narrow { w } else { 240.0 }, h * 0.7, items),
                    x - 200.0,
                    y + 14.0,
                    240.0,
                    height,
                )
            }
            Above::Line(index, x, y) => {
                let line = self.inbox.line_at(index)?.clone();
                let ids = if line.mails.is_empty() { vec![line.id] } else { line.mails.clone() };
                let (seen, starred) = (line.flags.seen(), line.flags.flagged());
                let mut items = vec![
                    Choice::new(icons::ARCHIVE, "Archive", Msg::Put(Role::Archive, ids.clone())),
                    Choice::new(icons::TRASH_2, "Move to Trash", Msg::Put(Role::Trash, ids.clone())),
                    Choice::new(icons::FOLDER_INPUT, "Move to a folder", Msg::Above(Above::Folders(ids.clone(), x, y))),
                    Choice::new(icons::TAG, "Labels", Msg::Above(Above::Labels(ids.clone(), x, y))),
                    Choice::new(
                        icons::MAIL,
                        if seen { "Mark as unread" } else { "Mark as read" },
                        Msg::Seen(ids.clone(), !seen),
                    ),
                    Choice::new(
                        icons::STAR,
                        if starred { "Remove the star" } else { "Give it a star" },
                        Msg::Star(ids.clone(), !starred),
                    ),
                    Choice::new(icons::SHIELD_ALERT, "Move to Junk", Msg::Put(Role::Junk, ids.clone())),
                ];
                if self.inbox.has_tabs(&self.shared) {
                    items.insert(2, Choice::new(icons::INBOX, "Move to a tab", Msg::Above(Above::Tabs(ids, x, y))));
                }
                let height = tall(items.len());
                put(long_menu(&look, "", if narrow { w } else { 240.0 }, h * 0.7, items), x, y, 240.0, height)
            }
            Above::Filter(x, y) => {
                let options = [
                    (Only::All, "All mails", icons::INBOX),
                    (Only::Unread, "Unread", icons::MAIL),
                    (Only::Starred, "With a star", icons::STAR),
                    (Only::WithFiles, "With files", icons::PAPERCLIP),
                ];
                let items = options.into_iter().map(|(only, name, sign)| {
                    let mut one = Choice::new(sign, name, Msg::Narrow(only));
                    one.on = self.inbox.only() == only;
                    one
                });
                let menu = long_menu(&look, "Show", if narrow { w } else { 240.0 }, h * 0.7, items.collect());
                put(menu, x - 210.0, y + 16.0, 240.0, tall(4))
            }
            Above::Tabs(ids, x, y) => {
                let line = self.inbox.line(*ids.first()?)?.clone();
                let sender = present::called(&line.from_name, &line.from_address).to_owned();
                let subject = if line.subject.is_empty() { "(no subject)" } else { line.subject.as_str() };
                let picks = Tab::ALL.into_iter().map(|tab| {
                    let on = tab == self.tab;
                    let one = row()
                        .wide()
                        .h(if narrow { 47.0 } else { 40.0 })
                        .pads(13.0, 0.0)
                        .gap(14.0)
                        .round(14.0)
                        .hover(if on { look.lead_soft } else { look.field })
                        .with(icon(inbox::tab_icon(tab), 21.0, look.ink))
                        .with(say(inbox::tab_name(tab), 15.5, if on { 650.0 } else { 550.0 }, look.ink))
                        .with(space())
                        .maybe(on.then(|| icon(icons::CHECK, 20.0, look.ink).stroke(2.2)))
                        .on_click(Msg::PickTab(tab))
                        .role(Kind::Switch(on))
                        .name(inbox::tab_name(tab));
                    if on { one.fill(look.lead_soft) } else { one }
                });
                let always = row()
                    .wide()
                    .gap(12.0)
                    .inset(4.0, 13.0, 4.0, 14.0)
                    .with(
                        column()
                            .wide()
                            .with(tell(format!("Always for {sender}"), 15.0, 650.0, look.ink, 20.0, 1))
                            .with(tell("Past and future mail from this sender", 13.5, 450.0, look.ink2, 18.0, 1)),
                    )
                    .with(parts::switch(&look, self.tab_always, "Always for this sender", Msg::TabAlways));
                let sheet = column()
                    .w(if narrow { w } else { 340.0 })
                    .pad(if narrow { 0.0 } else { 16.0 })
                    .round(20.0)
                    .fill(look.paper)
                    .edge(look.line)
                    .shadow(SHADOW)
                    .blocks()
                    .with(
                        column()
                            .wide()
                            .inset(if narrow { 10.0 } else { 4.0 }, 6.0, 10.0, 10.0)
                            .gap(3.0)
                            .with(title("Move to a tab", 20.0, look.ink, 1).role(Kind::Heading))
                            .with(tell(format!("{subject}, from {sender}"), 14.0, 450.0, look.ink2, 19.0, 1)),
                    )
                    .with_all(picks)
                    .with(stack().h(8.0))
                    .with(parts::line(&look))
                    .with(
                        column().wide().pads(if narrow { 10.0 } else { 0.0 }, 0.0).with(always).with(
                            row()
                                .wide()
                                .h(if narrow { 50.0 } else { 42.0 })
                                .justify(Side::Middle)
                                .round(16.0)
                                .fill(look.lead)
                                .with(say("Move", 16.0, 700.0, look.on_lead))
                                .on_click(Msg::PutInTab(ids))
                                .name("Move"),
                        ),
                    );
                put(sheet, x, y + 8.0, 340.0, 430.0)
            }
            Above::Side => {
                let wide = 312.0_f32.min(w - 56.0);
                let side = self.sidebar(wide, cx).inset(12.0, 10.0 + cx.safe[1], 12.0, 10.0 + cx.safe[3]).blocks();
                let side = if t < 1.0 { side.sheet(look.side, 1.0, 0.0, -wide * (1.0 - t), 0.0) } else { side };
                stack()
                    .wide()
                    .tall()
                    .with(cover((118.0 * t) as u8, Msg::CloseAbove))
                    .with(side.place(Side::Start, Side::Start))
            }
            Above::NewFolder(_) => {
                let field = parts::input(
                    &look,
                    "Name of the folder",
                    &self.folder_name,
                    "Receipts",
                    None,
                    Some(Msg::CreateFolder),
                );
                dialog("New folder", vec![field], ("Create", Msg::CreateFolder))
            }
            Above::Labels(ids, x, y) => {
                let line = |id: &i64| self.inbox.line(*id).map(|l| l.labels.clone());
                let open = |id: &i64| self.mail.message(*id).map(|m| m.summary.labels.clone());
                let mine: Vec<i64> =
                    ids.iter().flat_map(|id| open(id).or_else(|| line(id)).unwrap_or_default()).collect();
                let mut items: Vec<Choice<Msg>> = Vec::new();
                for l in &self.shared.labels {
                    let on = mine.contains(&l.id);
                    let mut one = Choice::new(icons::TAG, l.name.as_str(), Msg::Label(ids.clone(), l.id, !on));
                    (one.on, one.ink) = (on, Some(crate::look::label_ink(l.colour)));
                    items.push(one);
                }
                items.push(Choice::new(icons::PLUS, "New label", Msg::Above(Above::NewLabel(ids))));
                let height = tall(items.len());
                put(
                    long_menu(&look, "Labels", if narrow { w } else { 260.0 }, h * 0.7, items),
                    x,
                    y + 12.0,
                    260.0,
                    height,
                )
            }
            Above::NewLabel(_) => {
                let field =
                    parts::input(&look, "Name of the label", &self.label_name, "Work", None, Some(Msg::CreateLabel));
                let colours = parts::label_colours(&look, self.label_colour, Msg::LabelColour);
                dialog("New label", vec![field, colours], ("Create", Msg::CreateLabel))
            }
            Above::LabelMenu(id, x, y) => {
                let label = self.shared.label(id)?;
                let colours = parts::label_colours(&look, label.colour, |colour| Msg::PaintLabel(id, colour));
                let mut items =
                    vec![Choice::new(icons::TRASH_2, "Delete this label", Msg::Above(Above::DropLabel(id)))];
                items[0].ink = Some(look.danger);
                let menu = long_menu(&look, &label.name, if narrow { w } else { 312.0 }, h * 0.7, items);
                put(menu.with(row().wide().inset(8.0, 4.0, 8.0, 8.0).with(colours)), x, y, 312.0, 140.0)
            }
            Above::DropLabel(id) => {
                let name = self.shared.label(id).map(|l| l.name.clone())?;
                let text = "It is taken off every mail that has it. The mails stay where they are.";
                let words = crate::look::tell(text, 14.5, 450.0, look.ink2, 21.0, 0);
                dialog(&format!("Delete the label “{name}”?"), vec![words], ("Delete", Msg::DeleteLabel(id)))
            }
            Above::Gallery(id, index) => self.gallery(id, index, t, cx)?,
            Above::Selected(id, x, y) => {
                let one = |name: &str, then| {
                    row()
                        .h(40.0)
                        .pads(14.0, 0.0)
                        .round(10.0)
                        .with(say(name, 14.0, 600.0, look.paper))
                        .on_click(then)
                        .no_focus()
                        .name(name)
                };
                let bar = row()
                    .round(14.0)
                    .pad(3.0)
                    .fill(look.ink)
                    .shadow(SHADOW)
                    .with(one("Copy", Msg::CopySelected(id)))
                    .with(one("Select all", Msg::SelectAll(id)));
                let x = (x - 90.0).clamp(12.0, (w - 200.0).max(12.0));
                stack()
                    .wide()
                    .tall()
                    .with(bar.place(Side::Start, Side::Start).offset(x, (y - 76.0).max(cx.safe[1] + 8.0)))
            }
        })
    }

    fn open_ids(&self, id: i64) -> Vec<i64> {
        self.inbox.line(id).filter(|l| !l.mails.is_empty()).map_or_else(|| vec![id], |l| l.mails.clone())
    }

    fn gallery(&self, id: i64, index: usize, t: f32, cx: &mut Cx<Msg>) -> Option<El<Msg>> {
        let message = self.mail.message(id)?;
        let all: Vec<usize> = (0..message.attachments.len())
            .filter(|i| {
                let f = &message.attachments[*i];
                !f.inline && present::file(&f.name, &f.kind).1 == present::FileKind::Picture
            })
            .collect();
        let at = all.iter().position(|i| *i == index)?;
        let (w, h) = cx.size;
        let white = [255, 255, 255, 255];
        let dark = crate::look::Look { ink: white, ink2: white, field: [255, 255, 255, 40], ..self.shared.look };
        let (pw, ph) = (w - if self.shared.narrow { 0.0 } else { 160.0 }, h - 130.0 - cx.safe[1] - cx.safe[3]);
        let key = format!("file:{id}:{index}");
        let small = format!("thumb:{id}:{index}");
        let account = &message.summary.account;
        let scale = self.shared.scale;
        let found = self.shared.pictures.get(&key, account, pw * scale * 0.9, 1.0);
        // The small one stands in until the large one is there.
        let found = found.or_else(|| self.shared.pictures.get(&small, account, 336.0, 1.0));
        let shown = stack()
            .size(pw, ph)
            .middle()
            .maybe(found.map(|(p, _)| denlomail_kit::node::picture(p).size(pw, ph).whole()));
        let file = &message.attachments[index];
        let step = |to: usize| Msg::Above(Above::Gallery(id, all[to]));
        let top = row()
            .wide()
            .gap(4.0)
            .inset(20.0, 8.0 + cx.safe[1], 8.0, 8.0)
            .with(column().wide().with(say(file.name.as_str(), 15.0, 650.0, white)).with(say(
                format!("{} of {}, {}", at + 1, all.len(), present::size(file.size)),
                13.0,
                450.0,
                [255, 255, 255, 180],
            )))
            .with(icon_button(&dark, icons::DOWNLOAD, "Save", 48.0, Msg::SaveFile(id, index)))
            .with(icon_button(&dark, icons::EXTERNAL_LINK, "Open", 48.0, Msg::OpenFile(id, index)))
            .with(icon_button(&dark, icons::X, "Close", 48.0, Msg::CloseAbove));
        let before = (at > 0).then(|| {
            icon_button(&dark, icons::CHEVRON_LEFT, "The one before", 56.0, step(at - 1))
                .fill([0, 0, 0, 90])
                .place(Side::Start, Side::Middle)
                .offset(12.0, 0.0)
        });
        let after = (at + 1 < all.len()).then(|| {
            icon_button(&dark, icons::CHEVRON_RIGHT, "The next one", 56.0, step(at + 1))
                .fill([0, 0, 0, 90])
                .place(Side::End, Side::Middle)
                .offset(-12.0, 0.0)
        });
        Some(
            stack()
                .wide()
                .tall()
                .with(cover((236.0 * t) as u8, Msg::CloseAbove))
                .with(shown.place(Side::Middle, Side::Middle).offset(0.0, 20.0))
                .maybe(before)
                .maybe(after)
                .with(top.place(Side::Start, Side::Start)),
        )
    }
}

fn cx_safe(cx: &Cx<Msg>) -> f32 {
    cx.safe[3]
}
