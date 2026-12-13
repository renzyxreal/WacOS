//! Design system Direct2D + DirectWrite do modo Vorssaint: tokens de cor, squircles contínuos,
//! dígitos tabulares (`tnum`), truncagem no meio ("início…fim"), botões, sliders, medidores,
//! faders verticais de mixer, barras de equalizador e placas de estado vazio.
use std::collections::HashMap;

use comum::windows::core::Interface;
use comum::windows::Win32::Graphics::Direct2D::*;
use comum::windows::Win32::Graphics::DirectWrite::*;
use comum::{col, ell, pt, rf, rr, w, Cor, Global, RectF};

use crate::ui;
use super::glifos;

// ================= Paleta oficial (dark OLED #000 + SwiftUI system colors)
pub const C_BG: Cor = Cor { r: 0.0, g: 0.0, b: 0.0, a: 1.0 };
pub const C_WHITE: Cor = Cor { r: 1.0, g: 1.0, b: 1.0, a: 1.0 };
pub const C_TEXT2: Cor = Cor { r: 1.0, g: 1.0, b: 1.0, a: 0.58 };
pub const C_TEXT3: Cor = Cor { r: 1.0, g: 1.0, b: 1.0, a: 0.38 };
pub const C_ICON_DIM: Cor = Cor { r: 1.0, g: 1.0, b: 1.0, a: 0.55 };
pub const C_WASH: Cor = Cor { r: 1.0, g: 1.0, b: 1.0, a: 0.09 };
pub const C_CTL: Cor = Cor { r: 1.0, g: 1.0, b: 1.0, a: 0.065 };
pub const C_CTL_SEL: Cor = Cor { r: 1.0, g: 1.0, b: 1.0, a: 0.12 };
pub const C_TILE: Cor = Cor { r: 1.0, g: 1.0, b: 1.0, a: 0.045 };
pub const C_TILE_HI: Cor = Cor { r: 1.0, g: 1.0, b: 1.0, a: 0.12 };
pub const C_TILE_STROKE: Cor = Cor { r: 1.0, g: 1.0, b: 1.0, a: 0.05 };
pub const C_TILE_STROKE_HI: Cor = Cor { r: 1.0, g: 1.0, b: 1.0, a: 0.55 };
pub const C_TRACK: Cor = Cor { r: 1.0, g: 1.0, b: 1.0, a: 0.14 };
pub const C_HAIR: Cor = Cor { r: 1.0, g: 1.0, b: 1.0, a: 0.12 };
pub const C_EMPTY_PLATE: Cor = Cor { r: 1.0, g: 1.0, b: 1.0, a: 0.05 };

pub const C_PINK: Cor = Cor { r: 1.0, g: 0.216, b: 0.373, a: 1.0 };      // #FF375F
pub const C_RED: Cor = Cor { r: 1.0, g: 0.271, b: 0.227, a: 1.0 };       // #FF453A
pub const C_ORANGE: Cor = Cor { r: 1.0, g: 0.624, b: 0.039, a: 1.0 };    // #FF9F0A
pub const C_YELLOW: Cor = Cor { r: 1.0, g: 0.839, b: 0.039, a: 1.0 };    // #FFD60A
pub const C_MINT: Cor = Cor { r: 0.400, g: 0.831, b: 0.812, a: 1.0 };    // #66D4CF
pub const C_GREEN: Cor = Cor { r: 0.188, g: 0.820, b: 0.345, a: 1.0 };   // #30D158
pub const C_PURPLE: Cor = Cor { r: 0.749, g: 0.353, b: 0.949, a: 1.0 };  // #BF5AF2
pub const C_BLUE: Cor = Cor { r: 0.298, g: 0.553, b: 1.0, a: 1.0 };      // #4C8DFF
pub const C_CAL_TODAY: Cor = Cor { r: 1.0, g: 0.36, b: 0.39, a: 1.0 };

// Cores por provedor de IA
pub const C_AG_CLAUDE: Cor = Cor { r: 0.85, g: 0.47, b: 0.34, a: 1.0 };
pub const C_AG_CODEX: Cor = Cor { r: 0.49, g: 0.60, b: 1.0, a: 1.0 };
pub const C_AG_OPENCODE: Cor = Cor { r: 0.06, g: 0.73, b: 0.51, a: 1.0 };
pub const C_AG_COPILOT: Cor = Cor { r: 0.30, g: 0.78, b: 0.68, a: 1.0 };
pub const C_AG_CURSOR: Cor = Cor { r: 0.42, g: 0.48, b: 0.78, a: 1.0 };
pub const C_AG_ANTIGRAVITY: Cor = Cor { r: 0.66, g: 0.50, b: 1.0, a: 1.0 };

