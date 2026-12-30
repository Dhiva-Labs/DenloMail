//! Labels: names that people give to mails, whichever folder those are in. At
//! the server each one is a keyword of the mail, so other devices see it too.

use crate::error::{Error, Result};
use crate::store::Store;
use crate::utf7;
use rusqlite::{OptionalExtension, params};
use std::collections::{BTreeSet, HashMap};

/// Tells our keywords from those that servers and other apps set for themselves.
const OURS: &str = "lm.";
/// Servers refuse longer keywords.
const LONGEST: usize = 50;
/// How many colours there are to choose from.
pub const COLOURS: u8 = 8;
/// Keywords that mail apps have long agreed on, with their usual names.
const AGREED: [(&str, &str); 5] = [
    ("$label1", "Important"),
    ("$label2", "Work"),
    ("$label3", "Personal"),
    ("$label4", "To do"),
    ("$label5", "Later"),
];

pub(crate) const TABLES: &str = "
CREATE TABLE labels (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL,
    keyword TEXT NOT NULL UNIQUE COLLATE NOCASE,
    colour INTEGER NOT NULL
);
CREATE TABLE labelled (
    message INTEGER NOT NULL REFERENCES messages(id) ON DELETE CASCADE,
    label INTEGER NOT NULL REFERENCES labels(id) ON DELETE CASCADE,
    -- The server doesn't keep keywords, so only this device knows it.
    here INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (message, label)
) WITHOUT ROWID;
CREATE INDEX labelled_by_label ON labelled (label, message);
-- The same by the mail's own id, so that it outlasts moving the mail.
CREATE TABLE labelled_here (
    account INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
    message_id TEXT NOT NULL,
    label INTEGER NOT NULL REFERENCES labels(id) ON DELETE CASCADE,
    PRIMARY KEY (account, message_id, label)
) WITHOUT ROWID;
";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Label {
    pub id: i64,
    pub name: String,
    /// Below [`COLOURS`].
    pub colour: u8,
    /// Unread mail that has it, outside of Trash and Junk.
    pub unread: u32,
}

/// How a server knows the label with this name.
fn keyword(name: &str) -> Result<String> {
    let name = name.trim();
    if name.is_empty() || name.chars().any(char::is_control) {
        return Err(Error::Invalid("this can't be the name of a label".into()));
    }
    if let Some((agreed, _)) = AGREED.iter().find(|(_, n)| n.eq_ignore_ascii_case(name)) {
        return Ok((*agreed).into());
    }
    // These have a meaning in the protocol. What other devices show differs a little.
    let safe = |c: char| match c {
        ' ' => '_',
        '(' | ')' | '{' | '}' | '[' | ']' | '%' | '*' | '"' | '\\' => '-',
        c => c,
    };
    let word = format!("{OURS}{}", utf7::encode(&name.chars().map(safe).collect::<String>()));
    if word.len() > LONGEST {
        return Err(Error::Invalid("this name is too long for a label".into()));
    }
    Ok(word)
}

/// The name behind a keyword, when it is a label.
fn name_of(keyword: &str) -> Option<String> {
    if let Some((_, name)) = AGREED.iter().find(|(k, _)| k.eq_ignore_ascii_case(keyword)) {
        return Some((*name).into());
    }
    let coded = keyword.get(..OURS.len()).filter(|start| start.eq_ignore_ascii_case(OURS))?;
    let name = utf7::decode(&keyword[coded.len()..]).replace('_', " ");
    (!name.trim().is_empty() && !name.chars().any(char::is_control)).then_some(name)
}

/// The same on every device, until someone chooses another.
fn usual_colour(keyword: &str) -> u8 {
    let sum = keyword.to_lowercase().bytes().fold(7u32, |sum, b| sum.wrapping_mul(31).wrapping_add(b.into()));
    (sum % u32::from(COLOURS)) as u8
}

