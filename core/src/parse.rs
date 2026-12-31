//! From the raw message to what is stored and shown.

use crate::html;
use crate::tabs::{Signs, Tab, tab_of};
use mail_parser::{AddressList, Message, MessageParser, MessagePart, TextList};
use serde::{Deserialize, Serialize};

pub use crate::html::text_of;

const LONGEST_TEXT: usize = 512 * 1024;
const SNIPPET: usize = 160;

/// Longer HTML is cut; no real mail comes near it.
const LONGEST_HTML: usize = 4 * 1024 * 1024;
/// How many ids of earlier mails are kept: the first one and the latest.
const MOST_REFERENCES: usize = 40;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Attachment {
    pub name: String,
    pub kind: String,
    pub size: u64,
    /// A picture the HTML shows in its text, so it isn't listed as a file.
    #[serde(default)]
    pub inline: bool,
    /// The name the HTML calls it by, after "cid:".
    #[serde(default)]
    pub cid: Option<String>,
}

/// What a mail is about, when that is clear.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Tag {
    #[default]
    None,
    Receipt,
    Ticket,
    Newsletter,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Parsed {
    pub message_id: Option<String>,
    pub subject: String,
    pub from_name: String,
    pub from_address: String,
    /// Everyone it went to, as "Name <address>, ...".
    pub to: String,
    /// Seconds since 1970, from the sender's own clock.
    pub date: Option<i64>,
    pub text: String,
    pub html: Option<String>,
    pub attachments: Vec<Attachment>,
    pub snippet: String,
    /// The same people as `to`, one by one.
    pub to_list: Vec<(String, String)>,
    pub cc_list: Vec<(String, String)>,
    /// Ids of the mails before this one in its conversation, oldest first.
    pub references: Vec<String>,
    pub in_reply_to: Option<String>,
    /// Sent to many, as its headers say.
    pub bulk: bool,
    pub tag: Tag,
    /// The source of the first picture in the HTML that is worth showing.
    pub cover: Option<String>,
    /// The tab of the inbox it fits into.
    pub tab: Tab,
}

/// Never fails: a message nobody can read still shows up as an empty one.
pub fn parse(raw: &[u8]) -> Parsed {
    let Some(message) = MessageParser::default().parse(raw) else {
        return Parsed::default();
    };
    let sender = message.from().and_then(|from| from.first());
    let to_list = people(message.to());
    let cc_list = people(message.cc());
    let to = to_list
        .iter()
        .chain(&cc_list)
        .map(|(name, address)| match name.as_str() {
            "" => address.clone(),
            name => format!("{name} <{address}>"),
        })
        .collect::<Vec<_>>()
        .join(", ");
    // `html_bodies` also turns plain text into HTML; only keep the real thing.
    let mut html = message
        .html_body()
        .any(|part| part.is_content_type("text", "html"))
        .then(|| message.html_bodies().collect::<Vec<_>>().join("\n"));
    if let Some(html) = &mut html {
        cut(html, LONGEST_HTML);
    }
    let readable = html.as_deref().map(text_of).unwrap_or_default();
    let written = message.text_body().any(|p| p.is_text() && !p.is_content_type("text", "html"));
    let mut text =
        if written || html.is_none() { message.text_bodies().collect::<Vec<_>>().join("\n") } else { readable.clone() };
    cut(&mut text, LONGEST_TEXT);
    let attachments = attachments(&message, html.as_deref());
    let subject = one_line(message.subject().unwrap_or_default());
    let from_address = sender.and_then(|s| s.address()).map(one_line).unwrap_or_default();
    let headers = message.headers();
    let list = headers.get("List-Id").is_some() || headers.get("List-Unsubscribe").is_some();
    let precedence = headers.get("Precedence").and_then(|h| h.value().as_text()).unwrap_or_default();
    let bulk = list || ["bulk", "list", "junk"].iter().any(|p| precedence.trim().eq_ignore_ascii_case(p));
    let looked = html.as_deref().map(html::look).unwrap_or_default();
    let mut references = ids(message.references());
    if references.len() > MOST_REFERENCES {
        references.drain(1..=references.len() - MOST_REFERENCES);
    }
    let tag = match looked.tag {
        Tag::None => tag_by_words(&subject, &from_address, bulk, list),
        tag => tag,
    };
    // Lists that people can write to say where, and those that don't say "NO".
    let post = headers.get("List-Post").is_some_and(|h| String::from_utf8_lossy(h.raw_value()).contains("mailto:"));
    let talk = post || headers.get("Mailing-List").is_some();
    let tab = tab_of(&Signs { from: &from_address, subject: &subject, text: &text, tag, bulk, talk });
    Parsed {
        message_id: message.message_id().filter(|id| id.len() <= 512).map(str::to_owned),
        from_name: sender.and_then(|s| s.name()).map(one_line).unwrap_or_default(),
        from_address,
        to,
        date: message.date().map(|d| d.to_timestamp()),
        snippet: match html.as_deref().map(html::preview_of) {
            Some(words) if !words.is_empty() => snippet(&words),
            _ => snippet(&text),
        },
        subject,
        text,
        html,
        attachments,
        to_list,
        cc_list,
        references,
        in_reply_to: ids(message.in_reply_to()).into_iter().next(),
        bulk,
        tag,
        cover: looked.cover,
        tab,
    }
}

