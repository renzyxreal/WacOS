//! Editor Visual do modo Vorssaint (Ajustes do Sistema → Ilha Dinâmica → Editor Visual Vorssaint).
//! Fornece prévia ao vivo em Direct2D (Notch/Cápsula, aberto/fechado, 5 círculos clicáveis e grade
//! dos módulos na ordem personalizada), edição dos 5 círculos rápidos, reordenação e visibilidade
//! dos 16 módulos da galeria, dimensões/proporções do Notch, velocidade/easing e restauração de padrões.

use std::sync::atomic::{AtomicBool, Ordering};

use comum::app2d;
use comum::vorssaint::{
    self, keys, CircleAction, CustomSpec, EasingPreset, CIRCLE_SLOTS, DEF_ANIM_SPEED_PCT,
    DEF_CLOSED_DELTA, DEF_CORNER_RADIUS, DEF_HEIGHT_PCT, DEF_SHOULDER_WIDTH, DEF_WIDTH_PCT,
    MAX_ANIM_SPEED_PCT, MAX_CLOSED_DELTA, MAX_CORNER_RADIUS, MAX_HEIGHT_PCT, MAX_SHOULDER_WIDTH,
    MAX_WIDTH_PCT, MIN_ANIM_SPEED_PCT, MIN_CLOSED_DELTA, MIN_CORNER_RADIUS, MIN_HEIGHT_PCT,
    MIN_SHOULDER_WIDTH, MIN_WIDTH_PCT, MODULES, MODULE_COUNT, RESET_DEFAULTS, SLOT_LABELS_PT,
};
use comum::windows::Win32::Graphics::Direct2D::Common::*;
use comum::windows::Win32::Graphics::Direct2D::*;
use comum::windows::Win32::Graphics::DirectWrite::*;
use comum::{col, ell, pt, rf, tr, Cor, Ponto, RectF};

use crate::modelo::*;
use crate::paginas::{
    button, custom, fill_ellipse, fill_rr, g, g1, gradient, note, on_click_at, popup,
    push_page, push_round, slider, stroke_rr, toggle,
};
use crate::{dark, menu, rebuild, redraw, set_setting, set_settings_batch, setting, tahoe_on, text, text_raw, text_width};

/// Estado local da prévia: `false` = aberto (padrão), `true` = fechado (para ajustar largura/ombro fechado).
static PREVIEW_CLOSED: AtomicBool = AtomicBool::new(false);

const KAPPA: f32 = 0.552_284_75;

#[derive(Clone)]
struct PreviewState {
    is_notch: bool,
    hide_when_idle: bool,
    compact: bool,
    master_circles: bool,
    outline: bool,
    glass: bool,
    custom: CustomSpec,
}

fn read_preview_state() -> PreviewState {
    let estilo = setting(keys::ESTILO, "notch");
    let is_notch = !matches!(estilo.as_str(), "ilha" | "capsula" | "notificacao");
    let hide_when_idle = estilo == "notificacao";
    let compact = setting(keys::TAMANHO, "espacoso") == "compacto";
    let master_circles = setting(keys::CIRCULOS, "1") != "0";
    let outline = setting(keys::CONTORNO, "0") == "1";
    let glass = setting(keys::VIDRO, "0") == "1";
    let custom = CustomSpec::from_getter(setting);
    PreviewState { is_notch, hide_when_idle, compact, master_circles, outline, glass, custom }
}

fn rgb(c: u32, a: f32) -> Cor {
    col(((c >> 16) & 255) as f32 / 255.0, ((c >> 8) & 255) as f32 / 255.0, (c & 255) as f32 / 255.0, a)
}

fn has_pt(r: RectF, p: Ponto) -> bool {
    p.x >= r.left && p.x <= r.right && p.y >= r.top && p.y <= r.bottom
}

fn dist2(a: Ponto, b: Ponto) -> f32 {
    let dx = a.x - b.x;
    let dy = a.y - b.y;
    dx * dx + dy * dy
}

/// Constrói a silhueta exata do Vorssaint (Notch com curvas cúbicas κ=0.55228475 ou Cápsula).
fn build_preview_silhouette(surf: RectF, is_notch: bool, shoulder: f32, bottom_r: f32) -> Option<ID2D1PathGeometry> {
    let d2d = app2d::d2d();
    let geo = unsafe { d2d.CreatePathGeometry().ok()? };
    let sink = unsafe { geo.Open().ok()? };

    let l = surf.left;
    let t = surf.top;
    let r = surf.right;
    let b = surf.bottom;
    let w = (r - l).max(8.0);
    let h = (b - t).max(8.0);

    unsafe {
        if is_notch {
            let s = shoulder.clamp(2.0, (w * 0.24).min(h * 0.45));
            let rad = bottom_r.clamp(3.0, ((w - 2.0 * s) * 0.5).min((h - s).max(3.0)));
            let ks = s * KAPPA;
            let kr = rad * KAPPA;

            sink.BeginFigure(pt(l, t), D2D1_FIGURE_BEGIN_FILLED);
            sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                point1: pt(l + ks, t),
                point2: pt(l + s, t + s - ks),
                point3: pt(l + s, t + s),
            });
            sink.AddLine(pt(l + s, b - rad));
            sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                point1: pt(l + s, b - rad + kr),
                point2: pt(l + s + rad - kr, b),
                point3: pt(l + s + rad, b),
            });
            sink.AddLine(pt(r - s - rad, b));
            sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                point1: pt(r - s - rad + kr, b),
                point2: pt(r - s, b - rad + kr),
                point3: pt(r - s, b - rad),
            });
            sink.AddLine(pt(r - s, t + s));
            sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                point1: pt(r - s, t + s - ks),
                point2: pt(r - ks, t),
                point3: pt(r, t),
            });
            sink.EndFigure(D2D1_FIGURE_END_CLOSED);
        } else {
            let rad = bottom_r.clamp(3.0, (w * 0.5).min(h * 0.5));
            let kr = rad * KAPPA;
            sink.BeginFigure(pt(l + rad, t), D2D1_FIGURE_BEGIN_FILLED);
            sink.AddLine(pt(r - rad, t));
            sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                point1: pt(r - rad + kr, t),
                point2: pt(r, t + rad - kr),
                point3: pt(r, t + rad),
            });
            sink.AddLine(pt(r, b - rad));
            sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                point1: pt(r, b - rad + kr),
                point2: pt(r - rad + kr, b),
                point3: pt(r - rad, b),
            });
            sink.AddLine(pt(l + rad, b));
            sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                point1: pt(l + rad - kr, b),
                point2: pt(l, b - rad + kr),
                point3: pt(l, b - rad),
            });
            sink.AddLine(pt(l, t + rad));
            sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                point1: pt(l, t + rad - kr),
                point2: pt(l + rad - kr, t),
                point3: pt(l + rad, t),
            });
            sink.EndFigure(D2D1_FIGURE_END_CLOSED);
        }
        let _ = sink.Close();
    }
    Some(geo)
}

