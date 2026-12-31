//! A letter and what can be made of it, without any window: answers, the mail
//! that goes out, recipients as they were typed, and the copy kept on disk.

use super::pictures::Ready;
use crate::present;
use crate::shared::Shared;
use denlomail_core::send::{self, Draft, Inline, forward_subject, reply_subject};
use denlomail_core::store::Message;
use denlomail_engine::Outgoing;
use std::path::PathBuf;
use std::rc::Rc;

/// Most mail servers take no more than this.
pub const LARGEST: u64 = 18_000_000;
/// How much of the mail below is repeated.
const LONGEST_QUOTE: usize = 100_000;
const LARGEST_QUOTED_PAGE: usize = 2_000_000;
const FORWARDED: &str = "---------- Forwarded mail ----------";

/// A mail being written, as it was left.
#[derive(Clone, Default)]
pub struct Letter {
    pub title: String,
    pub from: String,
    /// Recipients, subject, what it answers. Its text and html are what was
    /// written, without the quoted mail.
    pub draft: Draft,
    pub files: Vec<PathBuf>,
    /// The mail whose files go along, and how many.
    pub files_of: Option<(i64, usize)>,
    /// The draft it was opened from, which goes once it is sent.
    pub draft_of: Option<i64>,
    /// The mail below the answer: the line above it, its html and its text.
    pub quoted: Option<Rc<(String, String, String)>>,
    /// Name, kind and size of the files of `files_of`.
    pub forwarded: Vec<(String, String, u64)>,
    /// Pictures that stand in the text.
    pub pictures: Vec<InText>,
    /// Which sending this is, so that undoing it can be told apart.
    pub number: u64,
    /// Already something of the person's own, so closing it keeps it.
    pub keep: bool,
    /// Why it came back.
    pub trouble: String,
}

/// A picture of the text: what the text calls it and where it came from.
#[derive(Clone)]
pub struct InText {
    pub key: String,
    pub path: PathBuf,
    pub ready: Option<Rc<Ready>>,
}

/// "Name <a@example.com>", quoted where a name needs it.
pub fn written(name: &str, address: &str) -> String {
    let name = name.trim();
    if name.is_empty() || name == address {
        return address.to_owned();
    }
    let plain = !name.contains([',', ';', '<', '>', '@', '"', '(', ')', '[', ']', ':', '\\', '.']);
    if plain {
        format!("{name} <{address}>")
    } else {
        format!("\"{}\" <{address}>", name.replace('\\', "\\\\").replace('"', "\\\""))
    }
}

/// Someone a mail goes to. A wrong address is kept as typed, with `valid` off.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Person {
    pub name: String,
    pub address: String,
    pub valid: bool,
}

impl Person {
    pub fn new(typed: &str) -> Person {
        let typed = typed.trim();
        match send::named(typed).into_iter().next() {
            Some((name, address)) if is_address(&address) => Person { name, address, valid: true },
            _ => Person { name: String::new(), address: typed.to_owned(), valid: false },
        }
    }

    pub fn written(&self) -> String {
        if self.valid { written(&self.name, &self.address) } else { self.address.clone() }
    }
}

/// Whether this is a whole address and not the beginning of one.
pub fn is_address(text: &str) -> bool {
    let Some((local, domain)) = text.split_once('@') else { return false };
    !local.is_empty()
        && !domain.contains('@')
        && !text.contains(char::is_whitespace)
        && domain.rsplit_once('.').is_some_and(|(host, end)| !host.is_empty() && end.len() > 1)
}

