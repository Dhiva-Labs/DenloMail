//! Which servers an address uses, so a person only types address and password.

use crate::account::{Account, AuthKind, Security, Server, split_address};
use crate::error::{Error, Result};
use crate::proxy::{Route, Way};
use crate::{autoconfig, dns};

/// The settings found for an address, before anyone has signed in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    pub account: Account,
    /// "Gmail", "Hostinger", or the domain for a server we only looked up.
    pub service: String,
    /// What the person has to know before typing a password.
    pub hint: Option<&'static str>,
    /// The page where that is done.
    pub help_url: Option<&'static str>,
    /// Only a password made for one app works here.
    pub app_password: bool,
}

struct Known {
    name: &'static str,
    domains: &'static [&'static str],
    /// Mail for other domains ends up at hosts with these endings.
    mx: &'static [&'static str],
    imap: (&'static str, u16, Security),
    smtp: (&'static str, u16, Security),
    auth: AuthKind,
    server_files_sent: bool,
    hint: Option<&'static str>,
    help_url: Option<&'static str>,
}

/// Providers that no mail app of another maker can reach.
struct Closed {
    domains: &'static [&'static str],
    mx: &'static [&'static str],
    why: &'static str,
}

static CLOSED: &[Closed] = &[
    Closed {
        domains: &["proton.me", "protonmail.com", "pm.me"],
        mx: &["protonmail.ch"],
        why: "Proton Mail lets other mail apps in only through its paid Bridge program, which Denlo Mail doesn't work with yet",
    },
    Closed {
        domains: &["tuta.com", "tutanota.com", "tutanota.de", "tutamail.com", "tuta.io", "keemail.me"],
        mx: &["tutanota.de"],
        why: "Tuta doesn't let other mail apps in, so its mail can only be read in Tuta's own apps",
    },
];

const APP_PASSWORD: &str = "Create an app password there once and use it here. Your normal password won't work.";
const GOOGLE: &str = "Turn on 2-Step Verification at Google first. Then create an app password there once and use it here. Your normal password won't work.";
const APPLE: &str = "Create an app-specific password there, under Sign-In and Security, and use it here. Your normal password won't work.";
const ZOHO: &str = "Turn on IMAP in Zoho's settings first; new free accounts don't have it. With two-step sign-in, use an app password.";
const IMAP_IS_OFF: &str = "IMAP is off at first. Turn it on in your mailbox under Settings, POP3 and IMAP. With two-step sign-in, use an app password.";

use Security::{StartTls, Tls};

