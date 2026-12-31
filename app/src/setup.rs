//! Adding an account.

use crate::look::{Look, say, tell, title};
use crate::parts;
use crate::present;
use crate::settings::proxy_form::{self, Ask, Form, field, reveal};
use crate::shared::{Input, Shared};
use denlomail_core::account::split_address;
use denlomail_core::provider::Found;
use denlomail_core::proxy::{Via, Way};
use denlomail_core::{Account, AuthKind, Server};
use denlomail_engine::{Command, Event};
use denlomail_kit::node::{El, column, icon, row, scroll, stack};
use denlomail_kit::stage::{Cx, Keyboard};
use denlomail_kit::text::{Side, key_of};
use denlomail_kit::{icons, thin};

#[derive(Debug, Clone)]
pub enum Msg {
    Back,
    /// The address was changed, so what was found for it no longer counts.
    Address,
    Edited,
    /// Enter in a field, or the button.
    Go(Field),
    Reveal,
    Help,
    UseProxy,
    NoProxy,
    Proxy(proxy_form::Msg),
}

#[derive(Debug, Clone, Copy)]
pub enum Field {
    Address,
    Name,
    Receiving,
    Sending,
    Password,
    AppId,
    /// The button below the fields.
    Button,
}

#[derive(Debug, Default, PartialEq)]
enum Step {
    #[default]
    Address,
    /// The servers were found.
    Found(Box<Found>),
    ByHand,
}

#[derive(Debug, Default, PartialEq, Eq)]
enum Busy {
    #[default]
    No,
    Finding,
    Connecting,
    Browser,
}

struct Inputs {
    address: Input,
    name: Input,
    password: Input,
    receiving: Input,
    sending: Input,
    app_id: Input,
}

impl Default for Inputs {
    fn default() -> Self {
        Inputs {
            address: Input::new("setup address"),
            name: Input::new("setup name"),
            password: Input::secret("setup password"),
            receiving: Input::new("setup receiving"),
            sending: Input::new("setup sending"),
            app_id: Input::new("setup app id"),
        }
    }
}

#[derive(Default)]
pub struct Setup {
    inputs: Inputs,
    step: Step,
    busy: Busy,
    trouble: Option<String>,
    shown: bool,
    /// Open while this account gets a proxy of its own.
    proxy: Option<Form>,
    way: Way,
}

/// The account for servers the person typed in.
fn by_hand(email: &str, receiving: &str, sending: &str) -> denlomail_core::Result<Account> {
    split_address(email)?;
    let server = |text: &str, port, what: &str| {
        if text.trim().is_empty() {
            return Err(denlomail_core::Error::Invalid(format!("the {what} server is missing")));
        }
        Server::parse(text, port)
    };
    Ok(Account {
        email: email.trim().to_owned(),
        name: String::new(),
        username: email.trim().to_owned(),
        imap: server(receiving, 993, "receiving")?,
        smtp: server(sending, 465, "sending")?,
        auth: AuthKind::Password,
        server_files_sent: false,
        way: Way::App,
    })
}

fn msg(msg: Msg) -> crate::Msg {
    crate::Msg::Setup(msg)
}

/// An envelope before a rising sun.
fn mark(look: &Look) -> El<crate::Msg> {
    stack()
        .size(76.0, 74.0)
        .with(stack().size(46.0, 46.0).round(23.0).fill(look.lead).place(Side::Middle, Side::Start))
        .with(stack().size(64.0, 40.0).round(9.0).fill(look.paper).place(Side::Middle, Side::End))
        .with(icon(icons::MAIL, 64.0, look.ink).stroke(1.3).place(Side::Middle, Side::End).offset(0.0, 12.0))
}