#[derive(Clone, Copy)]
struct PreviewGeometry {
    stage: RectF,
    surf: RectF,
    shoulder: f32,
    radius: f32,
    circle_r: f32,
    circle_centers: [Ponto; CIRCLE_SLOTS],
    seg_open: RectF,
    seg_closed: RectF,
}

fn compute_preview_geometry(rr: RectF, st: &PreviewState, closed: bool, compact_card: bool) -> PreviewGeometry {
    let pad = if compact_card { 10.0 } else { 12.0 };
    let stage = rf(rr.left + pad, rr.top + pad, rr.right - pad, rr.bottom - pad);
    let stage_w = (stage.right - stage.left).max(120.0);
    let stage_h = (stage.bottom - stage.top).max(80.0);
    let cx = (stage.left + stage.right) * 0.5;

    let (surf, shoulder, radius, circle_r) = if closed {
        let base_closed_w = 186.0;
        let real_w = st.custom.clamp_closed_width(base_closed_w, 1440.0);
        let scale = if compact_card { 0.62 } else { 0.78 };
        let w = (real_w * scale).clamp(90.0, stage_w - 48.0);
        let h = if compact_card { 22.0 } else { 28.0 };
        let top = if st.is_notch { stage.top } else { stage.top + 8.0 };
        let s = if st.is_notch { (st.custom.shoulder_width * scale).clamp(4.0, 14.0) } else { 0.0 };
        let rad = if st.is_notch {
            (st.custom.corner_radius * 0.42 * scale).clamp(6.0, h * 0.5)
        } else {
            h * 0.5
        };
        (rf(cx - w * 0.5, top, cx + w * 0.5, top + h), s, rad, 10.0)
    } else {
        let base_body_w = if st.compact { 480.0 } else { 560.0 };
        let base_h = if st.compact { 268.0 } else { 300.0 };
        let wf = st.custom.open_width_pct as f32 / 100.0;
        let hf = st.custom.open_height_pct as f32 / 100.0;
        let real_body_w = base_body_w * wf;
        let real_h = base_h * hf;
        let notch_extra = if st.is_notch { 2.0 * st.custom.shoulder_width } else { 0.0 };
        let real_total_w = real_body_w + notch_extra;

        let foot_reserve = if compact_card { 14.0 } else { 38.0 };
        let side_reserve = if compact_card { 62.0 } else { 88.0 };
        let bottom_circle_reserve = if compact_card { 24.0 } else { 34.0 };
        let avail_w = (stage_w - side_reserve).max(130.0);
        let avail_h = (stage_h - foot_reserve - bottom_circle_reserve - if st.is_notch { 2.0 } else { 10.0 }).max(58.0);

        let scale = (avail_w / 720.0).min(avail_h / 370.0).clamp(0.20, 0.40);
        let w = (real_total_w * scale).clamp(112.0, avail_w);
        let h = (real_h * scale).clamp(52.0, avail_h);
        let top = if st.is_notch { stage.top } else { stage.top + 8.0 };
        let s = if st.is_notch { (st.custom.shoulder_width * scale).clamp(3.0, 12.0) } else { 0.0 };
        let rad = (st.custom.corner_radius * scale).clamp(4.0, (h * 0.36).min(18.0));
        let cr = if compact_card { 8.5 } else { 11.5 };
        (rf(cx - w * 0.5, top, cx + w * 0.5, top + h), s, rad, cr)
    };

    let gap_x = if compact_card { 6.0 } else { 8.5 };
    let gap_y = if compact_card { 5.0 } else { 7.5 };
    let gap_bot = if compact_card { 5.5 } else { 7.5 };
    let lx = surf.left + shoulder - gap_x - circle_r;
    let rx = surf.right - shoulder + gap_x + circle_r;
    let cy = (surf.top + surf.bottom) * 0.5;
    let dy = circle_r + gap_y * 0.5;
    let by = surf.bottom + gap_bot + circle_r;

    let circle_centers = [
        pt(lx, cy - dy), // 0: Esquerda superior
        pt(lx, cy + dy), // 1: Esquerda inferior
        pt(rx, cy - dy), // 2: Direita superior
        pt(rx, cy + dy), // 3: Direita inferior
        pt(cx, by),      // 4: Base central
    ];

    let pill_h = 22.0;
    let pill_y = stage.bottom - 8.0 - pill_h;
    let seg_w = 56.0;
    let seg_open = rf(stage.left + 10.0, pill_y, stage.left + 10.0 + seg_w, pill_y + pill_h);
    let seg_closed = rf(seg_open.right + 2.0, pill_y, seg_open.right + 2.0 + seg_w, pill_y + pill_h);

    PreviewGeometry { stage, surf, shoulder, radius, circle_r, circle_centers, seg_open, seg_closed }
}

unsafe fn draw_glyph_centered(c: &Ctx, glyph: u16, center: Ponto, size: f32, color: Cor) {
    let r = rf(center.x - size, center.y - size, center.x + size, center.y + size);
    let tf = if size <= 10.0 { &c.glyph_small } else { &c.glyph };
    text_raw(c, &g1(glyph), r, tf, color);
}

