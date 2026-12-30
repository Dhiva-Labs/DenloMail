//! Pictures from the web: the ones designed mail shows, and senders' logos.
//! They are asked for the same way the account is reached, never around its
//! proxy, without saying anything about who asks, and never from this computer
//! or the network it is in.

use crate::dns;
use crate::pictures::{self, kind_of};
use crate::proxy::Route;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use ureq::config::Config;
use ureq::http::Uri;
use ureq::unversioned::resolver::{DefaultResolver, ResolvedSocketAddrs, Resolver};
use ureq::unversioned::transport::{DefaultConnector, NextTimeout};
use url::{Host, Url};

const LARGEST: u64 = 12 * 1024 * 1024;
const REDIRECTS: usize = 5;
const PATIENCE: Duration = Duration::from_secs(15);
/// The long side of a kept logo.
const LOGO: u32 = 128;
/// Addresses that everyone can get, so they are nobody's logo.
const FREE: &[&str] = &[
    "gmail.com",
    "googlemail.com",
    "outlook.com",
    "hotmail.com",
    "live.com",
    "msn.com",
    "icloud.com",
    "me.com",
    "mac.com",
    "proton.me",
    "protonmail.com",
    "pm.me",
    "web.de",
    "zoho.com",
    "zohomail.com",
    "aol.com",
    "mail.com",
    "rediffmail.com",
    "fastmail.com",
    "tutanota.com",
    "tuta.com",
];
/// Free providers with an address in many countries.
const FREE_EVERYWHERE: &[&str] = &["yahoo", "gmx", "yandex", "hotmail", "outlook", "live"];

#[derive(Debug, PartialEq, Eq)]
pub enum Got {
    Picture(Vec<u8>),
    /// There is none, so it needn't be asked again soon.
    None,
    /// Nobody could be asked just now.
    Later,
}

static LOOPBACK: AtomicBool = AtomicBool::new(false);

/// Tests serve pictures from this computer.
#[doc(hidden)]
pub fn allow_loopback_for_tests() {
    LOOPBACK.store(true, Ordering::SeqCst);
}

/// Whether an address leads to this computer or the network around it.
fn is_local(address: IpAddr) -> bool {
    if address.is_loopback() && LOOPBACK.load(Ordering::SeqCst) {
        return false;
    }
    match address {
        IpAddr::V4(a) => local_v4(a),
        IpAddr::V6(a) => local_v6(a),
    }
}

fn local_v4(address: Ipv4Addr) -> bool {
    let [a, b, c, _] = address.octets();
    address.is_private()
        || address.is_loopback()
        || address.is_link_local()
        || a == 0
        || a >= 224
        || (a == 100 && (64..128).contains(&b))
        || (a == 192 && b == 0 && c == 0)
        || (a == 198 && (b == 18 || b == 19))
}

fn local_v6(address: Ipv6Addr) -> bool {
    let s = address.segments();
    let inside = |high: u16, low: u16| {
        let [a, b] = high.to_be_bytes();
        let [c, d] = low.to_be_bytes();
        local_v4(Ipv4Addr::new(a, b, c, d))
    };
    // Some forms only wrap an address of the older kind.
    if s[..5] == [0; 5] && (s[5] == 0 || s[5] == 0xffff) {
        return address.is_loopback() || address.is_unspecified() || inside(s[6], s[7]);
    }
    if s[..6] == [0x64, 0xff9b, 0, 0, 0, 0] {
        return inside(s[6], s[7]);
    }
    if s[0] == 0x2002 {
        return inside(s[1], s[2]);
    }
    (s[0] & 0xfe00) == 0xfc00 || (s[0] & 0xffc0) == 0xfe80 || (s[0] & 0xffc0) == 0xfec0 || (s[0] & 0xff00) == 0xff00
}

/// Only web addresses of computers that are out there. Names are checked here
/// by how they look; what they lead to is checked when they are looked up.
fn allowed(url: &Url) -> bool {
    let plain = url.username().is_empty() && url.password().is_none();
    let web = matches!(url.scheme(), "http" | "https");
    let out_there = match url.host() {
        Some(Host::Ipv4(a)) => !is_local(a.into()),
        Some(Host::Ipv6(a)) => !is_local(a.into()),
        Some(Host::Domain(name)) => {
            let name = name.trim_end_matches('.').to_ascii_lowercase();
            let near = ["localhost", "local", "internal", "lan", "home.arpa"];
            let near = near.iter().any(|end| name == *end || name.ends_with(&format!(".{end}")));
            name.contains('.') && !near || name == "localhost" && LOOPBACK.load(Ordering::SeqCst)
        }
        None => false,
    };
    plain && web && out_there
}

/// Looks names up and drops local addresses, so a name can't lead inwards.
#[derive(Debug, Default)]
struct Outward(DefaultResolver);

