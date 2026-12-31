use std::io;

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// Something the person can fix: a wrong address, a missing setting.
    #[error("{0}")]
    Invalid(String),
    /// A provider that lets no other mail app in, with the reason.
    #[error("{0}")]
    Closed(&'static str),
    /// The server refused the password or token.
    #[error("sign-in was refused: {0}")]
    SignIn(String),
    #[error("mail server: {0}")]
    Imap(imap::Error),
    #[error("sending failed: {0}")]
    Smtp(String),
    #[error("network: {0}")]
    Io(#[from] io::Error),
    #[error("secure connection: {0}")]
    Tls(String),
    #[error("proxy: {0}")]
    Proxy(String),
    /// An SSH server nobody has seen before, with the fingerprint of its key.
    #[error("this server's key isn't known yet: {0}")]
    UnknownKey(String),
    #[error("web request: {0}")]
    Http(String),
    #[error("local mail store: {0}")]
    Store(#[from] rusqlite::Error),
    #[error("system key store: {0}")]
    Secrets(String),
    #[error("unreadable data: {0}")]
    Json(#[from] serde_json::Error),
}

impl From<imap::Error> for Error {
    fn from(e: imap::Error) -> Self {
        match e {
            imap::Error::Io(e) => Error::Io(e),
            e => Error::Imap(e),
        }
    }
}

pub(crate) fn invalid<T>(message: impl Into<String>) -> Result<T> {
    Err(Error::Invalid(message.into()))
}
