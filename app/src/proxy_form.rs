//! The computer in between, as it is entered: for the whole app, for one
//! account, or for the account that is being added.

use crate::look::{Look, say, tell};
use crate::parts;
use crate::present;
use crate::shared::{Input, Shared};
use denlomail_core::proxy::{Proxy, Via};
use denlomail_engine::Event;
use denlomail_kit::node::{El, Len, Role, column, icon, row, stack};
use denlomail_kit::stage::{Cx, Keyboard};
use denlomail_kit::text::{Side, key_of};
use denlomail_kit::{Icon, icons};
use denlomail_pen::Pen;

#[derive(Debug, Clone)]
pub enum Msg {
    /// Another kind of proxy, or none.
    Via(Option<Via>),
    Edited,
    /// Enter in the field at this place.
    Next(u8),
    Use,
    Trust,
    Distrust,
    Reveal,
}

/// What the form asks its screen to do.
pub enum Ask {
    /// Try this proxy, and use it if it works.
    Try(Proxy),
    /// Use no proxy.
    Off,
}

pub struct Form {
    /// Tells its fields apart from those of the other forms.
    id: String,
    pub via: Option<Via>,
    server: Input,
    port: Input,
    user: Input,
    password: Input,
    reveal: bool,
    /// What is in use now; the password of it is never shown.
    saved: Option<Proxy>,
    trying: Option<Proxy>,
    answer: Option<Result<(), String>>,
    /// The key of an SSH server that the person has to judge.
    unknown: Option<String>,
}

/// What is in the fields, as a proxy.
fn read(via: Via, server: &str, port: &str, user: &str, password: &str) -> denlomail_core::Result<Proxy> {
    let port = port.trim();
    let proxy = Proxy {
        via,
        host: server.trim().into(),
        // What isn't a port becomes 0, which the check refuses.
        port: if port.is_empty() { via.usual_port() } else { port.parse().unwrap_or(0) },
        username: user.trim().into(),
        password: password.into(),
        known_key: None,
    };
    proxy.check()?;
    Ok(proxy)
}

/// A field with its name above it; `secret` adds the eye that shows what is in it.
pub fn field<M: Clone>(
    look: &Look,
    name: &str,
    input: &Input,
    hint: &str,
    changed: M,
    entered: M,
    eye: Option<(bool, M)>,
) -> El<M> {
    let Some((shown, toggle)) = eye else {
        return parts::input(look, name, input, hint, Some(changed), Some(entered));
    };
    let words = if shown { "Hide password" } else { "Show password" };
    let button = parts::icon_button(look, if shown { icons::EYE_OFF } else { icons::EYE }, words, 32.0, toggle);
    let inside = parts::bare_field(look, input, 14.5, 450.0, hint, Some(changed), Some(entered)).name(name);
    column().wide().gap(5.0).with(say(name, 12.5, 600.0, look.ink2)).with(
        row()
            .wide()
            .h(42.0)
            .inset(12.0, 0.0, 5.0, 0.0)
            .gap(4.0)
            .round(12.0)
            .fill(look.paper)
            .edge(look.line)
            .with(inside)
            .with(button),
    )
}

/// Shows a password, or hides it again.
pub fn reveal(input: &Input, shown: bool) {
    let mut pen = input.pen.borrow_mut();
    let (text, before) = (pen.text(), pen.version());
    *pen = if shown { Pen::line(&text) } else { Pen::secret(&text) };
    // It is drawn again only when its version differs from the old one.
    while pen.version() <= before {
        pen.set_text(&text);
    }
}

