//! Both directions between Rust and `MainActivity`.

use crate::{APP, News, Problem, say};
use jni::errors::ThrowRuntimeExAndDefault;
use jni::objects::{JObject, JString, JValue};
use jni::sys::{jboolean, jint, jlong};
use jni::{Env, EnvUnowned, JavaVM, jni_sig, jni_str};
use lightmail_kit::shell::Said;
use lightmail_kit::stage::{Key, Typing};
use lightmail_pen::Clip;

/// Calls Java with the activity. An exception there becomes an error here.
pub(crate) fn with_activity<T>(work: impl FnOnce(&mut Env, &JObject) -> Result<T, Problem>) -> Result<T, Problem> {
    let app = APP.get().ok_or("The app has not started")?;
    // SAFETY: both pointers come from the running app and stay valid while it
    // runs. The activity reference belongs to `app`, so it is only borrowed.
    let vm = unsafe { JavaVM::from_raw(app.vm_as_ptr().cast()) };
    vm.attach_current_thread(|env| {
        let raw = app.activity_as_ptr() as jni::sys::jobject;
        let activity = unsafe { env.as_cast_raw::<jni::refs::Global<JObject>>(&raw)? };
        let activity = env.new_local_ref(&*activity)?;
        let result = work(env, &activity);
        if env.exception_check() {
            env.exception_describe();
            env.exception_clear();
        }
        result
    })
}

/// For calls that nothing depends on: a failure only goes to the log.
pub(crate) fn run(what: &str, work: impl FnOnce(&mut Env, &JObject) -> Result<(), Problem>) {
    if let Err(problem) = with_activity(work) {
        eprintln!("{what} did not work: {problem}");
    }
}

fn text_of<'l>(env: &mut Env<'l>, value: JObject<'l>) -> Result<String, Problem> {
    if value.is_null() {
        return Ok(String::new());
    }
    Ok(env.cast_local::<JString>(value)?.try_to_string(env)?)
}

pub(crate) fn keyboard(typing: &Typing, kind: i32) {
    run("The keyboard", |env, activity| {
        let text = env.new_string(&typing.text)?;
        let arguments = [
            JValue::from(typing.field as i64),
            JValue::from(&text),
            JValue::from(typing.start as i32),
            JValue::from(typing.end as i32),
            JValue::from(typing.one_line),
            JValue::from(kind),
        ];
        env.call_method(activity, jni_str!("keyboard"), jni_sig!("(JLjava/lang/String;IIZI)V"), &arguments)?;
        Ok(())
    });
}

pub(crate) fn keyboard_away() {
    run("Putting the keyboard away", |env, activity| {
        env.call_method(activity, jni_str!("keyboardAway"), jni_sig!("()V"), &[])?;
        Ok(())
    });
}

pub(crate) fn copy(clip: &Clip) {
    run("Copying", |env, activity| {
        let text = env.new_string(&clip.text)?;
        let html = match &clip.html {
            Some(html) => JObject::from(env.new_string(html)?),
            None => JObject::null(),
        };
        let arguments = [JValue::from(&text), JValue::from(&html)];
        let signature = jni_sig!("(Ljava/lang/String;Ljava/lang/String;)V");
        env.call_method(activity, jni_str!("copy"), signature, &arguments)?;
        Ok(())
    });
}

pub(crate) fn paste() -> Option<Clip> {
    let clip = with_activity(|env, activity| {
        let text = env.call_method(activity, jni_str!("pasteText"), jni_sig!("()Ljava/lang/String;"), &[])?.l()?;
        let text = text_of(env, text)?;
        let html = env.call_method(activity, jni_str!("pasteHtml"), jni_sig!("()Ljava/lang/String;"), &[])?.l()?;
        let html = text_of(env, html)?;
        Ok(Clip { text, html: (!html.is_empty()).then_some(html) })
    });
    clip.ok().filter(|clip| !clip.text.is_empty() || clip.html.is_some())
}

pub(crate) fn browse(address: &str) -> bool {
    with_activity(|env, activity| {
        let address = env.new_string(address)?;
        let signature = jni_sig!("(Ljava/lang/String;)Z");
        Ok(env.call_method(activity, jni_str!("browse"), signature, &[JValue::from(&address)])?.z()?)
    })
    .unwrap_or(false)
}

pub(crate) fn leave() {
    run("Leaving", |env, activity| {
        env.call_method(activity, jni_str!("leave"), jni_sig!("()V"), &[])?;
        Ok(())
    });
}

