//! Writing a message and handing it to the sending server.

use crate::account::{Account, split_address};
use crate::error::{Error, Result, invalid};
use crate::imap_client::Credential;
use crate::tls::Tls;
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use lettre::message::header::ContentType;
use lettre::message::{Attachment, Mailbox, Mailboxes, MessageBuilder, MultiPart, SinglePart};
use lettre::transport::smtp::SmtpTransportBuilder;
use lettre::transport::smtp::authentication::{Credentials, Mechanism};
use lettre::{Address, SmtpTransport, Transport};
use std::time::Duration;

#[derive(Debug, Clone, Default)]
pub struct Draft {
    /// Addresses as people write them: "Name <me@example.com>, you@example.com".
    pub to: String,
    pub cc: String,
    pub bcc: String,
    pub subject: String,
    pub text: String,
    /// The Message-ID this answers, without angle brackets.
    pub in_reply_to: Option<String>,
    pub attachments: Vec<File>,
    /// The formatted text, when it was written that way. `text` says the same
    /// for those who can't show it.
    pub html: Option<String>,
    /// The ids of the mails before the one answered, oldest first.
    pub references: Vec<String>,
    /// Pictures that `html` shows with "cid:".
    pub inline: Vec<Inline>,
}

#[derive(Debug, Clone)]
pub struct Inline {
    pub cid: String,
    pub name: String,
    pub kind: String,
    pub content: Vec<u8>,
}

#[derive(Debug, Clone)]
pub struct File {
    pub name: String,
    pub kind: String,
    pub content: Vec<u8>,
}

/// A finished message and the id it can be found by.
pub struct Outgoing {
    pub(crate) message: lettre::Message,
    pub id: String,
}

pub fn reply_subject(subject: &str) -> String {
    let is_reply = subject.get(..3).is_some_and(|start| start.eq_ignore_ascii_case("re:"));
    if is_reply { subject.to_owned() } else { format!("Re: {subject}") }
}

pub fn forward_subject(subject: &str) -> String {
    let is_forwarded = subject.get(..4).is_some_and(|start| start.eq_ignore_ascii_case("fwd:"));
    if is_forwarded { subject.to_owned() } else { format!("Fwd: {subject}") }
}

/// A list of recipients as names and addresses. Empty when it can't be read.
pub fn named(list: &str) -> Vec<(String, String)> {
    let people = people(list).unwrap_or_default();
    people.into_iter().map(|p| (p.name.unwrap_or_default(), p.email.to_string())).collect()
}

/// Everyone in a list of recipients except `me`, for "reply all".
pub fn others(list: &str, me: &[&str]) -> String {
    let Ok(people) = people(list) else { return String::new() };
    let others = people.iter().filter(|p| !me.iter().any(|m| m.eq_ignore_ascii_case(p.email.as_ref())));
    others.map(|p| p.to_string()).collect::<Vec<_>>().join(", ")
}

fn people(list: &str) -> Result<Vec<Mailbox>> {
    if list.trim().is_empty() {
        return Ok(Vec::new());
    }
    match list.trim().trim_end_matches(',').parse::<Mailboxes>() {
        Ok(people) => Ok(people.into_iter().collect()),
        Err(_) => invalid(format!("{list:?} holds an address that can't be read")),
    }
}

/// `keep_bcc` leaves the blind copies readable, for a draft that isn't sent yet.
pub fn write(account: &Account, draft: &Draft, keep_bcc: bool) -> Result<Outgoing> {
    let failed = |e: lettre::error::Error| Error::Invalid(e.to_string());
    let address: Address =
        account.email.parse().map_err(|_| Error::Invalid(format!("{:?} can't send mail", account.email)))?;
    let name = Some(account.name.trim().to_owned()).filter(|n| !n.is_empty());
    let (_, domain) = split_address(&account.email)?;
    // Made here, because the usual one would name this computer.
    let mut random = [0; 18];
    getrandom::fill(&mut random).map_err(|e| Error::Invalid(e.to_string()))?;
    let id = format!("{}@{domain}", URL_SAFE_NO_PAD.encode(random));

    let mut message = MessageBuilder::new()
        .from(Mailbox::new(name, address))
        .date_now()
        .message_id(Some(format!("<{id}>")))
        .subject(draft.subject.replace(['\r', '\n'], " "));
    let (to, cc, bcc) = (people(&draft.to)?, people(&draft.cc)?, people(&draft.bcc)?);
    if to.is_empty() && cc.is_empty() && bcc.is_empty() {
        return invalid("the message has no recipient");
    }
    message = to.into_iter().fold(message, |m, person| m.to(person));
    message = cc.into_iter().fold(message, |m, person| m.cc(person));
    message = bcc.into_iter().fold(message, |m, person| m.bcc(person));
    let bracketed =
        |id: &str| format!("<{}>", id.trim_matches(['<', '>', ' ', '\r', '\n']).replace(char::is_whitespace, ""));
    if let Some(original) = &draft.in_reply_to {
        let original = bracketed(original);
        let mut chain: Vec<String> = draft.references.iter().map(|id| bracketed(id)).collect();
        chain.retain(|id| *id != original);
        chain.push(original.clone());
        message = message.in_reply_to(original).references(chain.join(" "));
    }

    if keep_bcc {
        message = message.keep_bcc();
    }

    let message = body(message, draft).map_err(failed)?;
    Ok(Outgoing { message, id })
}

