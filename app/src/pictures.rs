//! Pictures on their way from the engine to the screen: asked for once, made
//! small on a thread of their own, and forgotten when there are too many.

use image::{DynamicImage, ImageDecoder, ImageReader, Limits};
use lightmail_engine::{Command, Engine};
use lightmail_kit::paint::Picture;
use lightmail_page::{Look, Page, Source};
use std::cell::RefCell;
use std::collections::HashMap;
use std::io::Cursor;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};

/// How many bytes of pictures are kept ready.
const ROOM: usize = 24_000_000;

/// A picture that was made ready: its key, the size it was asked for in, and
/// width, height and pixels, or `None` when it can't be shown.
pub struct Made {
    key: String,
    wide: u32,
    pixels: Option<(u32, u32, Vec<u8>)>,
}

enum Job {
    Bytes { key: String, wide: u32, tall: u32, bytes: Arc<Vec<u8>> },
    Pdf { key: String, wide: u32, bytes: Arc<Vec<u8>> },
}

enum State {
    Ready {
        picture: Arc<Picture>,
        bytes: usize,
        used: u64,
        since: f64,
    },
    /// There is none.
    Missing,
}

#[derive(Default)]
struct Inside {
    ready: HashMap<(String, u32), State>,
    /// The sizes that wait for the bytes of a key.
    waiting: HashMap<String, Vec<(u32, u32)>>,
    turn: u64,
    now: f64,
    /// One of those shown is still fading in.
    fades: bool,
    /// Nothing new is asked for: what flies past isn't looked at.
    holds: bool,
}

pub struct Pictures {
    engine: Engine,
    work: Sender<Job>,
    inside: RefCell<Inside>,
}

impl Pictures {
    /// `done` is called from another thread.
    pub fn new(engine: Engine, done: impl Fn(Made) + Send + 'static) -> Self {
        let (work, jobs) = channel();
        let _ = std::thread::Builder::new().name("pictures".into()).stack_size(8 << 20).spawn(move || run(jobs, done));
        Pictures { engine, work, inside: RefCell::default() }
    }

    /// Called for each frame, so it is known what is on the screen.
    pub fn next_turn(&self, now: f64) {
        let mut inside = self.inside.borrow_mut();
        inside.turn += 1;
        inside.now = now;
    }

    /// The picture with this key, at least `wide` by `tall` physical pixels if
    /// it is that large, and for how long it has been there. Asks for it when
    /// it isn't here yet.
    pub fn get(&self, key: &str, account: &str, wide: f32, tall: f32) -> Option<(Arc<Picture>, f64)> {
        let mut inside = self.inside.borrow_mut();
        let (wide, tall) = (wide.ceil().max(1.0) as u32, tall.ceil().max(1.0) as u32);
        let (turn, now) = (inside.turn, inside.now);
        match inside.ready.get_mut(&(key.to_owned(), wide)) {
            Some(State::Ready { picture, used, since, .. }) => {
                *used = turn;
                let found = (picture.clone(), now - *since);
                inside.fades |= found.1 < 0.2;
                return Some(found);
            }
            Some(State::Missing) => return None,
            None => {}
        }
        if inside.holds {
            return None;
        }
        let waiting = inside.waiting.entry(key.to_owned()).or_default();
        if waiting.is_empty() {
            self.engine.send(Command::Picture { key: key.to_owned(), account: account.to_owned() });
        }
        if !waiting.contains(&(wide, tall)) {
            waiting.push((wide, tall));
        }
        None
    }

    /// While a list flies past, its pictures aren't worth fetching.
    pub fn hold(&self, on: bool) {
        self.inside.borrow_mut().holds = on;
    }

    /// Whether another frame is needed for pictures that are fading in.
    pub fn fades(&self) -> bool {
        std::mem::take(&mut self.inside.borrow_mut().fades)
    }

    /// Whether there is no such picture. False while that isn't known.
    pub fn is_missing(&self, key: &str) -> bool {
        self.inside.borrow().ready.iter().any(|((k, _), state)| k == key && matches!(state, State::Missing))
    }

    /// The engine's answer. False when nobody here waits for it.
    pub fn arrived(&self, key: &str, bytes: Option<&Arc<Vec<u8>>>) -> bool {
        let mut inside = self.inside.borrow_mut();
        let Some(sizes) = inside.waiting.remove(key) else { return false };
        for (wide, tall) in sizes {
            match bytes {
                Some(bytes) => {
                    let (key, bytes) = (key.to_owned(), bytes.clone());
                    let pdf = bytes.starts_with(b"%PDF");
                    let job = if pdf { Job::Pdf { key, wide, bytes } } else { Job::Bytes { key, wide, tall, bytes } };
                    let _ = self.work.send(job);
                }
                None => {
                    inside.ready.insert((key.to_owned(), wide), State::Missing);
                }
            }
        }
        true
    }

