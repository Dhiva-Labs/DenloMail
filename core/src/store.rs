//! The mail kept on this device, in one SQLite file, with a full-text index.

use crate::account::Account;
use crate::error::Result;
use crate::html;
use crate::imap_client::Folder;
use crate::labels;
use crate::parse::{Attachment, Parsed};
use crate::send;
use crate::tabs::{self, Tab};
use crate::threads;
use rusqlite::{Connection, OptionalExtension, Row, Transaction, params};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::Path;

pub use crate::parse::Tag;

/// The most attachments a line in a list names.
const MOST_ATTACHED: usize = 12;
/// The most mails of one conversation that are opened or counted.
const LONGEST_CONVERSATION: u32 = 100;

pub struct Store {
    pub(crate) db: Connection,
}

const SCHEMA: &str = "
CREATE TABLE settings (key TEXT PRIMARY KEY, value TEXT NOT NULL) WITHOUT ROWID;
CREATE TABLE accounts (
    id INTEGER PRIMARY KEY,
    email TEXT NOT NULL UNIQUE COLLATE NOCASE,
    config TEXT NOT NULL,
    -- What AI assistants may do here; see Access. Nothing, unless allowed.
    assistant INTEGER NOT NULL DEFAULT 0
);
-- What assistants did, so it can be looked up afterwards.
CREATE TABLE assistant_log (time INTEGER NOT NULL, action TEXT NOT NULL);
CREATE TABLE folders (
    id INTEGER PRIMARY KEY,
    account INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
    name TEXT NOT NULL,
    display TEXT NOT NULL,
    role TEXT NOT NULL,
    uid_validity INTEGER,
    -- The oldest message kept here. Everything from it on is in step.
    first_uid INTEGER,
    UNIQUE (account, name)
);
-- AUTOINCREMENT: a number is never given to a second message, so nothing can
-- act on the wrong one because it still holds an old number.
CREATE TABLE messages (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    folder INTEGER NOT NULL REFERENCES folders(id) ON DELETE CASCADE,
    uid INTEGER NOT NULL,
    message_id TEXT,
    subject TEXT NOT NULL,
    from_name TEXT NOT NULL,
    from_address TEXT NOT NULL,
    recipients TEXT NOT NULL,
    date INTEGER NOT NULL,
    size INTEGER NOT NULL,
    flags INTEGER NOT NULL,
    partial INTEGER NOT NULL,
    snippet TEXT NOT NULL,
    -- How many files are attached.
    files INTEGER NOT NULL DEFAULT 0,
    UNIQUE (folder, uid)
);
CREATE INDEX messages_by_date ON messages (date DESC);
-- Apart from the list, so scrolling never reads whole messages.
CREATE TABLE bodies (
    message INTEGER PRIMARY KEY REFERENCES messages(id) ON DELETE CASCADE,
    text TEXT NOT NULL,
    html TEXT,
    attachments TEXT NOT NULL
);
-- Only the index: the words themselves are in the tables above.
CREATE VIRTUAL TABLE search USING fts5(
    subject, people, body,
    content='', contentless_delete=1, tokenize='unicode61 remove_diacritics 2'
);
CREATE TRIGGER message_gone AFTER DELETE ON messages BEGIN
    DELETE FROM search WHERE rowid = old.id;
END;
PRAGMA user_version = 2;
";

/// What version 3 added, for new files and old ones alike: conversations and
/// what a list shows of a mail.
const THREADS: &str = "
ALTER TABLE messages ADD COLUMN account INTEGER NOT NULL DEFAULT 0;
-- Mails with the same key in one account are one conversation.
ALTER TABLE messages ADD COLUMN thread TEXT NOT NULL DEFAULT '';
-- The subject without \"Re:\" and the like.
ALTER TABLE messages ADD COLUMN topic TEXT NOT NULL DEFAULT '';
-- An answer that doesn't say what it answers, so only its subject can.
ALTER TABLE messages ADD COLUMN loose INTEGER NOT NULL DEFAULT 0;
ALTER TABLE messages ADD COLUMN tag INTEGER NOT NULL DEFAULT 0;
ALTER TABLE messages ADD COLUMN bulk INTEGER NOT NULL DEFAULT 0;
ALTER TABLE messages ADD COLUMN cover TEXT;
-- The first attachments, apart from the bodies, so lists stay quick.
ALTER TABLE messages ADD COLUMN attached TEXT NOT NULL DEFAULT '[]';
ALTER TABLE bodies ADD COLUMN headers TEXT;
CREATE INDEX messages_by_thread ON messages (thread, account, date);
CREATE INDEX messages_by_topic ON messages (topic, date) WHERE topic <> '';
-- Which conversation every id that a mail has or names belongs to.
CREATE TABLE links (
    account INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
    ref TEXT NOT NULL,
    thread TEXT NOT NULL,
    PRIMARY KEY (account, ref)
) WITHOUT ROWID;
CREATE INDEX links_by_thread ON links (account, thread);
";

/// What an older file lacks, by the version it brings the file to.
const UPGRADES: [(i64, &str); 1] = [(
    2,
    "ALTER TABLE messages ADD COLUMN files INTEGER NOT NULL DEFAULT 0;
     UPDATE messages SET files = (SELECT json_array_length(attachments) FROM bodies WHERE message = messages.id);",
)];

/// What AI assistants may do with an account.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub enum Access {
    #[default]
    Off,
    /// Search and read the mail stored here, and fetch new mail.
    Read,
    /// Also put drafts into the Drafts folder. A person has to send them.
    Draft,
}

impl Access {
    pub const ALL: [Access; 3] = [Access::Off, Access::Read, Access::Draft];

    pub fn as_str(self) -> &'static str {
        match self {
            Access::Off => "off",
            Access::Read => "read",
            Access::Draft => "draft",
        }
    }
}

/// On whose behalf mail is looked up.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Viewer {
    /// The person at the app, who sees everything.
    Person,
    /// An AI assistant, which only sees accounts opened to it.
    Assistant,
}

/// What the server says about a message besides its content.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Flags(pub u8);

impl Flags {
    pub const SEEN: u8 = 1;
    pub const FLAGGED: u8 = 2;
    pub const ANSWERED: u8 = 4;

    pub fn seen(self) -> bool {
        self.0 & Self::SEEN != 0
    }

    pub fn flagged(self) -> bool {
        self.0 & Self::FLAGGED != 0
    }

    pub fn with(self, flag: u8, on: bool) -> Self {
        Flags(if on { self.0 | flag } else { self.0 & !flag })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FolderState {
    pub id: i64,
    pub name: String,
    pub display: String,
    pub role: String,
    pub uid_validity: Option<u32>,
    pub first_uid: Option<u32>,
}

/// An attachment as a line in a list shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Attached {
    /// Its place in [`Message::attachments`].
    pub index: usize,
    pub name: String,
    pub kind: String,
    pub size: u64,
}

/// What a message says about itself that lists never need.
#[derive(Default, Serialize, Deserialize)]
struct Headers {
    to: Vec<(String, String)>,
    cc: Vec<(String, String)>,
    references: Vec<String>,
}

/// All mails of a conversation, oldest first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Conversation {
    /// The mail that was opened.
    pub id: i64,
    pub messages: Vec<Message>,
}

/// One line in a list of messages.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Summary {
    pub id: i64,
    pub account: String,
    pub folder: String,
    pub subject: String,
    pub from_name: String,
    pub from_address: String,
    pub date: i64,
    pub flags: Flags,
    pub snippet: String,
    /// How many files are attached.
    pub files: u32,
    pub recipients: String,
    /// The conversation's key.
    pub thread: String,
    /// Mails in the conversation; 1 when the list isn't grouped.
    pub count: u32,
    /// Who wrote in the conversation, newest first: names and addresses, at most 3.
    pub people: Vec<(String, String)>,
    /// The mails this line stands for in this list, newest first.
    pub mails: Vec<i64>,
    pub tag: Tag,
    pub bulk: bool,
    /// Where the first picture worth showing is: an address, or "cid:...".
    pub cover: Option<String>,
    /// The first attachments that are files.
    pub attached: Vec<Attached>,
    /// The labels of the mails this line stands for; see [`crate::labels`].
    pub labels: Vec<i64>,
}

/// Which messages to list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum List {
    /// All folders for this purpose: "inbox", "sent", "trash"...
    Role(String),
    Folder(i64),
    /// One tab of the inbox.
    Tab(Tab),
    /// Everything with this label, wherever it is.
    Label(i64),
    /// Everything with a star, wherever it is.
    Starred,
    Search(String),
}

