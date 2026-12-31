//! The tabs of the inbox: mail from people, apart from what systems send. It is
//! all worked out here from the mail itself, and a person can say otherwise.

use crate::error::Result;
use crate::parse::{Parsed, Tag};
use crate::store::Store;
use rusqlite::{OptionalExtension, Transaction, params};
use std::collections::HashMap;

/// How much of a text is looked at.
const LOOKED_AT: usize = 1200;
/// Senders named for a tab with new mail in it.
const MOST_NAMES: usize = 3;
/// What came longer ago than this, in seconds, isn't new in a tab that was never opened.
const NEW_AT_FIRST: i64 = 24 * 60 * 60;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub enum Tab {
    /// From people, and whatever isn't clearly something else.
    #[default]
    Primary,
    Social,
    Promotions,
    /// Orders, statements, codes and reminders.
    Updates,
    /// Mailing lists and other talk among many.
    Forums,
}

impl Tab {
    pub const ALL: [Tab; 5] = [Tab::Primary, Tab::Social, Tab::Promotions, Tab::Updates, Tab::Forums];

    pub fn number(self) -> u8 {
        self as u8
    }

    /// An unknown number, from a newer version, is the first tab.
    pub fn from_number(number: u8) -> Self {
        Self::ALL.into_iter().find(|t| t.number() == number).unwrap_or_default()
    }
}

/// What is new in a tab of one account's inbox.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TabNews {
    pub account: String,
    pub tab: Tab,
    pub unread: u32,
    /// Unread, and came after the tab was last looked at.
    pub new: u32,
    /// When the latest of the new ones came, and who sent them, latest first.
    pub latest: i64,
    pub from: Vec<String>,
}

pub(crate) const TABLES: &str = "
ALTER TABLE messages ADD COLUMN tab INTEGER NOT NULL DEFAULT 0;
-- A person put it into this tab, so nothing else moves it.
ALTER TABLE messages ADD COLUMN placed INTEGER NOT NULL DEFAULT 0;
CREATE INDEX messages_unread_by_tab ON messages (tab, date) WHERE flags & 1 = 0;
-- Senders whose mail always goes into one tab.
CREATE TABLE tab_of_sender (address TEXT PRIMARY KEY COLLATE NOCASE, tab INTEGER NOT NULL) WITHOUT ROWID;
";

/// What a mail shows of where it belongs.
#[derive(Debug, Clone, Copy, Default)]
pub struct Signs<'a> {
    pub from: &'a str,
    pub subject: &'a str,
    /// The beginning is enough.
    pub text: &'a str,
    pub tag: Tag,
    /// Sent to many, as its headers say.
    pub bulk: bool,
    /// From a list that everyone on it can write to.
    pub talk: bool,
}

/// Networks of people, by the end of the address they write from.
const SOCIAL: [&str; 34] = [
    "facebookmail.com",
    "facebook.com",
    "instagram.com",
    "threads.net",
    "linkedin.com",
    "twitter.com",
    "x.com",
    "pinterest.com",
    "tiktok.com",
    "snapchat.com",
    "redditmail.com",
    "reddit.com",
    "quora.com",
    "discord.com",
    "discordapp.com",
    "youtube.com",
    "tumblr.com",
    "meetup.com",
    "nextdoor.com",
    "strava.com",
    "whatsapp.com",
    "telegram.org",
    "bsky.app",
    "vk.com",
    "xing.com",
    "twitch.tv",
    "goodreads.com",
    "flickr.com",
    "deviantart.com",
    "tinder.com",
    "bumble.com",
    "hinge.co",
    "couchsurfing.com",
    "letterboxd.com",
];

/// Addresses of lists that people write to.
const LISTS: [&str; 7] =
    ["googlegroups.com", "groups.io", "groups.google.com", "freelists.org", "lists.", "list.", "discoursemail.com"];

/// Said by those who want to sell something.
const OFFERS: [&str; 44] = [
    "% off",
    "sale",
    "deal",
    "deals",
    "discount",
    "coupon",
    "voucher",
    "promo code",
    "offer",
    "offers",
    "save up to",
    "savings",
    "free shipping",
    "free delivery",
    "shop now",
    "buy now",
    "order now",
    "limited time",
    "last chance",
    "ends today",
    "ends tonight",
    "ends soon",
    "ends sunday",
    "hurry",
    "don t miss",
    "exclusive",
    "new arrivals",
    "just dropped",
    "best sellers",
    "bestsellers",
    "special price",
    "lowest price",
    "cashback",
    "reward points",
    "your points",
    "gift card",
    "black friday",
    "cyber monday",
    "upgrade now",
    "free trial",
    "try it free",
    "members only",
    "early access",
    "clearance",
];

