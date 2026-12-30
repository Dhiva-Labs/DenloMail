//! The window and everything that is drawn in it. An app describes its screen
//! as boxes, words, drawings and pictures; this lays them out, draws what
//! changed and says what was clicked or typed.

// The types name what they hold; short names for each would hide that.
#![allow(clippy::type_complexity)]

pub mod icons;
pub mod node;
pub mod paint;
pub mod shell;
pub mod stage;
pub mod text;
mod written;

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;
use vello_cpu::kurbo::BezPath;

/// Red, green, blue and how solid.
pub type Ink = [u8; 4];

/// "#RRGGBB" or "#RRGGBBAA", known when the app is built.
pub const fn ink(hex: &str) -> Ink {
    const fn digit(c: u8) -> u8 {
        match c {
            b'0'..=b'9' => c - b'0',
            b'a'..=b'f' => c - b'a' + 10,
            _ => c - b'A' + 10,
        }
    }
    let b = hex.as_bytes();
    let mut out = [0, 0, 0, 255];
    let mut i = 0;
    while 2 + 2 * i < b.len() {
        out[i] = digit(b[1 + 2 * i]) * 16 + digit(b[2 + 2 * i]);
        i += 1;
    }
    out
}

/// The same colour, less solid.
pub const fn thin(ink: Ink, alpha: u8) -> Ink {
    [ink[0], ink[1], ink[2], alpha]
}

/// A line drawing on a field of 24 by 24.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Icon(pub &'static str);

impl Icon {
    pub(crate) fn id(self) -> u64 {
        self.0.as_ptr() as u64
    }

    pub(crate) fn path(self) -> Arc<BezPath> {
        thread_local! {
            static READ: RefCell<HashMap<&'static str, Arc<BezPath>>> = RefCell::default();
        }
        READ.with_borrow_mut(|read| {
            read.entry(self.0).or_insert_with(|| Arc::new(BezPath::from_svg(self.0).unwrap_or_default())).clone()
        })
    }
}
