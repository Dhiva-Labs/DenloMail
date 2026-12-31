//! Writing a mail: what is being written and what happens to it.

mod letter;
mod pictures;
mod view;

pub use letter::{Letter, answer, go_on, pass_on};

use crate::shared::{Input, Shared, UNDO_SEND, Undo};
use denlomail_core::imap_client::Role;
use denlomail_engine::{Command, Event};
use denlomail_kit::paint::Picture;
use denlomail_kit::stage::{Cx, Key, Keyboard, Mods};
use denlomail_kit::text::key_of;
use denlomail_pen::{Colour, Kind, Mark, Move, Pen, Size};
use letter::{InText, Person};
use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};

/// How long after a change the text is put somewhere safe, in seconds.
const KEEP_AFTER: f64 = 3.0;
/// Letters kept on this device only; older ones make room.
const MOST_OFFERS: usize = 5;
/// The setting they are kept in.
pub const UNFINISHED: &str = "unfinished";

/// What opens above the sheet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pop {
    From,
    Kind,
    Colour,
    Link,
    Discard,
}

#[derive(Debug, Clone)]
pub enum Msg {
    Close,
    Gone(u64),
    Small(bool),
    Full,
    Send,
    Discard,
    Keep(u64),
    Open(Pop),
    Shut,
    From(String),
    /// Shows the Cc field (1) or the Bcc field (2).
    Show(usize),
    Changed(usize),
    Entered(usize),
    Remove(usize, usize),
    Take(usize),
    Subject,
    SubjectDone,
    Typed,
    Kind(Kind),
    Mark(Mark),
    Colour(Colour),
    LinkSet,
    LinkRemove,
    Picture,
    Attach,
    Undo,
    PictureSize(Size),
    PictureRemove,
    RemoveFile(usize),
    RemoveForwarded,
    ShowEarlier,
    DropEarlier,
    Poll,
    /// The answer to "Go on writing?".
    Resume(bool),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Picked {
    Picture,
    File,
}

/// The mail on the screen.
struct Doc {
    letter: Letter,
    serial: u64,
    people: [RefCell<Vec<Person>>; 3],
    inputs: [Input; 3],
    subject: Input,
    body: Input,
    link: Input,
    shown_pictures: Rc<RefCell<HashMap<String, Arc<Picture>>>>,
    cc: [bool; 2],
    /// Which field the suggestions are for, and which one the keys are on.
    suggest: Option<(usize, Vec<(String, String)>)>,
    chosen: usize,
    asked: usize,
    pop: Option<Pop>,
    full: bool,
    small: bool,
    earlier: bool,
    leaving: bool,
    trouble: String,
    /// What it held when it was opened.
    began: String,
    keeping: bool,
    kept_at: Option<String>,
    picked: Option<Picked>,
    /// Pictures still on their way into the text.
    pending: usize,
}

pub struct Write {
    doc: Option<Doc>,
    /// Sent, but the server hasn't said yet that it took them.
    sending: VecDeque<Letter>,
    /// Didn't go out while something else was being written.
    failed: Vec<Letter>,
    /// Drafts on their way to the server.
    saving: VecDeque<Letter>,
    /// Kept on this device only, to be offered again; the latest is last.
    offers: Vec<Letter>,
    asking: bool,
    thumbs: HashMap<PathBuf, Option<Arc<Picture>>>,
    done: (Sender<pictures::Done>, Receiver<pictures::Done>),
    /// Jobs on the thread that haven't come back.
    jobs: usize,
    polling: bool,
    serial: u64,
}

impl Default for Write {
    fn default() -> Self {
        Write {
            doc: None,
            sending: VecDeque::new(),
            failed: Vec::new(),
            saving: VecDeque::new(),
            offers: Vec::new(),
            asking: false,
            thumbs: HashMap::new(),
            done: channel(),
            jobs: 0,
            polling: false,
            serial: 0,
        }
    }
}

fn wrap(msg: Msg) -> crate::Msg {
    crate::Msg::Write(msg)
}

impl Doc {
    fn new(mut letter: Letter, serial: u64) -> Doc {
        let inputs = [Input::new("write to"), Input::new("write cc"), Input::new("write bcc")];
        let pen = match &letter.draft.html {
            Some(html) => Pen::from_html(html),
            None => {
                let mut pen = Pen::rich();
                if !letter.draft.text.is_empty() {
                    let page: String =
                        letter.draft.text.lines().map(|l| format!("<p>{}</p>", letter::escape(l))).collect();
                    pen = Pen::from_html(&page);
                }
                pen
            }
        };
        let mut pen = pen;
        // One that was being written goes on where it ends.
        if letter.keep {
            pen.step(Move::End, false);
        }
        let body = Input { pen: Rc::new(RefCell::new(pen)), key: key_of("write body") };
        let subject = Input::new("write subject");
        subject.set(&letter.draft.subject);
        let people = [&letter.draft.to, &letter.draft.cc, &letter.draft.bcc].map(|l| letter::people_in(l));
        let cc = [!people[1].is_empty(), !people[2].is_empty()];
        let trouble = std::mem::take(&mut letter.trouble);
        let mut doc = Doc {
            serial,
            people: people.map(RefCell::new),
            inputs,
            subject,
            body,
            link: Input::new("write link"),
            shown_pictures: Rc::default(),
            cc,
            suggest: None,
            chosen: 0,
            asked: 0,
            pop: None,
            full: false,
            small: false,
            earlier: false,
            leaving: false,
            trouble,
            began: String::new(),
            keeping: false,
            kept_at: None,
            picked: None,
            pending: 0,
            letter,
        };
        let mut shown = doc.shown_pictures.borrow_mut();
        for p in &doc.letter.pictures {
            if let Some(ready) = &p.ready {
                shown.insert(p.key.clone(), ready.shown.clone());
            }
        }
        drop(shown);
        doc.began = letter::keep(&doc.collect());
        doc
    }

