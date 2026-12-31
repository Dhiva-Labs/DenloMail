//! A few fields and a long list in place of the mail app, to try typing and
//! drawing on a phone. Only built with the `sample` feature.

use crate::{Phone, Problem};
use denlomail_kit::node::{El, Field, FieldLook, column, field, row, scroll, words};
use denlomail_kit::shell::{self, Said, Setup, Waker};
use denlomail_kit::stage::{App, Cx, Key, Keyboard, Mods};
use denlomail_kit::text::{Type, key_of};
use denlomail_kit::{Ink, ink};
use denlomail_pen::{Look, Pen};
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::OnceLock;
use winit::platform::android::activity::AndroidApp;

pub(crate) enum News {
    Files(Vec<PathBuf>),
    Mailto(String),
    Dark(bool),
}

static WAKER: OnceLock<Waker<News>> = OnceLock::new();

pub(crate) fn say(said: Said<News>) {
    if let Some(waker) = WAKER.get() {
        waker.say(said);
    }
}

#[derive(Clone)]
enum Msg {
    Nothing,
    Search,
    Copy,
    Paste,
    Open,
    Files,
}

struct Sample {
    address: Rc<RefCell<Pen>>,
    search: Rc<RefCell<Pen>>,
    secret: Rc<RefCell<Pen>>,
    number: Rc<RefCell<Pen>>,
    mail: Rc<RefCell<Pen>>,
    dark: bool,
    said: String,
}

pub(crate) fn start(app: AndroidApp) -> Result<(), Problem> {
    let sample = |pen: Pen| Rc::new(RefCell::new(pen));
    let setup = Setup {
        title: "Sample".into(),
        id: "denlomail".into(),
        size: (400.0, 800.0),
        least: (300.0, 400.0),
        touch: true,
        icon: None,
        android: app,
    };
    shell::run(
        setup,
        Box::new(Phone),
        |waker| {
            let _ = WAKER.set(waker);
            Ok(Sample {
                address: sample(Pen::line("")),
                search: sample(Pen::line("")),
                secret: sample(Pen::secret("")),
                number: sample(Pen::line("")),
                mail: sample(Pen::rich()),
                dark: false,
                said: "Nothing yet".into(),
            })
        },
        News::Dark,
    )?;
    Ok(())
}

