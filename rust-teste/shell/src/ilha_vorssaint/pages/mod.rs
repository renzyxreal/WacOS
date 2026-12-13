//! Despacho dos 16 módulos da Ilha Dinâmica no modo Vorssaint.
use std::time::{SystemTime, UNIX_EPOCH};

use comum::windows::Win32::Graphics::Direct2D::*;
use comum::{Cor, RectF};

use super::components::*;
use super::model::*;

pub fn now_unix_minutes() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| (d.as_secs() / 60) as i64)
        .unwrap_or(0)
}

#[allow(clippy::too_many_arguments)]
pub unsafe fn draw_module(
    dc: &ID2D1DeviceContext,
    br: &ID2D1SolidColorBrush,
    vs: &mut VorsState,
    _band: RectF,
    page: RectF,
    _now_ms: f64,
    _media_title: &str,
    _media_artist: &str,
    _media_has: bool,
    _media_playing: bool,
    _media_shuffle: bool,
    _media_pos: f64,
    _media_len: f64,
    _media_tint: Cor,
    _media_art: Option<&ID2D1Bitmap>,
    _clips: &[String],
    _shelf: &[String],
    _cpu_now: f32,
    _mem_now: f32,
    _net_down: f64,
    _net_up: f64,
    _cpu_hist: &[f32],
    _mem_hist: &[f32],
    _net_hist: &[f32],
) {
    draw_empty_state(dc, br, page, vs.active_module.symbol(), &vs.active_module.title());
}
