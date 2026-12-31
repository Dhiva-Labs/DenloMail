//! The mail core on the command line: set up, fetch, search, read and send.

use anyhow::{Context, Result, bail};
use clap::{Parser, Subcommand, ValueEnum};
use denlomail_core::account::{Account, AuthKind, Security, Server};
use denlomail_core::proxy::{Proxy, Via, Way};
use denlomail_core::send::{Draft, File};
use denlomail_core::store::{Access, Summary, Viewer};
use denlomail_core::{Error, Mail, SentCopy};
use std::io::{IsTerminal, Read};
use std::path::{Path, PathBuf};
use std::time::Duration;

#[derive(Parser)]
#[command(name = "denlo-mail-cli", version, about = "Denlo Mail without its window")]
struct Args {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Set up an account. The servers are found from the address.
    Add {
        email: String,
        /// Your name, as others see it
        #[arg(long, default_value = "")]
        name: String,
        /// Sign-in name, when it isn't the address
        #[arg(long)]
        username: Option<String>,
        /// Receiving server, as host:port (993 is encrypted, others use STARTTLS)
        #[arg(long, requires = "smtp")]
        imap: Option<String>,
        /// Sending server, as host:port (465 is encrypted, others use STARTTLS)
        #[arg(long, requires = "imap")]
        smtp: Option<String>,
        /// Use no encryption; only accepted for a server on this computer
        #[arg(long, requires = "imap")]
        plain: bool,
        /// Read the password from standard input instead of asking
        #[arg(long)]
        password_stdin: bool,
        /// Reach this account through a proxy, such as ssh://me@example.com,
        /// socks5://example.com:1080 or http://me@example.com:8080; "none"
        /// keeps it off the app's proxy
        #[arg(long)]
        proxy: Option<String>,
    },
    /// Show or change the proxy, for the whole app or for one account.
    /// A password for it is asked for, or read from DENLOMAIL_PROXY_PASSWORD.
    Proxy {
        /// Such as ssh://me@example.com, or "none". For one account, "app"
        /// makes it follow the whole app again
        proxy: Option<String>,
        /// Only for this account
        #[arg(long)]
        account: Option<String>,
    },
    /// Show the accounts set up here
    Accounts,
    /// Remove an account and its mail from this device
    Remove { email: String },
    /// Show an account's folders
    Folders { email: String },
    /// Fetch new mail for one account or all of them
    Sync {
        email: Option<String>,
        /// Only this folder, instead of the inbox and sent mail
        #[arg(long, requires = "email")]
        folder: Option<String>,
        /// How many messages to keep when a folder is new
        #[arg(long, default_value_t = 500)]
        newest: u32,
    },
    /// Show the newest mail
    List {
        /// Sent mail instead of the inbox
        #[arg(long)]
        sent: bool,
        #[arg(short, long, default_value_t = 20)]
        number: u32,
    },
    /// Search all stored mail; works offline
    Search {
        #[arg(required = true)]
        words: Vec<String>,
        #[arg(short, long, default_value_t = 20)]
        number: u32,
    },
    /// Show one message
    Read { id: i64 },
    /// Send a message. The text comes from --text or standard input.
    Send {
        /// The account to send from
        #[arg(long)]
        from: String,
        #[arg(long, default_value = "")]
        to: String,
        #[arg(long, default_value = "")]
        cc: String,
        #[arg(long, default_value = "")]
        bcc: String,
        #[arg(long, default_value = "")]
        subject: String,
        #[arg(long)]
        text: Option<String>,
        #[arg(long)]
        attach: Vec<PathBuf>,
        /// Answer this message
        #[arg(long)]
        reply: Option<i64>,
    },
    /// Set the app's public id from its registration at Microsoft
    MicrosoftId { id: String },
    /// Choose what AI assistants may do with an account, or see what they did
    Assistant { email: Option<String>, access: Option<Level> },
}

#[derive(Clone, Copy, ValueEnum)]
enum Level {
    /// No access
    Off,
    /// Search and read
    Read,
    /// Search, read and write drafts; only you can send them
    Draft,
}

