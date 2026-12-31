//! Switching to encryption, against small made-up servers.

use denlomail_core::{Account, AuthKind, Error, Security, Server, imap_client, tls::Tls};
use std::io::{Read, Write};
use std::net::TcpListener;
use std::time::Duration;

/// Greets, waits for the request to encrypt, and answers it with `reply`.
/// Returns what arrived after that.
fn talk(reply: &'static str) -> (Result<(), Error>, Vec<u8>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = std::thread::spawn(move || {
        let (mut client, _) = listener.accept().unwrap();
        client.write_all(b"* OK ready\r\n").unwrap();
        let mut buffer = [0; 512];
        let length = client.read(&mut buffer).unwrap();
        assert_eq!(&buffer[..length], b"a1 STARTTLS\r\n");
        client.write_all(reply.as_bytes()).unwrap();
        let length = client.read(&mut buffer).unwrap_or(0);
        let next = buffer[..length].to_vec();
        // Windows throws away what the app hasn't read yet when the connection
        // closes with something still on its way here.
        client.set_read_timeout(Some(Duration::from_millis(500))).unwrap();
        while client.read(&mut buffer).is_ok_and(|length| length > 0) {}
        next
    });
    let server_address = Server::new("127.0.0.1", port, Security::StartTls);
    let account = Account {
        email: "me@example.com".into(),
        name: String::new(),
        username: "me".into(),
        imap: server_address.clone(),
        smtp: server_address,
        auth: AuthKind::Password,
        server_files_sent: false,
        way: Default::default(),
    };
    let result = imap_client::open(&account, &Tls::system().unwrap()).map(|_| ());
    (result, server.join().unwrap())
}

#[test]
fn encrypts_after_the_server_agrees() {
    let (result, next) = talk("* CAPABILITY IMAP4rev1\r\na1 OK go ahead\r\n");
    assert!(result.is_err(), "the made-up server can't encrypt");
    assert_eq!(next[..2], [0x16, 3], "a TLS handshake starts right after the reply");
}

#[test]
fn sends_nothing_when_the_server_refuses() {
    for reply in ["a1 NO not here\r\n", "a1 BAD unknown\r\n", "a1 \r\n"] {
        let (result, next) = talk(reply);
        assert!(matches!(result, Err(Error::Tls(_))), "{reply:?}: {result:?}");
        assert!(next.is_empty(), "{reply:?}");
    }
}

/// Someone in between adds an answer before the encryption starts.
#[test]
fn text_smuggled_in_before_encryption_breaks_the_connection() {
    let (result, _) = talk("a1 OK go ahead\r\na2 OK you are signed in\r\n");
    assert!(matches!(result, Err(Error::Tls(_))), "{result:?}");
}
