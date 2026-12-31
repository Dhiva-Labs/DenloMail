//! Between the mail core and a window. The window sends commands and gets
//! events; it never waits for disk or network.
//!
//! Two threads: one only reads the local store, so lists and search answer at
//! once even while the other one is busy with a slow server. Pictures from the
//! web have threads of their own, only while there is something to fetch.

mod web;

pub use denlomail_core::store::Conversation;

use denlomail_core::imap_client::Role;
use denlomail_core::labels::Label;
use denlomail_core::parse::{self, Attachment};
use denlomail_core::pictures::{Key, Pictures, WEEK};
use denlomail_core::provider::Found;
use denlomail_core::proxy::{Proxy, Way};
use denlomail_core::secrets::SecretStore;
use denlomail_core::send::{Draft, File};
use denlomail_core::store::{Access, FolderInfo, List, Only, Store, Summary, Viewer};
use denlomail_core::tabs::{Tab, TabNews};
use denlomail_core::tls::Tls;
use denlomail_core::{Account, Error, LARGEST_WHOLE, Mail, Result, SendOutcome, SentCopy};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Mails kept when a folder is seen for the first time.
const NEWEST: u32 = 500;
/// The most that is attached to one mail, in bytes.
const LARGEST: usize = 18_000_000;

/// Seconds since 1970.
fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |t| t.as_secs() as i64)
}

/// What a window shows: which list, and what to leave out of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct View {
    pub list: List,
    pub only: Only,
    /// One line for each conversation instead of one for each mail.
    pub threads: bool,
    /// Only this account's mail; `None` shows all accounts.
    pub account: Option<String>,
}

impl View {
    pub fn role(role: &str) -> Self {
        View { list: List::Role(role.into()), only: Only::All, threads: false, account: None }
    }
}

#[derive(Debug, Clone)]
pub enum Command {
    /// Show a list, at most this long.
    Show(View, u32),
    /// Show the whole conversation of this mail.
    Open(i64),
    /// A picture by its key, for the account whose mail shows it: see
    /// [`denlomail_core::pictures::Key`]. Answered with [`Event::Picture`].
    Picture {
        key: String,
        account: String,
    },
    Sync,
    /// Look up the servers for an address.
    Find(String),
    AddWithPassword(Account, String),
    AddWithMicrosoft(Account),
    MicrosoftId(String),
    Remove(String),
    /// See whether this proxy works, for an account that isn't set up yet.
    TryProxy(Proxy),
    /// The proxy for the whole app, or none.
    AppProxy(Option<Proxy>),
    /// How this one account is reached.
    SetWay(String, Way),
    SetAccess(String, Access),
    /// The person read it. Says nothing when the server can't be told.
    Read(i64),
    MarkSeen(i64, bool),
    /// Save the attachment at this place in the message's list.
    SaveFile(i64, usize),
    MarkStarred(i64, bool),
    /// Move to the folder with this role: "archive", "trash", "junk", "inbox".
    Move(i64, Role),
    /// The same for several mails at once.
    MoveAll(Vec<i64>, Role),
    /// Into this folder of their own account.
    MoveTo(Vec<i64>, i64),
    /// Like [`Command::Read`].
    ReadAll(Vec<i64>),
    SeenAll(Vec<i64>, bool),
    StarAll(Vec<i64>, bool),
    /// A new folder at this account, with this name.
    NewFolder(String, String),
    /// A new label with this name and colour, for these mails if there are any.
    NewLabel(String, u8, Vec<i64>),
    PaintLabel(i64, u8),
    /// Takes it off every mail. The mails stay.
    DeleteLabel(i64),
    /// Puts a label on these mails, or takes it off.
    Label(Vec<i64>, i64, bool),
    /// Puts the conversations of these mails into a tab of the inbox; with
    /// `true`, also all other mail from their senders, now and later.
    PutInTab(Vec<i64>, Tab, bool),
    /// The person looks at this tab now.
    SawTab(Tab),
    /// Write the attachment to a file that can be opened; see [`Event::File`].
    OpenFile(i64, usize),
    Send(Box<Outgoing>),
    /// Put it into the Drafts folder instead.
    SaveDraft(Box<Outgoing>),
    /// Do this after a moment, unless [`Command::Undo`] with the same number
    /// comes first.
    Later(u64, Duration, Box<Command>),
    Undo(u64),
    /// People whose name or address begins like this.
    People(String),
    /// Fetch what is in the folders with this role, or in one folder.
    Fetch(List),
    Setting(String, String),
    /// The network may have changed, so connections start afresh.
    Reconnect,
    /// Fetch the rest of these mails, then show the conversation of the first
    /// again. The engine asks this of itself.
    #[doc(hidden)]
    Complete(i64, Vec<i64>),
    /// Everything asked for before this is still done.
    Stop,
}