static KNOWN: &[Known] = &[
    Known {
        name: "Outlook",
        domains: &["outlook.com", "hotmail.com", "live.com", "msn.com", "outlook.in", "hotmail.co.uk"],
        mx: &["olc.protection.outlook.com"],
        imap: ("outlook.office365.com", 993, Tls),
        smtp: ("smtp-mail.outlook.com", 587, StartTls),
        auth: AuthKind::Microsoft,
        server_files_sent: true,
        hint: Some("IMAP is off in new Outlook.com mailboxes. Turn it on under Settings, Mail, Forwarding and IMAP."),
        help_url: Some("https://support.microsoft.com/office/8361e398-8af4-4e97-b147-6c6c4ac95353"),
    },
    Known {
        name: "Microsoft 365",
        domains: &[],
        mx: &["mail.protection.outlook.com", "mx.microsoft"],
        imap: ("outlook.office365.com", 993, Tls),
        smtp: ("smtp.office365.com", 587, StartTls),
        auth: AuthKind::Microsoft,
        server_files_sent: true,
        hint: Some("Some companies must allow the app before you can sign in."),
        help_url: None,
    },
    Known {
        name: "Gmail",
        domains: &["gmail.com", "googlemail.com"],
        mx: &["google.com", "googlemail.com"],
        imap: ("imap.gmail.com", 993, Tls),
        smtp: ("smtp.gmail.com", 465, Tls),
        auth: AuthKind::Password,
        server_files_sent: true,
        hint: Some(GOOGLE),
        help_url: Some("https://myaccount.google.com/apppasswords"),
    },
    Known {
        name: "AOL",
        domains: &["aol.com", "aim.com"],
        mx: &[],
        imap: ("imap.aol.com", 993, Tls),
        smtp: ("smtp.aol.com", 465, Tls),
        auth: AuthKind::Password,
        server_files_sent: false,
        hint: Some(APP_PASSWORD),
        help_url: Some("https://login.aol.com/account/security"),
    },
    Known {
        name: "Yahoo",
        domains: &["yahoo.com", "ymail.com", "rocketmail.com"],
        mx: &["yahoodns.net", "mail.yahoo.com"],
        imap: ("imap.mail.yahoo.com", 993, Tls),
        smtp: ("smtp.mail.yahoo.com", 465, Tls),
        auth: AuthKind::Password,
        server_files_sent: false,
        hint: Some(APP_PASSWORD),
        help_url: Some("https://login.yahoo.com/account/security"),
    },
    Known {
        name: "iCloud",
        domains: &["icloud.com", "me.com", "mac.com"],
        mx: &["icloud.com"],
        imap: ("imap.mail.me.com", 993, Tls),
        smtp: ("smtp.mail.me.com", 587, StartTls),
        auth: AuthKind::Password,
        server_files_sent: false,
        hint: Some(APPLE),
        help_url: Some("https://account.apple.com"),
    },
    Known {
        name: "Fastmail",
        domains: &["fastmail.com", "fastmail.fm"],
        mx: &["messagingengine.com"],
        imap: ("imap.fastmail.com", 993, Tls),
        smtp: ("smtp.fastmail.com", 465, Tls),
        auth: AuthKind::Password,
        server_files_sent: false,
        hint: Some(APP_PASSWORD),
        help_url: Some("https://app.fastmail.com/settings/security"),
    },
    Known {
        name: "Zoho Mail",
        domains: &["zoho.com", "zohomail.com"],
        mx: &[],
        imap: ("imap.zoho.com", 993, Tls),
        smtp: ("smtp.zoho.com", 465, Tls),
        auth: AuthKind::Password,
        server_files_sent: false,
        hint: Some(ZOHO),
        help_url: Some("https://www.zoho.com/mail/help/imap-access.html"),
    },
    Known {
        name: "Zoho Mail",
        domains: &[],
        mx: &["zoho.com"],
        imap: ("imappro.zoho.com", 993, Tls),
        smtp: ("smtppro.zoho.com", 465, Tls),
        auth: AuthKind::Password,
        server_files_sent: false,
        hint: Some(ZOHO),
        help_url: Some("https://www.zoho.com/mail/help/imap-access.html"),
    },
    Known {
        name: "Zoho Mail",
        domains: &["zohomail.in"],
        mx: &[],
        imap: ("imap.zoho.in", 993, Tls),
        smtp: ("smtp.zoho.in", 465, Tls),
        auth: AuthKind::Password,
        server_files_sent: false,
        hint: Some(ZOHO),
        help_url: Some("https://www.zoho.com/mail/help/imap-access.html"),
    },
    Known {
        name: "Zoho Mail",
        domains: &[],
        mx: &["zoho.in"],
        imap: ("imappro.zoho.in", 993, Tls),
        smtp: ("smtppro.zoho.in", 465, Tls),
        auth: AuthKind::Password,
        server_files_sent: false,
        hint: Some(ZOHO),
        help_url: Some("https://www.zoho.com/mail/help/imap-access.html"),
    },
    Known {
        name: "Zoho Mail",
        domains: &["zohomail.eu"],
        mx: &[],
        imap: ("imap.zoho.eu", 993, Tls),
        smtp: ("smtp.zoho.eu", 465, Tls),
        auth: AuthKind::Password,
        server_files_sent: false,
        hint: Some(ZOHO),
        help_url: Some("https://www.zoho.com/mail/help/imap-access.html"),
    },
    Known {
        name: "Zoho Mail",
        domains: &[],
        mx: &["zoho.eu"],
        imap: ("imappro.zoho.eu", 993, Tls),
        smtp: ("smtppro.zoho.eu", 465, Tls),
        auth: AuthKind::Password,
        server_files_sent: false,
        hint: Some(ZOHO),
        help_url: Some("https://www.zoho.com/mail/help/imap-access.html"),
    },
    Known {
        name: "Yandex",
        domains: &["yandex.com", "yandex.ru", "ya.ru"],
        mx: &["yandex.net", "yandex.ru"],
        imap: ("imap.yandex.com", 993, Tls),
        smtp: ("smtp.yandex.com", 465, Tls),
        auth: AuthKind::Password,
        server_files_sent: false,
        hint: Some(
            "Allow IMAP and app passwords in the mailbox under Settings, Email clients. Then create an app password and use it here.",
        ),
        help_url: Some("https://id.yandex.com/security/app-passwords"),
    },
    Known {
        name: "Mail.ru",
        domains: &["mail.ru", "bk.ru", "inbox.ru", "list.ru"],
        mx: &["mail.ru"],
        imap: ("imap.mail.ru", 993, Tls),
        smtp: ("smtp.mail.ru", 465, Tls),
        auth: AuthKind::Password,
        server_files_sent: false,
        hint: Some(APP_PASSWORD),
        help_url: Some("https://account.mail.ru/user/2-step-auth/passwords/"),
    },
    Known {
        name: "GMX",
        domains: &["gmx.net", "gmx.de", "gmx.at", "gmx.ch"],
        mx: &["gmx.net"],
        imap: ("imap.gmx.net", 993, Tls),
        smtp: ("mail.gmx.net", 465, Tls),
        auth: AuthKind::Password,
        server_files_sent: false,
        hint: Some(IMAP_IS_OFF),
        help_url: Some("https://hilfe.gmx.net/pop-imap/einschalten.html"),
    },
    Known {
        name: "GMX",
        domains: &["gmx.com", "gmx.us", "gmx.co.uk"],
        mx: &[],
        imap: ("imap.gmx.com", 993, Tls),
        smtp: ("mail.gmx.com", 465, Tls),
        auth: AuthKind::Password,
        server_files_sent: false,
        hint: Some(IMAP_IS_OFF),
        help_url: Some("https://support.gmx.com/pop-imap/toggle.html"),
    },
    Known {
        name: "WEB.DE",
        domains: &["web.de"],
        mx: &[],
        imap: ("imap.web.de", 993, Tls),
        smtp: ("smtp.web.de", 587, StartTls),
        auth: AuthKind::Password,
        server_files_sent: false,
        hint: Some(IMAP_IS_OFF),
        help_url: Some("https://hilfe.web.de/pop-imap/einschalten.html"),
    },
    Known {
        name: "Titan",
        domains: &[],
        mx: &["titan.email"],
        imap: ("imap.titan.email", 993, Tls),
        smtp: ("smtp.titan.email", 465, Tls),
        auth: AuthKind::Password,
        server_files_sent: false,
        hint: None,
        help_url: None,
    },
    Known {
        name: "Namecheap",
        domains: &[],
        mx: &["privateemail.com"],
        imap: ("mail.privateemail.com", 993, Tls),
        smtp: ("mail.privateemail.com", 465, Tls),
        auth: AuthKind::Password,
        server_files_sent: false,
        hint: None,
        help_url: None,
    },
    Known {
        name: "GoDaddy",
        domains: &[],
        mx: &["secureserver.net"],
        imap: ("imap.secureserver.net", 993, Tls),
        smtp: ("smtpout.secureserver.net", 465, Tls),
        auth: AuthKind::Password,
        server_files_sent: false,
        hint: None,
        help_url: None,
    },
    Known {
        name: "Rediffmail Pro",
        domains: &[],
        mx: &["rediffmailpro.com"],
        imap: ("imap.rediffmailpro.com", 993, Tls),
        smtp: ("smtp.rediffmailpro.com", 465, Tls),
        auth: AuthKind::Password,
        server_files_sent: false,
        hint: None,
        help_url: None,
    },
    Known {
        name: "Hostinger",
        domains: &[],
        mx: &["hostinger.com"],
        imap: ("imap.hostinger.com", 993, Tls),
        smtp: ("smtp.hostinger.com", 465, Tls),
        auth: AuthKind::Password,
        server_files_sent: false,
        hint: None,
        help_url: None,
    },
];

