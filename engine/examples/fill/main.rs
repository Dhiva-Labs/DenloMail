//! Fills a mail folder with made-up mail, for looking at and measuring the
//! window:
//!
//! cargo run -p lightmail-engine --example fill -- [folder] [rich | count]
//!
//! `rich` (the default) starts the folder afresh with two accounts, designed
//! mail, conversations, files and pictures, all of it readable offline. A
//! number instead adds that many simple mails.

mod art;
mod rich;

use lightmail_core::imap_client::{Folder, Role};
use lightmail_core::parse::parse;
use lightmail_core::store::{Flags, Incoming, Store};
use lightmail_core::{Account, AuthKind, Security, Server};
use std::path::{Path, PathBuf};

fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

/// An account whose server is nowhere, so nothing is ever sent or fetched.
fn account(store: &mut Store, email: &str, name: &str) -> lightmail_core::Result<()> {
    let nowhere = Server::new("127.0.0.1", 1, Security::Plain);
    store.save_account(&Account {
        email: email.into(),
        name: name.into(),
        username: email.into(),
        imap: nowhere.clone(),
        smtp: nowhere,
        auth: AuthKind::Password,
        server_files_sent: false,
        way: Default::default(),
    })?;
    let folder = |name: &str, role| Folder { name: name.into(), display: name.into(), role };
    store.save_folders(
        email,
        &[
            folder("INBOX", Role::Inbox),
            folder("Sent", Role::Sent),
            folder("Drafts", Role::Drafts),
            folder("Archive", Role::Archive),
            folder("Junk", Role::Junk),
            folder("Trash", Role::Trash),
            folder("Receipts", Role::Other),
            folder("Travel", Role::Other),
            folder("Family", Role::Other),
        ],
    )
}

const PEOPLE: [(&str, &str); 8] = [
    ("Emma Hart", "The parcel is on its way"),
    ("Sam Reed", "See you tomorrow"),
    ("Nina Brandt", "Notes from this morning"),
    ("Chris Doyle", "Photos from the weekend"),
    ("Leo Marsh", "The package arrived"),
    ("Ada Winter", "Holiday plans"),
    ("Omar Vale", "The draft budget"),
    ("Ivy Lane", "A question about Friday"),
];

/// Many simple mails, for measuring.
fn many(folder: &Path, count: u32) -> lightmail_core::Result<()> {
    let mut store = Store::open(&folder.join("mail.db"))?;
    let email = "me@example.com";
    account(&mut store, email, "Me")?;
    let inbox = store.folders(email)?[0].id;
    let now = now();
    let mails: Vec<Incoming> = (0..count)
        .map(|i| {
            let (name, subject) = PEOPLE[i as usize % PEOPLE.len()];
            let number = i as usize / PEOPLE.len();
            let address = name.to_lowercase().replace(' ', ".");
            let text = "A few words to read and to search. ".repeat(1 + number % 40);
            let raw = format!(
                "From: \"{name}\" <{address}@example.com>\r\nTo: Me <{email}>\r\nSubject: {subject} ({number})\r\n\
                 Message-ID: <many-{i}@example.com>\r\n\r\n{text}\r\n"
            );
            let received = now - 300 - i64::from(i) * 5200;
            let seen = if i < 3 || i % 40 == 0 { 0 } else { Flags::SEEN };
            let starred = if i % 17 == 3 { Flags::FLAGGED } else { 0 };
            Incoming {
                uid: 1_000_000 + count - i,
                flags: Flags(seen | starred),
                size: raw.len() as u32,
                received,
                partial: false,
                content: parse(raw.as_bytes()),
            }
        })
        .collect();
    for batch in mails.chunks(500) {
        store.add_messages(inbox, batch)?;
    }
    println!("{count} mails are ready in {}", folder.display());
    Ok(())
}

fn main() -> lightmail_core::Result<()> {
    let mut arguments: Vec<String> = std::env::args().skip(1).collect();
    let count = arguments.last().and_then(|a| a.parse::<u32>().ok());
    if count.is_some() || arguments.last().is_some_and(|a| a == "rich") {
        arguments.pop();
    }
    let folder = arguments.first().map(PathBuf::from).unwrap_or_else(|| {
        let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
        home.join(".cache/lightmail-sample")
    });
    match count {
        Some(count) => many(&folder, count),
        None => rich::fill(&folder),
    }
}