/// Splits what was typed at commas, semicolons and line ends that aren't inside
/// a name: the finished pieces and what is still being typed.
pub fn split_typed(text: &str) -> (Vec<String>, String) {
    let (mut done, mut piece) = (Vec::new(), String::new());
    let (mut quoted, mut angle, mut escaped) = (false, false, false);
    for c in text.chars() {
        match c {
            _ if escaped => escaped = false,
            '\\' if quoted => escaped = true,
            '"' => quoted = !quoted,
            '<' if !quoted => angle = true,
            '>' if !quoted => angle = false,
            ',' | ';' | '\n' | '\t' if !quoted && !angle => {
                let words: Vec<&str> = piece.split_whitespace().collect();
                if words.len() > 1 && words.iter().all(|w| is_address(w)) {
                    done.extend(words.iter().map(|w| (*w).to_owned()));
                } else if !words.is_empty() {
                    done.push(piece.trim().to_owned());
                }
                piece.clear();
                continue;
            }
            _ => {}
        }
        piece.push(c);
    }
    let words: Vec<&str> = piece.split_whitespace().collect();
    // Several addresses with only spaces between them, as pasted from a sheet.
    if words.len() > 1 && words.iter().all(|w| is_address(w)) {
        done.extend(words.iter().map(|w| (*w).to_owned()));
        piece.clear();
    } else if piece.ends_with(' ') {
        let one = piece.trim();
        if is_address(one) || (one.ends_with('>') && Person::new(one).valid) {
            done.push(one.to_owned());
            piece.clear();
        }
    }
    (done, piece.trim_start().to_owned())
}

/// Everything in a list, finished or not.
pub fn people_in(list: &str) -> Vec<Person> {
    let (done, rest) = split_typed(list);
    let rest = Some(rest.trim().to_owned()).filter(|r| !r.is_empty());
    done.into_iter().chain(rest).map(|one| Person::new(&one)).collect()
}

pub fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// Pictures of the mail below are not fetched, so their places are left out.
fn without_own_pictures(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut rest = html;
    while let Some(start) = rest.find("<img") {
        let tag = &rest[start..];
        let mut quote = None;
        let end = tag.char_indices().find_map(|(i, c)| match (quote, c) {
            (None, '>') => Some(i + 1),
            (None, '"' | '\'') => {
                quote = Some(c);
                None
            }
            (Some(q), c) if q == c => {
                quote = None;
                None
            }
            _ => None,
        });
        let end = end.unwrap_or(tag.len());
        out.push_str(&rest[..start]);
        if !tag[..end].contains("cid:") {
            out.push_str(&tag[..end]);
        }
        rest = &tag[end..];
    }
    out.push_str(rest);
    out
}

/// The text of a mail, shortened to what is worth repeating.
fn shortened(text: &str) -> &str {
    let text = text.trim_end();
    &text[..text.floor_char_boundary(LONGEST_QUOTE)]
}

fn page_of(message: &Message) -> String {
    match &message.html {
        Some(html) if html.len() <= LARGEST_QUOTED_PAGE => without_own_pictures(&denlomail_page::clean(html)),
        _ => format!("<div style=\"white-space:pre-wrap\">{}</div>", escape(shortened(&message.text))),
    }
}

fn signature_page(signature: &str) -> String {
    let lines: String = signature
        .trim_end()
        .lines()
        .map(|line| if line.is_empty() { "<p><br></p>".to_owned() } else { format!("<p>{}</p>", escape(line)) })
        .collect();
    format!("<p><br></p><p><br></p>{lines}")
}

/// Puts the signature under a letter that has no text of its own yet.
pub fn begin(letter: &mut Letter, signature: &str) {
    if signature.trim().is_empty() || letter.draft.html.is_some() {
        return;
    }
    let mut page = signature_page(signature);
    if !letter.draft.text.is_empty() {
        let text: String = letter.draft.text.lines().map(|l| format!("<p>{}</p>", escape(l))).collect();
        page = format!("{text}{page}");
    }
    letter.draft.html = Some(page);
}

pub fn answer(message: &Message, all: bool, shared: &Shared) -> Letter {
    answer_as(message, all, &shared.my_addresses(), &shared.choices.signature)
}

