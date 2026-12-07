//! anim.cpp: animações no jeito do macOS. Relógio de alta precisão (QueryPerformanceCounter), a curva padrão do Core
//! Animation, cubic-bezier(0.25, 0.1, 0.25, 1.0), e molas como as do SwiftUI (resposta e amortecimento).
#![allow(dead_code)]

use std::sync::atomic::{AtomicBool, Ordering};

use comum::windows::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};
use comum::windows::Win32::System::SystemInformation::GetTickCount;

/// Ajustes > Acessibilidade > Reduzir movimento (reduzir_movimento=1): o que move ou escala vira corte seco ou fade curto
pub static REDUCE_MOTION: AtomicBool = AtomicBool::new(false);
pub fn reduce_motion() -> bool {
    REDUCE_MOTION.load(Ordering::Relaxed)
}
pub const PANEL_OUT_MS: f64 = 150.0;

/// ms, QueryPerformanceCounter
pub fn now() -> f64 {
    unsafe {
        let (mut f, mut c) = (0i64, 0i64);
        let _ = QueryPerformanceFrequency(&mut f);
        let _ = QueryPerformanceCounter(&mut c);
        c as f64 * 1000.0 / f.max(1) as f64
    }
}
/// cubic-bezier (0,0)-(x1,y1)-(x2,y2)-(1,1): acha o parâmetro pelo x (Newton + bisseção) e devolve o y
pub fn bezier(t: f32, x1: f32, y1: f32, x2: f32, y2: f32) -> f32 {
    if t <= 0.0 {
        return 0.0;
    }
    if t >= 1.0 {
        return 1.0;
    }
    let bx = |u: f32| {
        let v = 1.0 - u;
        3.0 * v * v * u * x1 + 3.0 * v * u * u * x2 + u * u * u
    };
    let by = |u: f32| {
        let v = 1.0 - u;
        3.0 * v * v * u * y1 + 3.0 * v * u * u * y2 + u * u * u
    };
    let dx = |u: f32| {
        let v = 1.0 - u;
        3.0 * v * v * x1 + 6.0 * v * u * (x2 - x1) + 3.0 * u * u * (1.0 - x2)
    };
    let mut u = t;
    for _ in 0..6 {
        let (e, d) = (bx(u) - t, dx(u));
        if e.abs() < 1e-4 || d.abs() < 1e-6 {
            break;
        }
        u -= e / d;
    }
    if !(0.0..=1.0).contains(&u) || (bx(u) - t).abs() > 1e-3 {
        // garantia: bisseção
        let (mut lo, mut hi) = (0.0f32, 1.0f32);
        u = t;
        for _ in 0..30 {
            let x = bx(u);
            if (x - t).abs() < 1e-5 {
                break;
            }
            if x < t {
                lo = u;
            } else {
                hi = u;
            }
            u = (lo + hi) / 2.0;
        }
    }
    by(u)
}
/// curva padrão do sistema
pub fn ease(t: f32) -> f32 {
    bezier(t, 0.25, 0.1, 0.25, 1.0)
}
/// entra e sai devagar
pub fn ease_in_out(t: f32) -> f32 {
    bezier(t, 0.42, 0.0, 0.58, 1.0)
}
/// começa rápido
pub fn ease_out(t: f32) -> f32 {
    bezier(t, 0.0, 0.0, 0.58, 1.0)
}
/// Mola partindo de 0 e indo a 1. response: período sem amortecimento (s); damping: 1 = sem quique, < 1 = quica.
pub fn spring(t_sec: f32, response: f32, damping: f32) -> f32 {
    if t_sec <= 0.0 {
        return 0.0;
    }
    let w = 2.0 * std::f32::consts::PI / response;
    if damping >= 1.0 {
        return 1.0 - (1.0 + w * t_sec) * (-w * t_sec).exp(); // crítica: sem passar do ponto
    }
    let wd = w * (1.0 - damping * damping).sqrt();
    1.0 - (-damping * w * t_sec).exp() * ((wd * t_sec).cos() + damping * w / wd * (wd * t_sec).sin())
}
pub fn spring_default(t_sec: f32) -> f32 {
    spring(t_sec, 0.55, 0.825)
}
fn out_expo(t: f32) -> f32 {
    if t >= 1.0 {
        1.0
    } else {
        1.0 - 2f32.powf(-10.0 * t)
    }
}
/// A mola dos painéis do Shell: abrindo, aparece em 180 ms e cresce de 96% a 100%; fechando, 150 ms acelerando.
#[derive(Clone, Copy)]
pub struct Panel {
    pub fade: f32,
    pub scale: f32,
    pub done: bool,
}
impl Default for Panel {
    fn default() -> Self {
        Panel { fade: 1.0, scale: 1.0, done: true }
    }
}
/// Tahoe (gravado no macOS 26): fade de ~80 ms e cresce de 98 % a 100 % numa curva out-expo até ~300 ms
pub fn panel_in(ms: f64) -> Panel {
    let t = (ms / 1000.0) as f32;
    let mut p = Panel::default();
    if reduce_motion() {
        return p; // aparece na hora (o Spotlight do Mac também)
    }
    if crate::liquid::on() {
        p.fade = ease_out((t / 0.08).min(1.0));
        p.scale = 0.98 + 0.02 * out_expo((t / 0.30).min(1.0));
        p.done = ms >= 300.0;
        return p;
    }
    p.fade = ease((t / 0.18).min(1.0));
    p.scale = 0.96 + 0.04 * spring(t, 0.30, 0.78);
    p.done = ms >= 520.0;
    p
}
pub fn panel_out(ms: f64) -> Panel {
    if reduce_motion() {
        // fade curto, sem encolher
        let u = (ms / 120.0).min(1.0) as f32;
        return Panel { fade: 1.0 - u, scale: 1.0, done: ms >= 120.0 };
    }
    if crate::liquid::on() {
        let u = (ms / 100.0).min(1.0) as f32;
        return Panel { fade: 1.0 - out_expo(u), scale: 0.98 + 0.02 * (1.0 - u), done: ms >= 100.0 };
    }
    let t = 1.0 - (ms / PANEL_OUT_MS).min(1.0) as f32;
    let fade = t * t;
    Panel { fade, scale: 0.96 + 0.04 * fade, done: ms >= PANEL_OUT_MS }
}
/// Central de Controle do Tahoe: nasce com ~95 % da largura e cresce em ~100 ms; módulos com fade de ~250 ms
pub fn cc_in(ms: f64) -> Panel {
    let t = (ms / 1000.0) as f32;
    Panel {
        fade: ease_out((t / 0.25).min(1.0)),
        scale: if reduce_motion() { 1.0 } else { 0.95 + 0.05 * bezier((t / 0.10).min(1.0), 0.2, 0.9, 0.3, 1.0) },
        done: ms >= 260.0,
    }
}
/// fechando: fade linear de ~220 ms, encolhendo para ~88 %
pub fn cc_out(ms: f64) -> Panel {
    let d = if reduce_motion() { 270.0 } else { 220.0 };
    let u = (ms / d).min(1.0) as f32;
    Panel { fade: 1.0 - u, scale: if reduce_motion() { 1.0 } else { 1.0 - 0.12 * ease_in_out(u) }, done: ms >= d }
}
/// quanto tempo a mola leva para assentar (|1 - x| < 0,1%)
pub fn spring_duration(response: f32, damping: f32) -> f32 {
    let mut t = 0.05f32;
    while t < 4.0 {
        let mut settled = true;
        let mut u = t;
        while u < t + 0.3 {
            if (1.0 - spring(u, response, damping)).abs() > 0.001 {
                settled = false;
                break;
            }
            u += 0.02;
        }
        if settled {
            return t;
        }
        t += 0.01;
    }
    4.0
}
/// mesma base do GetTickCount, com fração de milissegundo (compara com marcas gravadas por GetTickCount)
pub fn tick() -> f64 {
    use comum::windows::Win32::System::WindowsProgramming::QueryInterruptTimePrecise;
    static OFFSET: comum::Global<Option<f64>> = comum::Global::new(None);
    unsafe {
        let t = QueryInterruptTimePrecise();
        let off = *OFFSET.get().get_or_insert_with(|| t as f64 / 10000.0 - GetTickCount() as f64); // alinha uma vez
        t as f64 / 10000.0 - off
    }
}
/// Opção de revelação com mola para baixo e fade-in na Central de Controle e na Central de Notificações
pub fn reveal_panels() -> bool {
    crate::shell::setting("painel_revelar_mola", "0") == "1"
}
/// Solução analítica fechada de oscilador harmônico (massa = 1, velocidade em unidades/s, dt em segundos).
pub fn step_spring(x: f32, v: f32, target: f32, damping_ratio: f32, stiffness: f32, dt_sec: f32) -> (f32, f32) {
    let omega0 = stiffness.sqrt();
    let dx = x - target;
    if dx.abs() < 1e-4 && v.abs() < 1e-3 {
        return (target, 0.0);
    }
    if dt_sec <= 0.0 {
        return (x, v);
    }
    if damping_ratio < 1.0 {
        let omega_d = omega0 * (1.0 - damping_ratio * damping_ratio).sqrt();
        let env = (-damping_ratio * omega0 * dt_sec).exp();
        let cos = (omega_d * dt_sec).cos();
        let sin = (omega_d * dt_sec).sin();
        let c1 = dx;
        let c2 = (v + damping_ratio * omega0 * dx) / omega_d;
        let next_x = target + env * (c1 * cos + c2 * sin);
        let next_v = env * ((c2 * omega_d - c1 * damping_ratio * omega0) * cos - (c1 * omega_d + c2 * damping_ratio * omega0) * sin);
        (next_x, next_v)
    } else {
        let env = (-omega0 * dt_sec).exp();
        let c1 = dx;
        let c2 = v + omega0 * dx;
        let next_x = target + env * (c1 + c2 * dt_sec);
        let next_v = env * (c2 - omega0 * (c1 + c2 * dt_sec));
        (next_x, next_v)
    }
}
/// Curva de 0 a 1 para mola com razão de amortecimento `damping_ratio` (ζ) e rigidez `stiffness` (k).
pub fn spring_stiffness(t_sec: f32, damping_ratio: f32, stiffness: f32) -> f32 {
    if t_sec <= 0.0 {
        return 0.0;
    }
    step_spring(0.0, 0.0, 1.0, damping_ratio, stiffness, t_sec).0
}
pub const REVEAL_IN_MS: f64 = 1150.0;
pub const REVEAL_OUT_MS: f64 = 220.0;
const REVEAL_EXPAND_DAMPING: f32 = 0.50;
const REVEAL_COLLAPSE_DAMPING: f32 = 0.56;
const REVEAL_STIFFNESS: f32 = 170.0;
const REVEAL_Y_LAG_OPEN_SEC: f32 = 0.014;
const REVEAL_Y_LAG_CLOSE_SEC: f32 = 0.008;