impl Store {
    pub fn labels(&self) -> Result<Vec<Label>> {
        let mut query = self.db.prepare_cached(
            "SELECT l.id, l.name, l.colour,
                    (SELECT count(*) FROM labelled x JOIN messages m ON m.id = x.message JOIN folders f ON f.id = m.folder
                     WHERE x.label = l.id AND m.flags & 1 = 0 AND f.role NOT IN ('trash', 'junk'))
             FROM labels l ORDER BY l.name COLLATE NOCASE",
        )?;
        let rows = query
            .query_map([], |r| Ok(Label { id: r.get(0)?, name: r.get(1)?, colour: r.get(2)?, unread: r.get(3)? }))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Makes a label, or finds the one that is already called this.
    pub fn add_label(&self, name: &str, colour: Option<u8>) -> Result<i64> {
        let keyword = keyword(name)?;
        let colour = colour.unwrap_or_else(|| usual_colour(&keyword)) % COLOURS;
        self.db.execute(
            "INSERT OR IGNORE INTO labels (name, keyword, colour) VALUES (?1, ?2, ?3)",
            params![name.trim(), keyword, colour],
        )?;
        Ok(self.db.query_row("SELECT id FROM labels WHERE keyword = ?1", [keyword], |r| r.get(0))?)
    }

    pub fn paint_label(&self, id: i64, colour: u8) -> Result<()> {
        self.db.execute("UPDATE labels SET colour = ?2 WHERE id = ?1", params![id, colour % COLOURS])?;
        Ok(())
    }

    /// Forgets a label here. See [`crate::Mail::delete_label`] for the server.
    pub fn drop_label(&self, id: i64) -> Result<()> {
        self.db.execute("DELETE FROM labels WHERE id = ?1", [id])?;
        Ok(())
    }

    pub fn keyword_of(&self, label: i64) -> Result<Option<String>> {
        Ok(self.db.query_row("SELECT keyword FROM labels WHERE id = ?1", [label], |r| r.get(0)).optional()?)
    }

    /// The label behind a keyword that a server names; new ones are made.
    pub(crate) fn label_behind(&self, keyword: &str) -> Result<Option<i64>> {
        let Some(name) = name_of(keyword) else { return Ok(None) };
        let known = "SELECT id FROM labels WHERE keyword = ?1";
        if let Some(id) = self.db.query_row(known, [keyword], |r| r.get(0)).optional()? {
            return Ok(Some(id));
        }
        self.db.execute(
            "INSERT INTO labels (name, keyword, colour) VALUES (?1, ?2, ?3)",
            params![name, keyword, usual_colour(keyword)],
        )?;
        Ok(Some(self.db.last_insert_rowid()))
    }

    /// The mails with this label.
    pub fn labelled(&self, label: i64) -> Result<Vec<i64>> {
        let mut query = self.db.prepare_cached("SELECT message FROM labelled WHERE label = ?1")?;
        let rows = query.query_map([label], |r| r.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// The labels of a mail.
    pub fn labels_of(&self, message: i64) -> Result<Vec<i64>> {
        let mut query = self.db.prepare_cached("SELECT label FROM labelled WHERE message = ?1")?;
        let rows = query.query_map([message], |r| r.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Which labels the server gave the mails of a folder, by their uid.
    pub(crate) fn labels_in(&self, folder: i64) -> Result<HashMap<u32, BTreeSet<i64>>> {
        let mut query = self.db.prepare_cached(
            "SELECT m.uid, x.label FROM labelled x JOIN messages m ON m.id = x.message WHERE m.folder = ?1 AND NOT x.here",
        )?;
        let mut rows = query.query([folder])?;
        let mut out: HashMap<u32, BTreeSet<i64>> = HashMap::new();
        while let Some(r) = rows.next()? {
            out.entry(r.get(0)?).or_default().insert(r.get(1)?);
        }
        Ok(out)
    }

    /// Has a mail carry exactly these labels, besides those only known here.
    pub(crate) fn take_labels(&self, folder: i64, uid: u32, labels: &BTreeSet<i64>) -> Result<()> {
        let id = "SELECT id FROM messages WHERE folder = ?1 AND uid = ?2";
        let Some(id) = self.db.query_row(id, params![folder, uid], |r| r.get::<_, i64>(0)).optional()? else {
            return Ok(());
        };
        self.db.execute("DELETE FROM labelled WHERE message = ?1 AND NOT here", [id])?;
        for label in labels {
            self.db.execute("INSERT OR IGNORE INTO labelled (message, label) VALUES (?1, ?2)", [id, *label])?;
        }
        Ok(())
    }

    pub(crate) fn put_label(&mut self, ids: &[i64], label: i64, on: bool) -> Result<()> {
        let change = self.db.transaction()?;
        for id in ids {
            if on {
                change.execute("INSERT OR IGNORE INTO labelled (message, label) VALUES (?1, ?2)", [*id, label])?;
            } else {
                change.execute("DELETE FROM labelled WHERE message = ?1 AND label = ?2", [*id, label])?;
                change.execute(
                    "DELETE FROM labelled_here WHERE label = ?2 AND (account, message_id) IN
                         (SELECT account, message_id FROM messages WHERE id = ?1)",
                    [*id, label],
                )?;
            }
        }
        Ok(change.commit()?)
    }

    /// Notes that only this device knows about the label of these mails.
    pub(crate) fn keep_label_here(&mut self, ids: &[i64], label: i64) -> Result<()> {
        let change = self.db.transaction()?;
        for id in ids {
            change.execute("UPDATE labelled SET here = 1 WHERE message = ?1 AND label = ?2", [*id, label])?;
            change.execute(
                "INSERT OR IGNORE INTO labelled_here (account, message_id, label)
                 SELECT account, message_id, ?2 FROM messages WHERE id = ?1 AND ifnull(message_id, '') <> ''",
                [*id, label],
            )?;
        }
        Ok(change.commit()?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_travel_as_keywords_and_back() {
        for name in ["Home", "Tax 2026", "Größe", "旅行", "R&D"] {
            let word = keyword(name).unwrap();
            assert!(word.bytes().all(|b| b.is_ascii_graphic() && !b"(){}[]%*\"\\".contains(&b)), "{word}");
            assert_eq!(name_of(&word).as_deref(), Some(name));
        }
        assert_eq!(keyword("important").unwrap(), "$label1");
        assert_eq!(keyword("a (b) *").unwrap(), "lm.a_-b-_-");
        assert!(keyword(" ").is_err() && keyword("a\nb").is_err() && keyword(&"long".repeat(20)).is_err());
    }

    #[test]
    fn keywords_of_others_are_no_labels() {
        for word in ["$Forwarded", "NonJunk", "$MDNSent", "lm.", "l", "é"] {
            assert_eq!(name_of(word), None, "{word}");
        }
        assert_eq!(name_of("$LABEL2").as_deref(), Some("Work"));
        assert_eq!(name_of("LM.Home").as_deref(), Some("Home"));
    }
}