    /// The letter as it stands now.
    fn collect(&self) -> Letter {
        let mut letter = self.letter.clone();
        let list = |i: usize| {
            let typed = self.inputs[i].text();
            let mut all: Vec<String> = self.people[i].borrow().iter().map(Person::written).collect();
            all.extend(letter::people_in(&typed).iter().map(Person::written));
            all.join(", ")
        };
        let pen = self.body.pen.borrow();
        letter.draft.to = list(0);
        letter.draft.cc = list(1);
        letter.draft.bcc = list(2);
        letter.draft.subject = self.subject.text();
        letter.draft.text = pen.text();
        letter.draft.html = Some(pen.html());
        letter
    }

    fn changed(&self) -> bool {
        self.letter.keep || letter::keep(&self.collect()) != self.began
    }

    /// Makes pills of what was typed into an address field.
    fn commit(&self, field: usize) {
        let typed = self.inputs[field].text();
        if typed.trim().is_empty() {
            return;
        }
        self.people[field].borrow_mut().extend(letter::people_in(&typed));
        self.inputs[field].set("");
    }

    fn commit_all(&self) {
        (0..3).for_each(|i| self.commit(i));
    }
}

impl Write {
    /// Begins writing; what was being written before is saved as a draft.
    pub fn open(&mut self, mut letter: Letter, shared: &mut Shared, cx: &mut Cx<crate::Msg>) {
        // Undone: it is not on its way any more.
        if letter.number != 0 {
            self.sending.retain(|l| l.number != letter.number);
            letter.number = 0;
        }
        let blank = letter.draft.to.is_empty()
            && letter.draft.subject.is_empty()
            && letter.draft.html.is_none()
            && letter.draft.text.is_empty()
            && letter.draft_of.is_none()
            && !letter.keep;
        // Asking for a new mail while one is put away brings that one back.
        if let Some(doc) = self.doc.as_mut().filter(|d| blank && d.small && !d.leaving) {
            doc.small = false;
            return;
        }
        if self.is_live() {
            self.close(shared, cx);
        }
        if blank && !self.offers.is_empty() {
            self.asking = true;
            return;
        }
        letter::begin(&mut letter, &shared.choices.signature);
        self.show(letter, shared, cx);
    }

