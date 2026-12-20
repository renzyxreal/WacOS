#![allow(dead_code)]

pub struct Notif {
    pub app: String,
    pub aumid: String,
    pub time: i64,
}

pub fn revision() -> u64 { 0 }
pub fn recentes() -> Vec<Notif> { Vec::new() }
pub fn icons_changed() {}