fn draw_stage_preview(c: &Ctx, rr: RectF, compact_card: bool) {
    let st = read_preview_state();
    let closed = !compact_card && PREVIEW_CLOSED.load(Ordering::Relaxed);
    let g = compute_preview_geometry(rr, &st, closed, compact_card);
    let is_dark = dark();

    unsafe {
        let clipped = push_round(c, g.stage, 12.0);

        // Fundo estilo desktop macOS (gradiente profundo no escuro, céu suave no claro)
        let stops = if is_dark {
            [
                (0.0, col(0.09, 0.13, 0.24, 1.0)),
                (0.55, col(0.14, 0.17, 0.28, 1.0)),
                (1.0, col(0.10, 0.11, 0.18, 1.0)),
            ]
        } else {
            [
                (0.0, col(0.68, 0.78, 0.92, 1.0)),
                (0.55, col(0.76, 0.83, 0.93, 1.0)),
                (1.0, col(0.66, 0.74, 0.88, 1.0)),
            ]
        };
        if let Some(bg) = gradient(c, &stops, pt(g.stage.left, g.stage.top), pt(g.stage.right, g.stage.bottom)) {
            c.rt.FillRectangle(&g.stage, &bg);
        } else {
            fill_rr(c, g.stage, 12.0, col(0.12, 0.14, 0.22, 1.0));
        }

        // Glow ambiente suave (gradiente radial real, sem borda dura)
        let glow_c = pt((g.stage.left + g.stage.right) * 0.5, g.stage.top + 38.0);
        let glow_rx = (g.stage.right - g.stage.left) * 0.42;
        let glow_ry = (g.stage.bottom - g.stage.top) * 0.68;
        let glow_stops = if is_dark {
            [
                D2D1_GRADIENT_STOP { position: 0.0, color: col(0.32, 0.50, 1.0, 0.20) },
                D2D1_GRADIENT_STOP { position: 0.55, color: col(0.28, 0.42, 0.90, 0.07) },
                D2D1_GRADIENT_STOP { position: 1.0, color: col(0.20, 0.30, 0.70, 0.0) },
            ]
        } else {
            [
                D2D1_GRADIENT_STOP { position: 0.0, color: col(1.0, 1.0, 1.0, 0.34) },
                D2D1_GRADIENT_STOP { position: 0.55, color: col(1.0, 1.0, 1.0, 0.10) },
                D2D1_GRADIENT_STOP { position: 1.0, color: col(1.0, 1.0, 1.0, 0.0) },
            ]
        };
        if let Ok(gs) = c.rt.CreateGradientStopCollection(&glow_stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP) {
            let props = D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES {
                center: glow_c,
                gradientOriginOffset: pt(0.0, 0.0),
                radiusX: glow_rx,
                radiusY: glow_ry,
            };
            if let Ok(rb) = c.rt.CreateRadialGradientBrush(&props, None, &gs) {
                c.rt.FillRectangle(&g.stage, &rb);
            }
        }

        // Barra de menus simulada no topo
        let bar_h = if compact_card { 14.0 } else { 17.0 };
        let bar = rf(g.stage.left, g.stage.top, g.stage.right, g.stage.top + bar_h);
        c.br.SetColor(&if is_dark { col(0.0, 0.0, 0.0, 0.34) } else { col(1.0, 1.0, 1.0, 0.42) });
        c.rt.FillRectangle(&bar, &c.br);
        let bar_fg = if is_dark { col(1.0, 1.0, 1.0, 0.55) } else { col(0.0, 0.0, 0.0, 0.55) };
        fill_ellipse(c, pt(bar.left + 12.0, bar.top + bar_h * 0.5), 2.8, bar_fg);
        fill_rr(c, rf(bar.left + 21.0, bar.top + bar_h * 0.5 - 1.5, bar.left + 44.0, bar.top + bar_h * 0.5 + 1.5), 1.5, bar_fg);
        fill_rr(c, rf(bar.right - 34.0, bar.top + bar_h * 0.5 - 1.5, bar.right - 12.0, bar.top + bar_h * 0.5 + 1.5), 1.5, bar_fg);

        // Silhueta ao vivo do Vorssaint
        if let Some(geo) = build_preview_silhouette(g.surf, st.is_notch, g.shoulder, g.radius) {
            let body_col = if st.glass { col(0.06, 0.07, 0.10, 0.80) } else { col(0.0, 0.0, 0.0, 1.0) };
            c.br.SetColor(&body_col);
            c.rt.FillGeometry(&geo, &c.br, None);

            let rim = if st.outline {
                col(1.0, 1.0, 1.0, 0.42)
            } else if st.glass {
                col(1.0, 1.0, 1.0, 0.22)
            } else {
                col(1.0, 1.0, 1.0, 0.12)
            };
            c.br.SetColor(&rim);
            c.rt.DrawGeometry(&geo, &c.br, if st.outline { 1.2 } else { 0.8 }, None);
        }

        // Conteúdo interno da prévia
        let inner = rf(
            g.surf.left + g.shoulder + if compact_card { 6.0 } else { 10.0 },
            g.surf.top + if st.is_notch { 7.0 } else { 6.0 },
            g.surf.right - g.shoulder - if compact_card { 6.0 } else { 10.0 },
            g.surf.bottom - if compact_card { 6.0 } else { 9.0 },
        );

        if closed {
            // Estado fechado: mini capa de música à esquerda + ondas de áudio à direita
            let mid_y = (g.surf.top + g.surf.bottom) * 0.5;
            let art = rf(inner.left, mid_y - 6.0, inner.left + 12.0, mid_y + 6.0);
            fill_rr(c, art, 3.0, col(1.0, 0.22, 0.37, 0.92));
            let eq_x = inner.right - 16.0;
            for (i, bh) in [5.0f32, 10.0, 7.0, 11.0].iter().enumerate() {
                let x = eq_x + i as f32 * 4.0;
                fill_rr(c, rf(x, mid_y - bh * 0.5, x + 2.2, mid_y + bh * 0.5), 1.1, col(1.0, 1.0, 1.0, 0.82));
            }
        } else {
            // Faixa superior simulada (pill de busca + badge de contagem)
            let band_h = if compact_card { 8.0 } else { 11.0 };
            let band_r = rf(inner.left, inner.top, inner.right, inner.top + band_h);
            fill_rr(c, rf(band_r.left, band_r.top + 1.0, band_r.left + 38.0, band_r.bottom - 1.0), 4.0, col(1.0, 1.0, 1.0, 0.12));
            if !st.custom.has_sections_circle(st.master_circles) {
                fill_ellipse(c, pt(band_r.right - 6.0, (band_r.top + band_r.bottom) * 0.5), 3.2, col(0.04, 0.52, 1.0, 0.95));
            } else {
                fill_ellipse(c, pt(band_r.right - 5.0, (band_r.top + band_r.bottom) * 0.5), 2.5, col(1.0, 1.0, 1.0, 0.32));
            }

            // Grade miniatura com os módulos visíveis na ordem atual
            let grid_top = band_r.bottom + if compact_card { 5.0 } else { 7.0 };
            let grid_h = (inner.bottom - grid_top).max(10.0);
            let grid_w = (inner.right - inner.left).max(40.0);
            let cols: usize = if st.compact { 4 } else { 5 };
            let rows: usize = if compact_card { 2 } else if grid_h >= 62.0 { 3 } else { 2 };
            let gap = if compact_card { 3.5 } else { 4.5 };
            let tw = ((grid_w - (cols as f32 - 1.0) * gap) / cols as f32).max(12.0);
            let th = ((grid_h - (rows as f32 - 1.0) * gap) / rows as f32).clamp(11.0, 28.0);

            let vis_mods = st.custom.visible_modules();
            for (slot_i, &mod_idx) in vis_mods.iter().take(cols * rows).enumerate() {
                let row = slot_i / cols;
                let col_i = slot_i % cols;
                let x = inner.left + col_i as f32 * (tw + gap);
                let y = grid_top + row as f32 * (th + gap);
                let tile_r = rf(x, y, x + tw, y + th);
                fill_rr(c, tile_r, if compact_card { 4.0 } else { 5.5 }, col(1.0, 1.0, 1.0, 0.085));
                stroke_rr(c, tile_r, if compact_card { 4.0 } else { 5.5 }, col(1.0, 1.0, 1.0, 0.09), 0.6);
                let meta = &MODULES[mod_idx];
                let tint = rgb(meta.accent_rgb, 0.92);
                let ic = pt((tile_r.left + tile_r.right) * 0.5, (tile_r.top + tile_r.bottom) * 0.5);
                if th >= 17.0 && tw >= 18.0 {
                    draw_glyph_centered(c, meta.glyph, ic, 7.5, tint);
                } else {
                    fill_ellipse(c, ic, 3.0, tint);
                }
            }

            // 5 Círculos de acesso rápido ao redor do Notch/Cápsula aberto
            if st.master_circles {
                for i in 0..CIRCLE_SLOTS {
                    let center = g.circle_centers[i];
                    let visible = st.custom.circle_visible[i];
                    let act = st.custom.circle_actions[i];
                    if visible {
                        fill_ellipse(c, center, g.circle_r, if st.glass { col(0.06, 0.07, 0.10, 0.85) } else { col(0.0, 0.0, 0.0, 0.98) });
                        c.br.SetColor(&if st.outline { col(1.0, 1.0, 1.0, 0.40) } else { col(1.0, 1.0, 1.0, 0.16) });
                        c.rt.DrawEllipse(&ell(center, g.circle_r, g.circle_r), &c.br, 0.9, None);
                        draw_glyph_centered(c, act.glyph(), center, if compact_card { 7.0 } else { 9.0 }, rgb(act.accent_rgb(), 0.95));
                    } else if !compact_card {
                        // Slot oculto (fantasma clicável para reativar direto na prévia)
                        fill_ellipse(c, center, g.circle_r, col(0.0, 0.0, 0.0, 0.24));
                        c.br.SetColor(&col(1.0, 1.0, 1.0, 0.20));
                        c.rt.DrawEllipse(&ell(center, g.circle_r, g.circle_r), &c.br, 0.8, None);
                        draw_glyph_centered(c, act.glyph(), center, 8.5, col(1.0, 1.0, 1.0, 0.26));
                    }
                }
            }
        }

        // Rodapé do palco: toggle Aberto/Fechado + telemetria em tempo real (apenas no Editor completo)
        if !compact_card {
            let seg_bg = rf(g.seg_open.left - 2.0, g.seg_open.top - 2.0, g.seg_closed.right + 2.0, g.seg_closed.bottom + 2.0);
            fill_rr(c, seg_bg, 13.0, col(0.0, 0.0, 0.0, 0.44));
            stroke_rr(c, seg_bg, 13.0, col(1.0, 1.0, 1.0, 0.14), 0.7);

            let active_r = if closed { g.seg_closed } else { g.seg_open };
            fill_rr(c, active_r, 11.0, col(1.0, 1.0, 1.0, 0.20));

            let _ = comum::cjk::alinhar(&c.note, DWRITE_TEXT_ALIGNMENT_CENTER);
            text(c, "Aberto", g.seg_open, &c.note, if !closed { col(1.0, 1.0, 1.0, 0.96) } else { col(1.0, 1.0, 1.0, 0.58) });
            text(c, "Fechado", g.seg_closed, &c.note, if closed { col(1.0, 1.0, 1.0, 0.96) } else { col(1.0, 1.0, 1.0, 0.58) });
            let _ = comum::cjk::alinhar(&c.note, DWRITE_TEXT_ALIGNMENT_LEADING);

            // Badge de telemetria ao vivo à direita
            let shape_lbl = if st.hide_when_idle {
                tr("Ociosa")
            } else if st.is_notch {
                "Notch".to_string()
            } else {
                tr("Cápsula")
            };
            let vis_c = st.custom.circle_visible.iter().filter(|&&v| v).count();
            let vis_m = st.custom.visible_count();
            let speed_x = st.custom.anim_speed_pct as f32 / 100.0;
            let info = if closed {
                format!(
                    "{shape_lbl} · {:+} pt · s{} · {:.1}×",
                    st.custom.closed_width_delta.round() as i32,
                    st.custom.shoulder_width.round() as i32,
                    speed_x
                )
            } else {
                format!(
                    "{shape_lbl} · {}%×{}% · r{} · s{} · {vis_c}/5 · {vis_m}/16",
                    st.custom.open_width_pct,
                    st.custom.open_height_pct,
                    st.custom.corner_radius.round() as i32,
                    st.custom.shoulder_width.round() as i32
                )
            };
            let info_w = (text_width(&info, &c.note) + 18.0).min((g.stage.right - seg_bg.right - 16.0).max(90.0));
            let info_r = rf(g.stage.right - 10.0 - info_w, seg_bg.top, g.stage.right - 10.0, seg_bg.bottom);
            fill_rr(c, info_r, 13.0, col(0.0, 0.0, 0.0, 0.44));
            stroke_rr(c, info_r, 13.0, col(1.0, 1.0, 1.0, 0.14), 0.7);
            let _ = comum::cjk::alinhar(&c.note, DWRITE_TEXT_ALIGNMENT_CENTER);
            text_raw(c, &info, info_r, &c.note, col(1.0, 1.0, 1.0, 0.88));
            let _ = comum::cjk::alinhar(&c.note, DWRITE_TEXT_ALIGNMENT_LEADING);
        }

        if clipped {
            c.rt.PopLayer();
        }
        stroke_rr(c, g.stage, 12.0, if is_dark { col(1.0, 1.0, 1.0, 0.12) } else { col(0.0, 0.0, 0.0, 0.10) }, 1.0);
    }
}

