//! The mail core shared by every front end: accounts, sign-in, sync, offline
//! search and sending. It has no window and starts no background work itself.

pub mod account;
pub mod autoconfig;
pub mod dns;
mod error;
mod html;
pub mod imap_client;
pub mod labels;
mod mail;
pub mod oauth;
pub mod parse;
pub mod pictures;
pub mod provider;
pub mod proxy;
pub mod remote;
pub mod sandbox;
pub mod secrets;
pub mod send;
mod ssh;
pub mod store;
pub mod sync;
pub mod tabs;
mod threads;
pub mod tls;
mod utf7;
mod ways;

pub use account::{Account, AuthKind, Security, Server};
pub use error::{Error, Result};
pub use mail::{LARGEST_WHOLE, MICROSOFT_ID, Mail, SendOutcome, SentCopy};
pub use ways::Ways;
