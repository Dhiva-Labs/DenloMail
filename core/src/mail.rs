//! What a front end uses: accounts, sync and sending on top of the parts.

use crate::account::{Account, AuthKind};
use crate::error::{Error, Result, invalid};
use crate::imap_client::{self, Credential, Role, Session};
use crate::oauth::{self, App, REGISTERED, SignIn, Tokens};
use crate::parse;
use crate::pictures::Pictures;
use crate::provider::{self, Found};
use crate::proxy::{Proxy, Route, Way};
use crate::secrets::{self, SecretStore};
use crate::send::{self, Draft};
use crate::store::{Flags, Store};
use crate::sync::{self, Report};
use crate::tls::{self, Tls};
use crate::utf7;
use crate::ways::{self, EVERYONE, Ways, key, proxy_key};
use imap::types::Flag;
use std::collections::{BTreeMap, HashMap};
use std::net::TcpStream;
use std::path::PathBuf;
use std::time::{Duration, Instant};

pub const MICROSOFT_ID: &str = "microsoft_client_id";
const PROXY: &str = "proxy";
/// Larger mail is only fetched whole when an attachment is asked for.
pub const LARGEST_WHOLE: u32 = 25 * 1024 * 1024;
/// Thumbnails are made while syncing for this many of the newest mails of a
/// folder; the rest when they are looked at.
const PICTURED: usize = 200;

pub struct Mail {
    pub store: Store,
    ways: Ways,
    tls: Tls,
    /// Access tokens last about an hour and are never written down.
    tokens: HashMap<String, (String, Instant)>,
    /// Signing in takes most of the time of a small action, and providers
    /// limit how often it may happen, so a connection is used again.
    open: HashMap<String, Open>,
    /// Where the small pictures for lists are kept, if anywhere.
    pub pictures: Option<Pictures>,
}

struct Open {
    session: Session,
    socket: TcpStream,
    last: Instant,
}

impl Open {
    /// After sleep or a change of network the other side is silently gone. A
    /// quick question finds that out, instead of a minute of waiting.
    fn still_works(&mut self) -> bool {
        if self.last.elapsed() < Duration::from_secs(5) {
            return true;
        }
        self.last.elapsed() < REUSE
            && self.socket.set_read_timeout(Some(Duration::from_secs(4))).is_ok()
            && self.session.noop().is_ok()
            && self.socket.set_read_timeout(Some(tls::SILENCE)).is_ok()
    }
}

/// Servers may hang up after 30 minutes; home routers often forget sooner.
const REUSE: Duration = Duration::from_secs(4 * 60);

/// The message is sent in every case. This is only about the copy of it.
#[derive(Debug)]
pub enum SentCopy {
    /// The provider keeps one by itself.
    ByServer,
    Saved,
    /// Sent, but the copy could not be put into the Sent folder.
    Failed(Error),
}

#[derive(Debug)]
pub struct SendOutcome {
    pub id: String,
    pub copy: SentCopy,
}

impl Mail {
    /// Where this person's mail is kept, unless DENLOMAIL_DATA says otherwise.
    pub fn data_folder() -> Result<PathBuf> {
        match std::env::var_os("DENLOMAIL_DATA") {
            Some(folder) => Ok(folder.into()),
            None => match dirs::data_local_dir() {
                Some(folder) => Ok(folder.join("denlomail")),
                None => invalid("this system has no folder for app data"),
            },
        }
    }

    /// The mail of the person running this program, with the system's key store.
    pub fn open_default() -> Result<Self> {
        let data = Self::data_folder()?;
        let store = Store::open(&data.join("mail.db"))?;
        Ok(Self::new(store, secrets::open(&data)?, Tls::system()?))
    }

    pub fn new(store: Store, secrets: Box<dyn SecretStore>, tls: Tls) -> Self {
        let ways = Ways::new(secrets);
        Mail { store, ways, tls, tokens: HashMap::new(), open: HashMap::new(), pictures: None }
    }

    /// The open proxy connections, for whoever else has to connect.
    pub fn ways(&self) -> Ways {
        self.ways.clone()
    }