/// One of several beside each other, the chosen one lifted.
pub fn segments<M: Clone>(
    look: &Look,
    options: &[(&str, Option<Icon>)],
    chosen: Option<usize>,
    small: bool,
    then: impl Fn(usize) -> M,
) -> El<M> {
    let raised = if look.dark { look.side_sel } else { look.paper };
    let (height, pad, size) = if small { (30.0, 11.0, 13.0) } else { (34.0, 15.0, 13.5) };
    row().fill(look.field).round(12.0).pad(3.0).gap(2.0).with_all(options.iter().enumerate().map(
        |(i, (name, sign))| {
            let on = chosen == Some(i);
            let ink = if on { look.ink } else { look.ink2 };
            let one = row()
                .justify(Side::Middle)
                .gap(7.0)
                .h(height)
                .pads(pad, 0.0)
                .round(9.0)
                .maybe(sign.filter(|_| on).map(|s| icon(s, 15.0, ink).stroke(2.0)))
                .with(say(*name, size, 600.0, ink))
                .on_click(then(i))
                .role(Role::Switch(on))
                .name(*name);
            if on { one.fill(raised).edge(look.line) } else { one.hover(look.line) }
        },
    ))
}

impl Form {
    pub fn new(id: &str) -> Self {
        let input = |part: &str| Input::new(&format!("proxy {id} {part}"));
        Form {
            id: id.into(),
            via: None,
            server: input("server"),
            port: input("port"),
            user: input("user"),
            password: Input::secret(&format!("proxy {id} password")),
            reveal: false,
            saved: None,
            trying: None,
            answer: None,
            unknown: None,
        }
    }

    /// Fills the fields with what is in use. What was typed stays when nothing
    /// changed, so a proxy that failed can be corrected.
    pub fn load(&mut self, saved: Option<&Proxy>) {
        if self.saved.as_ref() == saved {
            return;
        }
        self.saved = saved.cloned();
        self.via = saved.map(|p| p.via);
        self.server.set(saved.map_or("", |p| &p.host));
        self.port.set(&saved.map_or(String::new(), |p| p.port.to_string()));
        self.user.set(saved.map_or("", |p| &p.username));
        self.password.set("");
    }

    fn read(&self) -> Option<denlomail_core::Result<Proxy>> {
        Some(read(self.via?, &self.server.text(), &self.port.text(), &self.user.text(), &self.password.text()))
    }

    /// Whether the fields say what is in use already.
    fn unchanged(&self) -> bool {
        match (&self.saved, self.read()) {
            (Some(saved), Some(Ok(now))) => {
                (saved.via, &saved.host, saved.port, &saved.username) == (now.via, &now.host, now.port, &now.username)
                    && now.password.is_empty()
            }
            _ => false,
        }
    }

    pub fn update(&mut self, msg: Msg, cx: &mut Cx<crate::Msg>) -> Option<Ask> {
        match msg {
            Msg::Via(via) => {
                if via == self.via {
                    return None;
                }
                self.via = via;
                (self.answer, self.unknown) = (None, None);
                if let Some(via) = via {
                    // A port that was only the usual one follows the kind.
                    let port = self.port.text();
                    if [Via::Ssh, Via::Socks5, Via::Http].iter().any(|v| v.usual_port().to_string() == port.trim()) {
                        self.port.set(&via.usual_port().to_string());
                    }
                    cx.memory.set_focus(Some(self.server.key));
                } else {
                    self.trying = None;
                    return self.saved.is_some().then_some(Ask::Off);
                }
            }
            Msg::Edited => {
                self.answer = None;
                // A question about another server's key is no longer asked.
                if self.unknown.take().is_some() {
                    self.trying = None;
                }
            }
            Msg::Next(0) => cx.memory.set_focus(Some(self.port.key)),
            Msg::Next(1) => cx.memory.set_focus(Some(self.user.key)),
            Msg::Next(2) => cx.memory.set_focus(Some(self.password.key)),
            Msg::Next(_) | Msg::Use => return self.try_now(),
            Msg::Trust => {
                let key = self.unknown.take()?;
                let proxy = self.trying.as_mut()?;
                proxy.known_key = Some(key);
                return Some(Ask::Try(proxy.clone()));
            }
            Msg::Distrust => (self.unknown, self.trying) = (None, None),
            Msg::Reveal => {
                self.reveal = !self.reveal;
                reveal(&self.password, self.reveal);
            }
        }
        None
    }