/// Said by those who have something to report.
const REPORTS: [&str; 58] = [
    "your order",
    "order confirmation",
    "has shipped",
    "shipped",
    "out for delivery",
    "delivered",
    "delivery",
    "tracking",
    "invoice",
    "receipt",
    "payment",
    "paid",
    "refund",
    "bill",
    "statement",
    "transaction",
    "credited",
    "debited",
    "balance",
    "due date",
    "is due",
    "renewal",
    "renews",
    "subscription",
    "expires",
    "expiring",
    "security alert",
    "sign in",
    "signed in",
    "login",
    "log in",
    "password",
    "verification",
    "verify",
    "verification code",
    "one time",
    "otp",
    "your code",
    "confirm your",
    "account",
    "alert",
    "reminder",
    "appointment",
    "booking",
    "reservation",
    "itinerary",
    "ticket",
    "status",
    "report is ready",
    "weekly report",
    "terms of service",
    "privacy policy",
    "policy update",
    "scheduled",
    "maintenance",
    "your application",
    "build failed",
    "build passed",
];

/// The same in the text itself. Many mails mention an account or a
/// subscription at their end, so only what tells of one event counts there.
const REPORTED: [&str; 16] = [
    "your order",
    "order number",
    "order confirmation",
    "tracking number",
    "has shipped",
    "invoice",
    "payment received",
    "payment of",
    "your statement",
    "verification code",
    "one time password",
    "your appointment",
    "your booking",
    "due date",
    "security alert",
    "was credited",
];

/// Which tab a mail belongs into, when nobody has said anything about it.
pub fn tab_of(signs: &Signs) -> Tab {
    let from = signs.from.to_ascii_lowercase();
    let (local, host) = from.rsplit_once('@').unwrap_or((&from, ""));
    let ends = |end: &str| host == end || host.strip_suffix(end).is_some_and(|before| before.ends_with('.'));
    let subject = plain(signs.subject);
    let says = |text: &str, words: &[&str]| words.iter().filter(|w| text.contains(&format!(" {w} "))).count();
    // A code to sign in with is wanted soon, whoever sends it.
    let code = says(&subject, &["code", "otp", "verify", "verification", "password"]) > 0;
    if SOCIAL.iter().any(|end| ends(end)) {
        return if code { Tab::Updates } else { Tab::Social };
    }
    if signs.talk || LISTS.iter().any(|l| if l.ends_with('.') { host.starts_with(l) } else { ends(l) }) {
        return Tab::Forums;
    }
    if matches!(signs.tag, Tag::Receipt | Tag::Ticket) {
        return Tab::Updates;
    }
    let local = local.replace(['-', '_', '.', '+'], "");
    let one_of = |names: &[&str]| names.iter().any(|n| local.contains(n));
    let machine = one_of(&["noreply", "donotreply", "notification", "alert", "mailer", "automat", "robot", "system"]);
    if !signs.bulk && !machine {
        return Tab::Primary;
    }
    let beginning: String = signs.text.chars().take(LOOKED_AT).collect();
    let text = plain(&beginning);
    // What is in the subject weighs more than what is said on the way.
    let mut offers = 3 * says(&subject, &OFFERS) + says(&text, &OFFERS).min(4);
    let mut reports = 3 * says(&subject, &REPORTS) + 2 * says(&text, &REPORTED).min(2);
    if one_of(&["offer", "deal", "promo", "marketing", "newsletter", "campaign", "shop", "store", "sales"]) {
        offers += 3;
    }
    if one_of(&["billing", "statement", "security", "account", "alert", "notification", "support", "order", "service"])
    {
        reports += 3;
    }
    if code {
        reports += 6;
    }
    // Whoever writes to many without a reason has something to offer.
    match (signs.bulk, offers.cmp(&reports)) {
        (_, std::cmp::Ordering::Greater) => Tab::Promotions,
        (true, std::cmp::Ordering::Equal) => Tab::Promotions,
        _ => Tab::Updates,
    }
}

/// Small letters, with a blank between all words and around them. "50% off"
/// keeps its sign.
fn plain(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push(' ');
    for c in text.chars().flat_map(char::to_lowercase) {
        match c {
            '%' => out.push_str(" %"),
            c if c.is_alphanumeric() => out.push(c),
            _ if !out.ends_with(' ') => out.push(' '),
            _ => {}
        }
    }
    if !out.ends_with(' ') {
        out.push(' ');
    }
    out
}