    /// The public id of the app's registration at Microsoft.
    pub fn microsoft_app(&self) -> Result<App> {
        let own = self.store.setting(MICROSOFT_ID)?.filter(|id| !id.trim().is_empty());
        Ok(App::microsoft(own.unwrap_or_else(|| REGISTERED.into())))
    }

    pub fn set_microsoft_id(&self, id: &str) -> Result<()> {
        self.store.set_setting(MICROSOFT_ID, id.trim())
    }

    /// Signs in once to prove the password works, and only then keeps it.
    pub fn add_with_password(&mut self, account: &Account, password: &str) -> Result<()> {
        if password.is_empty() {
            return invalid("the password is empty");
        }
        let password = provider::without_gaps(account, password);
        self.add(account, Credential::Password(password.clone()), &password)
    }

    /// Trades the browser's answer for lasting access, on the account's own way.
    pub fn finish_microsoft(&mut self, account: &Account, sign_in: SignIn, patience: Duration) -> Result<()> {
        let tls = self.way(account)?;
        let tokens = sign_in.finish(patience, tls.route())?;
        self.add_with_tokens(account, tokens)
    }

    pub fn sign_in_with_microsoft(&self, account: &Account) -> Result<SignIn> {
        SignIn::begin(self.microsoft_app()?, &account.email)
    }

    pub fn add_with_tokens(&mut self, account: &Account, tokens: Tokens) -> Result<()> {
        let Some(lasting) = tokens.refresh_token.clone() else {
            return Err(Error::SignIn("Microsoft gave no lasting permission".into()));
        };
        self.add(account, Credential::Token(tokens.access_token.clone()), &lasting)?;
        self.remember(&account.email, tokens);
        Ok(())
    }

    fn add(&mut self, account: &Account, credential: Credential, secret: &str) -> Result<()> {
        account.imap.check()?;
        account.smtp.check()?;
        // What is typed now counts, not what an earlier try left open.
        self.ways.forget(&key(&account.email));
        let tls = self.way(account)?;
        let mut session = imap_client::connect(account, &credential, &tls)?;
        let folders = imap_client::folders(&mut session)?;
        let _ = session.logout();
        self.open.remove(&key(&account.email));
        self.ways.secrets.set(&key(&account.email), secret)?;
        self.keep_way(account)?;
        self.store.save_account(account)?;
        self.store.save_folders(&account.email, &folders)
    }

    /// How to reach this account's servers. An account with a proxy is never
    /// reached without it.
    fn way(&mut self, account: &Account) -> Result<Tls> {
        let route = self.ways.route(&self.store, Some(account))?;
        Ok(self.tls.through(route))
    }

    /// The proxy for every account that has no way of its own.
    pub fn app_proxy(&self) -> Result<Option<Proxy>> {
        ways::app_proxy(&self.store)
    }

    fn app_route(&self) -> Result<Option<Route>> {
        self.ways.route(&self.store, None)
    }

    fn uses_proxy(&self, account: &Account) -> bool {
        match account.way {
            Way::Direct => false,
            Way::Own(_) => true,
            Way::App => self.app_proxy().is_ok_and(|p| p.is_some()),
        }
    }

    fn follows_app(&self, email: &str) -> bool {
        self.store.account(email).ok().flatten().is_none_or(|a| a.way == Way::App)
    }

    fn forget_way(&mut self, email: &str) {
        self.open.remove(&key(email));
        self.ways.forget(&key(email));
        if self.follows_app(email) {
            self.ways.forget(EVERYONE);
        }
    }

    /// Finds the servers for an address, through the app's proxy if it has one.
    pub fn find(&mut self, email: &str) -> Result<Found> {
        let route = self.app_route()?;
        provider::find(email, route.as_ref())
    }

    /// Whether this proxy answers and lets the person in.
    pub fn try_proxy(&self, proxy: &Proxy) -> Result<()> {
        Route::open(proxy)?.try_out()
    }

