//! liquid.cpp: desenho D2D do tema macOS Tahoe (Liquid Glass) nos painéis do Shell, por cima do vidro do backdrop:
//! contorno especular e blocos de vidro. Tema = Ajustes > Aparência > Tema (liquid_glass).
#![allow(dead_code)]

use comum::windows::Win32::Graphics::Direct2D::*;
use comum::windows::Win32::Graphics::Direct2D::Common::*;
use comum::*;

use crate::backdrop;

/// Tema = macOS Tahoe (liquid_glass), mesmo com a transparência reduzida
pub fn on() -> bool {
    backdrop::current().liquid
}
/// Tema = macOS Golden Gate (liquid_glass + golden_gate): o Tahoe com o que mudou no macOS 27
pub fn golden() -> bool {
    backdrop::current().golden
}
/// Tema = Mac OS X Leopard (leopard=1, sem liquid_glass)
pub fn leopard() -> bool {
    backdrop::current().leopard
}
/// Reflexo difuso nas faces curvas. O centro é transparente, inclusive sobre preto.
pub unsafe fn lente(rt: &ID2D1RenderTarget, altura: f32) -> Option<ID2D1LinearGradientBrush> {
    // Num painel alto a luz continua concentrada nos primeiros pixels da lente.
    let k = (72.0 / altura.max(1.0)).min(1.0);
    let stops = [(0.0, 0.18), (0.035 * k, 0.055), (0.11 * k, 0.0), (1.0 - 0.10 * k, 0.0), (1.0 - 0.03 * k, 0.04), (1.0, 0.13)]
        .map(|(position, a)| D2D1_GRADIENT_STOP { position, color: col(1.0, 1.0, 1.0, a) });
    let gs = rt.CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP).ok()?;
    rt.CreateLinearGradientBrush(&D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES { startPoint: pt(0.0, 0.0), endPoint: pt(0.0, altura) }, None, &gs).ok()
}
pub unsafe fn reflexo_painel(rt: &ID2D1RenderTarget, r: RectF, rad: f32) {
    let s = backdrop::current();
    if !s.real || s.refraction <= 0.0 || r.bottom <= r.top || crate::leve::ativo() {
        return;
    }
    if let Some(b) = lente(rt, r.bottom - r.top) {
        b.SetStartPoint(pt(0.0, r.top));
        b.SetEndPoint(pt(0.0, r.bottom));
        b.SetOpacity(s.refraction.sqrt());
        rt.FillRoundedRectangle(&comum::rr(r, rad, rad), &b);
    }
}
/// contorno especular (o vidro "clear": fio branco em volta toda, sem borda escura)
pub unsafe fn rim(dc: &ID2D1RenderTarget, r: RectF, rad: f32, dark: bool, strength: f32, spec: f32, lx: f32, ly: f32) {
    crate::vidro::borda(dc, r, rad, 1.0, dark, strength, true, spec, lx, ly);
}
pub unsafe fn rim0(dc: &ID2D1RenderTarget, r: RectF, rad: f32, dark: bool) {
    rim(dc, r, rad, dark, 1.0, 1.0, -1.0, -1.0);
}
/// bloco/cápsula de vidro sobre um painel de vidro: corpo claro translúcido e o contorno especular
pub unsafe fn tile(dc: &ID2D1RenderTarget, r: RectF, rad: f32, dark: bool, fill: f32) {
    let Ok(br) = dc.CreateSolidColorBrush(&col(1.0, 1.0, 1.0, (if dark { 0.10 } else { 0.42 }) * fill), None) else { return };
    let rr_ = comum::rr(r, rad, rad);
    dc.FillRoundedRectangle(&rr_, &br);
    rim(dc, r, rad, dark, 0.8, 1.0, -1.0, -1.0);
}
