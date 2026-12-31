//! The window itself, on whatever system there is.

use crate::node::Pointer;
use crate::paint::Box2;
use crate::stage::{App, Host, Key, Mods, Next, Stage};
#[cfg(not(target_os = "android"))]
use softbuffer::{Context, Surface};
#[cfg(not(target_os = "android"))]
use std::num::NonZeroU32;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalSize, PhysicalPosition, PhysicalSize};
use winit::event::{ElementState, Ime, MouseButton, MouseScrollDelta, StartCause, TouchPhase, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
#[cfg(not(target_os = "android"))]
use winit::event_loop::{EventLoopProxy, OwnedDisplayHandle};
use winit::keyboard::{Key as WinitKey, NamedKey};
use winit::window::{CursorIcon, Icon, Theme, Window, WindowId};

#[cfg(target_os = "android")]
mod beat;
#[cfg(target_os = "android")]
pub mod chip;
#[cfg(target_os = "android")]
mod glass;
#[cfg(not(target_os = "android"))]
mod spoken;

type Problem = Box<dyn std::error::Error>;

/// Called each time Android has given the app a window, so that the parts
/// written in Java can say again what nobody was there to hear.
#[cfg(target_os = "android")]
pub static OPENED: std::sync::OnceLock<fn()> = std::sync::OnceLock::new();

pub struct Setup {
    pub title: String,
    /// The name the desktop knows the app by.
    pub id: String,
    pub size: (f32, f32),
    pub least: (f32, f32),
    pub touch: bool,
    /// Width, height and pixels.
    pub icon: Option<(u32, u32, Vec<u8>)>,
    #[cfg(target_os = "android")]
    pub android: winit::platform::android::activity::AndroidApp,
}

/// What reaches the window from other threads.
pub enum Said<N> {
    News(N),
    /// The keyboard of a phone changed the paragraph it works on.
    Typed {
        field: u64,
        text: String,
        start: usize,
        end: usize,
        part: Option<(usize, usize)>,
    },
    /// One of the keys that a phone's keyboard sends apart from text.
    Pressed(Key),
    /// What the system covers at the left, top, right and bottom, in pixels.
    Safe([f32; 4]),
    /// The system is about to take the app away, so the loop has to end.
    Close,
    /// The system changed between light and dark.
    Dark(bool),
    /// A screen reader chose the thing with this number.
    Chosen(u64),
    /// A screen reader wants to know what is on the screen.
    Read,
    /// The screen is about to show the next frame; the system's time.
    Beat(f64),
    Nothing,
}

/// Lets other threads reach the app.
pub struct Waker<N: 'static>(Arc<dyn Fn(Said<N>) + Send + Sync>);

impl<N> Clone for Waker<N> {
    fn clone(&self) -> Self {
        Waker(self.0.clone())
    }
}

impl<N: 'static> Waker<N> {
    /// For an app that runs without a window, as in tests.
    pub fn new(say: impl Fn(Said<N>) + Send + Sync + 'static) -> Self {
        Waker(Arc::new(say))
    }

    pub fn tell(&self, news: N) {
        self.say(Said::News(news));
    }

    pub fn say(&self, said: Said<N>) {
        (self.0)(said);
    }
}

