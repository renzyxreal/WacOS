//! Geometria, molas SwiftUI com limite de přestřelu (12 pt), silhuetas Cápsula / Notch com
//! ombros côncavos cúbicos (κ = 0.55228475), círculos de acesso rápido (44 pt) e regiões Win32.
use comum::windows::core::Interface;
use comum::windows::Win32::Foundation::RECT;
use comum::windows::Win32::Graphics::Direct2D::Common::*;
use comum::windows::Win32::Graphics::Direct2D::*;
use comum::windows::Win32::Graphics::Gdi::{CombineRgn, CreateRectRgn, DeleteObject, HRGN, RGN_OR};
use comum::{pt, rf, Ponto, RectF};

use crate::ui;
use super::config::{Silhueta, TamanhoAberto, VorsConfig};
use super::model::{VorsModule, VorsState};

/// Aproximação cúbica padrão de um arco de 90°.
pub const KAPPA: f32 = 0.552_284_75;
pub const SHOULDER_MAX: f32 = 14.0;
pub const BOTTOM_R_MAX: f32 = 28.0;
pub const HORIZONTAL_INSET: f32 = 28.0;
pub const HEADER_HEIGHT: f32 = 36.0;
pub const SPACING: f32 = 12.0;
pub const BOTTOM_INSET: f32 = 16.0;
pub const OVERSHOOT_LIMIT: f32 = 12.0;

// Círculos rápidos flutuantes (44 pt)
pub const CIRCLE_D: f32 = 44.0;
pub const CIRCLE_GAP_X: f32 = 16.0;
pub const CIRCLE_STEP_Y: f32 = 54.0;
pub const CIRCLE_GUTTER: f32 = 72.0;

// ================= Mola SwiftUI com limite de 12 pt
#[derive(Clone, Copy, Default)]
pub struct VorsSpring {
    pub x: f32,
    pub v: f32,
    pub t: f32,
}

impl VorsSpring {
    pub fn new(x: f32) -> Self {
        Self { x, v: 0.0, t: x }
    }

    pub fn set_immediate(&mut self, x: f32) {
        self.x = x;
        self.v = 0.0;
        self.t = x;
    }

    /// Retarget preservando velocidade na mesma direção e zerando na reversão.
    pub fn retarget(&mut self, target: f32) {
        let old_dir = (self.t - self.x).signum();
        let new_dir = (target - self.x).signum();
        if old_dir != 0.0 && new_dir != 0.0 && old_dir != new_dir {
            self.v = 0.0;
        }
        self.t = target;
    }

    /// Calcula damping efetivo garantindo overshoot ≤ `OVERSHOOT_LIMIT`.
    pub fn clamped_damping(travel: f32, bounce: f32) -> f32 {
        if bounce <= 0.001 || travel <= OVERSHOOT_LIMIT {
            return (1.0 - bounce).clamp(0.1, 1.0);
        }
        let zeta = (1.0 - bounce).clamp(0.05, 0.999);
        let ov = (-std::f32::consts::PI * zeta / (1.0 - zeta * zeta).sqrt()).exp();
        if travel * ov <= OVERSHOOT_LIMIT {
            return zeta;
        }
        let ratio = (OVERSHOOT_LIMIT / travel).clamp(1e-4, 0.999);
        let l = ratio.ln();
        let z_req = (-l / (std::f32::consts::PI * std::f32::consts::PI + l * l).sqrt()).clamp(zeta, 1.0);
        z_req
    }

    pub fn step(&mut self, dt_ms: f32, duration: f32, bounce: f32, eps: f32) -> bool {
        let travel = (self.t - self.x).abs();
        let damping = Self::clamped_damping(travel, bounce);
        let wn = std::f32::consts::TAU / duration.max(0.08);
        let k = wn * wn;
        let c = 4.0 * std::f32::consts::PI * damping / duration.max(0.08);
        let mut left = (dt_ms / 1000.0).clamp(0.0, 0.05);
        while left > 0.0 {
            let h = left.min(0.002);
            self.v += (-k * (self.x - self.t) - c * self.v) * h;
            self.x += self.v * h;
            left -= h;
        }
        if (self.x - self.t).abs() < eps && self.v.abs() < eps * 10.0 {
            self.x = self.t;
            self.v = 0.0;
            return false;
        }
        true
    }
}

/// Dimensões máximas da janela (pt) no modo Vorssaint, com folga para os círculos rápidos e mola.
pub fn window_wmax(cfg: &VorsConfig) -> f32 {
    let base_w = match cfg.tamanho {
        TamanhoAberto::Espacoso => 560.0,
        TamanhoAberto::Compacto => 480.0,
    };
    base_w + 2.0 * OVERSHOOT_LIMIT + if cfg.circulos { 2.0 * CIRCLE_GUTTER } else { 24.0 }
}

