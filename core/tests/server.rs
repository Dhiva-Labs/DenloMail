//! Against a real mail server (GreenMail). Run with
//! LIGHTMAIL_GREENMAIL=/path/to/greenmail-standalone.jar cargo test -- --include-ignored

use lightmail_core::imap_client::{self, Credential, Role, Session};
use lightmail_core::pictures::Pictures;
use lightmail_core::proxy::{Proxy, Via, Way};
use lightmail_core::secrets::{MemoryStore, SecretStore};
use lightmail_core::send::{Draft, File, Inline};
use lightmail_core::store::{List, Only, Store, Viewer};
use lightmail_core::tls::Tls;
use lightmail_core::{Account, AuthKind, Error, Mail, Result, Security, SentCopy, Server};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

#[path = "proxies/mod.rs"]
mod proxies;

/// With the characters that are special in IMAP.
const PASSWORD: &str = "p ss\"w\\rd";
const PEOPLE: [&str; 18] = [
    "signin", "sync", "renumber", "send", "nosent", "draft", "tidy", "socks", "http", "ssh", "key", "signin2", "talk",
    "many", "whole", "cid", "html", "labels",
];

struct TestServer {
    child: Child,
    folder: PathBuf,
    imaps: u16,
    smtps: u16,
}

fn free_port() -> u16 {
    TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port()
}

fn openssl(folder: &Path, line: &str) {
    let done = Command::new("openssl").args(line.split(' ')).current_dir(folder).output().unwrap();
    assert!(done.status.success(), "{}", String::from_utf8_lossy(&done.stderr));
}

/// An authority and a certificate for "localhost", made for this run only.
fn certificates(folder: &Path) {
    std::fs::write(
        folder.join("ext"),
        "subjectAltName=DNS:localhost,DNS:mail.localhost,DNS:mail.invalid\nextendedKeyUsage=serverAuth\n",
    )
    .unwrap();
    openssl(folder, "req -x509 -newkey rsa:2048 -nodes -keyout ca.key -out ca.pem -days 2 -subj /CN=Test-Authority");
    openssl(folder, "req -newkey rsa:2048 -nodes -keyout key.pem -out request.pem -subj /CN=localhost");
    openssl(folder, "x509 -req -in request.pem -CA ca.pem -CAkey ca.key -days 2 -extfile ext -out cert.pem");
    openssl(folder, "pkcs12 -export -in cert.pem -inkey key.pem -out server.p12 -passout pass:changeit -name server");
}