/// The window is there and hears what it is told.
pub(crate) fn window_opened() {
    run("Saying that the window is open", |env, activity| {
        env.call_method(activity, jni_str!("windowOpened"), jni_sig!("()V"), &[])?;
        Ok(())
    });
}

#[cfg(not(feature = "sample"))]
pub(crate) fn pick_files() {
    run("Choosing files", |env, activity| {
        env.call_method(activity, jni_str!("pickFiles"), jni_sig!("()V"), &[])?;
        Ok(())
    });
}

#[cfg(not(feature = "sample"))]
pub(crate) fn name_servers() -> String {
    with_activity(|env, activity| {
        let list = env.call_method(activity, jni_str!("nameServers"), jni_sig!("()Ljava/lang/String;"), &[])?.l()?;
        text_of(env, list)
    })
    .unwrap_or_default()
}

#[cfg(not(feature = "sample"))]
pub(crate) fn save_to_downloads(name: &str, kind: &str, content: &[u8]) -> Result<String, Problem> {
    with_activity(|env, activity| {
        let name = env.new_string(name)?;
        let kind = env.new_string(kind)?;
        let bytes = env.byte_array_from_slice(content)?;
        let arguments = [JValue::from(&name), JValue::from(&kind), JValue::from(&bytes)];
        let signature = jni_sig!("(Ljava/lang/String;Ljava/lang/String;[B)Ljava/lang/String;");
        let said = env.call_method(activity, jni_str!("saveToDownloads"), signature, &arguments)?.l()?;
        text_of(env, said)
    })
}

// What Java calls. All of it arrives on Java's main thread.

fn string(env: &mut EnvUnowned, value: &JString) -> String {
    env.with_env(|env| value.try_to_string(env)).resolve::<ThrowRuntimeExAndDefault>()
}

fn tell(said: Said<News>) {
    say(said);
}

#[unsafe(no_mangle)]
extern "system" fn Java_com_dhivalabs_lightmail_MainActivity_typed<'l>(
    mut env: EnvUnowned<'l>,
    _activity: JObject<'l>,
    field: jlong,
    text: JString<'l>,
    start: jint,
    end: jint,
    part_start: jint,
    part_end: jint,
) {
    let text = string(&mut env, &text);
    let at = |v: jint| usize::try_from(v).unwrap_or(0);
    let part = (part_start >= 0 && part_end >= 0).then(|| (at(part_start), at(part_end)));
    tell(Said::Typed { field: field as u64, text, start: at(start), end: at(end), part });
}

/// The keys, as `Keys.java` counts them.
#[unsafe(no_mangle)]
extern "system" fn Java_com_dhivalabs_lightmail_MainActivity_pressed<'l>(
    _env: EnvUnowned<'l>,
    _activity: JObject<'l>,
    key: jint,
) {
    let key = match key {
        0 => Key::Enter,
        1 => Key::Backspace,
        2 => Key::Back,
        3 => Key::Delete,
        4 => Key::Left,
        5 => Key::Right,
        6 => Key::Up,
        7 => Key::Down,
        _ => return,
    };
    tell(Said::Pressed(key));
}

#[unsafe(no_mangle)]
extern "system" fn Java_com_dhivalabs_lightmail_MainActivity_covered<'l>(
    _env: EnvUnowned<'l>,
    _activity: JObject<'l>,
    left: jint,
    top: jint,
    right: jint,
    bottom: jint,
) {
    tell(Said::Safe([left, top, right, bottom].map(|px| px.max(0) as f32)));
}

#[unsafe(no_mangle)]
extern "system" fn Java_com_dhivalabs_lightmail_MainActivity_night<'l>(
    _env: EnvUnowned<'l>,
    _activity: JObject<'l>,
    dark: jboolean,
) {
    tell(Said::Dark(dark));
}

#[unsafe(no_mangle)]
extern "system" fn Java_com_dhivalabs_lightmail_MainActivity_closing<'l>(_env: EnvUnowned<'l>, _activity: JObject<'l>) {
    tell(Said::Close);
}

#[unsafe(no_mangle)]
extern "system" fn Java_com_dhivalabs_lightmail_MainActivity_filesPicked<'l>(
    mut env: EnvUnowned<'l>,
    _activity: JObject<'l>,
    paths: JString<'l>,
) {
    crate::files(&string(&mut env, &paths));
}

#[unsafe(no_mangle)]
extern "system" fn Java_com_dhivalabs_lightmail_MainActivity_mailto<'l>(
    mut env: EnvUnowned<'l>,
    _activity: JObject<'l>,
    address: JString<'l>,
) {
    crate::open_mailto(string(&mut env, &address));
}
