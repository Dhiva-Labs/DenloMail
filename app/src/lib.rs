//! Denlo Mail: its screens, and what they do with the mail engine.

pub mod files;
mod inbox;
mod look;
mod mail;
mod main_view;
mod pages;
mod parts;
mod pictures;
mod present;
mod settings;
mod setup;
mod shared;
mod write;

use crate::look::{Light, Scheme};
use crate::shared::{Choices, Fetch, Shared, UNDO, Undo};
use denlomail_core::MICROSOFT_ID;
use denlomail_core::imap_client::Role;
use denlomail_core::oauth::REGISTERED;
use denlomail_core::store::{List, Only, Store};
use denlomail_core::tabs::Tab;
use denlomail_engine::{Command, Engine, Event, Setup as Start};
use denlomail_kit::node::{El, Touch};
use denlomail_kit::shell::{Said, Setup as Window, Waker};
use denlomail_kit::stage::{App, Cx, Host, Key, Mods};
use std::path::PathBuf;
use std::sync::OnceLock;
use std::time::Duration;

/// How often new mail is asked for, in seconds.
const REFRESH: f64 = 180.0;
/// How long a mail may still be on its way out after the window is closed.
const FINISH: Duration = Duration::from_secs(30);

type Problem = Box<dyn std::error::Error>;

/// What differs between systems.
pub struct Outside {
    pub start: Start,
    pub touch: bool,
    pub host: Box<dyn Host>,
    /// Lets the person choose files, and hands them to [`add_files`].
    pub pick_files: Box<dyn Fn()>,
    #[cfg(target_os = "android")]
    pub android: winit::platform::android::activity::AndroidApp,
}

/// What other threads can tell the app.
pub enum News {
    Files(Vec<PathBuf>),
    /// Someone clicked an address of a person outside of the app.
    Mailto(String),
    Engine(Event),
    Picture(pictures::Made),
    Page(pages::Said),
    Unpacked(mail::Unpacked),
    /// The system is dark now, or light.
    Dark(bool),
}

static WAKER: OnceLock<Box<dyn Fn(Said<News>) + Send + Sync>> = OnceLock::new();

/// Reaches the open window from any thread, for the parts of a system that are
/// outside of this program, such as a phone's keyboard.
pub fn say(said: Said<News>) {
    if let Some(waker) = WAKER.get() {
        waker(said);
    }
}

/// Attaches files to the mail being written.
pub fn add_files(paths: Vec<PathBuf>) {
    say(Said::News(News::Files(paths)));
}

/// Begins a mail to the person in a "mailto:" address.
pub fn open_mailto(address: String) {
    say(Said::News(News::Mailto(address)));
}

/// What the main window shows below its sheets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    Mail,
    Settings,
    Setup,
}

/// A list the sidebar leads to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Place {
    Role(String),
    Starred,
    Folder(i64),
    Label(i64),
}

impl Place {
    fn role(role: &str) -> Self {
        Place::Role(role.into())
    }

    fn list(&self) -> List {
        match self {
            Place::Role(role) => List::Role(role.clone()),
            Place::Starred => List::Starred,
            Place::Folder(id) => List::Folder(*id),
            Place::Label(id) => List::Label(*id),
        }
    }

    /// Whether it has to be asked for. The inbox and sent mail are always kept
    /// up to date, and stars and labels lie in many folders.
    fn is_fetched_apart(&self) -> bool {
        !matches!(self, Place::Starred | Place::Label(_)) && !self.is("inbox") && !self.is("sent")
    }

    fn is(&self, role: &str) -> bool {
        matches!(self, Place::Role(r) if r == role)
    }
}

/// What lies above the screen and closes with a click beside it.
#[derive(Debug, Clone, PartialEq)]
pub enum Above {
    /// Which account's mail to look at, and settings.
    Accounts(f32, f32),
    /// Where to move these mails.
    Folders(Vec<i64>, f32, f32),
    /// What else can be done with this mail.
    More(i64, f32, f32),
    /// What can be done with a line of the list.
    Line(usize, f32, f32),
    /// Which tab of the inbox these mails belong into.
    Tabs(Vec<i64>, f32, f32),
    /// What the list leaves out.
    Filter(f32, f32),
    /// The sidebar, on a phone.
    Side,
    /// A new folder in this account.
    NewFolder(Option<String>),
    /// Which labels these mails have.
    Labels(Vec<i64>, f32, f32),
    /// A new label, for these mails if there are any.
    NewLabel(Vec<i64>),
    /// What can be done with a label.
    LabelMenu(i64, f32, f32),
    /// Asks whether a label should really go.
    DropLabel(i64),
    /// A picture of this mail, as large as the window.
    Gallery(i64, usize),
    /// What a finger selected.
    Selected(i64, f32, f32),
}

