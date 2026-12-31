//! Checks that the built-in servers answer, encrypted, with the sign-in method
//! the app uses. Nobody signs in. Run: cargo run --example check_servers

use denlomail_core::account::{Account, AuthKind};
use denlomail_core::{imap_client, provider, tls::Tls};

fn main() -> denlomail_core::Result<()> {
    let tls = Tls::system()?;
    for (name, imap, smtp) in provider::known_servers() {
        let email = "check@example.com".to_owned();
        let account = Account {
            username: email.clone(),
            email,
            name: String::new(),
            imap,
            smtp,
            auth: AuthKind::Password,
            server_files_sent: false,
            way: Default::default(),
        };
        let receiving = imap_client::open(&account, &tls).and_then(|mut client| {
            let can = client.capabilities()?;
            let methods = ["AUTH=XOAUTH2", "AUTH=PLAIN", "LOGINDISABLED", "IDLE", "CONDSTORE", "SPECIAL-USE"];
            Ok(methods.into_iter().filter(|m| can.has_str(m)).collect::<Vec<_>>().join(" "))
        });
        let sending = denlomail_core::send::check(&account, &tls);
        println!("{name}\n  {}: {}", account.imap.host, show(receiving));
        println!("  {}: {}", account.smtp.host, show(sending.map(|()| "answers".to_owned())));
    }
    for domain in std::env::args().skip(1) {
        match provider::find(&format!("check@{domain}"), None) {
            Ok(found) => {
                println!("{domain}: {} ({}, {})", found.service, found.account.imap.host, found.account.smtp.host)
            }
            Err(e) => println!("{domain}: {e}"),
        }
    }
    Ok(())
}

fn show(result: denlomail_core::Result<String>) -> String {
    result.unwrap_or_else(|e| format!("FAILED: {e}"))
}
