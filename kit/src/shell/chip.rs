//! Puts finished parts on the screen with the graphics chip. They are handed
//! over once and then only moved, faded or shaded, which costs next to nothing.
//! Needs no more than what every phone since 2010 can do (OpenGL ES 2).

use super::Problem;
use crate::paint::{Quad, Tiles};
use std::collections::HashMap;
use std::ffi::{CStr, c_char, c_void};
use std::ptr::{null, null_mut};

/// How many screens full of parts are kept, so that going back finds them ready.
const SCREENS: usize = 4;

type Handle = *mut c_void;

#[link(name = "EGL")]
unsafe extern "C" {
    fn eglGetDisplay(native: Handle) -> Handle;
    fn eglInitialize(display: Handle, major: *mut i32, minor: *mut i32) -> u32;
    fn eglChooseConfig(display: Handle, wanted: *const i32, configs: *mut Handle, size: i32, count: *mut i32) -> u32;
    fn eglGetConfigAttrib(display: Handle, config: Handle, name: i32, value: *mut i32) -> u32;
    fn eglCreateContext(display: Handle, config: Handle, share: Handle, wanted: *const i32) -> Handle;
    fn eglCreateWindowSurface(display: Handle, config: Handle, window: Handle, wanted: *const i32) -> Handle;
    fn eglCreatePbufferSurface(display: Handle, config: Handle, wanted: *const i32) -> Handle;
    fn eglMakeCurrent(display: Handle, draw: Handle, read: Handle, context: Handle) -> u32;
    fn eglSwapBuffers(display: Handle, surface: Handle) -> u32;
    fn eglDestroySurface(display: Handle, surface: Handle) -> u32;
    fn eglGetError() -> i32;
}

#[link(name = "GLESv2")]
unsafe extern "C" {
    fn glCreateShader(kind: u32) -> u32;
    fn glShaderSource(shader: u32, count: i32, text: *const *const c_char, lengths: *const i32);
    fn glCompileShader(shader: u32);
    fn glGetShaderiv(shader: u32, name: u32, value: *mut i32);
    fn glCreateProgram() -> u32;
    fn glAttachShader(program: u32, shader: u32);
    fn glBindAttribLocation(program: u32, index: u32, name: *const c_char);
    fn glLinkProgram(program: u32);
    fn glGetProgramiv(program: u32, name: u32, value: *mut i32);
    fn glUseProgram(program: u32);
    fn glGetUniformLocation(program: u32, name: *const c_char) -> i32;
    fn glUniform1i(place: i32, v: i32);
    fn glUniform2f(place: i32, x: f32, y: f32);
    fn glGenTextures(count: i32, textures: *mut u32);
    fn glDeleteTextures(count: i32, textures: *const u32);
    fn glBindTexture(target: u32, texture: u32);
    fn glTexParameteri(target: u32, name: u32, value: i32);
    fn glTexImage2D(
        target: u32,
        level: i32,
        inside: i32,
        width: i32,
        height: i32,
        border: i32,
        format: u32,
        kind: u32,
        pixels: *const c_void,
    );
    fn glTexSubImage2D(
        target: u32,
        level: i32,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        format: u32,
        kind: u32,
        pixels: *const c_void,
    );
    fn glVertexAttribPointer(index: u32, size: i32, kind: u32, normal: u8, stride: i32, from: *const c_void);
    fn glEnableVertexAttribArray(index: u32);
    fn glDrawArrays(mode: u32, first: i32, count: i32);
    fn glEnable(what: u32);
    fn glDisable(what: u32);
    fn glBlendFunc(from: u32, to: u32);
    fn glViewport(x: i32, y: i32, width: i32, height: i32);
    fn glFlush();
    fn glFinish();
}

const TEXTURE: u32 = 0x0DE1;
const RGBA: u32 = 0x1908;
const BYTES: u32 = 0x1401;
const FLOATS: u32 = 0x1406;
const BLEND: u32 = 0x0BE2;

const PLACES: &CStr = c"attribute vec4 at; attribute vec2 tone; uniform vec2 screen; varying vec2 on; varying vec2 mix_;
void main() { on = at.zw; mix_ = tone; gl_Position = vec4(at.x / screen.x * 2.0 - 1.0, 1.0 - at.y / screen.y * 2.0, 0.0, 1.0); }";
const COLOURS: &CStr =
    c"precision mediump float; precision highp int; uniform sampler2D part; varying highp vec2 on; varying vec2 mix_;
void main() { vec4 c = texture2D(part, on); gl_FragColor = vec4(c.rgb * mix_.y, c.a) * mix_.x; }";

struct Part {
    texture: u32,
    width: i32,
    height: i32,
    used: u64,
}

pub(super) struct Chip {
    display: Handle,
    config: Handle,
    context: Handle,
    surface: Handle,
    screen: i32,
    parts: HashMap<u64, Part>,
    bytes: usize,
    room: usize,
    turn: u64,
}