/// Narrows a list down.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Only {
    #[default]
    All,
    Unread,
    Starred,
    WithFiles,
}

/// A folder with what is in it here.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FolderInfo {
    pub id: i64,
    pub account: String,
    pub display: String,
    pub role: String,
    pub unread: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Message {
    pub summary: Summary,
    pub message_id: Option<String>,
    pub text: String,
    pub html: Option<String>,
    pub attachments: Vec<Attachment>,
    /// The message was too large to fetch whole; only its beginning is here.
    pub partial: bool,
    pub to: Vec<(String, String)>,
    pub cc: Vec<(String, String)>,
    /// Ids of the mails before this one, oldest first.
    pub references: Vec<String>,
}

pub struct Incoming {
    pub uid: u32,
    pub flags: Flags,
    pub size: u32,
    /// When the server received it, for messages without a date.
    pub received: i64,
    pub partial: bool,
    pub content: Parsed,
}

/// Keeps a list to the account named fourth, when one is.
const ONE_ACCOUNT: &str = "AND (?4 IS NULL OR a.email = ?4)";

const SUMMARY: &str =
    "SELECT m.id, a.email, f.display, m.subject, m.from_name, m.from_address, m.date, m.flags, m.snippet,
    m.files, m.recipients, m.thread, m.tag, m.bulk, m.cover, m.attached, m.account
    FROM messages m CROSS JOIN folders f ON f.id = m.folder CROSS JOIN accounts a ON a.id = f.account
    WHERE a.assistant >= ?1 AND";

impl Store {
    pub fn open(path: &Path) -> Result<Self> {
        create_private(path)?;
        Self::prepare(Connection::open(path)?)
    }

    pub fn in_memory() -> Result<Self> {
        Self::prepare(Connection::open_in_memory()?)
    }

    fn prepare(db: Connection) -> Result<Self> {
        db.busy_timeout(std::time::Duration::from_secs(10))?;
        // At most 2 MB of the file is held in memory.
        db.execute_batch(
            "PRAGMA journal_mode = WAL; PRAGMA synchronous = NORMAL; PRAGMA foreign_keys = ON;
             PRAGMA cache_size = -2000;",
        )?;
        let version: i64 = db.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        if version < 3 {
            upgrade(&db, version)?;
        }
        if version < 4 {
            db.execute_batch(&format!("BEGIN; {} PRAGMA user_version = 4; COMMIT;", labels::TABLES))?;
        }
        if version < 5 {
            let change = db.unchecked_transaction()?;
            change.execute_batch(tabs::TABLES)?;
            tabs::sort_old_mail(&change)?;
            change.execute_batch("PRAGMA user_version = 5")?;
            change.commit()?;
        }
        Ok(Store { db })
    }

    pub fn setting(&self, key: &str) -> Result<Option<String>> {
        Ok(self.db.query_row("SELECT value FROM settings WHERE key = ?1", [key], |r| r.get(0)).optional()?)
    }

    pub fn delete_setting(&self, key: &str) -> Result<()> {
        self.db.execute("DELETE FROM settings WHERE key = ?1", [key])?;
        Ok(())
    }

    pub fn set_setting(&self, key: &str, value: &str) -> Result<()> {
        self.db.execute("INSERT OR REPLACE INTO settings VALUES (?1, ?2)", [key, value])?;
        Ok(())
    }

    pub fn save_account(&self, account: &Account) -> Result<()> {
        self.db.execute(
            "INSERT INTO accounts (email, config) VALUES (?1, ?2)
             ON CONFLICT (email) DO UPDATE SET config = excluded.config",
            params![account.email, serde_json::to_string(account)?],
        )?;
        Ok(())
    }