pub fn window_hmax(cfg: &VorsConfig) -> f32 {
    let base_h = match cfg.tamanho {
        TamanhoAberto::Espacoso => 440.0,
        TamanhoAberto::Compacto => 370.0,
    };
    base_h + if cfg.circulos { 74.0 } else { 24.0 }
}

/// Folga superior da cápsula dentro da barra de menus.
pub fn capsule_gap(bar_pt: f32) -> f32 {
    ((bar_pt - 20.0) / 2.0).floor().clamp(0.0, 2.0)
}

pub fn shoulder_of(h: f32) -> f32 {
    (0.19 * h).min(SHOULDER_MAX).max(0.0)
}

pub fn bottom_radius_of(w: f32, h: f32, s: f32) -> f32 {
    (0.34 * h).min(BOTTOM_R_MAX).min(((w - 2.0 * s) * 0.5).max(0.0)).max(0.0)
}

/// Largura e altura alvo da superfície (pt) quando aberta.
pub fn open_target_size(vs: &VorsState) -> (f32, f32) {
    let spacious = vs.cfg.tamanho == TamanhoAberto::Espacoso;
    let preset_w = if spacious { 560.0 } else { 480.0 };
    let content_h: f32 = if spacious { 264.0 } else { 180.0 };
    let top_pad = if vs.cfg.silhueta == Silhueta::Capsula { 12.0 } else { 0.0 };

    if vs.showing_sections {
        let rows = 3.0;
        let h = top_pad + HEADER_HEIGHT + SPACING + (rows * 86.0 + (rows - 1.0) * 8.0) + BOTTOM_INSET;
        return (preset_w, h);
    }

    match vs.active_module {
        VorsModule::Controls => (420.0_f32.min(preset_w), top_pad + HEADER_HEIGHT + SPACING + 178.0 + BOTTOM_INSET),
        VorsModule::Music => {
            let extra = if vs.music_show_lyrics || vs.music_show_queue { 196.0 } else { 0.0 };
            (400.0, 16.0 + 150.0 + extra + BOTTOM_INSET)
        }
        VorsModule::Timer => {
            let body = if vs.timer.running || vs.timer.finished {
                104.0
            } else if vs.timer.mode == super::model::TimerMode::Pomodoro {
                148.0
            } else {
                104.0
            };
            (400.0, top_pad + HEADER_HEIGHT + SPACING + body + BOTTOM_INSET)
        }
        VorsModule::System => {
            let body = if vs.sys_detail.is_some() { 260.0 } else if spacious { 256.0 } else { 190.0 };
            (preset_w, 16.0 + body + BOTTOM_INSET)
        }
        VorsModule::Calendar => {
            let body = if vs.cal_show_month_grid { 276.0 } else { content_h.max(216.0) };
            (preset_w, top_pad + HEADER_HEIGHT + SPACING + body + BOTTOM_INSET)
        }
        VorsModule::Camera => {
            let body = if vs.foto_cam_state.as_ref().map(|c| c.rodando).unwrap_or_else(crate::camera_previa::rodando) {
                268.0
            } else {
                188.0
            };
            (preset_w.min(480.0), top_pad + HEADER_HEIGHT + SPACING + body + BOTTOM_INSET)
        }
        VorsModule::Tools => (preset_w, top_pad + HEADER_HEIGHT + SPACING + content_h.max(198.0) + BOTTOM_INSET),
        VorsModule::Notifications => (preset_w, top_pad + HEADER_HEIGHT + SPACING + content_h.max(204.0) + BOTTOM_INSET),
        VorsModule::Agents => {
            let h = if vs.agent_view_codexbar { content_h.max(232.0) } else { content_h.max(210.0) };
            (preset_w, top_pad + HEADER_HEIGHT + SPACING + h + BOTTOM_INSET)
        }
        VorsModule::Watch => (preset_w, top_pad + HEADER_HEIGHT + SPACING + content_h.max(198.0) + BOTTOM_INSET),
        _ => (preset_w, top_pad + HEADER_HEIGHT + SPACING + content_h + BOTTOM_INSET),
    }
}

/// Retângulo da banda superior (controles da página) dentro da superfície `surf`.
pub fn band_rect(surf: RectF, silhueta: Silhueta) -> RectF {
    let top = surf.top + if silhueta == Silhueta::Capsula { 12.0 } else { 4.0 };
    rf(surf.left + HORIZONTAL_INSET, top, surf.right - HORIZONTAL_INSET, top + HEADER_HEIGHT)
}