/// A finished mail. Its files are read when it is sent.
#[derive(Debug, Clone, Default)]
pub struct Outgoing {
    pub from: String,
    pub draft: Draft,
    pub files: Vec<PathBuf>,
    /// Also attach the files of this mail, for forwarding it.
    pub files_of: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccountInfo {
    pub email: String,
    pub name: String,
    pub access: Access,
    pub way: Way,
    /// Unread mail in its inbox.
    pub unread: u32,
}

/// Why no servers were found for an address.
#[derive(Debug, Clone)]
pub struct NotFound {
    pub why: String,
    /// Whether it makes sense to ask for the servers.
    pub by_hand: bool,
}

#[derive(Debug, Clone)]
pub enum Event {
    Accounts(Vec<AccountInfo>),
    Folders(Vec<FolderInfo>),
    Labels(Vec<Label>),
    /// What is unread and new in the tabs of every inbox.
    Tabs(Vec<TabNews>),
    /// The proxy of the whole app.
    Proxy(Option<Proxy>),
    /// Whether what was asked about a proxy worked.
    Way(std::result::Result<(), String>),
    /// The person has to say whether this key of an SSH server is the right one.
    UnknownKey(String),
    People(Vec<(String, String)>),
    /// The file made by [`Command::OpenFile`].
    File(PathBuf),
    /// The bytes of an image file, or `None` when there is no such picture.
    Picture {
        key: String,
        picture: Option<Arc<Vec<u8>>>,
    },
    List {
        view: View,
        mails: Vec<Summary>,
        more: bool,
    },
    Opened(Box<Conversation>),
    /// Mail in the store changed, so a list on screen is out of date.
    Changed,
    Syncing(bool),
    /// Every account was brought up to date, at this time (seconds since 1970).
    Synced(i64),
    Found(std::result::Result<Box<Found>, NotFound>),
    /// The page to open for "Sign in with Microsoft".
    Browser(String),
    Added(std::result::Result<String, String>),
    /// `Ok` holds a remark when the copy in Sent is missing.
    Sent(std::result::Result<Option<String>, String>),
    /// An attachment was saved, with words to show.
    Saved(String),
    /// Something the person started didn't work, in words to show.
    Failed(String),
}

pub struct Setup {
    pub data: PathBuf,
    pub secrets: Box<dyn SecretStore>,
    pub tls: Tls,
    pub save: Save,
}

/// Puts a file where the person finds it, and says where that is.
pub type Save = Box<dyn Fn(&Attachment, &[u8]) -> std::result::Result<String, String> + Send>;

type Listener = Arc<dyn Fn(Event) + Send + Sync>;

#[derive(Clone)]
pub struct Engine {
    reader: Sender<Command>,
    worker: Sender<Command>,
    working: Arc<(Mutex<bool>, Condvar)>,
}

impl Engine {
    /// `listener` is called from the engine's threads.
    pub fn start(setup: Setup, listener: impl Fn(Event) + Send + Sync + 'static) -> Result<Self> {
        let listener: Listener = Arc::new(listener);
        let path = setup.data.join("mail.db");
        // Opened one after the other, because the first one creates the tables.
        let mut mail = Mail::new(Store::open(&path)?, setup.secrets, setup.tls);
        let pictures = setup.data.join("pictures.db");
        mail.pictures = Some(Pictures::open(&pictures)?);
        let (save, data) = (setup.save, setup.data.clone());
        // Files opened last time have been looked at.
        let _ = std::fs::remove_dir_all(data.join("opened"));
        let (reader, reads) = channel();
        let (worker, work) = channel();
        let tell = listener.clone();
        let reading = Reader {
            store: Store::open(&path)?,
            web: web::Web::new(path.clone(), pictures.clone(), mail.ways(), listener.clone()),
            pictures: Pictures::open(&pictures)?,
            worker: worker.clone(),
            tell,
        };
        std::thread::Builder::new().name("mail-reader".into()).spawn(move || reading.run(reads))?;
        let working = Arc::new((Mutex::new(true), Condvar::new()));
        let done = working.clone();
        std::thread::Builder::new().name("mail-worker".into()).spawn(move || {
            Worker { waiting: Vec::new(), data, mail, save, tell: listener }.run(work);
            *done.0.lock().unwrap_or_else(|e| e.into_inner()) = false;
            done.1.notify_all();
        })?;
        Ok(Engine { reader, worker, working })
    }

