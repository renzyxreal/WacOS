#![allow(dead_code)]

use comum::windows::Win32::Foundation::HWND;

pub fn owns(_h: HWND) -> bool { false }
