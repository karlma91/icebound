#[cfg(target_os = "linux")]
use std::ptr;

#[cfg(target_os = "linux")]
use macroquad::window::{screen_height, screen_width};
#[cfg(target_os = "linux")]
use x11_dl::xlib::{Display, Xlib};

#[cfg(target_os = "linux")]
pub struct MouseCapture(Option<(Xlib, *mut Display)>);

#[cfg(target_os = "linux")]
impl MouseCapture {
    pub fn new() -> Self {
        Self(Xlib::open().ok().and_then(|xlib| {
            let display = unsafe { (xlib.XOpenDisplay)(ptr::null()) };
            (!display.is_null()).then_some((xlib, display))
        }))
    }

    pub fn recenter(&mut self) {
        if let Some(window) = self.focus_window() {
            self.warp_to_center(window);
        }
    }

    pub fn poll_pixel_motion(&mut self) -> Option<(i32, i32)> {
        let window = self.focus_window()?;
        let (xlib, display) = self.0.as_ref()?;
        let (mut root, mut child, mut root_x, mut root_y) = (0, 0, 0, 0);
        let (mut x, mut y, mut mask) = (0, 0, 0);
        let same_screen = unsafe {
            (xlib.XQueryPointer)(
                *display,
                window,
                &mut root,
                &mut child,
                &mut root_x,
                &mut root_y,
                &mut x,
                &mut y,
                &mut mask,
            )
        };
        self.warp_to_center(window);
        let (center_x, center_y) = window_center();
        Some(if same_screen == 0 {
            (0, 0)
        } else {
            (x - center_x, y - center_y)
        })
    }

    fn focus_window(&self) -> Option<u64> {
        let (xlib, display) = self.0.as_ref()?;
        let (mut window, mut revert) = (0, 0);
        let focused = unsafe { (xlib.XGetInputFocus)(*display, &mut window, &mut revert) } != 0;
        (focused && window > 1).then_some(window)
    }

    fn warp_to_center(&self, window: u64) {
        let Some((xlib, display)) = &self.0 else {
            return;
        };
        let (x, y) = window_center();
        unsafe {
            (xlib.XWarpPointer)(*display, 0, window, 0, 0, 0, 0, x, y);
            (xlib.XFlush)(*display);
        }
    }
}

#[cfg(target_os = "linux")]
fn window_center() -> (i32, i32) {
    (
        (screen_width() * 0.5) as i32,
        (screen_height() * 0.5) as i32,
    )
}

#[cfg(target_os = "linux")]
impl Drop for MouseCapture {
    fn drop(&mut self) {
        if let Some((xlib, display)) = &self.0 {
            unsafe { (xlib.XCloseDisplay)(*display) };
        }
    }
}

#[cfg(not(target_os = "linux"))]
pub struct MouseCapture;

#[cfg(not(target_os = "linux"))]
impl MouseCapture {
    pub fn new() -> Self {
        Self
    }

    pub fn recenter(&mut self) {}

    pub fn poll_pixel_motion(&mut self) -> Option<(i32, i32)> {
        None
    }
}
