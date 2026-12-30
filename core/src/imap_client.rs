//! Signing in to the receiving side and listing its folders.

use crate::account::{Account, Security};
use crate::error::{Error, Result};
use crate::tls::{Stream, Tls, connect_tcp};
use crate::utf7;
use imap_proto::NameAttribute;
use std::cell::Cell;
use std::io::{Read, Write};
use std::net::TcpStream;

pub type Session = imap::Session<Stream>;

/// What the server gets to see, for one connection.
pub enum Credential {
    Password(String),
    /// A short-lived access token from "Sign in with Microsoft".
    Token(String),
}

pub fn connect(account: &Account, credential: &Credential, tls: &Tls) -> Result<Session> {
    Ok(connect_with_socket(account, credential, tls)?.0)
}

/// Also returns the socket below, to change how long an answer may take.
pub fn connect_with_socket(account: &Account, credential: &Credential, tls: &Tls) -> Result<(Session, TcpStream)> {
    let (mut client, socket) = open_with_socket(account, tls)?;
    let refused = |(e, _): (imap::Error, _)| match e {
        imap::Error::No(no) => Error::SignIn(no.information),
        imap::Error::Bad(bad) => Error::SignIn(bad.information),
        e => e.into(),
    };
    let session = match credential {
        Credential::Token(token) => {
            let answer = format!("user={}\x01auth=Bearer {token}\x01\x01", account.username);
            client.authenticate("XOAUTH2", &Once::new(answer)).map_err(refused)
        }
        // PLAIN carries any character; LOGIN is only for servers without it.
        Credential::Password(password) => {
            if client.capabilities()?.has_str("AUTH=PLAIN") {
                let answer = format!("\0{}\0{password}", account.username);
                client.authenticate("PLAIN", &Once::new(answer)).map_err(refused)
            } else {
                client.login(&account.username, password).map_err(refused)
            }
        }
    }?;
    Ok((session, socket))
}

/// Gives its answer once. A server that refuses a token asks again to explain
/// itself, and then expects an empty reply.
struct Once(Cell<Option<String>>);

impl Once {
    fn new(answer: String) -> Self {
        Once(Cell::new(Some(answer)))
    }
}

impl imap::Authenticator for Once {
    type Response = String;

    fn process(&self, _challenge: &[u8]) -> String {
        self.0.take().unwrap_or_default()
    }
}

/// Connects and encrypts, but doesn't sign in.
pub fn open(account: &Account, tls: &Tls) -> Result<imap::Client<Stream>> {
    Ok(open_with_socket(account, tls)?.0)
}

fn open_with_socket(account: &Account, tls: &Tls) -> Result<(imap::Client<Stream>, TcpStream)> {
    let server = &account.imap;
    server.check()?;
    let mut tcp = connect_tcp(server, tls.route_to(server))?;
    let socket = tcp.try_clone()?;
    let stream = match server.security {
        Security::Plain => Stream::Plain(tcp),
        Security::Tls => tls.wrap(&server.host, tcp)?,
        Security::StartTls => {
            read_reply(&mut tcp, "* ")?;
            tcp.write_all(b"a1 STARTTLS\r\n")?;
            read_reply(&mut tcp, "a1 ")?;
            // No greeting follows the switch to encryption.
            return Ok((imap::Client::new(tls.wrap(&server.host, tcp)?), socket));
        }
    };
    let mut client = imap::Client::new(stream);
    client.read_greeting()?;
    Ok((client, socket))
}

/// Reads lines up to the one starting with `tag`, which has to say OK. One
/// byte at a time, so nothing sent before the encryption is kept for later.
fn read_reply(tcp: &mut TcpStream, tag: &str) -> Result<()> {
    for _ in 0..32 {
        let mut line = Vec::new();
        let mut byte = [0];
        while !line.ends_with(b"\r\n") && line.len() < 8192 {
            tcp.read_exact(&mut byte)?;
            line.push(byte[0]);
        }
        let line = String::from_utf8_lossy(&line).into_owned();
        if let Some(reply) = line.strip_prefix(tag) {
            if reply.get(..2).is_some_and(|word| word.eq_ignore_ascii_case("OK")) {
                return Ok(());
            }
            return Err(Error::Tls(format!("the server can't switch to encryption: {}", reply.trim())));
        }
    }
    Err(Error::Tls("the server never agreed to encryption".into()))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    Inbox,
    Sent,
    Drafts,
    Junk,
    Trash,
    Archive,
    All,
    Other,
}

