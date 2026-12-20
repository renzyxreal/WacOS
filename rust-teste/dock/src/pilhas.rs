//! Downloads stack / Applications folder helpers.
#![allow(dead_code)]

use comum::windows::Win32::Foundation::POINT;

pub fn menu(_p: POINT) -> i32 { 0 }
pub fn recentes(_n: usize) -> Vec<String> { Vec::new() }
pub fn show(_p: POINT) {}
pub fn show_apps(_p: POINT) {}