pub fn with_alpha(c: Cor, a: f32) -> Cor {
    Cor { r: c.r, g: c.g, b: c.b, a }
}

/// Multiplica o canal alfa existente (seguro para cores translúcidas como `C_WASH` ou `C_TEXT2`).
pub fn fade(c: Cor, k: f32) -> Cor {
    Cor { r: c.r, g: c.g, b: c.b, a: (c.a * k).clamp(0.0, 1.0) }
}

pub fn agent_color(name: &str) -> Cor {
    let low = name.to_lowercase();
    if low.contains("claude") {
        C_AG_CLAUDE
    } else if low.contains("codex") {
        C_AG_CODEX
    } else if low.contains("opencode") {
        C_AG_OPENCODE
    } else if low.contains("copilot") {
        C_AG_COPILOT
    } else if low.contains("cursor") {
        C_AG_CURSOR
    } else if low.contains("gemini") {
        C_BLUE
    } else if low.contains("grok") {
        col(0.86, 0.88, 0.92, 1.0)
    } else if low.contains("kiro") {
        C_ORANGE
    } else if low.contains("t3") {
        col(0.37, 0.61, 1.0, 1.0)
    } else {
        C_AG_ANTIGRAVITY
    }
}

// ================= Fontes com cache e dígitos tabulares
pub fn tf(size: f32, weight: DWRITE_FONT_WEIGHT, align: DWRITE_TEXT_ALIGNMENT, wrap: bool) -> IDWriteTextFormat {
    static CACHE: Global<Option<HashMap<(u32, i32, i32, bool), IDWriteTextFormat>>> = Global::new(None);
    let key = ((size * 10.0) as u32, weight.0, align.0, wrap);
    let map = CACHE.get().get_or_insert_with(HashMap::new);
    map.entry(key)
        .or_insert_with(|| {
            let f = ui::format(size, weight, false, align);
            unsafe {
                let _ = comum::cjk::quebrar(&f, if wrap { DWRITE_WORD_WRAPPING_WRAP } else { DWRITE_WORD_WRAPPING_NO_WRAP });
                let _ = f.SetParagraphAlignment(if wrap { DWRITE_PARAGRAPH_ALIGNMENT_NEAR } else { DWRITE_PARAGRAPH_ALIGNMENT_CENTER });
                let sign = ui::dw().CreateEllipsisTrimmingSign(&f).ok();
                let tr = DWRITE_TRIMMING {
                    granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                    delimiter: 0,
                    delimiterCount: 0,
                };
                let _ = f.SetTrimming(&tr, sign.as_ref());
            }
            f
        })
        .clone()
}

pub unsafe fn draw_text(
    dc: &ID2D1DeviceContext,
    br: &ID2D1SolidColorBrush,
    s: &str,
    size: f32,
    weight: DWRITE_FONT_WEIGHT,
    align: DWRITE_TEXT_ALIGNMENT,
    r: RectF,
    color: Cor,
) {
    if s.is_empty() || r.right <= r.left || r.bottom <= r.top {
        return;
    }
    let f = tf(size, weight, align, false);
    br.SetColor(&color);
    dc.DrawText(&w(s), &f, &r, br, D2D1_DRAW_TEXT_OPTIONS_CLIP, DWRITE_MEASURING_MODE_NATURAL);
}

pub unsafe fn draw_text_wrap(
    dc: &ID2D1DeviceContext,
    br: &ID2D1SolidColorBrush,
    s: &str,
    size: f32,
    weight: DWRITE_FONT_WEIGHT,
    align: DWRITE_TEXT_ALIGNMENT,
    r: RectF,
    color: Cor,
) {
    if s.is_empty() || r.right <= r.left || r.bottom <= r.top {
        return;
    }
    let f = tf(size, weight, align, true);
    br.SetColor(&color);
    dc.DrawText(&w(s), &f, &r, br, D2D1_DRAW_TEXT_OPTIONS_CLIP, DWRITE_MEASURING_MODE_NATURAL);
}