/// Opens the window and runs until it is closed. `make` builds the app; it gets
/// what other threads need to reach it, and whether the system is dark.
pub fn run<A: App>(
    setup: Setup,
    host: Box<dyn Host>,
    make: impl FnOnce(Waker<A::News>) -> Result<A, Problem>,
    dark: impl Fn(bool) -> A::News + 'static,
) -> Result<A, Problem> {
    let mut builder = EventLoop::<Said<A::News>>::with_user_event();
    #[cfg(target_os = "android")]
    winit::platform::android::EventLoopBuilderExtAndroid::with_android_app(&mut builder, setup.android.clone());
    let events = builder.build()?;
    #[cfg(not(target_os = "android"))]
    let context = Context::new(events.owned_display_handle())?;
    let proxy = std::sync::Mutex::new(events.create_proxy());
    let app = make(Waker::new(move |said| {
        // Without a window there is nobody to tell.
        let _ = proxy.lock().unwrap_or_else(|e| e.into_inner()).send_event(said);
    }))?;
    #[cfg(target_os = "android")]
    {
        crate::paint::hurry();
        let proxy = events.create_proxy();
        beat::listen(move |time| {
            let _ = proxy.send_event(Said::Beat(time));
        });
    }
    let mut shell = Shell {
        stage: Stage::new(app, host, setup.touch),
        setup,
        dark: Box::new(dark),
        #[cfg(not(target_os = "android"))]
        context,
        window: None,
        start: Instant::now(),
        last: None,
        damage: Vec::new(),
        finger: None,
        at: (0.0, 0.0),
        typing: false,
        pointer: Pointer::Arrow,
        safe: [0.0; 4],
        composing: false,
        #[cfg(target_os = "android")]
        chip: None,
        #[cfg(target_os = "android")]
        quads: Vec::new(),
        #[cfg(target_os = "android")]
        beat: (false, None),
        #[cfg(target_os = "android")]
        beaten: 0.0,
        #[cfg(target_os = "android")]
        hint: beat::Hint::new(),
        #[cfg(not(target_os = "android"))]
        reader: None,
        #[cfg(not(target_os = "android"))]
        events: events.create_proxy(),
    };
    events.run_app(&mut shell)?;
    Ok(shell.stage.app)
}

struct Shown {
    #[cfg(not(target_os = "android"))]
    surface: Surface<OwnedDisplayHandle, Rc<Window>>,
    #[cfg(target_os = "android")]
    surface: glass::Glass,
    window: Rc<Window>,
    size: PhysicalSize<u32>,
}

struct Shell<A: App> {
    stage: Stage<A>,
    setup: Setup,
    dark: Box<dyn Fn(bool) -> A::News>,
    #[cfg(not(target_os = "android"))]
    context: Context<OwnedDisplayHandle>,
    window: Option<Shown>,
    start: Instant,
    last: Option<Instant>,
    /// What changed in the latest frames, newest first.
    damage: Vec<Vec<Box2>>,
    finger: Option<u64>,
    at: (f32, f32),
    typing: bool,
    pointer: Pointer,
    safe: [f32; 4],
    composing: bool,
    /// What draws on a phone, unless its graphics chip can't be used.
    #[cfg(target_os = "android")]
    chip: Option<chip::Chip>,
    #[cfg(target_os = "android")]
    quads: Vec<crate::paint::Quad>,
    /// Whether the next beat was asked for, and how its clock differs from ours.
    #[cfg(target_os = "android")]
    beat: (bool, Option<f64>),
    /// When the last beat was, for measuring.
    #[cfg(target_os = "android")]
    beaten: f64,
    #[cfg(target_os = "android")]
    hint: Option<beat::Hint>,
    #[cfg(not(target_os = "android"))]
    reader: Option<accesskit_winit::Adapter>,
    #[cfg(not(target_os = "android"))]
    events: EventLoopProxy<Said<A::News>>,
}

impl<A: App> Shell<A> {
    fn now(&self) -> f64 {
        self.start.elapsed().as_secs_f64()
    }

    fn open(&mut self, events: &ActiveEventLoop) -> Result<(), Problem> {
        let (width, height) = self.setup.size;
        #[allow(unused_mut)]
        let mut wanted = Window::default_attributes()
            .with_title(&self.setup.title)
            .with_inner_size(LogicalSize::new(width, height))
            .with_min_inner_size(LogicalSize::new(self.setup.least.0, self.setup.least.1))
            // Shown once there is something in it.
            .with_visible(cfg!(target_os = "android"));
        if let Some((w, h, pixels)) = &self.setup.icon {
            wanted = wanted.with_window_icon(Icon::from_rgba(pixels.clone(), *w, *h).ok());
        }
        #[cfg(target_os = "linux")]
        {
            use winit::platform::{wayland::WindowAttributesExtWayland, x11::WindowAttributesExtX11};
            let id = &self.setup.id;
            wanted = WindowAttributesExtWayland::with_name(wanted, id, id);
            wanted = WindowAttributesExtX11::with_name(wanted, id, id);
        }
        let window = Rc::new(events.create_window(wanted)?);
        // Has to be there before the window is shown.
        #[cfg(not(target_os = "android"))]
        {
            let proxy = self.events.clone();
            self.reader = Some(accesskit_winit::Adapter::with_event_loop_proxy(events, &window, proxy));
        }
        if let Some(theme) = window.theme() {
            self.stage.hear((self.dark)(theme == Theme::Dark));
        }
        // Android tells the theme through the configuration, not the window.
        #[cfg(target_os = "android")]
        {
            use winit::platform::android::activity::ndk::configuration::UiModeNight;
            let night = self.setup.android.config().ui_mode_night() == UiModeNight::Yes;
            self.stage.hear((self.dark)(night));
        }
        #[cfg(not(target_os = "android"))]
        let surface = Surface::new(&self.context, window.clone())?;
        #[cfg(target_os = "android")]
        let surface = glass::Glass::new(self.setup.android.native_window().ok_or("There is no window")?);
        let size = window.inner_size();
        #[cfg(target_os = "android")]
        self.start_chip(size);
        self.window = Some(Shown { surface, window, size: PhysicalSize::new(0, 0) });
        self.fit(size);
        self.draw();
        if let Some(shown) = &self.window {
            shown.window.set_visible(true);
            shown.window.request_redraw();
        }
        #[cfg(target_os = "android")]
        if let Some(opened) = OPENED.get() {
            opened();
        }
        Ok(())
    }