#[derive(Debug, Clone)]
pub enum Msg {
    Nothing,
    Go(Place),
    Show(Screen),
    /// Only this account's mail, or everyone's.
    Account(Option<String>),
    Narrow(Only),
    /// Another tab of the inbox.
    Tab(Tab),
    /// Chosen in the sheet, but not done yet.
    PickTab(Tab),
    TabAlways,
    PutInTab(Vec<i64>),
    Searched,
    SearchNow(u64),
    ClearSearch,
    Refresh,
    More,
    /// A mail that will probably be opened in a moment.
    Ahead(i64),
    Open(i64),
    /// From a mail back to the list.
    Back,
    Put(Role, Vec<i64>),
    MoveTo(Vec<i64>, i64),
    Star(Vec<i64>, bool),
    Seen(Vec<i64>, bool),
    Above(Above),
    CloseAbove,
    CreateFolder,
    /// This account's password has to be given again.
    SignIn(String),
    /// Puts a label on these mails, or takes it off.
    Label(Vec<i64>, i64, bool),
    /// The colour of the label that is being made.
    LabelColour(u8),
    CreateLabel,
    PaintLabel(i64, u8),
    DeleteLabel(i64),
    WriteNew,
    Reply(i64, bool),
    Forward(i64),
    /// Shows a mail of the conversation, or only its first words.
    Fold(i64),
    /// Fetches the pictures of a mail that were left out.
    ShowPictures(i64),
    /// Shows the older mail that is repeated below an answer.
    Unquote(i64),
    OnPage(i64, Touch),
    CopySelected(i64),
    SelectAll(i64),
    /// More about who a mail is from and to.
    Details(i64),
    SaveFile(i64, usize),
    SaveAll(i64),
    OpenFile(i64, usize),
    Undo,
    EndToast(u64),
    EndGap,
    Tick,
    Settings(settings::Msg),
    Setup(setup::Msg),
    Write(write::Msg),
}

pub struct DenloMail {
    pub shared: Shared,
    screen: Screen,
    inbox: inbox::Inbox,
    mail: mail::Reader,
    above: Option<Above>,
    folder_name: shared::Input,
    label_name: shared::Input,
    label_colour: u8,
    /// What is chosen in the sheet for moving to a tab.
    tab: Tab,
    tab_always: bool,
    settings: settings::Settings,
    setup: setup::Setup,
    write: write::Write,
    waker: Waker<News>,
    hidden: bool,
    ready: bool,
    /// The latest of those, until it has faded away.
    closing: Option<Above>,
    /// Whether a phone's own bars were last told to suit a dark screen.
    bars: Option<bool>,
}

/// What was chosen before, from the store.
fn choices(store: &Store) -> denlomail_core::Result<Choices> {
    let word = |key: &str| -> denlomail_core::Result<String> { Ok(store.setting(key)?.unwrap_or_default()) };
    Ok(Choices {
        scheme: Scheme::from_word(&word("scheme")?),
        light: Light::from_word(&word("light")?),
        compact: word("compact")? == "true",
        fetch: Fetch::from_word(&word("pictures")?),
        threads: word("threads")? != "false",
        tabs: word("tabs")? != "false",
        signature: word("signature")?,
        has_microsoft_id: !REGISTERED.is_empty() || !word(MICROSOFT_ID)?.is_empty(),
        unfinished: word(write::UNFINISHED)?,
    })
}

/// For the title bar and the list of windows, where the system shows it.
fn picture_of_the_app() -> Option<(u32, u32, Vec<u8>)> {
    let picture = image::load_from_memory(include_bytes!("../../packaging/linux/denlomail.png")).ok()?.into_rgba8();
    Some((picture.width(), picture.height(), picture.into_raw()))
}

/// Opens the window and runs until it is closed.
pub fn run(outside: Outside) -> Result<(), Problem> {
    let store = Store::open(&outside.start.data.join("mail.db"))?;
    let choices = choices(&store)?;
    drop(store);
    let window = Window {
        title: "Denlo Mail".into(),
        id: "denlomail".into(),
        size: (1360.0, 860.0),
        least: (360.0, 480.0),
        touch: outside.touch,
        icon: picture_of_the_app(),
        #[cfg(target_os = "android")]
        android: outside.android,
    };
    let (start, touch, pick_files) = (outside.start, outside.touch, outside.pick_files);
    let make = move |waker: Waker<News>| -> Result<DenloMail, Problem> {
        let teller = waker.clone();
        let _ = WAKER.set(Box::new(move |said| teller.say(said)));
        DenloMail::new(start, choices, pick_files, touch, waker)
    };
    let app = denlomail_kit::shell::run(window, outside.host, make, News::Dark)?;
    app.shared.engine.finish(FINISH);
    Ok(())
}

impl DenloMail {
    fn new(
        start: Start,
        choices: Choices,
        pick_files: Box<dyn Fn()>,
        touch: bool,
        waker: Waker<News>,
    ) -> Result<Self, Problem> {
        let teller = waker.clone();
        let engine = Engine::start(start, move |event| teller.tell(News::Engine(event)))?;
        let teller = waker.clone();
        let pictures = pictures::Pictures::new(engine.clone(), move |made| teller.tell(News::Picture(made)));
        let shared = Shared::new(engine, choices, pictures, pick_files, touch);
        let mut app = DenloMail {
            inbox: inbox::Inbox::new(),
            mail: mail::Reader::default(),
            shared,
            screen: Screen::Mail,
            above: None,
            folder_name: shared::Input::new("new folder"),
            label_name: shared::Input::new("new label"),
            label_colour: 0,
            tab: Tab::Primary,
            tab_always: true,
            settings: settings::Settings::default(),
            setup: setup::Setup::default(),
            write: write::Write::default(),
            waker,
            hidden: false,
            ready: false,
            closing: None,
            bars: None,
        };
        app.inbox.ask(&app.shared);
        app.shared.engine.send(Command::Sync);
        Ok(app)
    }

    fn go(&mut self, place: Place, cx: &mut Cx<Msg>) {
        self.screen = Screen::Mail;
        self.above = None;
        self.close_mail(cx);
        self.inbox.go(place.clone(), &self.shared, cx);
        if place.is_fetched_apart() {
            self.shared.engine.send(Command::Fetch(place.list()));
        }
    }