    fn try_now(&mut self) -> Option<Ask> {
        if self.trying.is_some() && self.unknown.is_none() {
            return None;
        }
        self.unknown = None;
        match self.read()? {
            Ok(proxy) => {
                self.answer = None;
                self.trying = Some(proxy.clone());
                Some(Ask::Try(proxy))
            }
            Err(e) => {
                self.answer = Some(Err(e.to_string()));
                None
            }
        }
    }

    /// The proxy that was just found to work.
    pub fn hear(&mut self, event: &Event) -> Option<Proxy> {
        self.trying.as_ref()?;
        match event {
            Event::Way(Ok(())) => {
                self.answer = Some(Ok(()));
                return self.trying.take();
            }
            Event::Way(Err(text)) => {
                self.answer = Some(Err(text.clone()));
                self.trying = None;
            }
            Event::UnknownKey(key) => self.unknown = Some(key.clone()),
            _ => {}
        }
        None
    }

    /// The fields and what came of the last try. `room` is the width it gets,
    /// `good` what a working proxy means here.
    pub fn view(
        &self,
        shared: &Shared,
        cx: &mut Cx<crate::Msg>,
        room: f32,
        off: bool,
        good: &str,
        wrap: &dyn Fn(Msg) -> crate::Msg,
    ) -> El<crate::Msg> {
        let look = &shared.look;
        let kinds = [Via::Ssh, Via::Socks5, Via::Http];
        let mut options: Vec<(&str, Option<Icon>)> =
            vec![("SSH", Some(icons::KEY_ROUND)), ("SOCKS5", None), ("HTTP", None)];
        if off {
            options.insert(0, ("Off", None));
        }
        let shift = usize::from(off);
        let chosen = match self.via {
            Some(via) => kinds.iter().position(|k| *k == via).map(|i| i + shift),
            None => off.then_some(0),
        };
        let seg = segments(look, &options, chosen, !off, |i| wrap(Msg::Via(i.checked_sub(shift).map(|i| kinds[i]))));
        let out = column().wide().gap(14.0).with(row().with(seg));
        let Some(via) = self.via else { return out };

        cx.memory.set_keyboard(self.server.key, Keyboard::Address);
        cx.memory.set_keyboard(self.port.key, Keyboard::Number);
        cx.memory.set_keyboard(self.user.key, Keyboard::Address);
        cx.memory.set_keyboard(self.password.key, Keyboard::Secret);
        let edited = || wrap(Msg::Edited);
        let plain = |name, input, hint, place| field(look, name, input, hint, edited(), wrap(Msg::Next(place)), None);
        let server = plain("Server", &self.server, "proxy.example.com", 0);
        let port_hint = via.usual_port().to_string();
        let port = plain("Port", &self.port, &port_hint, 1);
        let user = plain("User name", &self.user, if via == Via::Ssh { "Your name there" } else { "Not needed" }, 2);
        let password_hint = match via {
            _ if self.saved.as_ref().is_some_and(|p| p.via == via && !p.username.is_empty()) => "Unchanged",
            Via::Ssh => "Leave empty to use your key",
            _ => "Not needed",
        };
        let eye = Some((self.reveal, wrap(Msg::Reveal)));
        let password = field(look, "Password", &self.password, password_hint, edited(), wrap(Msg::Next(3)), eye);
        let cell = |share: f32, inside: El<crate::Msg>| column().width(Len::Fill(share)).with(inside);
        let line = |a: El<crate::Msg>, b: El<crate::Msg>| row().wide().gap(12.0).align(Side::Start).with(a).with(b);
        let form = if room >= 720.0 {
            row()
                .wide()
                .gap(12.0)
                .align(Side::Start)
                .with(cell(1.5, server))
                .with(cell(0.5, port))
                .with(cell(0.9, user))
                .with(cell(1.7, password))
        } else {
            let second = if room >= 440.0 {
                line(cell(1.0, user), cell(1.0, password))
            } else {
                column().wide().gap(12.0).with(user).with(password)
            };
            column().wide().gap(12.0).with(line(cell(1.0, server), column().w(84.0).with(port))).with(second)
        };
        out.with(form).with(self.outcome(look, room, good, wrap))
    }