    #[cfg(target_os = "android")]
    fn start_chip(&mut self, size: PhysicalSize<u32>) {
        let Some(window) = self.setup.android.native_window() else { return };
        let window = window.ptr().as_ptr().cast();
        let mut chip = match self.chip.take().map_or_else(chip::Chip::new, Ok) {
            Ok(chip) => chip,
            Err(problem) => return eprintln!("Drawing without the graphics chip: {problem}"),
        };
        match chip.open(Some(window), size.width as i32, size.height as i32) {
            Ok(()) => {
                self.chip = Some(chip);
                beat::fast(window);
            }
            Err(problem) => eprintln!("Drawing without the graphics chip: {problem}"),
        }
        self.quads.clear();
    }

    /// Draws a frame with the graphics chip. False when there is none.
    #[cfg(target_os = "android")]
    fn draw_with_chip(&mut self, now: f64) -> bool {
        let Some(chip) = &mut self.chip else { return false };
        let begun = Instant::now();
        let quads = self.stage.frame_on(now, chip);
        let planned = begun.elapsed();
        if quads != self.quads {
            let (width, height) = (self.stage.painter.width, self.stage.painter.height);
            if let Err(problem) = chip.show(&quads, width, height) {
                eprintln!("The window could not be drawn: {problem}");
            }
            self.quads = quads;
        }
        if let Some(hint) = &self.hint {
            hint.took(begun.elapsed());
        }
        if option_env!("DENLOMAIL_TIMES").is_some() {
            let (parts, time) = std::mem::take(&mut self.stage.painter.waited);
            eprintln!(
                "frame {} us, show {} us; describing {:.1} ms, {parts} parts in {:.1} ms",
                planned.as_micros(),
                (begun.elapsed() - planned).as_micros(),
                self.stage.times.0 * 1e3,
                time * 1e3,
            );
        }
        self.last = Some(Instant::now());
        self.after_frame();
        true
    }

    fn fit(&mut self, size: PhysicalSize<u32>) {
        let Some(shown) = &mut self.window else { return };
        let scale = shown.window.scale_factor() as f32;
        if size.width == 0 || size.height == 0 {
            return;
        }
        if shown.size != size {
            #[cfg(not(target_os = "android"))]
            let (Some(w), Some(h)) = (NonZeroU32::new(size.width), NonZeroU32::new(size.height)) else { return };
            #[cfg(target_os = "android")]
            let (w, h) = (size.width, size.height);
            if shown.surface.resize(w, h).is_err() {
                return;
            }
            shown.size = size;
            self.damage.clear();
        }
        self.stage.safe = self.safe.map(|px| px / scale);
        self.stage.resize(size.width as f32 / scale, size.height as f32 / scale, scale);
    }

    fn draw(&mut self) {
        self.draw_at(self.now());
    }

