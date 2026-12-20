//! App jump lists / media shortcuts are not part of the Dock-only build.
#![allow(dead_code)]

use comum::windows::Win32::Foundation::HWND;

#[derive(Default)]
pub struct Item {
    pub title: String,
}

#[derive(Default)]
pub struct Media {
    pub has: bool,
    pub title: String,
    pub artist: String,
    pub playing: bool,
    pub can_next: bool,
    pub can_prev: bool,
}

pub fn aumid_of(_h: HWND) -> String { String::new() }
pub fn preparar(_aumid: &str, _exe: &str) {}
pub fn recent(_aumid: &str, _exe: &str, _max: usize) -> Vec<Item> { Vec::new() }
pub fn tasks(_exe: &str) -> Vec<Item> { Vec::new() }
pub fn media_of(_exe: &str, _aumid: &str) -> Media { Media::default() }
pub fn run(_item: &Item) {}
pub fn media_command(_exe: &str, _aumid: &str, _id: i32) {}
