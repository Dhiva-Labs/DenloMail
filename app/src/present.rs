//! From what the engine knows to what a person reads: names, dates, sizes.

use chrono::{DateTime, Datelike, Local, NaiveDate};

/// One or two letters for someone without a picture.
pub fn initials(name: &str, address: &str) -> String {
    let source = if name.chars().any(char::is_alphanumeric) { name } else { address };
    let source = source.split('@').next().unwrap_or_default();
    let mut words = source
        .split(|c: char| c.is_whitespace() || matches!(c, '.' | '_' | '-'))
        .filter_map(|word| word.chars().find(|c| c.is_alphanumeric()));
    let first = words.next();
    let last = words.next_back();
    let letters: String = first.into_iter().chain(last).flat_map(char::to_uppercase).collect();
    if letters.is_empty() { "@".into() } else { letters }
}

/// The same sender always gets the same number below `count`.
pub fn number_of(address: &str, count: u32) -> usize {
    let sum = address.to_lowercase().bytes().fold(7u32, |sum, b| sum.wrapping_mul(31).wrapping_add(b.into()));
    (sum % count) as usize
}

/// The heading a mail belongs under.
pub fn heading(date: NaiveDate, today: NaiveDate) -> String {
    let days = (today - date).num_days();
    match days {
        ..=0 => "Today".into(),
        1 => "Yesterday".into(),
        2..=6 => "This week".into(),
        _ if date.year() == today.year() => date.format("%B").to_string(),
        _ => date.format("%B %Y").to_string(),
    }
}

/// "me, Sam and 4 others"
pub fn receivers(receivers: &[(String, String)], me: &[&str]) -> String {
    let names: Vec<&str> = receivers
        .iter()
        .map(|(name, address)| match name.as_str() {
            _ if me.iter().any(|m| m.eq_ignore_ascii_case(address)) => "me",
            "" => address,
            name => name,
        })
        .collect();
    match names.as_slice() {
        [] => String::new(),
        [one] => (*one).to_owned(),
        [first @ .., last] if names.len() <= 3 => format!("{} and {last}", first.join(", ")),
        [a, b, rest @ ..] => format!("{a}, {b} and {} others", rest.len()),
    }
}

pub fn size(bytes: u64) -> String {
    match bytes {
        0..1_000_000 => format!("{} KB", bytes.div_ceil(1000)),
        _ => format!("{:.1} MB", bytes as f64 / 1e6),
    }
}

/// "INBOX.Work" is "Work" to a person.
pub fn folder(name: &str) -> &str {
    name.strip_prefix("INBOX.").or_else(|| name.strip_prefix("INBOX/")).unwrap_or(name)
}

/// What kind of file it is, for its small sign: the letters and whether it can
/// be looked at as a picture.
pub fn file(name: &str, kind: &str) -> (String, FileKind) {
    let ending = name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).unwrap_or_default();
    let sort = match ending.as_str() {
        _ if kind.starts_with("image/") => FileKind::Picture,
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "heic" | "svg" => FileKind::Picture,
        "pdf" => FileKind::Pdf,
        "xls" | "xlsx" | "ods" | "csv" => FileKind::Table,
        "doc" | "docx" | "odt" | "rtf" | "txt" | "md" => FileKind::Text,
        _ => FileKind::Other,
    };
    let letters: String = ending.chars().filter(|c| c.is_ascii_alphanumeric()).take(4).collect();
    let letters = if letters.is_empty() { "FILE".into() } else { letters.to_uppercase() };
    (letters, sort)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileKind {
    Picture,
    Pdf,
    Table,
    Text,
    Other,
}

/// Errors are written to stand after a colon; on the screen they stand alone.
pub fn sentence(text: &str) -> String {
    let mut letters = text.trim().chars();
    let Some(first) = letters.next() else { return String::new() };
    // An address or a server name keeps its spelling.
    let word_is_name = text.split([' ', ':']).next().is_some_and(|word| word.contains(['@', '.']));
    let start = if word_is_name { first.to_string() } else { first.to_uppercase().to_string() };
    let end = if text.trim().ends_with(['.', '!', '?', '…']) { "" } else { "." };
    format!("{start}{}{end}", letters.as_str())
}

pub fn local(seconds: i64) -> Option<DateTime<Local>> {
    Some(DateTime::from_timestamp(seconds, 0)?.with_timezone(&Local))
}

/// A subject without the "Re:" and "Fwd:" at its beginning.
pub fn without_re(subject: &str) -> &str {
    let mut rest = subject.trim_start();
    while let Some((start, after)) = rest.split_once(':') {
        if !["re", "aw", "fw", "fwd", "wg", "sv", "vs", "rv"].contains(&start.trim().to_lowercase().as_str()) {
            break;
        }
        rest = after.trim_start();
    }
    rest
}

/// "14:20" today, "Yesterday", "Mon" this week, "28 Dec" this year, "28 Dec 2025" before.
pub fn short_time(time: DateTime<Local>, now: DateTime<Local>) -> String {
    let days = (now.date_naive() - time.date_naive()).num_days();
    let pattern = match days {
        ..=0 => "%H:%M",
        1 => "Yesterday",
        2..=6 => "%a",
        _ if time.year() == now.year() => "%-d %b",
        _ => "%-d %b %Y",
    };
    time.format(pattern).to_string()
}