fn problem(what: &str) -> Problem {
    // SAFETY: only asks for a number.
    format!("{what} ({:#x})", unsafe { eglGetError() }).into()
}

impl Chip {
    pub fn new() -> Result<Self, Problem> {
        // SAFETY: plain calls in the order the standard asks for; every text and
        // list ends as it has to and outlives its call.
        unsafe {
            let display = eglGetDisplay(null_mut());
            if display.is_null() || eglInitialize(display, null_mut(), null_mut()) == 0 {
                return Err(problem("the graphics chip can't be reached"));
            }
            // Window and pbuffer, for OpenGL ES 2, eight bits for each colour.
            let wanted = [0x3033, 0x0005, 0x3040, 0x0004, 0x3024, 8, 0x3023, 8, 0x3022, 8, 0x3038];
            let mut configs = [null_mut(); 32];
            let mut count = 0;
            eglChooseConfig(display, wanted.as_ptr(), configs.as_mut_ptr(), 32, &mut count);
            // One without room for depth and opacity, which nobody needs here.
            let cost = |config: &Handle| {
                [0x3021, 0x3025, 0x3026, 0x3031]
                    .iter()
                    .map(|name| {
                        let mut value = 0;
                        eglGetConfigAttrib(display, *config, *name, &mut value);
                        value
                    })
                    .sum::<i32>()
            };
            let config = *configs[..count.clamp(0, 32) as usize]
                .iter()
                .min_by_key(|c| cost(c))
                .ok_or_else(|| problem("the graphics chip offers no fitting window"))?;
            let context = eglCreateContext(display, config, null_mut(), [0x3098, 2, 0x3038].as_ptr());
            if context.is_null() {
                return Err(problem("the graphics chip can't be used"));
            }
            Ok(Chip {
                display,
                config,
                context,
                surface: null_mut(),
                screen: 0,
                parts: HashMap::new(),
                bytes: 0,
                room: 0,
                turn: 0,
            })
        }
    }

    /// Draws into this window from now on, or into nothing, for measuring.
    pub fn open(&mut self, window: Option<Handle>, width: i32, height: i32) -> Result<(), Problem> {
        self.close();
        self.room = (width.max(1) * height.max(1) * 4) as usize * SCREENS;
        // SAFETY: the window belongs to the system and lives until `close`.
        unsafe {
            self.surface = match window {
                Some(window) => eglCreateWindowSurface(self.display, self.config, window, null()),
                None => {
                    eglCreatePbufferSurface(self.display, self.config, [0x3057, width, 0x3056, height, 0x3038].as_ptr())
                }
            };
            if self.surface.is_null() || eglMakeCurrent(self.display, self.surface, self.surface, self.context) == 0 {
                return Err(problem("the graphics chip can't draw into the window"));
            }
        }
        if self.screen == 0 { self.prepare() } else { Ok(()) }
    }

    pub fn close(&mut self) {
        if !self.surface.is_null() {
            // SAFETY: made by `open`, and not used after this.
            unsafe {
                eglMakeCurrent(self.display, null_mut(), null_mut(), null_mut());
                eglDestroySurface(self.display, self.surface);
            }
            self.surface = null_mut();
        }
    }

    fn prepare(&mut self) -> Result<(), Problem> {
        // SAFETY: the context is current; the texts end with a zero.
        unsafe {
            let program = glCreateProgram();
            for (kind, text) in [(0x8B31, PLACES), (0x8B30, COLOURS)] {
                let shader = glCreateShader(kind);
                glShaderSource(shader, 1, &text.as_ptr(), null());
                glCompileShader(shader);
                let mut fine = 0;
                glGetShaderiv(shader, 0x8B81, &mut fine);
                if fine == 0 {
                    return Err(problem("the graphics chip refuses its program"));
                }
                glAttachShader(program, shader);
            }
            glBindAttribLocation(program, 0, c"at".as_ptr());
            glBindAttribLocation(program, 1, c"tone".as_ptr());
            glLinkProgram(program);
            let mut fine = 0;
            glGetProgramiv(program, 0x8B82, &mut fine);
            if fine == 0 {
                return Err(problem("the graphics chip can't build its program"));
            }
            glUseProgram(program);
            self.screen = glGetUniformLocation(program, c"screen".as_ptr());
            glUniform1i(glGetUniformLocation(program, c"part".as_ptr()), 0);
            glEnableVertexAttribArray(0);
            glEnableVertexAttribArray(1);
            // Colours come with their opacity multiplied in.
            glBlendFunc(1, 0x0303);
        }
        // Zero is a possible place, but it also says "not yet".
        self.screen = self.screen.max(0) | 1 << 30;
        Ok(())
    }