    /// Lets the worker end what the person already asked for, such as sending a
    /// mail, before the program ends. Waits no longer than `patience`.
    pub fn finish(self, patience: Duration) {
        let _ = self.worker.send(Command::Stop);
        let (working, changed) = &*self.working;
        let working = working.lock().unwrap_or_else(|e| e.into_inner());
        let _ = changed.wait_timeout_while(working, patience, |working| *working);
    }

    pub fn send(&self, command: Command) {
        let read =
            matches!(command, Command::Show(..) | Command::Open(_) | Command::People(_) | Command::Picture { .. });
        let to = if read { &self.reader } else { &self.worker };
        let _ = to.send(command);
    }
}

struct Reader {
    store: Store,
    pictures: Pictures,
    web: web::Web,
    /// For what only the server can answer.
    worker: Sender<Command>,
    tell: Listener,
}

impl Reader {
    fn run(self, commands: Receiver<Command>) {
        while let Ok(first) = commands.recv() {
            // While someone types, only the latest search is worth answering.
            let mut waiting = vec![first];
            waiting.extend(commands.try_iter());
            let last_show = waiting.iter().rposition(|c| matches!(c, Command::Show(..)));
            for (i, command) in waiting.into_iter().enumerate() {
                let result = match command {
                    Command::Show(..) if Some(i) != last_show => Ok(()),
                    Command::Show(view, count) => self.show(view, count),
                    Command::People(words) => {
                        self.store.people(&words, 5).map(|people| (self.tell)(Event::People(people)))
                    }
                    Command::Open(id) => self.open(id),
                    Command::Picture { key, account } => self.picture(key, account),
                    _ => Ok(()),
                };
                if let Err(e) = result {
                    (self.tell)(Event::Failed(e.to_string()));
                }
            }
        }
    }

    fn show(&self, view: View, count: u32) -> Result<()> {
        // One more than asked for shows whether there are more.
        let ask = if view.threads { Store::conversations } else { Store::list };
        let mut mails =
            ask(&self.store, Viewer::Person, &view.list, view.only, view.account.as_deref(), count.saturating_add(1))?;
        let more = mails.len() > count as usize;
        mails.truncate(count as usize);
        (self.tell)(Event::Folders(self.store.overview()?));
        (self.tell)(Event::Labels(self.store.labels()?));
        (self.tell)(Event::Tabs(self.store.tab_news(now())?));
        (self.tell)(Event::List { view, mails, more });
        Ok(())
    }

    fn open(&self, id: i64) -> Result<()> {
        let Some(conversation) = self.store.conversation(Viewer::Person, id)? else { return Ok(()) };
        let mut missing = Vec::new();
        for message in conversation.messages.iter().filter(|m| m.partial) {
            if matches!(self.store.part_of(message.summary.id)?, Some((true, size)) if size <= LARGEST_WHOLE) {
                missing.push(message.summary.id);
            }
        }
        (self.tell)(Event::Opened(Box::new(conversation)));
        if !missing.is_empty() {
            let _ = self.worker.send(Command::Complete(id, missing));
        }
        Ok(())
    }

    /// What is kept is answered at once; the rest is asked for where it is.
    fn picture(&self, key: String, account: String) -> Result<()> {
        let kept = self.pictures.get(&key)?;
        match (kept, Key::parse(&key)) {
            (Some(picture), _) => (self.tell)(Event::Picture { key, picture: picture.map(Arc::new) }),
            (None, Some(Key::Logo(_) | Key::Web(_))) => {
                if self.store.setting("pictures")?.as_deref() == Some("never") {
                    (self.tell)(Event::Picture { key, picture: None });
                } else {
                    self.web.fetch(key, account);
                }
            }
            (None, Some(_)) => {
                let _ = self.worker.send(Command::Picture { key, account });
            }
            (None, None) => (self.tell)(Event::Picture { key, picture: None }),
        }
        Ok(())
    }
}

struct Worker {
    /// What [`Command::Later`] holds back, with when it is due.
    waiting: Vec<(Instant, u64, Command)>,
    data: PathBuf,
    mail: Mail,
    save: Save,
    tell: Listener,
}

impl Worker {
    fn run(mut self, commands: Receiver<Command>) {
        self.accounts();
        self.proxy();
        loop {
            let due = self.waiting.iter().map(|(at, ..)| *at).min();
            let command = match due {
                Some(at) => commands.recv_timeout(at.saturating_duration_since(Instant::now())),
                None => commands.recv().map_err(|_| RecvTimeoutError::Disconnected),
            };
            match command {
                Ok(Command::Stop) | Err(RecvTimeoutError::Disconnected) => break,
                Ok(Command::Later(number, wait, command)) => {
                    self.waiting.push((Instant::now() + wait, number, *command));
                }
                Ok(Command::Undo(number)) => {
                    self.waiting.retain(|(_, n, _)| *n != number);
                    (self.tell)(Event::Changed);
                }
                Ok(command) => self.do_now(command),
                Err(RecvTimeoutError::Timeout) => {}
            }
            self.do_waiting(|at| at <= Instant::now());
        }
        // Closing the window is no "undo": what was asked for is still done.
        self.do_waiting(|_| true);
    }