fn people(list: Option<AddressList>) -> Vec<(String, String)> {
    let Some(list) = list else { return Vec::new() };
    list.mailboxes()
        .filter_map(|m| Some((m.name().map(one_line).unwrap_or_default(), one_line(m.address()?))))
        .take(200)
        .collect()
}

fn ids(list: Option<TextList>) -> Vec<String> {
    let all = list.into_iter().flat_map(|list| list.iter());
    all.filter(|id| !id.is_empty() && id.len() <= 512).map(str::to_owned).collect()
}

/// The parts that are files or pictures. A picture that stands between texts
/// counts as part of the body to the parser, so it is added here.
fn parts<'m>(message: &'m Message) -> impl Iterator<Item = MessagePart<'m>> {
    let attached: Vec<_> = message.attachments().map(|p| p.id()).collect();
    let shown = message.html_body().filter(move |p| !p.is_text() && !attached.contains(&p.id()));
    message.attachments().chain(shown)
}

fn attachments(message: &Message, html: Option<&str>) -> Vec<Attachment> {
    parts(message)
        .map(|part| {
            let kind = part
                .content_type()
                .map(|t| format!("{}/{}", t.ctype(), t.subtype().unwrap_or("*")).to_ascii_lowercase())
                .unwrap_or_default();
            let cid = part.content_id().map(|id| id.trim_matches(['<', '>', ' ']).to_owned());
            let cid = cid.filter(|id| !id.is_empty() && id.len() <= 512);
            let inline =
                kind.starts_with("image/") && cid.as_deref().zip(html).is_some_and(|(cid, html)| refers_to(html, cid));
            Attachment {
                name: part
                    .attachment_name()
                    .map(one_line)
                    .or_else(|| part.nested()?.subject().map(|s| format!("{}.eml", one_line(s))))
                    .unwrap_or_else(|| "unnamed".into()),
                kind,
                size: part.decoded_len() as u64,
                inline,
                cid,
            }
        })
        .collect()
}

/// Whether the HTML shows the part with this content id.
fn refers_to(html: &str, cid: &str) -> bool {
    let escaped = cid.replace('@', "%40");
    [cid, &escaped].iter().any(|id| html.contains(&format!("cid:{id}")))
}

/// Careful: only mail that was clearly sent by a system is judged by its words.
fn tag_by_words(subject: &str, from: &str, bulk: bool, list: bool) -> Tag {
    let local = from.split('@').next().unwrap_or_default().to_ascii_lowercase().replace(['-', '_', '.'], "");
    let system = bulk || local.contains("noreply") || local.contains("donotreply");
    let subject = subject.to_lowercase();
    let words = format!(" {} ", subject.split(|c: char| !c.is_alphanumeric()).collect::<Vec<_>>().join(" "));
    let says = |phrases: &[&str]| system && phrases.iter().any(|p| words.contains(&format!(" {p} ")));
    if says(&[
        "ticket",
        "tickets",
        "e ticket",
        "boarding pass",
        "itinerary",
        "your reservation",
        "booking confirmation",
    ]) {
        Tag::Ticket
    } else if says(&["receipt", "invoice", "order confirmation", "your order", "payment received"]) {
        Tag::Receipt
    } else if list {
        Tag::Newsletter
    } else {
        Tag::None
    }
}

