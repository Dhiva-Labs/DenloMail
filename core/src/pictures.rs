//! Small pictures for lists, pictures shown in mails, and logos, kept in a file
//! of their own beside the mail. It only holds what can be made or fetched
//! again, so the oldest go when it grows too large.

use crate::error::Result;
use crate::parse;
use image::{DynamicImage, ImageDecoder, ImageEncoder, ImageReader, Limits};
use rusqlite::{Connection, OptionalExtension, params};
use std::io::Cursor;
use std::path::Path;
use std::sync::Mutex;

const MOST_BYTES: i64 = 150 * 1024 * 1024;
/// Larger ones are handed on but not kept.
const LARGEST_KEPT: usize = 12 * 1024 * 1024;
/// A picture in a mail's text up to this size is kept as it is.
const LARGEST_INLINE: usize = 1024 * 1024;
/// The long side of a small picture.
const SIDE: u32 = 336;
const THUMBS_PER_MAIL: usize = 3;
const MOST_PIXELS: u64 = 60_000_000;
/// A day: often enough to know what is still looked at.
const NOTE_USE: i64 = 24 * 60 * 60;

pub const WEEK: i64 = 7 * 24 * 60 * 60;

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS pictures (
    key TEXT PRIMARY KEY,
    -- Nothing: there is no such picture, until then.
    data BLOB,
    until INTEGER,
    used INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS pictures_by_use ON pictures (used);
CREATE TABLE IF NOT EXISTS total (bytes INTEGER NOT NULL);
INSERT INTO total SELECT 0 WHERE NOT EXISTS (SELECT 1 FROM total);
CREATE TRIGGER IF NOT EXISTS picture_added AFTER INSERT ON pictures BEGIN
    UPDATE total SET bytes = bytes + ifnull(length(new.data), 0);
END;
CREATE TRIGGER IF NOT EXISTS picture_changed AFTER UPDATE OF data ON pictures BEGIN
    UPDATE total SET bytes = bytes + ifnull(length(new.data), 0) - ifnull(length(old.data), 0);
END;
CREATE TRIGGER IF NOT EXISTS picture_gone AFTER DELETE ON pictures BEGIN
    UPDATE total SET bytes = bytes - ifnull(length(old.data), 0);
END;
";

/// What a picture is asked for by.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key<'a> {
    /// `thumb:<message>:<attachment>`, the small picture.
    Thumb(i64, usize),
    /// `file:<message>:<attachment>`, the whole attachment.
    File(i64, usize),
    /// `cid:<message>:<content id>`.
    Cid(i64, &'a str),
    /// `logo:<domain>`.
    Logo(&'a str),
    /// An `http://` or `https://` address.
    Web(&'a str),
}

impl<'a> Key<'a> {
    pub fn parse(key: &'a str) -> Option<Self> {
        let (kind, rest) = key.split_once(':')?;
        let numbered = || rest.split_once(':').and_then(|(id, rest)| Some((id.parse().ok()?, rest)));
        match kind {
            "thumb" => numbered().and_then(|(id, n)| Some(Key::Thumb(id, n.parse().ok()?))),
            "file" => numbered().and_then(|(id, n)| Some(Key::File(id, n.parse().ok()?))),
            "cid" => numbered().map(|(id, cid)| Key::Cid(id, cid)),
            "logo" => Some(Key::Logo(rest)),
            _ if kind.eq_ignore_ascii_case("http") || kind.eq_ignore_ascii_case("https") => Some(Key::Web(key)),
            _ => None,
        }
    }
}

pub struct Pictures {
    db: Connection,
    most: i64,
}

impl Pictures {
    pub fn open(path: &Path) -> Result<Self> {
        crate::store::create_private(path)?;
        let db = Connection::open(path)?;
        db.busy_timeout(std::time::Duration::from_secs(10))?;
        db.execute_batch("PRAGMA journal_mode = WAL; PRAGMA synchronous = NORMAL; PRAGMA cache_size = -500;")?;
        db.execute_batch(&format!("BEGIN IMMEDIATE; {SCHEMA} COMMIT;"))?;
        Ok(Pictures { db, most: MOST_BYTES })
    }

    /// `None` when nothing is known about it, `Some(None)` when it is known
    /// that there is none.
    pub fn get(&self, key: &str) -> Result<Option<Option<Vec<u8>>>> {
        let mut query = self.db.prepare_cached(
            "SELECT data, used < unixepoch() - ?2 FROM pictures
             WHERE key = ?1 AND (data IS NOT NULL OR until > unixepoch())",
        )?;
        let found: Option<(Option<Vec<u8>>, bool)> =
            query.query_row(params![key, NOTE_USE], |r| Ok((r.get(0)?, r.get(1)?))).optional()?;
        if matches!(found, Some((_, true))) {
            self.db.execute("UPDATE pictures SET used = unixepoch() WHERE key = ?1", [key])?;
        }
        Ok(found.map(|(data, _)| data))
    }

    pub fn put(&self, key: &str, data: &[u8]) -> Result<()> {
        if data.len() > LARGEST_KEPT {
            return Ok(());
        }
        self.keep(key, Some(data), 0)
    }

    /// Forgets every picture. What is still needed is fetched or made again.
    pub fn clear(&self) -> Result<()> {
        self.db.execute_batch("PRAGMA secure_delete = ON; DELETE FROM pictures; PRAGMA secure_delete = OFF;")?;
        let _ = self.db.execute_batch("PRAGMA wal_checkpoint(TRUNCATE)");
        Ok(())
    }

    /// Remembers for so many seconds that there is none.
    pub fn put_none(&self, key: &str, seconds: i64) -> Result<()> {
        self.keep(key, None, seconds)
    }

    fn keep(&self, key: &str, data: Option<&[u8]>, seconds: i64) -> Result<()> {
        self.db
            .prepare_cached(
                "INSERT INTO pictures (key, data, until, used) VALUES (?1, ?2, unixepoch() + ?3, unixepoch())
                 ON CONFLICT (key) DO UPDATE SET data = excluded.data, until = excluded.until, used = excluded.used",
            )?
            .execute(params![key, data, seconds])?;
        while self.db.query_row("SELECT bytes FROM total", [], |r| r.get::<_, i64>(0))? > self.most {
            let gone = self.db.execute(
                "DELETE FROM pictures WHERE rowid IN
                 (SELECT rowid FROM pictures WHERE key <> ?1 AND data IS NOT NULL ORDER BY used, rowid LIMIT 8)",
                [key],
            )?;
            if gone == 0 {
                break;
            }
        }
        Ok(())
    }

    /// The one picture of a mail that was asked for, from the whole mail. The
    /// others that lists show are made on the way.
    pub fn make(&self, key: &str, raw: &[u8]) -> Result<Option<Vec<u8>>> {
        let Some(asked) = Key::parse(key) else { return Ok(None) };
        let id = match asked {
            Key::Thumb(id, _) | Key::File(id, _) | Key::Cid(id, _) => id,
            Key::Logo(_) | Key::Web(_) => return Ok(None),
        };
        self.keep_from(id, raw);
        if let Some(Some(made)) = self.get(key)? {
            return Ok(Some(made));
        }
        let made = parse::pictures(raw).into_iter().find_map(|(index, about, content)| match asked {
            Key::Thumb(_, wanted) if wanted == index => thumbnail(&content, SIDE),
            Key::File(_, wanted) if wanted == index => kind_of(&content).map(|_| content),
            Key::Cid(_, cid) if about.cid.as_deref() == Some(cid) => kind_of(&content).map(|_| content),
            _ => None,
        });
        if let Some(made) = &made {
            self.put(key, made)?;
        }
        Ok(made)
    }

    /// Makes what lists and the reading view show of a mail's pictures, while
    /// the whole mail is at hand. What fails is simply asked for later.
    pub fn keep_from(&self, id: i64, raw: &[u8]) {
        // Most mail has none, and that is seen without taking it apart.
        if !raw.windows(6).any(|w| w.eq_ignore_ascii_case(b"image/")) {
            return;
        }
        let mut thumbs = 0;
        for (index, about, content) in parse::pictures(raw) {
            if about.inline {
                if let Some(cid) = &about.cid
                    && content.len() <= LARGEST_INLINE
                    && kind_of(&content).is_some()
                {
                    let _ = self.put(&format!("cid:{id}:{cid}"), &content);
                }
            } else if thumbs < THUMBS_PER_MAIL
                && let Some(small) = thumbnail(&content, SIDE)
            {
                thumbs += 1;
                let _ = self.put(&format!("thumb:{id}:{index}"), &small);
            }
        }
    }
}

/// What kind of picture these bytes are, by how they begin.
pub fn kind_of(data: &[u8]) -> Option<&'static str> {
    match data {
        [0x89, b'P', b'N', b'G', ..] => Some("png"),
        [0xff, 0xd8, 0xff, ..] => Some("jpeg"),
        [b'G', b'I', b'F', b'8', ..] => Some("gif"),
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => Some("webp"),
        [0, 0, 1, 0, ..] => Some("ico"),
        _ => is_svg(data).then_some("svg"),
    }
}

fn is_svg(data: &[u8]) -> bool {
    let start = String::from_utf8_lossy(&data[..data.len().min(4096)]).to_ascii_lowercase();
    let start = start.trim_start_matches('\u{feff}').trim_start();
    start.starts_with("<svg") || (start.starts_with("<?xml") || start.starts_with("<!--")) && start.contains("<svg")
}

/// Reads a picture, refusing ones made to use up memory. One at a time, for the
/// same reason.
pub(crate) fn decode(data: &[u8]) -> Option<DynamicImage> {
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let mut reader = ImageReader::new(Cursor::new(data)).with_guessed_format().ok()?;
    let mut limits = Limits::default();
    limits.max_alloc = Some(256 * 1024 * 1024);
    reader.limits(limits);
    let mut decoder = reader.into_decoder().ok()?;
    let (width, height) = decoder.dimensions();
    if u64::from(width) * u64::from(height) > MOST_PIXELS {
        return None;
    }
    let turned = decoder.orientation().ok();
    let mut picture = DynamicImage::from_decoder(decoder).ok()?;
    if let Some(turned) = turned {
        picture.apply_orientation(turned);
    }
    Some(picture)
}

/// A smaller picture file: JPEG, or PNG where something shows through.
pub(crate) fn thumbnail(data: &[u8], side: u32) -> Option<Vec<u8>> {
    let picture = decode(data)?;
    let picture =
        if picture.width() > side || picture.height() > side { picture.thumbnail(side, side) } else { picture };
    let mut out = Vec::new();
    let see_through = picture.color().has_alpha() && picture.to_rgba8().pixels().any(|p| p.0[3] < 250);
    if see_through {
        let picture = picture.to_rgba8();
        let encoder = image::codecs::png::PngEncoder::new(&mut out);
        encoder.write_image(&picture, picture.width(), picture.height(), image::ExtendedColorType::Rgba8).ok()?;
    } else {
        let picture = picture.to_rgb8();
        let encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 80);
        encoder.write_image(&picture, picture.width(), picture.height(), image::ExtendedColorType::Rgb8).ok()?;
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(crate) fn png(width: u32, height: u32) -> Vec<u8> {
        let picture = image::RgbImage::from_fn(width, height, |x, y| image::Rgb([x as u8, y as u8, 90]));
        let mut out = Cursor::new(Vec::new());
        picture.write_to(&mut out, image::ImageFormat::Png).unwrap();
        out.into_inner()
    }

    fn file(name: &str) -> (std::path::PathBuf, Pictures) {
        let folder = std::env::temp_dir().join(format!("denlomail-pictures-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        let pictures = Pictures::open(&folder.join("pictures.db")).unwrap();
        (folder, pictures)
    }

    #[test]
    fn clearing_leaves_nothing() {
        let folder = std::env::temp_dir().join(format!("denlomail-clear-{}", std::process::id()));
        let file = folder.join("pictures.db");
        let pictures = Pictures::open(&file).unwrap();
        pictures.put("web:one", b"the bytes of a picture").unwrap();
        pictures.clear().unwrap();
        assert_eq!(pictures.get("web:one").unwrap(), None);
        for name in ["pictures.db", "pictures.db-wal"] {
            let left = std::fs::read(folder.join(name)).unwrap_or_default();
            assert!(!left.windows(12).any(|w| w == b"the bytes of"), "{name}");
        }
        drop(pictures);
        let _ = std::fs::remove_dir_all(folder);
    }

    #[test]
    fn keeps_and_forgets_the_oldest() {
        let (folder, mut pictures) = file("old");
        pictures.most = 250;
        assert_eq!(pictures.get("a").unwrap(), None);
        pictures.put("a", &[1; 100]).unwrap();
        pictures.put("b", &[2; 100]).unwrap();
        pictures.db.execute("UPDATE pictures SET used = 0 WHERE key = 'b'", []).unwrap();
        pictures.put_none("none", 60).unwrap();
        pictures.put("c", &[3; 100]).unwrap();
        assert_eq!(pictures.get("b").unwrap(), None, "the one not looked at longest");
        assert_eq!(pictures.get("c").unwrap(), Some(Some(vec![3; 100])));
        pictures.put_none("gone", -1).unwrap();
        assert_eq!(pictures.get("gone").unwrap(), None);
        drop(pictures);
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn makes_small_pictures_and_refuses_bombs() {
        let small = thumbnail(&png(1000, 500), SIDE).unwrap();
        assert_eq!(kind_of(&small), Some("jpeg"));
        let read = decode(&small).unwrap();
        assert_eq!((read.width(), read.height()), (336, 168));
        // A header that claims a picture of 100,000 by 100,000.
        let mut bomb = png(4, 4);
        bomb[16..24].copy_from_slice(&[0, 1, 0x86, 0xa0, 0, 1, 0x86, 0xa0]);
        assert!(thumbnail(&bomb, SIDE).is_none());
        assert!(thumbnail(b"\x89PNG nonsense", SIDE).is_none());
        assert_eq!(kind_of(b"  <?xml version='1.0'?><svg/>"), Some("svg"));
        assert_eq!(kind_of(b"<html><svg>"), None);
    }

    #[test]
    fn reads_keys() {
        assert_eq!(Key::parse("thumb:5:2"), Some(Key::Thumb(5, 2)));
        assert_eq!(Key::parse("cid:5:a:b@x"), Some(Key::Cid(5, "a:b@x")));
        assert_eq!(Key::parse("logo:example.com"), Some(Key::Logo("example.com")));
        assert_eq!(Key::parse("https://example.com/a.png"), Some(Key::Web("https://example.com/a.png")));
        assert_eq!(Key::parse("thumb:x:1"), None);
        assert_eq!(Key::parse("file:///etc/passwd"), None);
    }
}