    /// Changes the proxy for the whole app. A new one must first show that it
    /// can reach at least one of the servers it is meant for.
    pub fn set_app_proxy(&mut self, proxy: Option<Proxy>) -> Result<()> {
        let Some(mut proxy) = proxy else {
            self.store.delete_setting(PROXY)?;
            self.close_connections();
            return self.ways.secrets.delete(&proxy_key(EVERYONE));
        };
        if let Some(before) = self.app_proxy()? {
            proxy.keep_from(&before, self.ways.secrets.get(&proxy_key(EVERYONE))?);
        }
        let route = Route::open(&proxy)?;
        route.try_out()?;
        let mut trouble = None;
        for account in self.store.accounts()? {
            if account.way == Way::App && !account.imap.is_here() {
                match route.connect(&account.imap.host, account.imap.port) {
                    Ok(_) => {
                        trouble = None;
                        break;
                    }
                    Err(e) => trouble = Some(e),
                }
            }
        }
        if let Some(e) = trouble {
            return Err(e);
        }
        self.ways.secrets.set(&proxy_key(EVERYONE), &proxy.password)?;
        self.store.set_setting(PROXY, &serde_json::to_string(&proxy)?)?;
        self.close_connections();
        self.ways.insert(EVERYONE, route);
        Ok(())
    }

    /// Changes how one account is reached. When that is through a proxy, it
    /// signs in that way first and changes nothing if it doesn't work.
    pub fn set_way(&mut self, email: &str, mut way: Way) -> Result<()> {
        let account = self.account(email)?;
        let secret = proxy_key(&key(email));
        if let (Way::Own(proxy), Way::Own(before)) = (&mut way, &account.way) {
            proxy.keep_from(before, self.ways.secrets.get(&secret)?);
        }
        self.forget_way(email);
        let changed = Account { way, ..account };
        if let Err(e) = self.try_way(&changed) {
            self.forget_way(email);
            return Err(e);
        }
        self.keep_way(&changed)?;
        self.store.save_account(&changed)
    }

    fn try_way(&mut self, account: &Account) -> Result<()> {
        if self.way(account)?.route().is_none() {
            return Ok(());
        }
        let (mut session, _) = self.connect(account)?;
        let _ = session.logout();
        Ok(())
    }

    /// Keeps the password of the account's own proxy, or forgets the old one.
    fn keep_way(&self, account: &Account) -> Result<()> {
        let secret = proxy_key(&key(&account.email));
        match &account.way {
            Way::Own(proxy) => self.ways.secrets.set(&secret, &proxy.password),
            _ => self.ways.secrets.delete(&secret),
        }
    }

    /// Forgets the password first: if that fails, nothing is half removed.
    pub fn remove(&mut self, email: &str) -> Result<bool> {
        self.ways.secrets.delete(&key(email))?;
        self.ways.secrets.delete(&proxy_key(&key(email)))?;
        self.tokens.remove(&key(email));
        self.forget_way(email);
        self.store.delete_account(email)
    }

    fn account(&self, email: &str) -> Result<Account> {
        self.store.account(email)?.ok_or_else(|| Error::Invalid(format!("{email} isn't set up here")))
    }

    fn remember(&mut self, email: &str, tokens: Tokens) {
        // A little early, so a token can't run out in the middle of a sync.
        let life = Duration::from_secs(tokens.expires_in.saturating_sub(120));
        self.tokens.insert(key(email), (tokens.access_token, Instant::now() + life));
    }

    fn credential(&mut self, account: &Account) -> Result<Credential> {
        if account.auth == AuthKind::Microsoft
            && let Some((token, end)) = self.tokens.get(&key(&account.email))
            && *end > Instant::now()
        {
            return Ok(Credential::Token(token.clone()));
        }
        let Some(secret) = self.ways.secrets.get(&key(&account.email))? else {
            return Err(Error::SignIn(format!("no password is stored for {}; add it again", account.email)));
        };
        if account.auth == AuthKind::Password {
            return Ok(Credential::Password(secret));
        }
        let tls = self.way(account)?;
        let tokens = oauth::refresh(&self.microsoft_app()?, &secret, tls.route())?;
        if let Some(newer) = tokens.refresh_token.as_ref().filter(|t| **t != secret) {
            self.ways.secrets.set(&key(&account.email), newer)?;
        }
        let token = tokens.access_token.clone();
        self.remember(&account.email, tokens);
        Ok(Credential::Token(token))
    }

    /// For when the computer sleeps or the network changes.
    pub fn close_connections(&mut self) {
        self.open.clear();
        self.ways.clear();
    }