/// The text, then around it what is there: the formatted text, the pictures it
/// shows, the files.
fn body(message: MessageBuilder, draft: &Draft) -> std::result::Result<lettre::Message, lettre::error::Error> {
    let kind = |kind: &str| {
        ContentType::parse(kind)
            .unwrap_or_else(|_| ContentType::parse("application/octet-stream").unwrap_or(ContentType::TEXT_PLAIN))
    };
    let text = SinglePart::plain(draft.text.clone());
    let files =
        draft.attachments.iter().map(|f| Attachment::new(f.name.clone()).body(f.content.clone(), kind(&f.kind)));
    let Some(html) = &draft.html else {
        if draft.attachments.is_empty() {
            return message.singlepart(text);
        }
        return message.multipart(files.fold(MultiPart::mixed().singlepart(text), MultiPart::singlepart));
    };
    let mut content = MultiPart::alternative().singlepart(text).singlepart(SinglePart::html(html.clone()));
    if !draft.inline.is_empty() {
        content = draft.inline.iter().fold(MultiPart::related().multipart(content), |parts, p| {
            let cid = p.cid.trim_matches(['<', '>']).replace(['\r', '\n', ' '], "");
            parts.singlepart(
                Attachment::new_inline_with_name(cid, p.name.clone()).body(p.content.clone(), kind(&p.kind)),
            )
        });
    }
    if draft.attachments.is_empty() {
        return message.multipart(content);
    }
    message.multipart(files.fold(MultiPart::mixed().multipart(content), MultiPart::singlepart))
}

/// Where to connect to: the server itself, or a door on this computer that
/// leads there through the proxy. The certificate is checked against the
/// server's name in both cases.
fn server(account: &Account, tls: &Tls) -> Result<SmtpTransportBuilder> {
    let (host, port) = (&account.smtp.host, account.smtp.port);
    Ok(match tls.route_to(&account.smtp) {
        Some(route) => {
            let door = route.once(host, port)?;
            SmtpTransport::builder_dangerous(door.ip().to_string()).port(door.port())
        }
        None => SmtpTransport::builder_dangerous(host).port(port),
    })
}

/// Connects and encrypts, but neither signs in nor sends.
pub fn check(account: &Account, tls: &Tls) -> Result<()> {
    account.smtp.check()?;
    let encryption = tls.for_sending(&account.smtp)?;
    let transport = server(account, tls)?.tls(encryption).timeout(Some(Duration::from_secs(20))).build();
    match transport.test_connection() {
        Ok(true) => Ok(()),
        Ok(false) => Err(Error::Smtp("the server doesn't answer".into())),
        Err(e) => Err(Error::Smtp(explain(&e))),
    }
}

/// The error with its causes, which hold the useful part.
fn explain(e: &dyn std::error::Error) -> String {
    let mut text = e.to_string();
    let mut cause = e.source();
    while let Some(inner) = cause {
        if !text.contains(&inner.to_string()) {
            text = format!("{text}: {inner}");
        }
        cause = inner.source();
    }
    text
}

