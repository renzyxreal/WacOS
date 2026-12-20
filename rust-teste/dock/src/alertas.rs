//! Simple confirmation dialog used for Empty Trash.
#![allow(dead_code)]

use comum::windows::core::{w, PCWSTR};
use comum::windows::Win32::Foundation::*;
use comum::windows::Win32::UI::WindowsAndMessaging::*;

pub fn confirm(msg: &str, detail: &str, _button: &str, on_yes: Box<dyn FnOnce()>, _icon: &str) {
    let text = if detail.is_empty() { msg.to_string() } else { format!("{msg}\n\n{detail}") };
    let wtext: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    let wtitle: Vec<u16> = "WacOS Dock".encode_utf16().chain(std::iter::once(0)).collect();
    let r = unsafe {
        MessageBoxW(HWND::default(), PCWSTR(wtext.as_ptr()), PCWSTR(wtitle.as_ptr()), MB_YESNO | MB_ICONQUESTION)
    };
    if r == IDYES {
        on_yes();
    }
    let _ = w!("");
}