    fn connect(&mut self, account: &Account) -> Result<(Session, TcpStream)> {
        let credential = self.credential(account)?;
        let tls = self.way(account)?;
        imap_client::connect_with_socket(account, &credential, &tls)
    }

    /// Runs `work` on an open connection, or on a new one when there is none or
    /// the old one is gone. Only for work that may safely run twice.
    fn with_session<T>(
        &mut self,
        account: &Account,
        mut work: impl FnMut(&mut Session, &mut Store) -> Result<T>,
    ) -> Result<T> {
        let key = key(&account.email);
        if let Some(mut open) = self.open.remove(&key)
            && open.still_works()
        {
            match work(&mut open.session, &mut self.store) {
                Ok(done) => {
                    open.last = Instant::now();
                    self.open.insert(key, open);
                    return Ok(done);
                }
                // It hung up in the meantime, which says nothing about the work.
                Err(Error::Io(_) | Error::Imap(imap::Error::ConnectionLost | imap::Error::Bye(_))) => {}
                Err(e) => return Err(e),
            }
        }
        let (mut session, socket) = match self.connect(account) {
            // The way itself may have closed since, so it gets one new start.
            Err(Error::Proxy(_) | Error::Io(_)) if self.uses_proxy(account) => {
                self.forget_way(&account.email);
                self.connect(account)?
            }
            result => result?,
        };
        let done = work(&mut session, &mut self.store)?;
        self.open.insert(key, Open { session, socket, last: Instant::now() });
        Ok(done)
    }

    /// Syncs the inbox and the sent mail, or the one folder named.
    pub fn sync(&mut self, email: &str, only: Option<&str>, newest: u32) -> Result<Vec<(String, Report)>> {
        let account = self.account(email)?;
        let pictures = self.pictures.take();
        let synced = self.with_session(&account, |session, store| {
            let folders = imap_client::folders(session)?;
            store.save_folders(&account.email, &folders)?;
            let wanted: Vec<_> = store
                .folders(&account.email)?
                .into_iter()
                .filter(|f| match only {
                    Some(name) => f.name == name || f.display == name,
                    None => f.role == "inbox" || f.role == "sent",
                })
                .collect();
            if wanted.is_empty() {
                return invalid(format!("no folder {:?} at {email}", only.unwrap_or("INBOX")));
            }
            let mut reports = Vec::new();
            for folder in wanted {
                let mut left = PICTURED;
                let report = sync::sync_folder(session, store, &folder, newest, |id, raw| {
                    if let Some(pictures) = pictures.as_ref().filter(|_| left > 0) {
                        left -= 1;
                        pictures.keep_from(id, raw);
                    }
                })?;
                reports.push((folder.display, report));
            }
            Ok(reports)
        });
        self.pictures = pictures;
        synced
    }

    fn located(&self, id: i64) -> Result<(Account, String, i64, u32)> {
        let Some((email, folder, folder_id, uid)) = self.store.locate(id)? else {
            return invalid("this message isn't here any more");
        };
        Ok((self.account(&email)?, folder, folder_id, uid))
    }

    pub fn mark_seen(&mut self, id: i64, seen: bool) -> Result<()> {
        self.mark(&[id], Flags::SEEN, "\\Seen", seen)
    }

    pub fn mark_starred(&mut self, id: i64, starred: bool) -> Result<()> {
        self.mark(&[id], Flags::FLAGGED, "\\Flagged", starred)
    }

    pub fn mark_all_seen(&mut self, ids: &[i64], seen: bool) -> Result<()> {
        self.mark(ids, Flags::SEEN, "\\Seen", seen)
    }

    pub fn mark_all_starred(&mut self, ids: &[i64], starred: bool) -> Result<()> {
        self.mark(ids, Flags::FLAGGED, "\\Flagged", starred)
    }

    /// Where these mails are, grouped by account and folder. The first mail
    /// that can't be found is reported, and the others are still grouped.
    fn places(&self, ids: &[i64]) -> (BTreeMap<String, Vec<Place>>, Option<Error>) {
        let mut accounts: BTreeMap<String, Vec<Place>> = BTreeMap::new();
        let mut trouble = None;
        for id in ids {
            match self.store.locate(*id) {
                Ok(Some((email, folder, folder_id, uid))) => {
                    let places = accounts.entry(email).or_default();
                    match places.iter_mut().find(|p| p.id == folder_id) {
                        Some(place) => place.mails.push((*id, uid)),
                        None => places.push(Place { id: folder_id, name: folder, mails: vec![(*id, uid)] }),
                    }
                }
                Ok(None) => trouble = Some(Error::Invalid("this message isn't here any more".into())),
                Err(e) => trouble = Some(e),
            }
        }
        (accounts, trouble)
    }