impl Known {
    fn account(&self, email: &str) -> Found {
        let server = |(host, port, security): (&str, u16, Security)| Server::new(host, port, security);
        Found {
            account: Account {
                email: email.to_owned(),
                name: String::new(),
                username: email.to_owned(),
                imap: server(self.imap),
                smtp: server(self.smtp),
                auth: self.auth,
                server_files_sent: self.server_files_sent,
                way: Way::App,
            },
            service: self.name.to_owned(),
            hint: self.hint,
            help_url: self.help_url,
            app_password: self.hint.is_some_and(|hint| [APP_PASSWORD, GOOGLE, APPLE].contains(&hint)),
        }
    }
}

/// Google and Yahoo show an app password in groups, with spaces that don't
/// belong to it.
pub(crate) fn without_gaps(account: &Account, password: &str) -> String {
    let joined: String = password.split_whitespace().collect();
    let grouped = ["imap.gmail.com", "imap.mail.yahoo.com", "imap.aol.com"].contains(&account.imap.host.as_str());
    if grouped && joined.len() == 16 && joined.bytes().all(|b| b.is_ascii_lowercase()) {
        joined
    } else {
        password.to_owned()
    }
}

/// Every server in the built-in list, for checking that they still answer.
pub fn known_servers() -> impl Iterator<Item = (&'static str, Server, Server)> {
    KNOWN.iter().map(|k| {
        let found = k.account("check@example.com").account;
        (k.name, found.imap, found.smtp)
    })
}

fn by_domain(domain: &str) -> Option<&'static Known> {
    KNOWN.iter().find(|k| k.domains.contains(&domain))
}

fn is_below(host: &str, end: &str) -> bool {
    let host = host.trim_end_matches('.').to_lowercase();
    host == end || host.strip_suffix(end).is_some_and(|h| h.ends_with('.'))
}

