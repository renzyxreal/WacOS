#![allow(dead_code)]

use comum::windows::Win32::Foundation::HWND;

pub fn ligado() -> bool { false }
pub fn nome_janela(_h: HWND) -> String { String::new() }
pub fn perdido(_nome: &str) {}
pub fn quadro(_nome: &str, _dt: f64, _aviso: f64, _pedido: f64) {}