/// "Today, 09:42", "Sat, 18:20", "28 Dec, 18:20"
pub fn time_and_day(seconds: i64, now: DateTime<Local>) -> String {
    let Some(time) = local(seconds) else { return String::new() };
    let days = (now.date_naive() - time.date_naive()).num_days();
    let day = match days {
        ..=0 => "Today".into(),
        1 => "Yesterday".into(),
        2..=6 => time.format("%a").to_string(),
        _ if time.year() == now.year() => time.format("%-d %b").to_string(),
        _ => time.format("%-d %b %Y").to_string(),
    };
    format!("{day}, {}", time.format("%H:%M"))
}

pub fn long_time(seconds: i64) -> String {
    local(seconds).map(|t| t.format("%A, %-d %B %Y at %H:%M").to_string()).unwrap_or_default()
}

/// The part of an address after the "@".
pub fn domain(address: &str) -> &str {
    address.rsplit_once('@').map_or("", |(_, domain)| domain)
}

/// Whether an address belongs to an organisation rather than to a person, going
/// by the usual names of such addresses.
pub fn is_organisation(address: &str) -> bool {
    const USUAL: [&str; 26] = [
        "noreply",
        "donotreply",
        "mailer",
        "orders",
        "order",
        "info",
        "support",
        "hello",
        "news",
        "newsletter",
        "billing",
        "team",
        "service",
        "services",
        "notification",
        "notifications",
        "alerts",
        "updates",
        "tickets",
        "receipts",
        "invoice",
        "invoices",
        "accounts",
        "security",
        "contact",
        "marketing",
    ];
    let name = address.split('@').next().unwrap_or_default().to_lowercase();
    let whole: String = name.chars().filter(|c| c.is_alphanumeric()).collect();
    USUAL.contains(&whole.as_str())
        || name.split(['-', '_', '.', '+']).any(|part| USUAL.contains(&part))
        || whole.contains("noreply")
        || whole.contains("donotreply")
}

/// What to call someone: the name, or else the address.
pub fn called<'a>(name: &'a str, address: &'a str) -> &'a str {
    if name.trim().is_empty() { address } else { name }
}

/// "Emma" for "Emma Stone", but "Juniper Table" for a shop.
pub fn first_name(name: &str) -> &str {
    name.split_whitespace().next().unwrap_or(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters_for_people_without_a_picture() {
        for (name, address, letters) in [
            ("Emma Stone", "", "ES"),
            ("emma", "", "E"),
            ("Dr. Sam van Hill", "", "DH"),
            ("", "first.last@example.com", "FL"),
            ("\"\"", "x@example.com", "X"),
            ("日本 太郎", "", "日太"),
            ("", "", "@"),
        ] {
            assert_eq!(initials(name, address), letters, "{name:?} {address:?}");
        }
        assert_eq!(number_of("Emma@example.com", 6), number_of("emma@example.com", 6));
    }

    #[test]
    fn times_get_shorter_the_nearer_they_are() {
        let now = Local::now();
        let at = |days| now - chrono::Duration::days(days);
        assert_eq!(short_time(at(1), now), "Yesterday");
        assert_eq!(short_time(at(0), now), now.format("%H:%M").to_string());
        assert_eq!(heading(at(1).date_naive(), now.date_naive()), "Yesterday");
        assert_eq!(heading(at(3).date_naive(), now.date_naive()), "This week");
        assert!(time_and_day(now.timestamp(), now).starts_with("Today, "));
    }

    #[test]
    fn long_lists_of_receivers_are_shortened() {
        let people = |count: usize| -> Vec<(String, String)> {
            (0..count).map(|i| (format!("P{i}"), format!("p{i}@example.com"))).collect()
        };
        let me = ["P0@example.com"];
        assert_eq!(receivers(&people(1), &me), "me");
        assert_eq!(receivers(&people(3), &me), "me, P1 and P2");
        assert_eq!(receivers(&people(9), &me), "me, P1 and 7 others");
    }

    #[test]
    fn organisations_are_told_from_people() {
        for address in ["orders@shop.example", "no-reply@example.com", "news.weekly@example.com", "Info@example.com"] {
            assert!(is_organisation(address), "{address}");
        }
        for address in ["emma@example.com", "sam.hill@example.com", "infante@example.com"] {
            assert!(!is_organisation(address), "{address}");
        }
    }

    #[test]
    fn errors_read_as_sentences() {
        assert_eq!(sentence("sign-in was refused: bad password"), "Sign-in was refused: bad password.");
        assert_eq!(sentence("me@example.com: network: gone"), "me@example.com: network: gone.");
        assert_eq!(sentence("Fetching…"), "Fetching…");
        assert_eq!(sentence(" "), "");
        assert_eq!((size(1), size(214_000), size(2_500_000)), ("1 KB".into(), "214 KB".into(), "2.5 MB".into()));
        assert_eq!(file("Lake.JPG", "").1, FileKind::Picture);
        assert_eq!(file("budget.xlsx", "application/x").0, "XLSX");
    }
}
