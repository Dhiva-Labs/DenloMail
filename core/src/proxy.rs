//! Reaching the mail servers through another computer, for servers that only
//! let certain addresses in. The mail server then sees that computer's address.
//!
//! When a way is set, everything for that account goes through it, names are
//! looked up at its far end, and nothing falls back to a direct connection.

use crate::error::{Error, Result, invalid};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde::{Deserialize, Serialize};
use std::io::{self, Read, Write};
use std::net::{Ipv4Addr, Shutdown, SocketAddr, TcpListener, TcpStream, ToSocketAddrs};
use std::sync::Arc;
use std::time::Duration;

const CONNECT: Duration = Duration::from_secs(20);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Via {
    /// Any SOCKS5 proxy, such as Tor.
    Socks5,
    /// A web proxy that allows CONNECT.
    Http,
    /// A server the person can sign in to. Needs no proxy program there.
    Ssh,
}

/// The computer in between, as the person enters it.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Proxy {
    pub via: Via,
    pub host: String,
    pub port: u16,
    #[serde(default)]
    pub username: String,
    /// Only filled in when it was just typed. It is kept in the key store.
    #[serde(skip)]
    pub password: String,
    /// The SSH server's key, once the person has said it is the right one.
    #[serde(default)]
    pub known_key: Option<String>,
}

impl std::fmt::Debug for Proxy {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "{self}")
    }
}

impl std::fmt::Display for Proxy {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "{}:{} ({})", self.host, self.port, self.via.name())
    }
}

impl Via {
    pub fn name(self) -> &'static str {
        match self {
            Via::Socks5 => "SOCKS5",
            Via::Http => "HTTP",
            Via::Ssh => "SSH",
        }
    }

    pub fn usual_port(self) -> u16 {
        match self {
            Via::Socks5 => 1080,
            Via::Http => 8080,
            Via::Ssh => 22,
        }
    }
}

/// How one account's servers are reached.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Way {
    /// Like the rest of the app: through its proxy, if it has one.
    #[default]
    App,
    /// Never through a proxy.
    Direct,
    /// Through a proxy of its own.
    Own(Proxy),
}

impl Way {
    pub(crate) fn is_app(&self) -> bool {
        *self == Way::App
    }
}

impl Proxy {
    /// Fills in what the person left as it was: the password that isn't shown
    /// to them, and the server's key.
    pub(crate) fn keep_from(&mut self, before: &Proxy, password: Option<String>) {
        if (self.via, &self.host, self.port) != (before.via, &before.host, before.port) {
            return;
        }
        if self.known_key.is_none() {
            self.known_key.clone_from(&before.known_key);
        }
        if self.password.is_empty() && self.username == before.username {
            self.password = password.unwrap_or_default();
        }
    }

    pub fn check(&self) -> Result<()> {
        if self.host.trim().is_empty() || self.host.contains(|c: char| c.is_whitespace() || c.is_control() || c == '/')
        {
            return invalid("the proxy needs the name or address of a server");
        }
        if self.port == 0 {
            return invalid("the proxy needs a port");
        }
        if self.via == Via::Ssh && self.username.trim().is_empty() {
            return invalid("signing in over SSH needs a user name");
        }
        Ok(())
    }
}

/// A way that is open now.
#[derive(Clone)]
pub struct Route {
    http: bool,
    host: String,
    port: u16,
    username: String,
    password: String,
    /// Keeps the SSH connection open for as long as anyone uses this way.
    _ssh: Option<Arc<crate::ssh::Tunnel>>,
}

impl Route {
    pub fn open(proxy: &Proxy) -> Result<Self> {
        proxy.check()?;
        if proxy.via == Via::Ssh {
            // The tunnel offers a SOCKS proxy to this program only.
            let tunnel = crate::ssh::Tunnel::open(proxy)?;
            return Ok(Route {
                http: false,
                host: "127.0.0.1".into(),
                port: tunnel.port,
                username: tunnel.username.clone(),
                password: tunnel.password.clone(),
                _ssh: Some(Arc::new(tunnel)),
            });
        }
        Ok(Route {
            http: proxy.via == Via::Http,
            host: proxy.host.trim().into(),
            port: proxy.port,
            username: proxy.username.trim().into(),
            password: proxy.password.clone(),
            _ssh: None,
        })
    }

