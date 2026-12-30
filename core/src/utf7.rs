//! Folder names travel in "modified UTF-7" (RFC 3501, 5.1.3): "&-" is an
//! ampersand and "&...-" holds other characters as UTF-16 in a base64 variant.

use base64::Engine;
use base64::alphabet::IMAP_MUTF7;
use base64::engine::general_purpose::{GeneralPurpose, NO_PAD};

const MUTF7: GeneralPurpose = GeneralPurpose::new(&IMAP_MUTF7, NO_PAD);

/// Returns the name unchanged where it isn't valid modified UTF-7.
pub fn decode(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    let mut rest = name;
    while let Some(start) = rest.find('&') {
        out.push_str(&rest[..start]);
        let Some(length) = rest[start..].find('-') else { return name.to_owned() };
        let coded = &rest[start + 1..start + length];
        if coded.is_empty() {
            out.push('&');
        } else {
            let Ok(bytes) = MUTF7.decode(coded) else { return name.to_owned() };
            let units: Vec<u16> = bytes.as_chunks::<2>().0.iter().map(|b| u16::from_be_bytes(*b)).collect();
            let Ok(text) = String::from_utf16(&units) else { return name.to_owned() };
            out.push_str(&text);
        }
        rest = &rest[start + length + 1..];
    }
    out + rest
}

pub fn encode(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    let mut other: Vec<u8> = Vec::new();
    let flush = |other: &mut Vec<u8>, out: &mut String| {
        if !other.is_empty() {
            out.push('&');
            out.push_str(&MUTF7.encode(&other));
            out.push('-');
            other.clear();
        }
    };
    for c in name.chars() {
        if (' '..='~').contains(&c) {
            flush(&mut other, &mut out);
            out.push(c);
            if c == '&' {
                out.push('-');
            }
        } else {
            for unit in c.encode_utf16(&mut [0; 2]) {
                other.extend(unit.to_be_bytes());
            }
        }
    }
    flush(&mut other, &mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::{decode, encode};

    #[test]
    fn encodes_what_decodes_back() {
        for name in ["Receipts", "Q&A", "Entwürfe", "台北/日本語", "😀 & more"] {
            assert_eq!(decode(&encode(name)), name, "{}", encode(name));
        }
        assert_eq!(encode("Entwürfe"), "Entw&APw-rfe");
    }

    #[test]
    fn decodes_folder_names() {
        assert_eq!(decode("INBOX"), "INBOX");
        assert_eq!(decode("Q&-A"), "Q&A");
        assert_eq!(decode("Entw&APw-rfe"), "Entwürfe");
        assert_eq!(decode("~peter/mail/&U,BTFw-/&ZeVnLIqe-"), "~peter/mail/台北/日本語");
        assert_eq!(decode("&2D3eAA-"), "😀");
        for broken in ["a&b", "&!!!-", "&2D0-"] {
            assert_eq!(decode(broken), broken);
        }
    }
}
