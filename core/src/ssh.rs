//! A tunnel through a server the person can sign in to over SSH. It offers a
//! small SOCKS5 proxy on this computer, locked with a password that only this
//! program knows, like `ssh -D` does.

use crate::error::{Error, Result};
use crate::proxy::Proxy;
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use russh::MethodKind;
use russh::client::{self, AuthResult, Handle, KeyboardInteractiveAuthResponse as Asked};
use russh::keys::{HashAlg, PrivateKeyWithHashAlg, PublicKey, PublicKeyOrCertificate};
use std::net::Ipv4Addr;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::oneshot;

const SIGN_IN: Duration = Duration::from_secs(30);

pub struct Tunnel {
    pub port: u16,
    pub username: String,
    pub password: String,
    /// Dropped with the tunnel, which ends its thread.
    _stop: oneshot::Sender<()>,
}

struct KeyCheck {
    known: Option<String>,
    seen: Arc<Mutex<Option<String>>>,
}

impl client::Handler for KeyCheck {
    type Error = russh::Error;

    async fn check_server_key(&mut self, key: &PublicKeyOrCertificate) -> std::result::Result<bool, russh::Error> {
        let key = match key {
            PublicKeyOrCertificate::PublicKey { key, .. } => key.fingerprint(HashAlg::Sha256),
            PublicKeyOrCertificate::Certificate(c) => {
                PublicKey::from(c.public_key().clone()).fingerprint(HashAlg::Sha256)
            }
        }
        .to_string();
        let right = self.known.as_deref() == Some(key.as_str());
        *self.seen.lock().unwrap_or_else(|e| e.into_inner()) = Some(key);
        Ok(right)
    }
}

fn random() -> Result<String> {
    let mut bytes = [0; 24];
    getrandom::fill(&mut bytes).map_err(|e| Error::Proxy(e.to_string()))?;
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}

impl Tunnel {
    pub fn open(proxy: &Proxy) -> Result<Self> {
        let (ready, wait) = std::sync::mpsc::channel();
        let (stop, stopped) = oneshot::channel();
        let (username, secret) = (random()?, random()?);
        let mine = (username.clone(), secret.clone());
        let proxy = proxy.clone();
        std::thread::Builder::new().name("mail-ssh".into()).spawn(move || {
            let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build();
            let runtime = match runtime {
                Ok(runtime) => runtime,
                Err(e) => return drop(ready.send(Err(e.into()))),
            };
            runtime.block_on(async {
                let started = tokio::time::timeout(SIGN_IN, async {
                    let ssh = sign_in(&proxy).await?;
                    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await?;
                    Ok((ssh, listener.local_addr()?.port(), listener))
                })
                .await
                .unwrap_or_else(|_| Err(Error::Proxy(format!("{} didn't answer in time", proxy.host))));
                match started {
                    Ok((ssh, port, listener)) => {
                        if ready.send(Ok(port)).is_ok() {
                            serve(Arc::new(ssh), listener, mine, stopped).await;
                        }
                    }
                    Err(e) => drop(ready.send(Err(e))),
                }
            });
            // Connections that nobody ended yet end here.
            runtime.shutdown_timeout(Duration::from_secs(1));
        })?;
        let port = wait.recv().map_err(|_| Error::Proxy("the SSH tunnel could not start".into()))??;
        Ok(Tunnel { port, username, password: secret, _stop: stop })
    }
}

async fn sign_in(proxy: &Proxy) -> Result<Handle<KeyCheck>> {
    let seen = Arc::new(Mutex::new(None));
    let check = KeyCheck { known: proxy.known_key.clone(), seen: seen.clone() };
    let mut config = client::Config::default();
    config.keepalive_interval = Some(Duration::from_secs(45));
    config.keepalive_max = 2;
    config.nodelay = true;
    let host = proxy.host.trim();
    let mut ssh = match client::connect(Arc::new(config), (host, proxy.port), check).await {
        Ok(ssh) => ssh,
        Err(russh::Error::UnknownKey) => {
            let key = seen.lock().unwrap_or_else(|e| e.into_inner()).take().unwrap_or_default();
            // Asked before any password is sent.
            return Err(if proxy.known_key.is_some() {
                Error::Proxy(format!(
                    "{host} now has another key ({key}). Someone may be in between. If the server was set up anew, turn this proxy off and on again."
                ))
            } else {
                Error::UnknownKey(key)
            });
        }
        Err(e) => return Err(Error::Proxy(format!("{host}: {e}"))),
    };
    let (user, password) = (proxy.username.trim(), proxy.password.as_str());
    let lost = |e: russh::Error| Error::Proxy(format!("{host}: {e}"));
    if !password.is_empty() && by_password(&mut ssh, user, password).await.map_err(lost)? {
        return Ok(ssh);
    }
    if keys(&mut ssh, user, password).await? {
        return Ok(ssh);
    }
    Err(Error::SignIn(format!("{host} doesn't let {user} in with this password or your SSH keys")))
}

