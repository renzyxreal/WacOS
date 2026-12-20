//! Small replacements for the helpers the Dock used from the old menu bar.
#![allow(dead_code)]

use std::ffi::c_void;
use comum::windows::core::GUID;
use comum::windows::Win32::Graphics::Gdi::HMONITOR;
use comum::windows::Win32::System::Com::CoTaskMemFree;
use comum::windows::Win32::UI::Shell::{SHGetKnownFolderPath, KNOWN_FOLDER_FLAG};

pub fn known_folder(id: &GUID) -> String {
    unsafe {
        let Ok(p) = SHGetKnownFolderPath(id, KNOWN_FOLDER_FLAG(0), None) else { return String::new() };
        let s = p.to_string().unwrap_or_default();
        CoTaskMemFree(Some(p.0 as *const c_void));
        s
    }
}

pub fn apply_theme() {}
pub fn bar_pt() -> f32 { 0.0 }
pub fn reserved_on(_hm: HMONITOR) -> i32 { 0 }
pub fn reserved_bottom(_hm: HMONITOR) -> i32 { 0 }
