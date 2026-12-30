//! Bringing one folder in step with the server.

use crate::error::Result;
use crate::imap_client::Session;
use crate::parse::parse;
use crate::store::{Flags, FolderState, Incoming, Store};
use imap::types::{Fetch, Flag};
use std::collections::{BTreeSet, HashMap};

/// Messages up to this size are fetched whole.
const WHOLE: u32 = 1024 * 1024;
/// Of larger ones, this much from the beginning: headers, text, first parts.
const BEGINNING: u32 = 256 * 1024;
/// How much mail is held in memory at once.
const BATCH: u32 = 1024 * 1024;
const BATCH_COUNT: usize = 50;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Report {
    pub added: usize,
    pub changed: usize,
    pub removed: usize,
}

/// `newest` is how many messages to keep the first time a folder is seen.
/// After that, everything newer than the oldest kept one stays in step.
/// `arrived` is told the number and content of each new mail.
pub fn sync_folder(
    session: &mut Session,
    store: &mut Store,
    folder: &FolderState,
    newest: u32,
    mut arrived: impl FnMut(i64, &[u8]),
) -> Result<Report> {
    // Read-only, so that fetching can't mark anything as read.
    let state = session.examine(&folder.name)?;
    let validity = state.uid_validity.unwrap_or(0);
    let first = folder.first_uid.filter(|_| folder.uid_validity == Some(validity));

    let listing = "(UID FLAGS RFC822.SIZE)";
    let remote = match first {
        _ if state.exists == 0 => Vec::new(),
        Some(first) => list(&session.uid_fetch(format!("{first}:*"), listing)?, first),
        None => {
            let start = state.exists.saturating_sub(newest.max(1) - 1).max(1);
            list(&session.fetch(format!("{start}:*"), listing)?, 0)
        }
    };
    if first.is_none() {
        let first = remote.iter().map(|m| m.uid).min().or(state.uid_next).unwrap_or(1);
        store.restart_folder(folder.id, validity, first)?;
    }

    let mut known = store.known_messages(folder.id)?;
    let labelled = store.labels_in(folder.id)?;
    let mut behind: HashMap<String, Option<i64>> = HashMap::new();
    // Those of new mail wait until it is here.
    let (mut relabelled, mut to_label) = (Vec::new(), Vec::new());
    let mut report = Report::default();
    let (mut missing, mut changed) = (Vec::new(), Vec::new());
    for mail in remote {
        let mut labels = BTreeSet::new();
        for word in &mail.keywords {
            let label = match behind.get(word) {
                Some(label) => *label,
                None => *behind.entry(word.clone()).or_insert(store.label_behind(word)?),
            };
            labels.extend(label);
        }
        let new = !known.contains_key(&mail.uid);
        if labelled.get(&mail.uid).map_or(!labels.is_empty(), |before| *before != labels) {
            if new { &mut to_label } else { &mut relabelled }.push((mail.uid, labels));
        }
        match known.remove(&mail.uid) {
            None => missing.push(mail),
            Some(flags) if flags != mail.flags => changed.push((mail.uid, mail.flags)),
            Some(_) => {}
        }
    }
    let gone: Vec<u32> = known.into_keys().collect();
    store.update_messages(folder.id, &changed, &gone)?;
    for (uid, labels) in &relabelled {
        store.take_labels(folder.id, *uid, labels)?;
    }
    (report.changed, report.removed) = (changed.len().max(relabelled.len()), gone.len());

    // Newest first: what people look for is there after a second.
    missing.sort_by_key(|m| std::cmp::Reverse(m.uid));
    for batch in batches(&missing) {
        let fetched = fetch(session, batch)?;
        let incoming = incoming(batch, &fetched);
        let added = store.add_messages(folder.id, &incoming)?;
        for (uid, labels) in to_label.iter().filter(|(uid, _)| added.iter().any(|(new, _)| new == uid)) {
            store.take_labels(folder.id, *uid, labels)?;
        }
        // Of a mail that is only partly here, the last file is cut off.
        for mail in fetched.iter().filter(|_| !batch[0].is_large()) {
            let id = added.iter().find(|(uid, _)| Some(*uid) == mail.uid).map(|(_, id)| *id);
            if let Some((id, raw)) = id.zip(mail.body()) {
                arrived(id, raw);
            }
        }
        report.added += incoming.len();
    }
    Ok(report)
}