    fn do_waiting(&mut self, due: impl Fn(Instant) -> bool) {
        while let Some(index) = self.waiting.iter().position(|(at, ..)| due(*at)) {
            let (.., command) = self.waiting.remove(index);
            self.do_now(command);
        }
    }

    fn do_now(&mut self, command: Command) {
        if let Err(e) = self.work(command) {
            (self.tell)(Event::Failed(e.to_string()));
        }
    }

    fn accounts(&self) {
        let list = || -> Result<Vec<AccountInfo>> {
            let accounts = self.mail.store.accounts()?;
            accounts
                .into_iter()
                .map(|a| {
                    Ok(AccountInfo {
                        access: self.mail.store.access(&a.email)?,
                        unread: self.mail.store.unread_at(&a.email)?,
                        email: a.email,
                        name: a.name,
                        way: a.way,
                    })
                })
                .collect()
        };
        (self.tell)(match list() {
            Ok(accounts) => Event::Accounts(accounts),
            Err(e) => Event::Failed(e.to_string()),
        });
    }

    /// Lists and unread counts on screen are out of date.
    fn changed(&self) {
        (self.tell)(Event::Changed);
        self.accounts();
    }

    fn proxy(&self) {
        (self.tell)(match self.mail.app_proxy() {
            Ok(proxy) => Event::Proxy(proxy),
            Err(e) => Event::Failed(e.to_string()),
        });
    }

    fn way(&mut self, result: Result<()>) {
        (self.tell)(match result {
            Ok(()) => Event::Way(Ok(())),
            Err(Error::UnknownKey(key)) => Event::UnknownKey(key),
            Err(e) => Event::Way(Err(e.to_string())),
        });
    }

