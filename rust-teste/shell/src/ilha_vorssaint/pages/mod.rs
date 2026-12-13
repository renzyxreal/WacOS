//! Despacho completo dos 16 módulos da Ilha Dinâmica no modo Vorssaint.
pub mod live_modules;
pub mod media_audio;
pub mod productivity;
pub mod system_tools;
pub mod time_comms;

use comum::windows::Win32::Graphics::Direct2D::*;
use comum::windows::Win32::System::SystemInformation::GetLocalTime;
use comum::{rf, Cor, RectF};

use super::model::*;

/// Minutos civis locais (mesma convenção do `calendario.txt` do WacOS: `ymd_to_days * 1440 + h*60 + m`).
pub fn now_unix_minutes() -> i64 {
    let st = unsafe { GetLocalTime() };
    ymd_to_days(st.wYear as i32, st.wMonth as u32, st.wDay as u32) * 1440
        + st.wHour as i64 * 60
        + st.wMinute as i64
}

/// Recorta um retângulo de hit à área visível de rolagem, impedindo cliques fora do clip.
pub fn clip_hit(r: RectF, clip: RectF) -> Option<RectF> {
    let l = r.left.max(clip.left);
    let t = r.top.max(clip.top);
    let ri = r.right.min(clip.right);
    let b = r.bottom.min(clip.bottom);
    if ri > l && b > t { Some(rf(l, t, ri, b)) } else { None }
}

#[allow(clippy::too_many_arguments)]
pub unsafe fn draw_module(
    dc: &ID2D1DeviceContext,
    br: &ID2D1SolidColorBrush,
    vs: &mut VorsState,
    band: RectF,
    page: RectF,
    now_ms: f64,
    media_title: &str,
    media_artist: &str,
    media_has: bool,
    media_playing: bool,
    media_shuffle: bool,
    media_pos: f64,
    media_len: f64,
    media_tint: Cor,
    media_art: Option<&ID2D1Bitmap>,
    clips: &[String],
    shelf: &[String],
    cpu_now: f32,
    mem_now: f32,
    net_down: f64,
    net_up: f64,
    cpu_hist: &[f32],
    mem_hist: &[f32],
    net_hist: &[f32],
) {
    match vs.active_module {
        VorsModule::Controls => media_audio::draw_controls(
            dc, br, vs, band, page, media_title, media_artist, media_has, media_playing, media_tint, media_art,
        ),
        VorsModule::Mixer => media_audio::draw_mixer(dc, br, vs, band, page),
        VorsModule::Music => media_audio::draw_music(
            dc, br, vs, page, now_ms, media_title, media_artist, media_has, media_playing, media_shuffle, media_pos, media_len, media_tint, media_art,
        ),
        VorsModule::Clipboard => productivity::draw_clipboard(dc, br, vs, band, page, now_ms, clips),
        VorsModule::Captures => system_tools::draw_captures(dc, br, vs, band, page, now_ms),
        VorsModule::Files => productivity::draw_files(dc, br, vs, band, page, shelf),
        VorsModule::System => system_tools::draw_system(
            dc, br, vs, band, page, cpu_now, mem_now, net_down, net_up, cpu_hist, mem_hist, net_hist,
        ),
        VorsModule::Tools => system_tools::draw_tools(dc, br, vs, band, page, now_ms),
        VorsModule::Calendar => time_comms::draw_calendar(dc, br, vs, band, page),
        VorsModule::Notifications => time_comms::draw_notifications(dc, br, vs, band, page),
        VorsModule::Timer => time_comms::draw_timer(dc, br, vs, band, page),
        VorsModule::Camera => live_modules::draw_camera(dc, br, vs, band, page),
        VorsModule::Downloads => productivity::draw_downloads(dc, br, vs, band, page),
        VorsModule::Scratchpad => productivity::draw_scratchpad(dc, br, vs, band, page, now_ms),
        VorsModule::Agents => live_modules::draw_agents(dc, br, vs, band, page, now_ms),
        VorsModule::Watch => live_modules::draw_watch(dc, br, vs, band, page),
    }
}
