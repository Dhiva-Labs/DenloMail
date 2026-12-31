//! The whole app against a real mail server (GreenMail), driven through its
//! screens like a person would, only without a window. Run with
//! DENLOMAIL_GREENMAIL=/path/to/greenmail-standalone.jar cargo test -- --include-ignored

use denlomail_app::seen::Seen;
use denlomail_core::imap_client::{self, Credential, Session};
use denlomail_core::secrets::MemoryStore;
use denlomail_core::tls::Tls;
use denlomail_core::{Account, AuthKind, Server};
use denlomail_engine::Setup;
use denlomail_kit::stage::{Key, Mods};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

const ME: &str = "me@example.com";
const PASSWORD: &str = "secret-for-this-test";
const DESIGNED: &str = "<html><body style=\"background:#eee\"><table width=\"600\" align=\"center\" bgcolor=\"#ffffff\"><tr><td><h1>Spring</h1><p>New things are here.</p></td></tr></table></body></html>";

struct Post {
    child: Child,
    folder: PathBuf,
    imap: u16,
    smtp: u16,
}

impl Drop for Post {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

fn free_port() -> u16 {
    TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port()
}

impl Post {
    fn start(name: &str) -> Self {
        let jar = std::env::var("DENLOMAIL_GREENMAIL").expect("DENLOMAIL_GREENMAIL names the GreenMail jar");
        let folder = std::env::temp_dir().join(format!("denlomail-whole-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let (imap, smtp) = (free_port(), free_port());
        let child = Command::new("java")
            .arg("-Xmx160m")
            .args([format!("-Dgreenmail.imap.port={imap}"), "-Dgreenmail.imap.hostname=127.0.0.1".into()])
            .args([format!("-Dgreenmail.smtp.port={smtp}"), "-Dgreenmail.smtp.hostname=127.0.0.1".into()])
            .arg("-Dgreenmail.users.login=email")
            .arg(format!("-Dgreenmail.users=me:{PASSWORD}@example.com,sam:{PASSWORD}@example.com"))
            .args(["-jar", &jar])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("java runs");
        let end = Instant::now() + Duration::from_secs(30);
        while TcpStream::connect(("127.0.0.1", imap)).is_err() || TcpStream::connect(("127.0.0.1", smtp)).is_err() {
            assert!(Instant::now() < end, "the mail server starts");
            std::thread::sleep(Duration::from_millis(100));
        }
        Post { child, folder, imap, smtp }
    }

    fn session(&self, email: &str) -> Session {
        let account = Account {
            email: email.into(),
            name: String::new(),
            username: email.into(),
            imap: Server::parse(&format!("127.0.0.1:{}", self.imap), 993).unwrap(),
            smtp: Server::parse(&format!("127.0.0.1:{}", self.smtp), 465).unwrap(),
            auth: AuthKind::Password,
            server_files_sent: false,
            way: Default::default(),
        };
        imap_client::connect(&account, &Credential::Password(PASSWORD.into()), &Tls::system().unwrap()).unwrap()
    }

    /// How many mails in this folder answer to the question.
    fn count(&self, email: &str, folder: &str, question: &str) -> usize {
        let mut session = self.session(email);
        match session.examine(folder) {
            Ok(_) => session.uid_search(question).map_or(0, |found| found.len()),
            Err(_) => 0,
        }
    }

    fn raw(&self, email: &str, folder: &str) -> String {
        let mut session = self.session(email);
        session.examine(folder).unwrap();
        let fetched = session.uid_fetch("1:*", "BODY.PEEK[]").unwrap();
        fetched.iter().filter_map(|m| m.body()).map(|b| String::from_utf8_lossy(b).into_owned()).collect()
    }
}

fn app(folder: &Path, touch: bool) -> Seen {
    let start = Setup {
        data: folder.join("mail"),
        secrets: Box::new(MemoryStore::default()),
        tls: Tls::system().unwrap(),
        save: Box::new(|_, content| Ok(format!("Saved {} bytes", content.len()))),
    };
    std::fs::create_dir_all(folder.join("mail")).unwrap();
    let (w, h) = if touch { (412.0, 915.0) } else { (1360.0, 860.0) };
    Seen::new(start, touch, w, h, 1.0).unwrap()
}

struct Person(Seen);

impl Person {
    fn sees(&self, name: &str) -> bool {
        self.0.stage.named().iter().any(|n| n.seen && n.name.contains(name))
    }

    fn until(&mut self, what: &str, check: impl Fn(&Self) -> bool) {
        let end = Instant::now() + Duration::from_secs(25);
        while !check(self) {
            if Instant::now() > end {
                let _ = self.0.save(&std::env::temp_dir().join("denlomail-whole-failed.png"));
                let names: Vec<String> =
                    self.0.stage.named().iter().filter(|n| n.seen).map(|n| n.name.chars().take(40).collect()).collect();
                panic!("never happened: {what}\n{names:#?}");
            }
            self.0.run(0.05);
        }
    }

    fn waits_for(&mut self, name: &str) {
        self.until(name, |p| p.sees(name));
    }

    fn clicks(&mut self, name: &str) {
        self.waits_for(name);
        assert!(self.0.click(name), "{name}");
        self.0.run(0.45);
    }

    fn types(&mut self, field: &str, text: &str) {
        self.clicks(field);
        self.0.typed(text);
        self.0.run(0.1);
    }

    fn presses(&mut self, key: Key, ctrl: bool) {
        let now = self.0.now();
        self.0.stage.key(&key, Mods { ctrl, ..Default::default() }, None, now);
        self.0.stage.mods = Mods::default();
        self.0.run(0.3);
    }
}

fn signs_in(post: &Post, person: &mut Person) {
    person.types("Mail address", "me@home.invalid");
    person.clicks("Continue");
    person.types("Receiving server", &format!("127.0.0.1:{}", post.imap));
    person.types("Sending server", &format!("127.0.0.1:{}", post.smtp));
}

fn add_mails(post: &Post) {
    let mut session = post.session(ME);
    for folder in ["Sent", "Drafts", "Trash", "Archive", "Work"] {
        session.create(folder).unwrap();
    }
    let mails = [
        "Subject: Old\r\nFrom: Ann <ann@example.com>\r\nTo: me@example.com\r\nMessage-ID: <old@x>\r\n\r\nold\r\n".to_owned(),
        format!("Subject: Spring news\r\nFrom: Garden Shop <news@shop.example>\r\nTo: me@example.com\r\nList-Unsubscribe: <mailto:x@shop.example>\r\nMessage-ID: <news@x>\r\nMIME-Version: 1.0\r\nContent-Type: text/html; charset=utf-8\r\n\r\n{DESIGNED}\r\n"),
        "Subject: Question\r\nFrom: Sam Hill <sam@example.com>\r\nTo: me@example.com\r\nMessage-ID: <q@x>\r\n\r\nAre you coming?\r\n".to_owned(),
    ];
    for mail in mails {
        session.append("INBOX", mail.as_bytes()).finish().unwrap();
        std::thread::sleep(Duration::from_millis(1100));
    }
}

#[test]
#[ignore = "needs GreenMail"]
fn a_day_with_the_app() {
    let post = Post::start("desk");
    add_mails(&post);
    let mut p = Person(app(&post.folder, false));
    signs_in(&post, &mut p);
    // A wrong password is said, and can be put right.
    p.types("Password", "wrong");
    p.clicks("Connect");
    p.waits_for("refused");
    // The address has to be the one the server knows.
    p.clicks("Mail address");
    p.presses(Key::Char("a".into()), true);
    p.0.typed(ME);
    p.0.run(0.2);
    if !p.sees("Receiving server") {
        p.clicks("Continue");
        p.waits_for("Receiving server");
        for (field, port) in [("Receiving server", post.imap), ("Sending server", post.smtp)] {
            p.clicks(field);
            p.presses(Key::Char("a".into()), true);
            p.0.typed(&format!("127.0.0.1:{port}"));
        }
    }
    p.clicks("Password");
    p.presses(Key::Char("a".into()), true);
    p.0.typed(PASSWORD);
    p.clicks("Connect");

    // The list is there, and reading marks a mail as read at the server.
    p.waits_for("Unread, Sam Hill, Question");
    p.clicks("Unread, Garden Shop, Spring news");
    p.until("the designed mail is drawn", |p| {
        p.0.stage.named().iter().any(|n| n.role == denlomail_kit::node::Role::Mail && n.name.contains("New things"))
    });
    p.until("the server knows it was read", |_| post.count(ME, "INBOX", "SEEN") == 1);

    // Answering, with formatting; undone once, then sent.
    p.clicks("Unread, Sam Hill, Question");
    p.clicks("Reply");
    p.waits_for("Send");
    p.0.typed("Yes, ");
    p.presses(Key::Char("b".into()), true);
    p.0.typed("gladly");
    p.0.run(0.2);
    p.presses(Key::Enter, true);
    p.clicks("Undo");
    p.waits_for("Send");
    assert_eq!(post.count("sam@example.com", "INBOX", "ALL"), 0, "an undone mail stays here");
    p.presses(Key::Enter, true);
    p.until("Sam gets the answer", |_| post.count("sam@example.com", "INBOX", "ALL") == 1);
    let answer = post.raw("sam@example.com", "INBOX");
    for part in ["multipart/alternative", "In-Reply-To: <q@x>", "gladly</b>", "Subject: Re: Question"] {
        assert!(answer.contains(part), "{part} in {answer}");
    }
    p.until("a copy is in Sent", |_| post.count(ME, "Sent", "ALL") == 1);

    // Archiving can be undone; a star reaches the server.
    p.clicks("Ann, Old");
    p.clicks("Archive");
    p.clicks("Undo");
    p.waits_for("Ann, Old");
    p.clicks("Ann, Old");
    p.clicks("Star");
    p.until("the star is at the server", |_| post.count(ME, "INBOX", "FLAGGED") == 1);
    p.clicks("Move to a folder");
    p.clicks("Work");
    p.until("it is in the folder", |_| post.count(ME, "Work", "ALL") == 1);

    // Search, and what is written but not sent is a draft.
    p.types("Search mail", "spring");
    p.waits_for("Garden Shop, Spring news");
    p.until("only what was found is listed", |p| !p.sees("Sam Hill, Question"));
    p.clicks("Clear the search");
    p.clicks("Write");
    p.0.typed("sam@example.com");
    p.presses(Key::Enter, false);
    p.types("Subject", "Later");
    p.presses(Key::Escape, false);
    p.until("the draft is saved", |_| post.count(ME, "Drafts", "SUBJECT Later") == 1);

    // Every colour system can be chosen, and is remembered.
    p.clicks("Settings");
    p.clicks("Look and colours");
    let before = p.0.stage.painter.pixels[..400].to_vec();
    p.clicks("Rose and Pistachio");
    assert_ne!(before, p.0.stage.painter.pixels[..400]);
    let store = denlomail_core::store::Store::open(&post.folder.join("mail/mail.db")).unwrap();
    p.until("the choice is kept", |_| store.setting("scheme").unwrap().as_deref() == Some("rose"));
}

#[test]
#[ignore = "needs GreenMail"]
fn the_same_on_a_phone() {
    let post = Post::start("phone");
    add_mails(&post);
    let mut p = Person(app(&post.folder, true));
    p.types("Mail address", ME);
    p.clicks("Continue");
    p.types("Receiving server", &format!("127.0.0.1:{}", post.imap));
    p.types("Sending server", &format!("127.0.0.1:{}", post.smtp));
    p.types("Password", PASSWORD);
    p.clicks("Connect");
    p.waits_for("Unread, Sam Hill, Question");
    p.clicks("Unread, Sam Hill, Question");
    p.waits_for("Are you coming?");
    p.presses(Key::Back, false);
    p.waits_for("Garden Shop");

    // A finger pulls a line to the right: archived.
    let line = p.0.stage.named().iter().find(|n| n.name.starts_with("Unread, Ann")).unwrap().at;
    let (y, start) = ((line[1] + line[3]) / 2.0, p.0.now());
    p.0.stage.finger_down(60.0, y, start);
    for i in 1..=12 {
        p.0.stage.finger_moved(60.0 + 22.0 * i as f32, y, start + 0.016 * f64::from(i));
    }
    p.0.stage.finger_up(324.0, y, start + 0.21);
    p.until("it is gone from the list", |p| !p.sees("Unread, Ann"));
    p.until("it is in the archive", |_| post.count(ME, "Archive", "ALL") == 1);

    p.clicks("Write");
    p.0.typed("sam@example.com,");
    p.types("Subject", "From my phone");
    p.clicks("Send");
    p.until("Sam gets it", |_| post.count("sam@example.com", "INBOX", "SUBJECT phone") == 1);
}