impl Sample {
    fn colours(&self) -> (Ink, Ink, Ink) {
        if self.dark {
            (ink("#151022"), ink("#F1EDFA"), ink("#2C2444"))
        } else {
            (ink("#F7F6FA"), ink("#1B1530"), ink("#E3E0EB"))
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn input(
        &self,
        cx: &mut Cx<Msg>,
        name: &str,
        hint: &str,
        pen: &Rc<RefCell<Pen>>,
        kind: Keyboard,
        one_line: bool,
        entered: Msg,
    ) -> El<Msg> {
        let (_, text, line) = self.colours();
        let id = key_of(name);
        cx.memory.set_keyboard(id, kind);
        let words = Look {
            family: denlomail_kit::text::FAMILY.into(),
            size: 16.0,
            line_height: 1.5,
            weight: 400.0,
            ink: text,
            soft: ink("#8A84A0"),
            link: ink("#3B2C66"),
            marker: ink("#EAF5B4"),
            scale: cx.scale,
        };
        let look = FieldLook {
            words,
            caret: text,
            selection: ink("#CDEB3C80"),
            hint: hint.into(),
            hint_ink: ink("#8A84A0"),
            one_line,
        };
        let inner =
            Field { pen: pen.clone(), look, pictures: None, changed: Some(Msg::Nothing), entered: Some(entered) };
        let height = if one_line { 48.0 } else { 120.0 };
        column().pads(12.0, 10.0).edge(line).round(12.0).wide().least_tall(height).with(field(inner).key(id).wide())
    }

    fn button(&self, label: &'static str, msg: Msg) -> El<Msg> {
        let (_, text, line) = self.colours();
        column().pads(14.0, 12.0).edge(line).round(12.0).with(words(label, Type::new(15.0, 600.0, text))).on_click(msg)
    }
}

impl App for Sample {
    type Msg = Msg;
    type News = News;

    fn view(&mut self, cx: &mut Cx<Msg>) -> El<Msg> {
        let (back, text, line) = self.colours();
        let [left, top, right, bottom] = cx.safe;
        let buttons = row()
            .gap(8.0)
            .with(self.button("Copy", Msg::Copy))
            .with(self.button("Paste", Msg::Paste))
            .with(self.button("Open", Msg::Open))
            .with(self.button("Files", Msg::Files));
        let rows = (1..=300).map(|n| {
            row()
                .pads(4.0, 10.0)
                .gap(12.0)
                .line_bottom(line)
                .wide()
                .with(column().size(40.0, 40.0).round(20.0).fill(ink(if n % 2 == 0 { "#CDEB3C" } else { "#DCD5F0" })))
                .with(
                    column()
                        .wide()
                        .with(words(format!("Sender number {n}"), Type::new(16.0, 600.0, text)))
                        .with(words("Subject of a mail that is in this list", Type::new(15.0, 500.0, text)))
                        .with(words("And the first words of what it says, cut short", Type::new(14.0, 400.0, text))),
                )
        });
        let page = column()
            .pads(16.0, 12.0)
            .gap(10.0)
            .wide()
            .with(self.input(cx, "address", "Address", &self.address.clone(), Keyboard::Address, true, Msg::Nothing))
            .with(self.input(cx, "search", "Search", &self.search.clone(), Keyboard::Search, true, Msg::Search))
            .with(self.input(cx, "secret", "Password", &self.secret.clone(), Keyboard::Secret, true, Msg::Nothing))
            .with(self.input(cx, "number", "Port", &self.number.clone(), Keyboard::Number, true, Msg::Nothing))
            .with(self.input(cx, "mail", "Write", &self.mail.clone(), Keyboard::Text, false, Msg::Nothing))
            .with(buttons)
            .with(words(self.said.clone(), Type::new(14.0, 400.0, text)))
            .with_all(rows);
        column().fill(back).wide().tall().inset(left, top, right, bottom).with(scroll(key_of("page"), back, page))
    }

    fn update(&mut self, msg: Msg, cx: &mut Cx<Msg>) {
        match msg {
            Msg::Nothing => {}
            Msg::Search => self.said = format!("Searched for {}", self.search.borrow().text()),
            Msg::Copy => cx.copy(self.mail.borrow().text()),
            Msg::Paste => {
                // The clipboard can only be asked for through the system's part.
                self.said = crate::java::paste().map_or_else(|| "Nothing to paste".into(), |clip| clip.text);
            }
            Msg::Open => cx.browse("https://example.com/"),
            Msg::Files => crate::java::run("Choosing files", |env, activity| {
                env.call_method(activity, jni::jni_str!("pickFiles"), jni::jni_sig!("()V"), &[])?;
                Ok(())
            }),
        }
    }

    fn hear(&mut self, news: News, cx: &mut Cx<Msg>) {
        match news {
            News::Files(files) => {
                let names: Vec<_> = files.iter().filter_map(|f| f.file_name()?.to_str()).collect();
                self.said = format!("Files: {}", names.join(", "));
            }
            News::Mailto(address) => self.said = address,
            News::Dark(dark) => {
                self.dark = dark;
                cx.title(if dark { "bars:light" } else { "bars:dark" });
            }
        }
    }

    fn key(&mut self, key: &Key, _mods: Mods, _typing: bool, cx: &mut Cx<Msg>) -> bool {
        if *key == Key::Back {
            if cx.memory.focus.is_some() {
                cx.memory.set_focus(None);
            } else {
                cx.title("leave");
            }
            return true;
        }
        false
    }
}
