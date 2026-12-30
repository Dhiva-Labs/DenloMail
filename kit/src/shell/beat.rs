//! The rhythm of a phone's screen. Frames begin with it, so each one is shown
//! for as long as the others and things move evenly.

use std::ffi::c_void;
use std::ptr::null_mut;
use std::sync::atomic::{AtomicBool, AtomicPtr, Ordering};
use std::sync::{Mutex, OnceLock};

#[link(name = "android")]
unsafe extern "C" {
    fn ALooper_prepare(options: i32) -> *mut c_void;
    fn ALooper_acquire(looper: *mut c_void);
    fn ALooper_wake(looper: *mut c_void);
    fn ALooper_pollOnce(timeout: i32, fd: *mut i32, events: *mut i32, data: *mut *mut c_void) -> i32;
    fn AChoreographer_getInstance() -> *mut c_void;
    fn AChoreographer_postFrameCallback(
        choreographer: *mut c_void,
        then: extern "C" fn(std::ffi::c_long, *mut c_void),
        data: *mut c_void,
    );
}

unsafe extern "C" {
    fn dlsym(handle: *mut c_void, name: *const std::ffi::c_char) -> *mut c_void;
}

type Tell = Box<dyn Fn(f64) + Send>;

static WANTED: AtomicBool = AtomicBool::new(false);
static LOOPER: AtomicPtr<c_void> = AtomicPtr::new(null_mut());
static TELL: OnceLock<Mutex<Tell>> = OnceLock::new();

extern "C" fn beats(nanoseconds: std::ffi::c_long, _data: *mut c_void) {
    if let Some(tell) = TELL.get() {
        (tell.lock().unwrap_or_else(|e| e.into_inner()))(nanoseconds as f64 / 1e9);
    }
}

/// `tell` gets the time of each beat that was asked for, in seconds of the
/// system's own clock.
pub(super) fn listen(tell: impl Fn(f64) + Send + 'static) {
    if TELL.set(Mutex::new(Box::new(tell))).is_err() {
        return;
    }
    let _ = std::thread::Builder::new().name("beat".into()).stack_size(256 << 10).spawn(|| {
        crate::paint::hurry();
        // SAFETY: the looper and the choreographer belong to this thread, which
        // never ends; the looper is acquired so others may wake it.
        unsafe {
            let looper = ALooper_prepare(0);
            ALooper_acquire(looper);
            LOOPER.store(looper, Ordering::Release);
            let choreographer = AChoreographer_getInstance();
            loop {
                if WANTED.swap(false, Ordering::AcqRel) {
                    AChoreographer_postFrameCallback(choreographer, beats, null_mut());
                }
                ALooper_pollOnce(-1, null_mut(), null_mut(), null_mut());
            }
        }
    });
}

/// Asks for the next beat.
pub(super) fn want() {
    WANTED.store(true, Ordering::Release);
    let looper = LOOPER.load(Ordering::Acquire);
    if !looper.is_null() {
        // SAFETY: acquired above, so it is never freed.
        unsafe { ALooper_wake(looper) };
    }
}

/// Asks the system for the fastest rhythm the screen has. Only newer systems
/// can be asked, so it is looked up first.
pub(super) fn fast(window: *mut c_void) {
    // SAFETY: the function has had this form since Android 11.
    unsafe {
        let found = dlsym(null_mut(), c"ANativeWindow_setFrameRate".as_ptr());
        if !found.is_null() {
            let set: extern "C" fn(*mut c_void, f32, i8) -> i32 = std::mem::transmute(found);
            set(window, 120.0, 0);
        }
    }
}

/// Tells the system how long the work for a frame takes, so its processor runs
/// neither too slow nor faster than needed. Only newer systems listen.
pub(super) struct Hint {
    session: *mut c_void,
    report: extern "C" fn(*mut c_void, i64) -> i32,
}

impl Hint {
    pub fn new() -> Option<Self> {
        unsafe extern "C" {
            fn gettid() -> i32;
        }
        // SAFETY: these functions have had these forms since Android 13; each
        // is looked up before it is used.
        unsafe {
            let find = |name: &std::ffi::CStr| {
                let found = dlsym(null_mut(), name.as_ptr());
                (!found.is_null()).then_some(found)
            };
            let manager: extern "C" fn() -> *mut c_void = std::mem::transmute(find(c"APerformanceHint_getManager")?);
            let create: extern "C" fn(*mut c_void, *const i32, usize, i64) -> *mut c_void =
                std::mem::transmute(find(c"APerformanceHint_createSession")?);
            let report = std::mem::transmute::<*mut c_void, extern "C" fn(*mut c_void, i64) -> i32>(find(
                c"APerformanceHint_reportActualWorkDuration",
            )?);
            let threads = [gettid()];
            // Half of the time a frame has at 120 in a second.
            let session = create(manager(), threads.as_ptr(), 1, 4_200_000);
            (!session.is_null()).then_some(Hint { session, report })
        }
    }

    pub fn took(&self, time: std::time::Duration) {
        (self.report)(self.session, (time.as_nanos() as i64).max(1));
    }
}
