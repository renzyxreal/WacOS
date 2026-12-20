//! Lightweight backdrop/theme state. The Dock uses the Windows acrylic fallback.
#![allow(dead_code)]

use comum::*;
use comum::windows::Win32::Foundation::{HWND, RECT};
use comum::windows::Win32::Graphics::Direct2D::{ID2D1Device, ID2D1RenderTarget};
use comum::windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F;

pub struct Atual {
    pub liquid: bool,
    pub golden: bool,
    pub leopard: bool,
    pub system1: bool,
}

static ATUAL: Global<Atual> = Global::new(Atual { liquid: false, golden: false, leopard: false, system1: false });

pub fn current() -> &'static Atual {
    ATUAL.get()
}

pub fn reload() {
    let s = |k: &str| crate::shell::setting(k, "0");
    let liquid = s("liquid_glass") == "1";
    let a = ATUAL.get();
    a.liquid = liquid;
    a.golden = liquid && s("golden_gate") == "1";
    a.leopard = liquid && s("leopard") == "1";
    a.system1 = !liquid && s("system1") == "1";
}

pub fn attach(_h: HWND) -> bool { false }
pub fn set(_h: HWND, _w: f32, _h_: f32, _rad: f32, _tint: D2D1_COLOR_F) {}
pub fn set_lentes(_h: HWND, _l: &[(RectF, f32)]) {}
pub fn real() -> bool { false }
pub fn liquid() -> bool { false }
pub fn vidro_gpu() -> bool { false }
pub fn adjust_alpha(a: f32) -> f32 { a }
pub fn sem_transparencia() -> bool { false }
pub unsafe fn foto_vidro(_dc: &ID2D1RenderTarget, _r: RectF, _rad: f32, _tint: D2D1_COLOR_F) {}

#[derive(Default)]
pub struct Piece {
    pub r: RectF,
    pub radius: f32,
    pub camadas: Vec<Camada>,
}

pub enum Camada {
    Vidro(comum::liquido::Vidro, usize),
}

pub fn set_pieces(_h: HWND, _w: f32, _h_: f32, _p: &[Piece], _tint: D2D1_COLOR_F, _t: f32) {}

pub mod rg {
    use super::*;
    pub fn manter_area(_hwnd: isize, _r: Option<RECT>) {}
    pub fn d2d_device() -> Option<ID2D1Device> { None }
}
