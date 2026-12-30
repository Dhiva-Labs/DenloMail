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

const APP_PASSWORD: &str = "Create an app password there once and use it here. Your normal password won't work.";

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
        hint: Some(APP_PASSWORD),
        help_url: Some("https://myaccount.google.com/apppasswords"),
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
        }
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

fn by_mail_host(host: &str) -> Option<&'static Known> {
    let host = host.trim_end_matches('.').to_lowercase();
    let ends_with = |end: &str| host == end || host.strip_suffix(end).is_some_and(|h| h.ends_with('.'));
    KNOWN.iter().find(|k| k.mx.iter().any(|end| ends_with(end)))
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
    let mail_hosts = dns::mail_hosts(&domain, route).unwrap_or_default();
    if let Some(known) = mail_hosts.iter().find_map(|host| by_mail_host(host)) {
        return Ok(known.account(email));
    }
    match autoconfig::look_up(email, &domain, route) {
        Some(account) => Ok(Found { account, service: domain, hint: None, help_url: None }),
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
        assert_eq!(name("mx.nothostinger.com"), None);
        assert_eq!(name("mx.hostinger.com.evil.example"), None);
    }

    #[test]
    fn every_known_server_is_encrypted() {
        for (name, imap, smtp) in known_servers() {
            assert_ne!(imap.security, Security::Plain, "{name}");
            assert_ne!(smtp.security, Security::Plain, "{name}");
        }
    }
}