fn main() -> Result<()> {
    let command = Args::parse().command;
    let mut mail = Mail::open_default()?;
    match command {
        Command::Add { email, name, username, imap, smtp, plain, password_stdin, proxy } => {
            let mut account = match (imap, smtp) {
                (Some(imap), Some(smtp)) => Account {
                    email: email.trim().to_owned(),
                    name: String::new(),
                    username: email.trim().to_owned(),
                    imap: server(&imap, 993, plain)?,
                    smtp: server(&smtp, 465, plain)?,
                    auth: AuthKind::Password,
                    server_files_sent: false,
                    way: Default::default(),
                },
                _ => {
                    let found = mail.find(&email)?;
                    println!("{} uses {} and {}.", found.service, found.account.imap.host, found.account.smtp.host);
                    for line in [found.hint, found.help_url].into_iter().flatten() {
                        println!("{line}");
                    }
                    found.account
                }
            };
            account.name = name;
            if let Some(text) = &proxy {
                account.way = way(text)?;
                if let Way::Own(proxy) = &mut account.way {
                    know(proxy, |proxy| mail.try_proxy(proxy))?;
                }
            }
            account.username = username.unwrap_or(account.username);
            match account.auth {
                AuthKind::Password => {
                    let password = if password_stdin {
                        let mut line = String::new();
                        std::io::stdin().read_line(&mut line)?;
                        line.trim_end_matches(['\r', '\n']).to_owned()
                    } else {
                        rpassword::prompt_password(format!("Password for {}: ", account.username))?
                    };
                    mail.add_with_password(&account, &password)?;
                }
                AuthKind::Microsoft => {
                    let sign_in = mail.sign_in_with_microsoft(&account)?;
                    println!("Sign in with Microsoft in your browser. If it doesn't open, use this address:");
                    println!("{}", sign_in.url);
                    open_browser(&sign_in.url);
                    mail.finish_microsoft(&account, sign_in, Duration::from_secs(300))?;
                }
            }
            println!("{} is ready. Run \"denlo-mail-cli sync\" to fetch its mail.", account.email);
        }
        Command::Accounts => {
            for account in mail.store.accounts()? {
                let access = mail.store.access(&account.email)?.as_str();
                println!("{}  ({}, assistants: {access})", account.email, account.imap.host);
            }
        }
        Command::Proxy { proxy: None, account } => {
            println!("Whole app: {}", mail.app_proxy()?.map_or("no proxy".into(), |p| p.to_string()));
            for a in mail.store.accounts()? {
                if account.as_ref().is_none_or(|email| a.email.eq_ignore_ascii_case(email)) {
                    println!(
                        "{}: {}",
                        a.email,
                        match a.way {
                            Way::App => "like the whole app".into(),
                            Way::Direct => "no proxy".into(),
                            Way::Own(proxy) => proxy.to_string(),
                        }
                    );
                }
            }
        }
        Command::Proxy { proxy: Some(text), account } => {
            match (way(&text)?, account) {
                (Way::Own(mut proxy), None) => know(&mut proxy, |proxy| mail.set_app_proxy(Some(proxy.clone())))?,
                (Way::Own(mut proxy), Some(email)) => {
                    know(&mut proxy, |proxy| mail.set_way(&email, Way::Own(proxy.clone())))?;
                }
                (Way::App, None) => bail!("name an account with --account, or a proxy"),
                (Way::Direct, None) => mail.set_app_proxy(None)?,
                (way, Some(email)) => mail.set_way(&email, way)?,
            }
            println!("Saved.");
        }
        Command::Remove { email } => {
            if !mail.remove(&email)? {
                bail!("{email} isn't set up here");
            }
            println!("{email} and its mail are gone from this device. Nothing changed at the provider.");
        }
        Command::Folders { email } => {
            for folder in mail.store.folders(&email)? {
                println!("{}{}", safe(&folder.display), role(&folder.role));
            }
        }
        Command::Sync { email, folder, newest } => {
            let emails = match email {
                Some(email) => vec![email],
                None => mail.store.accounts()?.into_iter().map(|a| a.email).collect(),
            };
            let mut failed = false;
            for email in emails {
                match mail.sync(&email, folder.as_deref(), newest) {
                    Ok(reports) => {
                        for (name, r) in reports {
                            println!(
                                "{email} {}: {} new, {} changed, {} removed",
                                safe(&name),
                                r.added,
                                r.changed,
                                r.removed
                            );
                        }
                    }
                    // One account that can't be reached must not stop the others.
                    Err(e) => {
                        eprintln!("{email}: {e}");
                        failed = true;
                    }
                }
            }
            if failed {
                std::process::exit(1);
            }
        }
        Command::List { sent, number } => {
            show(&mail.store.newest(Viewer::Person, if sent { "sent" } else { "inbox" }, number)?);
        }
        Command::Search { words, number } => show(&mail.store.search(Viewer::Person, &words.join(" "), number)?),
        Command::Read { id } => {
            let m = mail.store.message(Viewer::Person, id)?.with_context(|| format!("there is no message {id}"))?;
            let s = &m.summary;
            println!("From:    {} <{}>", safe(&s.from_name), safe(&s.from_address));
            println!("To:      {}\nDate:    {}\nSubject: {}", safe(&s.recipients), date(s.date), safe(&s.subject));
            for a in &m.attachments {
                println!("File:    {} ({}, {} KB)", safe(&a.name), safe(&a.kind), a.size.div_ceil(1024));
            }
            println!("\n{}", safe(m.text.trim_end()));
            if m.partial {
                println!("\n(Only the beginning of this large message is stored here.)");
            }
        }
        Command::Send { from, to, cc, bcc, mut subject, text, attach, reply } => {
            let text = match text {
                Some(text) => text,
                None => {
                    if std::io::stdin().is_terminal() {
                        eprintln!("Type the message and end it with Ctrl+D.");
                    }
                    let mut text = String::new();
                    std::io::stdin().read_to_string(&mut text)?;
                    text
                }
            };
            let mut to = to;
            let mut in_reply_to = None;
            if let Some(id) = reply {
                let original =
                    mail.store.message(Viewer::Person, id)?.with_context(|| format!("there is no message {id}"))?;
                in_reply_to = original.message_id;
                if to.is_empty() {
                    to = original.summary.from_address;
                }
                if subject.is_empty() {
                    subject = denlomail_core::send::reply_subject(&original.summary.subject);
                }
            }
            let attachments = attach.iter().map(|p| read_file(p)).collect::<Result<_>>()?;
            let outcome = mail
                .send(&from, &Draft { to, cc, bcc, subject, text, in_reply_to, attachments, ..Default::default() })?;
            match outcome.copy {
                SentCopy::ByServer | SentCopy::Saved => println!("Sent."),
                SentCopy::Failed(e) => println!("Sent, but no copy could be put into the Sent folder: {e}"),
            }
        }
        Command::MicrosoftId { id } => {
            mail.set_microsoft_id(&id)?;
            println!("Saved.");
        }
        Command::Assistant { email: Some(email), access: Some(level) } => {
            let access = match level {
                Level::Off => Access::Off,
                Level::Read => Access::Read,
                Level::Draft => Access::Draft,
            };
            if !mail.store.set_access(&email, access)? {
                bail!("{email} isn't set up here");
            }
            println!("Assistants at {email}: {}.", access.as_str());
        }
        Command::Assistant { email: Some(email), access: None } => {
            println!("Assistants at {email}: {}.", mail.store.access(&email)?.as_str());
        }
        Command::Assistant { email: None, .. } => {
            for (time, action) in mail.store.assistant_log(50)? {
                println!("{}  {}", date(time), safe(&action));
            }
        }
    }
    Ok(())
}