/// Resumo curto exibido na linha de link da página principal da Ilha Dinâmica.
pub fn summary_badge() -> String {
    let st = read_preview_state();
    let vis_c = if st.master_circles {
        st.custom.circle_visible.iter().filter(|&&v| v).count()
    } else {
        0
    };
    let vis_m = st.custom.visible_count();
    format!("{}% · {vis_c}/5 · {vis_m}/16", st.custom.open_width_pct)
}

/// Cartão compacto de prévia ao vivo embutido em Ajustes → Ilha Dinâmica (modo Vorssaint).
/// Clicar abre diretamente o Editor Visual completo.
pub fn mini_preview_row() -> Row {
    let r = custom(126.0, |c, rr| draw_stage_preview(c, rr, true));
    on_click_at(r, |_, _| {
        push_page("Editor Visual Vorssaint", pagina);
    })
}

fn preview_row() -> Row {
    let r = custom(236.0, |c, rr| draw_stage_preview(c, rr, false));
    on_click_at(r, |p, rr| {
        let st = read_preview_state();
        let closed = PREVIEW_CLOSED.load(Ordering::Relaxed);
        let g = compute_preview_geometry(rr, &st, closed, false);

        if has_pt(g.seg_open, p) {
            PREVIEW_CLOSED.store(false, Ordering::Relaxed);
            redraw();
            return;
        }
        if has_pt(g.seg_closed, p) {
            PREVIEW_CLOSED.store(true, Ordering::Relaxed);
            redraw();
            return;
        }
        if !closed && st.master_circles {
            let hit_r2 = (g.circle_r + 5.0) * (g.circle_r + 5.0);
            for (slot, &center) in g.circle_centers.iter().enumerate() {
                if dist2(p, center) <= hit_r2 {
                    let mut spec = st.custom.clone();
                    spec.circle_visible[slot] = !spec.circle_visible[slot];
                    set_setting(keys::CIRCULO_VIS, &spec.serialize_circle_vis());
                    rebuild();
                    return;
                }
            }
        }
    })
}