    fn draw_at(&mut self, now: f64) {
        if self.window.as_ref().is_none_or(|w| w.size.width == 0) {
            return;
        }
        #[cfg(target_os = "android")]
        if self.draw_with_chip(now) {
            return;
        }
        #[cfg(target_os = "android")]
        let begun = Instant::now();
        let changed = self.stage.frame(now);
        self.last = Some(Instant::now());
        self.after_frame();
        // A new window of Android has to be filled even when nothing changed.
        #[cfg(target_os = "android")]
        let unfilled = self.window.as_ref().is_some_and(|w| w.surface.is_new());
        #[cfg(not(target_os = "android"))]
        let unfilled = false;
        if changed.is_empty() && !unfilled {
            return;
        }
        #[cfg(target_os = "android")]
        let drawn = Instant::now();
        self.damage.insert(0, changed);
        self.damage.truncate(4);
        if let Err(problem) = self.show() {
            eprintln!("The window could not be drawn: {problem}");
        }
        // For measuring on a phone; only in builds made with this set.
        #[cfg(target_os = "android")]
        if option_env!("DENLOMAIL_TIMES").is_some() {
            let part: i32 = self.damage[0].iter().map(|a| a.width() * a.height()).sum();
            eprintln!("frame {} us, show {} us, {part} px", (drawn - begun).as_micros(), drawn.elapsed().as_micros());
        }
    }

    /// Copies what is new to the screen.
    #[cfg(target_os = "android")]
    fn show(&mut self) -> Result<(), Problem> {
        let Some(shown) = &mut self.window else { return Ok(()) };
        let painter = &self.stage.painter;
        shown.surface.show(&painter.pixels, painter.width, painter.height, &self.damage[0])
    }

    /// Copies what is new to the screen.
    #[cfg(not(target_os = "android"))]
    fn show(&mut self) -> Result<(), Problem> {
        let Some(shown) = &mut self.window else { return Ok(()) };
        let painter = &self.stage.painter;
        let (width, height) = (painter.width as usize, painter.height as usize);
        let mut buffer = shown.surface.buffer_mut()?;
        if buffer.len() != width * height {
            return Ok(());
        }
        // The system hands out buffers that may be some frames old.
        let age = buffer.age() as usize;
        let whole = [Box2::new(0, 0, painter.width, painter.height)];
        let old: Vec<Box2> = if age == 0 || age > self.damage.len() {
            whole.to_vec()
        } else {
            self.damage[..age].iter().flatten().copied().collect()
        };
        for area in &old {
            let (l, r) = (area.l as usize, area.r as usize);
            for y in area.t as usize..area.b as usize {
                let from = &painter.pixels[(y * width + l) * 4..(y * width + r) * 4];
                let to = &mut buffer[y * width + l..y * width + r];
                for (from, to) in from.as_chunks::<4>().0.iter().zip(to) {
                    *to = u32::from(from[0]) << 16 | u32::from(from[1]) << 8 | u32::from(from[2]);
                }
            }
        }
        shown.window.pre_present_notify();
        let rects: Vec<softbuffer::Rect> = old
            .iter()
            .filter_map(|a| {
                Some(softbuffer::Rect {
                    x: a.l as u32,
                    y: a.t as u32,
                    width: NonZeroU32::new(a.width() as u32)?,
                    height: NonZeroU32::new(a.height() as u32)?,
                })
            })
            .collect();
        buffer.present_with_damage(&rects)?;
        Ok(())
    }

    /// Tells the system what the new frame means for it.
    fn after_frame(&mut self) {
        #[cfg(not(target_os = "android"))]
        if let Some(reader) = &mut self.reader {
            let (stage, title) = (&self.stage, &self.setup.title);
            reader.update_if_active(|| spoken::tree(title, stage.named(), stage.memory.focus, stage.scale));
        }
        let Some(shown) = &self.window else { return };
        let pointer = self.stage.pointer();
        if pointer != self.pointer {
            self.pointer = pointer;
            shown.window.set_cursor(match pointer {
                Pointer::Arrow => CursorIcon::Default,
                Pointer::Hand => CursorIcon::Pointer,
                Pointer::Text => CursorIcon::Text,
                Pointer::Sideways => CursorIcon::ColResize,
            });
        }
        if self.setup.touch {
            return;
        }
        let typing = self.stage.is_typing();
        if typing != self.typing {
            self.typing = typing;
            shown.window.set_ime_allowed(typing);
        }
        if let Some([x, y, w, h]) = self.stage.caret() {
            let scale = f64::from(self.stage.scale);
            let place = PhysicalPosition::new(f64::from(x) * scale, f64::from(y) * scale);
            shown.window.set_ime_cursor_area(place, PhysicalSize::new(f64::from(w) * scale, f64::from(h) * scale));
        }
    }