    /// What is in this tab isn't new any more.
    fn saw_tab(&mut self, tab: Tab) {
        for news in self.shared.tabs.iter_mut().filter(|n| n.tab == tab) {
            news.new = 0;
        }
        self.shared.engine.send(Command::SawTab(tab));
    }

    fn close_mail(&mut self, cx: &mut Cx<Msg>) {
        self.mail.close(cx);
    }

    fn open(&mut self, id: i64, cx: &mut Cx<Msg>) {
        self.above = None;
        let ready = self.mail.open(id, self.inbox.line(id), &self.shared, cx);
        if ready {
            self.inbox.now_read(id);
        } else {
            self.shared.engine.send(Command::Open(id));
        }
    }

    /// Takes mails off the screen at once; the server follows a little later,
    /// so it can be undone.
    fn put_away(&mut self, ids: Vec<i64>, said: &str, command: Command, cx: &mut Cx<Msg>) {
        let next = self.inbox.neighbour(&ids);
        let was_open = self.mail.shows_any(&ids);
        for id in &ids {
            self.shared.away.insert(*id, cx.now() + UNDO + 20.0);
        }
        self.inbox.take_away(&ids, cx);
        if was_open {
            match next.filter(|_| !self.shared.narrow) {
                Some(next) => self.open(next, cx),
                None => self.close_mail(cx),
            }
        }
        let number = self.shared.later(UNDO, command);
        self.shared.say_with(said, Some((number, Undo::Moved(ids))), UNDO - 0.3);
        self.end_toast(cx);
    }

    /// Makes sure that the words at the bottom go away again.
    fn end_toast(&mut self, cx: &mut Cx<Msg>) {
        if let Some(toast) = &self.shared.toast {
            cx.after((toast.until - cx.now()).max(0.1), Msg::EndToast(toast.number));
        }
    }

    fn undo(&mut self, cx: &mut Cx<Msg>) {
        let Some((number, undo)) = self.shared.toast.take().and_then(|t| t.undo) else { return };
        self.shared.engine.send(Command::Undo(number));
        match undo {
            Undo::Moved(ids) => {
                for id in ids {
                    self.shared.away.remove(&id);
                }
                self.inbox.ask(&self.shared);
            }
            Undo::Sent(letter) => self.write.open((*letter).clone(), &mut self.shared, cx),
        }
    }

    /// Opens an address from a mail. The words of a link can lie about where
    /// it leads, so the place is named.
    fn follow(&mut self, link: &str, cx: &mut Cx<Msg>) {
        if let Some(address) = link.strip_prefix("mailto:") {
            return self.write_to(address, cx);
        }
        let host = url::Url::parse(link).ok().and_then(|u| u.host_str().map(str::to_owned)).unwrap_or_default();
        cx.browse(link);
        self.shared.say(format!("Opening {host}"));
        self.end_toast(cx);
    }

    fn write_to(&mut self, address: &str, cx: &mut Cx<Msg>) {
        let url = url::Url::parse(&format!("mailto:{}", address.trim_start_matches("mailto:"))).ok();
        let to = url.as_ref().map_or(address, |u| u.path()).to_owned();
        let to = percent(&to);
        let find = |name: &str| {
            url.iter()
                .flat_map(|u| u.query_pairs())
                .find(|(k, _)| k.eq_ignore_ascii_case(name))
                .map(|(_, v)| v.into_owned())
        };
        let draft = denlomail_core::send::Draft {
            to,
            cc: find("cc").unwrap_or_default(),
            subject: find("subject").unwrap_or_default(),
            text: find("body").unwrap_or_default(),
            ..Default::default()
        };
        let letter = write::Letter { title: "New mail".into(), draft, ..Default::default() };
        self.write.open(letter, &mut self.shared, cx);
    }

    fn hear_engine(&mut self, event: Event, cx: &mut Cx<Msg>) {
        let had = self.shared.accounts.len();
        match &event {
            Event::Accounts(accounts) => {
                self.shared.accounts = accounts.clone();
                self.ready = true;
                let unfinished = std::mem::take(&mut self.shared.choices.unfinished);
                if !unfinished.is_empty() && !accounts.is_empty() {
                    self.write.resume(&unfinished, &mut self.shared, cx);
                }
                if accounts.is_empty() {
                    self.screen = Screen::Setup;
                } else if had == 0 && self.screen == Screen::Setup {
                    self.screen = Screen::Mail;
                }
            }
            Event::Folders(folders) => self.shared.folders = folders.clone(),
            Event::Labels(labels) => self.shared.labels = labels.clone(),
            Event::Tabs(tabs) => self.shared.tabs = tabs.clone(),
            Event::Proxy(proxy) => self.shared.app_proxy = proxy.clone(),
            Event::Picture { key, picture } => {
                self.shared.pictures.arrived(key, picture.as_ref());
                self.mail.picture(key, picture.as_ref(), &self.waker);
            }
            Event::List { .. } => self.inbox.hear(&event, &self.shared, cx),
            Event::Opened(conversation) => {
                let draft = self.inbox.place.is("drafts") && !self.inbox.is_searching();
                match conversation.messages.iter().find(|m| m.summary.id == conversation.id).filter(|_| draft) {
                    // A draft is opened to be finished, not to be read.
                    Some(message) => {
                        let letter = write::go_on(message);
                        self.close_mail(cx);
                        self.write.open(letter, &mut self.shared, cx);
                    }
                    None => {
                        if self.mail.opened(conversation, &self.shared) {
                            self.inbox.now_read(conversation.id);
                        }
                    }
                }
            }
            Event::Changed => {
                self.inbox.ask(&self.shared);
                // An answer may have come to what is being read.
                if let Some(id) = self.mail.open_id() {
                    self.shared.engine.send(Command::Open(id));
                }
            }
            Event::Syncing(busy) => self.inbox.busy = *busy,
            Event::Synced(at) => {
                (self.inbox.synced, self.inbox.trouble) = (Some(*at), None);
            }
            Event::File(path) => {
                cx.browse(path.to_string_lossy());
            }
            Event::Browser(address) => cx.browse(address.as_str()),
            Event::Saved(text) => {
                self.shared.say(text.as_str());
                self.end_toast(cx);
            }
            Event::Sent(Ok(None)) => {
                if self.shared.toast.as_ref().is_none_or(|t| t.undo.is_none()) {
                    self.shared.say("Sent");
                    self.end_toast(cx);
                }
                self.shared.engine.send(Command::Sync);
            }
            Event::Sent(Ok(Some(remark))) => {
                self.shared.say(present::sentence(remark));
                self.end_toast(cx);
            }
            Event::Failed(text) => {
                // What the server refused to put away is still where it was.
                let now = cx.now();
                self.shared.away.retain(|_, until| *until > now + 20.0);
                self.inbox.trouble = Some(present::sentence(text));
                self.inbox.ask(&self.shared);
            }
            _ => {}
        }
        self.settings.hear(&event, &mut self.shared, cx);
        self.write.hear(&event, &mut self.shared, cx);
        if self.setup.hear(&event, &mut self.shared, cx) {
            self.go(Place::role("inbox"), cx);
        }
    }
}

