//! Small proxies for the tests. They lead every name to this computer.

use denlomail_core::proxy::{Proxy, Via};
use russh::keys::{Algorithm, HashAlg, PrivateKey};
use russh::server::{Auth, ChannelOpenHandle, Msg, Response, Session};
use russh::{Channel, ChannelOpenFailure, MethodKind, MethodSet};
use std::io::{self, Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const USER: &str = "me";
const PASSWORD: &str = "for the proxy";

fn proxy(via: Via, port: u16) -> Proxy {
    Proxy { via, host: "127.0.0.1".into(), port, username: USER.into(), password: PASSWORD.into(), known_key: None }
}

pub struct Far {
    via: Via,
    port: u16,
    visits: Arc<AtomicUsize>,
    closed: Arc<AtomicBool>,
}

impl Far {
    pub fn start(via: Via) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let far = Far { via, port, visits: Arc::default(), closed: Arc::default() };
        let (visits, closed) = (far.visits.clone(), far.closed.clone());
        std::thread::spawn(move || {
            for near in listener.incoming() {
                if closed.load(Ordering::SeqCst) {
                    return;
                }
                let (near, visits) = (near.unwrap(), visits.clone());
                std::thread::spawn(move || {
                    let _ = if via == Via::Http { http(near, &visits) } else { socks(near, &visits) };
                });
            }
        });
        far
    }

    pub fn proxy(&self) -> Proxy {
        proxy(self.via, self.port)
    }

    pub fn visits(&self) -> usize {
        self.visits.load(Ordering::SeqCst)
    }

    pub fn close(&self) {
        self.closed.store(true, Ordering::SeqCst);
        let _ = TcpStream::connect(("127.0.0.1", self.port));
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn text(near: &mut TcpStream) -> io::Result<String> {
    let mut length = [0];
    near.read_exact(&mut length)?;
    let mut text = vec![0; length[0].into()];
    near.read_exact(&mut text)?;
    Ok(String::from_utf8(text).unwrap())
}

fn socks(mut near: TcpStream, visits: &AtomicUsize) -> io::Result<()> {
    let mut head = [0; 4];
    near.read_exact(&mut head)?;
    // Either order of the two ways to sign in.
    assert!(matches!(head, [5, 2, 0, 2] | [5, 2, 2, 0]), "{head:?}");
    near.write_all(&[5, 2])?;
    near.read_exact(&mut head[..1])?;
    let right = (text(&mut near)?, text(&mut near)?) == (USER.into(), PASSWORD.into());
    near.write_all(&[1, u8::from(!right)])?;
    near.read_exact(&mut head)?;
    assert_eq!(head, [5, 1, 0, 3], "a name, not an address");
    assert!(right && text(&mut near)? == "mail.invalid");
    let mut port = [0; 2];
    near.read_exact(&mut port)?;
    let far = TcpStream::connect(("127.0.0.1", u16::from_be_bytes(port)))?;
    near.write_all(&[5, 0, 0, 1, 0, 0, 0, 0, 0, 0])?;
    visits.fetch_add(1, Ordering::SeqCst);
    carry(near, far)
}

fn http(mut near: TcpStream, visits: &AtomicUsize) -> io::Result<()> {
    let mut head = Vec::new();
    while !head.ends_with(b"\r\n\r\n") {
        let mut byte = [0];
        near.read_exact(&mut byte)?;
        head.push(byte[0]);
    }
    let head = String::from_utf8(head).unwrap();
    // "me:for the proxy"
    if !head.to_ascii_lowercase().contains("proxy-authorization: basic bwu6zm9yihrozsbwcm94eq==\r\n") {
        return near.write_all(b"HTTP/1.1 407 Proxy Authentication Required\r\n\r\n");
    }
    let port = head.strip_prefix("CONNECT mail.invalid:").unwrap().split(' ').next().unwrap();
    let far = TcpStream::connect(("127.0.0.1", port.parse().unwrap()))?;
    near.write_all(b"HTTP/1.1 200 Connection established\r\n\r\n")?;
    visits.fetch_add(1, Ordering::SeqCst);
    carry(near, far)
}

fn carry(mut near: TcpStream, mut far: TcpStream) -> io::Result<()> {
    let (mut near2, mut far2) = (near.try_clone()?, far.try_clone()?);
    std::thread::spawn(move || {
        let _ = io::copy(&mut near2, &mut far2);
        let _ = far2.shutdown(Shutdown::Write);
    });
    io::copy(&mut far, &mut near)?;
    near.shutdown(Shutdown::Write)
}

/// An SSH server that takes a password, or only the answer to a question.
pub struct Ssh {
    port: u16,
    pub key: String,
    passwords: Arc<AtomicUsize>,
    runtime: Mutex<Option<tokio::runtime::Runtime>>,
    running: Arc<Mutex<Vec<tokio::task::AbortHandle>>>,
}

impl Ssh {
    pub fn start(question: bool) -> Self {
        let key = PrivateKey::random(&mut russh::keys::key::safe_rng(), Algorithm::Ed25519).unwrap();
        let fingerprint = key.public_key().fingerprint(HashAlg::Sha256).to_string();
        let mut config = russh::server::Config::default();
        config.keys = vec![key];
        config.auth_rejection_time = Duration::from_millis(50);
        config.methods = MethodSet::from(
            &[if question { MethodKind::KeyboardInteractive } else { MethodKind::Password }, MethodKind::PublicKey][..],
        );
        let config = Arc::new(config);
        let runtime = tokio::runtime::Builder::new_multi_thread().worker_threads(1).enable_all().build().unwrap();
        let listener = runtime.block_on(tokio::net::TcpListener::bind("127.0.0.1:0")).unwrap();
        let port = listener.local_addr().unwrap().port();
        let ssh = Ssh {
            port,
            key: fingerprint,
            passwords: Arc::default(),
            runtime: Mutex::default(),
            running: Arc::default(),
        };
        let (passwords, running) = (ssh.passwords.clone(), ssh.running.clone());
        runtime.spawn(async move {
            while let Ok((tcp, _)) = listener.accept().await {
                let visitor = Visitor { question, passwords: passwords.clone() };
                let config = config.clone();
                let task = tokio::spawn(async move {
                    if let Ok(session) = russh::server::run_stream(config, tcp, visitor).await {
                        let _ = session.await;
                    }
                });
                running.lock().unwrap().push(task.abort_handle());
            }
        });
        *ssh.runtime.lock().unwrap() = Some(runtime);
        ssh
    }

    pub fn proxy(&self) -> Proxy {
        proxy(Via::Ssh, self.port)
    }

    pub fn passwords(&self) -> usize {
        self.passwords.load(Ordering::SeqCst)
    }

    pub fn hang_up(&self) {
        self.running.lock().unwrap().drain(..).for_each(|task| task.abort());
        std::thread::sleep(Duration::from_millis(100));
    }

    pub fn close(&self) {
        if let Some(runtime) = self.runtime.lock().unwrap().take() {
            runtime.shutdown_background();
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

struct Visitor {
    question: bool,
    passwords: Arc<AtomicUsize>,
}

impl Visitor {
    fn answer(&self, user: &str, password: &str) -> Auth {
        self.passwords.fetch_add(1, Ordering::SeqCst);
        if (user, password) == (USER, PASSWORD) { Auth::Accept } else { Auth::reject() }
    }
}

impl russh::server::Handler for Visitor {
    type Error = russh::Error;

    async fn auth_password(&mut self, user: &str, password: &str) -> Result<Auth, russh::Error> {
        Ok(if self.question { Auth::reject() } else { self.answer(user, password) })
    }

    async fn auth_keyboard_interactive<'a>(
        &'a mut self,
        user: &str,
        _: &str,
        response: Option<Response<'a>>,
    ) -> Result<Auth, russh::Error> {
        Ok(match response {
            Some(mut answers) => {
                let answer = answers.next().map(|a| String::from_utf8_lossy(&a).into_owned()).unwrap_or_default();
                self.answer(user, &answer)
            }
            None => Auth::Partial {
                name: "".into(),
                instructions: "".into(),
                prompts: vec![("Password: ".into(), false)].into(),
            },
        })
    }

    async fn channel_open_direct_tcpip(
        &mut self,
        channel: Channel<Msg>,
        host: &str,
        port: u32,
        _: &str,
        _: u32,
        reply: ChannelOpenHandle,
        _: &mut Session,
    ) -> Result<(), russh::Error> {
        let far = tokio::net::TcpStream::connect(("127.0.0.1", port as u16)).await;
        match far {
            Ok(mut far) if host == "mail.invalid" => {
                reply.accept().await;
                tokio::spawn(async move {
                    let _ = tokio::io::copy_bidirectional(&mut channel.into_stream(), &mut far).await;
                });
            }
            _ => reply.reject(ChannelOpenFailure::ConnectFailed).await,
        }
        Ok(())
    }
}