impl TestServer {
    fn start() -> Self {
        let jar = std::env::var("LIGHTMAIL_GREENMAIL").expect("LIGHTMAIL_GREENMAIL names the GreenMail jar");
        let folder = std::env::temp_dir().join(format!("lightmail-test-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        certificates(&folder);
        let [imaps, smtps] = std::array::from_fn(|_| free_port());
        let child = Command::new("java")
            .arg("-Xmx192m")
            .args([("imaps", imaps), ("smtps", smtps)].iter().flat_map(|(name, port)| {
                [format!("-Dgreenmail.{name}.port={port}"), format!("-Dgreenmail.{name}.hostname=127.0.0.1")]
            }))
            .arg(format!("-Dgreenmail.tls.keystore.file={}", folder.join("server.p12").display()))
            .args(["-Dgreenmail.tls.keystore.password=changeit", "-Dgreenmail.tls.key.password=changeit"])
            .arg("-Dgreenmail.users.login=email")
            .arg(format!("-Dgreenmail.users={}", PEOPLE.map(|p| format!("{p}:{PASSWORD}@example.com")).join(",")))
            .args(["-jar", &jar])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let server = TestServer { child, folder, imaps, smtps };
        let end = Instant::now() + Duration::from_secs(30);
        for port in [imaps, smtps] {
            while TcpStream::connect(("127.0.0.1", port)).is_err() {
                assert!(Instant::now() < end, "GreenMail didn't start");
                std::thread::sleep(Duration::from_millis(50));
            }
        }
        server
    }

    fn tls(&self) -> Tls {
        Tls::with_extra_roots(std::fs::read(self.folder.join("ca.pem")).unwrap()).unwrap()
    }

    fn account(&self, name: &str) -> Account {
        let email = format!("{name}@example.com");
        Account {
            username: email.clone(),
            email,
            name: "Me".into(),
            imap: Server::new("localhost", self.imaps, Security::Tls),
            smtp: Server::new("localhost", self.smtps, Security::Tls),
            auth: AuthKind::Password,
            server_files_sent: false,
            way: Default::default(),
        }
    }
}

/// One server for all tests; each test has a mailbox of its own.
fn server() -> &'static TestServer {
    static SERVER: OnceLock<TestServer> = OnceLock::new();
    SERVER.get_or_init(|| {
        // Statics are never dropped, so the server is stopped when the tests end.
        extern "C" fn stop() {
            if let Some(server) = SERVER.get() {
                let _ = Command::new("kill").arg(server.child.id().to_string()).status();
                let _ = std::fs::remove_dir_all(&server.folder);
            }
        }
        unsafe extern "C" {
            fn atexit(f: extern "C" fn()) -> i32;
        }
        unsafe { atexit(stop) };
        TestServer::start()
    })
}

struct Shared(Arc<MemoryStore>);

impl SecretStore for Shared {
    fn get(&self, account: &str) -> Result<Option<String>> {
        self.0.get(account)
    }
    fn set(&self, account: &str, secret: &str) -> Result<()> {
        self.0.set(account, secret)
    }
    fn delete(&self, account: &str) -> Result<()> {
        self.0.delete(account)
    }
}

/// A new device, with the account set up on it.
fn device(name: &str, folders: &[&str]) -> (Mail, Account) {
    let account = server().account(name);
    let mut session = other_app(&account);
    for folder in folders {
        session.create(folder).unwrap();
    }
    session.logout().unwrap();
    let mut mail = Mail::new(Store::in_memory().unwrap(), Box::new(MemoryStore::default()), server().tls());
    mail.add_with_password(&account, PASSWORD).unwrap();
    (mail, account)
}

/// Another mail app at the same mailbox.
fn other_app(account: &Account) -> Session {
    imap_client::connect(account, &Credential::Password(PASSWORD.into()), &server().tls()).unwrap()
}

fn letter(subject: &str, body: &str) -> Vec<u8> {
    format!("From: Emma <emma@example.com>\r\nTo: me@example.com\r\nSubject: {subject}\r\n\r\n{body}\r\n").into_bytes()
}

fn inbox(mail: &Mail) -> Vec<String> {
    mail.store.newest(Viewer::Person, "inbox", 1000).unwrap().into_iter().map(|m| m.subject).collect()
}

#[test]
#[ignore = "needs GreenMail"]
fn signs_in_only_with_the_right_password_and_certificate() {
    let account = server().account("signin");
    let secrets = Arc::new(MemoryStore::default());
    let new = |tls| Mail::new(Store::in_memory().unwrap(), Box::new(Shared(secrets.clone())), tls);

    let mut mail = new(server().tls());
    assert!(matches!(mail.add_with_password(&account, "wrong"), Err(Error::SignIn(_))));
    assert!(mail.store.accounts().unwrap().is_empty(), "nothing is kept after a refused sign-in");
    assert_eq!(secrets.get("signin@example.com").unwrap(), None);

    // The same server without its authority known to this computer.
    let mut strict = new(Tls::system().unwrap());
    let refused = strict.add_with_password(&account, PASSWORD);
    assert!(matches!(refused, Err(Error::Tls(_))), "{refused:?}");
    // The right authority, but the certificate is for another name.
    let elsewhere = Account { imap: Server::new("127.0.0.1", server().imaps, Security::Tls), ..account.clone() };
    assert!(matches!(mail.add_with_password(&elsewhere, PASSWORD), Err(Error::Tls(_))));

    mail.add_with_password(&account, PASSWORD).unwrap();
    assert_eq!(secrets.get("signin@example.com").unwrap().as_deref(), Some(PASSWORD));
    assert!(mail.remove("SignIn@example.com").unwrap());
    assert_eq!(secrets.get("signin@example.com").unwrap(), None);
    assert!(mail.sync("signin@example.com", None, 10).is_err());
}

#[test]
#[ignore = "needs GreenMail"]
fn stays_in_step_with_the_server() {
    let (mut mail, account) = device("sync", &["Sent"]);
    let mut other = other_app(&account);
    for i in 1..=70 {
        other.append("INBOX", &letter(&format!("Letter {i}"), &format!("word{i} parcel"))).finish().unwrap();
    }
    // Only the newest are kept at first.
    let report = mail.sync(&account.email, None, 60).unwrap();
    assert_eq!((report[0].0.as_str(), report[0].1.added), ("INBOX", 60));
    assert_eq!(mail.sync(&account.email, None, 60).unwrap()[0].1, Default::default(), "nothing happens twice");
    assert_eq!(mail.store.search(Viewer::Person, "word70 parcel", 5).unwrap()[0].subject, "Letter 70");
    assert!(mail.store.search(Viewer::Person, "word10", 5).unwrap().is_empty());

    // A large message arrives, one is read elsewhere and one is deleted.
    let large = letter("Large", &format!("first words\r\n{}", "0123456789abcdef\r\n".repeat(90_000)));
    other.append("INBOX", &large).finish().unwrap();
    other.select("INBOX").unwrap();
    other.uid_store("69", "+FLAGS (\\Seen)").unwrap();
    other.uid_store("70", "+FLAGS (\\Deleted)").unwrap();
    other.expunge().unwrap();
    let report = mail.sync(&account.email, Some("INBOX"), 60).unwrap()[0].1;
    assert_eq!((report.added, report.changed, report.removed), (1, 1, 1));
    assert_eq!(inbox(&mail).len(), 60);
    let read = &mail.store.search(Viewer::Person, "word69", 1).unwrap()[0];
    assert!(read.flags.seen());
    let id = mail.store.search(Viewer::Person, "first words", 1).unwrap()[0].id;
    let message = mail.store.message(Viewer::Person, id).unwrap().unwrap();
    assert!(message.partial && message.text.starts_with("first words"));

    // Fetching must not mark anything as read.
    other.noop().unwrap();
    assert_eq!(other.uid_search("SEEN").unwrap().into_iter().collect::<Vec<_>>(), [69]);
    other.logout().unwrap();
    assert!(mail.sync(&account.email, Some("No such folder"), 5).is_err());
}

#[test]
#[ignore = "needs GreenMail"]
fn starts_again_when_a_folder_was_renumbered() {
    let (mut mail, account) = device("renumber", &["Work"]);
    let mut other = other_app(&account);
    other.append("Work", &letter("Old", "old")).finish().unwrap();
    assert_eq!(mail.sync(&account.email, Some("Work"), 10).unwrap()[0].1.added, 1);
    other.delete("Work").unwrap();
    // The folder's number is the time it was made, in seconds.
    std::thread::sleep(Duration::from_millis(1100));
    other.create("Work").unwrap();
    other.append("Work", &letter("New", "new")).finish().unwrap();
    assert_eq!(mail.sync(&account.email, Some("Work"), 10).unwrap()[0].1.added, 1);
    assert!(mail.store.search(Viewer::Person, "old", 5).unwrap().is_empty());
    assert_eq!(mail.store.search(Viewer::Person, "new", 5).unwrap().len(), 1);
}

#[test]
#[ignore = "needs GreenMail"]
fn sends_and_keeps_one_copy() {
    let (mut mail, account) = device("send", &["Sent"]);
    let file = File { name: "in voice.bin".into(), kind: "application/octet-stream".into(), content: vec![7; 5000] };
    let draft = Draft {
        to: "Me <send@example.com>".into(),
        bcc: "nosent@example.com".into(),
        subject: "Grüße ありがとう".into(),
        text: "Line one\n.\n..dots\nLast line".into(),
        attachments: vec![file],
        ..Default::default()
    };
    let outcome = mail.send(&account.email, &draft).unwrap();
    assert!(matches!(outcome.copy, SentCopy::Saved), "{:?}", outcome.copy);
    let reports = mail.sync(&account.email, None, 10).unwrap();
    assert_eq!(reports.iter().map(|(_, r)| r.added).collect::<Vec<_>>(), [1, 1], "one received, one copy");
    for role in ["inbox", "sent"] {
        let id = mail.store.newest(Viewer::Person, role, 1).unwrap()[0].id;
        let m = mail.store.message(Viewer::Person, id).unwrap().unwrap();
        assert_eq!(m.summary.subject, "Grüße ありがとう");
        assert_eq!(m.message_id.as_deref(), Some(outcome.id.as_str()));
        assert_eq!(m.text.replace("\r\n", "\n").trim_end(), "Line one\n.\n..dots\nLast line");
        assert_eq!((m.attachments[0].name.as_str(), m.attachments[0].size), ("in voice.bin", 5000));
        assert!(!m.summary.recipients.contains("nosent"));
    }
    let id = mail.store.newest(Viewer::Person, "inbox", 1).unwrap()[0].id;
    assert_eq!(mail.attachment(id, 0).unwrap(), vec![7; 5000]);
    assert!(mail.attachment(id, 1).is_err());
    let wrong = Account { smtp: Server::new("127.0.0.1", server().smtps, Security::Tls), ..account.clone() };
    mail.store.save_account(&wrong).unwrap();
    assert!(matches!(mail.send(&account.email, &draft), Err(Error::Smtp(_))), "a wrong certificate stops sending");
}

#[test]
#[ignore = "needs GreenMail"]
fn a_sent_message_never_looks_failed() {
    let (mut mail, account) = device("nosent", &[]);
    let draft = Draft { to: "draft@example.com".into(), subject: "On its way".into(), ..Default::default() };
    let outcome = mail.send(&account.email, &draft).unwrap();
    assert!(matches!(outcome.copy, SentCopy::Failed(_)));
}

#[test]
#[ignore = "needs GreenMail"]
fn drafts_wait_in_their_folder() {
    let (mut mail, account) = device("draft", &["Drafts"]);
    let draft = Draft {
        to: "send@example.com".into(),
        bcc: "hidden@example.com".into(),
        subject: "Please check".into(),
        ..Default::default()
    };
    assert_eq!(mail.save_draft(&account.email, &draft).unwrap(), "Drafts");
    let mut other = other_app(&account);
    let folders = imap_client::folders(&mut other).unwrap();
    assert!(folders.iter().any(|f| f.role == Role::Drafts));
    other.examine("Drafts").unwrap();
    let kept = other.fetch("1:*", "(FLAGS BODY.PEEK[])").unwrap();
    let kept = kept.iter().next().unwrap();
    assert!(String::from_utf8_lossy(kept.body().unwrap()).contains("hidden@example.com"));
}

#[test]
#[ignore = "needs GreenMail"]
fn reads_archives_and_deletes_at_the_server_too() {
    let (mut mail, account) = device("tidy", &["Trash"]);
    let mut other = other_app(&account);
    for subject in ["Keep", "File", "Throw"] {
        other.append("INBOX", &letter(subject, subject)).finish().unwrap();
    }
    mail.sync(&account.email, None, 10).unwrap();
    let id = |mail: &Mail, subject: &str| mail.store.search(Viewer::Person, subject, 1).unwrap()[0].id;
    let seen = |other: &mut Session| {
        other.examine("INBOX").unwrap();
        other.uid_search("SEEN").unwrap().len()
    };
    assert_eq!(mail.store.unread().unwrap(), 3);
    let keep = id(&mail, "Keep");
    mail.mark_seen(keep, true).unwrap();
    assert_eq!((mail.store.unread().unwrap(), seen(&mut other)), (2, 1));
    mail.mark_seen(keep, false).unwrap();
    assert_eq!((mail.store.unread().unwrap(), seen(&mut other)), (3, 0));

    let (file, throw) = (id(&mail, "File"), id(&mail, "Throw"));
    mail.move_to(file, Role::Archive).unwrap();
    mail.move_to(throw, Role::Trash).unwrap();
    assert_eq!(inbox(&mail), ["Keep"]);
    assert_eq!(mail.sync(&account.email, None, 10).unwrap()[0].1, Default::default(), "both sides agree");
    for (folder, subject) in [("Archive", "File"), ("Trash", "Throw")] {
        mail.sync(&account.email, Some(folder), 10).unwrap();
        assert_eq!(mail.store.search(Viewer::Person, subject, 5).unwrap()[0].folder, folder);
    }
    assert!(mail.move_to(throw, Role::Trash).is_err(), "it isn't in the inbox any more");
    // No connection: what is shown goes back to what the server has.
    let offline = Account { imap: Server::new("localhost", 1, Security::Tls), ..account };
    mail.mark_seen(keep, true).unwrap();
    mail.mark_seen(keep, false).unwrap();
    mail.close_connections();
    mail.store.save_account(&offline).unwrap();
    assert!(mail.mark_seen(keep, true).is_err());
    assert_eq!(mail.store.unread().unwrap(), 1);
}

fn first_line(mail: &Mail) -> (u32, Vec<i64>) {
    let list = List::Role("inbox".into());
    let lines = mail.store.conversations(Viewer::Person, &list, Only::All, None, 10).unwrap();
    assert_eq!(lines.len(), 1, "{lines:?}");
    (lines[0].count, lines[0].mails.clone())
}

#[test]
#[ignore = "needs GreenMail"]
fn a_conversation_spans_inbox_and_sent() {
    let (mut mail, account) = device("talk", &["Sent"]);
    let mut other = other_app(&account);
    let question = "From: Emma <emma@example.com>\r\nTo: talk@example.com\r\nSubject: Lake\r\n\
        Message-ID: <q@example.com>\r\n\r\nComing?\r\n";
    other.append("INBOX", question.as_bytes()).finish().unwrap();
    mail.sync(&account.email, None, 10).unwrap();
    let draft = Draft {
        to: "emma@example.com".into(),
        subject: "Re: Lake".into(),
        text: "Yes".into(),
        in_reply_to: Some("q@example.com".into()),
        ..Default::default()
    };
    let sent = mail.send(&account.email, &draft).unwrap();
    let answer = format!(
        "From: Emma <emma@example.com>\r\nTo: talk@example.com\r\nSubject: Re: Lake\r\nMessage-ID: <a@example.com>\r\n\
         References: <q@example.com> <{0}>\r\nIn-Reply-To: <{0}>\r\n\r\nGood.\r\n",
        sent.id
    );
    other.append("INBOX", answer.as_bytes()).finish().unwrap();
    mail.sync(&account.email, None, 10).unwrap();
    let (count, mails) = first_line(&mail);
    assert_eq!((count, mails.len()), (3, 2));
    let opened = mail.store.conversation(Viewer::Person, mails[0]).unwrap().unwrap();
    let folders: Vec<_> = opened.messages.iter().map(|m| m.summary.folder.as_str()).collect();
    assert_eq!(folders.len(), 3);
    assert!(folders.contains(&"Sent"), "{folders:?}");
}

#[test]
#[ignore = "needs GreenMail"]
fn several_mails_are_marked_and_moved_together() {
    let (mut mail, account) = device("many", &["Trash"]);
    let mut other = other_app(&account);
    for subject in ["One", "Two", "Three", "Four"] {
        other.append("INBOX", &letter(subject, subject)).finish().unwrap();
    }
    mail.sync(&account.email, None, 10).unwrap();
    let ids: Vec<i64> = mail.store.newest(Viewer::Person, "inbox", 9).unwrap().iter().map(|m| m.id).collect();
    mail.mark_all_seen(&ids, true).unwrap();
    mail.mark_all_starred(&ids[..2], true).unwrap();
    other.examine("INBOX").unwrap();
    assert_eq!((other.uid_search("SEEN").unwrap().len(), other.uid_search("FLAGGED").unwrap().len()), (4, 2));

    // One that isn't there doesn't stop the others.
    assert!(mail.move_all(&[ids[0], 999_999, ids[1]], Role::Trash).is_err());
    assert_eq!(inbox(&mail).len(), 2);
    mail.new_folder(&account.email, "Entwürfe & Pläne").unwrap();
    let folders = mail.store.overview().unwrap();
    let new = folders.iter().find(|f| f.display == "Entwürfe & Pläne").expect("the folder");
    mail.move_into(&ids[2..], new.id).unwrap();
    assert!(inbox(&mail).is_empty());
    mail.sync(&account.email, Some("Entwürfe & Pläne"), 10).unwrap();
    assert_eq!(mail.store.list(Viewer::Person, &List::Folder(new.id), Only::All, None, 9).unwrap().len(), 2);
    other.examine("Trash").unwrap();
    assert_eq!(other.uid_search("ALL").unwrap().len(), 2);
}

/// A mail with a picture in its text and a file, after `filler` bytes of text.
#[test]
#[ignore = "needs GreenMail"]
fn labels_reach_other_devices() {
    let (mut phone, account) = device("labels", &["Archive"]);
    let mut other = other_app(&account);
    other.append("INBOX", &letter("Plan", "one")).finish().unwrap();
    other.append("INBOX", &letter("Bill", "two")).finish().unwrap();
    phone.sync(&account.email, None, 50).unwrap();
    let ids = first_two(&phone);
    let label = phone.store.add_label("Größe 1", Some(2)).unwrap();
    phone.label_all(&ids, label, true).unwrap();
    phone.label_all(&ids[..1], label, false).unwrap();

    // Another device learns the name, and which mail has it.
    let mut laptop = Mail::new(Store::in_memory().unwrap(), Box::new(MemoryStore::default()), server().tls());
    laptop.add_with_password(&account, PASSWORD).unwrap();
    laptop.sync(&account.email, None, 50).unwrap();
    let there = laptop.store.labels().unwrap();
    assert_eq!(there.iter().map(|l| (l.name.as_str(), l.unread)).collect::<Vec<_>>(), [("Größe 1", 1)]);
    let mail = laptop.store.labelled(there[0].id).unwrap();
    let subject = |mail: &Mail, id: i64| mail.store.message(Viewer::Person, id).unwrap().unwrap().summary.subject;
    assert_eq!(subject(&laptop, mail[0]), subject(&phone, ids[1]));

    // Moved, it still has the label. Deleted there, it is gone here too.
    laptop.move_all(&mail, Role::Archive).unwrap();
    laptop.sync(&account.email, None, 50).unwrap();
    laptop.sync(&account.email, Some("Archive"), 50).unwrap();
    assert_eq!(laptop.store.labelled(there[0].id).unwrap().len(), 1);
    laptop.delete_label(there[0].id).unwrap();
    phone.sync(&account.email, None, 50).unwrap();
    phone.sync(&account.email, Some("Archive"), 50).unwrap();
    assert!(phone.store.labelled(label).unwrap().is_empty());
}

fn first_two(mail: &Mail) -> Vec<i64> {
    mail.store.newest(Viewer::Person, "inbox", 2).unwrap().iter().map(|m| m.id).collect()
}

fn pictured(filler: usize) -> Vec<u8> {
    let picture = image::RgbImage::from_fn(600, 300, |x, y| image::Rgb([x as u8, y as u8, 7]));
    let mut png = std::io::Cursor::new(Vec::new());
    picture.write_to(&mut png, image::ImageFormat::Png).unwrap();
    let picture = base64::Engine::encode(&base64::engine::general_purpose::STANDARD, png.into_inner());
    let lines: Vec<_> = picture.as_bytes().chunks(76).map(|l| std::str::from_utf8(l).unwrap()).collect();
    let picture = lines.join("\r\n");
    format!(
        "From: Emma <emma@example.com>\r\nSubject: Pictured\r\nContent-Type: multipart/mixed; boundary=x\r\n\r\n\
         --x\r\nContent-Type: text/html\r\n\r\n<p>beginning <img src=\"cid:p@x\"></p>\r\n{}<p>the ending</p>\r\n\
         --x\r\nContent-Type: image/png\r\nContent-ID: <p@x>\r\nContent-Transfer-Encoding: base64\r\n\r\n{picture}\r\n\
         --x\r\nContent-Type: image/png; name=big.png\r\nContent-Disposition: attachment\r\n\
         Content-Transfer-Encoding: base64\r\n\r\n{picture}\r\n--x--\r\n",
        "<p>0123456789abcdef</p>\r\n".repeat(filler / 26)
    )
    .into_bytes()
}

#[test]
#[ignore = "needs GreenMail"]
fn a_large_mail_is_fetched_whole_when_opened() {
    let (mut mail, account) = device("whole", &[]);
    other_app(&account).append("INBOX", &pictured(1_200_000)).finish().unwrap();
    mail.sync(&account.email, None, 10).unwrap();
    let id = mail.store.newest(Viewer::Person, "inbox", 1).unwrap()[0].id;
    let begun = mail.store.message(Viewer::Person, id).unwrap().unwrap();
    assert!(begun.partial && begun.attachments.is_empty());
    assert!(mail.complete(id).unwrap());
    let whole = mail.store.message(Viewer::Person, id).unwrap().unwrap();
    assert!(!whole.partial && whole.html.unwrap().contains("the ending"));
    assert_eq!((whole.attachments.len(), whole.summary.files), (2, 1));
    assert!(!mail.complete(id).unwrap(), "there is nothing left to fetch");
}

#[test]
#[ignore = "needs GreenMail"]
fn pictures_of_a_mail_are_made_while_syncing_or_when_asked() {
    let (mut mail, account) = device("cid", &[]);
    let folder = std::env::temp_dir().join(format!("lightmail-test-pictures-{}", std::process::id()));
    let mut other = other_app(&account);
    other.append("INBOX", &pictured(0)).finish().unwrap();
    // Without a place for pictures, none are made.
    mail.sync(&account.email, None, 10).unwrap();
    let pictures = Pictures::open(&folder.join("pictures.db")).unwrap();
    let id = mail.store.newest(Viewer::Person, "inbox", 1).unwrap()[0].id;
    let key = format!("cid:{id}:p@x");
    assert_eq!(pictures.get(&key).unwrap(), None);
    let raw = mail.raw(id).unwrap();
    let inline = pictures.make(&key, &raw).unwrap().expect("the picture in the text");
    assert!(inline.starts_with(b"\x89PNG"));
    assert!(pictures.get(&format!("thumb:{id}:0")).unwrap().flatten().is_some());

    mail.pictures = Some(pictures);
    other.append("INBOX", &pictured(100)).finish().unwrap();
    mail.sync(&account.email, None, 10).unwrap();
    let id = mail.store.newest(Viewer::Person, "inbox", 1).unwrap().iter().map(|m| m.id).max().unwrap();
    let pictures = mail.pictures.as_ref().unwrap();
    assert!(pictures.get(&format!("thumb:{id}:0")).unwrap().flatten().is_some());
    assert!(pictures.get(&format!("cid:{id}:p@x")).unwrap().flatten().is_some());
    std::fs::remove_dir_all(folder).unwrap();
}

#[test]
#[ignore = "needs GreenMail"]
fn formatted_mail_is_sent_with_its_pictures() {
    let (mut mail, account) = device("html", &["Sent"]);
    let draft = Draft {
        to: account.email.clone(),
        subject: "Formatted".into(),
        text: "Hello you".into(),
        html: Some("<p>Hello <b>you</b></p><img src=\"cid:s@x\">".into()),
        in_reply_to: Some("b@example.com".into()),
        references: vec!["a@example.com".into()],
        inline: vec![Inline {
            cid: "s@x".into(),
            name: "s.png".into(),
            kind: "image/png".into(),
            content: vec![1; 40],
        }],
        attachments: vec![File { name: "a.bin".into(), kind: "application/octet-stream".into(), content: vec![2; 9] }],
        ..Default::default()
    };
    mail.send(&account.email, &draft).unwrap();
    mail.sync(&account.email, None, 10).unwrap();
    let id = mail.store.newest(Viewer::Person, "inbox", 1).unwrap()[0].id;
    let read = mail.store.message(Viewer::Person, id).unwrap().unwrap();
    assert!(read.html.unwrap().contains("<b>you</b>"));
    assert_eq!(read.text.trim_end(), "Hello you");
    assert_eq!(read.references, ["a@example.com", "b@example.com"]);
    assert_eq!(read.summary.files, 1);
    let inline = read.attachments.iter().position(|a| a.inline).expect("the picture");
    assert_eq!(mail.attachment(id, inline).unwrap(), vec![1; 40]);
}

/// What arrives and is sent when the servers can only be reached through `proxy`.
fn all_mail_goes_through(name: &str, host: &str, proxy: &Proxy) -> (Mail, Account) {
    let direct = server().account(name);
    let mut other = other_app(&direct);
    other.create("Sent").unwrap();
    other.append("INBOX", &letter("Through", "the other computer")).finish().unwrap();
    let account = Account {
        imap: Server::new(host, server().imaps, Security::Tls),
        smtp: Server::new(host, server().smtps, Security::Tls),
        way: Way::Own(proxy.clone()),
        ..direct
    };
    let mut mail = Mail::new(Store::in_memory().unwrap(), Box::new(MemoryStore::default()), server().tls());
    mail.add_with_password(&account, PASSWORD).unwrap();
    assert_eq!(mail.sync(&account.email, None, 10).unwrap()[0].1.added, 1);
    let file = File { name: "a.bin".into(), kind: "application/octet-stream".into(), content: vec![7; 3_000_000] };
    let draft =
        Draft { to: account.email.clone(), subject: "Back".into(), attachments: vec![file], ..Default::default() };
    assert!(matches!(mail.send(&account.email, &draft).unwrap().copy, SentCopy::Saved));
    mail.sync(&account.email, None, 10).unwrap();
    assert_eq!(inbox(&mail), ["Back", "Through"]);
    let id = mail.store.newest(Viewer::Person, "inbox", 1).unwrap()[0].id;
    assert_eq!(mail.attachment(id, 0).unwrap().len(), 3_000_000);
    // A password belongs in the key store, not in the settings.
    let saved = mail.store.account(&account.email).unwrap().unwrap();
    assert!(matches!(&saved.way, Way::Own(p) if p.password.is_empty() && p.host == proxy.host), "{saved:?}");
    (mail, saved)
}

#[test]
#[ignore = "needs GreenMail"]
fn a_proxy_carries_everything_and_nothing_goes_around_it() {
    for (name, via) in [("socks", Via::Socks5), ("http", Via::Http)] {
        let far = proxies::Far::start(via);
        // Only the proxy knows a computer with this name.
        let (mut mail, account) = all_mail_goes_through(name, "mail.invalid", &far.proxy());
        let email = &account.email;
        assert_eq!(far.visits(), 4, "signing in, fetching, sending and keeping a copy");

        // A wrong password changes nothing.
        let wrong = Proxy { password: "wrong".into(), ..far.proxy() };
        assert!(matches!(mail.set_way(email, Way::Own(wrong)), Err(Error::SignIn(_))));
        mail.close_connections();
        mail.sync(email, None, 10).unwrap();
        // The password isn't shown to the person, so it comes back empty.
        mail.set_way(email, Way::Own(Proxy { password: String::new(), ..far.proxy() })).unwrap();
        mail.close_connections();
        mail.sync(email, None, 10).unwrap();

        // Without its own proxy it can't be reached, until the whole app has one.
        mail.set_way(email, Way::App).unwrap();
        assert!(mail.sync(email, None, 10).is_err());
        mail.set_app_proxy(Some(far.proxy())).unwrap();
        mail.sync(email, None, 10).unwrap();
        mail.close_connections();
        mail.sync(email, None, 10).unwrap();
        mail.set_way(email, Way::Direct).unwrap();
        assert!(mail.sync(email, None, 10).is_err(), "this account stays off the app's proxy");

        // A proxy that can't reach the servers isn't taken over.
        mail.set_way(email, Way::App).unwrap();
        far.close();
        assert!(mail.set_app_proxy(Some(far.proxy())).is_err());
        mail.close_connections();
        let failed = mail.sync(email, None, 10);
        assert!(matches!(failed, Err(Error::Proxy(_))), "{failed:?}");
    }
}

#[test]
#[ignore = "needs GreenMail"]
fn a_server_on_this_computer_needs_no_proxy() {
    let (mut mail, account) = device("signin2", &[]);
    let far = proxies::Far::start(Via::Socks5);
    mail.set_app_proxy(Some(far.proxy())).unwrap();
    let before = far.visits();
    mail.sync(&account.email, None, 10).unwrap();
    assert_eq!(far.visits(), before);
}

#[test]
#[ignore = "needs GreenMail"]
fn a_server_with_ssh_is_a_proxy_too() {
    for question in [false, true] {
        let far = proxies::Ssh::start(question);
        let unknown = far.proxy();
        let mail = Mail::new(Store::in_memory().unwrap(), Box::new(MemoryStore::default()), server().tls());
        // The person confirms the server's key before any password is sent.
        let key = match mail.try_proxy(&unknown) {
            Err(Error::UnknownKey(key)) => key,
            other => panic!("{other:?}"),
        };
        assert_eq!((key.as_str(), far.passwords()), (far.key.as_str(), 0));
        let other = Proxy { known_key: Some("SHA256:other".into()), ..unknown.clone() };
        assert!(matches!(mail.try_proxy(&other), Err(Error::Proxy(text)) if text.contains("another key")));
        assert_eq!(far.passwords(), 0);

        let known = Proxy { known_key: Some(key), ..unknown };
        let wrong = Proxy { password: "wrong".into(), ..known.clone() };
        assert!(matches!(mail.try_proxy(&wrong), Err(Error::SignIn(_))));
        if question {
            mail.try_proxy(&known).unwrap();
            continue;
        }
        let (mut mail, account) = all_mail_goes_through("ssh", "mail.invalid", &known);
        // The connection breaks: the next try opens a new one by itself.
        far.hang_up();
        mail.sync(&account.email, None, 10).unwrap();
        far.close();
        assert!(mail.sync(&account.email, None, 10).is_err());
    }
}

/// The real OpenSSH, with a key from the person's folder.
#[test]
#[ignore = "needs GreenMail and sshd"]
fn openssh_lets_a_key_in() {
    let Some(home) = std::env::var_os("LIGHTMAIL_SSH_HOME").map(PathBuf::from) else {
        // Run again with another home folder, so no real key is ever used.
        let home = std::env::temp_dir().join(format!("lightmail-ssh-{}", std::process::id()));
        std::fs::create_dir_all(home.join(".ssh")).unwrap();
        let port = free_port();
        for key in ["host", ".ssh/id_ed25519"] {
            let made =
                Command::new("ssh-keygen").args(["-q", "-t", "ed25519", "-N", "", "-f"]).arg(home.join(key)).status();
            assert!(made.unwrap().success());
        }
        let at = home.display();
        let config = format!(
            "Port {port}\nListenAddress 127.0.0.1\nHostKey {at}/host\nPidFile none\nUsePAM no\nStrictModes no\n\
             PasswordAuthentication no\nKbdInteractiveAuthentication no\nAuthorizedKeysFile {at}/.ssh/id_ed25519.pub\n"
        );
        std::fs::write(home.join("config"), config).unwrap();
        let mut sshd = Command::new("/usr/sbin/sshd")
            .args(["-D", "-e", "-f"])
            .arg(home.join("config"))
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let again = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "openssh_lets_a_key_in", "--include-ignored"])
            .envs([("LIGHTMAIL_SSH_HOME", home.as_os_str()), ("HOME", home.as_os_str())])
            .env("LIGHTMAIL_SSH_PORT", port.to_string())
            .env_remove("SSH_AUTH_SOCK")
            .output()
            .unwrap();
        let _ = (sshd.kill(), sshd.wait(), std::fs::remove_dir_all(&home));
        assert!(again.status.success(), "{}", String::from_utf8_lossy(&again.stdout));
        return;
    };
    let user = Command::new("id").arg("-un").output().unwrap().stdout;
    let mut proxy = Proxy {
        via: Via::Ssh,
        host: "127.0.0.1".into(),
        port: std::env::var("LIGHTMAIL_SSH_PORT").unwrap().parse().unwrap(),
        username: String::from_utf8(user).unwrap().trim().into(),
        password: String::new(),
        known_key: None,
    };
    let mail = Mail::new(Store::in_memory().unwrap(), Box::new(MemoryStore::default()), server().tls());
    let Err(Error::UnknownKey(key)) = mail.try_proxy(&proxy) else { panic!("the key is new") };
    let shown = Command::new("ssh-keygen").arg("-lf").arg(home.join("host.pub")).output().unwrap().stdout;
    assert!(String::from_utf8(shown).unwrap().contains(&key), "the same words as OpenSSH uses");
    proxy.known_key = Some(key);
    all_mail_goes_through("key", "mail.localhost", &proxy);
}
