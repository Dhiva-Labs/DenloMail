//! Starts the app on Android and connects it to what only Java can do there:
//! the on-screen keyboard, what the system covers at the edges, the back
//! gesture, the clipboard, opening and receiving things, the name servers,
//! choosing files and the Downloads folder.
#![cfg(target_os = "android")]

mod java;
#[cfg(feature = "sample")]
mod sample;
#[cfg(not(feature = "sample"))]
mod start;

use denlomail_kit::shell::Said;
use denlomail_kit::stage::{Host, Keyboard, Typing};
use denlomail_pen::Clip;
use jni::objects::JValue;
use jni::{jni_sig, jni_str};
use std::path::PathBuf;
use std::sync::OnceLock;
use winit::platform::android::activity::AndroidApp;

#[cfg(feature = "sample")]
use sample::{News, say};
#[cfg(not(feature = "sample"))]
use start::{News, say};

type Problem = Box<dyn std::error::Error>;

static APP: OnceLock<AndroidApp> = OnceLock::new();

#[unsafe(no_mangle)]
fn android_main(app: AndroidApp) {
    let _ = APP.set(app.clone());
    let _ = denlomail_kit::shell::OPENED.set(java::window_opened);
    #[cfg(feature = "sample")]
    let started = sample::start(app);
    #[cfg(not(feature = "sample"))]
    let started = start::start(app);
    if let Err(problem) = started {
        // There is no window to show it in, so it goes to the system's log.
        eprintln!("Denlo Mail could not start: {problem}");
        panic!("Denlo Mail could not start: {problem}");
    }
    // Android keeps the process for the next start, but the event loop can
    // only be set up once in each process. The usual exit would first take apart
    // things that Android's own drawing threads still use, and crash.
    unsafe extern "C" {
        fn _exit(code: i32) -> !;
    }
    // SAFETY: the app has finished and all mail is written.
    unsafe { _exit(0) }
}

/// Makes the icons of the status and navigation bars dark, for a light
/// background behind them, or light, for a dark one. The app asks for this with
/// `Cx::title("bars:dark")` or `Cx::title("bars:light")`.
pub fn bars(dark_icons: bool) {
    java::run("bars", |env, activity| {
        env.call_method(activity, jni_str!("bars"), jni_sig!("(Z)V"), &[JValue::from(dark_icons)])?;
        Ok(())
    });
}

/// A `mailto:` address that was opened, or text that was shared with the app
/// written as one.
fn open_mailto(address: String) {
    #[cfg(feature = "sample")]
    say(Said::News(News::Mailto(address)));
    #[cfg(not(feature = "sample"))]
    denlomail_app::open_mailto(address);
}

/// What Android does for the window.
struct Phone;

impl Host for Phone {
    fn copy(&mut self, clip: &Clip) {
        java::copy(clip);
    }

    fn paste(&mut self) -> Option<Clip> {
        java::paste()
    }

    fn browse(&mut self, address: &str) -> bool {
        java::browse(address)
    }

    /// A phone has no title bar, so this carries the other wishes of the app:
    /// `bars:dark`, `bars:light` and `leave` (go to the background).
    fn title(&mut self, title: &str) {
        match title {
            "bars:dark" => bars(true),
            "bars:light" => bars(false),
            "leave" => java::leave(),
            _ => {}
        }
    }

    fn keyboard(&mut self, typing: Option<&Typing>) {
        match typing {
            Some(typing) => java::keyboard(typing, kind_number(typing.kind)),
            None => java::keyboard_away(),
        }
    }
}

/// As `Keys.java` counts them.
fn kind_number(kind: Keyboard) -> i32 {
    match kind {
        Keyboard::Text => 0,
        Keyboard::Address => 1,
        Keyboard::Number => 2,
        Keyboard::Secret => 3,
        Keyboard::Search => 4,
    }
}

/// Java gives the paths of the files it copied, one in each line.
fn files(paths: &str) {
    let files: Vec<PathBuf> = paths.lines().map(PathBuf::from).collect();
    #[cfg(feature = "sample")]
    say(Said::News(News::Files(files)));
    #[cfg(not(feature = "sample"))]
    denlomail_app::add_files(files);
}