/// Desenha texto numérico com `tnum` (dígitos tabulares) para evitar jitter em relógios e porcentagens.
pub unsafe fn draw_mono(
    dc: &ID2D1DeviceContext,
    br: &ID2D1SolidColorBrush,
    s: &str,
    size: f32,
    weight: DWRITE_FONT_WEIGHT,
    align: DWRITE_TEXT_ALIGNMENT,
    r: RectF,
    color: Cor,
) {
    if s.is_empty() || r.right <= r.left || r.bottom <= r.top {
        return;
    }
    let f = tf(size, weight, align, false);
    let ws = w(s);
    if let Ok(lay) = ui::dw().CreateTextLayout(&ws, &f, (r.right - r.left).max(1.0), (r.bottom - r.top).max(1.0)) {
        if let Ok(typo) = ui::dw().CreateTypography() {
            let _ = typo.AddFontFeature(DWRITE_FONT_FEATURE {
                nameTag: DWRITE_FONT_FEATURE_TAG_TABULAR_FIGURES,
                parameter: 1,
            });
            let _ = lay.SetTypography(&typo, DWRITE_TEXT_RANGE { startPosition: 0, length: ws.len() as u32 });
        }
        br.SetColor(&color);
        dc.DrawTextLayout(pt(r.left, r.top), &lay, br, D2D1_DRAW_TEXT_OPTIONS_CLIP);
    } else {
        draw_text(dc, br, s, size, weight, align, r, color);
    }
}

pub fn measure_text_w(s: &str, size: f32, weight: DWRITE_FONT_WEIGHT) -> f32 {
    if s.is_empty() {
        return 0.0;
    }
    let f = tf(size, weight, DWRITE_TEXT_ALIGNMENT_LEADING, false);
    unsafe {
        if let Ok(lay) = ui::dw().CreateTextLayout(&w(s), &f, 2000.0, 100.0) {
            let mut m = DWRITE_TEXT_METRICS::default();
            if lay.GetMetrics(&mut m).is_ok() {
                return m.widthIncludingTrailingWhitespace;
            }
        }
    }
    s.chars().count() as f32 * size * 0.55
}

/// Truncagem no meio ("documento_lo…final.pdf") via busca binária para nomes de arquivos e dispositivos.
pub fn middle_truncate(s: &str, max_w: f32, size: f32, weight: DWRITE_FONT_WEIGHT) -> String {
    if measure_text_w(s, size, weight) <= max_w {
        return s.to_string();
    }
    let chars: Vec<char> = s.chars().collect();
    if chars.len() <= 5 {
        return s.to_string();
    }
    let make = |keep: usize| -> String {
        let left = keep / 2;
        let right = keep - left;
        chars[..left].iter().chain(std::iter::once(&'…')).chain(&chars[chars.len() - right..]).collect()
    };
    let (mut lo, mut hi) = (3usize, chars.len() - 1);
    let mut best = make(3);
    while lo <= hi {
        let mid = (lo + hi) / 2;
        let cand = make(mid);
        if measure_text_w(&cand, size, weight) <= max_w {
            best = cand;
            lo = mid + 1;
        } else if mid == 0 {
            break;
        } else {
            hi = mid - 1;
        }
    }
    best
}

// ================= Primitivas visuais (Squircles, Glifos, Botões, Sliders, Barras)
pub unsafe fn fill_squircle(dc: &ID2D1DeviceContext, br: &ID2D1SolidColorBrush, r: RectF, radius: f32, color: Cor) {
    if r.right <= r.left || r.bottom <= r.top {
        return;
    }
    br.SetColor(&color);
    if let Ok(geo) = ui::d2d().CreatePathGeometry() {
        if let Ok(sk) = geo.Open() {
            comum::squircle::sq_retangulo(&sk, r, radius);
            if sk.Close().is_ok() {
                dc.FillGeometry(&geo, br, None);
                return;
            }
        }
    }
    dc.FillRoundedRectangle(&rr(r, radius, radius), br);
}

pub unsafe fn stroke_squircle(dc: &ID2D1DeviceContext, br: &ID2D1SolidColorBrush, r: RectF, radius: f32, width: f32, color: Cor) {
    if r.right <= r.left || r.bottom <= r.top {
        return;
    }
    br.SetColor(&color);
    if let Ok(geo) = ui::d2d().CreatePathGeometry() {
        if let Ok(sk) = geo.Open() {
            comum::squircle::sq_retangulo(&sk, r, radius);
            if sk.Close().is_ok() {
                dc.DrawGeometry(&geo, br, width, None);
                return;
            }
        }
    }
    dc.DrawRoundedRectangle(&rr(r, radius, radius), br, width, None);
}