    /// Asks the proxy itself, before there is a mail server to reach.
    pub fn try_out(&self) -> Result<()> {
        let mut tcp = self.dial()?;
        if self.http { Ok(()) } else { self.greet_socks(&mut tcp) }
    }

    /// A connection to `host`, made by the other computer.
    pub fn connect(&self, host: &str, port: u16) -> Result<TcpStream> {
        // Some names come from files that strangers publish.
        if host.contains(|c: char| c.is_whitespace() || c.is_control()) {
            return invalid("the server's name can't be right");
        }
        let mut tcp = self.dial()?;
        if self.http {
            self.ask_http(&mut tcp, host, port)?
        } else {
            self.ask_socks(&mut tcp, host, port)?
        }
        Ok(tcp)
    }

    fn dial(&self) -> Result<TcpStream> {
        let mut last = Error::Invalid(format!("the proxy {} has no address", self.host));
        for address in (self.host.as_str(), self.port).to_socket_addrs().map_err(|e| proxy_error(&e.to_string()))? {
            let tcp = match TcpStream::connect_timeout(&address, CONNECT) {
                Ok(tcp) => tcp,
                Err(e) => {
                    last = proxy_error(&e.to_string());
                    continue;
                }
            };
            tcp.set_read_timeout(Some(CONNECT))?;
            tcp.set_write_timeout(Some(CONNECT))?;
            tcp.set_nodelay(true)?;
            return Ok(tcp);
        }
        Err(last)
    }

    /// RFC 1928, with the user name and password of RFC 1929.
    fn greet_socks(&self, tcp: &mut TcpStream) -> Result<()> {
        let sign_in = !self.username.is_empty();
        tcp.write_all(if sign_in { &[5, 2, 0, 2] } else { &[5, 1, 0] })?;
        let mut answer = [0; 2];
        tcp.read_exact(&mut answer).map_err(lost)?;
        match answer {
            [5, 0] => {}
            [5, 2] if sign_in => {
                let short = |text: &str| {
                    u8::try_from(text.len()).map_err(|_| proxy_error("the user name or password is too long"))
                };
                let mut request = vec![1, short(&self.username)?];
                request.extend(self.username.as_bytes());
                request.push(short(&self.password)?);
                request.extend(self.password.as_bytes());
                tcp.write_all(&request)?;
                tcp.read_exact(&mut answer).map_err(lost)?;
                if answer[1] != 0 {
                    return Err(Error::SignIn("the proxy doesn't accept this user name and password".into()));
                }
            }
            [5, _] => return Err(Error::SignIn("the proxy wants a user name and password".into())),
            _ => return Err(lost(io::ErrorKind::InvalidData.into())),
        }
        Ok(())
    }

    fn ask_socks(&self, tcp: &mut TcpStream, host: &str, port: u16) -> Result<()> {
        self.greet_socks(tcp)?;
        // By name, so it is looked up at the far end.
        let name = host.as_bytes();
        let length = u8::try_from(name.len()).map_err(|_| proxy_error("the server's name is too long"))?;
        let mut request = vec![5, 1, 0, 3, length];
        request.extend(name);
        request.extend(port.to_be_bytes());
        tcp.write_all(&request)?;
        let mut head = [0; 4];
        tcp.read_exact(&mut head).map_err(lost)?;
        if head[1] != 0 {
            return Err(proxy_error(&format!(
                "{host} {}",
                match head[1] {
                    2 => "is not allowed there",
                    3 | 4 => "can't be reached from there",
                    5 => "refused the connection",
                    6 => "didn't answer in time",
                    _ => "could not be connected",
                }
            )));
        }
        let rest = match head[3] {
            1 => 4,
            4 => 16,
            3 => {
                let mut length = [0];
                tcp.read_exact(&mut length).map_err(lost)?;
                length[0].into()
            }
            _ => return Err(lost(io::ErrorKind::InvalidData.into())),
        };
        tcp.read_exact(&mut vec![0; rest + 2]).map_err(lost)?;
        Ok(())
    }

