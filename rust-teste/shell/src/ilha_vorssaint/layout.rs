//! Geometria, molas SwiftUI com limite de přestřelu (12 pt), silhuetas Cápsula / Notch com
//! ombros côncavos cúbicos (κ = 0.55228475), círculos de acesso rápido (44 pt) e regiões Win32.
use comum::windows::core::Interface;
use comum::windows::Win32::Foundation::RECT;
use comum::windows::Win32::Graphics::Direct2D::Common::*;
use comum::windows::Win32::Graphics::Direct2D::*;
use comum::windows::Win32::Graphics::Gdi::{CombineRgn, CreateEllipticRgn, CreateRectRgn, DeleteObject, HRGN, RGN_OR};
use comum::vorssaint::{CircleAction, CIRCLE_SLOTS};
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
pub const GALLERY_TILE_H: f32 = 86.0;
pub const GALLERY_GAP: f32 = 8.0;
pub const GALLERY_ROWS: usize = 3;

/// Espaçamento superior antes da banda de controles: 12 pt na Cápsula, 4 pt no Notch (única fonte de verdade).
pub fn band_top_pad(s: Silhueta) -> f32 {
    if s == Silhueta::Capsula { 12.0 } else { 4.0 }
}

/// Largura de um ombro côncavo do Notch para a superfície atual e configuração (0 na Cápsula).
pub fn notch_shoulder_for(surf: RectF, cfg: &VorsConfig) -> f32 {
    if cfg.silhueta == Silhueta::Notch {
        let w = (surf.right - surf.left).max(0.0);
        let h = (surf.bottom - surf.top).max(0.0);
        shoulder_of_cfg(h, cfg).min(w * 0.24)
    } else {
        0.0
    }
}

/// Folga vertical da silhueta Cápsula interpolada suavemente com a altura atual (evita salto no 1º quadro).
pub fn capsule_inset_y(h: f32, bar_pt: f32) -> f32 {
    let base = capsule_gap(bar_pt);
    let t = ((h - bar_pt.max(24.0)) / 90.0).clamp(0.0, 1.0);
    base + (6.0 - base) * t
}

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

/// Dimensões máximas da janela (pt) no modo Vorssaint, com folga para ombros Notch, círculos rápidos,
/// proporções personalizadas e limites seguros do monitor/DPI.
pub fn window_wmax(cfg: &VorsConfig, mon_w_pt: f32) -> f32 {
    let base_w = match cfg.tamanho {
        TamanhoAberto::Espacoso => 560.0,
        TamanhoAberto::Compacto => 480.0,
    };
    let wf = cfg.custom.open_width_pct as f32 / 100.0;
    let shoulder = cfg.custom.shoulder_width.clamp(6.0, 22.0);
    let side_circles = cfg.custom.has_left_circles(cfg.circulos) || cfg.custom.has_right_circles(cfg.circulos);
    let side_gutter = if side_circles { 2.0 * CIRCLE_GUTTER } else { 24.0 };
    let desired = (base_w * wf) + 2.0 * shoulder + 2.0 * OVERSHOOT_LIMIT + side_gutter;
    desired.min((mon_w_pt - 8.0).max(360.0))
}

pub fn window_hmax(cfg: &VorsConfig, mon_h_pt: f32) -> f32 {
    let base_h = match cfg.tamanho {
        TamanhoAberto::Espacoso => 448.0,
        TamanhoAberto::Compacto => 396.0,
    };
    let hf = cfg.custom.open_height_pct as f32 / 100.0;
    let bottom_gutter = if cfg.custom.has_bottom_circle(cfg.circulos) { 78.0 } else { 24.0 };
    let desired = (base_h * hf) + bottom_gutter;
    desired.min((mon_h_pt * 0.88).max(260.0))
}

/// Folga superior da cápsula dentro da barra de menus.
pub fn capsule_gap(bar_pt: f32) -> f32 {
    ((bar_pt - 20.0) / 2.0).floor().clamp(0.0, 2.0)
}