fn by_mail_host(host: &str) -> Option<&'static Known> {
    KNOWN.iter().find(|k| k.mx.iter().any(|end| is_below(host, end)))
}

/// Finds the servers for `email`: the built-in list first, then where the
/// domain's mail is delivered, then what the domain or Mozilla's public list
/// says about itself. Only the domain is ever sent, never the whole address.
pub fn find(email: &str, route: Option<&Route>) -> Result<Found> {
    let email = email.trim();
    let (_, domain) = split_address(email)?;
    if let Some(known) = by_domain(&domain) {
        return Ok(known.account(email));
    }
    if let Some(closed) = CLOSED.iter().find(|c| c.domains.contains(&domain.as_str())) {
        return Err(Error::Closed(closed.why));
    }
    let mail_hosts = dns::mail_hosts(&domain, route).unwrap_or_default();
    if let Some(known) = mail_hosts.iter().find_map(|host| by_mail_host(host)) {
        return Ok(known.account(email));
    }
    let delivers_to = |c: &&Closed| c.mx.iter().any(|end| mail_hosts.iter().any(|host| is_below(host, end)));
    if let Some(closed) = CLOSED.iter().find(delivers_to) {
        return Err(Error::Closed(closed.why));
    }
    match autoconfig::look_up(email, &domain, route) {
        Some(account) => Ok(Found { account, service: domain, hint: None, help_url: None, app_password: false }),
        None => Err(Error::Invalid(format!("no mail server found for {domain}; enter the servers by hand"))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_addresses_need_no_network() {
        let gmail = find("someone@gmail.com", None).unwrap();
        assert_eq!(gmail.service, "Gmail");
        assert_eq!(gmail.account.imap, Server::new("imap.gmail.com", 993, Tls));
        assert_eq!(find("a@Hotmail.com", None).unwrap().account.auth, AuthKind::Microsoft);
    }

    #[test]
    fn own_domains_are_recognised_by_where_their_mail_goes() {
        let name = |host| by_mail_host(host).map(|k| k.name);
        assert_eq!(name("mx1.hostinger.com."), Some("Hostinger"));
        assert_eq!(name("ASPMX.L.GOOGLE.COM"), Some("Gmail"));
        assert_eq!(name("shop-com.mail.protection.outlook.com"), Some("Microsoft 365"));
        assert_eq!(name("hotmail-com.olc.protection.outlook.com"), Some("Outlook"));
        assert_eq!(name("mx-apac.mail.gm0.yahoodns.net"), Some("Yahoo"));
        assert_eq!(name("europe.mta.mail.yahoo.com"), Some("Yahoo"));
        assert_eq!(name("mx01.mail.icloud.com"), Some("iCloud"));
        assert_eq!(name("in1-smtp.messagingengine.com"), Some("Fastmail"));
        assert_eq!(name("mx.zoho.in"), Some("Zoho Mail"));
        assert_eq!(name("mx1.titan.email"), Some("Titan"));
        assert_eq!(name("mx.nothostinger.com"), None);
        assert_eq!(name("mx.hostinger.com.evil.example"), None);
    }

    #[test]
    fn a_closed_provider_is_named_instead_of_asking_for_servers() {
        for address in ["me@proton.me", "me@Tuta.com"] {
            assert!(matches!(find(address, None), Err(Error::Closed(_))), "{address}");
        }
    }

    #[test]
    fn a_provider_with_app_passwords_says_where_to_make_one() {
        for address in ["a@gmail.com", "a@yahoo.com", "a@aol.com", "a@icloud.com", "a@fastmail.com", "a@mail.ru"] {
            let found = find(address, None).unwrap();
            assert!(found.app_password && found.hint.is_some(), "{address}");
            assert!(found.help_url.is_some_and(|url| url.starts_with("https://")), "{address}");
        }
    }

    #[test]
    fn an_app_password_may_be_pasted_with_its_gaps() {
        let gmail = find("a@gmail.com", None).unwrap().account;
        assert_eq!(without_gaps(&gmail, " abcd efgh ijkl mnop\n"), "abcdefghijklmnop");
        assert_eq!(without_gaps(&gmail, "my own pass word"), "my own pass word");
        let mut other = gmail;
        other.imap.host = "imap.example.com".into();
        assert_eq!(without_gaps(&other, "abcd efgh ijkl mnop"), "abcd efgh ijkl mnop");
    }

    #[test]
    fn every_known_server_is_encrypted() {
        for (name, imap, smtp) in known_servers() {
            assert_ne!(imap.security, Security::Plain, "{name}");
            assert_ne!(smtp.security, Security::Plain, "{name}");
        }
    }
}