    fn ask_http(&self, tcp: &mut TcpStream, host: &str, port: u16) -> Result<()> {
        let host = if host.contains(':') { format!("[{host}]") } else { host.to_owned() };
        let mut request = format!("CONNECT {host}:{port} HTTP/1.1\r\nHost: {host}:{port}\r\n");
        if !self.username.is_empty() {
            let secret = STANDARD.encode(format!("{}:{}", self.username, self.password));
            request.push_str(&format!("Proxy-Authorization: Basic {secret}\r\n"));
        }
        request.push_str("\r\n");
        tcp.write_all(request.as_bytes())?;
        // One byte at a time: what follows the headers belongs to the mail server.
        let mut head = Vec::new();
        let mut byte = [0];
        while !head.ends_with(b"\r\n\r\n") {
            if head.len() > 16 * 1024 || tcp.read_exact(&mut byte).is_err() {
                return Err(proxy_error("it doesn't answer like a web proxy"));
            }
            head.push(byte[0]);
        }
        let head = String::from_utf8_lossy(&head);
        let status = head.split(' ').nth(1).unwrap_or_default();
        match status {
            _ if !head.starts_with("HTTP/1.") => Err(proxy_error("it doesn't answer like a web proxy")),
            _ if status.starts_with('2') => Ok(()),
            "407" => Err(Error::SignIn("the proxy doesn't accept this user name and password".into())),
            "403" | "405" => Err(proxy_error(&format!("{host} is not allowed there"))),
            _ => Err(proxy_error(&format!("{host} can't be reached from there (status {status})"))),
        }
    }

    /// An address on this computer that leads to `host` once, for libraries that
    /// can't be handed a connection.
    pub(crate) fn once(&self, host: &str, port: u16) -> Result<SocketAddr> {
        // Opened first, so a failure is reported and not just a closed door.
        let far = self.connect(host, port)?;
        // Sending large files can keep the server silent for a while.
        far.set_read_timeout(Some(Duration::from_secs(600)))?;
        far.set_write_timeout(Some(Duration::from_secs(600)))?;
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        let address = listener.local_addr()?;
        std::thread::Builder::new().name("mail-proxy".into()).spawn(move || {
            if let Ok((near, _)) = listener.accept() {
                drop(listener);
                pump(near, far);
            }
        })?;
        Ok(address)
    }

    /// Whether both lead through the same door.
    pub(crate) fn is_same(&self, other: &Route) -> bool {
        let of = |r: &Route| (r.http, r.host.clone(), r.port, r.username.clone(), r.password.clone());
        of(self) == of(other)
    }

    pub(crate) fn for_web(&self) -> Result<ureq::Proxy> {
        let protocol = if self.http { ureq::ProxyProtocol::Http } else { ureq::ProxyProtocol::Socks5h };
        // Always a tunnel, as for mail: then what answers is the site, never the
        // proxy speaking in its place.
        let mut proxy =
            ureq::Proxy::builder(protocol).host(&self.host).port(self.port).resolve_target(false).force_tunnel(true);
        if !self.username.is_empty() {
            proxy = proxy.username(&self.username).password(&self.password);
        }
        proxy.build().map_err(|e| proxy_error(&e.to_string()))
    }
}

fn lost(_: io::Error) -> Error {
    proxy_error("it doesn't answer like a SOCKS5 proxy")
}

fn proxy_error(text: &str) -> Error {
    Error::Proxy(text.into())
}