    /// Puts the parts where they belong and shows the result.
    pub fn show(&mut self, quads: &[Quad], width: i32, height: i32) -> Result<(), Problem> {
        // SAFETY: the context is current, the corners live until they are drawn.
        unsafe {
            glViewport(0, 0, width, height);
            glUniform2f(self.screen & !(1 << 30), width as f32, height as f32);
            let mut mixes = true;
            glEnable(BLEND);
            for quad in quads {
                let Some(part) = self.parts.get(&quad.print) else { continue };
                if quad.solid == mixes {
                    mixes = !quad.solid;
                    if mixes { glEnable(BLEND) } else { glDisable(BLEND) }
                }
                let (w, h) = (quad.width as f32, quad.height as f32);
                let (l, t) = (quad.x as f32, quad.y as f32);
                let (r, b) = (l + quad.from.width() as f32, t + quad.from.height() as f32);
                let (u0, v0) = (quad.from.l as f32 / w, quad.from.t as f32 / h);
                let (u1, v1) = (quad.from.r as f32 / w, quad.from.b as f32 / h);
                let (a, s) = (quad.alpha, 1.0 - quad.shade);
                let corners: [f32; 24] =
                    [l, t, u0, v0, a, s, r, t, u1, v0, a, s, l, b, u0, v1, a, s, r, b, u1, v1, a, s];
                glBindTexture(TEXTURE, part.texture);
                glVertexAttribPointer(0, 4, FLOATS, 0, 24, corners.as_ptr().cast());
                glVertexAttribPointer(1, 2, FLOATS, 0, 24, corners.as_ptr().add(4).cast());
                glDrawArrays(5, 0, 4);
            }
            if eglSwapBuffers(self.display, self.surface) == 0 {
                return Err(problem("the graphics chip lost the window"));
            }
        }
        self.turn += 1;
        Ok(())
    }

    /// Waits until everything is done, for measuring.
    pub fn finish(&self) {
        // SAFETY: a plain call.
        unsafe { glFinish() }
    }

    /// The least used part that isn't on the screen, to be written over.
    fn oldest(&self) -> Option<u64> {
        let turn = self.turn;
        self.parts.iter().filter(|(_, p)| p.used + 1 < turn).min_by_key(|(_, p)| p.used).map(|(print, _)| *print)
    }
}

impl Tiles for Chip {
    fn has(&mut self, print: u64) -> bool {
        let turn = self.turn;
        self.parts.get_mut(&print).is_some_and(|part| {
            part.used = turn;
            true
        })
    }

    fn put(&mut self, print: u64, width: i32, height: i32, pixels: &[u8]) {
        let size = (width * height * 4) as usize;
        if width <= 0 || height <= 0 || pixels.len() < size {
            return;
        }
        // Written over an old part when there are enough of them.
        let mut reuse = None;
        while self.bytes + size > self.room {
            let Some(old) = self.oldest().and_then(|print| self.parts.remove(&print)) else { break };
            self.bytes -= (old.width * old.height * 4) as usize;
            if (old.width, old.height) == (width, height) && reuse.is_none() {
                reuse = Some(old.texture);
            } else {
                // SAFETY: made below and used nowhere else.
                unsafe { glDeleteTextures(1, &old.texture) };
            }
        }
        let data = pixels.as_ptr().cast();
        // SAFETY: the context is current and `pixels` holds as much as is said.
        let texture = unsafe {
            match reuse {
                Some(texture) => {
                    glBindTexture(TEXTURE, texture);
                    glTexSubImage2D(TEXTURE, 0, 0, 0, width, height, RGBA, BYTES, data);
                    texture
                }
                None => {
                    let mut texture = 0;
                    glGenTextures(1, &mut texture);
                    glBindTexture(TEXTURE, texture);
                    // Points, not mixtures of them; and nothing beyond the edge.
                    for (name, value) in [(0x2801, 0x2600), (0x2800, 0x2600), (0x2802, 0x812F), (0x2803, 0x812F)] {
                        glTexParameteri(TEXTURE, name, value);
                    }
                    glTexImage2D(TEXTURE, 0, RGBA as i32, width, height, 0, RGBA, BYTES, data);
                    texture
                }
            }
        };
        self.bytes += size;
        self.parts.insert(print, Part { texture, width, height, used: self.turn });
    }
}

impl Drop for Chip {
    fn drop(&mut self) {
        self.close();
        // SAFETY: a plain call; the process ends or starts over after this.
        unsafe { glFlush() };
    }
}

/// Draws an app with the chip but without a window, to measure it.
pub struct Unseen(Chip, i32, i32);

impl Unseen {
    pub fn new(width: i32, height: i32) -> Result<Self, Problem> {
        let mut chip = Chip::new()?;
        chip.open(None, width, height)?;
        Ok(Unseen(chip, width, height))
    }

    pub fn frame<A: crate::stage::App>(&mut self, stage: &mut crate::stage::Stage<A>, now: f64) {
        let quads = stage.frame_on(now, &mut self.0);
        let _ = self.0.show(&quads, self.1, self.2);
        self.0.finish();
    }
}