/// Retângulo do conteúdo da página dentro da superfície `surf`.
pub fn page_rect(surf: RectF, silhueta: Silhueta, has_band: bool) -> RectF {
    let top = if has_band {
        band_rect(surf, silhueta).bottom + SPACING
    } else {
        surf.top + 16.0
    };
    rf(surf.left + HORIZONTAL_INSET, top, surf.right - HORIZONTAL_INSET, (surf.bottom - BOTTOM_INSET).max(top + 20.0))
}

/// Geometria Direct2D exata da silhueta (Cápsula circular ou Notch pendurado com ombros cúbicos κ).
pub fn build_silhouette(surf: RectF, silhueta: Silhueta, open: bool, bar_pt: f32, open_top_outline: bool) -> Option<ID2D1Geometry> {
    let w = (surf.right - surf.left).max(2.0);
    let h = (surf.bottom - surf.top).max(2.0);
    unsafe {
        if silhueta == Silhueta::Capsula {
            let gap = if open { 6.0 } else { capsule_gap(bar_pt) };
            let inset_x = if open { 0.0 } else { shoulder_of(h).min(5.0) };
            let r_box = rf(
                surf.left + inset_x,
                surf.top + gap,
                (surf.right - inset_x).max(surf.left + inset_x + 2.0),
                (surf.bottom - gap).max(surf.top + gap + 2.0),
            );
            let bh = r_box.bottom - r_box.top;
            let bw = r_box.right - r_box.left;
            let rad = if open {
                BOTTOM_R_MAX.min(bh * 0.5).min(bw * 0.5)
            } else {
                (bh * 0.5).min(BOTTOM_R_MAX).min(bw * 0.5)
            };
            return ui::d2d()
                .CreateRoundedRectangleGeometry(&comum::rr(r_box, rad, rad))
                .ok()
                .map(|g| g.cast().unwrap());
        }

        // Notch pendurado a partir de y = surf.top com ombros côncavos cúbicos κ
        let s = shoulder_of(h).min(w * 0.24);
        let rb = bottom_radius_of(w, h, s);
        let (l, r, t, b) = (surf.left, surf.right, surf.top, surf.bottom);
        let g = ui::d2d().CreatePathGeometry().ok()?;
        let sk = g.Open().ok()?;
        let cb = |p1: Ponto, p2: Ponto, p3: Ponto| D2D1_BEZIER_SEGMENT { point1: p1, point2: p2, point3: p3 };
        let k = KAPPA;

        if open_top_outline {
            // Contorno sem a borda superior (grudada no topo da tela)
            sk.BeginFigure(pt(l, t), D2D1_FIGURE_BEGIN_HOLLOW);
            sk.AddBezier(&cb(pt(l + s * k, t), pt(l + s, t + s * (1.0 - k)), pt(l + s, t + s)));
            sk.AddLine(pt(l + s, b - rb));
            sk.AddBezier(&cb(pt(l + s, b - rb * (1.0 - k)), pt(l + s + rb * (1.0 - k), b), pt(l + s + rb, b)));
            sk.AddLine(pt(r - s - rb, b));
            sk.AddBezier(&cb(pt(r - s - rb * (1.0 - k), b), pt(r - s, b - rb * (1.0 - k)), pt(r - s, b - rb)));
            sk.AddLine(pt(r - s, t + s));
            sk.AddBezier(&cb(pt(r - s, t + s * (1.0 - k)), pt(r - s * k, t), pt(r, t)));
            sk.EndFigure(D2D1_FIGURE_END_OPEN);
        } else {
            sk.BeginFigure(pt(l, t), D2D1_FIGURE_BEGIN_FILLED);
            sk.AddLine(pt(r, t));
            // Ombro côncavo direito
            sk.AddBezier(&cb(pt(r - s * k, t), pt(r - s, t + s * (1.0 - k)), pt(r - s, t + s)));
            sk.AddLine(pt(r - s, b - rb));
            // Canto convexo inferior direito
            sk.AddBezier(&cb(pt(r - s, b - rb * (1.0 - k)), pt(r - s - rb * (1.0 - k), b), pt(r - s - rb, b)));
            sk.AddLine(pt(l + s + rb, b));
            // Canto convexo inferior esquerdo
            sk.AddBezier(&cb(pt(l + s + rb * (1.0 - k), b), pt(l + s, b - rb * (1.0 - k)), pt(l + s, b - rb)));
            sk.AddLine(pt(l + s, t + s));
            // Ombro côncavo esquerdo
            sk.AddBezier(&cb(pt(l + s, t + s * (1.0 - k)), pt(l + s * k, t), pt(l, t)));
            sk.EndFigure(D2D1_FIGURE_END_CLOSED);
        }
        sk.Close().ok()?;
        Some(g.cast().unwrap())
    }
}