    /// Changes a mark here at once and then at the server.
    fn mark(&mut self, ids: &[i64], flag: u8, name: &str, on: bool) -> Result<()> {
        let (accounts, mut trouble) = self.places(ids);
        let mut work = Vec::new();
        for (email, places) in accounts {
            let mut changed = Vec::new();
            for mut place in places {
                let mut before = Vec::new();
                for (id, uid) in std::mem::take(&mut place.mails) {
                    let flags = self.store.flags(id)?;
                    if flags.with(flag, on) != flags {
                        place.mails.push((id, uid));
                        before.push((uid, flags));
                    }
                }
                if !before.is_empty() {
                    let after: Vec<_> = before.iter().map(|(uid, f)| (*uid, f.with(flag, on))).collect();
                    self.store.update_messages(place.id, &after, &[])?;
                    changed.push((place, before));
                }
            }
            work.push((email, changed));
        }
        let change = format!("{}FLAGS.SILENT ({name})", if on { '+' } else { '-' });
        for (email, places) in work.into_iter().filter(|(_, places)| !places.is_empty()) {
            let mut done = vec![false; places.len()];
            let told = self.account(&email).and_then(|account| {
                self.with_session(&account, |session, _| {
                    let mut failed = Ok(());
                    for (i, (place, _)) in places.iter().enumerate() {
                        match session
                            .select(&place.name)
                            .and_then(|_| place.sets().try_for_each(|set| session.uid_store(set, &change).map(|_| ())))
                        {
                            Ok(()) => done[i] = true,
                            Err(e) if lost(&e) => return Err(e.into()),
                            Err(e) => failed = Err(e.into()),
                        }
                    }
                    failed
                })
            });
            if let Err(e) = told {
                for ((place, before), _) in places.iter().zip(&done).filter(|(_, done)| !**done) {
                    self.store.update_messages(place.id, before, &[])?;
                }
                trouble = Some(e);
            }
        }
        trouble.map_or(Ok(()), Err)
    }

    /// Puts a label on these mails or takes it off, here at once and then at
    /// the server. Where a server doesn't keep labels, this device does.
    pub fn label_all(&mut self, ids: &[i64], label: i64, on: bool) -> Result<()> {
        let Some(keyword) = self.store.keyword_of(label)? else { return invalid("this label isn't here any more") };
        let mut to_change = Vec::new();
        for id in ids {
            if self.store.labels_of(*id)?.contains(&label) != on {
                to_change.push(*id);
            }
        }
        let (accounts, mut trouble) = self.places(&to_change);
        self.store.put_label(&to_change, label, on)?;
        let change = format!("{}FLAGS.SILENT ({keyword})", if on { '+' } else { '-' });
        for (email, places) in accounts {
            let told = self.account(&email).and_then(|account| {
                self.with_session(&account, |session, store| {
                    for place in &places {
                        let state = session.select(&place.name)?;
                        let kept = state.permanent_flags.iter().any(|flag| match flag {
                            Flag::MayCreate => true,
                            Flag::Custom(word) => word.eq_ignore_ascii_case(&keyword),
                            _ => false,
                        });
                        if kept {
                            place.sets().try_for_each(|set| session.uid_store(set, &change).map(|_| ()))?;
                        } else if on {
                            let ids: Vec<i64> = place.mails.iter().map(|(id, _)| *id).collect();
                            store.keep_label_here(&ids, label)?;
                        }
                    }
                    Ok(())
                })
            });
            if let Err(e) = told {
                let ids: Vec<i64> = places.iter().flat_map(|p| p.mails.iter().map(|(id, _)| *id)).collect();
                self.store.put_label(&ids, label, !on)?;
                trouble = Some(e);
            }
        }
        trouble.map_or(Ok(()), Err)
    }