fn slider_def(
    label: &str,
    mn: f32,
    mx: f32,
    def: f32,
    get: impl Fn() -> f32 + 'static,
    set: impl Fn(f32) + 'static,
    min_g: &str,
    max_g: &str,
) -> Row {
    let mut r = slider(label, mn, mx, get, set, min_g, max_g);
    r.has_def = true;
    r.def = def;
    r
}

unsafe fn draw_mini_switch(c: &Ctx, r: RectF, on: bool, enabled: bool) {
    let is_dark = dark();
    let (tw, th) = if tahoe_on() { (34.0, 16.0) } else { (26.0, 15.0) };
    let x = r.right - tw;
    let y = (r.top + r.bottom) * 0.5 - th * 0.5;
    let mut track_col = if on {
        c.accent
    } else if is_dark {
        col(1.0, 1.0, 1.0, 0.18)
    } else {
        col(0.0, 0.0, 0.0, 0.11)
    };
    if !enabled {
        track_col.a *= 0.45;
    }
    fill_rr(c, rf(x, y, x + tw, y + th), th * 0.5, track_col);
    if tahoe_on() {
        let kw = 18.0;
        let kx = if on { x + tw - 2.0 - kw } else { x + 2.0 };
        fill_rr(c, rf(kx, y + 2.0, kx + kw, y + th - 2.0), (th - 4.0) * 0.5, col(1.0, 1.0, 1.0, if enabled { 1.0 } else { 0.65 }));
    } else {
        let kr = 6.2;
        let kx = if on { x + tw - kr - 1.5 } else { x + kr + 1.5 };
        fill_ellipse(c, pt(kx, y + th * 0.5), kr, col(1.0, 1.0, 1.0, if enabled { 1.0 } else { 0.65 }));
    }
}

unsafe fn draw_up_down_mini(c: &Ctx, cx: f32, cy: f32, cl: Cor) {
    c.br.SetColor(&cl);
    c.rt.DrawLine(pt(cx - 2.8, cy - 1.6), pt(cx, cy - 4.2), &c.br, 1.2, None);
    c.rt.DrawLine(pt(cx, cy - 4.2), pt(cx + 2.8, cy - 1.6), &c.br, 1.2, None);
    c.rt.DrawLine(pt(cx - 2.8, cy + 1.6), pt(cx, cy + 4.2), &c.br, 1.2, None);
    c.rt.DrawLine(pt(cx, cy + 4.2), pt(cx + 2.8, cy + 1.6), &c.br, 1.2, None);
}

fn circle_row_layout(rr: RectF, act: CircleAction, tf: &IDWriteTextFormat) -> (RectF, RectF) {
    let sw_w = if tahoe_on() { 34.0 } else { 26.0 };
    let sw_r = rf(rr.right - 12.0 - sw_w, rr.top + 6.0, rr.right - 12.0, rr.bottom - 6.0);
    let lbl_w = text_width(act.label_pt(), tf);
    let max_pill_w = ((rr.right - rr.left) * 0.42).clamp(112.0, 196.0);
    let pill_w = (lbl_w + 34.0).clamp(108.0, max_pill_w);
    let cy = (rr.top + rr.bottom) * 0.5;
    let pill_r = rf(sw_r.left - 12.0 - pill_w, cy - 12.0, sw_r.left - 12.0, cy + 12.0);
    (pill_r, sw_r)
}