/// Works out the tab of all mail that was stored before there were any.
pub(crate) fn sort_old_mail(change: &Transaction) -> Result<()> {
    let mut query = change.prepare(
        "SELECT m.id, m.from_address, m.subject, m.tag, m.bulk, substr(b.text, 1, 1500), m.recipients
         FROM messages m JOIN bodies b ON b.message = m.id",
    )?;
    let mut rows = query.query([])?;
    let mut update = change.prepare("UPDATE messages SET tab = ?2 WHERE id = ?1")?;
    while let Some(r) = rows.next()? {
        let (id, from, subject): (i64, String, String) = (r.get(0)?, r.get(1)?, r.get(2)?);
        let (tag, bulk, text): (u8, bool, String) = (r.get(3)?, r.get(4)?, r.get(5)?);
        let to: String = r.get::<_, String>(6)?.to_ascii_lowercase();
        // Its headers aren't kept, but it may have gone to a list.
        let talk = bulk && LISTS.iter().any(|l| to.contains(&format!("@{l}")));
        let tag = crate::store::tag_from(tag);
        let tab = tab_of(&Signs { from: &from, subject: &subject, text: &text, tag, bulk, talk });
        if tab != Tab::Primary {
            update.execute(params![id, tab.number()])?;
        }
    }
    Ok(())
}

/// Puts a new mail into its tab: where its sender's mail always goes, or with
/// the conversation it belongs to, or where it fits.
pub(crate) fn place(change: &Transaction, id: i64, content: &Parsed) -> Result<()> {
    let by_sender: Option<u8> = change
        .prepare_cached("SELECT tab FROM tab_of_sender WHERE address = ?1")?
        .query_row([&content.from_address], |r| r.get(0))
        .optional()?;
    let mut tab = by_sender.map_or(content.tab, Tab::from_number);
    let (thread, account): (String, i64) = change
        .prepare_cached("SELECT thread, account FROM messages WHERE id = ?1")?
        .query_row([id], |r| Ok((r.get(0)?, r.get(1)?)))?;
    if by_sender.is_none() && tab != Tab::Primary {
        // An answer from a system in a talk between people stays there.
        let among_people = change
            .prepare_cached(
                "SELECT 1 FROM messages WHERE thread = ?1 AND account = ?2 AND id <> ?3 AND tab = 0 AND bulk = 0",
            )?
            .exists(params![thread, account, id])?;
        if among_people {
            tab = Tab::Primary;
        }
    }
    change
        .prepare_cached("UPDATE messages SET tab = ?2 WHERE id = ?1 AND placed = 0")?
        .execute(params![id, tab.number()])?;
    if tab == Tab::Primary {
        // Once a person writes, the whole conversation is one of people.
        change
            .prepare_cached(
                "UPDATE messages SET tab = 0 WHERE thread = ?1 AND account = ?2 AND tab <> 0 AND placed = 0",
            )?
            .execute(params![thread, account])?;
    }
    Ok(())
}