    pub fn made(&self, made: Made) {
        let mut inside = self.inside.borrow_mut();
        let (turn, now) = (inside.turn, inside.now);
        let state = made.pixels.and_then(|(w, h, pixels)| {
            let bytes = pixels.len();
            let picture = Arc::new(Picture::new(u16::try_from(w).ok()?, u16::try_from(h).ok()?, pixels)?);
            Some(State::Ready { picture, bytes, used: turn, since: now })
        });
        inside.ready.insert((made.key, made.wide), state.unwrap_or(State::Missing));
        let all = |inside: &Inside| -> usize {
            inside.ready.values().map(|s| if let State::Ready { bytes, .. } = s { *bytes } else { 0 }).sum()
        };
        while all(&inside) > ROOM {
            let oldest = inside
                .ready
                .iter()
                .filter_map(|(key, s)| match s {
                    State::Ready { used, .. } if used + 2 < turn => Some((*used, key.clone())),
                    _ => None,
                })
                .min();
            let Some((_, key)) = oldest else { break };
            inside.ready.remove(&key);
        }
    }

    /// Forgets what couldn't be had, so it is tried again.
    pub fn try_again(&self) {
        self.inside.borrow_mut().ready.retain(|_, state| !matches!(state, State::Missing));
    }
}

fn run(jobs: Receiver<Job>, done: impl Fn(Made)) {
    while let Ok(job) = jobs.recv() {
        done(match job {
            Job::Bytes { key, wide, tall, bytes } => {
                let pixels = if is_svg(&bytes) { from_svg(&bytes, wide) } else { smaller(&bytes, wide, tall) };
                Made { key, wide, pixels }
            }
            Job::Pdf { key, wide, bytes } => {
                let page = lightmail_page::pdf_picture(&bytes, wide.min(2000) as u16);
                Made { key, wide, pixels: page.map(|(w, h, pixels, _)| (w.into(), h.into(), pixels)) }
            }
        });
    }
}

fn is_svg(bytes: &[u8]) -> bool {
    let start = String::from_utf8_lossy(&bytes[..bytes.len().min(600)]).to_lowercase();
    start.contains("<svg")
}

/// Reads a picture and makes it just large enough to fill that place.
fn smaller(bytes: &[u8], wide: u32, tall: u32) -> Option<(u32, u32, Vec<u8>)> {
    let mut reader = ImageReader::new(Cursor::new(bytes)).with_guessed_format().ok()?;
    let mut limits = Limits::default();
    limits.max_image_width = Some(20_000);
    limits.max_image_height = Some(20_000);
    limits.max_alloc = Some(300_000_000);
    reader.limits(limits);
    let mut decoder = reader.into_decoder().ok()?;
    let turned = decoder.orientation().ok();
    let mut picture = DynamicImage::from_decoder(decoder).ok()?;
    if let Some(turned) = turned {
        picture.apply_orientation(turned);
    }
    let (w, h) = (picture.width().max(1), picture.height().max(1));
    let scale = (f64::from(wide) / f64::from(w)).max(f64::from(tall) / f64::from(h));
    if scale < 1.0 {
        let size = |v: u32| ((f64::from(v) * scale).round() as u32).max(1);
        // In two steps: quick to twice the size, then carefully.
        if scale < 0.4 {
            picture = picture.thumbnail_exact(size(w) * 2, size(h) * 2);
        }
        picture = picture.resize_exact(size(w), size(h), image::imageops::FilterType::Triangle);
    }
    let rgba = picture.into_rgba8();
    Some((rgba.width(), rgba.height(), rgba.into_raw()))
}

/// Drawings are drawn by the same careful code as mails.
fn from_svg(bytes: &[u8], wide: u32) -> Option<(u32, u32, Vec<u8>)> {
    let size = wide.min(512) as u16;
    let html = "<body style=\"margin:0;background:#fff\"><img src=\"cid:drawing\" style=\"width:100px;height:100px;display:block;object-fit:contain\">";
    let look = Look {
        width: 100.0,
        scale: f32::from(size) / 100.0,
        dark: false,
        ink: [0, 0, 0, 255],
        paper: [255; 4],
        link: [0, 0, 0, 255],
        family: lightmail_kit::text::FAMILY.into(),
        text_size: 15.0,
    };
    let mut page = Page::new(Source::Html(html), &look, parley::FontContext::new());
    page.wanted();
    page.give("cid:drawing", Some(bytes));
    let mut pixels = vec![0; size as usize * size as usize * 4];
    page.paint(&mut pixels, size, size, 0.0, 0.0);
    Some((size.into(), size.into(), pixels))
}