    fn show(&mut self, mut letter: Letter, shared: &mut Shared, cx: &mut Cx<crate::Msg>) {
        if letter.from.is_empty() {
            letter.from = shared.accounts.first().map(|a| a.email.clone()).unwrap_or_default();
        }
        self.serial += 1;
        let missing: Vec<InText> = letter.pictures.iter().filter(|p| p.ready.is_none()).cloned().collect();
        let paths: Vec<PathBuf> = letter.files.clone();
        let doc = Doc::new(letter, self.serial);
        let first = if doc.people[0].borrow().is_empty() { doc.inputs[0].key } else { doc.body.key };
        for input in &doc.inputs {
            cx.memory.set_keyboard(input.key, Keyboard::Address);
        }
        cx.memory.set_focus(Some(first));
        self.doc = Some(doc);
        for p in missing {
            self.prepare(p.key, p.path, cx);
        }
        self.thumbnails(&paths, cx);
    }

    /// Offers what was still being written when the app was last closed.
    pub fn resume(&mut self, saved: &str, _shared: &mut Shared, _cx: &mut Cx<crate::Msg>) {
        self.offers = letter::kept_all(saved);
        self.asking = !self.offers.is_empty();
    }

    /// Writes down everything that exists nowhere but here.
    fn store(&self, shared: &Shared) {
        let writing = self.doc.as_ref().filter(|d| !d.leaving && d.changed()).map(Doc::collect);
        let all: Vec<&Letter> = self.offers.iter().chain(&self.saving).chain(&writing).collect();
        shared.engine.send(Command::Setting(UNFINISHED.into(), letter::keep_all(&all)));
    }

    fn set_aside(&mut self, letter: Letter) {
        self.offers.push(letter);
        if self.offers.len() > MOST_OFFERS {
            self.offers.remove(0);
        }
    }

    fn is_live(&self) -> bool {
        self.doc.as_ref().is_some_and(|d| !d.leaving)
    }

    /// Whether anything of it is on the screen, also while it is leaving.
    pub fn is_shown(&self) -> bool {
        self.asking || self.doc.is_some()
    }

    /// Whether a sheet is in front; put away as a bar, it isn't.
    pub fn is_open(&self) -> bool {
        self.asking || self.doc.as_ref().is_some_and(|d| !d.leaving && !d.small)
    }

    fn leave(&mut self, cx: &mut Cx<crate::Msg>) {
        if let Some(doc) = &mut self.doc {
            doc.leaving = true;
            doc.pop = None;
            doc.suggest = None;
            cx.memory.set_focus(None);
            cx.after(0.2, wrap(Msg::Gone(doc.serial)));
        }
    }

    /// Puts it away; something written is kept as a draft.
    fn close(&mut self, shared: &mut Shared, cx: &mut Cx<crate::Msg>) {
        let Some(doc) = &self.doc else { return };
        if doc.leaving {
            return;
        }
        doc.commit_all();
        if doc.changed() {
            let mut letter = doc.collect();
            letter.keep = true;
            let people: Vec<Person> = doc.people.iter().flat_map(|p| p.borrow().clone()).collect();
            // The server only takes a draft that is addressed properly.
            if !people.is_empty() && people.iter().all(|p| p.valid) {
                shared.engine.send(Command::SaveDraft(Box::new(letter::outgoing(&letter))));
                shared.say("Saving the draft…");
                self.saving.push_back(letter);
            } else {
                shared.say("Kept on this device");
                self.set_aside(letter);
            }
        }
        self.leave(cx);
        self.store(shared);
    }