impl Setup {
    pub fn view(&self, shared: &Shared, cx: &mut Cx<crate::Msg>) -> El<crate::Msg> {
        let look = &shared.look;
        let phone = shared.narrow;
        let pad = if !phone {
            32.0
        } else if cx.size.0 < 390.0 {
            18.0
        } else {
            22.0
        };
        let outer = if phone { 20.0 } else { 24.0 };
        let room = (cx.size.0 - 2.0 * outer).min(420.0) - 2.0 * pad;
        let card = column()
            .wide()
            .most_wide(420.0)
            .pads(pad, pad)
            .gap(14.0)
            .round(24.0)
            .fill(look.paper)
            .shadow(crate::look::SHADOW);
        let card = self.card(card, shared, cx, room);
        let top = if phone { cx.safe[1] } else { 0.0 };
        let back = !shared.accounts.is_empty() || self.step != Step::Address;
        let back = back.then(|| {
            row()
                .gap(8.0)
                .h(40.0)
                .inset(10.0, 0.0, 14.0, 0.0)
                .round(12.0)
                .hover(thin(look.side_sel, 150))
                .with(icon(icons::ARROW_LEFT, 18.0, look.side_ink))
                .with(say("Back", 14.0, 650.0, look.side_ink))
                .on_click(msg(Msg::Back))
                .name("Back")
        });
        let corner = row().wide().h(56.0).pads(8.0, 0.0).maybe(back);
        // The keyboard takes its room, so all fields can still be reached.
        let under = cx.safe[3];
        let height = cx.size.1 - top - under;
        let page = column()
            .wide()
            .least_tall(height)
            .align(Side::Middle)
            .with(corner)
            .with(stack().tall())
            .with(column().wide().align(Side::Middle).pads(outer, 0.0).with(card))
            .with(stack().tall())
            // As much below as the way back takes above, so the card sits in the middle.
            .with(stack().h(56.0));
        let page = column().wide().inset(0.0, 0.0, 0.0, 0.0).with(page);
        column().wide().tall().fill(look.side).inset(0.0, top, 0.0, under).with(scroll(
            key_of("setup"),
            look.side,
            page,
        ))
    }