/// The attachments with their contents, for making small pictures of them.
pub(crate) fn pictures(raw: &[u8]) -> Vec<(usize, Attachment, Vec<u8>)> {
    let Some(message) = MessageParser::default().parse(raw) else { return Vec::new() };
    let html = message.html_bodies().collect::<Vec<_>>().join("\n");
    let described = attachments(&message, Some(&html));
    let all = parts(&message).zip(described).enumerate();
    let pictures = all.filter(|(_, (_, a))| a.kind.starts_with("image/")).take(40);
    pictures.map(|(index, (part, a))| (index, a, part.decoded().into_owned())).collect()
}

/// The content of the attachment at this place in [`Parsed::attachments`].
pub fn attachment(raw: &[u8], index: usize) -> Option<Vec<u8>> {
    let message = MessageParser::default().parse(raw)?;
    let found = parts(&message).nth(index)?.decoded().into_owned();
    Some(found)
}

fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn snippet(text: &str) -> String {
    let mut out = String::with_capacity(SNIPPET + 24);
    // Addresses fill a preview and tell nothing.
    let address = |w: &str| {
        let w = w.trim_start_matches(['<', '(', '[']);
        w.starts_with("http://") || w.starts_with("https://")
    };
    // What follows was said in the mail before.
    let text = quoted_from(text).map_or(text, |at| &text[..at]);
    for word in text.split_whitespace().filter(|w| !address(w)) {
        if out.len() + word.len() > SNIPPET {
            if out.is_empty() {
                out.push_str(word);
                cut(&mut out, SNIPPET);
            }
            break;
        }
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(word);
    }
    out
}

/// Where "On Monday, Emma wrote:" begins, unless the mail starts with it.
fn quoted_from(text: &str) -> Option<usize> {
    text.match_indices("On ").map(|(at, _)| at).find(|at| {
        let line: String = text[*at..].chars().take(160).collect();
        let before = text[..*at].trim_end();
        // A sentence can hold these words, too, but not the colon after them.
        !before.is_empty()
            && line
                .split_once(" wrote:")
                .is_some_and(|(who, _)| !who[3..].contains(['.', '!', '?']) || who.contains('@'))
    })
}

