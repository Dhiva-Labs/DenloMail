use crate::error::{Result, invalid};
use crate::proxy::Way;
use serde::{Deserialize, Serialize};
use std::net::IpAddr;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Security {
    /// Encrypted from the first byte.
    Tls,
    /// Starts readable and must switch to encryption before anything is sent.
    StartTls,
    /// Never encrypted. Only accepted for a server on this same computer.
    Plain,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Server {
    pub host: String,
    pub port: u16,
    pub security: Security,
}

impl Server {
    pub fn new(host: impl Into<String>, port: u16, security: Security) -> Self {
        Server { host: host.into(), port, security }
    }

    /// Reads "host" or "host:port". On the `encrypted` port the connection is
    /// encrypted from the start; on every other one it switches to encryption.
    /// A server on this same device needs none, since nothing leaves it.
    pub fn parse(text: &str, encrypted: u16) -> Result<Self> {
        let (host, port) = match text.trim().rsplit_once(':') {
            Some((host, port)) => match port.parse() {
                Ok(port) => (host, port),
                Err(_) => return invalid(format!("{port:?} is not a port")),
            },
            None => (text.trim(), encrypted),
        };
        let security = match port {
            _ if is_loopback(host) => Security::Plain,
            port if port == encrypted => Security::Tls,
            _ => Security::StartTls,
        };
        let server = Server::new(host, port, security);
        server.check()?;
        Ok(server)
    }

    /// Whether it runs on this same computer, where no proxy could reach it.
    pub(crate) fn is_here(&self) -> bool {
        is_loopback(&self.host)
    }

    /// Refuses an unencrypted connection to any other machine, so a password
    /// can't leave this computer in the clear.
    pub fn check(&self) -> Result<()> {
        if self.host.is_empty() || self.port == 0 {
            return invalid("the server needs a name and a port");
        }
        if self.security == Security::Plain && !self.is_here() {
            return invalid(format!("{} would be used without encryption", self.host));
        }
        Ok(())
    }
}

fn is_loopback(host: &str) -> bool {
    host.eq_ignore_ascii_case("localhost") || host.parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AuthKind {
    /// The mailbox password, or an app password made for this app.
    Password,
    /// "Sign in with Microsoft".
    Microsoft,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Account {
    pub email: String,
    /// Shown as the sender's name. May be empty.
    pub name: String,
    pub username: String,
    pub imap: Server,
    pub smtp: Server,
    pub auth: AuthKind,
    /// The provider puts a copy of sent mail into the Sent folder by itself.
    pub server_files_sent: bool,
    /// Through which proxy, if any.
    #[serde(default, skip_serializing_if = "Way::is_app")]
    pub way: Way,
}

/// Checks an address and splits it into its name and its lowercased domain.
pub fn split_address(email: &str) -> Result<(&str, String)> {
    let email = email.trim();
    match email.rsplit_once('@') {
        Some((local, domain))
            if !local.is_empty()
                && domain.contains('.')
                && !domain.starts_with('.')
                && !domain.ends_with('.')
                && domain.chars().all(|c| c.is_alphanumeric() || c == '.' || c == '-')
                && !local.chars().any(|c| c.is_whitespace() || c.is_control()) =>
        {
            Ok((local, domain.to_lowercase()))
        }
        _ => invalid(format!("{email:?} is not a complete mail address")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refuses_unencrypted_servers_elsewhere() {
        assert!(Server::new("mail.example.com", 143, Security::Plain).check().is_err());
        assert!(Server::new("127.0.0.1.example.com", 143, Security::Plain).check().is_err());
        assert!(Server::new("127.0.0.1", 143, Security::Plain).check().is_ok());
        assert!(Server::new("mail.example.com", 143, Security::StartTls).check().is_ok());
    }

    #[test]
    fn ports_decide_the_encryption() {
        assert_eq!(Server::parse(" a.example ", 993).unwrap(), Server::new("a.example", 993, Security::Tls));
        assert_eq!(Server::parse("a.example:143", 993).unwrap(), Server::new("a.example", 143, Security::StartTls));
        assert_eq!(Server::parse("127.0.0.1:1143", 993).unwrap().security, Security::Plain);
        assert_eq!(Server::parse("localhost.example:1143", 993).unwrap().security, Security::StartTls);
        for bad in ["", "a.example:x", "a.example:0", ":993"] {
            assert!(Server::parse(bad, 993).is_err(), "{bad}");
        }
    }

    #[test]
    fn splits_addresses() {
        assert_eq!(split_address(" Me@Example.COM ").unwrap(), ("Me", "example.com".into()));
        for bad in ["", "me", "me@", "@example.com", "me@host", "me@a/b.com", "a b@example.com"] {
            assert!(split_address(bad).is_err(), "{bad}");
        }
    }
}