    /// Sends what is being written.
    pub fn send(&mut self, shared: &mut Shared, cx: &mut Cx<crate::Msg>) {
        let number = shared.number();
        let Some(doc) = &mut self.doc else { return };
        if doc.leaving || doc.small {
            return;
        }
        doc.commit_all();
        doc.suggest = None;
        doc.pop = None;
        let mut letter = doc.collect();
        let people: Vec<Person> = doc.people.iter().flat_map(|p| p.borrow().clone()).collect();
        let html = letter.draft.html.clone().unwrap_or_default();
        let wrong = if doc.pending > 0 {
            Some("A picture is still being prepared. Send again in a moment.".into())
        } else {
            letter::not_ready(&people, letter::size_of(&letter, &html))
        };
        if let Some(wrong) = wrong {
            doc.trouble = wrong;
            return;
        }
        letter.keep = true;
        let outgoing = letter::outgoing(&letter);
        let held = shared.later(UNDO_SEND, Command::Send(Box::new(outgoing)));
        letter.number = number;
        shared.say_with("Sending…", Some((held, Undo::Sent(Rc::new(letter.clone())))), UNDO_SEND);
        self.sending.push_back(letter);
        self.leave(cx);
        self.store(shared);
    }

    pub fn add_files(&mut self, files: Vec<PathBuf>, _shared: &mut Shared, cx: &mut Cx<crate::Msg>) {
        let Some(doc) = &mut self.doc else { return };
        if doc.leaving {
            return;
        }
        doc.small = false;
        let into_text = match doc.picked.take() {
            Some(Picked::Picture) => true,
            Some(Picked::File) => false,
            None => cx.memory.focus == Some(doc.body.key),
        };
        let (in_text, attached): (Vec<PathBuf>, Vec<PathBuf>) =
            files.into_iter().partition(|p| into_text && pictures::is_picture(p));
        let new: Vec<PathBuf> = attached.into_iter().filter(|p| !doc.letter.files.contains(p)).collect();
        doc.letter.files.extend(new.iter().cloned());
        for path in in_text {
            let stem: String = path
                .file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .chars()
                .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
                .take(40)
                .collect();
            self.serial += 1;
            let key = format!("{stem}-{}@picture", self.serial);
            self.prepare(key, path, cx);
        }
        self.thumbnails(&new, cx);
        self.later_keep(cx);
    }

    fn prepare(&mut self, key: String, path: PathBuf, cx: &mut Cx<crate::Msg>) {
        let Some(doc) = &mut self.doc else { return };
        doc.pending += 1;
        let done = self.done.0.clone();
        self.spawn(move || {
            let made = pictures::prepare(&path);
            let _ = done.send(pictures::Done::Text { key, path, made });
        });
        self.poll(cx);
    }

    fn thumbnails(&mut self, paths: &[PathBuf], cx: &mut Cx<crate::Msg>) {
        let wanted: Vec<PathBuf> =
            paths.iter().filter(|p| pictures::is_picture(p) && !self.thumbs.contains_key(*p)).cloned().collect();
        for path in wanted {
            self.thumbs.insert(path.clone(), None);
            let done = self.done.0.clone();
            self.spawn(move || {
                let pixels = pictures::thumb(&path);
                let _ = done.send(pictures::Done::Thumb { path, pixels });
            });
            self.poll(cx);
        }
    }

    fn spawn(&mut self, work: impl FnOnce() + Send + 'static) {
        if std::thread::Builder::new().name("write picture".into()).spawn(work).is_ok() {
            self.jobs += 1;
        }
    }

    fn poll(&mut self, cx: &mut Cx<crate::Msg>) {
        if self.jobs > 0 && !self.polling {
            self.polling = true;
            cx.after(0.05, wrap(Msg::Poll));
        }
    }

    fn take_done(&mut self, cx: &mut Cx<crate::Msg>) {
        self.polling = false;
        while let Ok(done) = self.done.1.try_recv() {
            self.jobs = self.jobs.saturating_sub(1);
            match done {
                pictures::Done::Thumb { path, pixels } => {
                    self.thumbs.insert(path, pixels.and_then(pictures::picture));
                }
                pictures::Done::Text { key, path, made } => {
                    let Some(doc) = &mut self.doc else { continue };
                    doc.pending = doc.pending.saturating_sub(1);
                    let Some(ready) = made.and_then(pictures::Made::ready).map(Rc::new) else {
                        // Not a picture after all, so it goes along as a file.
                        doc.letter.files.push(path);
                        continue;
                    };
                    doc.shown_pictures.borrow_mut().insert(key.clone(), ready.shown.clone());
                    match doc.letter.pictures.iter_mut().find(|p| p.key == key) {
                        Some(known) => known.ready = Some(ready),
                        None => {
                            doc.body.pen.borrow_mut().insert_picture(&key, ready.width, ready.height);
                            doc.letter.pictures.push(InText { key, path, ready: Some(ready) });
                        }
                    }
                }
            }
        }
        self.poll(cx);
        self.later_keep(cx);
    }