/// Carries bytes both ways until both sides are done.
fn pump(near: TcpStream, far: TcpStream) {
    let (Ok(mut near2), Ok(mut far2)) = (near.try_clone(), far.try_clone()) else { return };
    let (mut near, mut far) = (near, far);
    let there = std::thread::spawn(move || {
        let _ = io::copy(&mut near2, &mut far2);
        let _ = far2.shutdown(Shutdown::Write);
    });
    let _ = io::copy(&mut far, &mut near);
    let _ = near.shutdown(Shutdown::Write);
    let _ = there.join();
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A proxy that answers with exactly these bytes, whatever it is asked.
    fn answers(via: Via, username: &str, answer: &'static [u8]) -> Result<TcpStream> {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            let (mut tcp, _) = listener.accept().unwrap();
            tcp.write_all(answer).unwrap();
            let _ = io::copy(&mut tcp, &mut io::sink());
        });
        let proxy = Proxy {
            via,
            host: "127.0.0.1".into(),
            port,
            username: username.into(),
            password: "secret".into(),
            known_key: None,
        };
        Route::open(&proxy).unwrap().connect("mail.example.com", 993)
    }

    #[test]
    fn understands_what_proxies_say() {
        assert!(answers(Via::Socks5, "", b"\x05\x00\x05\x00\x00\x01\0\0\0\0\0\0").is_ok());
        assert!(answers(Via::Socks5, "me", b"\x05\x02\x01\x00\x05\x00\x00\x03\x03abc\0\0").is_ok());
        assert!(answers(Via::Http, "", b"HTTP/1.1 200 Connection established\r\nVia: x\r\n\r\n").is_ok());
        let said = |via, username, answer| answers(via, username, answer).unwrap_err().to_string();
        assert!(said(Via::Socks5, "me", b"\x05\x02\x01\x01").contains("doesn't accept"));
        assert!(said(Via::Socks5, "", b"\x05\xff").contains("wants a user name"));
        assert!(said(Via::Socks5, "", b"\x05\x00\x05\x02\x00\x01\0\0\0\0\0\0").contains("not allowed"));
        assert!(said(Via::Http, "", b"HTTP/1.1 407 Auth\r\n\r\n").contains("doesn't accept"));
        assert!(said(Via::Http, "", b"HTTP/1.1 502 Bad\r\n\r\n").contains("502"));
        assert!(said(Via::Http, "", b"SSH-2.0-x\r\n\r\n").contains("doesn't answer like"));
    }

    #[test]
    fn what_stays_the_same_need_not_be_typed_again() {
        let before = Proxy {
            via: Via::Ssh,
            host: "a.example.com".into(),
            port: 22,
            username: "me".into(),
            password: String::new(),
            known_key: Some("SHA256:x".into()),
        };
        let kept = |change: fn(&mut Proxy)| {
            let mut proxy = Proxy { known_key: None, ..before.clone() };
            change(&mut proxy);
            proxy.keep_from(&before, Some("old".into()));
            (proxy.password, proxy.known_key.is_some())
        };
        assert_eq!(kept(|_| {}), ("old".into(), true));
        assert_eq!(kept(|p| p.password = "new".into()), ("new".into(), true));
        assert_eq!(kept(|p| p.username = "you".into()), (String::new(), true));
        // Another server gets neither the password nor the trust.
        assert_eq!(kept(|p| p.host = "b.example.com".into()), (String::new(), false));
        let saved = serde_json::to_string(&Way::Own(Proxy { password: "secret".into(), ..before.clone() })).unwrap();
        assert!(!saved.contains("secret") && !format!("{before:?}").contains("me"), "{saved}");
        assert_eq!(serde_json::from_str::<Way>(&saved).unwrap(), Way::Own(before));
    }

    #[test]
    fn needs_a_place_to_go() {
        let proxy = |via, host: &str, port, username: &str| Proxy {
            via,
            host: host.into(),
            port,
            username: username.into(),
            password: String::new(),
            known_key: None,
        };
        assert!(proxy(Via::Socks5, "127.0.0.1", 9050, "").check().is_ok());
        for bad in [
            proxy(Via::Socks5, "", 1, ""),
            proxy(Via::Http, "a b", 1, ""),
            proxy(Via::Http, "a", 0, ""),
            proxy(Via::Ssh, "a", 22, " "),
        ] {
            assert!(bad.check().is_err(), "{bad:?}");
        }
    }
}