fn circle_slot_row(slot: usize) -> Row {
    let r = custom(44.0, move |c, rr| {
        let st = read_preview_state();
        let act = st.custom.circle_actions[slot];
        let vis = st.custom.circle_visible[slot];
        let active = st.master_circles && vis;
        let is_dark = dark();
        let cy = (rr.top + rr.bottom) * 0.5;

        let (pill_r, sw_r) = circle_row_layout(rr, act, &c.note);

        unsafe {
            // Medalha circular do slot à esquerda
            let badge_c = pt(rr.left + 23.0, cy);
            let badge_bg = if active {
                col(0.05, 0.05, 0.07, 0.96)
            } else if is_dark {
                col(1.0, 1.0, 1.0, 0.06)
            } else {
                col(0.0, 0.0, 0.0, 0.06)
            };
            fill_ellipse(c, badge_c, 13.0, badge_bg);
            c.br.SetColor(&if active {
                col(1.0, 1.0, 1.0, 0.16)
            } else {
                c.line
            });
            c.rt.DrawEllipse(&ell(badge_c, 13.0, 13.0), &c.br, 0.9, None);
            let ic_col = if active {
                rgb(act.accent_rgb(), 0.96)
            } else {
                c.text3
            };
            draw_glyph_centered(c, act.glyph(), badge_c, 10.5, ic_col);

            // Rótulo do slot (ex.: Esquerda superior)
            let lbl_col = if active { c.text } else { c.text2 };
            text(c, SLOT_LABELS_PT[slot], rf(rr.left + 44.0, rr.top, pill_r.left - 8.0, rr.bottom), &c.body, lbl_col);

            // Pílula seletora da ação
            let pill_bg = if is_dark {
                col(1.0, 1.0, 1.0, if active { 0.095 } else { 0.05 })
            } else {
                col(0.0, 0.0, 0.0, if active { 0.06 } else { 0.035 })
            };
            fill_rr(c, pill_r, 12.0, pill_bg);
            stroke_rr(c, pill_r, 12.0, c.line, 0.7);
            text(c, act.label_pt(), rf(pill_r.left + 10.0, pill_r.top, pill_r.right - 22.0, pill_r.bottom), &c.note, if active { c.text } else { c.text2 });
            draw_up_down_mini(c, pill_r.right - 12.0, cy, if active { c.text2 } else { c.text3 });

            // Interruptor de visibilidade individual
            draw_mini_switch(c, sw_r, vis, st.master_circles);
        }
    });

    on_click_at(r, move |p, rr| {
        let st = read_preview_state();
        let act = st.custom.circle_actions[slot];
        let (pill_r, sw_r) = circle_row_layout(rr, act, &crate::fmt_center());

        if p.x >= sw_r.left - 6.0 {
            let mut spec = st.custom.clone();
            spec.circle_visible[slot] = !spec.circle_visible[slot];
            set_setting(keys::CIRCULO_VIS, &spec.serialize_circle_vis());
            rebuild();
            return;
        }

        let opts: Vec<String> = CircleAction::ALL.iter().map(|a| a.label_pt().to_string()).collect();
        let cur = CircleAction::ALL.iter().position(|&a| a == act).unwrap_or(0) as i32;
        let pick = menu(pill_r, &opts, cur);
        if pick >= 0 {
            if let Some(&new_act) = CircleAction::ALL.get(pick as usize) {
                let mut spec = st.custom.clone();
                spec.circle_actions[slot] = new_act;
                set_setting(keys::CIRCULO_ACOES, &spec.serialize_circle_actions());
                rebuild();
            }
        }
    })
}

fn module_row_rects(rr: RectF) -> (RectF, RectF, RectF) {
    let cy = (rr.top + rr.bottom) * 0.5;
    let vis_w = 64.0;
    let btn_w = 26.0;
    let vis_r = rf(rr.right - 10.0 - vis_w, cy - 11.5, rr.right - 10.0, cy + 11.5);
    let down_r = rf(vis_r.left - 8.0 - btn_w, cy - 11.5, vis_r.left - 8.0, cy + 11.5);
    let up_r = rf(down_r.left - 4.0 - btn_w, cy - 11.5, down_r.left - 4.0, cy + 11.5);
    (up_r, down_r, vis_r)
}

fn module_order_row(pos: usize) -> Row {
    let r = custom(40.0, move |c, rr| {
        let st = read_preview_state();
        let mod_idx = st.custom.module_order[pos];
        let meta = &MODULES[mod_idx];
        let hidden = st.custom.module_hidden[mod_idx];
        let can_hide = hidden || st.custom.visible_count() > 1;
        let can_up = pos > 0;
        let can_down = pos + 1 < MODULE_COUNT;
        let is_dark = dark();
        let cy = (rr.top + rr.bottom) * 0.5;
        let (up_r, down_r, vis_r) = module_row_rects(rr);

        unsafe {
            // Posição ordinal (#1..#16)
            let rank = format!("{}", pos + 1);
            let _ = comum::cjk::alinhar(&c.note, DWRITE_TEXT_ALIGNMENT_CENTER);
            text_raw(c, &rank, rf(rr.left + 8.0, rr.top, rr.left + 30.0, rr.bottom), &c.note, c.text3);
            let _ = comum::cjk::alinhar(&c.note, DWRITE_TEXT_ALIGNMENT_LEADING);

            // Badge do módulo
            let ic_r = rf(rr.left + 34.0, cy - 11.0, rr.left + 56.0, cy + 11.0);
            let badge_bg = if !hidden {
                col(0.06, 0.06, 0.09, 0.94)
            } else if is_dark {
                col(1.0, 1.0, 1.0, 0.05)
            } else {
                col(0.0, 0.0, 0.0, 0.05)
            };
            fill_rr(c, ic_r, 6.0, badge_bg);
            stroke_rr(c, ic_r, 6.0, if !hidden { col(1.0, 1.0, 1.0, 0.12) } else { c.line }, 0.7);
            let ic_c = pt((ic_r.left + ic_r.right) * 0.5, cy);
            draw_glyph_centered(c, meta.glyph, ic_c, 9.5, if !hidden { rgb(meta.accent_rgb, 0.95) } else { c.text3 });

            // Título + atalho Ctrl+Alt+X quando couber
            let title_x = rr.left + 64.0;
            let title_max_r = up_r.left - 8.0;
            text(c, meta.title_pt, rf(title_x, rr.top, title_max_r, rr.bottom), &c.body, if !hidden { c.text } else { c.text3 });
            let title_w = text_width(meta.title_pt, &c.body);
            let key_x = title_x + title_w + 8.0;
            if key_x + 64.0 <= title_max_r {
                let sc = format!("Ctrl+Alt+{}", meta.key);
                text_raw(c, &sc, rf(key_x, rr.top, title_max_r, rr.bottom), &c.note, c.text3);
            }

            // Botões ↑ / ↓ de reordenação
            let btn_bg = |en: bool| {
                if is_dark {
                    col(1.0, 1.0, 1.0, if en { 0.09 } else { 0.03 })
                } else {
                    col(0.0, 0.0, 0.0, if en { 0.06 } else { 0.025 })
                }
            };
            fill_rr(c, up_r, 6.0, btn_bg(can_up));
            stroke_rr(c, up_r, 6.0, c.line, 0.6);
            draw_glyph_centered(c, 0xE70E, pt((up_r.left + up_r.right) * 0.5, cy), 8.5, if can_up { c.text } else { c.text3 });

            fill_rr(c, down_r, 6.0, btn_bg(can_down));
            stroke_rr(c, down_r, 6.0, c.line, 0.6);
            draw_glyph_centered(c, 0xE74B, pt((down_r.left + down_r.right) * 0.5, cy), 8.5, if can_down { c.text } else { c.text3 });

            // Pílula Visível / Oculto
            let (vis_bg, vis_fg, vis_lbl) = if !hidden {
                (
                    col(c.accent.r, c.accent.g, c.accent.b, if can_hide { 0.16 } else { 0.09 }),
                    if can_hide { c.accent } else { c.text3 },
                    "Visível",
                )
            } else {
                (
                    if is_dark { col(1.0, 1.0, 1.0, 0.07) } else { col(0.0, 0.0, 0.0, 0.05) },
                    c.text2,
                    "Oculto",
                )
            };
            fill_rr(c, vis_r, 11.5, vis_bg);
            stroke_rr(c, vis_r, 11.5, if !hidden { col(c.accent.r, c.accent.g, c.accent.b, 0.28) } else { c.line }, 0.7);
            let _ = comum::cjk::alinhar(&c.note, DWRITE_TEXT_ALIGNMENT_CENTER);
            text(c, vis_lbl, vis_r, &c.note, vis_fg);
            let _ = comum::cjk::alinhar(&c.note, DWRITE_TEXT_ALIGNMENT_LEADING);
        }
    });

    on_click_at(r, move |p, rr| {
        let st = read_preview_state();
        let (up_r, down_r, vis_r) = module_row_rects(rr);
        let mut spec = st.custom.clone();

        if has_pt(up_r, p) {
            if vorssaint::move_module_order(&mut spec.module_order, pos, -1) {
                set_setting(keys::MODULOS_ORDEM, &spec.serialize_module_order());
                rebuild();
            }
            return;
        }
        if has_pt(down_r, p) {
            if vorssaint::move_module_order(&mut spec.module_order, pos, 1) {
                set_setting(keys::MODULOS_ORDEM, &spec.serialize_module_order());
                rebuild();
            }
            return;
        }
        if has_pt(vis_r, p) {
            let mod_idx = spec.module_order[pos];
            if !spec.module_hidden[mod_idx] && spec.visible_count() <= 1 {
                return;
            }
            spec.module_hidden[mod_idx] = !spec.module_hidden[mod_idx];
            set_setting(keys::MODULOS_OCULTOS, &spec.serialize_module_hidden());
            rebuild();
        }
    })
}