pub fn shoulder_of(h: f32) -> f32 {
    (0.19 * h).min(SHOULDER_MAX).max(0.0)
}

pub fn shoulder_of_cfg(h: f32, cfg: &VorsConfig) -> f32 {
    let max_s = cfg.custom.shoulder_width.clamp(6.0, 22.0);
    (0.19 * h).min(max_s).max(0.0)
}

pub fn bottom_radius_of(w: f32, h: f32, s: f32) -> f32 {
    (0.34 * h).min(BOTTOM_R_MAX).min(((w - 2.0 * s) * 0.5).max(0.0)).max(0.0)
}

pub fn bottom_radius_of_cfg(w: f32, h: f32, s: f32, cfg: &VorsConfig) -> f32 {
    let max_r = cfg.custom.corner_radius.clamp(12.0, 36.0);
    (0.34 * h).min(max_r).min(((w - 2.0 * s) * 0.5).max(0.0)).max(0.0)
}

/// Largura e altura alvo da superfície (pt) quando aberta.
/// No modo Notch, acrescenta `2 * shoulder_width` na largura total para que o corpo visível e o recuo de 28 pt
/// fiquem idênticos aos da Cápsula, e aplica proporções personalizadas dentro dos limites seguros do monitor.
pub fn open_target_size(vs: &VorsState) -> (f32, f32) {
    let spacious = vs.cfg.tamanho == TamanhoAberto::Espacoso;
    let preset_w = if spacious { 560.0 } else { 480.0 };
    let content_h: f32 = if spacious { 264.0 } else { 184.0 };
    let top_pad = band_top_pad(vs.cfg.silhueta);
    let shoulder = vs.cfg.custom.shoulder_width.clamp(6.0, 22.0);
    let extra_w = if vs.cfg.silhueta == Silhueta::Notch { 2.0 * shoulder } else { 0.0 };
    let has_side = vs.cfg.custom.has_left_circles(vs.cfg.circulos) || vs.cfg.custom.has_right_circles(vs.cfg.circulos);
    let has_bottom = vs.cfg.custom.has_bottom_circle(vs.cfg.circulos);

    let (body_w, base_h) = if vs.showing_sections {
        let rows = GALLERY_ROWS as f32;
        let h = top_pad + HEADER_HEIGHT + SPACING + (rows * GALLERY_TILE_H + (rows - 1.0) * GALLERY_GAP) + BOTTOM_INSET;
        (preset_w, h)
    } else {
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
                if vs.sys_detail.is_some() {
                    (preset_w, top_pad + HEADER_HEIGHT + SPACING + 216.0 + BOTTOM_INSET)
                } else {
                    let body = if spacious { 200.0 } else { 190.0 };
                    (preset_w, 16.0 + body + BOTTOM_INSET)
                }
            }
            VorsModule::Calendar => {
                let body = if vs.cal_show_month_grid { 240.0 } else { content_h.max(216.0) };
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
            VorsModule::Tools => {
                let body = if spacious { 154.0 } else { 198.0 };
                (preset_w, top_pad + HEADER_HEIGHT + SPACING + body + BOTTOM_INSET)
            }
            VorsModule::Notifications => (preset_w, top_pad + HEADER_HEIGHT + SPACING + content_h.max(204.0) + BOTTOM_INSET),
            VorsModule::Agents => {
                let h = if vs.agent_view_codexbar { content_h.max(236.0) } else { content_h.max(210.0) };
                (preset_w, top_pad + HEADER_HEIGHT + SPACING + h + BOTTOM_INSET)
            }
            VorsModule::Watch => (preset_w, top_pad + HEADER_HEIGHT + SPACING + content_h.max(198.0) + BOTTOM_INSET),
            _ => (preset_w, top_pad + HEADER_HEIGHT + SPACING + content_h + BOTTOM_INSET),
        }
    };

    vs.cfg
        .custom
        .clamp_open_size(body_w, base_h, extra_w, vs.mon_w_pt, vs.mon_h_pt, has_side, has_bottom)
}