    pub fn accounts(&self) -> Result<Vec<Account>> {
        let mut query = self.db.prepare("SELECT config FROM accounts ORDER BY id")?;
        let configs = query.query_map([], |r| r.get::<_, String>(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(configs.iter().map(|c| serde_json::from_str(c)).collect::<serde_json::Result<_>>()?)
    }

    pub fn account(&self, email: &str) -> Result<Option<Account>> {
        let config: Option<String> = self
            .db
            .query_row("SELECT config FROM accounts WHERE email = ?1", [email.trim()], |r| r.get(0))
            .optional()?;
        Ok(config.map(|c| serde_json::from_str(&c)).transpose()?)
    }

    pub fn access(&self, email: &str) -> Result<Access> {
        let level: Option<i64> = self
            .db
            .query_row("SELECT assistant FROM accounts WHERE email = ?1", [email.trim()], |r| r.get(0))
            .optional()?;
        // An unknown level, from a newer version, opens nothing.
        Ok(level.and_then(|l| Access::ALL.into_iter().find(|a| *a as i64 == l)).unwrap_or_default())
    }

    pub fn set_access(&self, email: &str, access: Access) -> Result<bool> {
        let changed = self
            .db
            .execute("UPDATE accounts SET assistant = ?2 WHERE email = ?1", params![email.trim(), access as i64])?;
        Ok(changed > 0)
    }

    pub fn log_assistant(&self, action: &str) -> Result<()> {
        self.db.execute("INSERT INTO assistant_log VALUES (unixepoch(), ?1)", [action])?;
        self.db
            .execute("DELETE FROM assistant_log WHERE rowid <= (SELECT max(rowid) FROM assistant_log) - 2000", [])?;
        Ok(())
    }

    /// The latest actions of assistants, newest first, with their time.
    pub fn assistant_log(&self, count: u32) -> Result<Vec<(i64, String)>> {
        let mut query = self.db.prepare("SELECT time, action FROM assistant_log ORDER BY rowid DESC LIMIT ?1")?;
        let rows = query.query_map([count], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Removes the account and all of its mail from this device.
    /// Its place in the file is overwritten, so nothing of it can be read there.
    pub fn delete_account(&self, email: &str) -> Result<bool> {
        self.db.execute_batch("PRAGMA secure_delete = ON")?;
        let deleted = self.db.execute("DELETE FROM accounts WHERE email = ?1", [email.trim()]);
        // The index only notes what is gone, until it is written anew.
        let left: bool = self.db.query_row("SELECT EXISTS (SELECT 1 FROM messages)", [], |r| r.get(0))?;
        let anew = if left { "optimize" } else { "delete-all" };
        let indexed = self.db.execute("INSERT INTO search (search) VALUES (?1)", [anew]);
        self.db.execute_batch("PRAGMA secure_delete = OFF")?;
        indexed?;
        // Someone may be reading just now; then the next one clears the log.
        let _ = self.db.execute_batch("PRAGMA wal_checkpoint(TRUNCATE)");
        Ok(deleted? > 0)
    }

    /// Brings the folder list in step with the server's.
    pub fn save_folders(&mut self, email: &str, folders: &[Folder]) -> Result<()> {
        let change = self.db.transaction()?;
        let account: i64 = change.query_row("SELECT id FROM accounts WHERE email = ?1", [email], |r| r.get(0))?;
        for f in folders {
            change.execute(
                "INSERT INTO folders (account, name, display, role) VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT (account, name) DO UPDATE SET display = excluded.display, role = excluded.role",
                params![account, f.name, f.display, f.role.as_str()],
            )?;
        }
        let known: Vec<(i64, String)> = change
            .prepare("SELECT id, name FROM folders WHERE account = ?1")?
            .query_map([account], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        for (id, name) in known {
            if !folders.iter().any(|f| f.name == name) {
                change.execute("DELETE FROM folders WHERE id = ?1", [id])?;
            }
        }
        Ok(change.commit()?)
    }

    pub fn folders(&self, email: &str) -> Result<Vec<FolderState>> {
        let mut query = self.db.prepare(
            "SELECT f.id, f.name, f.display, f.role, f.uid_validity, f.first_uid
             FROM folders f JOIN accounts a ON a.id = f.account WHERE a.email = ?1
             ORDER BY f.role <> 'inbox', f.role = '', f.display COLLATE NOCASE",
        )?;
        let folders = query.query_map([email.trim()], |r| {
            Ok(FolderState {
                id: r.get(0)?,
                name: r.get(1)?,
                display: r.get(2)?,
                role: r.get(3)?,
                uid_validity: r.get(4)?,
                first_uid: r.get(5)?,
            })
        })?;
        Ok(folders.collect::<rusqlite::Result<_>>()?)
    }

    /// Empties a folder and starts it again, for a server that renumbered it.
    pub fn restart_folder(&mut self, folder: i64, uid_validity: u32, first_uid: u32) -> Result<()> {
        let change = self.db.transaction()?;
        change.execute("DELETE FROM messages WHERE folder = ?1", [folder])?;
        change.execute(
            "UPDATE folders SET uid_validity = ?2, first_uid = ?3 WHERE id = ?1",
            params![folder, uid_validity, first_uid],
        )?;
        Ok(change.commit()?)
    }

    pub fn known_messages(&self, folder: i64) -> Result<HashMap<u32, Flags>> {
        let mut query = self.db.prepare_cached("SELECT uid, flags FROM messages WHERE folder = ?1")?;
        let rows = query.query_map([folder], |r| Ok((r.get(0)?, Flags(r.get(1)?))))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Stores a batch as a whole, so an interrupted sync simply goes on later.
    /// Says under which numbers the new ones are kept: (uid, id).
    pub fn add_messages(&mut self, folder: i64, batch: &[Incoming]) -> Result<Vec<(u32, i64)>> {
        let change = self.db.transaction()?;
        let (account, email): (i64, String) = change.query_row(
            "SELECT a.id, a.email FROM folders f JOIN accounts a ON a.id = f.account WHERE f.id = ?1",
            [folder],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        let mut added = Vec::with_capacity(batch.len());
        for m in batch {
            let c = &m.content;
            let new = change
                .prepare_cached(
                    "INSERT OR IGNORE INTO messages
                     (folder, uid, message_id, subject, from_name, from_address, recipients, date, size, flags, partial,
                      account, snippet)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, '')",
                )?
                .execute(params![
                    folder,
                    m.uid,
                    c.message_id,
                    c.subject,
                    c.from_name,
                    c.from_address,
                    c.to,
                    c.date.unwrap_or(m.received),
                    m.size,
                    m.flags.0,
                    m.partial,
                    account
                ])?;
            if new == 0 {
                continue;
            }
            let id = change.last_insert_rowid();
            threads::join(&change, account, &email, id, c.date.unwrap_or(m.received), c)?;
            put_content(&change, id, c)?;
            tabs::place(&change, id, c)?;
            change
                .prepare_cached(
                    "INSERT OR IGNORE INTO labelled (message, label, here)
                     SELECT ?1, label, 1 FROM labelled_here WHERE account = ?2 AND message_id = ?3",
                )?
                .execute(params![id, account, c.message_id])?;
            added.push((m.uid, id));
        }
        change.commit()?;
        Ok(added)
    }

    /// Puts the whole of a mail where only its beginning was.
    pub fn complete_message(&mut self, id: i64, content: &Parsed) -> Result<()> {
        let change = self.db.transaction()?;
        let there = change.execute("UPDATE messages SET partial = 0 WHERE id = ?1", [id])?;
        if there > 0 {
            change.execute("DELETE FROM bodies WHERE message = ?1", [id])?;
            change.execute("DELETE FROM search WHERE rowid = ?1", [id])?;
            put_content(&change, id, content)?;
            tabs::place(&change, id, content)?;
        }
        Ok(change.commit()?)
    }

    /// Whether only the beginning of a mail is here, and how large all of it is.
    pub fn part_of(&self, id: i64) -> Result<Option<(bool, u32)>> {
        let found =
            self.db.query_row("SELECT partial, size FROM messages WHERE id = ?1", [id], |r| Ok((r.get(0)?, r.get(1)?)));
        Ok(found.optional()?)
    }

    /// Unread mail in the inbox of one account.
    pub fn unread_at(&self, email: &str) -> Result<u32> {
        Ok(self.db.query_row(
            "SELECT count(*) FROM messages m JOIN folders f ON f.id = m.folder JOIN accounts a ON a.id = f.account
             WHERE a.email = ?1 AND f.role = 'inbox' AND m.flags & 1 = 0",
            [email],
            |r| r.get(0),
        )?)
    }

    /// Account and server name of a folder.
    pub fn folder(&self, id: i64) -> Result<Option<(String, String)>> {
        let found = self.db.query_row(
            "SELECT a.email, f.name FROM folders f JOIN accounts a ON a.id = f.account WHERE f.id = ?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        );
        Ok(found.optional()?)
    }

    pub fn update_messages(&mut self, folder: i64, changed: &[(u32, Flags)], gone: &[u32]) -> Result<()> {
        let change = self.db.transaction()?;
        for (uid, flags) in changed {
            change
                .prepare_cached("UPDATE messages SET flags = ?3 WHERE folder = ?1 AND uid = ?2")?
                .execute(params![folder, uid, flags.0])?;
        }
        for uid in gone {
            change
                .prepare_cached("DELETE FROM messages WHERE folder = ?1 AND uid = ?2")?
                .execute(params![folder, uid])?;
        }
        Ok(change.commit()?)
    }

    /// Where a message is on the server: account, folder name, folder id, uid.
    pub fn locate(&self, id: i64) -> Result<Option<(String, String, i64, u32)>> {
        Ok(self
            .db
            .query_row(
                "SELECT a.email, f.name, f.id, m.uid FROM messages m
                 JOIN folders f ON f.id = m.folder JOIN accounts a ON a.id = f.account WHERE m.id = ?1",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .optional()?)
    }

    pub fn flags(&self, id: i64) -> Result<Flags> {
        let flags = self.db.query_row("SELECT flags FROM messages WHERE id = ?1", [id], |r| r.get(0)).optional()?;
        Ok(Flags(flags.unwrap_or(0)))
    }

    pub fn unread(&self) -> Result<u32> {
        Ok(self.db.query_row(
            "SELECT count(*) FROM messages m JOIN folders f ON f.id = m.folder WHERE f.role = 'inbox' AND m.flags & 1 = 0",
            [],
            |r| r.get(0),
        )?)
    }

    /// The newest messages with this role ("inbox", "sent") over all accounts.
    pub fn newest(&self, viewer: Viewer, role: &str, count: u32) -> Result<Vec<Summary>> {
        self.list(viewer, &List::Role(role.into()), Only::All, None, count)
    }

    /// Messages holding every word, newest first. The last word may be
    /// unfinished, so results can appear while someone is typing.
    pub fn search(&self, viewer: Viewer, words: &str, count: u32) -> Result<Vec<Summary>> {
        self.list(viewer, &List::Search(words.into()), Only::All, None, count)
    }

    /// The newest mails of a list; of one account only, if one is named.
    pub fn list(
        &self,
        viewer: Viewer,
        list: &List,
        only: Only,
        account: Option<&str>,
        count: u32,
    ) -> Result<Vec<Summary>> {
        let Some((which, value)) = which(list) else { return Ok(Vec::new()) };
        let (which, only) = (which.in_query("m", "f"), only.condition("m"));
        let mut query = self.db.prepare_cached(&format!(
            "{SUMMARY} {which} {only} {ONE_ACCOUNT} ORDER BY m.date DESC, m.id DESC LIMIT ?3"
        ))?;
        let rows = query.query_map(params![viewer as i64, value, count, account], |r| Ok(summary(r)?.0))?;
        let mut lines = rows.collect::<rusqlite::Result<Vec<_>>>()?;
        self.note_labels(lines.iter_mut())?;
        Ok(lines)
    }

    /// Fills in the labels of each line.
    fn note_labels<'a>(&self, lines: impl Iterator<Item = &'a mut Summary>) -> Result<()> {
        if !self.db.prepare_cached("SELECT 1 FROM labelled LIMIT 1")?.exists([])? {
            return Ok(());
        }
        for line in lines {
            for mail in &line.mails {
                line.labels.extend(self.labels_of(*mail)?);
            }
            line.labels.sort_unstable();
            line.labels.dedup();
        }
        Ok(())
    }

    /// Like [`Store::list`], with one line for each conversation: its newest
    /// mail in the list, unread or starred if any of its mails there is.
    pub fn conversations(
        &self,
        viewer: Viewer,
        list: &List,
        only: Only,
        account: Option<&str>,
        count: u32,
    ) -> Result<Vec<Summary>> {
        let Some((which, value)) = which(list) else { return Ok(Vec::new()) };
        let outer = which.in_query("m", "f");
        let inner = which.in_query("n", "g");
        let others = "SELECT 1 FROM messages n CROSS JOIN folders g ON g.id = n.folder
             WHERE n.thread = m.thread AND n.account = m.account";
        let narrowed = match only {
            Only::All => String::new(),
            only => format!("AND EXISTS ({others} AND {inner} {})", only.condition("n")),
        };
        let mut query = self.db.prepare_cached(&format!(
            "{SUMMARY} {outer} AND NOT EXISTS ({others} AND n.date >= m.date
                 AND (n.date > m.date OR n.id > m.id) AND {inner})
             {narrowed} {ONE_ACCOUNT} ORDER BY m.date DESC, m.id DESC LIMIT ?3"
        ))?;
        let rows = query.query_map(params![viewer as i64, value, count, account], summary)?;
        let mut lines = rows.collect::<rusqlite::Result<Vec<_>>>()?;
        let mut all = self.db.prepare_cached(&format!(
            "SELECT n.id, n.from_name, n.from_address, n.flags, g.role, n.message_id, ({inner})
             FROM messages n CROSS JOIN folders g ON g.id = n.folder
             WHERE n.thread = ?4 AND n.account = ?5 ORDER BY n.date DESC, n.id DESC LIMIT 500"
        ))?;
        for (line, account) in &mut lines {
            let mut rows = all.query(params![0, value, 0, line.thread, *account])?;
            gather(line, &mut rows)?;
        }
        self.note_labels(lines.iter_mut().map(|(line, _)| line))?;
        Ok(lines.into_iter().map(|(line, _)| line).collect())
    }

    /// The conversation of a mail, from every folder but Trash and Junk, unless
    /// the mail is there itself. A mail kept in two folders appears once.
    pub fn conversation(&self, viewer: Viewer, id: i64) -> Result<Option<Conversation>> {
        let found: Option<(String, i64, String)> = self
            .db
            .query_row(
                "SELECT m.thread, m.account, f.role FROM messages m JOIN folders f ON f.id = m.folder
                 JOIN accounts a ON a.id = m.account WHERE m.id = ?1 AND a.assistant >= ?2",
                params![id, viewer as i64],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?;
        let Some((thread, account, role)) = found else { return Ok(None) };
        // The newest of them, and in each mail the copy asked for, or the inbox's.
        let mut query = self.db.prepare_cached(
            "SELECT m.id, ifnull(m.message_id, '#' || m.id), m.date FROM messages m JOIN folders f ON f.id = m.folder
             WHERE m.thread = ?1 AND m.account = ?2 AND (f.role NOT IN ('trash', 'junk') OR f.role = ?3 OR m.id = ?4)
             ORDER BY m.id <> ?4, f.role <> 'inbox', m.partial",
        )?;
        let rows = query.query_map(params![thread, account, role, id], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?))
        })?;
        let mut seen = HashSet::new();
        let mut mails = Vec::new();
        for row in rows {
            let (mail, name, date) = row?;
            if seen.insert(name) {
                mails.push((date, mail));
            }
        }
        mails.sort_unstable();
        let start = mails.len().saturating_sub(LONGEST_CONVERSATION as usize);
        let from = mails.iter().position(|(_, m)| *m == id).map_or(start, |at| at.min(start));
        let mut messages = Vec::new();
        for (_, mail) in mails.into_iter().skip(from).take(LONGEST_CONVERSATION as usize) {
            messages.extend(self.message(viewer, mail)?);
        }
        Ok(Some(Conversation { id, messages }))
    }

    /// Every folder of every account, with its unread mail counted.
    pub fn overview(&self) -> Result<Vec<FolderInfo>> {
        let mut query = self.db.prepare_cached(
            "SELECT f.id, a.email, f.display, f.role,
                    (SELECT count(*) FROM messages m WHERE m.folder = f.id AND m.flags & 1 = 0)
             FROM folders f JOIN accounts a ON a.id = f.account ORDER BY a.id, f.display COLLATE NOCASE",
        )?;
        let rows = query.query_map([], |r| {
            Ok(FolderInfo { id: r.get(0)?, account: r.get(1)?, display: r.get(2)?, role: r.get(3)?, unread: r.get(4)? })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// People whose name or address begins like this, most frequent first.
    pub fn people(&self, beginning: &str, count: u32) -> Result<Vec<(String, String)>> {
        let beginning = beginning.trim();
        if beginning.is_empty() {
            return Ok(Vec::new());
        }
        let escaped = beginning.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_");
        let mut query = self.db.prepare_cached(
            "SELECT max(from_name), from_address FROM messages
             WHERE from_address LIKE ?1 ESCAPE '\\' OR from_name LIKE ?1 ESCAPE '\\' OR from_name LIKE '% ' || ?1 ESCAPE '\\'
             GROUP BY lower(from_address) ORDER BY count(*) DESC LIMIT ?2",
        )?;
        let rows = query.query_map(params![format!("{escaped}%"), count], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn message(&self, viewer: Viewer, id: i64) -> Result<Option<Message>> {
        let found = self.db.query_row(&format!("{SUMMARY} m.id = ?2"), params![viewer as i64, id], summary);
        let Some((mut summary, _)) = found.optional()? else { return Ok(None) };
        summary.labels = self.labels_of(id)?;
        let (message_id, partial, text, html, attachments, headers): (_, _, _, _, String, Option<String>) =
            self.db.query_row(
                "SELECT m.message_id, m.partial, b.text, b.html, b.attachments, b.headers
                 FROM messages m JOIN bodies b ON b.message = m.id WHERE m.id = ?1",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)),
            )?;
        let attachments = serde_json::from_str(&attachments)?;
        // Mail stored by an older version only has the list as one line.
        let headers = match headers {
            Some(headers) => serde_json::from_str(&headers)?,
            None => Headers { to: send::named(&summary.recipients), ..Default::default() },
        };
        let Headers { to, cc, references } = headers;
        Ok(Some(Message { summary, message_id, text, html, attachments, partial, to, cc, references }))
    }
}

/// Creates what an empty file lacks, or what an older one does.
fn upgrade(db: &Connection, version: i64) -> Result<()> {
    let change = db.unchecked_transaction()?;
    if version == 0 {
        change.execute_batch(SCHEMA)?;
    }
    for (to, sql) in UPGRADES.iter().filter(|(to, _)| version > 0 && *to > version) {
        change.execute_batch(&format!("{sql} PRAGMA user_version = {to};"))?;
    }
    change.execute_batch(THREADS)?;
    change.execute_batch(
        "UPDATE messages SET account = (SELECT account FROM folders WHERE id = messages.folder),
             thread = ifnull(nullif(message_id, ''), '#' || id);
         INSERT OR IGNORE INTO links SELECT account, thread, thread FROM messages;",
    )?;
    describe_old_mail(&change)?;
    // Small pictures and more can only be made from the whole mail, so the next
    // sync fetches it again. Until then the old one stays.
    change.execute_batch("UPDATE folders SET uid_validity = NULL; PRAGMA user_version = 3;")?;
    Ok(change.commit()?)
}

/// Works out for stored mail what is now noted while storing it.
fn describe_old_mail(change: &Transaction) -> Result<()> {
    let mut query = change
        .prepare("SELECT m.id, m.subject, b.html, b.attachments FROM messages m JOIN bodies b ON b.message = m.id")?;
    let mut rows = query.query([])?;
    let mut update = change
        .prepare("UPDATE messages SET topic = ?2, loose = ?3, tag = ?4, cover = ?5, attached = ?6 WHERE id = ?1")?;
    while let Some(r) = rows.next()? {
        let (id, subject, page): (i64, String, Option<String>) = (r.get(0)?, r.get(1)?, r.get(2)?);
        let attachments: String = r.get(3)?;
        let attachments: Vec<Attachment> = serde_json::from_str(&attachments).unwrap_or_default();
        let (topic, answer) = threads::topic(&subject);
        let looked = page.as_deref().map(html::look).unwrap_or_default();
        let attached = serde_json::to_string(&attached(&attachments))?;
        update.execute(params![id, topic, answer, tag_number(looked.tag), looked.cover, attached])?;
    }
    Ok(())
}

/// The body, the search words and what lists show of a new mail.
fn put_content(change: &Transaction, id: i64, c: &Parsed) -> Result<()> {
    let files = c.attachments.iter().filter(|a| !a.inline).count() as i64;
    change
        .prepare_cached(
            "UPDATE messages SET snippet = ?2, files = ?3, tag = ?4, bulk = ?5, cover = ?6, attached = ?7 WHERE id = ?1",
        )?
        .execute(params![
            id,
            c.snippet,
            files,
            tag_number(c.tag),
            c.bulk,
            c.cover,
            serde_json::to_string(&attached(&c.attachments))?
        ])?;
    let headers = Headers { to: c.to_list.clone(), cc: c.cc_list.clone(), references: c.references.clone() };
    change
        .prepare_cached("INSERT INTO bodies (message, text, html, attachments, headers) VALUES (?1, ?2, ?3, ?4, ?5)")?
        .execute(params![
            id,
            c.text,
            c.html,
            serde_json::to_string(&c.attachments)?,
            // Without any, the line of recipients is still there to read.
            (!c.to_list.is_empty() || !c.cc_list.is_empty() || !c.references.is_empty())
                .then(|| serde_json::to_string(&headers))
                .transpose()?
        ])?;
    let mut people = format!("{} {} {}", c.from_name, c.from_address, c.to);
    for a in &c.attachments {
        people.push(' ');
        people.push_str(&a.name);
    }
    change
        .prepare_cached("INSERT INTO search (rowid, subject, people, body) VALUES (?1, ?2, ?3, ?4)")?
        .execute(params![id, c.subject, people, c.text])?;
    Ok(())
}

fn attached(attachments: &[Attachment]) -> Vec<Attached> {
    let files = attachments.iter().enumerate().filter(|(_, a)| !a.inline).take(MOST_ATTACHED);
    files.map(|(index, a)| Attached { index, name: a.name.clone(), kind: a.kind.clone(), size: a.size }).collect()
}

fn tag_number(tag: Tag) -> u8 {
    match tag {
        Tag::None => 0,
        Tag::Receipt => 1,
        Tag::Ticket => 2,
        Tag::Newsletter => 3,
    }
}

pub(crate) fn tag_from(number: u8) -> Tag {
    match number {
        1 => Tag::Receipt,
        2 => Tag::Ticket,
        3 => Tag::Newsletter,
        _ => Tag::None,
    }
}

/// Fills in what a line says about its whole conversation.
fn gather(line: &mut Summary, rows: &mut rusqlite::Rows) -> Result<()> {
    let mut seen = HashSet::new();
    line.people.clear();
    line.mails.clear();
    while let Some(r) = rows.next()? {
        let (id, flags, role): (i64, Flags, String) = (r.get(0)?, Flags(r.get(3)?), r.get(4)?);
        let listed: bool = r.get(6)?;
        if listed {
            line.mails.push(id);
            if !flags.seen() {
                line.flags = line.flags.with(Flags::SEEN, false);
            }
            if flags.flagged() {
                line.flags = line.flags.with(Flags::FLAGGED, true);
            }
        }
        if role == "trash" || role == "junk" {
            continue;
        }
        let message_id: Option<String> = r.get(5)?;
        seen.insert(message_id.unwrap_or_else(|| format!("#{id}")));
        let (name, address): (String, String) = (r.get(1)?, r.get(2)?);
        if line.people.len() < 3 && !line.people.iter().any(|(_, a)| a.eq_ignore_ascii_case(&address)) {
            line.people.push((name, address));
        }
    }
    line.count = (seen.len() as u32).max(1);
    if line.people.is_empty() {
        line.people.push((line.from_name.clone(), line.from_address.clone()));
    }
    Ok(())
}

/// The condition that a mail is in a list, for any names of the two tables.
struct Which(&'static str);

impl Which {
    fn in_query(&self, message: &str, folder: &str) -> String {
        self.0.replace("{m}", message).replace("{f}", folder)
    }
}

fn which(list: &List) -> Option<(Which, rusqlite::types::Value)> {
    Some(match list {
        List::Role(role) => (Which("{f}.role = ?2"), role.clone().into()),
        List::Folder(id) => (Which("{m}.folder = ?2"), (*id).into()),
        List::Tab(tab) => (Which("{f}.role = 'inbox' AND {m}.tab = ?2"), i64::from(tab.number()).into()),
        List::Label(id) => (
            Which("{m}.id IN (SELECT message FROM labelled WHERE label = ?2) AND {f}.role NOT IN ('trash', 'junk')"),
            (*id).into(),
        ),
        List::Starred => (Which("{m}.flags & 2 AND {f}.role NOT IN (?2, 'junk')"), "trash".to_owned().into()),
        List::Search(words) => {
            let question = search_question(words)?;
            (Which("{m}.id IN (SELECT rowid FROM search WHERE search MATCH ?2)"), question.into())
        }
    })
}

impl Only {
    fn condition(self, message: &str) -> String {
        match self {
            Only::All => String::new(),
            Only::Unread => format!("AND {message}.flags & 1 = 0"),
            Only::Starred => format!("AND {message}.flags & 2"),
            Only::WithFiles => format!("AND {message}.files > 0"),
        }
    }
}

/// A line for one mail alone, and the number of its account.
fn summary(r: &Row) -> rusqlite::Result<(Summary, i64)> {
    let attached: String = r.get(15)?;
    let summary = Summary {
        id: r.get(0)?,
        account: r.get(1)?,
        folder: r.get(2)?,
        subject: r.get(3)?,
        from_name: r.get(4)?,
        from_address: r.get(5)?,
        date: r.get(6)?,
        flags: Flags(r.get(7)?),
        snippet: r.get(8)?,
        files: r.get(9)?,
        recipients: r.get(10)?,
        thread: r.get(11)?,
        tag: tag_from(r.get(12)?),
        bulk: r.get(13)?,
        cover: r.get(14)?,
        attached: serde_json::from_str(&attached).unwrap_or_default(),
        count: 1,
        people: vec![(r.get(4)?, r.get(5)?)],
        mails: vec![r.get(0)?],
        labels: Vec::new(),
    };
    Ok((summary, r.get(16)?))
}

/// Every word is quoted, so nothing a person types is read as a search command.
fn search_question(words: &str) -> Option<String> {
    let words: Vec<String> = words
        .split_whitespace()
        .filter(|w| w.chars().any(char::is_alphanumeric))
        .map(|w| format!("\"{}\"", w.replace('"', "\"\"")))
        .collect();
    (!words.is_empty()).then(|| words.join(" ") + "*")
}

/// Creates the file so that only this user can read it, before SQLite does.
pub(crate) fn create_private(path: &Path) -> Result<()> {
    if let Some(folder) = path.parent() {
        let mut builder = std::fs::DirBuilder::new();
        builder.recursive(true);
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
        builder.create(folder)?;
    }
    let mut options = std::fs::OpenOptions::new();
    options.append(true).create(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::account::{AuthKind, Security, Server};
    use crate::imap_client::Role;

    fn account() -> Account {
        Account {
            email: "me@example.com".into(),
            name: String::new(),
            username: "me".into(),
            imap: Server::new("localhost", 1, Security::Plain),
            smtp: Server::new("localhost", 1, Security::Plain),
            auth: AuthKind::Password,
            server_files_sent: false,
            way: Default::default(),
        }
    }

    fn store() -> (Store, i64) {
        let mut store = Store::in_memory().unwrap();
        store.save_account(&account()).unwrap();
        let inbox = Folder { name: "INBOX".into(), display: "INBOX".into(), role: Role::Inbox };
        store.save_folders("me@example.com", &[inbox]).unwrap();
        let folder = store.folders("ME@example.com").unwrap()[0].id;
        (store, folder)
    }

    fn mail(uid: u32, subject: &str, text: &str) -> Incoming {
        let content =
            Parsed { subject: subject.into(), text: text.into(), date: Some(uid.into()), ..Default::default() };
        Incoming { uid, flags: Flags(0), size: 1, received: 0, partial: false, content }
    }

    fn found(store: &Store, words: &str) -> Vec<String> {
        store.search(Viewer::Person, words, 10).unwrap().into_iter().map(|s| s.subject).collect()
    }

    #[test]
    fn every_mail_has_its_tab() {
        let (mut store, folder) = store();
        let from = |uid: u32, address: &str, subject: &str, tab: Tab| {
            let mut mail = mail(uid, subject, "");
            mail.content.from_address = address.into();
            (mail.content.tab, mail.content.bulk) = (tab, tab != Tab::Primary);
            mail
        };
        let shop = |uid| from(uid, "shop@example.com", "Winter linen", Tab::Promotions);
        let added = store.add_messages(folder, &[from(1, "ada@example.com", "Hi", Tab::Primary), shop(2)]).unwrap();
        let in_tab = |store: &Store, tab| -> Vec<i64> {
            let lines = store.conversations(Viewer::Person, &List::Tab(tab), Only::All, None, 9).unwrap();
            lines.iter().map(|l| l.id).collect()
        };
        assert_eq!(
            (in_tab(&store, Tab::Primary), in_tab(&store, Tab::Promotions)),
            (vec![added[0].1], vec![added[1].1])
        );
        // What a person says holds for the mail that is here and for what comes.
        store.put_in_tab(&[added[1].1], Tab::Updates, true).unwrap();
        let later = store.add_messages(folder, &[shop(3)]).unwrap();
        assert_eq!(in_tab(&store, Tab::Updates), [later[0].1, added[1].1]);
        store.put_in_tab(&[later[0].1], Tab::Forums, false).unwrap();
        assert_eq!((in_tab(&store, Tab::Forums), in_tab(&store, Tab::Updates)), (vec![later[0].1], vec![added[1].1]));
        let news = store.tab_news(4).unwrap();
        let of = |tab| news.iter().find(|n| n.tab == tab).map(|n| (n.unread, n.new, n.from.join(", ")));
        assert_eq!(of(Tab::Updates), Some((1, 1, "shop@example.com".into())));
        assert_eq!(of(Tab::Social), None);
        store.saw_tab(Tab::Updates, 3).unwrap();
        assert_eq!(
            store.tab_news(4).unwrap().iter().find(|n| n.tab == Tab::Updates).map(|n| (n.unread, n.new)),
            Some((1, 0))
        );
    }

    #[test]
    fn an_answer_stays_with_the_people() {
        let (mut store, folder) = store();
        let mut question = mail(1, "The review", "");
        question.content.message_id = Some("one@example.com".into());
        question.content.from_address = "ada@example.com".into();
        let mut answer = mail(2, "Re: The review", "");
        answer.content.references = vec!["one@example.com".into()];
        answer.content.from_address = "no-reply@calendar.example".into();
        (answer.content.tab, answer.content.bulk) = (Tab::Updates, true);
        store.add_messages(folder, &[question, answer]).unwrap();
        let lines = store.conversations(Viewer::Person, &List::Tab(Tab::Primary), Only::All, None, 9).unwrap();
        assert_eq!(lines.iter().map(|l| l.count).collect::<Vec<_>>(), [2]);
    }

    #[test]
    fn labels_stay_in_step_and_outlast_a_move() {
        let (mut store, folder) = store();
        let mut one = mail(1, "One", "a");
        one.content.message_id = Some("one@example.com".into());
        let added = store.add_messages(folder, &[one, mail(2, "Two", "b")]).unwrap();
        let (first, second) = (added[0].1, added[1].1);
        let work = store.label_behind("$label2").unwrap().unwrap();
        assert_eq!(store.add_label("work", Some(3)).unwrap(), work, "the same label for this app and others");
        assert_eq!(store.label_behind("$Forwarded").unwrap(), None);
        let home = store.add_label("Home", Some(3)).unwrap();
        // What the server says replaces what was here.
        store.take_labels(folder, 1, &[work, home].into()).unwrap();
        store.take_labels(folder, 1, &[home].into()).unwrap();
        store.take_labels(folder, 9, &[home].into()).unwrap();
        assert_eq!(store.labels_of(first).unwrap(), [home]);
        assert_eq!(store.labels_in(folder).unwrap(), HashMap::from([(1, [home].into())]));
        for lines in [Store::list, Store::conversations] {
            let of = |list| lines(&store, Viewer::Person, &list, Only::All, None, 9).unwrap();
            let found: Vec<_> = of(List::Label(home)).into_iter().map(|l| (l.subject, l.labels)).collect();
            assert_eq!(found, [("One".to_owned(), vec![home])]);
            assert_eq!(of(List::Folder(folder)).iter().map(|l| l.labels.len()).sum::<usize>(), 1);
        }
        let counts: Vec<_> = store.labels().unwrap().into_iter().map(|l| (l.name, l.colour, l.unread)).collect();
        assert_eq!(counts[0], ("Home".to_owned(), 3, 1));
        assert_eq!((counts[1].0.as_str(), counts[1].2), ("Work", 0));
        // One that only this device knows survives a sync, and moving the mail.
        store.put_label(&[first, second], work, true).unwrap();
        store.keep_label_here(&[first, second], work).unwrap();
        store.take_labels(folder, 1, &[].into()).unwrap();
        assert_eq!(store.labels_of(first).unwrap(), [work]);
        store.update_messages(folder, &[], &[1]).unwrap();
        let mut again = mail(5, "One", "a");
        again.content.message_id = Some("one@example.com".into());
        let moved = store.add_messages(folder, &[again]).unwrap()[0].1;
        assert_eq!(store.labels_of(moved).unwrap(), [work]);
        store.put_label(&[moved], work, false).unwrap();
        assert!(store.labels_of(moved).unwrap().is_empty());
        store.drop_label(work).unwrap();
        assert!(store.labels_of(second).unwrap().is_empty() && store.labels().unwrap().len() == 1);
    }

    #[test]
    fn an_account_that_was_removed_leaves_nothing_in_the_file() {
        let folder = std::env::temp_dir().join(format!("denlomail-gone-{}", std::process::id()));
        let mut store = Store::open(&folder.join("mail.db")).unwrap();
        let there = |word: &str| {
            let files = ["mail.db", "mail.db-wal"].map(|name| std::fs::read(folder.join(name)).unwrap_or_default());
            files.iter().any(|file| file.windows(word.len()).any(|w| w.eq_ignore_ascii_case(word.as_bytes())))
        };
        for (email, words) in [("me@example.com", "Zebrafinch quokka"), ("you@example.com", "Marmoset")] {
            store.save_account(&Account { email: email.into(), ..account() }).unwrap();
            let inbox = Folder { name: "INBOX".into(), display: "INBOX".into(), role: Role::Inbox };
            store.save_folders(email, &[inbox]).unwrap();
            let inbox = store.folders(email).unwrap()[0].id;
            store.add_messages(inbox, &[mail(1, words, &format!("the text of {words}"))]).unwrap();
        }
        assert!(there("quokka") && there("marmoset"));
        assert!(store.delete_account("me@example.com").unwrap());
        assert!(!there("quokka") && !there("zebrafinch") && !there("me@example.com"));
        assert_eq!(found(&store, "marmoset"), ["Marmoset"]);
        assert!(store.delete_account("you@example.com").unwrap());
        assert!(!there("marmoset") && !there("you@example.com"));
        drop(store);
        let _ = std::fs::remove_dir_all(folder);
    }

    #[test]
    fn searches_words_beginnings_and_accents() {
        let (mut store, folder) = store();
        let mails = [
            mail(1, "Rechnung", "für Entwürfe"),
            mail(2, "Order 2041", "the parcel left the warehouse"),
            mail(3, "Ταξίδι", "αύριο"),
        ];
        store.add_messages(folder, &mails).unwrap();
        assert_eq!(found(&store, "entwurfe"), ["Rechnung"]);
        assert_eq!(found(&store, "parcel ware"), ["Order 2041"]);
        assert_eq!(found(&store, "parcel berlin"), [""; 0]);
        assert_eq!(found(&store, "ταξί"), ["Ταξίδι"]);
    }

    #[test]
    fn anything_can_be_typed_into_search() {
        let (mut store, folder) = store();
        store.add_messages(folder, &[mail(1, "a", "AND")]).unwrap();
        for words in ["", "  ", "\"", "*", "a OR", "NOT", "subject:", "(", "a\"b", "-x", "^", "{a b}: c", "\0"] {
            store.search(Viewer::Person, words, 10).unwrap();
        }
        assert_eq!(found(&store, "AND"), ["a"]);
    }

    #[test]
    fn deleted_mail_leaves_the_index_too() {
        let (mut store, folder) = store();
        store.add_messages(folder, &[mail(1, "one", "word"), mail(2, "two", "word")]).unwrap();
        store.update_messages(folder, &[(2, Flags(Flags::SEEN))], &[1]).unwrap();
        assert_eq!(found(&store, "word"), ["two"]);
        assert!(store.newest(Viewer::Person, "inbox", 5).unwrap()[0].flags.seen());
        assert!(store.delete_account("me@example.com").unwrap());
        for table in ["messages", "bodies", "folders", "search"] {
            let left: i64 = store.db.query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get(0)).unwrap();
            assert_eq!(left, 0, "{table}");
        }
    }

    #[test]
    fn assistants_see_nothing_until_allowed() {
        let (mut store, folder) = store();
        store.add_messages(folder, &[mail(1, "one", "word")]).unwrap();
        let id = store.newest(Viewer::Person, "inbox", 1).unwrap()[0].id;
        let visible = |store: &Store| {
            let who = Viewer::Assistant;
            let seen = [
                store.newest(who, "inbox", 5).unwrap().len(),
                store.search(who, "word", 5).unwrap().len(),
                store.message(who, id).unwrap().iter().count(),
            ];
            assert!(seen.iter().all(|n| *n == seen[0]), "{seen:?}");
            seen[0] == 1
        };
        assert_eq!(store.access("me@example.com").unwrap(), Access::Off);
        assert!(!visible(&store));
        for (access, sees) in [(Access::Read, true), (Access::Draft, true), (Access::Off, false)] {
            assert!(store.set_access("Me@Example.com", access).unwrap());
            assert_eq!(store.access("me@example.com").unwrap(), access);
            assert_eq!(visible(&store), sees);
        }
        // Setting the account up again must not open or close it.
        store.set_access("me@example.com", Access::Read).unwrap();
        let account = store.account("me@example.com").unwrap().unwrap();
        store.save_account(&account).unwrap();
        assert_eq!(store.access("me@example.com").unwrap(), Access::Read);
        assert!(!store.set_access("you@example.com", Access::Read).unwrap());
    }

    #[test]
    fn lists_narrow_down() {
        let (mut store, folder) = store();
        let mut with_file = mail(3, "three", "word");
        let file = Attachment { name: "a".into(), kind: "text/plain".into(), size: 1, ..Default::default() };
        with_file.content.attachments = vec![file];
        let starred = Incoming { flags: Flags(Flags::FLAGGED | Flags::SEEN), ..mail(2, "two", "word") };
        store.add_messages(folder, &[mail(1, "one", "word"), starred, with_file]).unwrap();
        let list = |list: &List, only| -> Vec<String> {
            store.list(Viewer::Person, list, only, None, 9).unwrap().into_iter().map(|m| m.subject).collect()
        };
        let inbox = List::Role("inbox".into());
        assert_eq!(list(&inbox, Only::All), ["three", "two", "one"]);
        assert_eq!(list(&inbox, Only::Unread), ["three", "one"]);
        assert_eq!(list(&List::Folder(folder), Only::WithFiles), ["three"]);
        assert_eq!(list(&List::Starred, Only::All), ["two"]);
        assert_eq!(list(&List::Search("word".into()), Only::Starred), ["two"]);
        assert_eq!(list(&List::Role("trash".into()), Only::All), [""; 0]);
        assert_eq!(store.overview().unwrap()[0].unread, 2);
    }

    #[test]
    fn suggests_people() {
        let (mut store, folder) = store();
        let from = |uid, name: &str, address: &str| {
            let mut mail = mail(uid, "s", "t");
            (mail.content.from_name, mail.content.from_address) = (name.into(), address.into());
            mail
        };
        let mails = [
            from(1, "Emma Stone", "emma@example.com"),
            from(2, "", "Emma@example.com"),
            from(3, "Sam", "s_m@example.com"),
        ];
        store.add_messages(folder, &mails).unwrap();
        let people = |words: &str| store.people(words, 5).unwrap();
        assert_eq!(people("em").len(), 1);
        assert_eq!(people("em")[0].0, "Emma Stone");
        assert_eq!(people("sto")[0].0, "Emma Stone");
        assert_eq!(people("s_")[0].0, "Sam");
        assert!(people("%").is_empty() && people(" ").is_empty() && people("_").is_empty());
    }

    /// A mail of a conversation: "name" answering `after`, sent on day `uid`.
    fn part(uid: u32, subject: &str, name: &str, after: &[&str]) -> Incoming {
        let mut mail = mail(uid, subject, "text");
        let c = &mut mail.content;
        c.date = Some(i64::from(uid) * 86_400);
        c.message_id = Some(name.into());
        c.references = after.iter().map(|r| (*r).to_owned()).collect();
        c.in_reply_to = c.references.last().cloned();
        (c.from_name, c.from_address) = (name.into(), format!("{name}@example.com"));
        c.to_list = vec![(String::new(), "me@example.com".into())];
        c.to = "me@example.com".into();
        mail
    }

    fn lines(store: &Store, only: Only) -> Vec<(String, u32, bool)> {
        let list = store.conversations(Viewer::Person, &List::Role("inbox".into()), only, None, 99).unwrap();
        list.into_iter().map(|l| (l.subject, l.count, l.flags.seen())).collect()
    }

    fn line(subject: &str, count: u32, seen: bool) -> (String, u32, bool) {
        (subject.into(), count, seen)
    }

    #[test]
    fn answers_that_arrive_first_end_up_together() {
        let (mut store, inbox) = store();
        let add = |store: &mut Store, mail| {
            store.add_messages(inbox, &[mail]).unwrap();
        };
        // Newest first, as a sync brings them. The last two only know their
        // parent, so there are two groups until it arrives.
        add(&mut store, part(4, "Re: Lake", "d", &["b"]));
        add(&mut store, part(3, "Re: Lake", "c", &["x"]));
        assert_eq!(lines(&store, Only::All).len(), 2);
        add(&mut store, part(2, "Re: Lake", "b", &["x", "a"]));
        assert_eq!(lines(&store, Only::All), [line("Re: Lake", 3, false)]);
        add(&mut store, part(1, "Lake", "a", &[]));
        assert_eq!(lines(&store, Only::All), [line("Re: Lake", 4, false)]);
        let found = &store.conversations(Viewer::Person, &List::Role("inbox".into()), Only::All, None, 9).unwrap()[0];
        assert_eq!(found.people.iter().map(|p| p.0.as_str()).collect::<Vec<_>>(), ["d", "c", "b"]);
        assert_eq!(found.mails.len(), 4);
    }

    #[test]
    fn a_subject_only_joins_answers_that_name_nothing() {
        let (mut store, inbox) = store();
        let from_sam = |uid, subject: &str, name: &str| {
            let mut mail = part(uid, subject, name, &[]);
            mail.content.from_address = "sam@example.com".into();
            mail
        };
        let stranger = part(50, "Re: Plans", "stranger", &[]);
        let mails = [
            from_sam(52, "AW: Plans", "r2"),
            stranger,
            from_sam(49, "Plans", "start"),
            from_sam(48, "Plans", "same words, another mail"),
            from_sam(1, "Re: Plans", "long ago"),
        ];
        for mail in mails {
            store.add_messages(inbox, &[mail]).unwrap();
        }
        let counts: Vec<u32> = lines(&store, Only::All).iter().map(|l| l.1).collect();
        // The stranger shares nobody; the old one is too old.
        assert_eq!(counts, [3, 1, 1]);
    }

    #[test]
    fn a_list_can_be_of_one_account_only() {
        let (mut store, inbox) = store();
        let mut second = store.account("me@example.com").unwrap().unwrap();
        second.email = "you@example.com".into();
        store.save_account(&second).unwrap();
        let folder = Folder { name: "INBOX".into(), display: "INBOX".into(), role: Role::Inbox };
        store.save_folders("you@example.com", &[folder]).unwrap();
        let other = store.folders("you@example.com").unwrap()[0].id;
        let starred = |mut mail: Incoming| {
            mail.flags = Flags(Flags::FLAGGED);
            mail
        };
        // The same conversation is in both mailboxes.
        store.add_messages(inbox, &[starred(part(1, "Mine", "a", &[]))]).unwrap();
        store.add_messages(other, &[starred(part(1, "Mine", "a", &[])), starred(part(2, "Theirs", "b", &[]))]).unwrap();
        let lists = [List::Role("inbox".into()), List::Folder(other), List::Starred, List::Search("text".into())];
        for list in &lists {
            for ask in [Store::list, Store::conversations] {
                let subjects = |account| -> Vec<String> {
                    let found = ask(&store, Viewer::Person, list, Only::All, account, 9).unwrap();
                    found.into_iter().map(|m| m.subject).collect()
                };
                let folder = matches!(list, List::Folder(_));
                assert_eq!(subjects(Some("YOU@example.com")), ["Theirs", "Mine"], "{list:?}");
                assert_eq!(subjects(Some("me@example.com")).len(), usize::from(!folder), "{list:?}");
                assert_eq!(subjects(None).len(), if folder { 2 } else { 3 }, "{list:?}");
                assert!(subjects(Some("nobody@example.com")).is_empty());
            }
        }
    }

    #[test]
    fn a_conversation_holds_each_mail_once_and_sent_ones_too() {
        let (mut store, inbox) = store();
        let folder = |name: &str, role| Folder { name: name.into(), display: name.into(), role };
        let all = [folder("INBOX", Role::Inbox), folder("Sent", Role::Sent), folder("Trash", Role::Trash)];
        store.save_folders("me@example.com", &all).unwrap();
        let id_of = |store: &Store, name| {
            store.folders("me@example.com").unwrap().iter().find(|f| f.display == name).unwrap().id
        };
        let (sent, trash) = (id_of(&store, "Sent"), id_of(&store, "Trash"));
        let mut first = part(1, "Lake", "a", &[]);
        first.flags = Flags(Flags::FLAGGED);
        store.add_messages(inbox, &[first, part(3, "Re: Lake", "c", &["a", "b"])]).unwrap();
        // The answer, and a copy of the last mail, as some servers keep them.
        let mut answer = part(2, "Re: Lake", "b", &["a"]);
        answer.flags = Flags(Flags::SEEN);
        store.add_messages(sent, &[answer, part(3, "Re: Lake", "c", &["a", "b"])]).unwrap();
        store.add_messages(trash, &[part(4, "Re: Lake", "gone", &["a"])]).unwrap();

        let list = store.conversations(Viewer::Person, &List::Role("inbox".into()), Only::All, None, 9).unwrap();
        assert_eq!((list.len(), list[0].count, list[0].mails.len()), (1, 3, 2));
        assert!(list[0].flags.flagged(), "starred if any is");
        for only in [Only::Unread, Only::Starred] {
            assert_eq!(lines(&store, only).len(), 1, "{only:?}");
        }
        for list in [List::Starred, List::Search("lake".into()), List::Folder(inbox)] {
            let found = store.conversations(Viewer::Person, &list, Only::All, None, 9).unwrap();
            assert_eq!((found.len(), found[0].count), (1, 3), "{list:?}");
        }
        let opened = store.conversation(Viewer::Person, list[0].id).unwrap().unwrap();
        let names = |c: &Conversation| c.messages.iter().map(|m| m.summary.from_name.clone()).collect::<Vec<_>>();
        assert_eq!(names(&opened), ["a", "b", "c"]);
        assert_eq!(opened.messages[2].summary.folder, "INBOX");
        assert_eq!(opened.messages[2].references, ["a", "b"]);
        assert_eq!(opened.messages[2].to, [(String::new(), "me@example.com".to_owned())]);
        let binned = store.newest(Viewer::Person, "trash", 1).unwrap()[0].id;
        assert_eq!(names(&store.conversation(Viewer::Person, binned).unwrap().unwrap()), ["a", "b", "c", "gone"]);
        assert!(store.conversation(Viewer::Assistant, binned).unwrap().is_none());
    }

    #[test]
    fn a_beginning_is_replaced_by_the_whole() {
        let (mut store, inbox) = store();
        let mut begun = mail(1, "big", "beginning");
        begun.partial = true;
        let id = store.add_messages(inbox, &[begun]).unwrap()[0].1;
        let mut whole = mail(1, "big", "the whole ending").content;
        whole.attachments = vec![
            Attachment { name: "p".into(), kind: "image/png".into(), inline: true, ..Default::default() },
            Attachment { name: "f".into(), kind: "text/plain".into(), size: 2, ..Default::default() },
        ];
        store.complete_message(id, &whole).unwrap();
        let message = store.message(Viewer::Person, id).unwrap().unwrap();
        assert!(!message.partial);
        assert_eq!(message.summary.files, 1);
        assert_eq!(
            message.summary.attached,
            [Attached { index: 1, name: "f".into(), kind: "text/plain".into(), size: 2 }]
        );
        assert_eq!(found(&store, "ending"), ["big"]);
        assert!(found(&store, "beginning").is_empty());
    }

    #[test]
    fn long_lists_of_conversations_are_quick() {
        let (mut store, inbox) = store();
        let mails: Vec<Incoming> = (1..=10_000)
            .map(|i| {
                // Conversations of five, some mails unread.
                let root = format!("t{}", i / 5);
                let mut m = part(i, "Subject", &format!("m{i}"), &[&root]);
                m.content.date = Some(i64::from(i));
                m.flags = Flags(if i % 500 == 0 { 0 } else { Flags::SEEN });
                m
            })
            .collect();
        for batch in mails.chunks(500) {
            store.add_messages(inbox, batch).unwrap();
        }
        for only in [Only::All, Only::Unread] {
            let started = std::time::Instant::now();
            let list = store.conversations(Viewer::Person, &List::Role("inbox".into()), only, None, 200).unwrap();
            let took = started.elapsed();
            println!("{only:?}: {} lines in {took:?}", list.len());
            assert_eq!(list.len(), if only == Only::All { 200 } else { 20 });
            // Without optimisation everything here is a few times slower.
            assert!(took.as_millis() < if cfg!(debug_assertions) { 500 } else { 50 }, "{took:?}");
        }
    }

    #[test]
    fn older_files_are_brought_up_to_date() {
        let path = std::env::temp_dir().join(format!("denlomail-old-{}.db", std::process::id()));
        for version in [1, 2] {
            let _ = std::fs::remove_file(&path);
            let old = Connection::open(&path).unwrap();
            let schema = match version {
                1 => SCHEMA
                    .replace("files INTEGER NOT NULL DEFAULT 0,", "")
                    .replace("user_version = 2", "user_version = 1"),
                _ => SCHEMA.into(),
            };
            old.execute_batch(&schema).unwrap();
            let files = if version == 1 { "" } else { ", 2" };
            old.execute_batch(&format!(
                "INSERT INTO accounts (email, config) VALUES ('a@b.c', '{{}}');
                 INSERT INTO folders (account, name, display, role) VALUES (1, 'INBOX', 'INBOX', 'inbox');
                 INSERT INTO messages VALUES (1, 1, 1, 'one@x', 'Re: Plans', '', '', 'Sam <s@x.y>', 0, 0, 0, 0, ''{files});
                 INSERT INTO messages VALUES (2, 1, 2, NULL, 's', '', '', '', 0, 0, 0, 0, ''{files});
                 INSERT INTO bodies VALUES (1, '', '<img src=\"https://x.example/a.jpg\">', '[{{\"name\":\"a\",\"kind\":\"b\",\"size\":1}},{{\"name\":\"b\",\"kind\":\"b\",\"size\":1}}]');
                 INSERT INTO bodies VALUES (2, '', NULL, '[]');",
            ))
            .unwrap();
            drop(old);
            for _ in 0..2 {
                let store = Store::open(&path).unwrap();
                let list = store.newest(Viewer::Person, "inbox", 2).unwrap();
                let (empty, old) = (&list[0], &list[1]);
                assert_eq!((old.thread.as_str(), empty.thread.as_str()), ("one@x", "#2"));
                assert_eq!((old.tag, old.cover.as_deref()), (Tag::None, Some("https://x.example/a.jpg")));
                assert_eq!(old.attached.len(), 2);
                assert_eq!(store.message(Viewer::Person, 1).unwrap().unwrap().to, [("Sam".into(), "s@x.y".into())]);
                if version == 1 {
                    assert_eq!(old.files, 2);
                }
            }
        }
        std::fs::remove_file(&path).unwrap();
    }

    #[test]
    fn numbers_are_never_used_again() {
        let (mut store, folder) = store();
        store.add_messages(folder, &[mail(1, "one", "word")]).unwrap();
        let old = store.newest(Viewer::Person, "inbox", 1).unwrap()[0].id;
        store.update_messages(folder, &[], &[1]).unwrap();
        store.add_messages(folder, &[mail(2, "two", "word")]).unwrap();
        assert!(store.message(Viewer::Person, old).unwrap().is_none());
    }

    #[test]
    fn storing_a_message_twice_keeps_one() {
        let (mut store, folder) = store();
        for _ in 0..2 {
            store.add_messages(folder, &[mail(1, "one", "word")]).unwrap();
        }
        assert_eq!(found(&store, "word"), ["one"]);
    }

    #[cfg(unix)]
    #[test]
    fn only_this_user_can_read_the_file() {
        use std::os::unix::fs::PermissionsExt;
        let folder = std::env::temp_dir().join(format!("denlomail-store-{}", std::process::id()));
        let path = folder.join("mail.db");
        let store = Store::open(&path).unwrap();
        store.set_setting("a", "b").unwrap();
        for file in std::fs::read_dir(&folder).unwrap() {
            let file = file.unwrap();
            assert_eq!(file.metadata().unwrap().permissions().mode() & 0o077, 0, "{:?}", file.path());
        }
        drop(store);
        assert_eq!(Store::open(&path).unwrap().setting("a").unwrap().as_deref(), Some("b"));
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