fn answer_as(message: &Message, all: bool, mine: &[&str], signature: &str) -> Letter {
    let s = &message.summary;
    let is_me = |a: &str| mine.iter().any(|m| m.eq_ignore_ascii_case(a));
    let from = written(&s.from_name, &s.from_address);
    let list = |people: &[(String, String)], skip: &[&str]| -> Vec<String> {
        people
            .iter()
            .filter(|(_, a)| !is_me(a) && !skip.iter().any(|s| s.eq_ignore_ascii_case(a)))
            .map(|(n, a)| written(n, a))
            .collect()
    };
    // Answering one's own mail goes to whom it went.
    let own = is_me(&s.from_address);
    let to = if own { list(&message.to, &[]).join(", ") } else { from.clone() };
    let cc = match all {
        true if own => list(&message.cc, &[]).join(", "),
        true => {
            let mut cc = list(&message.to, &[&s.from_address]);
            cc.extend(list(&message.cc, &[&s.from_address]));
            cc.join(", ")
        }
        false => String::new(),
    };
    let who = present::called(&s.from_name, &s.from_address);
    let line = format!("On {}, {who} wrote:", present::long_time(s.date));
    let text: String = shortened(&message.text).lines().map(|l| format!("> {l}\n")).collect();
    let mut letter = Letter {
        title: if all { "Reply to all" } else { "Reply" }.into(),
        from: s.account.clone(),
        draft: Draft {
            to,
            cc,
            subject: reply_subject(&s.subject),
            in_reply_to: message.message_id.clone(),
            references: message.references.clone(),
            ..Default::default()
        },
        quoted: Some(Rc::new((line, page_of(message), text))),
        ..Default::default()
    };
    begin(&mut letter, signature);
    letter
}

#[allow(clippy::type_complexity)]
fn files_of(message: &Message) -> (Option<(i64, usize)>, Vec<(String, String, u64)>) {
    let files: Vec<_> =
        message.attachments.iter().filter(|a| !a.inline).map(|a| (a.name.clone(), a.kind.clone(), a.size)).collect();
    ((!files.is_empty()).then_some((message.summary.id, files.len())), files)
}

pub fn pass_on(message: &Message, shared: &Shared) -> Letter {
    pass_on_as(message, &shared.choices.signature)
}

fn pass_on_as(message: &Message, signature: &str) -> Letter {
    let s = &message.summary;
    let to: Vec<String> = message.to.iter().map(|(n, a)| written(n, a)).collect();
    let head = format!(
        "{FORWARDED}\nFrom: {}\nDate: {}\nSubject: {}\nTo: {}",
        written(&s.from_name, &s.from_address),
        present::long_time(s.date),
        s.subject,
        if to.is_empty() { s.recipients.clone() } else { to.join(", ") },
    );
    let (files_of, forwarded) = files_of(message);
    let mut letter = Letter {
        title: "Forward".into(),
        from: s.account.clone(),
        draft: Draft { subject: forward_subject(&s.subject), ..Default::default() },
        quoted: Some(Rc::new((head, page_of(message), shortened(&message.text).to_owned()))),
        files_of,
        forwarded,
        ..Default::default()
    };
    begin(&mut letter, signature);
    letter
}

/// A draft from the server, to go on with.
pub fn go_on(message: &Message) -> Letter {
    let s = &message.summary;
    let list = |people: &[(String, String)]| people.iter().map(|(n, a)| written(n, a)).collect::<Vec<_>>().join(", ");
    let (files_of, forwarded) = files_of(message);
    // Its pictures can't be fetched back, so the old draft has to stay.
    let has_pictures = message.attachments.iter().any(|a| a.inline);
    Letter {
        title: "Draft".into(),
        from: s.account.clone(),
        draft: Draft {
            to: list(&message.to),
            cc: list(&message.cc),
            subject: s.subject.clone(),
            text: message.text.clone(),
            html: message.html.as_deref().map(without_own_pictures),
            in_reply_to: message.references.last().cloned(),
            references: message.references.clone(),
            ..Default::default()
        },
        files_of,
        forwarded,
        draft_of: (!has_pictures).then_some(s.id),
        trouble: if has_pictures {
            "The pictures in this draft could not be taken over. The draft itself is kept.".into()
        } else {
            String::new()
        },
        ..Default::default()
    }
}

