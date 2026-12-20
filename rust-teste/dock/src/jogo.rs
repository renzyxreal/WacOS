#![allow(dead_code)]

use comum::windows::Win32::Foundation::HWND;

pub fn fullscreen_window_to_activate<I: Iterator<Item = HWND>>(_it: I) -> Option<HWND> { None }
pub fn minimizar_para(_h: HWND) {}