/// Shortens at a character boundary.
fn cut(text: &mut String, longest: usize) {
    text.truncate(text.floor_char_boundary(longest));
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIXED: &str = "From: =?UTF-8?Q?J=C3=B6rg?= <joerg@example.com>\r\n\
        To: Me <me@example.com>, you@example.com\r\nCc: them@example.com\r\n\
        Subject: Invoice\r\n for\tDecember\r\nMessage-ID: <1@example.com>\r\n\
        Date: Wed, 30 Dec 2026 04:30:00 +0000\r\nMIME-Version: 1.0\r\n\
        Content-Type: multipart/mixed; boundary=x\r\n\r\n--x\r\n\
        Content-Type: text/html; charset=utf-8\r\n\r\n<p>Hello <b>there</b></p><script>bad()</script>\r\n--x\r\n\
        Content-Type: application/pdf; name=\"in voice.pdf\"\r\nContent-Transfer-Encoding: base64\r\n\
        Content-Disposition: attachment\r\n\r\nSGVsbG8=\r\n--x--\r\n";

    #[test]
    fn reads_a_typical_message() {
        let mail = parse(MIXED.as_bytes());
        assert_eq!(mail.subject, "Invoice for December");
        assert_eq!((mail.from_name.as_str(), mail.from_address.as_str()), ("Jörg", "joerg@example.com"));
        assert_eq!(mail.to, "Me <me@example.com>, you@example.com, them@example.com");
        assert_eq!(mail.message_id.as_deref(), Some("1@example.com"));
        assert_eq!(mail.date, Some(1_798_605_000));
        assert_eq!(mail.snippet, "Hello there");
        assert!(mail.html.unwrap().contains("<b>there</b>"));
        let expected =
            Attachment { name: "in voice.pdf".into(), kind: "application/pdf".into(), size: 5, ..Default::default() };
        assert_eq!(mail.attachments, [expected]);
        assert_eq!(attachment(MIXED.as_bytes(), 0).unwrap(), b"Hello");
        assert_eq!(attachment(MIXED.as_bytes(), 1), None);
    }

    #[test]
    fn plain_text_has_no_html() {
        let mail = parse(b"Subject: x\r\n\r\njust text\r\n");
        assert_eq!(mail.html, None);
        assert_eq!(mail.snippet, "just text");
    }

    #[test]
    fn pictures_in_the_text_are_not_files() {
        let raw = "Message-ID: <3@x>\r\nReferences: <1@x> <2@x>\r\nIn-Reply-To: <2@x>\r\nList-Unsubscribe: <mailto:u@x>\r\n\
            Content-Type: multipart/related; boundary=r\r\n\r\n--r\r\nContent-Type: text/html\r\n\r\n\
            <style>p{}</style><p>Look</p><img src=\"cid:sun@x\" width=600>\r\n--r\r\nContent-Type: image/png\r\n\
            Content-ID: <sun@x>\r\nContent-Transfer-Encoding: base64\r\n\r\nSGVsbG8=\r\n--r--\r\n";
        let mail = parse(raw.as_bytes());
        assert_eq!(mail.attachments.len(), 1);
        assert!(mail.attachments[0].inline);
        assert_eq!(mail.attachments[0].cid.as_deref(), Some("sun@x"));
        assert_eq!((mail.snippet.as_str(), mail.text.as_str()), ("Look", "Look"));
        assert_eq!(mail.cover.as_deref(), Some("cid:sun@x"));
        assert_eq!(mail.references, ["1@x", "2@x"]);
        assert_eq!(mail.in_reply_to.as_deref(), Some("2@x"));
        assert_eq!((mail.bulk, mail.tag), (true, Tag::Newsletter));
        let old: Attachment = serde_json::from_str(r#"{"name":"a","kind":"b","size":1}"#).unwrap();
        assert!(!old.inline && old.cid.is_none());
    }

    #[test]
    fn tags_only_what_is_clear() {
        let tag = |from, subject| tag_by_words(subject, from, false, false);
        assert_eq!(tag("no-reply@x.example", "Your receipt from Juniper"), Tag::Receipt);
        assert_eq!(tag("noreply@x.example", "Your e-ticket"), Tag::Ticket);
        assert_eq!(tag("sam@x.example", "Invoice"), Tag::None);
        assert_eq!(tag("noreply@x.example", "Ticketing news"), Tag::None);
        assert_eq!(tag_by_words("Weekly", "a@x.example", true, true), Tag::Newsletter);
    }

    #[test]
    fn survives_anything() {
        for cut_at in 0..MIXED.len() {
            parse(&MIXED.as_bytes()[..cut_at]);
        }
        parse(&[0xff, 0, 13, 10, 58]);
    }

    #[test]
    fn snippets_leave_out_what_was_said_before() {
        let one = "Tell me which. Emma\n\nOn Mon, 28 Dec 2026 at 10:00, Sam <sam@example.com> wrote:\n> Hello";
        assert_eq!(snippet(one), "Tell me which. Emma");
        assert_eq!(snippet("On time. Nobody wrote."), "On time. Nobody wrote.");
        assert_eq!(snippet("On Monday Sam wrote:\nHello"), "On Monday Sam wrote: Hello");
    }

    #[test]
    fn snippets_stay_short_and_whole() {
        assert_eq!(snippet("a  b\n\nc"), "a b c");
        assert!(snippet(&"word ".repeat(100)).len() <= SNIPPET);
        assert!(snippet(&"あ".repeat(200)).chars().all(|c| c == 'あ'));
    }
}