/// The mail as it goes out: what was written, then the mail below.
pub fn outgoing(letter: &Letter) -> Outgoing {
    let mut draft = letter.draft.clone();
    let mut html = draft.html.take().unwrap_or_default();
    draft.inline = letter
        .pictures
        .iter()
        .filter(|p| html.contains(&format!("cid:{}\"", p.key)))
        .filter_map(|p| Some((p, p.ready.as_ref()?)))
        .map(|(p, r)| Inline {
            cid: p.key.clone(),
            name: r.name.clone(),
            kind: r.kind.into(),
            content: r.bytes.clone(),
        })
        .collect();
    draft.text = draft.text.trim_end().to_owned();
    if let Some((line, page, text)) = letter.quoted.as_deref() {
        if line.starts_with(FORWARDED) {
            let head: Vec<String> = line.lines().map(escape).collect();
            html.push_str(&format!("<br><div>{}</div><br>\n<div>{page}</div>\n", head.join("<br>")));
            draft.text = format!("{}\n\n{line}\n\n{text}", draft.text);
        } else {
            html.push_str(&format!(
                "<br><div>{}</div>\n<blockquote type=\"cite\" style=\"margin:0 0 0 .8ex;\
                 border-left:1px solid #ccc;padding-left:1ex\">{page}</blockquote>\n",
                escape(line)
            ));
            draft.text = format!("{}\n\n{line}\n{text}", draft.text);
        }
    }
    draft.html = Some(html);
    Outgoing {
        from: letter.from.clone(),
        draft,
        files: letter.files.clone(),
        files_of: letter.files_of.map(|(id, _)| id),
    }
}

/// Everything that goes along, in bytes.
pub fn size_of(letter: &Letter, html: &str) -> u64 {
    let files: u64 = letter.files.iter().map(|p| std::fs::metadata(p).map_or(0, |m| m.len())).sum();
    let forwarded: u64 = letter.forwarded.iter().map(|f| f.2).sum();
    let pictures: u64 = letter
        .pictures
        .iter()
        .filter(|p| html.contains(&format!("cid:{}\"", p.key)))
        .filter_map(|p| p.ready.as_ref())
        .map(|r| r.bytes.len() as u64)
        .sum();
    files + forwarded + pictures
}

/// Why it can't be sent, in words.
pub fn not_ready(people: &[Person], size: u64) -> Option<String> {
    if let Some(wrong) = people.iter().find(|p| !p.valid) {
        return Some(format!("\u{201c}{}\u{201d} is not a complete address.", wrong.address));
    }
    if people.is_empty() {
        return Some("Add someone to send this to.".into());
    }
    (size > LARGEST).then(|| "The files are too large. Most mail servers take at most 18 MB.".into())
}

/// Pieces one after another, each with its length in front.
fn push(out: &mut String, piece: &str) {
    out.push_str(&format!("{}:{piece}", piece.len()));
}

fn take<'a>(rest: &mut &'a str) -> Option<&'a str> {
    let (length, after) = rest.split_once(':')?;
    let length: usize = length.parse().ok()?;
    let piece = after.get(..length)?;
    *rest = &after[length..];
    Some(piece)
}

fn take_list<'a>(rest: &mut &'a str) -> Option<Vec<&'a str>> {
    let count: usize = take(rest)?.parse().ok()?;
    (0..count.min(10_000)).map(|_| take(rest)).collect()
}

fn push_list(out: &mut String, list: &[String]) {
    push(out, &list.len().to_string());
    list.iter().for_each(|piece| push(out, piece));
}

/// The letter as words, to keep it over a restart.
pub fn keep(letter: &Letter) -> String {
    let d = &letter.draft;
    let mut out = String::new();
    let number = |n: Option<i64>| n.map(|n| n.to_string()).unwrap_or_default();
    for piece in [
        "1",
        &letter.title,
        &letter.from,
        &d.to,
        &d.cc,
        &d.bcc,
        &d.subject,
        &d.text,
        d.html.as_deref().unwrap_or_default(),
        d.in_reply_to.as_deref().unwrap_or_default(),
        &number(letter.files_of.map(|f| f.0)),
        &number(letter.draft_of),
    ] {
        push(&mut out, piece);
    }
    push_list(&mut out, &d.references);
    let path = |p: &PathBuf| p.to_string_lossy().into_owned();
    push_list(&mut out, &letter.files.iter().map(path).collect::<Vec<_>>());
    let quoted = letter.quoted.as_deref().map(|q| vec![q.0.clone(), q.1.clone(), q.2.clone()]);
    push_list(&mut out, &quoted.unwrap_or_default());
    let pictures: Vec<String> = letter.pictures.iter().flat_map(|p| [p.key.clone(), path(&p.path)]).collect();
    push_list(&mut out, &pictures);
    let forwarded: Vec<String> =
        letter.forwarded.iter().flat_map(|f| [f.0.clone(), f.1.clone(), f.2.to_string()]).collect();
    push_list(&mut out, &forwarded);
    out
}