fn way(text: &str) -> Result<Way> {
    let (via, rest) = match text.split_once("://") {
        None if text == "none" => return Ok(Way::Direct),
        None if text == "app" => return Ok(Way::App),
        Some(("ssh", rest)) => (Via::Ssh, rest),
        Some(("socks5" | "socks5h" | "socks", rest)) => (Via::Socks5, rest),
        Some(("http", rest)) => (Via::Http, rest),
        _ => bail!("a proxy begins with ssh://, socks5:// or http://"),
    };
    let (username, place) = rest.trim_end_matches('/').rsplit_once('@').unwrap_or(("", rest.trim_end_matches('/')));
    if username.contains(':') {
        bail!("leave the password out; it is asked for, so it doesn't stay in your shell's history");
    }
    let (host, port) = match place.rsplit_once(':') {
        Some((host, port)) if !port.contains(']') => (host, port.parse().context("the proxy's port")?),
        _ => (place, via.usual_port()),
    };
    let password = match std::env::var("DENLOMAIL_PROXY_PASSWORD") {
        Ok(password) => password,
        Err(_) if username.is_empty() || !std::io::stdin().is_terminal() => String::new(),
        Err(_) if via == Via::Ssh => rpassword::prompt_password("Password for the proxy (empty for SSH keys): ")?,
        Err(_) => rpassword::prompt_password("Password for the proxy: ")?,
    };
    let host = host.trim_matches(['[', ']']).to_owned();
    let proxy = Proxy { via, host, port, username: username.into(), password, known_key: None };
    proxy.check()?;
    Ok(Way::Own(proxy))
}