pub fn restore_vorssaint_defaults() {
    set_settings_batch(RESET_DEFAULTS);
    PREVIEW_CLOSED.store(false, Ordering::Relaxed);
    rebuild();
}

/// Subpágina completa: Editor Visual Vorssaint.
pub fn pagina() -> Page {
    let mut p = Page { title: "Editor Visual Vorssaint".into(), ..Default::default() };

    // 1. Prévia ao vivo interativa
    p.groups.push(g(
        vec![
            preview_row(),
            note("As alterações atualizam a Ilha Dinâmica na hora. Clique nos círculos da prévia para mostrar ou ocultar cada botão rápido."),
        ],
        "Prévia ao vivo",
        "",
    ));

    // 2. Dimensões e proporções do Notch
    let prop_rows = vec![
        popup(
            "Silhueta",
            &["Notch", "Cápsula", "Só quando houver algo"],
            || match setting(keys::ESTILO, "notch").as_str() {
                "ilha" | "capsula" => 1,
                "notificacao" => 2,
                _ => 0,
            },
            |i| {
                set_setting(
                    keys::ESTILO,
                    match i {
                        1 => "ilha",
                        2 => "notificacao",
                        _ => "notch",
                    },
                );
                rebuild();
            },
        ),
        popup(
            "Tamanho ao abrir",
            &["Espaçoso (560 pt)", "Compacto (480 pt)"],
            || if setting(keys::TAMANHO, "espacoso") == "compacto" { 1 } else { 0 },
            |i| {
                set_setting(keys::TAMANHO, if i == 1 { "compacto" } else { "espacoso" });
                rebuild();
            },
        ),
        slider_def(
            "Largura aberto",
            MIN_WIDTH_PCT as f32,
            MAX_WIDTH_PCT as f32,
            DEF_WIDTH_PCT as f32,
            || CustomSpec::from_getter(setting).open_width_pct as f32,
            |v| {
                let n = (v.round() as i32).clamp(MIN_WIDTH_PCT, MAX_WIDTH_PCT);
                set_setting(keys::LARGURA_PCT, &n.to_string());
                redraw();
            },
            "80%",
            "125%",
        ),
        slider_def(
            "Altura aberto",
            MIN_HEIGHT_PCT as f32,
            MAX_HEIGHT_PCT as f32,
            DEF_HEIGHT_PCT as f32,
            || CustomSpec::from_getter(setting).open_height_pct as f32,
            |v| {
                let n = (v.round() as i32).clamp(MIN_HEIGHT_PCT, MAX_HEIGHT_PCT);
                set_setting(keys::ALTURA_PCT, &n.to_string());
                redraw();
            },
            "85%",
            "120%",
        ),
        slider_def(
            "Raio dos cantos",
            MIN_CORNER_RADIUS,
            MAX_CORNER_RADIUS,
            DEF_CORNER_RADIUS,
            || CustomSpec::from_getter(setting).corner_radius,
            |v| {
                let n = (v.round() as i32).clamp(MIN_CORNER_RADIUS as i32, MAX_CORNER_RADIUS as i32);
                set_setting(keys::RAIO, &n.to_string());
                redraw();
            },
            "12",
            "36",
        ),
        slider_def(
            "Curva do ombro (Notch)",
            MIN_SHOULDER_WIDTH,
            MAX_SHOULDER_WIDTH,
            DEF_SHOULDER_WIDTH,
            || CustomSpec::from_getter(setting).shoulder_width,
            |v| {
                let n = (v.round() as i32).clamp(MIN_SHOULDER_WIDTH as i32, MAX_SHOULDER_WIDTH as i32);
                set_setting(keys::OMBRO, &n.to_string());
                redraw();
            },
            "6",
            "22",
        ),
        slider_def(
            "Largura fechado",
            MIN_CLOSED_DELTA,
            MAX_CLOSED_DELTA,
            DEF_CLOSED_DELTA,
            || CustomSpec::from_getter(setting).closed_width_delta,
            |v| {
                let n = (v.round() as i32).clamp(MIN_CLOSED_DELTA as i32, MAX_CLOSED_DELTA as i32);
                set_setting(keys::LARGURA_FECHADA, &n.to_string());
                redraw();
            },
            "-24",
            "+64",
        ),
        note("As proporções são ajustadas automaticamente aos limites seguros do DPI e da resolução do monitor atual."),
    ];
    p.groups.push(g(prop_rows, "Dimensões e proporções do Notch", ""));

    // 3. Animações e Easing
    let easing_labels: Vec<&str> = EasingPreset::ALL.iter().map(|e| e.label_pt()).collect();
    let anim_rows = vec![
        popup(
            "Curva de easing",
            &easing_labels,
            || CustomSpec::from_getter(setting).easing.index(),
            |i| {
                let e = EasingPreset::from_index(i);
                set_setting(keys::EASING, e.id());
                redraw();
            },
        ),
        slider_def(
            "Velocidade das animações",
            MIN_ANIM_SPEED_PCT as f32,
            MAX_ANIM_SPEED_PCT as f32,
            DEF_ANIM_SPEED_PCT as f32,
            || CustomSpec::from_getter(setting).anim_speed_pct as f32,
            |v| {
                let n = (((v / 5.0).round() as i32) * 5).clamp(MIN_ANIM_SPEED_PCT, MAX_ANIM_SPEED_PCT);
                set_setting(keys::ANIM_VEL, &n.to_string());
                redraw();
            },
            "0.5×",
            "2.0×",
        ),
        note("Quando “Reduzir movimento” estiver ativado no Windows, as molas e transições são simplificadas automaticamente."),
    ];
    p.groups.push(g(anim_rows, "Animação e easing", ""));

    // 4. Os 5 círculos de acesso rápido
    let mut circle_rows = vec![toggle(
        "Círculos de acesso rápido",
        || setting(keys::CIRCULOS, "1") != "0",
        |v| {
            set_setting(keys::CIRCULOS, if v { "1" } else { "0" });
            rebuild();
        },
        "Escolha a ação e a visibilidade de cada um dos 5 botões circulares flutuantes.",
    )];
    for slot in 0..CIRCLE_SLOTS {
        circle_rows.push(circle_slot_row(slot));
    }
    p.groups.push(g(circle_rows, "Círculos rápidos (5 posições)", ""));

    // 5. Galeria de Seções: reordenar e ocultar os 16 módulos
    let mut mod_rows = Vec::with_capacity(MODULE_COUNT + 1);
    for pos in 0..MODULE_COUNT {
        mod_rows.push(module_order_row(pos));
    }
    mod_rows.push(note("A ordem e a visibilidade valem para a Galeria de Seções, navegação por teclado (Ctrl+Tab) e atalhos Ctrl+Alt+letra. Ao menos um módulo permanece sempre visível."));
    p.groups.push(g(mod_rows, "Módulos da Galeria (ordem e visibilidade)", ""));

    // 6. Restaurar padrões
    p.groups.push(g(
        vec![button(
            "Restaurar padrões do Vorssaint",
            "Restaurar",
            restore_vorssaint_defaults,
            "Restaura os 5 círculos rápidos, a ordem e visibilidade dos 16 módulos, as proporções do Notch, a velocidade e o easing originais.",
        )],
        "Redefinir",
        "",
    ));

    p
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preview_geometry_stays_inside_stage_for_open_and_closed() {
        let rr = rf(0.0, 0.0, 500.0, 236.0);
        let mut st = PreviewState {
            is_notch: true,
            hide_when_idle: false,
            compact: false,
            master_circles: true,
            outline: false,
            glass: false,
            custom: CustomSpec::default(),
        };
        st.custom.open_width_pct = MAX_WIDTH_PCT;
        st.custom.open_height_pct = MAX_HEIGHT_PCT;
        st.custom.corner_radius = MAX_CORNER_RADIUS;
        st.custom.shoulder_width = MAX_SHOULDER_WIDTH;
        st.custom.closed_width_delta = MAX_CLOSED_DELTA;

        let open_g = compute_preview_geometry(rr, &st, false, false);
        assert!(open_g.surf.left > open_g.stage.left);
        assert!(open_g.surf.right < open_g.stage.right);
        assert!(open_g.surf.bottom < open_g.stage.bottom);
        for c in open_g.circle_centers {
            assert!(c.x - open_g.circle_r >= open_g.stage.left - 1.0);
            assert!(c.x + open_g.circle_r <= open_g.stage.right + 1.0);
        }

        let closed_g = compute_preview_geometry(rr, &st, true, false);
        assert!(closed_g.surf.left > closed_g.stage.left);
        assert!(closed_g.surf.right < closed_g.stage.right);
        assert!(closed_g.surf.bottom < closed_g.stage.bottom);
    }

    #[test]
    fn preview_geometry_works_for_narrow_sequoia_window() {
        let rr = rf(0.0, 0.0, 420.0, 126.0);
        let st = PreviewState {
            is_notch: false,
            hide_when_idle: false,
            compact: true,
            master_circles: true,
            outline: true,
            glass: true,
            custom: CustomSpec::default(),
        };
        let g = compute_preview_geometry(rr, &st, false, true);
        assert!(g.surf.right > g.surf.left + 80.0);
        assert!(g.surf.bottom > g.surf.top + 40.0);
        assert!(g.surf.bottom < g.stage.bottom);
    }

    #[test]
    fn all_vorssaint_editor_and_schema_strings_have_english_translations() {
        let en = comum::idioma::map_for(comum::idioma::from_code("en")).expect("en map");
        let fixed = [
            "Editor Visual Vorssaint",
            "Editor Visual do Vorssaint",
            "Prévia ao vivo",
            "Aberto",
            "Fechado",
            "Ociosa",
            "Visível",
            "Oculto",
            "Restaurar",
            "Redefinir",
            "Dimensões e proporções do Notch",
            "Largura aberto",
            "Altura aberto",
            "Raio dos cantos",
            "Curva do ombro (Notch)",
            "Largura fechado",
            "Animação e easing",
            "Curva de easing",
            "Velocidade das animações",
            "Círculos rápidos (5 posições)",
            "Módulos da Galeria (ordem e visibilidade)",
            "Restaurar padrões do Vorssaint",
        ];
        for s in fixed {
            assert!(en.contains_key(s), "missing EN translation for {s:?}");
        }
        for s in SLOT_LABELS_PT {
            assert!(en.contains_key(s), "missing EN translation for slot {s:?}");
        }
        for a in CircleAction::ALL {
            let lbl = a.label_pt();
            if !matches!(lbl, "Timer" | "Mixer" | "Downloads") {
                assert!(en.contains_key(lbl), "missing EN translation for action {lbl:?}");
            }
        }
        for e in EasingPreset::ALL {
            assert!(en.contains_key(e.label_pt()), "missing EN translation for easing {:?}", e.label_pt());
        }
        for m in MODULES {
            if !matches!(m.title_pt, "Timer" | "Mixer" | "Downloads") {
                assert!(en.contains_key(m.title_pt), "missing EN translation for module {:?}", m.title_pt);
            }
        }
    }
}
