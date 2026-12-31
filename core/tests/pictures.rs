//! Pictures from the web, against a small server on this computer.

use denlomail_core::proxy::{Route, Via};
use denlomail_core::remote::{self, Got, allow_loopback_for_tests};
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

#[allow(dead_code)]
#[path = "proxies/mod.rs"]
mod proxies;

const PNG: &[u8] = b"\x89PNG\r\n\x1a\nenough to be taken for one";

/// Answers by path, and counts who came.
fn web() -> (u16, Arc<AtomicUsize>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let visits = Arc::new(AtomicUsize::new(0));
    let counted = visits.clone();
    std::thread::spawn(move || {
        for tcp in listener.incoming() {
            let mut tcp = tcp.unwrap();
            counted.fetch_add(1, Ordering::SeqCst);
            std::thread::spawn(move || {
                let mut head = Vec::new();
                let mut byte = [0];
                while !head.ends_with(b"\r\n\r\n") && tcp.read_exact(&mut byte).is_ok() {
                    head.push(byte[0]);
                }
                let head = String::from_utf8_lossy(&head).to_lowercase();
                assert!(!head.contains("cookie:") && !head.contains("referer:"), "{head}");
                let path = head.split(' ').nth(1).unwrap_or_default();
                let (status, extra, body): (&str, &str, &[u8]) = match path {
                    "/picture.png" => ("200 OK", "", PNG),
                    "/moved" => ("302 Found", "Location: /picture.png\r\n", b""),
                    "/around" => ("302 Found", "Location: /around\r\n", b""),
                    "/inwards" => ("302 Found", "Location: http://192.168.0.1/a.png\r\n", b""),
                    "/page" => ("200 OK", "", b"<html>not a picture</html>"),
                    "/broken" => ("500 Oh", "", b""),
                    _ => ("404 No", "", b""),
                };
                let head =
                    format!("HTTP/1.1 {status}\r\n{extra}Content-Length: {}\r\nConnection: close\r\n\r\n", body.len());
                let _ = tcp.write_all(head.as_bytes()).and_then(|()| tcp.write_all(body));
            });
        }
    });
    (port, visits)
}

#[test]
fn takes_only_pictures_from_out_there() {
    allow_loopback_for_tests();
    let (port, visits) = web();
    let get = |path: &str| remote::fetch(&format!("http://127.0.0.1:{port}{path}"), None, &Default::default());
    assert_eq!(get("/picture.png"), Got::Picture(PNG.to_vec()));
    assert_eq!(get("/moved"), Got::Picture(PNG.to_vec()));
    assert_eq!(get("/page"), Got::None);
    assert_eq!(get("/missing"), Got::None);
    assert_eq!(get("/inwards"), Got::None);
    assert_eq!(get("/broken"), Got::Later);
    let before = visits.load(Ordering::SeqCst);
    assert_eq!(get("/around"), Got::None);
    assert_eq!(visits.load(Ordering::SeqCst) - before, 6, "the first and five redirects");
    assert_eq!(remote::fetch("ftp://127.0.0.1/a.png", None, &Default::default()), Got::None);
}

#[test]
fn goes_through_the_proxy_or_not_at_all() {
    for via in [Via::Socks5, Via::Http] {
        let (port, visits) = web();
        let far = proxies::Far::start(via);
        let route = Route::open(&far.proxy()).unwrap();
        // Only the proxy knows a computer with this name.
        let address = format!("http://mail.invalid:{port}/picture.png");
        assert_eq!(remote::fetch(&address, Some(&route), &Default::default()), Got::Picture(PNG.to_vec()), "{via:?}");
        assert_eq!((far.visits(), visits.load(Ordering::SeqCst)), (1, 1));
        far.close();
        assert_eq!(remote::fetch(&address, Some(&route), &Default::default()), Got::Later);
        assert_eq!(visits.load(Ordering::SeqCst), 1, "never around the proxy");
    }
}