async fn by_password(
    ssh: &mut Handle<KeyCheck>,
    user: &str,
    password: &str,
) -> std::result::Result<bool, russh::Error> {
    match ssh.authenticate_password(user, password).await? {
        AuthResult::Success => return Ok(true),
        AuthResult::Failure { remaining_methods, .. }
            if !remaining_methods.contains(&MethodKind::KeyboardInteractive) =>
        {
            return Ok(false);
        }
        AuthResult::Failure { .. } => {}
    }
    // Some servers only take it as the answer to a question.
    let mut said = ssh.authenticate_keyboard_interactive_start(user, None).await?;
    for _ in 0..3 {
        said = match said {
            Asked::Success => return Ok(true),
            Asked::Failure { .. } => return Ok(false),
            Asked::InfoRequest { prompts, .. } => {
                let answers = prompts.iter().map(|p| if p.echo { String::new() } else { password.into() });
                ssh.authenticate_keyboard_interactive_respond(answers.collect()).await?
            }
        }
    }
    Ok(false)
}

/// Tries the person's SSH keys: first those in the agent, then the usual files.
/// `password` can be what unlocks a file.
async fn keys(ssh: &mut Handle<KeyCheck>, user: &str, password: &str) -> Result<bool> {
    let lost = |e: russh::Error| Error::Proxy(e.to_string());
    let rsa = ssh.best_supported_rsa_hash().await.ok().flatten().flatten();
    #[cfg(unix)]
    if let Ok(mut agent) = russh::keys::agent::client::AgentClient::connect_env().await {
        for id in agent.request_identities().await.unwrap_or_default() {
            let key = id.public_key().into_owned();
            let hash = rsa.filter(|_| key.algorithm().is_rsa());
            if let Ok(result) = ssh.authenticate_publickey_with(user, key, hash, &mut agent).await
                && result.success()
            {
                return Ok(true);
            }
        }
    }
    let Some(folder) = crate::sandbox::home().map(|home| home.join(".ssh")) else { return Ok(false) };
    for name in ["id_ed25519", "id_ecdsa", "id_rsa"] {
        let unlock = (!password.is_empty()).then_some(password);
        let Ok(key) = russh::keys::load_secret_key(folder.join(name), None)
            .or_else(|_| russh::keys::load_secret_key(folder.join(name), unlock))
        else {
            continue;
        };
        let hash = rsa.filter(|_| key.algorithm().is_rsa());
        let key = PrivateKeyWithHashAlg::new(Arc::new(key), hash);
        if ssh.authenticate_publickey(user, key).await.map_err(lost)?.success() {
            return Ok(true);
        }
    }
    Ok(false)
}

async fn serve(
    ssh: Arc<Handle<KeyCheck>>,
    listener: TcpListener,
    mine: (String, String),
    mut stopped: oneshot::Receiver<()>,
) {
    let mine = Arc::new(mine);
    let mut look = tokio::time::interval(Duration::from_secs(5));
    loop {
        tokio::select! {
            _ = &mut stopped => break,
            // Without the server the door closes, so nobody waits behind it.
            _ = look.tick() => if ssh.is_closed() { break },
            visitor = listener.accept() => {
                if let Ok((visitor, _)) = visitor {
                    let (ssh, mine) = (ssh.clone(), mine.clone());
                    tokio::spawn(async move {
                        let _ = tokio::time::timeout(Duration::from_secs(20), greet(visitor, &ssh, &mine)).await;
                    });
                }
            }
        }
    }
    let _ = ssh.disconnect(russh::Disconnect::ByApplication, "", "").await;
}

/// The far side of the SOCKS5 talk in `proxy.rs`.
async fn greet(mut visitor: TcpStream, ssh: &Handle<KeyCheck>, mine: &(String, String)) -> std::io::Result<()> {
    let mut head = [0; 2];
    visitor.read_exact(&mut head).await?;
    let mut ways = vec![0; head[1].into()];
    visitor.read_exact(&mut ways).await?;
    if head[0] != 5 || !ways.contains(&2) {
        return visitor.write_all(&[5, 255]).await;
    }
    visitor.write_all(&[5, 2]).await?;
    visitor.read_u8().await?;
    let username = text(&mut visitor).await?;
    let password = text(&mut visitor).await?;
    if (username, password) != *mine {
        return visitor.write_all(&[1, 1]).await;
    }
    visitor.write_all(&[1, 0]).await?;
    let mut request = [0; 4];
    visitor.read_exact(&mut request).await?;
    let host = match request[3] {
        1 => Ipv4Addr::from(visitor.read_u32().await?).to_string(),
        3 => text(&mut visitor).await?,
        4 => std::net::Ipv6Addr::from(visitor.read_u128().await?).to_string(),
        _ => return visitor.write_all(&[5, 8, 0, 1, 0, 0, 0, 0, 0, 0]).await,
    };
    let port = visitor.read_u16().await?;
    match ssh.channel_open_direct_tcpip(host, port.into(), "127.0.0.1", 0).await {
        Ok(channel) => {
            visitor.write_all(&[5, 0, 0, 1, 0, 0, 0, 0, 0, 0]).await?;
            tokio::spawn(async move {
                let _ = tokio::io::copy_bidirectional(&mut visitor, &mut channel.into_stream()).await;
            });
            Ok(())
        }
        Err(_) => visitor.write_all(&[5, 4, 0, 1, 0, 0, 0, 0, 0, 0]).await,
    }
}

async fn text(visitor: &mut TcpStream) -> std::io::Result<String> {
    let mut bytes = vec![0; visitor.read_u8().await?.into()];
    visitor.read_exact(&mut bytes).await?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}