    /// Asks to put the text somewhere safe in a moment.
    fn later_keep(&mut self, cx: &mut Cx<crate::Msg>) {
        if let Some(doc) = &mut self.doc
            && !doc.keeping
            && !doc.leaving
        {
            doc.keeping = true;
            cx.after(KEEP_AFTER, wrap(Msg::Keep(doc.serial)));
        }
    }

    fn ask_people(&mut self, field: usize, shared: &Shared) {
        let Some(doc) = &mut self.doc else { return };
        let typed = doc.inputs[field].text().trim().to_owned();
        doc.asked = field;
        if typed.is_empty() {
            doc.suggest = None;
        } else {
            shared.engine.send(Command::People(typed));
        }
    }

    fn take_suggestion(&mut self, which: usize, cx: &mut Cx<crate::Msg>) {
        let Some(doc) = &mut self.doc else { return };
        let Some((field, list)) = doc.suggest.take() else { return };
        if let Some((name, address)) = list.get(which) {
            doc.people[field].borrow_mut().push(Person::new(&letter::written(name, address)));
            doc.inputs[field].set("");
            cx.memory.set_focus(Some(doc.inputs[field].key));
        }
    }

    pub fn update(&mut self, msg: Msg, shared: &mut Shared, cx: &mut Cx<crate::Msg>) {
        match msg {
            Msg::Poll => return self.take_done(cx),
            Msg::Gone(serial) => {
                if self.doc.as_ref().is_some_and(|d| d.serial == serial && d.leaving) {
                    self.doc = None;
                    if !self.failed.is_empty() {
                        let letter = self.failed.remove(0);
                        self.show(letter, shared, cx);
                    }
                }
                return;
            }
            Msg::Resume(go) => {
                self.asking = false;
                if let Some(letter) = self.offers.pop().filter(|_| go) {
                    if self.is_live() {
                        self.close(shared, cx);
                    }
                    self.show(letter, shared, cx);
                }
                return self.store(shared);
            }
            Msg::Close if self.asking => {
                self.asking = false;
                return;
            }
            Msg::Close => return self.close(shared, cx),
            Msg::Send => return self.send(shared, cx),
            Msg::Take(which) => {
                self.take_suggestion(which, cx);
                return self.later_keep(cx);
            }
            _ => {}
        }
        let Some(doc) = &mut self.doc else { return };
        if doc.leaving {
            return;
        }
        let body = doc.body.pen.clone();
        let back_to_text = |cx: &mut Cx<crate::Msg>, doc: &Doc| cx.memory.set_focus(Some(doc.body.key));
        let mut changed = true;
        match msg {
            Msg::Small(small) => {
                doc.small = small;
                doc.pop = None;
                if small {
                    cx.memory.set_focus(None);
                }
                changed = false;
            }
            Msg::Full => doc.full = !doc.full,
            Msg::Discard => {
                if doc.changed() && doc.pop != Some(Pop::Discard) {
                    doc.pop = Some(Pop::Discard);
                } else {
                    self.leave(cx);
                    self.store(shared);
                }
                return;
            }
            Msg::Keep(serial) => {
                if doc.serial == serial {
                    doc.keeping = false;
                    if doc.changed() {
                        doc.kept_at = Some(chrono::Local::now().format("%H:%M").to_string());
                        self.store(shared);
                    }
                }
                return;
            }
            Msg::Open(pop) => {
                doc.pop = if doc.pop == Some(pop) { None } else { Some(pop) };
                if doc.pop == Some(Pop::Link) {
                    doc.link.set(&body.borrow().link().unwrap_or_default());
                    cx.memory.set_focus(Some(doc.link.key));
                    cx.memory.set_keyboard(doc.link.key, Keyboard::Address);
                }
                changed = false;
            }
            Msg::Shut => {
                if doc.pop == Some(Pop::Link) {
                    back_to_text(cx, doc);
                }
                doc.pop = None;
                changed = false;
            }
            Msg::From(email) => {
                doc.letter.from = email;
                doc.pop = None;
            }
            Msg::Show(which) => {
                if let Some(shown) = doc.cc.get_mut(which.wrapping_sub(1)) {
                    *shown = true;
                    cx.memory.set_focus(Some(doc.inputs[which].key));
                }
                changed = false;
            }
            Msg::Changed(field) => {
                let typed = doc.inputs[field].text();
                let (done, rest) = letter::split_typed(&typed);
                if !done.is_empty() {
                    doc.people[field].borrow_mut().extend(done.iter().map(|one| Person::new(one)));
                    doc.inputs[field].set(&rest);
                }
                doc.chosen = 0;
                doc.trouble.clear();
                self.ask_people(field, shared);
            }
            Msg::Entered(field) => {
                doc.commit(field);
                doc.suggest = None;
            }
            Msg::Remove(field, which) => {
                let mut people = doc.people[field].borrow_mut();
                if which < people.len() {
                    people.remove(which);
                }
                drop(people);
                doc.trouble.clear();
            }
            Msg::Subject | Msg::Typed => {}
            Msg::SubjectDone => back_to_text(cx, doc),
            Msg::Kind(kind) => {
                // Choosing what it already is would turn it back to plain text.
                if body.borrow().kind() != kind || doc.pop != Some(Pop::Kind) {
                    body.borrow_mut().set_kind(kind);
                }
                doc.pop = None;
            }
            Msg::Mark(mark) => body.borrow_mut().toggle(mark),
            Msg::Colour(colour) => {
                body.borrow_mut().set_colour(colour);
                doc.pop = None;
            }
            Msg::LinkSet => {
                let address = doc.link.text().trim().to_owned();
                body.borrow_mut().set_link((!address.is_empty()).then_some(address.as_str()));
                doc.pop = None;
                back_to_text(cx, doc);
            }
            Msg::LinkRemove => {
                body.borrow_mut().set_link(None);
                doc.pop = None;
                back_to_text(cx, doc);
            }
            Msg::Picture => {
                doc.picked = Some(Picked::Picture);
                (shared.pick_files)();
                changed = false;
            }
            Msg::Attach => {
                doc.picked = Some(Picked::File);
                (shared.pick_files)();
                changed = false;
            }
            Msg::Undo => body.borrow_mut().undo(),
            Msg::PictureSize(size) => body.borrow_mut().size_picture(size),
            Msg::PictureRemove => body.borrow_mut().remove_picture(),
            Msg::RemoveFile(index) => {
                if index < doc.letter.files.len() {
                    doc.letter.files.remove(index);
                }
                doc.trouble.clear();
            }
            Msg::RemoveForwarded => {
                doc.letter.files_of = None;
                doc.letter.forwarded.clear();
                doc.trouble.clear();
            }
            Msg::ShowEarlier => {
                doc.earlier = !doc.earlier;
                changed = false;
            }
            Msg::DropEarlier => doc.letter.quoted = None,
            _ => changed = false,
        }
        if changed {
            self.later_keep(cx);
        }
    }