/// Sends once. After an unclear failure nothing is repeated, because the
/// message may already be on its way.
pub(crate) fn hand_over(account: &Account, credential: &Credential, tls: &Tls, mail: &Outgoing) -> Result<()> {
    account.smtp.check()?;
    let (secret, ways) = match credential {
        Credential::Password(password) => (password, vec![Mechanism::Plain, Mechanism::Login]),
        Credential::Token(token) => (token, vec![Mechanism::Xoauth2]),
    };
    let encryption = tls.for_sending(&account.smtp)?;
    server(account, tls)?
        .tls(encryption)
        .credentials(Credentials::new(account.username.clone(), secret.clone()))
        .authentication(ways)
        .timeout(Some(Duration::from_secs(60)))
        .build()
        .send(&mail.message)
        .map(|_| ())
        .map_err(|e| Error::Smtp(explain(&e)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::account::{AuthKind, Security, Server};
    use crate::parse::parse;

    fn account() -> Account {
        Account {
            email: "me@example.com".into(),
            name: "Jörg, Me".into(),
            username: "me@example.com".into(),
            imap: Server::new("localhost", 1, Security::Plain),
            smtp: Server::new("localhost", 1, Security::Plain),
            auth: AuthKind::Password,
            server_files_sent: false,
            way: Default::default(),
        }
    }

    fn draft() -> Draft {
        Draft {
            to: "\"Smith, Alex\" <alex@example.com>, you@example.com".into(),
            bcc: "hidden@example.com".into(),
            subject: "Grüße\r\nBcc: injected@example.com".into(),
            text: "Hällo\n.\nありがとう".into(),
            in_reply_to: Some("<1@example.com>".into()),
            attachments: vec![File {
                name: "レポート.txt".into(),
                kind: "text/plain".into(),
                content: b"abc".to_vec(),
            }],
            ..Default::default()
        }
    }

    #[test]
    fn what_is_written_can_be_read_back() {
        let mail = write(&account(), &draft(), false).unwrap();
        let raw = mail.message.formatted();
        let read = parse(&raw);
        assert_eq!(read.from_name, "Jörg, Me");
        assert_eq!(read.to, "Smith, Alex <alex@example.com>, you@example.com");
        assert_eq!(read.subject, "Grüße Bcc: injected@example.com");
        assert_eq!(read.text.replace("\r\n", "\n").trim_end(), "Hällo\n.\nありがとう");
        assert_eq!(read.message_id.as_deref(), Some(mail.id.as_str()));
        assert_eq!((read.attachments[0].name.as_str(), read.attachments[0].size), ("レポート.txt", 3));
        let raw = String::from_utf8(raw).unwrap();
        assert!(raw.contains("In-Reply-To: <1@example.com>"));
        assert!(!raw.contains("hidden@example.com"), "the others must not see blind copies");
        let kept = write(&account(), &draft(), true).unwrap().message.formatted();
        assert!(String::from_utf8(kept).unwrap().contains("hidden@example.com"));
        let receivers: Vec<String> = mail.message.envelope().to().iter().map(|a| a.to_string()).collect();
        assert_eq!(receivers, ["alex@example.com", "you@example.com", "hidden@example.com"]);
    }

    #[test]
    fn formatted_mail_reads_back() {
        let formatted = Draft {
            html: Some("<p>Hello <b>you</b></p><img src=\"cid:sun@here\">".into()),
            references: vec!["0@example.com".into(), "1@example.com".into()],
            inline: vec![Inline {
                cid: "sun@here".into(),
                name: "sun.png".into(),
                kind: "image/png".into(),
                content: vec![1, 2, 3],
            }],
            ..draft()
        };
        let raw = write(&account(), &formatted, false).unwrap().message.formatted();
        let read = parse(&raw);
        assert_eq!(read.text.replace("\r\n", "\n").trim_end(), "Hällo\n.\nありがとう");
        assert!(read.html.unwrap().contains("<b>you</b>"));
        assert_eq!(read.references, ["0@example.com", "1@example.com"]);
        let parts: Vec<_> = read.attachments.iter().map(|a| (a.name.as_str(), a.inline)).collect();
        assert_eq!(parts, [("sun.png", true), ("レポート.txt", false)]);
        assert_eq!(read.attachments[0].cid.as_deref(), Some("sun@here"));
        let raw = String::from_utf8(raw).unwrap();
        let order = ["multipart/mixed", "multipart/related", "multipart/alternative", "text/plain", "text/html"];
        let places: Vec<usize> = order.iter().map(|kind| raw.find(kind).unwrap()).collect();
        assert!(places.is_sorted(), "{places:?}");

        // Layers that aren't needed are left out.
        let plain = Draft { inline: Vec::new(), attachments: Vec::new(), ..formatted };
        let raw = String::from_utf8(write(&account(), &plain, false).unwrap().message.formatted()).unwrap();
        assert!(raw.contains("multipart/alternative") && !raw.contains("multipart/mixed"));
    }

    #[test]
    fn replies_are_marked_once() {
        assert_eq!(reply_subject("Hello"), "Re: Hello");
        assert_eq!(reply_subject("RE: Hello"), "RE: Hello");
        assert_eq!(reply_subject("あ"), "Re: あ");
        assert_eq!(forward_subject("Fwd: x"), "Fwd: x");
        assert_eq!(forward_subject("x"), "Fwd: x");
        assert_eq!(
            others("Me <ME@example.com>, Sam <sam@example.com>, you@example.com", &["me@example.com"]),
            "Sam <sam@example.com>, you@example.com"
        );
    }

    #[test]
    fn needs_a_readable_recipient() {
        for to in ["", " ", "nobody", "a@example.com, broken"] {
            assert!(write(&account(), &Draft { to: to.into(), ..Default::default() }, false).is_err(), "{to:?}");
        }
    }
}