    fn work(&mut self, command: Command) -> Result<()> {
        let tell = self.tell.clone();
        let said = |e: Error| e.to_string();
        match command {
            // Answered by the reader or by `run`.
            Command::Show(..) | Command::Open(_) | Command::People(_) => {}
            Command::Later(..) | Command::Undo(_) | Command::Stop => {}
            Command::Reconnect => self.mail.close_connections(),
            Command::Sync => self.sync(),
            Command::Find(email) => {
                let not = |e| NotFound { by_hand: !matches!(e, Error::Closed(_)), why: said(e) };
                tell(Event::Found(self.mail.find(&email).map(Box::new).map_err(not)));
            }
            Command::AddWithPassword(account, password) => {
                let result = self.mail.add_with_password(&account, &password);
                self.added(account.email, result);
            }
            Command::AddWithMicrosoft(account) => {
                let result = self.mail.sign_in_with_microsoft(&account).and_then(|sign_in| {
                    tell(Event::Browser(sign_in.url.clone()));
                    self.mail.finish_microsoft(&account, sign_in, Duration::from_secs(300))
                });
                self.added(account.email, result);
            }
            Command::MicrosoftId(id) => self.mail.set_microsoft_id(&id)?,
            Command::Remove(email) => {
                let result = self.mail.remove(&email);
                // They don't say whose mail they are from, so all of them go.
                if let Some(pictures) = &self.mail.pictures {
                    pictures.clear()?;
                }
                let _ = std::fs::remove_dir_all(self.data.join("opened"));
                self.accounts();
                tell(Event::Changed);
                result?;
            }
            Command::TryProxy(proxy) => {
                let result = self.mail.try_proxy(&proxy);
                self.way(result);
            }
            Command::AppProxy(proxy) => {
                let result = self.mail.set_app_proxy(proxy);
                self.accounts();
                self.proxy();
                self.way(result);
            }
            Command::SetWay(email, way) => {
                let result = self.mail.set_way(&email, way);
                self.accounts();
                self.way(result);
            }
            Command::SetAccess(email, access) => {
                self.mail.store.set_access(&email, access)?;
                self.accounts();
            }
            Command::MarkSeen(id, seen) => {
                let result = self.mail.mark_seen(id, seen);
                self.changed();
                result?;
            }
            Command::Read(id) => {
                let _ = self.mail.mark_seen(id, true);
                self.changed();
            }
            Command::ReadAll(ids) => {
                let _ = self.mail.mark_all_seen(&ids, true);
                self.changed();
            }
            Command::SeenAll(ids, seen) => {
                let result = self.mail.mark_all_seen(&ids, seen);
                self.changed();
                result?;
            }
            Command::StarAll(ids, starred) => {
                let result = self.mail.mark_all_starred(&ids, starred);
                self.changed();
                result?;
            }
            Command::MoveAll(ids, role) => {
                let result = self.mail.move_all(&ids, role);
                self.changed();
                result?;
            }
            Command::MoveTo(ids, folder) => {
                let result = self.mail.move_into(&ids, folder);
                self.changed();
                result?;
            }
            Command::NewFolder(email, name) => {
                self.mail.new_folder(&email, &name)?;
                self.changed();
            }
            Command::NewLabel(name, colour, ids) => {
                let label = self.mail.store.add_label(&name, Some(colour))?;
                self.changed();
                if !ids.is_empty() {
                    let result = self.mail.label_all(&ids, label, true);
                    self.changed();
                    result?;
                }
            }
            Command::PaintLabel(id, colour) => {
                self.mail.store.paint_label(id, colour)?;
                self.changed();
            }
            Command::DeleteLabel(id) => {
                let result = self.mail.delete_label(id);
                self.changed();
                result?;
            }
            Command::Label(ids, label, on) => {
                let result = self.mail.label_all(&ids, label, on);
                self.changed();
                result?;
            }
            Command::PutInTab(ids, tab, always) => {
                self.mail.store.put_in_tab(&ids, tab, always)?;
                self.changed();
            }
            Command::SawTab(tab) => self.mail.store.saw_tab(tab, now())?,
            Command::OpenFile(id, index) => {
                let content = self.mail.attachment(id, index)?;
                let file = self.attached(id)?.into_iter().nth(index);
                let name = file.map(|f| f.name).unwrap_or_default();
                tell(Event::File(write_opened(&self.data, id, index, &name, &content)?));
            }
            Command::Picture { key, .. } => {
                let picture = self.picture(&key)?.map(Arc::new);
                tell(Event::Picture { key, picture });
            }
            Command::Complete(opened, ids) => {
                // One that can't be had stays as it is: its beginning is shown.
                let fetched = ids.into_iter().filter(|id| matches!(self.mail.complete(*id), Ok(true))).count();
                if fetched > 0
                    && let Some(conversation) = self.mail.store.conversation(Viewer::Person, opened)?
                {
                    tell(Event::Opened(Box::new(conversation)));
                    self.changed();
                }
            }
            Command::SaveFile(id, index) => {
                let content = self.mail.attachment(id, index)?;
                if let Some(file) = self.attached(id)?.into_iter().nth(index) {
                    tell(match (self.save)(&file, &content) {
                        Ok(text) => Event::Saved(text),
                        Err(text) => Event::Failed(text),
                    });
                }
            }
            Command::MarkStarred(id, starred) => {
                let result = self.mail.mark_starred(id, starred);
                self.changed();
                result?;
            }
            Command::Move(id, role) => {
                let result = self.mail.move_to(id, role);
                self.changed();
                result?;
            }
            Command::Send(outgoing) => {
                let result = self.send(*outgoing).map_err(said).map(|outcome| match outcome.copy {
                    SentCopy::Failed(e) => Some(format!("Sent, but no copy is in the Sent folder: {e}")),
                    _ => None,
                });
                tell(Event::Sent(result));
            }
            Command::SaveDraft(outgoing) => {
                let outgoing = self.with_files(*outgoing)?;
                let folder = self.mail.save_draft(&outgoing.from, &outgoing.draft)?;
                tell(Event::Saved(format!("Saved in {folder}")));
                self.fetch(&List::Role("drafts".into()))?;
                tell(Event::Changed);
            }
            Command::Fetch(list) => {
                tell(Event::Syncing(true));
                let result = self.fetch(&list);
                tell(Event::Syncing(false));
                tell(Event::Changed);
                result?;
            }
            Command::Setting(key, value) => self.mail.store.set_setting(&key, &value)?,
        }
        Ok(())
    }

    fn send(&mut self, outgoing: Outgoing) -> Result<SendOutcome> {
        let outgoing = self.with_files(outgoing)?;
        self.mail.send(&outgoing.from, &outgoing.draft)
    }