/// Retângulo da banda superior (controles da página) dentro da superfície `surf`.
pub fn band_rect(surf: RectF, cfg: &VorsConfig) -> RectF {
    let top = surf.top + band_top_pad(cfg.silhueta);
    let ix = HORIZONTAL_INSET + notch_shoulder_for(surf, cfg);
    rf(surf.left + ix, top, (surf.right - ix).max(surf.left + ix + 20.0), top + HEADER_HEIGHT)
}

/// Retângulo do conteúdo da página dentro da superfície `surf`.
pub fn page_rect(surf: RectF, cfg: &VorsConfig, has_band: bool) -> RectF {
    let top = if has_band {
        band_rect(surf, cfg).bottom + SPACING
    } else {
        surf.top + 16.0
    };
    let ix = HORIZONTAL_INSET + notch_shoulder_for(surf, cfg);
    rf(surf.left + ix, top, (surf.right - ix).max(surf.left + ix + 20.0), (surf.bottom - BOTTOM_INSET).max(top + 20.0))
}

/// Geometria Direct2D exata da silhueta (Cápsula circular ou Notch pendurado com ombros cúbicos κ).
pub fn build_silhouette(surf: RectF, cfg: &VorsConfig, open: bool, bar_pt: f32, open_top_outline: bool) -> Option<ID2D1Geometry> {
    let w = (surf.right - surf.left).max(2.0);
    let h = (surf.bottom - surf.top).max(2.0);
    let max_r = cfg.custom.corner_radius.clamp(12.0, 36.0);
    unsafe {
        if cfg.silhueta == Silhueta::Capsula {
            let gap = capsule_inset_y(h, bar_pt);
            let t = ((h - bar_pt.max(24.0)) / 90.0).clamp(0.0, 1.0);
            let inset_x = shoulder_of_cfg(h, cfg).min(5.0) * (1.0 - t);
            let r_box = rf(
                surf.left + inset_x,
                surf.top + gap,
                (surf.right - inset_x).max(surf.left + inset_x + 2.0),
                (surf.bottom - gap).max(surf.top + gap + 2.0),
            );
            let bh = r_box.bottom - r_box.top;
            let bw = r_box.right - r_box.left;
            let rad = if open {
                max_r.min(bh * 0.5).min(bw * 0.5)
            } else {
                (bh * 0.5).min(max_r).min(bw * 0.5)
            };
            return ui::d2d()
                .CreateRoundedRectangleGeometry(&comum::rr(r_box, rad, rad))
                .ok()
                .map(|g| g.cast().unwrap());
        }

        // Notch pendurado a partir de y = surf.top com ombros côncavos cúbicos κ
        let s = shoulder_of_cfg(h, cfg).min(w * 0.24);
        let rb = bottom_radius_of_cfg(w, h, s, cfg);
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

/// Os 5 círculos rápidos flutuantes do Vorssaint (ações e visibilidade configuráveis por slot).
#[derive(Clone, Copy)]
pub struct QuickCircleSpec {
    pub id: i32,
    pub rect: RectF,
    pub action: CircleAction,
    pub symbol: &'static str,
}

pub fn quick_circles(surf: RectF, cfg: &VorsConfig, bar_pt: f32, showing_sections: bool, progress: f32) -> Vec<QuickCircleSpec> {
    if !cfg.circulos {
        return Vec::new();
    }
    let p = progress.clamp(0.0, 1.0);
    let s = notch_shoulder_for(surf, cfg);
    let cap_gap = if cfg.silhueta == Silhueta::Capsula { capsule_inset_y(surf.bottom - surf.top, bar_pt) } else { 0.0 };
    let vis_l = surf.left + s;
    let vis_r = surf.right - s;
    let vis_b = surf.bottom - cap_gap;
    let cy = (surf.top + cap_gap + vis_b) * 0.5;
    let cx = (surf.left + surf.right) * 0.5;
    let r = CIRCLE_D * 0.5;

    let lx = vis_l - CIRCLE_GAP_X - r + (1.0 - p) * 28.0;
    let rx = vis_r + CIRCLE_GAP_X + r - (1.0 - p) * 28.0;
    let by = vis_b + 14.0 + r - (1.0 - p) * 24.0;
    let box_at = |x: f32, y: f32| rf(x - r, y - r, x + r, y + r);

    let vis = cfg.custom.circle_visible;
    let left_both = vis[0] && vis[1];
    let right_both = vis[2] && vis[3];

    let centers = [
        (lx, if left_both { cy - CIRCLE_STEP_Y * 0.5 } else { cy }),
        (lx, if left_both { cy + CIRCLE_STEP_Y * 0.5 } else { cy }),
        (rx, if right_both { cy - CIRCLE_STEP_Y * 0.5 } else { cy }),
        (rx, if right_both { cy + CIRCLE_STEP_Y * 0.5 } else { cy }),
        (cx, by),
    ];

    let mut out = Vec::with_capacity(CIRCLE_SLOTS);
    for slot in 0..CIRCLE_SLOTS {
        if !vis[slot] {
            continue;
        }
        let action = cfg.custom.circle_actions[slot];
        let (x, y) = centers[slot];
        out.push(QuickCircleSpec {
            id: slot as i32,
            rect: box_at(x, y),
            action,
            symbol: action.symbol(showing_sections),
        });
    }
    out
}

/// Testa se o ponto `(x, y)` cai dentro do disco inscrito em `r` (evita cliques nos cantos transparentes dos círculos).
pub fn point_in_circle(r: RectF, x: f32, y: f32) -> bool {
    let cx = (r.left + r.right) * 0.5;
    let cy = (r.top + r.bottom) * 0.5;
    let rad = ((r.right - r.left).min(r.bottom - r.top) * 0.5).max(1.0);
    let dx = x - cx;
    let dy = y - cy;
    dx * dx + dy * dy <= rad * rad
}

/// Constrói a HRGN união (`CombineRgn`) da forma principal + elipses exatas dos círculos rápidos visíveis,
/// para que cliques nos espaços vazios e cantos transparentes passem direto para o Windows abaixo.
pub unsafe fn build_window_region(surf: RectF, cfg: &VorsConfig, circles: &[QuickCircleSpec], show_circles: bool, k: f32) -> HRGN {
    let to_rect = |r: RectF, pad: f32| RECT {
        left: ((r.left - pad).max(0.0) * k).floor() as i32,
        top: ((r.top - pad).max(0.0) * k).floor() as i32,
        right: ((r.right + pad) * k).ceil() as i32,
        bottom: ((r.bottom + pad) * k).ceil() as i32,
    };
    let s = notch_shoulder_for(surf, cfg);
    let body_r = if cfg.silhueta == Silhueta::Notch && s > 2.0 {
        rf(surf.left + s, surf.top, surf.right - s, surf.bottom)
    } else {
        surf
    };
    let main_r = to_rect(body_r, 3.0);
    let rgn = CreateRectRgn(main_r.left, main_r.top, main_r.right, main_r.bottom);
    if !rgn.is_invalid() && cfg.silhueta == Silhueta::Notch && s > 2.0 {
        // Inclui a faixa superior dos ombros côncavos sem bloquear a barra de menus mais abaixo
        let top_strip = to_rect(rf(surf.left, surf.top, surf.right, surf.top + s + 1.0), 1.0);
        let sub = CreateRectRgn(top_strip.left, top_strip.top, top_strip.right, top_strip.bottom);
        if !sub.is_invalid() {
            let _ = CombineRgn(rgn, rgn, sub, RGN_OR);
            let _ = DeleteObject(sub);
        }
    }
    if !rgn.is_invalid() && show_circles {
        for c in circles {
            let cr = to_rect(c.rect, 2.0);
            let sub = CreateEllipticRgn(cr.left, cr.top, cr.right + 1, cr.bottom + 1);
            if !sub.is_invalid() {
                let _ = CombineRgn(rgn, rgn, sub, RGN_OR);
                let _ = DeleteObject(sub);
            }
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

    #[test]
    fn notch_and_capsule_gallery_always_show_three_rows_and_fit_hmax() {
        for sil in [Silhueta::Notch, Silhueta::Capsula] {
            for tam in [TamanhoAberto::Compacto, TamanhoAberto::Espacoso] {
                let mut vs = VorsState::default();
                vs.cfg.silhueta = sil;
                vs.cfg.tamanho = tam;
                vs.cfg.circulos = true;
                vs.open = true;
                vs.showing_sections = true;

                let (tw, th) = open_target_size(&vs);
                let surf = rf(0.0, 0.0, tw, th);
                let area = page_rect(surf, &vs.cfg, true);
                let visible_rows = (((area.bottom - area.top + GALLERY_GAP + 0.5) / (GALLERY_TILE_H + GALLERY_GAP)).floor() as usize).clamp(1, GALLERY_ROWS);
                assert_eq!(visible_rows, 3, "gallery must show 3 rows for {sil:?}/{tam:?} (page_h={})", area.bottom - area.top);

                // Verifica todos os 16 módulos + círculos rápidos cabem dentro de window_wmax/window_hmax com margem de overshoot
                vs.showing_sections = false;
                let wm = window_wmax(&vs.cfg, vs.mon_w_pt);
                let hm = window_hmax(&vs.cfg, vs.mon_h_pt);
                for m in VorsModule::ALL {
                    vs.active_module = m;
                    let (mw, mh) = open_target_size(&vs);
                    let msurf = rf((wm - mw) * 0.5, 0.0, (wm + mw) * 0.5, mh);
                    let circles = quick_circles(msurf, &vs.cfg, 26.0, false, 1.0);
                    assert_eq!(circles.len(), 5);
                    assert!(circles[0].rect.left >= 0.0, "left circle clipped for {m:?} {sil:?}/{tam:?}");
                    assert!(circles[2].rect.right <= wm, "right circle clipped for {m:?} {sil:?}/{tam:?}");
                    assert!(circles[4].rect.bottom + OVERSHOOT_LIMIT <= hm + 2.0, "bottom circle clipped for {m:?} {sil:?}/{tam:?} ({} vs {hm})", circles[4].rect.bottom);
                }
            }
        }
    }

    #[test]
    fn custom_circles_proportions_and_small_dpi_monitor_stay_in_bounds() {
        let mut vs = VorsState::default();
        vs.cfg.silhueta = Silhueta::Notch;
        vs.cfg.circulos = true;
        vs.cfg.custom.open_width_pct = 125;
        vs.cfg.custom.open_height_pct = 120;
        vs.cfg.custom.corner_radius = 34.0;
        vs.cfg.custom.shoulder_width = 22.0;
        vs.cfg.custom.circle_visible = [true, false, true, true, false];
        vs.cfg.custom.circle_actions[0] = CircleAction::Agents;
        vs.mon_w_pt = 900.0;
        vs.mon_h_pt = 540.0;
        vs.open = true;
        vs.showing_sections = true;

        let wm = window_wmax(&vs.cfg, vs.mon_w_pt);
        let hm = window_hmax(&vs.cfg, vs.mon_h_pt);
        let (tw, th) = open_target_size(&vs);
        assert!(tw <= wm);
        assert!(th <= hm);
        let surf = rf((wm - tw) * 0.5, 0.0, (wm + tw) * 0.5, th);
        let circles = quick_circles(surf, &vs.cfg, 26.0, false, 1.0);
        assert_eq!(circles.len(), 3);
        assert_eq!(circles[0].id, 0);
        assert_eq!(circles[0].action, CircleAction::Agents);
        assert_eq!(circles[1].id, 2);
        assert_eq!(circles[2].id, 3);
        for c in &circles {
            assert!(c.rect.left >= -0.5 && c.rect.right <= wm + 0.5, "circle {:?} out of width {wm}", c.rect);
        }
    }
}