    fn outcome(&self, look: &Look, room: f32, good: &str, wrap: &dyn Fn(Msg) -> crate::Msg) -> El<crate::Msg> {
        if let Some(key) = &self.unknown {
            let no = parts::button(look, None, "No", wrap(Msg::Distrust)).key(key_of((&self.id, "no")));
            let yes = parts::main_button(look, None, "Trust it", wrap(Msg::Trust)).key(key_of((&self.id, "trust")));
            return column()
                .wide()
                .gap(8.0)
                .pad(14.0)
                .round(12.0)
                .fill(look.lead_soft)
                .with(tell("Is this your server's key?", 14.0, 650.0, look.ink, 20.0, 0))
                .with(tell(
                    "This server is new here. Its owner can tell you whether this is its fingerprint:",
                    13.0,
                    450.0,
                    look.ink,
                    19.0,
                    0,
                ))
                .with(
                    column().wide().with_all(
                        chunks(key, ((room - 30.0) / 8.0) as usize)
                            .into_iter()
                            .map(|part| say(part, 13.0, 600.0, look.ink)),
                    ),
                )
                .with(row().gap(8.0).with(no).with(yes));
        }
        let checking = self.trying.is_some();
        let again = self.unchanged();
        let label = match (checking, again) {
            (true, _) => "Checking…",
            (false, true) => "Check again",
            (false, false) => "Use this proxy",
        };
        let button = if again || checking {
            parts::button(look, (!checking).then_some(icons::REFRESH_CW), label, wrap(Msg::Use))
        } else {
            parts::main_button(look, None, label, wrap(Msg::Use))
        }
        .key(key_of((&self.id, "use")));
        let said = match &self.answer {
            _ if checking => Some((None, "Trying it…".into(), 0)),
            Some(Ok(())) => Some((Some((icons::CIRCLE_CHECK, look.ok)), format!("Working. {good}"), "Working.".len())),
            Some(Err(text)) => Some((Some((icons::CIRCLE_ALERT, look.danger)), present::sentence(text), 0)),
            None => None,
        };
        let said = said.map(|(sign, text, bold)| {
            let ink = if matches!(&self.answer, Some(Err(_))) && !checking { look.danger } else { look.ink };
            let words = tell(text, 13.5, 450.0, ink, 19.0, 0).bold(if bold > 0 { vec![(0, bold)] } else { Vec::new() });
            row()
                .wide()
                .gap(10.0)
                .maybe(sign.map(|(sign, ink)| icon(sign, 18.0, ink).stroke(2.0)))
                .with(column().wide().with(words))
        });
        if room >= 440.0 {
            row().wide().gap(12.0).with(said.unwrap_or_else(|| stack().wide())).with(button)
        } else {
            column().wide().gap(12.0).maybe(said).with(row().with(button))
        }
    }
}

/// A long word without spaces, cut so that it fits.
fn chunks(text: &str, most: usize) -> Vec<String> {
    let letters: Vec<char> = text.chars().take(400).collect();
    letters.chunks(most.max(16)).map(|part| part.iter().collect()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fields_become_a_proxy() {
        let proxy = read(Via::Socks5, " 127.0.0.1 ", "", "", "").unwrap();
        assert_eq!((proxy.host.as_str(), proxy.port), ("127.0.0.1", 1080));
        assert_eq!(read(Via::Http, "proxy.example.com", " 3128 ", "", "").unwrap().port, 3128);
        assert_eq!(read(Via::Ssh, "host.example.com", "", "alex", "").unwrap().port, 22);
        for (via, host, port, user) in [
            (Via::Socks5, "", "", ""),
            (Via::Socks5, "a.example.com", "x", ""),
            (Via::Socks5, "a.example.com", "70000", ""),
            (Via::Socks5, "http://a.example.com", "", ""),
            (Via::Ssh, "a.example.com", "", ""),
        ] {
            assert!(read(via, host, port, user, "").is_err(), "{host} {port}");
        }
    }

    #[test]
    fn a_long_key_is_cut_into_lines() {
        assert_eq!(chunks(&"a".repeat(40), 16).len(), 3);
        assert_eq!(chunks("short", 0), ["short"]);
    }
}
