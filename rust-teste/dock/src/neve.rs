//! Snow effect disabled in the Dock-only build.
#![allow(dead_code)]

use comum::windows::Win32::Graphics::Direct2D::ID2D1RenderTarget;

pub const CRESCE_MS: u32 = 1000;
pub fn dock_altura(_bg: comum::RectF, _rad: f32) -> f32 { 0.0 }
pub unsafe fn dock_desenha(_rt: &ID2D1RenderTarget, _bg: comum::RectF, _rad: f32, _claro: bool, _y: f32, _reveal: f32) {}
pub fn dock_caindo() -> bool { false }
pub fn dock_crescendo() -> bool { false }
pub fn dock_passo(_dt: f32, _y: f32) -> bool { false }
pub fn dock_solta() {}
pub fn dock_varre(_x: f32, _y: f32, _bg: comum::RectF, _rad: f32) -> bool { false }