    /// The time between two frames.
    fn pace(&self) -> Duration {
        let rate = self.window.as_ref().and_then(|w| w.window.current_monitor()?.refresh_rate_millihertz());
        Duration::from_secs_f64(1000.0 / f64::from(rate.unwrap_or(60_000).clamp(30_000, 120_000)))
    }

    fn logical(&self, place: PhysicalPosition<f64>) -> (f32, f32) {
        let scale = f64::from(self.stage.scale);
        ((place.x / scale) as f32, (place.y / scale) as f32)
    }
}

impl<A: App> ApplicationHandler<Said<A::News>> for Shell<A> {
    fn resumed(&mut self, events: &ActiveEventLoop) {
        if self.window.is_none()
            && let Err(problem) = self.open(events)
        {
            eprintln!("The window could not be opened: {problem}");
            events.exit();
        }
        self.stage.away(false);
    }

    fn suspended(&mut self, _events: &ActiveEventLoop) {
        self.stage.away(true);
        // Android takes the window away while another app is in front.
        #[cfg(target_os = "android")]
        if let Some(chip) = &mut self.chip {
            chip.close();
        }
        self.window = None;
        self.damage.clear();
    }

    fn new_events(&mut self, _events: &ActiveEventLoop, cause: StartCause) {
        if let StartCause::ResumeTimeReached { .. } = cause
            && let Some(shown) = &self.window
        {
            shown.window.request_redraw();
        }
    }

    fn user_event(&mut self, _events: &ActiveEventLoop, said: Said<A::News>) {
        match said {
            Said::News(news) => {
                let begun = Instant::now();
                self.stage.hear(news);
                if option_env!("DENLOMAIL_TIMES").is_some() && begun.elapsed() > Duration::from_millis(3) {
                    eprintln!("news took {} us", begun.elapsed().as_micros());
                }
            }
            Said::Typed { field, text, start, end, part } => self.stage.keyboard_says(field, &text, start, end, part),
            Said::Pressed(key) => {
                let now = self.now();
                self.stage.key(&key, Mods::default(), None, now);
            }
            Said::Safe(safe) => {
                self.safe = safe;
                if let Some(size) = self.window.as_ref().map(|w| w.size) {
                    self.fit(size);
                }
                self.stage.touch_up();
            }
            Said::Dark(dark) => self.stage.hear((self.dark)(dark)),
            Said::Chosen(id) => self.stage.click(id),
            Said::Read => self.stage.touch_up(),
            #[cfg(target_os = "android")]
            Said::Beat(time) => {
                // The next one is asked for before the work begins, so it comes on
                // time however long that takes.
                self.beat.0 = self.stage.next() == Next::Now;
                if self.beat.0 {
                    beat::want();
                }
                if option_env!("DENLOMAIL_TIMES").is_some() {
                    let missed = ((time - self.beaten) * 120.0).round() - 1.0;
                    if (1.0..12.0).contains(&missed) {
                        eprintln!("missed {missed}");
                    }
                    self.beaten = time;
                }
                let ours = self.now();
                // Both clocks run alike, so the difference is learned once.
                let differ = self.beat.1.map_or(ours - time, |d| d.min(ours - time));
                self.beat.1 = Some(differ);
                if self.stage.next() == Next::Now {
                    self.draw_at(time + differ);
                }
            }
            #[cfg(not(target_os = "android"))]
            Said::Beat(_) => {}
            Said::Nothing => {}
            Said::Close => {
                self.stage.away(true);
                self.stage.closed = true;
            }
        }
    }

