//! What every screen needs: the engine, the accounts, the look and the
//! pictures.

use crate::look::{Light, Look, Scheme};
use crate::pictures::Pictures;
use crate::present;
use denlomail_core::imap_client::Role;
use denlomail_core::labels::Label;
use denlomail_core::proxy::{Proxy, Way};
use denlomail_core::store::FolderInfo;
use denlomail_core::tabs::{Tab, TabNews};
use denlomail_engine::{AccountInfo, Command, Engine};
use denlomail_pen::Pen;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Duration;

/// How long something can be undone, in seconds.
pub const UNDO: f64 = 6.0;
/// Longer for a mail on its way out.
pub const UNDO_SEND: f64 = 10.0;

/// When pictures from the internet are fetched.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Fetch {
    #[default]
    Always,
    /// Only for a mail that is opened.
    Opened,
    Never,
}

impl Fetch {
    pub const ALL: [Fetch; 3] = [Fetch::Always, Fetch::Opened, Fetch::Never];

    pub fn word(self) -> &'static str {
        match self {
            Fetch::Always => "always",
            Fetch::Opened => "opened",
            Fetch::Never => "never",
        }
    }

    pub fn from_word(word: &str) -> Self {
        Self::ALL.into_iter().find(|f| f.word() == word).unwrap_or_default()
    }
}

/// What was chosen in the settings.
#[derive(Debug, Clone, Default)]
pub struct Choices {
    pub scheme: Scheme,
    pub light: Light,
    /// Less space between the lines of the list.
    pub compact: bool,
    pub fetch: Fetch,
    /// One line for each conversation.
    pub threads: bool,
    /// The inbox in tabs, with mail from people apart.
    pub tabs: bool,
    /// What is put under every new mail.
    pub signature: String,
    pub has_microsoft_id: bool,
    /// What was still being written when the app was closed.
    pub unfinished: String,
}

/// What can still be taken back.
#[derive(Clone)]
pub enum Undo {
    Moved(Vec<i64>),
    /// Opens the mail again as it was.
    Sent(Rc<crate::write::Letter>),
}

/// The words at the bottom that say what happened.
#[derive(Clone)]
pub struct Toast {
    pub number: u64,
    pub text: Rc<str>,
    pub undo: Option<(u64, Undo)>,
    /// Until when it stays.
    pub until: f64,
}

pub struct Shared {
    pub engine: Engine,
    pub look: Look,
    /// Whether the system is dark.
    pub system_dark: bool,
    pub choices: Choices,
    pub accounts: Vec<AccountInfo>,
    pub folders: Vec<FolderInfo>,
    pub labels: Vec<Label>,
    pub tabs: Vec<TabNews>,
    pub app_proxy: Option<Proxy>,
    pub pictures: Pictures,
    pub pick_files: Box<dyn Fn()>,
    pub toast: Option<Toast>,
    /// One screen at a time, as on a phone.
    pub narrow: bool,
    pub touch: bool,
    pub scale: f32,
    pub now: f64,
    /// Put away already, though the server doesn't know yet; until when to
    /// believe that.
    pub away: HashMap<i64, f64>,
    next: u64,
}

impl Shared {
    pub fn new(engine: Engine, choices: Choices, pictures: Pictures, pick_files: Box<dyn Fn()>, touch: bool) -> Self {
        let look = choices.scheme.look(choices.light == Light::Dark);
        Shared {
            engine,
            look,
            system_dark: false,
            choices,
            accounts: Vec::new(),
            folders: Vec::new(),
            labels: Vec::new(),
            tabs: Vec::new(),
            app_proxy: None,
            pictures,
            pick_files,
            toast: None,
            narrow: touch,
            touch,
            scale: 1.0,
            now: 0.0,
            away: HashMap::new(),
            next: 1,
        }
    }

    /// Takes the chosen colours into use.
    pub fn dress(&mut self) {
        let dark = match self.choices.light {
            Light::System => self.system_dark,
            light => light == Light::Dark,
        };
        self.look = self.choices.scheme.look(dark);
    }

    pub fn choose(&mut self, key: &str, value: impl ToString) {
        self.engine.send(Command::Setting(key.into(), value.to_string()));
    }

    pub fn number(&mut self) -> u64 {
        self.next += 1;
        self.next
    }

    /// Says what happened, at the bottom of the window.
    pub fn say(&mut self, text: impl Into<Rc<str>>) {
        self.say_with(text, None, 4.0);
    }

    pub fn say_with(&mut self, text: impl Into<Rc<str>>, undo: Option<(u64, Undo)>, seconds: f64) {
        let number = self.number();
        self.toast = Some(Toast { number, text: text.into(), undo, until: self.now + seconds });
    }

    /// Does it in a moment, unless it is undone.
    pub fn later(&mut self, seconds: f64, command: Command) -> u64 {
        let number = self.number();
        self.engine.send(Command::Later(number, Duration::from_secs_f64(seconds), Box::new(command)));
        number
    }

    pub fn my_addresses(&self) -> Vec<&str> {
        self.accounts.iter().map(|a| a.email.as_str()).collect()
    }

    pub fn is_me(&self, address: &str) -> bool {
        self.accounts.iter().any(|a| a.email.eq_ignore_ascii_case(address))
    }

    pub fn folder(&self, id: i64) -> Option<&FolderInfo> {
        self.folders.iter().find(|f| f.id == id)
    }

    pub fn label(&self, id: i64) -> Option<&Label> {
        self.labels.iter().find(|l| l.id == id)
    }

    pub fn unread(&self, role: Role) -> u32 {
        self.folders.iter().filter(|f| f.role == role.as_str()).map(|f| f.unread).sum()
    }

    /// What there is in a tab, of one account or of all.
    pub fn in_tab<'a>(&'a self, tab: Tab, account: Option<&'a str>) -> impl Iterator<Item = &'a TabNews> {
        self.tabs.iter().filter(move |n| n.tab == tab && account.is_none_or(|a| n.account == a))
    }

    /// "SSH", when this account's mail goes through a proxy.
    pub fn proxy_of(&self, email: &str) -> Option<&Proxy> {
        match &self.accounts.iter().find(|a| a.email == email)?.way {
            Way::App => self.app_proxy.as_ref(),
            Way::Direct => None,
            Way::Own(proxy) => Some(proxy),
        }
    }

    /// The name on top of the sidebar.
    pub fn my_name(&self) -> String {
        let named = self.accounts.iter().find(|a| !a.name.trim().is_empty());
        match (named, self.accounts.first()) {
            (Some(account), _) => account.name.clone(),
            (None, Some(account)) => present::called("", &account.email).to_owned(),
            (None, None) => String::new(),
        }
    }
}

/// A field of a form: what is typed in it, and its name between frames.
#[derive(Clone)]
pub struct Input {
    pub pen: Rc<RefCell<Pen>>,
    pub key: u64,
}

impl Input {
    pub fn new(key: &str) -> Self {
        Input { pen: Rc::new(RefCell::new(Pen::line(""))), key: denlomail_kit::text::key_of(key) }
    }

    /// Shows dots instead of what is typed.
    pub fn secret(key: &str) -> Self {
        Input { pen: Rc::new(RefCell::new(Pen::secret(""))), key: denlomail_kit::text::key_of(key) }
    }

    pub fn text(&self) -> String {
        self.pen.borrow().text()
    }

    pub fn set(&self, text: &str) {
        self.pen.borrow_mut().set_text(text);
    }

    pub fn is_empty(&self) -> bool {
        self.pen.borrow().is_empty()
    }
}