/// Desenha um ícone usando primeiro nossos glifos vetoriais originais e depois o catálogo do WacOS.
pub unsafe fn draw_icon(dc: &ID2D1DeviceContext, br: &ID2D1SolidColorBrush, name: &str, r: RectF, color: Cor) {
    if glifos::draw_glyph(dc, br, name, r, color) {
        return;
    }
    br.SetColor(&color);
    let rt: ID2D1RenderTarget = dc.cast().unwrap();
    if !comum::simbolo::draw(&rt, name, r, br) {
        // Fallback discreto caso o SVG ainda não exista no PC
        dc.DrawEllipse(&ell(pt((r.left + r.right) * 0.5, (r.top + r.bottom) * 0.5), 4.0, 4.0), br, 1.3, None);
    }
}

pub fn box_around(cx: f32, cy: f32, w_: f32, h_: f32) -> RectF {
    rf(cx - w_ * 0.5, cy - h_ * 0.5, cx + w_ * 0.5, cy + h_ * 0.5)
}

/// Botão de ícone da banda superior (28x28, r 9 squircle).
pub unsafe fn draw_icon_btn(
    dc: &ID2D1DeviceContext,
    br: &ID2D1SolidColorBrush,
    r: RectF,
    symbol: &str,
    selected: bool,
    hovered: bool,
    accent: Option<Cor>,
) {
    if selected && hovered {
        fill_squircle(dc, br, r, 9.0, col(1.0, 1.0, 1.0, 0.17));
    } else if selected {
        fill_squircle(dc, br, r, 9.0, C_CTL_SEL);
    } else if hovered {
        fill_squircle(dc, br, r, 9.0, C_WASH);
    }
    let ic = accent.unwrap_or(if selected || hovered { C_WHITE } else { C_ICON_DIM });
    let cx = (r.left + r.right) * 0.5;
    let cy = (r.top + r.bottom) * 0.5;
    draw_icon(dc, br, symbol, box_around(cx, cy, 13.5, 13.5), ic);
}

/// Botão pílula (ex.: "Iniciar", "Iniciar câmera", "Parar").
pub unsafe fn draw_pill_btn(
    dc: &ID2D1DeviceContext,
    br: &ID2D1SolidColorBrush,
    r: RectF,
    label: &str,
    bg: Cor,
    fg: Cor,
    hovered: bool,
) {
    let h = r.bottom - r.top;
    let mut fill = bg;
    if hovered {
        fill.a = (fill.a + 0.08).min(1.0);
    }
    br.SetColor(&fill);
    dc.FillRoundedRectangle(&rr(r, h * 0.5, h * 0.5), br);
    draw_text(dc, br, label, 11.5, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_CENTER, r, fg);
}

/// Medidor horizontal fino (5 pt ou 4 pt, cápsula).
pub unsafe fn draw_meter(dc: &ID2D1DeviceContext, br: &ID2D1SolidColorBrush, r: RectF, frac: f32, tint: Cor) {
    let h = (r.bottom - r.top).max(2.0);
    let rad = h * 0.5;
    br.SetColor(&C_TRACK);
    dc.FillRoundedRectangle(&rr(r, rad, rad), br);
    let fw = ((r.right - r.left) * frac.clamp(0.0, 1.0)).max(0.0);
    if fw > 0.5 {
        br.SetColor(&fade(tint, 0.92));
        dc.FillRoundedRectangle(&rr(rf(r.left, r.top, (r.left + fw).max(r.left + h.min(r.right - r.left)), r.bottom), rad, rad), br);
    }
}

/// Slider horizontal sem knob (estilo Vorssaint: trilha 8 pt dentro de área clicável de 24 pt).
pub unsafe fn draw_level_slider(dc: &ID2D1DeviceContext, br: &ID2D1SolidColorBrush, r: RectF, frac: f32, tint: Cor, hovered: bool) {
    let cy = (r.top + r.bottom) * 0.5;
    let th = if hovered { 9.0 } else { 7.5 };
    let track = rf(r.left, cy - th * 0.5, r.right, cy + th * 0.5);
    draw_meter(dc, br, track, frac, tint);
}