    fn about_to_wait(&mut self, events: &ActiveEventLoop) {
        if self.stage.closed {
            return events.exit();
        }
        if self.window.is_none() {
            return events.set_control_flow(ControlFlow::Wait);
        }
        // On a phone each frame begins with the screen's own rhythm. Only the
        // first one after a rest doesn't wait for it.
        #[cfg(target_os = "android")]
        if self.chip.is_some() && self.stage.next() == Next::Now {
            if self.last.is_none_or(|last| last.elapsed() > Duration::from_millis(40)) {
                let now = self.now();
                self.draw_at(now);
            }
            if self.stage.next() == Next::Now && !std::mem::replace(&mut self.beat.0, true) {
                beat::want();
            }
            return events.set_control_flow(ControlFlow::Wait);
        }
        let Some(shown) = &self.window else { return };
        let earliest = self.last.map_or_else(Instant::now, |last| last + self.pace());
        match self.stage.next() {
            Next::Now if earliest <= Instant::now() => {
                shown.window.request_redraw();
                events.set_control_flow(ControlFlow::Wait);
            }
            Next::Now => events.set_control_flow(ControlFlow::WaitUntil(earliest)),
            Next::At(at) => {
                let at = self.start + Duration::from_secs_f64(at.clamp(0.0, 1e9));
                events.set_control_flow(ControlFlow::WaitUntil(at.max(earliest)));
            }
            Next::Never => events.set_control_flow(ControlFlow::Wait),
        }
    }

    fn window_event(&mut self, events: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        let now = self.now();
        #[cfg(not(target_os = "android"))]
        if let (Some(reader), Some(shown)) = (&mut self.reader, &self.window) {
            reader.process_event(&shown.window, &event);
        }
        match event {
            WindowEvent::CloseRequested => {
                self.stage.key(&Key::F(99), Mods::default(), None, now);
                events.exit();
            }
            WindowEvent::RedrawRequested => {
                self.draw();
            }
            WindowEvent::Resized(size) => {
                self.fit(size);
                self.draw();
            }
            WindowEvent::ScaleFactorChanged { .. } => {
                if let Some(size) = self.window.as_ref().map(|w| w.window.inner_size()) {
                    self.fit(size);
                }
            }
            WindowEvent::ThemeChanged(theme) => self.stage.hear((self.dark)(theme == Theme::Dark)),
            WindowEvent::Occluded(away) => self.stage.away(away),
            WindowEvent::DroppedFile(path) => self.stage.dropped(vec![path]),
            WindowEvent::CursorMoved { position, .. } => {
                self.at = self.logical(position);
                self.stage.mouse_moved(self.at.0, self.at.1);
            }
            WindowEvent::CursorLeft { .. } => self.stage.mouse_left(),
            WindowEvent::MouseInput { state, button, .. } => match (button, state) {
                (MouseButton::Left, ElementState::Pressed) => self.stage.mouse_down(self.at.0, self.at.1, now),
                (MouseButton::Left, ElementState::Released) => self.stage.mouse_up(self.at.0, self.at.1, now),
                (MouseButton::Right, ElementState::Pressed) => self.stage.mouse_menu(self.at.0, self.at.1),
                (MouseButton::Back, ElementState::Pressed) => self.stage.key(&Key::Back, Mods::default(), None, now),
                _ => {}
            },
            WindowEvent::MouseWheel { delta, .. } => match delta {
                MouseScrollDelta::LineDelta(x, y) => self.stage.wheel(x * 72.0, y * 72.0, false, now),
                MouseScrollDelta::PixelDelta(by) => {
                    let (x, y) = self.logical(by);
                    self.stage.wheel(x, y, true, now);
                }
            },
            WindowEvent::Touch(touch) => {
                let (x, y) = self.logical(touch.location);
                match touch.phase {
                    TouchPhase::Started if self.finger.is_none() => {
                        self.finger = Some(touch.id);
                        self.stage.finger_down(x, y, now);
                    }
                    _ if self.finger != Some(touch.id) => {}
                    TouchPhase::Moved => self.stage.finger_moved(x, y, now),
                    TouchPhase::Ended => {
                        self.finger = None;
                        self.stage.finger_up(x, y, now);
                    }
                    _ => {
                        self.finger = None;
                        self.stage.finger_lost();
                    }
                }
            }
            WindowEvent::ModifiersChanged(mods) => {
                let state = mods.state();
                let ctrl = if cfg!(target_vendor = "apple") { state.super_key() } else { state.control_key() };
                self.stage.mods = Mods { ctrl, shift: state.shift_key(), alt: state.alt_key() };
            }
            WindowEvent::KeyboardInput { event, is_synthetic: false, .. } if event.state == ElementState::Pressed => {
                if self.composing {
                    return;
                }
                // Some keyboards name a key strangely and still say its letter.
                let letter = || event.text.as_ref().filter(|t| !t.chars().any(char::is_control));
                if let Some(key) = key_of(&event.logical_key).or_else(|| letter().map(|t| Key::Char(t.to_lowercase())))
                {
                    let mods = self.stage.mods;
                    self.stage.key(&key, mods, event.text.as_deref(), now);
                }
            }
            WindowEvent::Ime(ime) => match ime {
                Ime::Preedit(text, cursor) => {
                    self.composing = !text.is_empty();
                    self.stage.composing(&text, cursor);
                }
                Ime::Commit(text) => {
                    self.composing = false;
                    self.stage.typed(&text, now);
                }
                Ime::Enabled => {}
                Ime::Disabled => self.composing = false,
            },
            _ => {}
        }
    }
}