/// "%20" and the like, as the letters they stand for.
fn percent(text: &str) -> String {
    let mut bytes = Vec::with_capacity(text.len());
    let mut rest = text.as_bytes();
    while let Some((first, after)) = rest.split_first() {
        let code =
            after.get(..2).and_then(|h| std::str::from_utf8(h).ok()).and_then(|h| u8::from_str_radix(h, 16).ok());
        match code.filter(|_| *first == b'%') {
            Some(code) => {
                bytes.push(code);
                rest = &after[2..];
            }
            None => {
                bytes.push(*first);
                rest = after;
            }
        }
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

impl App for DenloMail {
    type Msg = Msg;
    type News = News;

    fn view(&mut self, cx: &mut Cx<Msg>) -> El<Msg> {
        self.shared.now = cx.now();
        self.shared.scale = cx.scale;
        self.shared.narrow = cx.size.0 < 760.0;
        self.shared.pictures.next_turn(cx.now());
        let dark = self.is_dark_at_the_top();
        if self.shared.touch && self.bars != Some(dark) {
            self.bars = Some(dark);
            cx.title(if dark { "bars:light" } else { "bars:dark" });
        }
        let look = &self.shared.look;
        cx.memory.ring = look.focus;
        cx.memory.back = look.list;
        cx.memory.bar_ink = denlomail_kit::thin(look.ink, 90);
        let screen = self.main_view(cx);
        if self.shared.pictures.fades() {
            cx.memory.again();
        }
        screen
    }

    fn update(&mut self, msg: Msg, cx: &mut Cx<Msg>) {
        self.shared.now = cx.now();
        match msg {
            Msg::Nothing => {}
            Msg::Go(place) => self.go(place, cx),
            Msg::Show(screen) => {
                self.above = None;
                self.screen = screen;
            }
            Msg::Account(account) => {
                self.above = None;
                self.inbox.account = account;
                self.close_mail(cx);
                self.inbox.ask(&self.shared);
            }
            Msg::Narrow(only) => {
                self.above = None;
                self.inbox.narrow(only, &self.shared, cx);
            }
            Msg::Tab(tab) => {
                self.close_mail(cx);
                self.saw_tab(self.inbox.tab);
                self.inbox.go_to(Place::role("inbox"), tab, &self.shared, cx);
                self.saw_tab(tab);
            }
            Msg::PickTab(tab) => self.tab = tab,
            Msg::TabAlways => self.tab_always = !self.tab_always,
            Msg::PutInTab(ids) => {
                self.above = None;
                let (tab, always) = (self.tab, self.tab_always);
                if tab != self.inbox.tab {
                    if self.mail.shows_any(&ids) {
                        self.close_mail(cx);
                    }
                    self.inbox.take_away(&ids, cx);
                }
                self.shared.engine.send(Command::PutInTab(ids, tab, always));
                self.shared.say(format!("Moved to {}", inbox::tab_name(tab)));
                self.end_toast(cx);
            }
            Msg::Searched => {
                let number = self.shared.number();
                self.inbox.typed = number;
                cx.after(0.12, Msg::SearchNow(number));
            }
            Msg::SearchNow(number) => {
                if self.inbox.typed == number {
                    self.inbox.search(&self.shared, cx);
                }
            }
            Msg::ClearSearch => {
                self.inbox.words.set("");
                cx.memory.set_focus(None);
                self.inbox.search(&self.shared, cx);
            }
            Msg::Refresh => {
                self.inbox.trouble = None;
                self.shared.pictures.try_again();
                self.shared.engine.send(Command::Sync);
                let place = self.inbox.place.clone();
                if place.is_fetched_apart() {
                    self.shared.engine.send(Command::Fetch(place.list()));
                }
            }
            Msg::More => self.inbox.more(&self.shared),
            Msg::Ahead(id) => {
                if self.mail.open_id() != Some(id) && !self.inbox.place.is("drafts") {
                    self.mail.expect(id);
                    self.shared.engine.send(Command::Open(id));
                }
            }
            Msg::Open(id) => self.open(id, cx),
            Msg::Back => self.close_mail(cx),
            Msg::Put(role, ids) => {
                self.above = None;
                if self.inbox.place.is(role.as_str()) {
                    self.shared.say("It is already there");
                    return self.end_toast(cx);
                }
                let many = if ids.len() > 1 { format!("{} mails", ids.len()) } else { "1 mail".into() };
                let said = match role {
                    Role::Archive => format!("{many} archived"),
                    Role::Junk => format!("{many} moved to Junk"),
                    Role::Inbox => format!("{many} moved to the inbox"),
                    _ => format!("{many} moved to Trash"),
                };
                self.put_away(ids.clone(), &said, Command::MoveAll(ids, role), cx);
            }
            Msg::MoveTo(ids, folder) => {
                self.above = None;
                let name = self.shared.folder(folder).map_or("", |f| present::folder(&f.display)).to_owned();
                self.put_away(ids.clone(), &format!("Moved to {name}"), Command::MoveTo(ids, folder), cx);
            }
            Msg::Star(ids, on) => {
                self.above = None;
                self.inbox.mark(&ids, |line| line.flags = line.flags.with(denlomail_core::store::Flags::FLAGGED, on));
                self.mail.star(&ids, on);
                self.shared.engine.send(Command::StarAll(ids, on));
            }
            Msg::Seen(ids, on) => {
                self.above = None;
                self.inbox.mark(&ids, |line| line.flags = line.flags.with(denlomail_core::store::Flags::SEEN, on));
                if !on && self.mail.shows_any(&ids) {
                    self.close_mail(cx);
                }
                self.shared.engine.send(Command::SeenAll(ids, on));
            }
            Msg::Above(above) => {
                if matches!(above, Above::NewFolder(_)) {
                    self.folder_name.set("");
                    cx.memory.set_focus(Some(self.folder_name.key));
                }
                if matches!(above, Above::Tabs(..)) {
                    (self.tab, self.tab_always) = (self.inbox.tab, true);
                }
                if matches!(above, Above::NewLabel(_)) {
                    self.label_name.set("");
                    // One that no other label has yet, if there is any.
                    let free = |c: &u8| self.shared.labels.iter().all(|l| l.colour != *c);
                    self.label_colour = (0..look::LABELS.len() as u8).find(free).unwrap_or(0);
                    cx.memory.set_focus(Some(self.label_name.key));
                }
                // Menus open where they were asked for.
                let (x, y) = cx.memory.at;
                self.above = Some(match above {
                    Above::Folders(ids, 0.0, _) => Above::Folders(ids, x, y),
                    Above::More(id, ..) => Above::More(id, x, y),
                    Above::Labels(ids, 0.0, _) => Above::Labels(ids, x, y),
                    Above::LabelMenu(id, ..) => Above::LabelMenu(id, x, y),
                    Above::Line(index, ..) => Above::Line(index, x, y),
                    Above::Tabs(ids, 0.0, _) => Above::Tabs(ids, x, y),
                    Above::Filter(..) => Above::Filter(x, y),
                    above => above,
                });
            }
            Msg::CloseAbove => self.above = None,
            Msg::CreateFolder => {
                let name = self.folder_name.text().trim().to_owned();
                let asked = if let Some(Above::NewFolder(account)) = &self.above { account.clone() } else { None };
                let account = asked.or_else(|| self.inbox.account.clone());
                let account = account.or_else(|| self.shared.accounts.first().map(|a| a.email.clone()));
                if let Some(account) = account.filter(|_| !name.is_empty()) {
                    self.shared.engine.send(Command::NewFolder(account, name));
                    self.above = None;
                }
            }
            Msg::SignIn(email) => {
                self.above = None;
                self.setup.again(&email, &self.shared, cx);
                self.screen = Screen::Setup;
            }
            Msg::Label(ids, label, on) => {
                let change = |labels: &mut Vec<i64>| {
                    labels.retain(|l| *l != label);
                    if on {
                        labels.push(label);
                        labels.sort_unstable();
                    }
                };
                self.inbox.mark(&ids, |line| change(&mut line.labels));
                self.mail.label(&ids, change);
                self.shared.engine.send(Command::Label(ids, label, on));
            }
            Msg::LabelColour(colour) => self.label_colour = colour,
            Msg::CreateLabel => {
                let name = self.label_name.text().trim().to_owned();
                if let Some(Above::NewLabel(ids)) = self.above.clone().filter(|_| !name.is_empty()) {
                    self.shared.engine.send(Command::NewLabel(name, self.label_colour, ids));
                    self.above = None;
                    cx.memory.set_focus(None);
                }
            }
            Msg::PaintLabel(id, colour) => {
                if let Some(label) = self.shared.labels.iter_mut().find(|l| l.id == id) {
                    label.colour = colour;
                }
                self.shared.engine.send(Command::PaintLabel(id, colour));
            }
            Msg::DeleteLabel(id) => {
                self.above = None;
                if self.inbox.place == Place::Label(id) {
                    self.go(Place::role("inbox"), cx);
                }
                self.shared.engine.send(Command::DeleteLabel(id));
            }
            Msg::WriteNew => {
                self.above = None;
                let from = self.inbox.account.clone().unwrap_or_default();
                let letter = write::Letter { title: "New mail".into(), from, ..Default::default() };
                self.write.open(letter, &mut self.shared, cx);
            }
            Msg::Reply(id, all) => {
                self.above = None;
                if let Some(letter) = self.mail.message(id).map(|m| write::answer(m, all, &self.shared)) {
                    self.write.open(letter, &mut self.shared, cx);
                }
            }
            Msg::Forward(id) => {
                self.above = None;
                if let Some(letter) = self.mail.message(id).map(|m| write::pass_on(m, &self.shared)) {
                    self.write.open(letter, &mut self.shared, cx);
                }
            }
            Msg::Fold(id) => {
                self.mail.fold(id);
            }
            Msg::ShowPictures(id) => self.mail.fetch_pictures(id, &self.shared),
            Msg::Unquote(id) => self.mail.unquote(id),
            Msg::OnPage(id, touch) => self.mail.touched(id, touch, &mut self.above, cx),
            Msg::CopySelected(id) => {
                self.mail.copy(id);
                self.above = None;
            }
            Msg::SelectAll(id) => self.mail.select_all(id),
            Msg::Details(id) => self.mail.details(id),
            Msg::SaveFile(id, index) => {
                self.shared.say("Fetching the file…");
                self.end_toast(cx);
                self.shared.engine.send(Command::SaveFile(id, index));
            }
            Msg::SaveAll(id) => {
                let count = self.mail.message(id).map_or(0, |m| m.attachments.len());
                self.shared.say("Fetching the files…");
                self.end_toast(cx);
                for index in 0..count {
                    if self.mail.message(id).is_some_and(|m| !m.attachments[index].inline) {
                        self.shared.engine.send(Command::SaveFile(id, index));
                    }
                }
            }
            Msg::OpenFile(id, index) => {
                self.shared.say("Opening the file…");
                self.end_toast(cx);
                self.shared.engine.send(Command::OpenFile(id, index));
            }
            Msg::Undo => self.undo(cx),
            Msg::EndToast(number) => {
                if self.shared.toast.as_ref().is_some_and(|t| t.number == number) {
                    self.shared.toast = None;
                }
            }
            Msg::EndGap => self.inbox.end_gaps(cx),
            Msg::Tick => {
                if !self.hidden {
                    self.shared.engine.send(Command::Sync);
                }
                cx.after(REFRESH, Msg::Tick);
            }
            Msg::Settings(msg) => {
                if !self.settings.update(msg, &mut self.shared, cx) {
                    self.screen = Screen::Mail;
                }
                self.end_toast(cx);
            }
            Msg::Setup(msg) => {
                if !self.setup.update(msg, &mut self.shared, cx) && !self.shared.accounts.is_empty() {
                    self.screen = Screen::Mail;
                }
            }
            Msg::Write(msg) => {
                self.write.update(msg, &mut self.shared, cx);
                self.end_toast(cx);
            }
        }
    }

    fn hear(&mut self, news: News, cx: &mut Cx<Msg>) {
        self.shared.now = cx.now();
        match news {
            News::Engine(event) => {
                if !self.ready {
                    cx.after(REFRESH, Msg::Tick);
                }
                self.hear_engine(event, cx);
            }
            News::Picture(made) => self.shared.pictures.made(made),
            News::Page(said) => match self.mail.hear(said, &self.shared) {
                Some(mail::Heard::Follow(link)) => self.follow(&link, cx),
                Some(mail::Heard::Copy(text)) => {
                    cx.copy(text);
                    self.shared.say("Copied");
                    self.end_toast(cx);
                    if self.shared.touch {
                        self.mail.clear_selection();
                    }
                }
                None => {}
            },
            News::Unpacked(unpacked) => self.mail.unpacked(unpacked),
            News::Files(files) => {
                if !self.write.is_open() {
                    self.update(Msg::WriteNew, cx);
                }
                self.write.add_files(files, &mut self.shared, cx);
            }
            News::Mailto(address) => self.write_to(&address, cx),
            News::Dark(dark) => {
                self.shared.system_dark = dark;
                self.shared.dress();
            }
        }
    }

    fn key(&mut self, key: &Key, mods: Mods, typing: bool, cx: &mut Cx<Msg>) -> bool {
        let writing = self.write.is_open();
        if writing && self.above.is_none() && self.write.key(key, mods, typing, &mut self.shared, cx) {
            self.end_toast(cx);
            return true;
        }
        match key {
            Key::Escape | Key::Back => {
                if self.above.is_some() {
                    self.above = None;
                } else if writing {
                    self.update(Msg::Write(write::Msg::Close), cx);
                } else if self.screen == Screen::Settings {
                    self.update(Msg::Settings(settings::Msg::Back), cx);
                } else if self.screen == Screen::Setup {
                    self.update(Msg::Setup(setup::Msg::Back), cx);
                } else if typing || self.inbox.is_searching() {
                    self.update(Msg::ClearSearch, cx);
                } else if self.mail.is_open() {
                    self.close_mail(cx);
                } else if !self.inbox.place.is("inbox") {
                    self.go(Place::role("inbox"), cx);
                } else if *key == Key::Back {
                    cx.title("leave");
                } else {
                    return false;
                }
                true
            }
            Key::Char(c) if mods.ctrl && !mods.alt => match c.as_str() {
                "k" | "f" if !writing => {
                    self.screen = Screen::Mail;
                    cx.memory.set_focus(Some(self.inbox.words.key));
                    self.inbox.words.pen.borrow_mut().select_all();
                    true
                }
                "n" => {
                    self.update(Msg::WriteNew, cx);
                    true
                }
                "," => {
                    self.update(Msg::Show(Screen::Settings), cx);
                    true
                }
                "r" if !typing => {
                    self.update(Msg::Refresh, cx);
                    true
                }
                "c" if !typing => {
                    let id = self.mail.with_selection();
                    if let Some(id) = id {
                        self.update(Msg::CopySelected(id), cx);
                    }
                    id.is_some()
                }
                _ => false,
            },
            Key::F(5) => {
                self.update(Msg::Refresh, cx);
                true
            }
            Key::Enter if mods.ctrl && writing => {
                self.write.send(&mut self.shared, cx);
                self.end_toast(cx);
                true
            }
            // Single keys are for a keyboard on a desk, and never while typing.
            _ if typing || writing || self.screen != Screen::Mail || self.above.is_some() || self.shared.touch => false,
            Key::Down | Key::Up => {
                let step = if *key == Key::Down { 1 } else { -1 };
                if let Some(next) = self.inbox.beside(self.mail.open_id(), step) {
                    self.open(next, cx);
                    self.inbox.show(next, cx);
                }
                true
            }
            Key::Delete => self.with_open(cx, |ids, _| Msg::Put(Role::Trash, ids)),
            Key::Char(c) if !mods.ctrl && !mods.alt => match c.as_str() {
                "e" => self.with_open(cx, |ids, _| Msg::Put(Role::Archive, ids)),
                "s" => self.with_open(cx, |ids, starred| Msg::Star(ids, !starred)),
                "u" => self.with_open(cx, |ids, _| Msg::Seen(ids, false)),
                "r" | "a" | "f" => {
                    let Some(id) = self.mail.newest_id() else { return false };
                    let msg = if c == "f" { Msg::Forward(id) } else { Msg::Reply(id, c == "a") };
                    self.update(msg, cx);
                    true
                }
                "c" => {
                    self.update(Msg::WriteNew, cx);
                    true
                }
                "/" => {
                    cx.memory.set_focus(Some(self.inbox.words.key));
                    true
                }
                "z" => {
                    self.undo(cx);
                    true
                }
                _ => false,
            },
            _ => false,
        }
    }

    fn dropped(&mut self, files: Vec<PathBuf>, cx: &mut Cx<Msg>) {
        self.hear(News::Files(files), cx);
    }

    fn away(&mut self, away: bool, _cx: &mut Cx<Msg>) {
        let was = std::mem::replace(&mut self.hidden, away);
        if was && !away {
            self.shared.engine.send(Command::Reconnect);
            self.shared.engine.send(Command::Sync);
        }
    }
}

impl DenloMail {
    /// Whether what lies below a phone's clock and battery signs is dark.
    fn is_dark_at_the_top(&self) -> bool {
        let look = &self.shared.look;
        let side = !self.ready || self.screen == Screen::Setup || self.above == Some(Above::Side);
        let [r, g, b, _] = if side { look.side } else { look.list };
        299 * u32::from(r) + 587 * u32::from(g) + 114 * u32::from(b) < 128_000
    }

    /// Does something with the conversation that is open.
    fn with_open(&mut self, cx: &mut Cx<Msg>, make: impl FnOnce(Vec<i64>, bool) -> Msg) -> bool {
        let Some(id) = self.mail.open_id() else { return false };
        let line = self.inbox.line(id);
        let ids = line.map_or_else(|| vec![id], |l| l.mails.clone());
        let starred = line.is_some_and(|l| l.flags.flagged());
        self.update(make(ids, starred), cx);
        true
    }
}

/// The app without a window, for tests and for looking at its screens.
pub mod seen {
    use super::*;
    use denlomail_kit::stage::{Stage, Typing};
    use std::cell::RefCell;
    use std::rc::Rc;
    use std::sync::Mutex;
    use std::sync::mpsc::{Receiver, channel};
    use std::time::Instant;

    /// Neither clipboard nor browser. Notes when the keyboard has to come and go.
    #[derive(Default)]
    pub struct Nobody(Rc<RefCell<Vec<bool>>>);

    impl Host for Nobody {
        fn copy(&mut self, _clip: &denlomail_pen::Clip) {}

        fn paste(&mut self) -> Option<denlomail_pen::Clip> {
            None
        }

        fn browse(&mut self, _address: &str) -> bool {
            true
        }

        fn keyboard(&mut self, typing: Option<&Typing>) {
            let mut asked = self.0.borrow_mut();
            if asked.last() != Some(&typing.is_some()) {
                asked.push(typing.is_some());
            }
        }
    }

    pub struct Seen {
        pub stage: Stage<DenloMail>,
        /// Each time a phone's keyboard had to come (true) or go.
        pub keyboard: Rc<RefCell<Vec<bool>>>,
        said: Receiver<Said<News>>,
        start: Instant,
    }

    impl Seen {
        pub fn new(start: Start, touch: bool, width: f32, height: f32, scale: f32) -> Result<Self, Problem> {
            let store = Store::open(&start.data.join("mail.db"))?;
            let choices = choices(&store)?;
            drop(store);
            let (sender, said) = channel();
            let sender = Mutex::new(sender);
            let waker = Waker::new(move |said| {
                let _ = sender.lock().unwrap_or_else(|e| e.into_inner()).send(said);
            });
            let app = DenloMail::new(start, choices, Box::new(|| {}), touch, waker)?;
            let keyboard = Rc::default();
            let mut stage = Stage::new(app, Box::new(Nobody(Rc::clone(&keyboard))), touch);
            stage.resize(width, height, scale);
            Ok(Seen { stage, keyboard, said, start: Instant::now() })
        }

        pub fn now(&self) -> f64 {
            self.start.elapsed().as_secs_f64()
        }

        /// Takes the notice about mail that can't be fetched away. Sample
        /// accounts have no server.
        pub fn calm(&mut self) {
            self.stage.app.inbox.trouble = None;
            self.stage.touch_up();
        }

        /// Passes on what other threads have to say.
        pub fn listen(&mut self) {
            while let Ok(said) = self.said.try_recv() {
                if let Said::News(news) = said {
                    self.stage.hear(news);
                }
            }
        }

        /// Lets the app run for so many seconds.
        pub fn run(&mut self, seconds: f64) {
            let end = self.now() + seconds;
            while self.now() < end {
                self.listen();
                let now = self.now();
                self.stage.frame(now);
                std::thread::sleep(Duration::from_millis(8));
            }
        }

        /// Clicks what has this name, or one with it inside. False when there is
        /// none.
        pub fn click(&mut self, name: &str) -> bool {
            let (w, h) = self.stage.size;
            let seen = || self.stage.named().iter().rev().filter(|n| n.seen);
            let found = seen().find(|n| n.name.starts_with(name)).or_else(|| seen().find(|n| n.name.contains(name)));
            let Some([l, t, r, b]) =
                found.map(|n| n.part).map(|[l, t, r, b]| [l.max(0.0), t.max(0.0), r.min(w), b.min(h)])
            else {
                return false;
            };
            let ((x, y), now) = (((l + r) / 2.0, (t + b) / 2.0), self.now());
            if self.stage.touch {
                self.stage.finger_down(x, y, now);
                self.stage.finger_up(x, y, now + 0.02);
            } else {
                self.stage.mouse_moved(x, y);
                self.stage.mouse_down(x, y, now);
                self.stage.mouse_up(x, y, now + 0.02);
            }
            true
        }

        pub fn typed(&mut self, text: &str) {
            let now = self.now();
            self.stage.typed(text, now);
        }

        pub fn save(&self, path: &std::path::Path) -> Result<(), Problem> {
            let painter = &self.stage.painter;
            let (w, h) = (painter.width as u32, painter.height as u32);
            let picture = image::RgbaImage::from_raw(w, h, painter.pixels.clone()).ok_or("no frame yet")?;
            Ok(picture.save(path)?)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use denlomail_core::secrets::MemoryStore;
    use denlomail_core::tls::Tls;
    use denlomail_engine::Setup;

    #[test]
    fn a_phones_clock_can_be_read_on_every_screen() {
        let data = std::env::temp_dir().join(format!("denlomail-bars-{}", std::process::id()));
        std::fs::create_dir_all(&data).unwrap();
        let start = Setup {
            data: data.clone(),
            secrets: Box::new(MemoryStore::default()),
            tls: Tls::system().unwrap(),
            save: Box::new(|_, _| Ok(String::new())),
        };
        let mut seen = seen::Seen::new(start, true, 363.0, 800.0, 1.0).unwrap();
        // Without an account it begins on the dark side colour.
        seen.run(0.6);
        assert!(seen.stage.app.screen == Screen::Setup);
        assert_eq!(seen.stage.app.bars, Some(true));
        let mut then = |change: fn(&mut DenloMail), dark: bool| {
            change(&mut seen.stage.app);
            seen.stage.touch_up();
            seen.run(0.1);
            assert_eq!(seen.stage.app.bars, Some(dark));
        };
        then(|app| app.screen = Screen::Mail, false);
        then(|app| app.above = Some(Above::Side), true);
        then(|app| app.above = None, false);
        drop(seen);
        let _ = std::fs::remove_dir_all(&data);
    }

    /// Lets the keyboard of a phone slide in and out as the app asks for it.
    fn with_a_keyboard(seen: &mut seen::Seen, seconds: f64) {
        let end = seen.now() + seconds;
        while seen.now() < end {
            let open = seen.keyboard.borrow().last() == Some(&true);
            let (now, goal) = (seen.stage.safe[3], if open { 330.0 } else { 24.0 });
            seen.stage.safe = [0.0, 40.0, 0.0, now + (goal - now).clamp(-60.0, 60.0)];
            seen.stage.touch_up();
            seen.run(0.016);
        }
    }

    #[test]
    fn the_keyboard_stays_while_someone_types_and_leaves_the_field_in_sight() {
        for (number, address) in ["a@gmail.com", "a@outlook.com", "a@gmx.net", "a@yahoo.com"].into_iter().enumerate() {
            let data = std::env::temp_dir().join(format!("denlomail-keyboard-{number}-{}", std::process::id()));
            std::fs::create_dir_all(&data).unwrap();
            let start = Setup {
                data: data.clone(),
                secrets: Box::new(MemoryStore::default()),
                tls: Tls::system().unwrap(),
                save: Box::new(|_, _| Ok(String::new())),
            };
            let mut seen = seen::Seen::new(start, true, 363.0, 800.0, 1.0).unwrap();
            with_a_keyboard(&mut seen, 0.6);
            assert!(seen.click("Mail address"));
            with_a_keyboard(&mut seen, 0.5);
            seen.typed(address);
            assert!(seen.click("Continue"));
            // It goes on to the name, below what has to be known first.
            with_a_keyboard(&mut seen, 1.0);
            let before = seen.keyboard.borrow().len();
            with_a_keyboard(&mut seen, 1.5);
            assert_eq!(seen.keyboard.borrow().len(), before, "{address}: {:?}", seen.keyboard.borrow());
            assert_eq!(seen.keyboard.borrow().last(), Some(&true), "{address}");
            let [_, top, _, bottom] = seen.stage.caret().expect("something is typed in");
            assert!(top > 40.0 && top + bottom < 800.0 - 330.0, "{address}: the cursor is at {top}");
            drop(seen);
            let _ = std::fs::remove_dir_all(&data);
        }
    }
}