pub fn keep_all(letters: &[&Letter]) -> String {
    let mut out = String::new();
    if !letters.is_empty() {
        push_list(&mut out, &letters.iter().map(|l| keep(l)).collect::<Vec<_>>());
    }
    out
}

pub fn kept_all(text: &str) -> Vec<Letter> {
    let mut rest = text;
    take_list(&mut rest).unwrap_or_default().into_iter().filter_map(kept).collect()
}

/// The reverse of [`keep`]; `None` for anything else.
pub fn kept(text: &str) -> Option<Letter> {
    let mut rest = text;
    if take(&mut rest)? != "1" {
        return None;
    }
    let mut next = || take(&mut rest).map(str::to_owned);
    let (title, from) = (next()?, next()?);
    let mut draft =
        Draft { to: next()?, cc: next()?, bcc: next()?, subject: next()?, text: next()?, ..Default::default() };
    let some = |s: String| Some(s).filter(|s| !s.is_empty());
    draft.html = some(next()?);
    draft.in_reply_to = some(next()?);
    let (files_of, draft_of) = (next()?.parse::<i64>().ok(), next()?.parse::<i64>().ok());
    draft.references = take_list(&mut rest)?.into_iter().map(str::to_owned).collect();
    let files = take_list(&mut rest)?.into_iter().map(PathBuf::from).collect();
    let quoted = match take_list(&mut rest)?.as_slice() {
        [a, b, c] => Some(Rc::new(((*a).to_owned(), (*b).to_owned(), (*c).to_owned()))),
        _ => None,
    };
    let pictures = take_list(&mut rest)?
        .as_chunks::<2>()
        .0
        .iter()
        .map(|p| InText { key: p[0].to_owned(), path: p[1].into(), ready: None })
        .collect();
    let forwarded: Vec<_> = take_list(&mut rest)?
        .as_chunks::<3>()
        .0
        .iter()
        .map(|f| (f[0].to_owned(), f[1].to_owned(), f[2].parse().unwrap_or(0)))
        .collect();
    Some(Letter {
        title,
        from,
        draft,
        files,
        files_of: files_of.map(|id| (id, forwarded.len())),
        draft_of,
        quoted,
        forwarded,
        pictures,
        keep: true,
        ..Default::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use denlomail_core::parse::Attachment;
    use denlomail_core::store::{Flags, Summary};

    fn message() -> Message {
        let person = |n: &str, a: &str| (n.to_owned(), a.to_owned());
        Message {
            summary: Summary {
                id: 7,
                account: "me@example.com".into(),
                folder: "Inbox".into(),
                subject: "Plan".into(),
                from_name: "Sam Lee".into(),
                from_address: "sam@example.com".into(),
                date: 1_700_000_000,
                flags: Flags::default(),
                snippet: String::new(),
                files: 1,
                recipients: String::new(),
                thread: String::new(),
                count: 1,
                people: Vec::new(),
                mails: vec![7],
                tag: Default::default(),
                bulk: false,
                cover: None,
                attached: Vec::new(),
                labels: Vec::new(),
            },
            message_id: Some("a@example.com".into()),
            text: "Hello\nthere".into(),
            html: Some("<p>Hello<img src=\"cid:x\"><script>bad()</script></p>".into()),
            attachments: vec![Attachment {
                name: "a.pdf".into(),
                kind: "application/pdf".into(),
                size: 10,
                inline: false,
                cid: None,
            }],
            partial: false,
            to: vec![person("Me", "me@example.com"), person("Kim", "kim@example.com")],
            cc: vec![person("Lee, Jo", "jo@example.com")],
            references: vec!["z@example.com".into()],
        }
    }

    #[test]
    fn typed_lists_become_people() {
        let split = |t: &str| split_typed(t);
        assert_eq!(split("a@example.com, b"), (vec!["a@example.com".into()], "b".into()));
        assert_eq!(split("a@example.com "), (vec!["a@example.com".into()], String::new()));
        assert_eq!(split("Sam "), (vec![], "Sam ".into()));
        assert_eq!(split("\"Lee, Jo\" <jo@example.com>;").0, vec!["\"Lee, Jo\" <jo@example.com>".to_owned()]);
        assert_eq!(split("a@example.com b@example.com\n").0.len(), 2);
        assert_eq!(split("a@example.com b@example.com").0.len(), 2);
        let people = people_in("\"Lee, Jo\" <jo@example.com>, wrong");
        assert_eq!(people[0].name, "Lee, Jo");
        assert!(people[0].valid && !people[1].valid);
        assert_eq!(Person::new(&people[0].written()), people[0]);
        assert!(!is_address("a@example") && !is_address("@example.com"));
    }

    #[test]
    fn answers_and_forwards() {
        let mine = ["me@example.com"];
        let letter = answer_as(&message(), true, &mine, "Alex");
        assert_eq!(letter.draft.to, "Sam Lee <sam@example.com>");
        assert_eq!(letter.draft.cc, "Kim <kim@example.com>, \"Lee, Jo\" <jo@example.com>");
        assert_eq!(letter.draft.subject, "Re: Plan");
        assert!(letter.draft.html.as_deref().is_some_and(|h| h.contains("<p>Alex</p>")));
        let (line, page, text) = letter.quoted.as_deref().expect("quoted");
        assert!(line.starts_with("On ") && line.ends_with("Sam Lee wrote:"));
        assert!(!page.contains("script") && !page.contains("cid:"));
        assert_eq!(text, "> Hello\n> there\n");
        let out = outgoing(&letter);
        assert!(out.draft.html.as_deref().is_some_and(|h| h.contains("<blockquote type=\"cite\"")));
        assert!(out.draft.text.contains("wrote:\n> Hello"));

        let forward = pass_on_as(&message(), "");
        assert_eq!((forward.files_of, forward.forwarded.len()), (Some((7, 1)), 1));
        let out = outgoing(&forward);
        assert!(out.draft.text.contains("Subject: Plan\nTo: Me <me@example.com>"));
        assert_eq!(out.files_of, Some(7));

        let draft = go_on(&message());
        assert_eq!(draft.draft_of, Some(7));
        assert_eq!(draft.draft.to, "Me <me@example.com>, Kim <kim@example.com>");
    }

    #[test]
    fn nothing_wrong_is_sent() {
        assert!(not_ready(&[], 0).is_some());
        assert!(not_ready(&[Person::new("nobody")], 0).is_some_and(|w| w.contains("nobody")));
        assert!(not_ready(&[Person::new("a@example.com")], LARGEST + 1).is_some());
        assert!(not_ready(&[Person::new("a@example.com")], 5).is_none());
    }

    #[test]
    fn a_kept_letter_comes_back() {
        let mut letter = pass_on_as(&message(), "");
        letter.draft.to = "ü@example.com".into();
        letter.files.push("/tmp/a b".into());
        letter.pictures.push(InText { key: "p-1".into(), path: "/x.png".into(), ready: None });
        let back = kept(&keep(&letter)).expect("readable");
        assert_eq!((back.draft.to, back.draft.subject), (letter.draft.to.clone(), letter.draft.subject.clone()));
        assert_eq!((back.files, back.files_of), (letter.files.clone(), letter.files_of));
        assert_eq!(back.quoted, letter.quoted);
        assert_eq!(back.pictures.len(), 1);
        assert!(kept("").is_none() && kept("1:1999999:x").is_none() && kept("nonsense").is_none());
        assert_eq!(kept_all(&keep_all(&[&letter, &letter])).len(), 2);
        assert!(keep_all(&[]).is_empty() && kept_all("9999999999:x").is_empty());
    }
}