    fn card(&self, card: El<crate::Msg>, shared: &Shared, cx: &mut Cx<crate::Msg>, room: f32) -> El<crate::Msg> {
        let look = &shared.look;
        let inputs = &self.inputs;
        for (input, kind) in [
            (&inputs.address, Keyboard::Address),
            (&inputs.receiving, Keyboard::Address),
            (&inputs.sending, Keyboard::Address),
            (&inputs.app_id, Keyboard::Address),
            (&inputs.password, Keyboard::Secret),
        ] {
            cx.memory.set_keyboard(input.key, kind);
        }
        let head = column()
            .wide()
            .align(Side::Middle)
            .gap(6.0)
            .with(mark(look))
            .with(stack().h(4.0))
            .with(title("Add your mail account", if room < 300.0 { 21.0 } else { 24.0 }, look.ink, 0))
            .with(
                say(
                    "Which address do you want to read here?",
                    if room < 300.0 { 13.0 } else { 14.0 },
                    450.0,
                    look.ink2,
                )
                .shrink(),
            );
        let edit = |name: &str, input: &Input, hint: &str, changed: Msg, at: Field| {
            field(look, name, input, hint, msg(changed), msg(Msg::Go(at)), None)
        };
        let mut card = card.with(head).with(edit(
            "Mail address",
            &inputs.address,
            "name@example.com",
            Msg::Address,
            Field::Address,
        ));
        let microsoft = matches!(&self.step, Step::Found(f) if f.account.auth == AuthKind::Microsoft);
        match &self.step {
            Step::Address => {}
            Step::Found(found) => card = card.with(Self::service(look, found)),
            Step::ByHand => {
                card = card
                    .with(tell(
                        "No servers were found for this address. Your provider's help pages name them.",
                        13.5,
                        450.0,
                        look.ink2,
                        19.0,
                        0,
                    ))
                    .with(edit(
                        "Receiving server (IMAP)",
                        &inputs.receiving,
                        "imap.example.com:993",
                        Msg::Edited,
                        Field::Receiving,
                    ))
                    .with(edit(
                        "Sending server (SMTP)",
                        &inputs.sending,
                        "smtp.example.com:465",
                        Msg::Edited,
                        Field::Sending,
                    ));
            }
        }
        if self.step != Step::Address {
            card =
                card.with(edit("Your name, as others see it", &inputs.name, "Alex Morgan", Msg::Edited, Field::Name));
            if !microsoft {
                let eye = Some((self.shown, msg(Msg::Reveal)));
                let own = matches!(&self.step, Step::Found(f) if f.app_password);
                card = card.with(field(
                    look,
                    if own { "App password" } else { "Password" },
                    &inputs.password,
                    "",
                    msg(Msg::Edited),
                    msg(Msg::Go(Field::Password)),
                    eye,
                ));
            } else if !shared.choices.has_microsoft_id {
                card = card
                    .with(tell(
                        "Signing in with Microsoft needs this app's id from its registration there. It is asked for once.",
                        13.0, 450.0, look.ink2, 19.0, 0,
                    ))
                    .with(edit("App id", &inputs.app_id, "", Msg::Edited, Field::AppId));
            }
            card = card.with(self.proxy_part(shared, cx, room));
        }
        if let Some(trouble) = &self.trouble {
            card = card.with(
                row()
                    .wide()
                    .align(Side::Start)
                    .gap(9.0)
                    .pad(12.0)
                    .round(12.0)
                    .fill(thin(look.danger, 24))
                    .with(icon(icons::CIRCLE_ALERT, 18.0, look.danger).stroke(2.0))
                    .with(column().wide().with(tell(present::sentence(trouble), 13.5, 500.0, look.danger, 19.0, 0))),
            );
        }
        let label = match self.busy {
            Busy::Finding => "Looking for your mail…",
            Busy::Connecting => "Connecting…",
            Busy::Browser => "Finish in your browser…",
            Busy::No if self.step == Step::Address => "Continue",
            Busy::No if microsoft => "Sign in with Microsoft",
            Busy::No => "Connect",
        };
        let button =
            parts::main_button(look, None, label, msg(Msg::Go(Field::Button))).h(46.0).wide().key(key_of("setup go"));
        card.with(button).with(column().wide().align(Side::Middle).with(tell(
            "Your password is kept on this device and sent only to your mail provider.",
            12.5,
            450.0,
            look.ink2,
            18.0,
            0,
        )))
    }

    /// What was found, and what has to be known before typing a password.
    fn service(look: &Look, found: &Found) -> El<crate::Msg> {
        let head = row().wide().gap(8.0).with(icon(icons::CIRCLE_CHECK, 18.0, look.ink).stroke(2.0)).with(
            column().wide().with(tell(format!("Your mail is at {}", found.service), 14.0, 650.0, look.ink, 20.0, 0)),
        );
        let mut out = column().wide().gap(6.0).pad(14.0).round(14.0).fill(look.lead_soft).with(head);
        if let Some(hint) = found.hint {
            out = out.with(tell(hint, 13.0, 450.0, look.ink, 19.0, 0));
        }
        if found.help_url.is_some() {
            out = out.with(
                row().with(
                    row()
                        .gap(6.0)
                        .h(32.0)
                        .pads(10.0, 0.0)
                        .round(9.0)
                        .fill(look.paper)
                        .edge(look.line)
                        .with(icon(icons::EXTERNAL_LINK, 14.0, look.ink).stroke(2.0))
                        .with(say("Open that page", 13.0, 650.0, look.ink))
                        .on_click(msg(Msg::Help))
                        .name("Open that page"),
                ),
            );
        }
        out
    }