/// Os 5 círculos rápidos flutuantes padrão do Vorssaint (Esquerda: Explore, Timer; Direita: Ajustes, Mixer; Base: Música).
#[derive(Clone, Copy)]
pub struct QuickCircleSpec {
    pub id: i32,
    pub rect: RectF,
    pub symbol: &'static str,
    pub is_left: bool,
    pub is_bottom: bool,
}

pub fn quick_circles(surf: RectF, showing_sections: bool, progress: f32) -> [QuickCircleSpec; 5] {
    let p = progress.clamp(0.0, 1.0);
    let cy = (surf.top + surf.bottom) * 0.5;
    let cx = (surf.left + surf.right) * 0.5;
    let r = CIRCLE_D * 0.5;

    let lx = surf.left - CIRCLE_GAP_X - r + (1.0 - p) * 28.0;
    let rx = surf.right + CIRCLE_GAP_X + r - (1.0 - p) * 28.0;
    let by = surf.bottom + 14.0 + r - (1.0 - p) * 24.0;

    let box_at = |x: f32, y: f32| rf(x - r, y - r, x + r, y + r);
    let explore_sym = if showing_sections { "arrow.uturn.backward" } else { "square.grid.2x2" };

    [
        QuickCircleSpec { id: 0, rect: box_at(lx, cy - CIRCLE_STEP_Y * 0.5), symbol: explore_sym, is_left: true, is_bottom: false },
        QuickCircleSpec { id: 1, rect: box_at(lx, cy + CIRCLE_STEP_Y * 0.5), symbol: "timer", is_left: true, is_bottom: false },
        QuickCircleSpec { id: 2, rect: box_at(rx, cy - CIRCLE_STEP_Y * 0.5), symbol: "gearshape", is_left: false, is_bottom: false },
        QuickCircleSpec { id: 3, rect: box_at(rx, cy + CIRCLE_STEP_Y * 0.5), symbol: "speaker.wave.2", is_left: false, is_bottom: false },
        QuickCircleSpec { id: 4, rect: box_at(cx, by), symbol: "music.note", is_left: false, is_bottom: true },
    ]
}

/// Constrói a HRGN união (`CombineRgn`) da forma principal + cada círculo rápido visível,
/// para que cliques nos espaços vazios entre os círculos passem direto para o Windows abaixo.
pub unsafe fn build_window_region(surf: RectF, circles: &[QuickCircleSpec], show_circles: bool, k: f32) -> HRGN {
    let to_rect = |r: RectF, pad: f32| RECT {
        left: ((r.left - pad).max(0.0) * k).floor() as i32,
        top: ((r.top - pad).max(0.0) * k).floor() as i32,
        right: ((r.right + pad) * k).ceil() as i32,
        bottom: ((r.bottom + pad) * k).ceil() as i32,
    };
    let main_r = to_rect(surf, 3.0);
    let rgn = CreateRectRgn(main_r.left, main_r.top, main_r.right, main_r.bottom);
    if show_circles {
        for c in circles {
            let cr = to_rect(c.rect, 4.0);
            let sub = CreateRectRgn(cr.left, cr.top, cr.right, cr.bottom);
            let _ = CombineRgn(rgn, rgn, sub, RGN_OR);
            let _ = DeleteObject(sub);
        }
    }
    rgn
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spring_overshoot_clamp_never_exceeds_12pt() {
        let mut s = VorsSpring::new(120.0);
        s.retarget(560.0);
        let mut peak = 120.0f32;
        for _ in 0..400 {
            s.step(8.0, 0.44, 0.25, 0.05);
            peak = peak.max(s.x);
        }
        assert!(peak - 560.0 <= OVERSHOOT_LIMIT + 1.0, "overshoot was {}", peak - 560.0);
        assert!((s.x - 560.0).abs() < 0.2);
    }

    #[test]
    fn shoulder_and_bottom_radius_scale_smoothly_with_height() {
        assert!((shoulder_of(26.0) - 4.94).abs() < 0.05);
        assert_eq!(shoulder_of(240.0), 14.0);
        assert_eq!(bottom_radius_of(560.0, 340.0, 14.0), 28.0);
    }
}