/// Tries it, and asks about an SSH server that was never seen before.
fn know(proxy: &mut Proxy, mut work: impl FnMut(&Proxy) -> denlomail_core::Result<()>) -> Result<()> {
    match work(proxy) {
        Err(Error::UnknownKey(key)) => {
            eprint!("{} was never used before. Its key is {key}.\nIs that the right one? Type yes: ", proxy.host);
            let mut line = String::new();
            std::io::stdin().read_line(&mut line)?;
            if line.trim() != "yes" {
                bail!("nothing was changed");
            }
            proxy.known_key = Some(key);
            Ok(work(proxy)?)
        }
        result => Ok(result?),
    }
}

fn server(text: &str, encrypted: u16, plain: bool) -> Result<Server> {
    let mut server = Server::parse(text, encrypted)?;
    if plain {
        server.security = Security::Plain;
    }
    Ok(server)
}

fn read_file(path: &Path) -> Result<File> {
    let content = std::fs::read(path).with_context(|| format!("can't read {}", path.display()))?;
    let name = path.file_name().context("an attachment needs a file name")?.to_string_lossy().into_owned();
    Ok(File { name, kind: "application/octet-stream".into(), content })
}

fn open_browser(url: &str) {
    use std::process::{Command, Stdio};
    let mut command = if cfg!(windows) {
        let mut command = Command::new("rundll32");
        command.arg("url.dll,FileProtocolHandler");
        command
    } else {
        Command::new("xdg-open")
    };
    let _ = command.arg(url).stdout(Stdio::null()).stderr(Stdio::null()).spawn();
}

fn show(mails: &[Summary]) {
    if mails.is_empty() {
        println!("Nothing found.");
    }
    for m in mails {
        let from = if m.from_name.is_empty() { &m.from_address } else { &m.from_name };
        let new = if m.flags.seen() { ' ' } else { '*' };
        println!("{new}{:>6}  {}  {}  {}", m.id, date(m.date), safe(from), safe(&m.subject));
    }
}

fn role(role: &str) -> String {
    if role.is_empty() { String::new() } else { format!("  ({role})") }
}

/// Mail is written by strangers. Without this, a message could send commands
/// to the terminal and change what is shown.
fn safe(text: &str) -> String {
    text.chars().filter(|c| matches!(c, '\n' | '\t') || !c.is_control()).collect()
}

fn date(seconds: i64) -> String {
    match chrono::DateTime::from_timestamp(seconds, 0) {
        Some(time) => time.with_timezone(&chrono::Local).format("%Y-%m-%d %H:%M").to_string(),
        None => "????-??-?? ??:??".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arguments_are_consistent() {
        <Args as clap::CommandFactory>::command().debug_assert();
    }

    #[test]
    fn reads_proxies() {
        let read = |text| match way(text) {
            Ok(Way::Own(p)) => format!("{}@{p}", p.username),
            other => format!("{other:?}"),
        };
        assert_eq!(read("ssh://me@example.com"), "me@example.com:22 (SSH)");
        assert_eq!(read("socks5://127.0.0.1:9050/"), "@127.0.0.1:9050 (SOCKS5)");
        assert_eq!(read("http://[::1]:3128"), "@::1:3128 (HTTP)");
        assert_eq!(read("none"), "Ok(Direct)");
        for bad in ["example.com", "ftp://a", "ssh://example.com", "http://me:secret@a", "http://a:b"] {
            assert!(way(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn messages_cannot_control_the_terminal() {
        assert_eq!(safe("a\x1b[31mb\r\n\tc\u{9b}2J\x07"), "a[31mb\n\tc2J");
    }
}