    /// Takes a label off every mail, and forgets it. The mails stay.
    pub fn delete_label(&mut self, label: i64) -> Result<()> {
        // Left at the server, it would be back with the next sync.
        self.label_all(&self.store.labelled(label)?, label, false)?;
        self.store.drop_label(label)
    }

    /// Fetches a message's attachment from the server.
    pub fn attachment(&mut self, id: i64, index: usize) -> Result<Vec<u8>> {
        let content = parse::attachment(&self.raw(id)?, index);
        content.ok_or_else(|| Error::Invalid("this attachment isn't at the server any more".into()))
    }

    /// Moves a message to the Archive or Trash. Nothing is ever deleted for good.
    pub fn move_to(&mut self, id: i64, role: Role) -> Result<()> {
        self.move_all(&[id], role)
    }

    /// Moves several mails, each to that folder of its own account.
    pub fn move_all(&mut self, ids: &[i64], role: Role) -> Result<()> {
        self.move_mails(ids, &Target::Role(role))
    }

    /// Moves several mails into this folder. Only mails of its account can go.
    pub fn move_into(&mut self, ids: &[i64], folder: i64) -> Result<()> {
        let Some((email, name)) = self.store.folder(folder)? else { return invalid("this folder isn't here any more") };
        self.move_mails(ids, &Target::Folder(email, name))
    }

    fn move_mails(&mut self, ids: &[i64], target: &Target) -> Result<()> {
        let (accounts, mut trouble) = self.places(ids);
        for (email, places) in accounts {
            if matches!(target, Target::Folder(owner, _) if *owner != email) {
                trouble = Some(Error::Invalid("mail can't be moved into another account's folder".into()));
                continue;
            }
            let moved = self.account(&email).and_then(|account| {
                self.with_session(&account, |session, store| {
                    let target = target.name(session)?;
                    let can = session.capabilities()?;
                    let (mv, expunge) = (can.has_str("MOVE"), can.has_str("UIDPLUS"));
                    let mut failed = Ok(());
                    for place in places.iter().filter(|p| p.name != target) {
                        let done = session.select(&place.name).and_then(|_| {
                            place.sets().try_for_each(|set| {
                                if mv {
                                    return session.uid_mv(&set, &target);
                                }
                                session.uid_copy(&set, &target)?;
                                session.uid_store(&set, "+FLAGS.SILENT (\\Deleted)")?;
                                // Without this, clearing up would also remove what other apps marked.
                                if expunge {
                                    session.uid_expunge(&set)?;
                                }
                                Ok(())
                            })
                        });
                        match done {
                            Ok(()) => {
                                let gone: Vec<u32> = place.mails.iter().map(|(_, uid)| *uid).collect();
                                store.update_messages(place.id, &[], &gone)?;
                            }
                            Err(e) if lost(&e) => return Err(e.into()),
                            Err(e) => failed = Err(e.into()),
                        }
                    }
                    failed
                })
            });
            if let Err(e) = moved {
                trouble = Some(e);
            }
        }
        trouble.map_or(Ok(()), Err)
    }

    pub fn new_folder(&mut self, email: &str, name: &str) -> Result<()> {
        let name = name.trim();
        if name.is_empty() || name.len() > 100 || name.chars().any(char::is_control) {
            return invalid("this can't be the name of a folder");
        }
        let account = self.account(email)?;
        let coded = utf7::encode(name);
        self.with_session(&account, |session, store| {
            session.create(&coded)?;
            let folders = imap_client::folders(session)?;
            store.save_folders(&account.email, &folders)
        })
    }

    /// The whole of a mail, as it is at the server.
    pub fn raw(&mut self, id: i64) -> Result<Vec<u8>> {
        let (account, folder, _, uid) = self.located(id)?;
        self.with_session(&account, |session, _| {
            session.examine(&folder)?;
            let fetched = session.uid_fetch(uid.to_string(), "(UID BODY.PEEK[])")?;
            let raw = fetched.iter().find_map(|m| m.body().map(<[u8]>::to_vec));
            raw.ok_or_else(|| Error::Invalid("this message isn't at the server any more".into()))
        })
    }