/// Fader vertical em cápsula do Mixer (largura 28 pt, r 14).
pub unsafe fn draw_vertical_fader(
    dc: &ID2D1DeviceContext,
    br: &ID2D1SolidColorBrush,
    r: RectF,
    frac: f32,
    muted: bool,
    hovered: bool,
) {
    let w_ = r.right - r.left;
    let rad = (w_ * 0.5).min(14.0);
    br.SetColor(&col(1.0, 1.0, 1.0, if hovered { 0.16 } else { 0.11 }));
    dc.FillRoundedRectangle(&rr(r, rad, rad), br);
    let f = if muted { 0.0 } else { frac.clamp(0.0, 1.0) };
    let fh = (r.bottom - r.top) * f;
    if fh > 1.0 {
        let clip_r = rf(r.left, (r.bottom - fh).max(r.top), r.right, r.bottom);
        dc.PushAxisAlignedClip(&clip_r, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
        let fill_c = if muted {
            col(1.0, 1.0, 1.0, 0.25)
        } else {
            col(1.0, 1.0, 1.0, 0.90)
        };
        br.SetColor(&fill_c);
        // Garante altura mínima `w_` dentro do recorte para os cantos inferiores acompanharem o raio da cápsula
        let fill_r = rf(r.left, (r.bottom - fh.max(w_)).max(r.top), r.right, r.bottom);
        dc.FillRoundedRectangle(&rr(fill_r, rad, rad), br);
        dc.PopAxisAlignedClip();
    }
}

/// Placa de estado vazio centralizada (56x56 squircle r18, ícone 26 pt + texto 12 pt secundário).
pub unsafe fn draw_empty_state(dc: &ID2D1DeviceContext, br: &ID2D1SolidColorBrush, area: RectF, symbol: &str, message: &str) {
    let cx = (area.left + area.right) * 0.5;
    let cy = (area.top + area.bottom) * 0.5 - 12.0;
    let plate = box_around(cx, cy, 56.0, 56.0);
    fill_squircle(dc, br, plate, 18.0, C_EMPTY_PLATE);
    draw_icon(dc, br, symbol, box_around(cx, cy, 26.0, 26.0), col(1.0, 1.0, 1.0, 0.65));
    let txt_r = rf((cx - 130.0).max(area.left + 8.0), plate.bottom + 10.0, (cx + 130.0).min(area.right - 8.0), area.bottom);
    draw_text_wrap(dc, br, message, 12.0, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_CENTER, txt_r, C_TEXT2);
}

/// 7 barras de equalizador (cápsula ou notch de música) na cor da capa.
pub unsafe fn draw_equalizer_7(
    dc: &ID2D1DeviceContext,
    br: &ID2D1SolidColorBrush,
    cx: f32,
    cy: f32,
    max_h: f32,
    tint: Cor,
    playing: bool,
    now_s: f32,
    reduce_motion: bool,
) {
    let bw = 1.8f32;
    let gap = bw * 0.85;
    let total_w = 7.0 * bw + 6.0 * gap;
    let x0 = cx - total_w * 0.5;
    br.SetColor(&tint);
    const ENV: [f32; 7] = [0.22, 0.55, 0.88, 1.0, 0.84, 0.52, 0.22];
    const PER: [f32; 7] = [1.18, 1.04, 0.94, 1.12, 0.98, 1.08, 1.22];
    for i in 0..7 {
        let frac = if !playing || reduce_motion {
            0.16
        } else {
            let wave = 0.5 - 0.5 * (now_s * std::f32::consts::TAU / PER[i] + i as f32 * 0.9).cos();
            0.18 + ENV[i] * (0.25 + 0.75 * wave)
        };
        let bh = (max_h * frac).max(2.0);
        let x = x0 + i as f32 * (bw + gap);
        dc.FillRoundedRectangle(&rr(rf(x, cy - bh * 0.5, x + bw, cy + bh * 0.5), bw * 0.5, bw * 0.5), br);
    }
}

/// Curva de respiração (ciclo 2.4s) para ícones de agentes e vigia.
pub fn breathing_alpha(now_ms: f64, reduce_motion: bool) -> f32 {
    if reduce_motion {
        return 1.0;
    }
    let phase = ((now_ms / 2400.0) * std::f64::consts::TAU).cos() as f32;
    0.70 + 0.30 * (0.5 + 0.5 * phase)
}

/// Formata bytes de forma compacta ("4.2 MB", "820 KB").
pub fn fmt_bytes(b: u64) -> String {
    if b >= 1_073_741_824 {
        format!("{:.1} GB", b as f64 / 1_073_741_824.0)
    } else if b >= 1_048_576 {
        format!("{:.1} MB", b as f64 / 1_048_576.0)
    } else if b >= 1024 {
        format!("{} KB", b / 1024)
    } else {
        format!("{b} B")
    }
}
