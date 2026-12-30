//! Saving attachments where a person looks for them.

use lightmail_core::parse::Attachment;
use std::io::Write;
use std::path::{Path, PathBuf};

/// The sender chose the name, so nothing in it may lead to another folder,
/// hide the file or mean something special to the system.
pub fn safe_name(name: &str) -> String {
    let name: String =
        name.chars()
            .map(|c| {
                if c.is_control() || matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') {
                    '_'
                } else {
                    c
                }
            })
            // Marks that turn the reading direction around can disguise an ending.
            .filter(|c| !matches!(c, '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'))
            .collect();
    let mut name = name.trim_matches([' ', '.']).to_owned();
    if name.len() > 150 {
        // Shorten the front, because the ending says what the file is.
        let from = (name.len() - 150..name.len()).find(|i| name.is_char_boundary(*i)).unwrap_or(0);
        name = name[from..].to_owned();
    }
    let stem = name.split('.').next().unwrap_or_default().to_ascii_uppercase();
    let reserved = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (stem.len() == 4
            && (stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem.ends_with(|c: char| c.is_ascii_digit()));
    if name.is_empty() || reserved { format!("attachment {name}").trim_end().to_owned() } else { name }
}

/// Writes a new file and never replaces one that is there.
pub fn save_new(folder: &Path, name: &str, content: &[u8]) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(folder)?;
    let (stem, ending) = match name.rsplit_once('.') {
        Some((stem, ending)) if !stem.is_empty() => (stem, format!(".{ending}")),
        _ => (name, String::new()),
    };
    for number in 1.. {
        let path = folder.join(if number == 1 { name.to_owned() } else { format!("{stem} ({number}){ending}") });
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(mut file) => {
                file.write_all(content)?;
                return Ok(path);
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e),
        }
    }
    unreachable!()
}

pub fn save_to_downloads(file: &Attachment, content: &[u8]) -> Result<String, String> {
    let folder = dirs::download_dir().or_else(dirs::home_dir).ok_or("this system has no Downloads folder")?;
    let path =
        save_new(&folder, &safe_name(&file.name), content).map_err(|e| format!("The file could not be saved: {e}"))?;
    Ok(format!("Saved as {}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_stay_inside_the_folder() {
        assert_eq!(safe_name("invoice 2041.pdf"), "invoice 2041.pdf");
        assert_eq!(safe_name("../../.bashrc"), "_.._.bashrc");
        assert_eq!(safe_name("C:\\Windows\\x.exe"), "C__Windows_x.exe");
        assert_eq!(safe_name(".hidden"), "hidden");
        assert_eq!(safe_name("invoice\u{202e}fdp.exe"), "invoicefdp.exe");
        assert_eq!(safe_name("con.txt"), "attachment con.txt");
        assert_eq!(safe_name(" .. "), "attachment");
        assert_eq!(safe_name("レポート.txt"), "レポート.txt");
        assert!(safe_name(&("あ".repeat(300) + ".pdf")).ends_with(".pdf"));
        assert!(safe_name(&"あ".repeat(300)).len() <= 150);
    }

    #[test]
    fn never_replaces_a_file() {
        let folder = std::env::temp_dir().join(format!("lightmail-files-{}", std::process::id()));
        for (content, name) in [("1", "a.txt"), ("2", "a (2).txt"), ("3", "a (3).txt")] {
            let path = save_new(&folder, "a.txt", content.as_bytes()).unwrap();
            assert_eq!(path.file_name().unwrap(), name);
            assert_eq!(std::fs::read_to_string(path).unwrap(), content);
        }
        std::fs::remove_dir_all(folder).unwrap();
    }
}