/// Revelação descendente com mola elástica, escala anisotrópica X/Y e fade-in.
#[derive(Clone, Copy)]
pub struct Reveal {
    pub fade: f32,
    pub scale_x: f32,
    pub scale_y: f32,
    /// Deslocamento vertical em DIP (negativo = acima da posição final, positivo = quique para baixo).
    pub offset_y: f32,
    pub done: bool,
}
impl Default for Reveal {
    fn default() -> Self {
        Reveal { fade: 1.0, scale_x: 1.0, scale_y: 1.0, offset_y: 0.0, done: true }
    }
}
/// Abrindo: cai de `-drop_dip` com mola subamortecida (ζ = 0,50, k = 170), escala X liderando e Y com atraso de 14 ms.
pub fn reveal_in(ms: f64, drop_dip: f32) -> Reveal {
    let t = (ms / 1000.0).max(0.0) as f32;
    if reduce_motion() {
        let u = (t / 0.12).min(1.0);
        return Reveal { fade: ease_out(u), scale_x: 1.0, scale_y: 1.0, offset_y: 0.0, done: ms >= 120.0 };
    }
    if ms >= REVEAL_IN_MS {
        return Reveal::default();
    }
    let py = spring_stiffness(t, REVEAL_EXPAND_DAMPING, REVEAL_STIFFNESS);
    let px = spring_stiffness(t, REVEAL_EXPAND_DAMPING, REVEAL_STIFFNESS * 1.10);
    let psy = spring_stiffness((t - REVEAL_Y_LAG_OPEN_SEC).max(0.0), REVEAL_EXPAND_DAMPING, REVEAL_STIFFNESS * 0.85);
    Reveal {
        fade: ease_out((t / 0.18).min(1.0)),
        scale_x: 0.95 + 0.05 * px,
        scale_y: 0.93 + 0.07 * psy,
        offset_y: (py - 1.0) * drop_dip,
        done: false,
    }
}
/// Fechando: recolhe para cima com amortecimento maior (ζ = 0,56, k = 170) e fade suave em 220 ms.
pub fn reveal_out(ms: f64, drop_dip: f32) -> Reveal {
    let t = (ms / 1000.0).max(0.0) as f32;
    if reduce_motion() {
        let u = (t / 0.12).min(1.0);
        return Reveal { fade: 1.0 - u, scale_x: 1.0, scale_y: 1.0, offset_y: 0.0, done: ms >= 120.0 };
    }
    let u = (t / (REVEAL_OUT_MS as f32 / 1000.0)).min(1.0);
    let py = spring_stiffness(t, REVEAL_COLLAPSE_DAMPING, REVEAL_STIFFNESS).clamp(0.0, 1.0);
    let psy = spring_stiffness((t - REVEAL_Y_LAG_CLOSE_SEC).max(0.0), REVEAL_COLLAPSE_DAMPING, REVEAL_STIFFNESS * 0.94).clamp(0.0, 1.0);
    Reveal {
        fade: 1.0 - ease_in_out(u),
        scale_x: 1.0 - 0.05 * py,
        scale_y: 1.0 - 0.07 * psy,
        offset_y: -drop_dip * 0.70 * py,
        done: ms >= REVEAL_OUT_MS,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn harmonic_spring_matches_exact_overshoot_and_settles() {
        let zeta = REVEAL_EXPAND_DAMPING;
        let k = REVEAL_STIFFNESS;
        let omega_d = k.sqrt() * (1.0 - zeta * zeta).sqrt();
        let t_peak = std::f32::consts::PI / omega_d;
        let peak = spring_stiffness(t_peak, zeta, k);
        let expected_peak = 1.0 + (-std::f32::consts::PI * zeta / (1.0 - zeta * zeta).sqrt()).exp();
        assert!((peak - expected_peak).abs() < 1e-4, "peak={peak} expected={expected_peak}");
        let end = spring_stiffness(REVEAL_IN_MS as f32 / 1000.0, zeta, k);
        assert!((1.0 - end).abs() < 2e-3, "end={end}");
    }

    #[test]
    fn reveal_in_drops_downward_with_anisotropic_bounce_and_fade() {
        let start = reveal_in(0.0, 32.0);
        assert_eq!(start.fade, 0.0);
        assert!((start.offset_y + 32.0).abs() < 1e-3);
        assert!(!start.done);

        // X leads Y during initial swell due to higher stiffness and 14ms Y lag
        let early = reveal_in(50.0, 32.0);
        let px_norm = (early.scale_x - 0.95) / 0.05;
        let py_norm = (early.scale_y - 0.93) / 0.07;
        assert!(px_norm > py_norm, "X should lead Y: px={px_norm}, py={py_norm}");

        // Bouncy downward overshoot around peak (~278ms)
        let peak = reveal_in(278.0, 32.0);
        assert!(peak.offset_y > 4.5, "expected downward overshoot, got {}", peak.offset_y);
        assert!((peak.fade - 1.0).abs() < 1e-4);

        let settled = reveal_in(REVEAL_IN_MS, 32.0);
        assert!(settled.done);
        assert_eq!(settled.offset_y, 0.0);
        assert_eq!(settled.scale_x, 1.0);
        assert_eq!(settled.scale_y, 1.0);
    }

    #[test]
    fn reveal_out_retracts_upward_and_fades_cleanly() {
        let mid = reveal_out(110.0, 32.0);
        assert!(mid.offset_y < 0.0);
        assert!(mid.fade > 0.0 && mid.fade < 1.0);
        let end = reveal_out(REVEAL_OUT_MS, 32.0);
        assert!(end.done);
        assert!(end.fade <= 1e-4);
    }
}
