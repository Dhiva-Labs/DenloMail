//! Encrypted connections, checked against the system's own certificates.

use crate::account::{Security, Server};
use crate::error::{Error, Result};
use crate::proxy::Route;
use lettre::transport::smtp::client as smtp;
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, ServerName};
use rustls::{ClientConfig, ClientConnection, StreamOwned};
use std::io::{self, Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::Arc;
use std::time::Duration;

const CONNECT: Duration = Duration::from_secs(15);
pub(crate) const SILENCE: Duration = Duration::from_secs(60);

fn provider() -> Arc<rustls::crypto::CryptoProvider> {
    Arc::new(rustls::crypto::aws_lc_rs::default_provider())
}

#[derive(Clone)]
pub struct Tls {
    config: Arc<ClientConfig>,
    /// Extra certificate authorities, as text. Empty outside of tests.
    extra_roots: Vec<u8>,
    /// Through which other computer, if any.
    route: Option<Route>,
}

impl Tls {
    pub fn system() -> Result<Self> {
        Self::with_extra_roots(Vec::new())
    }

    /// Also trusts the authorities in `pem`, for a test server.
    pub fn with_extra_roots(pem: Vec<u8>) -> Result<Self> {
        let failed = |e: rustls::Error| Error::Tls(e.to_string());
        let roots = CertificateDer::pem_slice_iter(&pem)
            .collect::<std::result::Result<Vec<_>, _>>()
            .map_err(|e| Error::Tls(e.to_string()))?;
        #[cfg(not(target_os = "android"))]
        let verifier = rustls_platform_verifier::Verifier::new_with_extra_roots(roots, provider()).map_err(failed)?;
        // Android only ever trusts what the system trusts.
        #[cfg(target_os = "android")]
        let verifier = if roots.is_empty() {
            rustls_platform_verifier::Verifier::new(provider()).map_err(failed)?
        } else {
            return Err(Error::Tls("Android takes no extra certificates".into()));
        };
        let config = ClientConfig::builder_with_provider(provider())
            .with_safe_default_protocol_versions()
            .map_err(failed)?
            .dangerous()
            .with_custom_certificate_verifier(Arc::new(verifier))
            .with_no_client_auth();
        Ok(Tls { config: Arc::new(config), extra_roots: pem, route: None })
    }

    /// The same, but every connection goes through this way.
    pub fn through(&self, route: Option<Route>) -> Self {
        Tls { route, ..self.clone() }
    }

    pub(crate) fn route(&self) -> Option<&Route> {
        self.route.as_ref()
    }

    /// The way to this server. One on this same computer is always reached
    /// directly: at the proxy's end, its name would mean another computer.
    pub(crate) fn route_to(&self, server: &Server) -> Option<&Route> {
        self.route().filter(|_| !server.is_here())
    }

    pub(crate) fn wrap(&self, host: &str, tcp: TcpStream) -> Result<Stream> {
        let name = ServerName::try_from(host.to_owned()).map_err(|e| Error::Tls(e.to_string()))?;
        let mut session = ClientConnection::new(self.config.clone(), name).map_err(|e| Error::Tls(e.to_string()))?;
        let mut tcp = tcp;
        // Finish the handshake here, so a bad certificate is reported as one.
        while session.is_handshaking() {
            session.complete_io(&mut tcp).map_err(|e| match e.kind() {
                io::ErrorKind::InvalidData => Error::Tls(e.to_string()),
                _ => Error::Io(e),
            })?;
        }
        Ok(Stream::Tls(Box::new(StreamOwned::new(session, tcp))))
    }

    /// The same rules for the sending side.
    pub(crate) fn for_sending(&self, server: &Server) -> Result<smtp::Tls> {
        let failed = |e: lettre::transport::smtp::Error| Error::Tls(e.to_string());
        let parameters = || {
            let mut builder = smtp::TlsParameters::builder(server.host.clone());
            if !self.extra_roots.is_empty() {
                builder = builder.add_root_certificate(smtp::Certificate::from_pem(&self.extra_roots).map_err(failed)?);
            }
            builder.build_rustls().map_err(failed)
        };
        Ok(match server.security {
            Security::Tls => smtp::Tls::Wrapper(parameters()?),
            Security::StartTls => smtp::Tls::Required(parameters()?),
            Security::Plain => smtp::Tls::None,
        })
    }
}

pub enum Stream {
    Plain(TcpStream),
    Tls(Box<StreamOwned<ClientConnection, TcpStream>>),
}

impl Read for Stream {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        match self {
            Stream::Plain(s) => s.read(buffer),
            Stream::Tls(s) => s.read(buffer),
        }
    }
}

impl Write for Stream {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        match self {
            Stream::Plain(s) => s.write(data),
            Stream::Tls(s) => s.write(data),
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        match self {
            Stream::Plain(s) => s.flush(),
            Stream::Tls(s) => s.flush(),
        }
    }
}

pub(crate) fn connect_tcp(server: &Server, route: Option<&Route>) -> Result<TcpStream> {
    if let Some(route) = route {
        let tcp = route.connect(&server.host, server.port)?;
        tcp.set_read_timeout(Some(SILENCE))?;
        tcp.set_write_timeout(Some(SILENCE))?;
        return Ok(tcp);
    }
    let mut last = io::Error::new(io::ErrorKind::NotFound, format!("{} has no address", server.host));
    for address in (server.host.as_str(), server.port).to_socket_addrs()? {
        match TcpStream::connect_timeout(&address, CONNECT) {
            Ok(tcp) => {
                tcp.set_read_timeout(Some(SILENCE))?;
                tcp.set_write_timeout(Some(SILENCE))?;
                tcp.set_nodelay(true)?;
                return Ok(tcp);
            }
            Err(e) => last = e,
        }
    }
    Err(last.into())
}

/// For the few web requests: server lookup and Microsoft's sign-in.
pub(crate) fn web_agent(route: Option<&Route>) -> Result<ureq::Agent> {
    use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
    // Set in every case, or it would follow the system's own proxy settings.
    let proxy = route.map(Route::for_web).transpose()?;
    let agent = ureq::Agent::config_builder()
        .proxy(proxy)
        .https_only(true)
        .timeout_global(Some(Duration::from_secs(20)))
        .timeout_connect(Some(Duration::from_secs(5)))
        .http_status_as_error(true)
        .tls_config(
            TlsConfig::builder()
                .provider(TlsProvider::Rustls)
                .root_certs(RootCerts::PlatformVerifier)
                .unversioned_rustls_crypto_provider(provider())
                .build(),
        )
        .build()
        .new_agent();
    Ok(agent)
}