    pub fn hear(&mut self, event: &Event, shared: &mut Shared, cx: &mut Cx<crate::Msg>) {
        match event {
            Event::People(found) => {
                let Some(doc) = &mut self.doc else { return };
                let field = doc.asked;
                let chosen: Vec<String> = doc
                    .people
                    .iter()
                    .flat_map(|p| p.borrow().iter().map(|p| p.address.to_lowercase()).collect::<Vec<_>>())
                    .collect();
                let list: Vec<(String, String)> =
                    found.iter().filter(|(_, a)| !chosen.contains(&a.to_lowercase())).cloned().collect();
                let wanted = !doc.inputs[field].is_empty() && !list.is_empty();
                doc.suggest = wanted.then_some((field, list));
                doc.chosen = 0;
            }
            Event::Sent(Ok(_)) => {
                if let Some(draft) = self.sending.pop_front().and_then(|l| l.draft_of) {
                    shared.engine.send(Command::Move(draft, Role::Trash));
                }
            }
            Event::Sent(Err(why)) => {
                if let Some(mut letter) = self.sending.pop_front() {
                    letter.number = 0;
                    letter.trouble = format!("This mail was not sent. {}", crate::present::sentence(why));
                    self.come_back(letter, shared, cx);
                }
            }
            Event::Saved(text) if text.starts_with("Saved in ") => {
                if let Some(letter) = self.saving.pop_front() {
                    if let Some(old) = letter.draft_of {
                        shared.engine.send(Command::Move(old, Role::Trash));
                    }
                    self.store(shared);
                }
            }
            // What an account says about itself is not about the draft.
            Event::Failed(why) if !why.split(':').next().is_some_and(|start| start.contains('@')) => {
                // Opening it again would not let it be closed without a network.
                if let Some(mut letter) = self.saving.pop_front() {
                    letter.trouble = format!("The draft was not saved. {}", crate::present::sentence(why));
                    shared.say("The draft could not be saved. It is kept on this device.");
                    self.set_aside(letter);
                    self.store(shared);
                }
            }
            _ => {}
        }
    }

