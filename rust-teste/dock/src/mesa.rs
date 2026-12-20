#![allow(dead_code)]

pub fn is_desk_class(c: &str) -> bool {
    matches!(c, "Progman" | "WorkerW" | "SysListView32")
}
pub fn win_key(_vk: u16) {}
pub fn icone_proprio(_path: &str) -> bool { false }
pub fn standalone() -> bool { true }
pub fn need_explorer(_id: &str) {}
