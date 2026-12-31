//! "Sign in with Microsoft": the browser does the sign-in and hands a one-time
//! code back to this computer. The app never sees the password.

use crate::error::{Error, Result, invalid};
use crate::proxy::Route;
use crate::tls;
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::time::{Duration, Instant};
use url::Url;

/// The public id of Denlo Mail's registration at Microsoft. It is no secret: it
/// only says which app asks. Someone who builds the app can set another one.
pub const REGISTERED: &str = "0b25f1eb-9feb-46de-83d7-f20847c279db";

#[derive(Debug, Clone)]
pub struct App {
    pub client_id: String,
    pub authorize_url: String,
    pub token_url: String,
    pub scope: String,
}

impl App {
    /// `client_id` is the public id of the app's registration at Microsoft.
    pub fn microsoft(client_id: impl Into<String>) -> Self {
        let base = "https://login.microsoftonline.com/common/oauth2/v2.0";
        App {
            client_id: client_id.into(),
            authorize_url: format!("{base}/authorize"),
            token_url: format!("{base}/token"),
            scope: "https://outlook.office.com/IMAP.AccessAsUser.All \
                    https://outlook.office.com/SMTP.Send offline_access"
                .into(),
        }
    }
}

#[derive(Clone, Deserialize)]
pub struct Tokens {
    pub access_token: String,
    /// Kept in the system key store. Microsoft may replace it at each use.
    pub refresh_token: Option<String>,
    #[serde(default = "an_hour")]
    pub expires_in: u64,
}

fn an_hour() -> u64 {
    3600
}

fn random() -> Result<String> {
    let mut bytes = [0; 32];
    getrandom::fill(&mut bytes).map_err(|e| Error::Io(io::Error::other(e.to_string())))?;
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}

/// A sign-in that waits for the browser.
pub struct SignIn {
    app: App,
    listener: TcpListener,
    redirect: String,
    state: String,
    verifier: String,
    /// The page to open in the browser.
    pub url: String,
}

impl SignIn {
    pub fn begin(app: App, email: &str) -> Result<Self> {
        if app.client_id.trim().is_empty() {
            return invalid("the app isn't registered at Microsoft yet, so its id is missing");
        }
        // Only this computer can reach the listener.
        let listener = TcpListener::bind(("127.0.0.1", 0))?;
        let redirect = format!("http://localhost:{}", listener.local_addr()?.port());
        let (state, verifier) = (random()?, random()?);
        let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
        let url = Url::parse_with_params(
            &app.authorize_url,
            [
                ("client_id", app.client_id.as_str()),
                ("response_type", "code"),
                ("response_mode", "query"),
                ("redirect_uri", &redirect),
                ("scope", &app.scope),
                ("state", &state),
                ("code_challenge", &challenge),
                ("code_challenge_method", "S256"),
                ("login_hint", email),
            ],
        )
        .map_err(|e| Error::Invalid(e.to_string()))?
        .into();
        Ok(SignIn { app, listener, redirect, state, verifier, url })
    }

    /// Waits until the person has finished in the browser.
    pub fn finish(self, patience: Duration, route: Option<&Route>) -> Result<Tokens> {
        let code = self.wait_for_code(patience)?;
        request_tokens(
            &self.app,
            route,
            &[
                ("client_id", &self.app.client_id),
                ("grant_type", "authorization_code"),
                ("code", &code),
                ("redirect_uri", &self.redirect),
                ("code_verifier", &self.verifier),
                ("scope", &self.app.scope),
            ],
        )
    }

    fn wait_for_code(&self, patience: Duration) -> Result<String> {
        self.listener.set_nonblocking(true)?;
        let end = Instant::now() + patience;
        while Instant::now() < end {
            match self.listener.accept() {
                // One broken visitor must not end the sign-in.
                Ok((visitor, _)) => {
                    if let Ok(Some(answer)) = self.answer(visitor) {
                        return answer;
                    }
                }
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => std::thread::sleep(Duration::from_millis(50)),
                Err(e) => return Err(e.into()),
            }
        }
        Err(Error::SignIn("the browser sign-in took too long".into()))
    }

    /// `None` for requests that aren't the end of this sign-in, such as the
    /// browser asking for an icon or another page guessing the address.
    fn answer(&self, mut visitor: TcpStream) -> io::Result<Option<Result<String>>> {
        visitor.set_nonblocking(false)?;
        visitor.set_read_timeout(Some(Duration::from_secs(3)))?;
        let mut line = String::new();
        BufReader::new((&visitor).take(16 * 1024)).read_line(&mut line)?;
        let answer = self.read_request(&line);
        let (status, text) = match &answer {
            Some(Ok(_)) => ("200 OK", "Signed in. You can close this page and go back to the app."),
            Some(Err(_)) => ("200 OK", "The sign-in did not work. Go back to the app to see why."),
            None => ("404 Not Found", "Nothing here."),
        };
        write!(
            visitor,
            "HTTP/1.1 {status}\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\n\
             Cache-Control: no-store\r\nConnection: close\r\n\r\n{text}",
            text.len()
        )?;
        Ok(answer)
    }