impl Role {
    pub fn as_str(self) -> &'static str {
        match self {
            Role::Inbox => "inbox",
            Role::Sent => "sent",
            Role::Drafts => "drafts",
            Role::Junk => "junk",
            Role::Trash => "trash",
            Role::Archive => "archive",
            Role::All => "all",
            Role::Other => "",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Folder {
    /// The name as the server spells it.
    pub name: String,
    /// The name as a person reads it.
    pub display: String,
    pub role: Role,
}

pub fn folders(session: &mut Session) -> Result<Vec<Folder>> {
    let names = session.list(Some(""), Some("*"))?;
    let mut folders: Vec<Folder> = names
        .iter()
        .filter(|n| !n.attributes().contains(&NameAttribute::NoSelect))
        .map(|n| Folder {
            name: n.name().to_owned(),
            display: utf7::decode(n.name()),
            role: role_from_server(n.name(), n.attributes()),
        })
        .collect();
    guess_missing_roles(&mut folders, names.iter().find_map(|n| n.delimiter()));
    Ok(folders)
}

fn role_from_server(name: &str, attributes: &[NameAttribute]) -> Role {
    if name.eq_ignore_ascii_case("INBOX") {
        return Role::Inbox;
    }
    attributes
        .iter()
        .find_map(|a| match a {
            NameAttribute::Sent => Some(Role::Sent),
            NameAttribute::Drafts => Some(Role::Drafts),
            NameAttribute::Junk => Some(Role::Junk),
            NameAttribute::Trash => Some(Role::Trash),
            NameAttribute::Archive => Some(Role::Archive),
            NameAttribute::All => Some(Role::All),
            _ => None,
        })
        .unwrap_or(Role::Other)
}

/// Older servers don't say what a folder is for, so go by the usual names. A
/// role the server did assign is never given to a second folder.
fn guess_missing_roles(folders: &mut [Folder], delimiter: Option<&str>) {
    const USUAL: [(Role, &[&str]); 5] = [
        (Role::Sent, &["sent", "sent items", "sent messages", "sent mail"]),
        (Role::Drafts, &["drafts", "draft"]),
        (Role::Junk, &["junk", "spam", "junk email", "junk e-mail"]),
        (Role::Trash, &["trash", "deleted items", "deleted messages", "bin"]),
        (Role::Archive, &["archive", "archives"]),
    ];
    for (role, names) in USUAL {
        if folders.iter().any(|f| f.role == role) {
            continue;
        }
        let found = names.iter().find_map(|usual| {
            folders.iter().position(|f| {
                let last = delimiter.and_then(|d| f.display.rsplit(d).next()).unwrap_or(&f.display);
                f.role == Role::Other && last.eq_ignore_ascii_case(usual)
            })
        });
        if let Some(index) = found {
            folders[index].role = role;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str, role: Role) -> Folder {
        Folder { name: name.into(), display: name.into(), role }
    }

    #[test]
    fn guesses_only_roles_the_server_left_open() {
        let mut folders = [
            folder("INBOX", Role::Inbox),
            folder("INBOX.Sent", Role::Other),
            folder("INBOX.spam", Role::Other),
            folder("INBOX.Trash", Role::Other),
            folder("INBOX.Müll", Role::Trash),
        ];
        guess_missing_roles(&mut folders, Some("."));
        let roles: Vec<Role> = folders.iter().map(|f| f.role).collect();
        assert_eq!(roles, [Role::Inbox, Role::Sent, Role::Junk, Role::Other, Role::Trash]);
    }

    #[test]
    fn answers_a_refused_token_with_nothing() {
        use imap::Authenticator;
        let once = Once::new("token".into());
        assert_eq!(once.process(b""), "token");
        assert_eq!(once.process(b"{\"status\":\"401\"}"), "");
    }
}