impl Resolver for Outward {
    fn resolve(&self, uri: &Uri, config: &Config, timeout: NextTimeout) -> Result<ResolvedSocketAddrs, ureq::Error> {
        let found = self.0.resolve(uri, config, timeout)?;
        let mut kept = self.empty();
        for address in found.iter().filter(|a| !is_local(a.ip())) {
            kept.push(*address);
        }
        if kept.is_empty() {
            return Err(ureq::Error::HostNotFound);
        }
        Ok(kept)
    }
}

/// Open ways to web servers. Pictures of one mail mostly come from one place,
/// and greeting a server again for each would take longer than the picture.
#[derive(Default)]
pub struct Agents(std::sync::Mutex<Vec<(Option<Route>, ureq::Agent)>>);

impl Agents {
    fn get(&self, route: Option<&Route>) -> Option<ureq::Agent> {
        let mut agents = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let same = |known: &Option<Route>| match (known, route) {
            (None, None) => true,
            (Some(a), Some(b)) => a.is_same(b),
            _ => false,
        };
        if let Some((_, agent)) = agents.iter().find(|(known, _)| same(known)) {
            return Some(agent.clone());
        }
        let agent = agent(route)?;
        agents.push((route.cloned(), agent.clone()));
        if agents.len() > 4 {
            agents.remove(0);
        }
        Some(agent)
    }

    /// Hangs up everywhere.
    pub fn clear(&self) {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).clear();
    }
}

fn agent(route: Option<&Route>) -> Option<ureq::Agent> {
    use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
    // A way that can't be used means no request, never a direct one. Setting
    // it in every case also keeps the system's own proxy settings out.
    let proxy = match route {
        Some(route) => Some(route.for_web().ok()?),
        None => None,
    };
    let provider = std::sync::Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    // Android checks certificates in Java, with a hundred kilobytes of leftovers
    // each time. For the many small pictures of a list that adds up, so there
    // the usual authorities are built in. Mail servers and sign-ins always
    // go by the system's own rules.
    let roots = if cfg!(target_os = "android") { RootCerts::WebPki } else { RootCerts::PlatformVerifier };
    let config = ureq::Agent::config_builder()
        .proxy(proxy)
        .timeout_global(Some(PATIENCE))
        .max_redirects(0)
        .max_redirects_will_error(false)
        .http_status_as_error(false)
        .user_agent("Mozilla/5.0")
        .accept("image/*")
        .max_idle_connections(6)
        .max_idle_connections_per_host(3)
        .max_idle_age(std::time::Duration::from_secs(12))
        .tls_config(
            TlsConfig::builder()
                .provider(TlsProvider::Rustls)
                .root_certs(roots)
                .unversioned_rustls_crypto_provider(provider)
                .build(),
        )
        .build();
    Some(match route {
        // The proxy looks names up; only its own address is looked up here.
        Some(_) => config.new_agent(),
        None => ureq::Agent::with_parts(config, DefaultConnector::default(), Outward::default()),
    })
}

/// The picture at a web address.
pub fn fetch(address: &str, route: Option<&Route>, agents: &Agents) -> Got {
    let Some(agent) = agents.get(route) else { return Got::Later };
    let Ok(mut url) = Url::parse(address) else { return Got::None };
    for _ in 0..=REDIRECTS {
        if !allowed(&url) {
            return Got::None;
        }
        let Ok(mut response) = agent.get(url.as_str()).call() else { return Got::Later };
        let status = response.status();
        if status.is_redirection() {
            let next = response.headers().get("location").and_then(|l| l.to_str().ok());
            match next.and_then(|next| url.join(next).ok()) {
                Some(next) => url = next,
                None => return Got::None,
            }
            continue;
        }
        if status.is_server_error() || status.as_u16() == 429 {
            return Got::Later;
        }
        if !status.is_success() {
            return Got::None;
        }
        return match response.body_mut().with_config().limit(LARGEST).read_to_vec() {
            Ok(data) if kind_of(&data).is_some() => Got::Picture(data),
            Ok(_) | Err(ureq::Error::BodyExceedsLimit(_)) => Got::None,
            Err(_) => Got::Later,
        };
    }
    Got::None
}