    /// Opens a mail again that didn't get where it should.
    fn come_back(&mut self, letter: Letter, shared: &mut Shared, cx: &mut Cx<crate::Msg>) {
        if self.is_live() {
            shared.say("Your last mail was not sent. It opens after this one.");
            self.failed.push(letter);
        } else {
            self.show(letter, shared, cx);
        }
    }

    /// Keys that mean something while writing; true when it was used.
    pub fn key(&mut self, key: &Key, mods: Mods, typing: bool, shared: &mut Shared, cx: &mut Cx<crate::Msg>) -> bool {
        if self.asking || !self.is_open() {
            return false;
        }
        let Some(doc) = &mut self.doc else { return false };
        let focus = cx.memory.focus;
        let field = (0..3).find(|&i| focus == Some(doc.inputs[i].key));
        let shown = doc.suggest.as_ref().filter(|(f, _)| Some(*f) == field).map(|(_, list)| list.len());
        match key {
            Key::Escape | Key::Back if doc.pop.is_some() => self.update(Msg::Shut, shared, cx),
            Key::Escape if shown.is_some() => doc.suggest = None,
            Key::Down | Key::Up if shown.is_some() => {
                let count = shown.unwrap_or(1).max(1);
                let step = if *key == Key::Down { 1 } else { count - 1 };
                doc.chosen = (doc.chosen + step) % count;
            }
            Key::Enter if !mods.ctrl && shown.is_some() => {
                let chosen = doc.chosen;
                self.take_suggestion(chosen, cx);
            }
            Key::Enter if !mods.ctrl && field.is_some_and(|f| !doc.inputs[f].is_empty()) => {
                doc.commit(field.unwrap_or(0));
            }
            // The key still moves on to the next field.
            Key::Tab if field.is_some() => {
                if shown.is_some() {
                    let chosen = doc.chosen;
                    self.take_suggestion(chosen, cx);
                } else if let Some(f) = field {
                    doc.commit(f);
                }
                return false;
            }
            Key::Backspace if field.is_some_and(|f| doc.inputs[f].is_empty()) => {
                let f = field.unwrap_or(0);
                let last = doc.people[f].borrow_mut().pop();
                if let Some(person) = last {
                    doc.inputs[f].set(&person.written());
                }
            }
            Key::Char(c) if mods.ctrl && !mods.alt && typing && focus == Some(doc.body.key) => match c.as_str() {
                "k" | "K" => self.update(Msg::Open(Pop::Link), shared, cx),
                "7" | "&" if mods.shift => self.update(Msg::Kind(Kind::Number), shared, cx),
                "8" | "*" if mods.shift => self.update(Msg::Kind(Kind::Bullet), shared, cx),
                _ => return false,
            },
            _ => return false,
        }
        true
    }
}