    /// Reads the files that go with it.
    fn with_files(&mut self, mut outgoing: Outgoing) -> Result<Outgoing> {
        let mut size = 0;
        for path in &outgoing.files {
            let content = std::fs::read(path)
                .map_err(|e| Error::Invalid(format!("{} can't be attached: {e}", path.display())))?;
            size += content.len();
            let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
            outgoing.draft.attachments.push(File { kind: kind_of(&name).into(), name, content });
        }
        if let Some(id) = outgoing.files_of {
            let files = self.attached(id)?;
            let raw = if files.is_empty() { Vec::new() } else { self.mail.raw(id)? };
            // With formatted text, the window puts the pictures of the text back
            // into it itself.
            let formatted = outgoing.draft.html.is_some();
            for (index, file) in files.into_iter().enumerate().filter(|(_, f)| !(formatted && f.inline)) {
                let Some(content) = parse::attachment(&raw, index) else {
                    return Err(Error::Invalid(format!("{} isn't at the server any more", file.name)));
                };
                size += content.len();
                outgoing.draft.attachments.push(File { name: file.name, kind: file.kind, content });
            }
        }
        size += outgoing.draft.inline.iter().map(|p| p.content.len()).sum::<usize>();
        // Encoded for the way they grow by a third, and most servers stop at 25 MB.
        if size > LARGEST {
            return Err(Error::Invalid("the files are too large; most mail servers take at most 18 MB".into()));
        }
        Ok(outgoing)
    }

    fn attached(&self, id: i64) -> Result<Vec<Attachment>> {
        Ok(self.mail.store.message(Viewer::Person, id)?.map(|m| m.attachments).unwrap_or_default())
    }

    /// A picture of a mail, which only its server has.
    fn picture(&mut self, key: &str) -> Result<Option<Vec<u8>>> {
        let id = match Key::parse(key) {
            Some(Key::Thumb(id, _) | Key::File(id, _) | Key::Cid(id, _)) => id,
            _ => return Ok(None),
        };
        // An earlier question about the same mail may have brought it.
        if let Some(pictures) = &self.mail.pictures
            && let Some(kept) = pictures.get(key)?
        {
            return Ok(kept);
        }
        // Only a file that was asked for is worth fetching a very large mail.
        let large = self.mail.store.part_of(id)?.is_some_and(|(_, size)| size > LARGEST_WHOLE);
        if large && !matches!(Key::parse(key), Some(Key::File(..))) {
            return Ok(None);
        }
        let raw = self.mail.raw(id);
        let Some(pictures) = &self.mail.pictures else { return Ok(None) };
        let (made, again) = match &raw {
            Ok(raw) => (pictures.make(key, raw)?, WEEK),
            // Out of reach for the moment, which isn't worth a message.
            Err(_) => (None, 60),
        };
        if made.is_none() {
            pictures.put_none(key, again)?;
        }
        Ok(made)
    }

    /// Syncs the folders behind a list that aren't kept up to date all the time.
    fn fetch(&mut self, list: &List) -> Result<()> {
        let folders = self.mail.store.overview()?;
        let wanted = folders.iter().filter(|f| match list {
            List::Role(role) => f.role == *role,
            List::Folder(id) => f.id == *id,
            List::Tab(_) => f.role == "inbox",
            List::Starred | List::Label(_) | List::Search(_) => false,
        });
        for folder in wanted {
            self.mail.sync(&folder.account, Some(&folder.display), NEWEST)?;
        }
        Ok(())
    }

    fn added(&mut self, email: String, result: Result<()>) {
        let result = result.map(|()| email).map_err(|e| e.to_string());
        let worked = result.is_ok();
        (self.tell)(Event::Added(result));
        if worked {
            self.accounts();
            self.sync();
        }
    }