#[derive(Debug, Clone)]
struct Listed {
    uid: u32,
    size: u32,
    flags: Flags,
    /// Words that aren't part of the protocol.
    keywords: Vec<String>,
}

impl Listed {
    fn is_large(&self) -> bool {
        self.size > WHOLE
    }
}

/// "n:*" always returns the last message, even one older than n. Messages
/// marked as deleted are gone for people, even while the server still has them.
fn list(fetched: &imap::types::Fetches, first: u32) -> Vec<Listed> {
    fetched
        .iter()
        .filter(|m| !m.flags().contains(&Flag::Deleted))
        .filter_map(|m| Some(Listed { uid: m.uid?, size: m.size?, flags: flags(m), keywords: keywords(m) }))
        .filter(|m| m.uid >= first)
        .collect()
}

fn flags(mail: &Fetch) -> Flags {
    Flags(mail.flags().iter().fold(0, |all, flag| {
        all | match flag {
            Flag::Seen => Flags::SEEN,
            Flag::Flagged => Flags::FLAGGED,
            Flag::Answered => Flags::ANSWERED,
            _ => 0,
        }
    }))
}

fn keywords(mail: &Fetch) -> Vec<String> {
    let words = mail.flags().iter().filter_map(|f| if let Flag::Custom(word) = f { Some(word) } else { None });
    words.map(|word| word.to_string()).collect()
}

/// Groups messages so that no answer is much larger than `BATCH`. Large ones
/// need a different question, so they never share a batch with small ones.
fn batches(mails: &[Listed]) -> Vec<&[Listed]> {
    let mut out = Vec::new();
    let mut start = 0;
    let mut bytes = 0;
    for (i, mail) in mails.iter().enumerate() {
        let size = if mail.is_large() { BEGINNING } else { mail.size };
        let full = i - start >= BATCH_COUNT || bytes + size > BATCH;
        if i > start && (full || mail.is_large() != mails[start].is_large()) {
            out.push(&mails[start..i]);
            (start, bytes) = (i, 0);
        }
        bytes += size;
    }
    if start < mails.len() {
        out.push(&mails[start..]);
    }
    out
}

fn fetch(session: &mut Session, batch: &[Listed]) -> Result<imap::types::Fetches> {
    let part = if batch[0].is_large() { format!("<0.{BEGINNING}>") } else { String::new() };
    let uids = batch.iter().map(|m| m.uid.to_string()).collect::<Vec<_>>().join(",");
    Ok(session.uid_fetch(uids, format!("(UID INTERNALDATE BODY.PEEK[]{part})"))?)
}

fn incoming(batch: &[Listed], fetched: &imap::types::Fetches) -> Vec<Incoming> {
    let partial = batch[0].is_large();
    let listed: HashMap<u32, &Listed> = batch.iter().map(|m| (m.uid, m)).collect();
    fetched
        .iter()
        .filter_map(|m| {
            let uid = m.uid?;
            let listed = listed.get(&uid)?;
            Some(Incoming {
                uid,
                flags: listed.flags,
                size: listed.size,
                received: m.internal_date().map_or(0, |d| d.timestamp()),
                partial,
                content: parse(m.body()?),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn batches_stay_small_and_keep_every_message() {
        let mail = |(uid, size)| Listed { uid, size, flags: Flags(0), keywords: Vec::new() };
        let sizes = [900_000, 200_000, 100, 100, 5_000_000, 2_000_000, 100];
        let mails: Vec<Listed> = (1..).zip(sizes).map(mail).collect();
        let lengths: Vec<usize> = batches(&mails).iter().map(|b| b.len()).collect();
        assert_eq!(lengths, [1, 3, 2, 1]);
        let many: Vec<Listed> = (0..120).map(|i| mail((i, 10))).collect();
        assert_eq!(batches(&many).iter().map(|b| b.len()).collect::<Vec<_>>(), [50, 50, 20]);
        assert!(batches(&[]).is_empty());
    }
}