/// The domains whose logo could stand for mail from `domain`: itself and its
/// parents, up to the organisation's own. None for free mail providers.
fn organisations(domain: &str) -> Vec<String> {
    let domain = domain.trim().trim_end_matches('.').to_lowercase();
    let labels: Vec<&str> = domain.split('.').collect();
    let fine = |l: &&str| !l.is_empty() && l.chars().all(|c| c.is_alphanumeric() || c == '-');
    if labels.len() < 2 || domain.len() > 253 || !labels.iter().all(fine) || domain.parse::<IpAddr>().is_ok() {
        return Vec::new();
    }
    // In "example.co.uk" the last two labels belong to nobody.
    let second = labels[labels.len() - 2];
    let shared =
        labels[labels.len() - 1].len() == 2 && ["co", "com", "org", "net", "ac", "gov", "edu"].contains(&second);
    let shortest = if shared { 3 } else { 2 };
    if labels.len() < shortest {
        return Vec::new();
    }
    let organisation = labels[labels.len() - shortest..].join(".");
    let free = FREE.contains(&organisation.as_str()) || FREE_EVERYWHERE.contains(&labels[labels.len() - shortest]);
    if free {
        return Vec::new();
    }
    // The nearest two and the organisation itself are enough to ask.
    let mut all: Vec<String> = (0..=labels.len() - shortest).map(|from| labels[from..].join(".")).collect();
    if all.len() > 3 {
        all.drain(2..all.len() - 1);
    }
    all
}

/// The address of the logo in a BIMI text record.
fn bimi(record: &str) -> Option<&str> {
    let mut tags = record.split(';').map(str::trim);
    tags.next().filter(|first| first.replace(' ', "").eq_ignore_ascii_case("v=BIMI1"))?;
    let address = tags.find_map(|tag| tag.strip_prefix("l="))?.trim();
    address.starts_with("https://").then_some(address)
}

/// The logo of the organisation behind a sender's domain.
pub fn logo(domain: &str, route: Option<&Route>, agents: &Agents) -> Got {
    let mut answered = false;
    let organisations = organisations(domain);
    if organisations.is_empty() {
        return Got::None;
    }
    let mut ask = |address: &str| match fetch(address, route, agents) {
        Got::Picture(data) => {
            answered = true;
            Some(data)
        }
        got => {
            answered |= got == Got::None;
            None
        }
    };
    for name in &organisations {
        let records = dns::texts(&format!("default._bimi.{name}"), route).unwrap_or_default();
        if let Some(data) = records.iter().find_map(|r| bimi(r)).and_then(&mut ask)
            && kind_of(&data) == Some("svg")
            && data.len() <= 256 * 1024
        {
            return Got::Picture(data);
        }
        let touch =
            [format!("https://{name}/apple-touch-icon.png"), format!("https://www.{name}/apple-touch-icon.png")];
        if let Some(small) = touch.iter().find_map(|a| pictures::thumbnail(&ask(a)?, LOGO)) {
            return Got::Picture(small);
        }
        if let Some(data) = ask(&format!("https://{name}/favicon.ico"))
            && pictures::decode(&data).is_some_and(|p| p.width() >= 48)
            && let Some(small) = pictures::thumbnail(&data, LOGO)
        {
            return Got::Picture(small);
        }
    }
    if answered { Got::None } else { Got::Later }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_leads_inwards() {
        let ok = |a: &str| allowed(&Url::parse(a).unwrap());
        for bad in [
            "http://127.0.0.1/",
            "http://0x7f.1/",
            "http://10.0.0.1/a.png",
            "http://192.168.1.1/",
            "http://169.254.169.254/",
            "http://100.64.0.1/",
            "http://[::1]/",
            "http://[::ffff:10.0.0.1]/",
            "http://[fd00::1]/",
            "http://[fe80::1]/",
            "http://[64:ff9b::a00:1]/",
            "http://0.0.0.0/",
            "http://LOCALHOST/",
            "http://printer.local./",
            "http://router/",
            "http://x.localhost/",
            "ftp://example.com/",
            "file:///etc/passwd",
            "http://me:pw@example.com/",
        ] {
            assert!(!ok(bad), "{bad}");
        }
        for good in ["https://example.com/a.png", "http://93.184.215.14/", "http://[2606:2800:220:1::1]/"] {
            assert!(ok(good), "{good}");
        }
    }

    #[test]
    fn finds_the_organisation() {
        assert_eq!(
            organisations("Mail.Shop.Example.com"),
            ["mail.shop.example.com", "shop.example.com", "example.com"]
        );
        assert_eq!(organisations("news.example.co.uk"), ["news.example.co.uk", "example.co.uk"]);
        assert_eq!(organisations("a.b.c.d.example.com").len(), 3);
        for none in ["gmail.com", "yahoo.co.in", "gmx.de", "mail.proton.me", "co.uk", "localhost", "a..com", "10.0.0.1"]
        {
            assert!(organisations(none).is_empty(), "{none}");
        }
    }

    #[test]
    fn reads_bimi_records() {
        assert_eq!(bimi("v=BIMI1; l=https://example.com/l.svg; a="), Some("https://example.com/l.svg"));
        assert_eq!(bimi("v=BIMI1; l=; a="), None);
        assert_eq!(bimi("v=spf1 l=https://x"), None);
    }
}