fn key_of(key: &WinitKey) -> Option<Key> {
    Some(match key {
        WinitKey::Character(text) => Key::Char(text.to_lowercase()),
        WinitKey::Named(named) => match named {
            NamedKey::Enter => Key::Enter,
            NamedKey::Tab => Key::Tab,
            NamedKey::Space => Key::Char(" ".into()),
            NamedKey::Escape => Key::Escape,
            NamedKey::Backspace => Key::Backspace,
            NamedKey::Delete => Key::Delete,
            NamedKey::ArrowLeft => Key::Left,
            NamedKey::ArrowRight => Key::Right,
            NamedKey::ArrowUp => Key::Up,
            NamedKey::ArrowDown => Key::Down,
            NamedKey::Home => Key::Home,
            NamedKey::End => Key::End,
            NamedKey::PageUp => Key::PageUp,
            NamedKey::PageDown => Key::PageDown,
            NamedKey::GoBack | NamedKey::BrowserBack => Key::Back,
            NamedKey::F5 => Key::F(5),
            _ => return None,
        },
        _ => return None,
    })
}

/// The clipboard and the browser of a desktop.
#[cfg(not(target_os = "android"))]
pub struct Desktop {
    clipboard: Option<arboard::Clipboard>,
    /// Opens an address or a file with the program the person chose for it.
    pub open: fn(&str) -> bool,
}

#[cfg(not(target_os = "android"))]
impl Default for Desktop {
    fn default() -> Self {
        Desktop { clipboard: arboard::Clipboard::new().ok(), open: browse }
    }
}

#[cfg(not(target_os = "android"))]
impl Host for Desktop {
    fn copy(&mut self, clip: &denlomail_pen::Clip) {
        if let Some(clipboard) = &mut self.clipboard {
            let _ = match &clip.html {
                Some(html) => clipboard.set_html(html, Some(&clip.text)),
                None => clipboard.set_text(&clip.text),
            };
        }
    }

    fn paste(&mut self) -> Option<denlomail_pen::Clip> {
        let clipboard = self.clipboard.as_mut()?;
        let html = clipboard.get().html().ok().filter(|h| !h.is_empty());
        let text = clipboard.get_text().unwrap_or_default();
        (!text.is_empty() || html.is_some()).then_some(denlomail_pen::Clip { text, html })
    }

    fn browse(&mut self, address: &str) -> bool {
        (self.open)(address)
    }
}

/// Opens an address or a file with the program the person chose for it.
#[cfg(all(unix, not(target_os = "android")))]
pub fn browse(address: &str) -> bool {
    use std::process::{Command, Stdio};
    let opener = if cfg!(target_os = "macos") { "open" } else { "xdg-open" };
    let started =
        Command::new(opener).arg(address).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn();
    match started {
        Ok(mut child) => {
            // Someone has to wait for it, or it stays as a dead entry.
            std::thread::spawn(move || child.wait());
            true
        }
        Err(_) => false,
    }
}

#[cfg(windows)]
pub fn browse(address: &str) -> bool {
    let wide: Vec<u16> = address.encode_utf16().chain([0]).collect();
    let open: Vec<u16> = "open".encode_utf16().chain([0]).collect();
    // SAFETY: both texts end with a zero and live until the call is over.
    let result = unsafe {
        windows_sys::Win32::UI::Shell::ShellExecuteW(
            std::ptr::null_mut(),
            open.as_ptr(),
            wide.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL,
        )
    };
    result as usize > 32
}
