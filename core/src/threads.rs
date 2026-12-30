//! Which mails belong together. Mail arrives newest first, so an answer is
//! often here before what it answers, and groups have to be joined later.

use crate::error::Result;
use crate::parse::Parsed;
use rusqlite::{OptionalExtension, Transaction, params};

/// An answer without references is only matched by subject this close in time.
const SAME_TOPIC: i64 = 30 * 24 * 60 * 60;
const PREFIXES: [&str; 8] = ["re", "fwd", "fw", "aw", "wg", "sv", "antw", "vs"];

/// The subject without "Re:", "Fwd:" and the like, and whether it had any.
pub(crate) fn topic(subject: &str) -> (String, bool) {
    let subject = subject.to_lowercase();
    let mut rest = subject.trim();
    let mut answer = false;
    while let Some((head, tail)) = rest.split_once(':') {
        // "Re[2]:" counts too.
        let head = head.trim_end().trim_end_matches(|c: char| c.is_ascii_digit() || matches!(c, '[' | ']'));
        if !PREFIXES.contains(&head) {
            break;
        }
        (rest, answer) = (tail.trim_start(), true);
    }
    (rest.to_owned(), answer)
}

/// Gives the new mail its conversation, and joins those it shows to be one.
pub(crate) fn join(change: &Transaction, account: i64, email: &str, id: i64, date: i64, mail: &Parsed) -> Result<()> {
    let ids = || mail.references.iter().chain(&mail.in_reply_to).chain(&mail.message_id).filter(|i| !i.is_empty());
    let mut found: Vec<String> = Vec::new();
    let mut known = change.prepare_cached("SELECT thread FROM links WHERE account = ?1 AND ref = ?2")?;
    for name in ids() {
        let thread: Option<String> = known.query_row(params![account, name], |r| r.get(0)).optional()?;
        if let Some(thread) = thread.filter(|t| !found.contains(t)) {
            found.push(thread);
        }
    }
    let (topic, answer) = topic(&mail.subject);
    let loose = answer && mail.references.is_empty() && mail.in_reply_to.is_none();
    if !topic.is_empty() {
        same_topic(change, account, email, date, mail, &topic, loose, &mut found)?;
    }
    let thread = found.first().or_else(|| ids().next()).cloned().unwrap_or_else(|| format!("#{id}"));
    for other in found.iter().filter(|t| **t != thread) {
        for table in ["messages", "links"] {
            change
                .prepare_cached(&format!("UPDATE {table} SET thread = ?1 WHERE thread = ?2 AND account = ?3"))?
                .execute(params![thread, other, account])?;
        }
    }
    let mut link = change.prepare_cached("INSERT OR REPLACE INTO links (account, ref, thread) VALUES (?1, ?2, ?3)")?;
    for name in ids() {
        link.execute(params![account, name, thread])?;
    }
    change
        .prepare_cached("UPDATE messages SET thread = ?2, topic = ?3, loose = ?4 WHERE id = ?1")?
        .execute(params![id, thread, topic, loose])?;
    Ok(())
}

/// Adds the conversations that only the subject ties to this mail: the same
/// topic, someone in both, close in time, and one of the two an answer that
/// names nothing.
#[allow(clippy::too_many_arguments)]
fn same_topic(
    change: &Transaction,
    account: i64,
    email: &str,
    date: i64,
    mail: &Parsed,
    topic: &str,
    loose: bool,
    found: &mut Vec<String>,
) -> Result<()> {
    let mut near = change.prepare_cached(
        "SELECT thread, from_address, recipients FROM messages
         WHERE topic = ?1 AND topic <> '' AND date BETWEEN ?2 AND ?3 AND account = ?4 AND (?5 OR loose)
         ORDER BY date DESC LIMIT 50",
    )?;
    let email = email.to_lowercase();
    let mut people: Vec<String> = mail.to_list.iter().chain(&mail.cc_list).map(|(_, a)| a.to_lowercase()).collect();
    people.push(mail.from_address.to_lowercase());
    // The person themself is in every mail of theirs, which says nothing.
    people.retain(|p| !p.is_empty() && *p != email);
    if people.is_empty() {
        people.push(email);
    }
    let span = params![topic, date.saturating_sub(SAME_TOPIC), date.saturating_add(SAME_TOPIC), account, loose];
    let mut rows = near.query(span)?;
    while let Some(r) = rows.next()? {
        let (thread, from, to): (String, String, String) = (r.get(0)?, r.get(1)?, r.get(2)?);
        let (from, to) = (from.to_lowercase(), to.to_lowercase());
        let shared = people.iter().any(|p| *p == from || to.contains(p.as_str()));
        if shared && !found.contains(&thread) {
            found.push(thread);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::topic;

    #[test]
    fn strips_what_answers_add() {
        assert_eq!(topic("Re: AW: Fwd:  Plans"), ("plans".into(), true));
        assert_eq!(topic("RE[2]: x"), ("x".into(), true));
        assert_eq!(topic("Reminder: x"), ("reminder: x".into(), false));
        assert_eq!(topic("Re:"), (String::new(), true));
    }
}
