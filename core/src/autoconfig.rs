//! The "autoconfig" files that many domains publish for mail apps.

use crate::account::{Account, AuthKind, Security, Server};
use crate::proxy::{Route, Way};
use crate::tls;
use roxmltree::{Document, Node};

const LARGEST_FILE: u64 = 128 * 1024;

/// Asks the domain itself, then Mozilla's public list. Always encrypted: an
/// unencrypted answer could be swapped to steal the password.
pub(crate) fn look_up(email: &str, domain: &str, route: Option<&Route>) -> Option<Account> {
    let agent = tls::web_agent(route).ok()?;
    [
        format!("https://autoconfig.{domain}/mail/config-v1.1.xml"),
        format!("https://{domain}/.well-known/autoconfig/mail/config-v1.1.xml"),
        format!("https://autoconfig.thunderbird.net/v1.1/{domain}"),
    ]
    .iter()
    .find_map(|url| {
        let mut response = agent.get(url).call().ok()?;
        let xml = response.body_mut().with_config().limit(LARGEST_FILE).read_to_string().ok()?;
        parse(&xml, email)
    })
}

/// Reads the servers out of an autoconfig file. Offers without encryption or
/// without a way we can sign in are skipped.
pub fn parse(xml: &str, email: &str) -> Option<Account> {
    let document = Document::parse(xml).ok()?;
    let (local, domain) = email.rsplit_once('@')?;
    let fill = |text: &str| {
        text.trim().replace("%EMAILADDRESS%", email).replace("%EMAILLOCALPART%", local).replace("%EMAILDOMAIN%", domain)
    };
    let best = |tag: &str, kind: &str| {
        document
            .descendants()
            .filter(|n| n.has_tag_name(tag) && n.attribute("type") == Some(kind))
            .filter_map(|n| read_server(n, &fill))
            .min_by_key(|(server, _)| server.security != Security::Tls)
    };
    let (imap, username) = best("incomingServer", "imap")?;
    let (smtp, _) = best("outgoingServer", "smtp")?;
    Some(Account {
        email: email.to_owned(),
        name: String::new(),
        username: username.unwrap_or_else(|| email.to_owned()),
        imap,
        smtp,
        auth: AuthKind::Password,
        server_files_sent: false,
        way: Way::App,
    })
}

fn read_server(node: Node, fill: &impl Fn(&str) -> String) -> Option<(Server, Option<String>)> {
    let child = |tag: &str| node.children().find(|n| n.has_tag_name(tag)).and_then(|n| n.text());
    let security = match child("socketType")?.trim() {
        "SSL" => Security::Tls,
        "STARTTLS" => Security::StartTls,
        _ => return None,
    };
    let by_password = node
        .children()
        .filter(|n| n.has_tag_name("authentication"))
        .any(|n| matches!(n.text().map(str::trim), Some("password-cleartext" | "plain")));
    if !by_password {
        return None;
    }
    let server = Server::new(fill(child("hostname")?), child("port")?.trim().parse().ok()?, security);
    server.check().ok()?;
    Some((server, child("username").map(fill)))
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILE: &str = r#"<?xml version="1.0"?><clientConfig version="1.1"><emailProvider id="example.com">
      <incomingServer type="pop3"><hostname>pop.example.com</hostname><port>995</port><socketType>SSL</socketType>
        <authentication>password-cleartext</authentication></incomingServer>
      <incomingServer type="imap"><hostname>plain.example.com</hostname><port>143</port><socketType>plain</socketType>
        <authentication>password-cleartext</authentication></incomingServer>
      <incomingServer type="imap"><hostname>imap.example.com</hostname><port>143</port><socketType>STARTTLS</socketType>
        <authentication>password-cleartext</authentication><username>%EMAILLOCALPART%</username></incomingServer>
      <incomingServer type="imap"><hostname>imap.%EMAILDOMAIN%</hostname><port>993</port><socketType>SSL</socketType>
        <authentication>OAuth2</authentication><authentication>password-cleartext</authentication>
        <username>%EMAILADDRESS%</username></incomingServer>
      <outgoingServer type="smtp"><hostname>smtp.example.com</hostname><port>587</port><socketType>STARTTLS</socketType>
        <authentication>password-cleartext</authentication></outgoingServer></emailProvider></clientConfig>"#;

    #[test]
    fn prefers_encryption_from_the_start() {
        let account = parse(FILE, "me@example.com").unwrap();
        assert_eq!(account.imap, Server::new("imap.example.com", 993, Security::Tls));
        assert_eq!(account.smtp, Server::new("smtp.example.com", 587, Security::StartTls));
        assert_eq!(account.username, "me@example.com");
    }

    #[test]
    fn never_accepts_an_unencrypted_server() {
        let only_plain = FILE.replace("STARTTLS", "plain").replace("SSL", "plain");
        assert_eq!(parse(&only_plain, "me@example.com"), None);
        assert_eq!(parse("<html>not found</html>", "me@example.com"), None);
        assert_eq!(parse("not xml", "me@example.com"), None);
    }
}
