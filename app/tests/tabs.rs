//! The tabs of the inbox, driven through the screens without a mail server.

use denlomail_app::seen::Seen;
use denlomail_core::imap_client::{Folder, Role};
use denlomail_core::parse::parse;
use denlomail_core::secrets::MemoryStore;
use denlomail_core::store::{Flags, Incoming, Store};
use denlomail_core::tls::Tls;
use denlomail_core::{Account, AuthKind, Server};
use denlomail_engine::Setup;

const MAILS: [(&str, &str, &str); 4] = [
    ("Omar Vale <omar@example.com>", "The draft budget", ""),
    ("Fern <news@fern.example>", "Winter linen, 30% off", "List-Unsubscribe: <https://fern.example/u>\r\n"),
    ("Northline <no-reply@rail.example>", "Your booking for Monday", ""),
    ("Ada <ada@example.com>", "[garden] Seeds", "List-Id: garden\r\nList-Post: <mailto:garden@lists.example>\r\n"),
];

fn inbox(folder: &std::path::Path) {
    std::fs::create_dir_all(folder).unwrap();
    let mut store = Store::open(&folder.join("mail.db")).unwrap();
    let server = Server::parse("127.0.0.1:1", 993).unwrap();
    let account = Account {
        email: "me@example.com".into(),
        name: String::new(),
        username: "me".into(),
        imap: server.clone(),
        smtp: server,
        auth: AuthKind::Password,
        server_files_sent: false,
        way: Default::default(),
    };
    store.save_account(&account).unwrap();
    let inbox = Folder { name: "INBOX".into(), display: "INBOX".into(), role: Role::Inbox };
    store.save_folders("me@example.com", &[inbox]).unwrap();
    let id = store.folders("me@example.com").unwrap()[0].id;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() as i64;
    let mails: Vec<Incoming> = (1..)
        .zip(MAILS)
        .map(|(uid, (from, subject, more))| {
            let raw = format!("From: {from}\r\nTo: me@example.com\r\nSubject: {subject}\r\n{more}\r\nHello\r\n");
            let received = now - 60 * i64::from(uid);
            Incoming { uid, flags: Flags(0), size: 1, received, partial: false, content: parse(raw.as_bytes()) }
        })
        .collect();
    store.add_messages(id, &mails).unwrap();
}

fn names(seen: &Seen) -> Vec<String> {
    seen.stage.named().iter().map(|n| n.name.to_string()).collect()
}

#[test]
fn each_mail_is_in_its_tab_and_can_be_moved() {
    let folder = std::env::temp_dir().join(format!("denlomail-tabs-{}", std::process::id()));
    inbox(&folder);
    let start = Setup {
        data: folder.clone(),
        secrets: Box::new(MemoryStore::default()),
        tls: Tls::system().unwrap(),
        save: Box::new(|_, _| Err("not here".into())),
    };
    let mut seen = Seen::new(start, false, 1200.0, 800.0, 1.0).unwrap();
    let wait = |seen: &mut Seen, name: &str| {
        for _ in 0..60 {
            if names(seen).iter().any(|n| n.contains(name)) {
                return;
            }
            seen.run(0.1);
        }
        panic!("{name:?} never appeared among {:?}", names(seen));
    };
    let has = |seen: &Seen, name: &str| names(seen).iter().any(|n| n.contains(name));
    wait(&mut seen, "Omar Vale, The draft budget");
    wait(&mut seen, "3 new in other tabs");
    assert!(!has(&seen, "Winter linen"), "an offer among the mail from people");
    assert!(seen.click("Promotions, 1 new"));
    wait(&mut seen, "Fern, Winter linen");
    assert!(!has(&seen, "The draft budget"));
    assert!(seen.click("Forums, 1 new"));
    wait(&mut seen, "[garden] Seeds");
    assert!(seen.click("Updates, 1 new"));
    wait(&mut seen, "Your booking for Monday");
    // What was looked at isn't new any more; what is moved follows its sender.
    assert!(seen.click("Unread, Northline, Your booking for Monday"));
    wait(&mut seen, "More");
    assert!(seen.click("More"));
    wait(&mut seen, "Move to a tab");
    assert!(seen.click("Move to a tab"));
    wait(&mut seen, "Always for this sender");
    seen.run(0.4);
    assert!(seen.click("Primary"));
    seen.run(0.2);
    assert!(seen.click("Move"));
    seen.run(1.0);
    assert!(seen.click("Primary"));
    wait(&mut seen, "Your booking for Monday");
    wait(&mut seen, "The draft budget");
    drop(seen);
    let _ = std::fs::remove_dir_all(&folder);
}