    fn proxy_part(&self, shared: &Shared, cx: &mut Cx<crate::Msg>, room: f32) -> El<crate::Msg> {
        let look = &shared.look;
        let Some(form) = &self.proxy else {
            return row().with(parts::text_button(
                look,
                Some(icons::GLOBE),
                "Reach it through a proxy",
                msg(Msg::UseProxy),
            ));
        };
        let inside = form.view(shared, cx, room - 26.0, false, "This account will use it.", &|m| msg(Msg::Proxy(m)));
        column()
            .wide()
            .gap(6.0)
            .with(column().wide().pads(12.0, 12.0).round(14.0).fill(look.list).edge(look.line).with(inside))
            .with(row().with(parts::text_button(look, Some(icons::X), "Don't use a proxy", msg(Msg::NoProxy))))
    }

    /// False when it should close.
    pub fn update(&mut self, message: Msg, shared: &mut Shared, cx: &mut Cx<crate::Msg>) -> bool {
        match message {
            Msg::Back => {
                cx.memory.set_focus(None);
                if self.step == Step::Address || self.busy != Busy::No {
                    *self = Setup::default();
                    return false;
                }
                self.start_over();
            }
            Msg::Address => {
                if self.step != Step::Address || self.busy == Busy::Finding {
                    self.start_over();
                }
                self.trouble = None;
            }
            Msg::Edited => self.trouble = None,
            Msg::Go(from) => self.go(from, shared, cx),
            Msg::Reveal => {
                self.shown = !self.shown;
                reveal(&self.inputs.password, self.shown);
            }
            Msg::Help => {
                if let Step::Found(found) = &self.step
                    && let Some(url) = found.help_url
                {
                    cx.browse(url);
                }
            }
            Msg::UseProxy => {
                let mut form = Form::new("new");
                form.update(proxy_form::Msg::Via(Some(Via::Ssh)), cx);
                self.proxy = Some(form);
            }
            Msg::NoProxy => (self.proxy, self.way, self.trouble) = (None, Way::App, None),
            Msg::Proxy(message) => {
                // What was accepted before no longer counts once it is changed.
                if !matches!(message, proxy_form::Msg::Reveal | proxy_form::Msg::Next(_)) {
                    (self.way, self.trouble) = (Way::App, None);
                }
                if let Some(Ask::Try(proxy)) = self.proxy.as_mut().and_then(|form| form.update(message, cx)) {
                    shared.engine.send(Command::TryProxy(proxy));
                }
            }
        }
        true
    }

    fn start_over(&mut self) {
        (self.step, self.busy, self.trouble) = (Step::Address, Busy::No, None);
        self.inputs.password.set("");
    }

    /// Goes on from a field: to the next one, or does what the button says.
    fn go(&mut self, from: Field, shared: &mut Shared, cx: &mut Cx<crate::Msg>) {
        if self.busy != Busy::No {
            return;
        }
        let inputs = &self.inputs;
        let microsoft = matches!(&self.step, Step::Found(f) if f.account.auth == AuthKind::Microsoft);
        let next = match (&self.step, from) {
            (Step::Address, _) => return self.find(shared),
            (Step::ByHand, Field::Address) => Some(&inputs.receiving),
            (Step::ByHand, Field::Receiving) => Some(&inputs.sending),
            (Step::ByHand, Field::Sending) | (_, Field::Address) => Some(&inputs.name),
            (_, Field::Name) if !microsoft => Some(&inputs.password),
            (_, Field::Name) if !shared.choices.has_microsoft_id => Some(&inputs.app_id),
            _ => None,
        };
        match next {
            Some(input) => cx.memory.set_focus(Some(input.key)),
            None => self.connect(shared, cx),
        }
    }

    /// Asks for the password of an account that is here already.
    pub fn again(&mut self, email: &str, shared: &Shared, cx: &mut Cx<crate::Msg>) {
        (self.step, self.trouble, self.busy) = (Step::Address, None, Busy::Finding);
        self.inputs.address.set(email);
        self.inputs.password.set("");
        cx.memory.set_focus(None);
        shared.engine.send(Command::Find(email.to_owned()));
    }

