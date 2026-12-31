//! Fetches logos and the pictures of designed mail, a few at a time, on threads
//! that end when there is nothing left to do.

use crate::{Event, Listener};
use denlomail_core::pictures::{Key, Pictures, WEEK};
use denlomail_core::proxy::Way;
use denlomail_core::remote::{self, Got};
use denlomail_core::store::Store;
use denlomail_core::{Result, Ways};
use std::collections::{HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};

const AT_ONCE: usize = 4;

#[derive(Default)]
struct Queue {
    waiting: VecDeque<(String, String)>,
    /// Waiting or being fetched, so nothing is fetched twice.
    asked: HashSet<String>,
    threads: usize,
}

#[derive(Clone)]
pub(crate) struct Web {
    queue: Arc<Mutex<Queue>>,
    mail: PathBuf,
    pictures: PathBuf,
    ways: Ways,
    tell: Listener,
    agents: Arc<remote::Agents>,
}

impl Web {
    pub(crate) fn new(mail: PathBuf, pictures: PathBuf, ways: Ways, tell: Listener) -> Self {
        Web { queue: Arc::default(), mail, pictures, ways, tell, agents: Arc::default() }
    }

    fn queue(&self) -> MutexGuard<'_, Queue> {
        self.queue.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub(crate) fn fetch(&self, key: String, account: String) {
        let mut queue = self.queue();
        if !queue.asked.insert(key.clone()) {
            return;
        }
        queue.waiting.push_back((key, account));
        if queue.threads < AT_ONCE {
            let web = self.clone();
            let started = std::thread::Builder::new().name("mail-picture".into()).spawn(move || web.run());
            queue.threads += usize::from(started.is_ok());
        }
    }

    fn run(&self) {
        let opened = Store::open(&self.mail).and_then(|store| Ok((store, Pictures::open(&self.pictures)?)));
        loop {
            let (key, account) = {
                let mut queue = self.queue();
                let Some(next) = queue.waiting.pop_front() else {
                    queue.threads -= 1;
                    if queue.threads == 0 {
                        // Nothing is held open while nobody needs it.
                        self.agents.clear();
                    }
                    return;
                };
                next
            };
            let picture = match &opened {
                Ok((store, pictures)) => self.one(store, pictures, &key, &account).unwrap_or_default(),
                Err(_) => None,
            };
            self.queue().asked.remove(&key);
            (self.tell)(Event::Picture { key, picture: picture.map(Arc::new) });
        }
    }

    fn one(&self, store: &Store, pictures: &Pictures, key: &str, account: &str) -> Result<Option<Vec<u8>>> {
        if let Some(kept) = pictures.get(key)? {
            return Ok(kept);
        }
        // The same way as the account's mail. If that can't be had, not at all.
        let account = store.account(account)?;
        // Without knowing whose mail it is, a proxy of one account could be
        // passed by, so then nothing is asked.
        let unsure = account.is_none() && store.accounts()?.iter().any(|a| matches!(a.way, Way::Own(_)));
        let route = self.ways.route(store, account.as_ref());
        let got = match (route, Key::parse(key)) {
            (Ok(None), _) if unsure => Got::Later,
            (Ok(route), Some(Key::Web(address))) => remote::fetch(address, route.as_ref(), &self.agents),
            (Ok(route), Some(Key::Logo(domain))) => remote::logo(domain, route.as_ref(), &self.agents),
            _ => Got::Later,
        };
        match got {
            Got::Picture(data) => {
                pictures.put(key, &data)?;
                return Ok(Some(data));
            }
            Got::None => pictures.put_none(key, WEEK)?,
            Got::Later => pictures.put_none(key, 60)?,
        }
        Ok(None)
    }
}