    /// Fetches the rest of a mail of which only the beginning is here. False
    /// when there is nothing to fetch, or it is too large to fetch unasked.
    pub fn complete(&mut self, id: i64) -> Result<bool> {
        if !matches!(self.store.part_of(id)?, Some((true, size)) if size <= LARGEST_WHOLE) {
            return Ok(false);
        }
        let raw = self.raw(id)?;
        self.store.complete_message(id, &parse::parse(&raw))?;
        if let Some(pictures) = &self.pictures {
            pictures.keep_from(id, &raw);
        }
        Ok(true)
    }

    pub fn send(&mut self, email: &str, draft: &Draft) -> Result<SendOutcome> {
        let account = self.account(email)?;
        let mail = send::write(&account, draft, false)?;
        let credential = self.credential(&account)?;
        let tls = self.way(&account)?;
        send::hand_over(&account, &credential, &tls, &mail)?;
        // From here on the message is sent, so nothing may look like a failure.
        let copy = if account.server_files_sent {
            SentCopy::ByServer
        } else {
            keep_copy(&account, &credential, &tls, &mail).unwrap_or_else(SentCopy::Failed)
        };
        Ok(SendOutcome { id: mail.id, copy })
    }

    /// Puts a message into the Drafts folder, where a person can check and send it.
    pub fn save_draft(&mut self, email: &str, draft: &Draft) -> Result<String> {
        let account = self.account(email)?;
        let mail = send::write(&account, draft, true)?;
        let (mut session, _) = self.connect(&account)?;
        let folders = imap_client::folders(&mut session)?;
        let Some(drafts) = folders.into_iter().find(|f| f.role == Role::Drafts) else {
            return invalid("this mailbox has no Drafts folder");
        };
        session.append(&drafts.name, &mail.message.formatted()).flags([Flag::Draft, Flag::Seen]).finish()?;
        let _ = session.logout();
        Ok(drafts.display)
    }
}

fn keep_copy(account: &Account, credential: &Credential, tls: &Tls, mail: &send::Outgoing) -> Result<SentCopy> {
    let mut session = imap_client::connect(account, credential, tls)?;
    let folders = imap_client::folders(&mut session)?;
    let Some(sent) = folders.iter().find(|f| f.role == Role::Sent) else {
        return invalid("this mailbox has no Sent folder");
    };
    // Some servers we don't know keep a copy too. Two would be confusing.
    session.examine(&sent.name)?;
    let copy = if session.uid_search(format!("HEADER Message-ID \"{}\"", mail.id))?.is_empty() {
        session.append(&sent.name, &mail.message.formatted()).flag(Flag::Seen).finish()?;
        SentCopy::Saved
    } else {
        SentCopy::ByServer
    };
    let _ = session.logout();
    Ok(copy)
}

/// Mails in one folder, as (id, uid).
struct Place {
    id: i64,
    name: String,
    mails: Vec<(i64, u32)>,
}

impl Place {
    /// The uids as the server takes them, not too many in one line.
    fn sets(&self) -> impl Iterator<Item = String> {
        self.mails.chunks(200).map(|some| some.iter().map(|(_, uid)| uid.to_string()).collect::<Vec<_>>().join(","))
    }
}

enum Target {
    Role(Role),
    /// Account and server name.
    Folder(String, String),
}

impl Target {
    fn name(&self, session: &mut Session) -> Result<String> {
        let role = match self {
            Target::Folder(_, name) => return Ok(name.clone()),
            Target::Role(role) => *role,
        };
        let folders = imap_client::folders(session)?;
        let by_role = |role| folders.iter().find(|f| f.role == role).map(|f| f.name.clone());
        Ok(match role {
            // Gmail has no archive: mail that leaves the inbox is in "All Mail".
            Role::Archive => match by_role(Role::Archive).or_else(|| by_role(Role::All)) {
                Some(name) => name,
                None => {
                    session.create("Archive")?;
                    "Archive".into()
                }
            },
            _ => match by_role(role) {
                Some(name) => name,
                None => return invalid(format!("this mailbox has no {} folder", role.as_str())),
            },
        })
    }
}

/// The connection is gone, so a new one is worth a try.
fn lost(e: &imap::Error) -> bool {
    matches!(e, imap::Error::Io(_) | imap::Error::ConnectionLost | imap::Error::Bye(_))
}
