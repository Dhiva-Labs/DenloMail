//! One question to the system's name server: where is this domain's mail
//! delivered? The standard library can only look up addresses.

use crate::proxy::Route;
use simple_dns::rdata::RData;
use simple_dns::{CLASS, Name, Packet, PacketFlag, Question, TYPE};
use std::io::{Read, Write};
use std::net::{IpAddr, SocketAddr, UdpSocket};
use std::sync::OnceLock;
use std::time::Duration;

/// The domain's mail hosts, best first. `None` when nobody could be asked.
/// Through a proxy, public name servers are asked, since the system's own can
/// usually be reached from here only.
pub fn mail_hosts(domain: &str, route: Option<&Route>) -> Option<Vec<String>> {
    let (id, answer) = answer(domain, TYPE::MX, route)?;
    read_answer(&answer, id)
}

/// The domain's text records. `None` when nobody could be asked.
pub(crate) fn texts(name: &str, route: Option<&Route>) -> Option<Vec<String>> {
    let (id, answer) = answer(name, TYPE::TXT, route)?;
    let answer = Packet::parse(&answer).ok().filter(|a| a.id() == id)?;
    let texts = answer.answers.iter().filter_map(|record| match &record.rdata {
        RData::TXT(text) => String::try_from(text.clone()).ok(),
        _ => None,
    });
    Some(texts.collect())
}

/// The number of the question and the raw answer to it.
fn answer(name: &str, kind: TYPE, route: Option<&Route>) -> Option<(u16, Vec<u8>)> {
    let (id, question) = question(name, kind)?;
    let answer = match route {
        Some(route) => ["9.9.9.9", "1.1.1.1"].iter().find_map(|server| ask_through(route, server, &question)),
        None => name_servers().into_iter().take(2).find_map(|server| ask(server, &question)),
    };
    answer.map(|answer| (id, answer))
}

type Source = Box<dyn Fn() -> Vec<IpAddr> + Send + Sync>;
static SOURCE: OnceLock<Source> = OnceLock::new();

/// On Android only the app's Java side can ask for the name servers.
pub fn use_name_servers(source: impl Fn() -> Vec<IpAddr> + Send + Sync + 'static) {
    let _ = SOURCE.set(Box::new(source));
}

fn name_servers() -> Vec<IpAddr> {
    match SOURCE.get() {
        Some(source) => source(),
        None => system_name_servers(),
    }
}

#[cfg(not(windows))]
fn system_name_servers() -> Vec<IpAddr> {
    std::fs::read_to_string("/etc/resolv.conf").map(|text| parse_resolv_conf(&text)).unwrap_or_default()
}

#[cfg(windows)]
fn system_name_servers() -> Vec<IpAddr> {
    use windows_sys::Win32::NetworkManagement::IpHelper::{FIXED_INFO_W2KSP1, GetNetworkParams, IP_ADDR_STRING};
    let mut length = 0;
    // SAFETY: the first call only asks how much room is needed. The buffer is
    // aligned for the structure, and the list in it ends with a null pointer.
    unsafe {
        GetNetworkParams(std::ptr::null_mut(), &mut length);
        let mut buffer = vec![0u64; (length as usize).div_ceil(8).max(size_of::<FIXED_INFO_W2KSP1>().div_ceil(8))];
        let info = buffer.as_mut_ptr().cast::<FIXED_INFO_W2KSP1>();
        length = (buffer.len() * 8) as u32;
        if GetNetworkParams(info, &mut length) != 0 {
            return Vec::new();
        }
        let mut servers = Vec::new();
        let mut next: *const IP_ADDR_STRING = &raw const (*info).DnsServerList;
        while !next.is_null() {
            let text: Vec<u8> = (*next).IpAddress.String.iter().map(|c| *c as u8).take_while(|c| *c != 0).collect();
            servers.extend(String::from_utf8_lossy(&text).parse::<IpAddr>());
            next = (*next).Next;
        }
        servers
    }
}

#[cfg(any(not(windows), test))]
fn parse_resolv_conf(text: &str) -> Vec<IpAddr> {
    text.lines().filter_map(|line| line.trim().strip_prefix("nameserver")?.trim().parse().ok()).collect()
}

fn question(domain: &str, kind: TYPE) -> Option<(u16, Vec<u8>)> {
    let mut id = [0; 2];
    getrandom::fill(&mut id).ok()?;
    let id = u16::from_be_bytes(id);
    let mut question = Packet::new_query(id);
    question.set_flags(PacketFlag::RECURSION_DESIRED);
    question.questions.push(Question::new(Name::new(domain).ok()?, kind.into(), CLASS::IN.into(), false));
    Some((id, question.build_bytes_vec().ok()?))
}

/// Over a plain connection, where each message begins with its length.
fn ask_through(route: &Route, server: &str, question: &[u8]) -> Option<Vec<u8>> {
    let mut tcp = route.connect(server, 53).ok()?;
    tcp.set_read_timeout(Some(Duration::from_secs(10))).ok()?;
    tcp.write_all(&[&u16::try_from(question.len()).ok()?.to_be_bytes()[..], question].concat()).ok()?;
    let mut length = [0; 2];
    tcp.read_exact(&mut length).ok()?;
    let mut answer = vec![0; u16::from_be_bytes(length).into()];
    tcp.read_exact(&mut answer).ok()?;
    Some(answer)
}

fn ask(server: IpAddr, question: &[u8]) -> Option<Vec<u8>> {
    let socket = UdpSocket::bind(if server.is_ipv4() { "0.0.0.0:0" } else { "[::]:0" }).ok()?;
    socket.set_read_timeout(Some(Duration::from_secs(3))).ok()?;
    socket.connect(SocketAddr::new(server, 53)).ok()?;
    socket.send(question).ok()?;
    let mut buffer = [0; 4096];
    let length = socket.recv(&mut buffer).ok()?;
    Some(buffer[..length].to_vec())
}

fn read_answer(answer: &[u8], id: u16) -> Option<Vec<String>> {
    let answer = Packet::parse(answer).ok()?;
    if answer.id() != id {
        return None;
    }
    let mut hosts: Vec<(u16, String)> = answer
        .answers
        .iter()
        .filter_map(|record| match &record.rdata {
            RData::MX(mx) => Some((mx.preference, mx.exchange.to_string())),
            _ => None,
        })
        .collect();
    hosts.sort();
    Some(hosts.into_iter().map(|(_, host)| host).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use simple_dns::ResourceRecord;
    use simple_dns::rdata::MX;

    #[test]
    fn reads_the_system_name_servers() {
        let text = "# comment\nnameserver 127.0.0.53\noptions edns0\nnameserver ::1\nnameserver bad\n";
        assert_eq!(parse_resolv_conf(text), ["127.0.0.53".parse::<IpAddr>().unwrap(), "::1".parse().unwrap()]);
    }

    #[test]
    fn sorts_hosts_and_ignores_answers_to_other_questions() {
        let mut packet = Packet::new_reply(7);
        for (preference, host) in [(20, "b.example.com"), (5, "a.example.com")] {
            let exchange = Name::new(host).unwrap();
            let data = RData::MX(MX { preference, exchange });
            packet.answers.push(ResourceRecord::new(Name::new("example.com").unwrap(), CLASS::IN, 60, data));
        }
        let bytes = packet.build_bytes_vec().unwrap();
        assert_eq!(read_answer(&bytes, 7).unwrap(), ["a.example.com", "b.example.com"]);
        assert_eq!(read_answer(&bytes, 8), None);
    }
}