    fn sync(&mut self) {
        let accounts = self.mail.store.accounts().unwrap_or_default();
        if accounts.is_empty() {
            return;
        }
        (self.tell)(Event::Syncing(true));
        let mut all = true;
        for account in accounts {
            // One account that can't be reached must not stop the others.
            match self.mail.sync(&account.email, None, NEWEST) {
                Ok(_) => self.changed(),
                Err(e) => {
                    all = false;
                    (self.tell)(Event::Failed(format!("{}: {e}", account.email)));
                }
            }
        }
        (self.tell)(Event::Syncing(false));
        if all {
            let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
            (self.tell)(Event::Synced(now));
        }
    }
}

/// Writes an attachment where another app can open it, in a folder of its own.
fn write_opened(data: &Path, id: i64, index: usize, name: &str, content: &[u8]) -> Result<PathBuf> {
    let folder = data.join("opened").join(format!("{id}-{index}"));
    let mut builder = std::fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(&folder)?;
    let path = folder.join(safe_name(name));
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    std::io::Write::write_all(&mut options.open(&path)?, content)?;
    Ok(path)
}

/// A name from a stranger, made into one that stays in its folder and that
/// every system takes.
fn safe_name(name: &str) -> String {
    let name = name.rsplit(['/', '\\']).next().unwrap_or_default();
    let clean: String = name
        .chars()
        .filter(|c| !c.is_control() && !matches!(c, '<' | '>' | ':' | '"' | '|' | '?' | '*' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'))
        .collect();
    let clean = clean.trim_matches([' ', '.']);
    // The ending says what opens it, so a long name is cut before it.
    let (stem, ending) = match clean.rsplit_once('.') {
        Some((stem, ending)) if ending.len() <= 10 => (stem, format!(".{ending}")),
        _ => (clean, String::new()),
    };
    let stem = &stem[..stem.floor_char_boundary(120)];
    let first = stem.split('.').next().unwrap_or_default().to_ascii_uppercase();
    let reserved = matches!(first.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || first.len() == 4 && (first.starts_with("COM") || first.starts_with("LPT"));
    match (stem, reserved) {
        ("", _) => format!("file{ending}"),
        (stem, true) => format!("_{stem}{ending}"),
        (stem, false) => format!("{stem}{ending}"),
    }
}

/// What a file is, by the ending of its name.
fn kind_of(name: &str) -> &'static str {
    match name.rsplit_once('.').map(|(_, ending)| ending.to_ascii_lowercase()).as_deref() {
        Some("pdf") => "application/pdf",
        Some("png") => "image/png",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("gif") => "image/gif",
        Some("webp") => "image/webp",
        Some("txt" | "md" | "log") => "text/plain",
        Some("csv") => "text/csv",
        Some("zip") => "application/zip",
        Some("docx") => "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        Some("xlsx") => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        Some("mp4") => "video/mp4",
        Some("mp3") => "audio/mpeg",
        _ => "application/octet-stream",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use denlomail_core::secrets::MemoryStore;

    #[test]
    fn names_from_strangers_stay_harmless() {
        assert_eq!(safe_name("../../etc/passwd"), "passwd");
        assert_eq!(safe_name("a\\b\\..\\x.pdf"), "x.pdf");
        assert_eq!(safe_name(".."), "file");
        assert_eq!(safe_name("con.txt"), "_con.txt");
        assert_eq!(safe_name("in\u{202e}voice?.pdf"), "invoice.pdf");
        let long = safe_name(&format!("{}.pdf", "ü".repeat(300)));
        assert!(long.len() <= 130 && long.ends_with(".pdf"));
    }

    #[test]
    fn shows_conversations_and_never_goes_around_a_proxy() {
        use denlomail_core::imap_client::Folder;
        use denlomail_core::parse::parse;
        use denlomail_core::proxy::Via;
        use denlomail_core::store::{Flags, Incoming};
        use denlomail_core::{AuthKind, Security, Server};

        let data = std::env::temp_dir().join(format!("denlomail-engine-talk-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&data);
        let mut store = Store::open(&data.join("mail.db")).unwrap();
        let nowhere = Server::new("127.0.0.1", 1, Security::Plain);
        let email = "me@example.com";
        let account = Account {
            email: email.into(),
            name: String::new(),
            username: email.into(),
            imap: nowhere.clone(),
            smtp: nowhere,
            auth: AuthKind::Password,
            server_files_sent: false,
            way: Way::App,
        };
        store.save_account(&account).unwrap();
        let inbox = Folder { name: "INBOX".into(), display: "INBOX".into(), role: Role::Inbox };
        store.save_folders(email, &[inbox]).unwrap();
        let folder = store.folders(email).unwrap()[0].id;
        let mails: Vec<Incoming> = [(2, "Re: Lake", "In-Reply-To: <1@x>\r\n"), (1, "Lake", "")]
            .into_iter()
            .map(|(uid, subject, more)| {
                let raw = format!("Message-ID: <{uid}@x>\r\n{more}Subject: {subject}\r\n\r\nHello\r\n");
                let content = parse(raw.as_bytes());
                Incoming { uid, flags: Flags(0), size: 9, received: i64::from(uid), partial: false, content }
            })
            .collect();
        store.add_messages(folder, &mails).unwrap();
        Pictures::open(&data.join("pictures.db")).unwrap().put("logo:example.com", b"kept").unwrap();
        // A proxy that isn't there, and a server that must hear nothing.
        let proxy = Proxy {
            via: Via::Socks5,
            host: "127.0.0.1".into(),
            port: 1,
            username: String::new(),
            password: String::new(),
            known_key: None,
        };
        store
            .set_setting("proxy", &format!(r#"{{"via":"socks5","host":"{}","port":{}}}"#, proxy.host, proxy.port))
            .unwrap();
        let web = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        web.set_nonblocking(true).unwrap();
        denlomail_core::remote::allow_loopback_for_tests();
        let address = format!("http://127.0.0.1:{}/a.png", web.local_addr().unwrap().port());

        let (sender, events) = channel();
        let setup = Setup {
            data: data.clone(),
            secrets: Box::new(MemoryStore::default()),
            tls: Tls::system().unwrap(),
            save: Box::new(|_, _| Err("not in this test".into())),
        };
        let engine = Engine::start(setup, move |event| drop(sender.send(event))).unwrap();
        let next = |wanted: fn(&Event) -> bool| loop {
            let event = events.recv_timeout(Duration::from_secs(30)).expect("an answer");
            if wanted(&event) {
                return event;
            }
        };
        let Event::Accounts(accounts) = next(|e| matches!(e, Event::Accounts(_))) else { unreachable!() };
        assert_eq!(accounts[0].unread, 2);
        engine.send(Command::Show(View { threads: true, ..View::role("inbox") }, 10));
        let Event::List { mails, .. } = next(|e| matches!(e, Event::List { .. })) else { unreachable!() };
        assert_eq!((mails.len(), mails[0].count, mails[0].mails.len()), (1, 2, 2));
        engine.send(Command::Open(mails[0].id));
        let Event::Opened(conversation) = next(|e| matches!(e, Event::Opened(_))) else { unreachable!() };
        assert_eq!(conversation.messages.iter().map(|m| &m.summary.subject).collect::<Vec<_>>(), ["Lake", "Re: Lake"]);
        let picture = |key: &str| {
            engine.send(Command::Picture { key: key.into(), account: email.into() });
            let Event::Picture { key: answered, picture } = next(|e| matches!(e, Event::Picture { .. })) else {
                unreachable!()
            };
            assert_eq!(answered, key);
            picture.map(|p| p.to_vec())
        };
        assert_eq!(picture("logo:example.com"), Some(b"kept".to_vec()));
        assert_eq!(picture(&address), None);
        assert!(web.accept().is_err(), "the proxy failed, so nothing was asked");
        assert_eq!(picture("thumb:999:0"), None);
        assert_eq!(picture("nonsense"), None);
        engine.finish(Duration::from_secs(10));
        let _ = std::fs::remove_dir_all(data);
    }

    #[test]
    fn answers_without_an_account_and_reports_failures() {
        let data = std::env::temp_dir().join(format!("denlomail-engine-{}", std::process::id()));
        let (sender, events) = channel();
        let sender = Mutex::new(sender);
        let setup = Setup {
            data: data.clone(),
            secrets: Box::new(MemoryStore::default()),
            tls: Tls::system().unwrap(),
            save: Box::new(|_, _| Err("not in this test".into())),
        };
        let engine = Engine::start(setup, move |event| sender.lock().unwrap().send(event).unwrap()).unwrap();
        let next = |wanted: fn(&Event) -> bool| loop {
            let event = events.recv_timeout(Duration::from_secs(10)).expect("an answer");
            if wanted(&event) {
                return event;
            }
        };
        next(|e| matches!(e, Event::Accounts(list) if list.is_empty()));
        for i in 0..50 {
            let view =
                View { list: List::Search(format!("word{i}")), only: Only::All, threads: i % 2 == 1, account: None };
            engine.send(Command::Show(view, 10));
        }
        next(
            |e| matches!(e, Event::List { view, mails, more: false } if view.list == List::Search("word49".into()) && mails.is_empty()),
        );
        engine.send(Command::Move(1, Role::Archive));
        next(|e| matches!(e, Event::Failed(_)));
        engine.send(Command::Send(Box::new(Outgoing { from: "nobody@example.com".into(), ..Default::default() })));
        next(|e| matches!(e, Event::Sent(Err(_))));
        engine.send(Command::Find("not an address".into()));
        next(|e| matches!(e, Event::Found(Err(_))));
        // Undone in time, it never happens; otherwise it does, even at the end.
        let later = |number, value: &str| {
            let command = Command::Setting("microsoft_client_id".into(), value.into());
            engine.send(Command::Later(number, Duration::from_secs(60), Box::new(command)));
        };
        later(1, "last");
        later(2, "undone");
        engine.send(Command::Undo(2));
        engine.finish(Duration::from_secs(10));
        assert_eq!(
            Store::open(&data.join("mail.db")).unwrap().setting("microsoft_client_id").unwrap().unwrap(),
            "last"
        );
        let _ = std::fs::remove_dir_all(data);
    }
}