impl Store {
    /// Puts the conversations of these mails into a tab; with `always`, also all
    /// other mail from their senders, now and later.
    pub fn put_in_tab(&mut self, ids: &[i64], tab: Tab, always: bool) -> Result<()> {
        let change = self.db.transaction()?;
        for id in ids {
            let found: Option<(String, i64, String)> = change
                .prepare_cached("SELECT thread, account, from_address FROM messages WHERE id = ?1")?
                .query_row([id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
                .optional()?;
            let Some((thread, account, from)) = found else { continue };
            change
                .prepare_cached("UPDATE messages SET tab = ?3, placed = 1 WHERE thread = ?1 AND account = ?2")?
                .execute(params![thread, account, tab.number()])?;
            if always && !from.is_empty() {
                change
                    .prepare_cached("INSERT OR REPLACE INTO tab_of_sender VALUES (?1, ?2)")?
                    .execute(params![from, tab.number()])?;
                change
                    .prepare_cached("UPDATE messages SET tab = ?2 WHERE from_address = ?1 COLLATE NOCASE")?
                    .execute(params![from, tab.number()])?;
            }
        }
        Ok(change.commit()?)
    }

    /// What is unread and what is new in every tab, account by account.
    pub fn tab_news(&self, now: i64) -> Result<Vec<TabNews>> {
        let mut seen = [now - NEW_AT_FIRST; Tab::ALL.len()];
        for tab in Tab::ALL {
            if let Some(time) = self.setting(&seen_key(tab))?.and_then(|t| t.parse().ok()) {
                seen[usize::from(tab.number())] = time;
            }
        }
        let mut query = self.db.prepare_cached(
            "SELECT a.email, m.tab, count(*) FROM messages m JOIN folders f ON f.id = m.folder
             JOIN accounts a ON a.id = f.account WHERE f.role = 'inbox' AND m.flags & 1 = 0 GROUP BY a.id, m.tab",
        )?;
        let rows = query.query_map([], |r| {
            Ok(TabNews {
                account: r.get(0)?,
                tab: Tab::from_number(r.get(1)?),
                unread: r.get(2)?,
                new: 0,
                latest: 0,
                from: Vec::new(),
            })
        })?;
        let mut all = rows.collect::<rusqlite::Result<Vec<_>>>()?;
        let place: HashMap<(String, Tab), usize> =
            all.iter().enumerate().map(|(i, n)| ((n.account.clone(), n.tab), i)).collect();
        let mut query = self.db.prepare_cached(
            "SELECT a.email, m.tab, m.date, m.from_name, m.from_address FROM messages m JOIN folders f ON f.id = m.folder
             JOIN accounts a ON a.id = f.account
             WHERE f.role = 'inbox' AND m.flags & 1 = 0 AND m.date > ?1 ORDER BY m.date DESC LIMIT 1000",
        )?;
        let mut rows = query.query([seen.iter().min()])?;
        while let Some(r) = rows.next()? {
            let (tab, date) = (Tab::from_number(r.get(1)?), r.get::<_, i64>(2)?);
            if date <= seen[usize::from(tab.number())] {
                continue;
            }
            let Some(news) = place.get(&(r.get(0)?, tab)).and_then(|i| all.get_mut(*i)) else { continue };
            news.new += 1;
            news.latest = news.latest.max(date);
            let (name, address): (String, String) = (r.get(3)?, r.get(4)?);
            let name = if name.is_empty() { address } else { name };
            if news.from.len() < MOST_NAMES && !news.from.contains(&name) {
                news.from.push(name);
            }
        }
        Ok(all)
    }

    /// Someone looks at this tab now, so what is in it is no longer new.
    pub fn saw_tab(&self, tab: Tab, now: i64) -> Result<()> {
        self.set_setting(&seen_key(tab), &now.to_string())
    }
}

fn seen_key(tab: Tab) -> String {
    format!("tab {} seen", tab.number())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tab(from: &str, subject: &str, text: &str, bulk: bool) -> Tab {
        tab_of(&Signs { from, subject, text, bulk, ..Signs::default() })
    }

    #[test]
    fn people_come_first() {
        assert_eq!(tab("omar@example.com", "The draft budget", "Version two is attached.", false), Tab::Primary);
        assert_eq!(tab("priya@example.com", "Is the sale still on?", "I saw a discount", false), Tab::Primary);
        assert_eq!(tab("", "", "", false), Tab::Primary);
    }

    #[test]
    fn networks_of_people_are_social() {
        assert_eq!(tab("notify@facebookmail.com", "Emma tagged you", "", true), Tab::Social);
        assert_eq!(tab("messages-noreply@linkedin.com", "You have 3 new invitations", "", true), Tab::Social);
        assert_eq!(tab("no-reply@mail.instagram.com", "See what Sam shared", "", true), Tab::Social);
        assert_eq!(tab("sam@notlinkedin.com", "Hello", "", false), Tab::Primary);
        assert_eq!(tab("security@facebookmail.com", "123456 is your code", "", true), Tab::Updates);
    }

    #[test]
    fn offers_are_told_from_reports() {
        assert_eq!(tab("hello@fern.example", "Winter linen, 30% off until Sunday", "Shop now", true), Tab::Promotions);
        assert_eq!(tab("news@kettle.example", "Twelve books of the year", "Have a look", true), Tab::Promotions);
        let end = "Notes on paper. You get this because of your subscription. Change your account or its status.";
        assert_eq!(tab("hello@notes.example", "Issue 48: small tools", end, true), Tab::Promotions);
        assert_eq!(tab("info@bank.example", "Hello", "Your invoice has its due date tomorrow", true), Tab::Updates);
        assert_eq!(tab("no-reply@bank.example", "Your statement is ready", "Log in to see it", true), Tab::Updates);
        assert_eq!(tab("no-reply@rail.example", "Reminder: your booking on 14 January", "", false), Tab::Updates);
        assert_eq!(tab("noreply@shop.example", "Your order has shipped", "Save 10% next time", true), Tab::Updates);
        let receipt =
            Signs { from: "a@b.example", subject: "Thanks", tag: Tag::Receipt, bulk: true, ..Signs::default() };
        assert_eq!(tab_of(&receipt), Tab::Updates);
    }

    #[test]
    fn talk_among_many_is_a_forum() {
        let list =
            Signs { from: "ada@example.com", subject: "[dev] Re: Plans", talk: true, bulk: true, ..Signs::default() };
        assert_eq!(tab_of(&list), Tab::Forums);
        assert_eq!(tab("garden@googlegroups.com", "Seeds", "", true), Tab::Forums);
    }

    #[test]
    fn numbers_stay_what_they_are() {
        for tab in Tab::ALL {
            assert_eq!(Tab::from_number(tab.number()), tab);
        }
        assert_eq!(Tab::from_number(99), Tab::Primary);
        assert_eq!(plain("50% Off, today!"), " 50 % off today ");
    }
}