    fn find(&mut self, shared: &mut Shared) {
        let address = self.inputs.address.text().trim().to_owned();
        match split_address(&address) {
            Ok(_) => {
                (self.busy, self.trouble) = (Busy::Finding, None);
                shared.engine.send(Command::Find(address));
            }
            Err(e) => self.trouble = Some(e.to_string()),
        }
    }

    fn account(&self) -> denlomail_core::Result<Account> {
        let inputs = &self.inputs;
        let mut account = match &self.step {
            Step::Found(found) => found.account.clone(),
            _ => by_hand(&inputs.address.text(), &inputs.receiving.text(), &inputs.sending.text())?,
        };
        account.name = inputs.name.text().trim().to_owned();
        account.way = self.way.clone();
        Ok(account)
    }

    fn connect(&mut self, shared: &mut Shared, cx: &mut Cx<crate::Msg>) {
        if self.proxy.is_some() && self.way == Way::App {
            self.trouble = Some("check the proxy first, or don't use one".into());
            return;
        }
        let account = match self.account() {
            Ok(account) => account,
            Err(e) => return self.trouble = Some(e.to_string()),
        };
        self.trouble = None;
        if account.auth == AuthKind::Microsoft {
            if !shared.choices.has_microsoft_id {
                let id = self.inputs.app_id.text().trim().to_owned();
                if id.is_empty() {
                    return self.trouble = Some("the app id is missing".into());
                }
                shared.engine.send(Command::MicrosoftId(id));
                shared.choices.has_microsoft_id = true;
            }
            self.busy = Busy::Browser;
            shared.engine.send(Command::AddWithMicrosoft(account));
        } else {
            let password = self.inputs.password.text();
            if password.is_empty() {
                cx.memory.set_focus(Some(self.inputs.password.key));
                return self.trouble = Some("type your password".into());
            }
            self.busy = Busy::Connecting;
            shared.engine.send(Command::AddWithPassword(account, password));
        }
    }

    /// True once an account was added.
    pub fn hear(&mut self, event: &Event, _shared: &mut Shared, cx: &mut Cx<crate::Msg>) -> bool {
        match event {
            Event::Found(result) if self.busy == Busy::Finding => {
                self.busy = Busy::No;
                match result {
                    Ok(found) => {
                        self.step = Step::Found(found.clone());
                        cx.memory.set_focus(Some(self.inputs.name.key));
                    }
                    // A typing mistake needs another try, an unknown domain its servers.
                    Err(not) => match split_address(&self.inputs.address.text()) {
                        Ok(_) if not.by_hand => {
                            self.step = Step::ByHand;
                            cx.memory.set_focus(Some(self.inputs.receiving.key));
                        }
                        _ => self.trouble = Some(not.why.clone()),
                    },
                }
            }
            Event::Added(result) if matches!(self.busy, Busy::Connecting | Busy::Browser) => match result {
                Ok(_) => {
                    *self = Setup::default();
                    cx.memory.set_focus(None);
                    return true;
                }
                Err(text) => (self.busy, self.trouble) = (Busy::No, Some(text.clone())),
            },
            _ => {}
        }
        if let Some(proxy) = self.proxy.as_mut().and_then(|form| form.hear(event)) {
            self.way = Way::Own(proxy);
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use denlomail_core::Security;

    #[test]
    fn servers_by_hand() {
        let account = by_hand(" alex@example.com ", "imap.example.com", "smtp.example.com:587").unwrap();
        assert_eq!(account.email, "alex@example.com");
        assert_eq!(account.imap, Server::new("imap.example.com", 993, Security::Tls));
        assert_eq!(account.smtp, Server::new("smtp.example.com", 587, Security::StartTls));
        for (email, receiving, sending) in [
            ("alex", "imap.example.com", "smtp.example.com"),
            ("alex@example.com", "", "smtp.example.com"),
            ("alex@example.com", "imap.example.com", " "),
            ("alex@example.com", "imap.example.com:x", "smtp.example.com"),
        ] {
            assert!(by_hand(email, receiving, sending).is_err(), "{email} {receiving} {sending}");
        }
    }
}
