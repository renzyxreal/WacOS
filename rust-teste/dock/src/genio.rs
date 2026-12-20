//! Minimize/restore animation stubs: the Dock uses the plain Windows restore path.
#![allow(dead_code)]

use comum::windows::Win32::Foundation::{HWND, RECT};

pub fn busy(_h: HWND) -> bool { false }
pub fn compositor_running() -> bool { false }
pub fn phase(_h: HWND) -> i32 { 0 }
pub fn restore(_h: HWND, _to: RECT) -> bool { false }
pub fn restore_auto(_h: HWND) -> bool { false }
pub fn vigia() {}
pub fn on_min_rect(_h: HWND, _r: &mut RECT) -> bool { false }