    fn read_request(&self, line: &str) -> Option<Result<String>> {
        let path = line.strip_prefix("GET ")?.split(' ').next()?;
        let url = Url::parse("http://localhost").ok()?.join(path).ok()?;
        let value = |key: &str| url.query_pairs().find(|(k, _)| k == key).map(|(_, v)| v.into_owned());
        if value("state")? != self.state {
            return None;
        }
        if let Some(code) = value("code") {
            return Some(Ok(code));
        }
        let reason = value("error_description").or_else(|| value("error"))?;
        Some(Err(Error::SignIn(reason)))
    }
}

/// Trades the stored refresh token for a new access token.
pub fn refresh(app: &App, refresh_token: &str, route: Option<&Route>) -> Result<Tokens> {
    request_tokens(
        app,
        route,
        &[
            ("client_id", &app.client_id),
            ("grant_type", "refresh_token"),
            ("refresh_token", refresh_token),
            ("scope", &app.scope),
        ],
    )
}

fn request_tokens(app: &App, route: Option<&Route>, form: &[(&str, &str)]) -> Result<Tokens> {
    #[derive(Deserialize)]
    struct Refused {
        error: String,
        error_description: Option<String>,
    }
    let failed = |e: ureq::Error| Error::Http(e.to_string());
    let mut response = tls::web_agent(route)?
        .post(&app.token_url)
        .config()
        .http_status_as_error(false)
        // Sign-in requests may only go to the address above.
        .max_redirects(0)
        .build()
        .send_form(form.iter().copied())
        .map_err(failed)?;
    let ok = response.status().is_success();
    let body = response.body_mut().with_config().limit(256 * 1024).read_to_string().map_err(failed)?;
    if ok {
        return Ok(serde_json::from_str(&body)?);
    }
    Err(Error::SignIn(match serde_json::from_str::<Refused>(&body) {
        Ok(refused) => refused.error_description.unwrap_or(refused.error),
        Err(_) => format!("Microsoft answered with status {}", response.status()),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn visit(port: u16, path: &str) -> String {
        let mut visitor = TcpStream::connect(("127.0.0.1", port)).unwrap();
        write!(visitor, "GET {path} HTTP/1.1\r\nHost: localhost\r\n\r\n").unwrap();
        let mut answer = String::new();
        visitor.read_to_string(&mut answer).unwrap();
        answer
    }

    fn begin() -> (SignIn, u16, String) {
        let sign_in = SignIn::begin(App::microsoft("test-id"), "me@outlook.com").unwrap();
        let port = sign_in.listener.local_addr().unwrap().port();
        let state = sign_in.state.clone();
        (sign_in, port, state)
    }

    #[test]
    fn the_browser_page_carries_everything_needed() {
        let (sign_in, port, state) = begin();
        let url = Url::parse(&sign_in.url).unwrap();
        let value = |key: &str| url.query_pairs().find(|(k, _)| k == key).unwrap().1.into_owned();
        assert_eq!(url.host_str(), Some("login.microsoftonline.com"));
        assert_eq!(value("redirect_uri"), format!("http://localhost:{port}"));
        assert_eq!(value("state"), state);
        assert_eq!(value("code_challenge"), URL_SAFE_NO_PAD.encode(Sha256::digest(&sign_in.verifier)));
        assert!(!sign_in.url.contains(&sign_in.verifier), "the secret half stays here");
        assert!(value("scope").contains("https://outlook.office.com/SMTP.Send offline_access"));
    }

    #[test]
    fn takes_only_the_answer_to_its_own_question() {
        let (sign_in, port, state) = begin();
        let browser = std::thread::spawn(move || {
            assert!(visit(port, "/favicon.ico").starts_with("HTTP/1.1 404"));
            assert!(visit(port, "/?code=stolen&state=guess").starts_with("HTTP/1.1 404"));
            assert!(visit(port, &format!("/?code=a%2Bb&state={state}")).starts_with("HTTP/1.1 200"));
        });
        assert_eq!(sign_in.wait_for_code(Duration::from_secs(10)).unwrap(), "a+b");
        browser.join().unwrap();
    }

    #[test]
    fn passes_on_why_the_sign_in_failed() {
        let (sign_in, port, state) = begin();
        let browser = std::thread::spawn(move || {
            visit(port, &format!("/?error=access_denied&error_description=You+said+no&state={state}"))
        });
        let error = sign_in.wait_for_code(Duration::from_secs(10)).unwrap_err();
        assert_eq!(error.to_string(), "sign-in was refused: You said no");
        browser.join().unwrap();
    }

    #[test]
    #[ignore = "asks Microsoft"]
    fn microsoft_explains_why_an_unknown_app_is_refused() {
        let app = App::microsoft("00000000-0000-0000-0000-000000000000");
        let error = refresh(&app, "not a token", None).err().unwrap().to_string();
        assert!(error.starts_with("sign-in was refused: AADSTS"), "{error}");
    }

    #[test]
    fn gives_up_after_a_while_and_needs_an_id() {
        let (sign_in, ..) = begin();
        assert!(sign_in.wait_for_code(Duration::from_millis(120)).is_err());
        assert!(SignIn::begin(App::microsoft(" "), "me@outlook.com").is_err());
    }
}
