//! Puts our pixels straight into Android's window buffer. They have the same
//! order of colours, and the system keeps what is outside the changed part, so
//! only the changed rows are copied, once.

use super::Problem;
use crate::paint::Box2;
use winit::platform::android::activity::ndk::hardware_buffer_format::HardwareBufferFormat;
use winit::platform::android::activity::ndk::native_window::NativeWindow;
use winit::platform::android::activity::ndk_sys::ARect;

pub(super) struct Glass {
    window: NativeWindow,
    /// Nothing has been put into it at this size yet.
    new: bool,
}

impl Glass {
    pub fn new(window: NativeWindow) -> Self {
        Glass { window, new: true }
    }

    pub fn is_new(&self) -> bool {
        self.new
    }

    pub fn resize(&mut self, width: u32, height: u32) -> Result<(), Problem> {
        let format = Some(HardwareBufferFormat::R8G8B8X8_UNORM);
        self.window.set_buffers_geometry(i32::try_from(width)?, i32::try_from(height)?, format)?;
        self.new = true;
        Ok(())
    }

    /// Shows `pixels`, of which only the parts in `changed` differ from before.
    pub fn show(&mut self, pixels: &[u8], width: i32, height: i32, changed: &[Box2]) -> Result<(), Problem> {
        let mut dirty = ARect { left: width, top: height, right: 0, bottom: 0 };
        for area in changed {
            dirty.left = dirty.left.min(area.l);
            dirty.top = dirty.top.min(area.t);
            dirty.right = dirty.right.max(area.r);
            dirty.bottom = dirty.bottom.max(area.b);
        }
        if self.new {
            dirty = ARect { left: 0, top: 0, right: width, bottom: height };
        }
        // The system widens `dirty` to all that has to be written this time.
        let mut buffer = self.window.lock(Some(&mut dirty))?;
        let format = buffer.format();
        if !matches!(format, HardwareBufferFormat::R8G8B8X8_UNORM | HardwareBufferFormat::R8G8B8A8_UNORM) {
            return Err("The window has another kind of pixels".into());
        }
        let wide = width.min(i32::try_from(buffer.width())?);
        let high = height.min(i32::try_from(buffer.height())?);
        let (left, right) = (dirty.left.clamp(0, wide) as usize, dirty.right.clamp(0, wide) as usize);
        let (top, bottom) = (dirty.top.clamp(0, high) as usize, dirty.bottom.clamp(0, high) as usize);
        let (stride, width) = (buffer.stride(), width as usize);
        if right <= left || pixels.len() < width * height as usize * 4 {
            return Ok(());
        }
        let into = buffer.bits().cast::<u8>();
        for y in top..bottom {
            let from = &pixels[(y * width + left) * 4..(y * width + right) * 4];
            // SAFETY: the buffer has `height` lines of `stride` pixels, and the
            // row and columns were cut to its size above.
            unsafe {
                std::ptr::copy_nonoverlapping(from.as_ptr(), into.add((y * stride + left) * 4), from.len());
            }
        }
        self.new = false;
        Ok(())
    }
}
