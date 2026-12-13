//! Glifos vetoriais originais (Direct2D, grade 24x24 com traço arredondado) para todos os ícones
//! usados pelo modo Vorssaint que não existem nos SVGs do WacOS — zero assets de terceiros.
use comum::windows::Win32::Graphics::Direct2D::Common::*;
use comum::windows::Win32::Graphics::Direct2D::*;
use comum::{ell, pt, rf, rr, Cor, Global, RectF};

use crate::ui;

fn stroke_round() -> Option<ID2D1StrokeStyle> {
    static CACHE: Global<Option<ID2D1StrokeStyle>> = Global::new(None);
    let slot = CACHE.get();
    if let Some(st) = slot {
        return Some(st.clone());
    }
    let props = D2D1_STROKE_STYLE_PROPERTIES {
        startCap: D2D1_CAP_STYLE_ROUND,
        endCap: D2D1_CAP_STYLE_ROUND,
        dashCap: D2D1_CAP_STYLE_ROUND,
        lineJoin: D2D1_LINE_JOIN_ROUND,
        miterLimit: 2.0,
        dashStyle: D2D1_DASH_STYLE_SOLID,
        dashOffset: 0.0,
    };
    let created = unsafe { ui::d2d().CreateStrokeStyle(&props, None).ok() };
    if let Some(ref st) = created {
        *slot = Some(st.clone());
    }
    created
}

/// Desenha um glifo original na grade 24x24 centralizado em `box_r`.
/// Devolve `true` se o símbolo foi desenhado aqui; `false` para cair no `comum::simbolo::draw`.
pub unsafe fn draw_glyph(dc: &ID2D1DeviceContext, br: &ID2D1SolidColorBrush, name: &str, box_r: RectF, color: Cor) -> bool {
    let side = (box_r.right - box_r.left).min(box_r.bottom - box_r.top);
    if side <= 1.0 {
        return true;
    }
    let ox = (box_r.left + box_r.right - side) * 0.5;
    let oy = (box_r.top + box_r.bottom - side) * 0.5;
    let s = side / 24.0;
    let sw = (1.85 * s).max(1.0);
    let p = |x: f32, y: f32| pt(ox + x * s, oy + y * s);
    let r2 = |x: f32, y: f32, w: f32, h: f32| rf(ox + x * s, oy + y * s, ox + (x + w) * s, oy + (y + h) * s);
    let st = stroke_round();
    let st_ref = st.as_ref();

    br.SetColor(&color);

    let line = |x1: f32, y1: f32, x2: f32, y2: f32| {
        dc.DrawLine(p(x1, y1), p(x2, y2), br, sw, st_ref);
    };
    let polyline = |pts: &[(f32, f32)], closed: bool, filled: bool| {
        if pts.len() < 2 {
            return;
        }
        if let Ok(geo) = ui::d2d().CreatePathGeometry() {
            if let Ok(sk) = geo.Open() {
                sk.BeginFigure(p(pts[0].0, pts[0].1), if filled { D2D1_FIGURE_BEGIN_FILLED } else { D2D1_FIGURE_BEGIN_HOLLOW });
                for &(x, y) in &pts[1..] {
                    sk.AddLine(p(x, y));
                }
                sk.EndFigure(if closed { D2D1_FIGURE_END_CLOSED } else { D2D1_FIGURE_END_OPEN });
                if sk.Close().is_ok() {
                    if filled {
                        dc.FillGeometry(&geo, br, None);
                    } else {
                        dc.DrawGeometry(&geo, br, sw, st_ref);
                    }
                }
            }
        }
    };

    match name {
        // ---- P1: Galeria, faixas compactas, banda, círculos rápidos
        "square.grid.2x2" => {
            for (x, y) in [(3.5, 3.5), (13.5, 3.5), (3.5, 13.5), (13.5, 13.5)] {
                dc.FillRoundedRectangle(&rr(r2(x, y, 7.0, 7.0), 2.0 * s, 2.0 * s), br);
            }
        }
        "speaker.wave.2" => {
            polyline(&[(3.5, 9.5), (7.5, 9.5), (12.0, 5.5), (12.0, 18.5), (7.5, 14.5), (3.5, 14.5)], true, false);
            polyline(&[(15.5, 9.2), (17.0, 12.0), (15.5, 14.8)], false, false);
            polyline(&[(18.5, 6.8), (20.8, 12.0), (18.5, 17.2)], false, false);
        }
        "web.camera" => {
            dc.DrawEllipse(&ell(p(12.0, 10.5), 6.5 * s, 6.5 * s), br, sw, st_ref);
            dc.DrawEllipse(&ell(p(12.0, 10.5), 2.6 * s, 2.6 * s), br, sw, st_ref);
            dc.FillEllipse(&ell(p(12.0, 10.5), 1.0 * s, 1.0 * s), br);
            line(7.5, 20.0, 16.5, 20.0);
            line(12.0, 17.0, 12.0, 20.0);
        }
        "arrow.down.circle" => {
            dc.DrawEllipse(&ell(p(12.0, 12.0), 8.5 * s, 8.5 * s), br, sw, st_ref);
            line(12.0, 7.5, 12.0, 16.0);
            polyline(&[(8.5, 12.8), (12.0, 16.3), (15.5, 12.8)], false, false);
        }
        "bell" => {
            polyline(&[(6.5, 16.0), (7.5, 10.0), (9.0, 6.5), (12.0, 5.5), (15.0, 6.5), (16.5, 10.0), (17.5, 16.0)], false, false);
            line(5.0, 16.5, 19.0, 16.5);
            line(12.0, 3.8, 12.0, 5.4);
            dc.FillEllipse(&ell(p(12.0, 19.2), 1.6 * s, 1.6 * s), br);
        }
        "doc.on.clipboard" => {
            dc.DrawRoundedRectangle(&rr(r2(5.5, 5.0, 13.0, 16.0), 2.5 * s, 2.5 * s), br, sw, st_ref);
            dc.DrawRoundedRectangle(&rr(r2(8.5, 3.0, 7.0, 3.6), 1.4 * s, 1.4 * s), br, sw, st_ref);
            line(9.0, 11.5, 15.0, 11.5);
            line(9.0, 15.5, 13.5, 15.5);
        }
        "camera.viewfinder" | "viewfinder" => {
            polyline(&[(4.0, 8.5), (4.0, 5.0), (7.5, 5.0)], false, false);
            polyline(&[(16.5, 5.0), (20.0, 5.0), (20.0, 8.5)], false, false);
            polyline(&[(20.0, 15.5), (20.0, 19.0), (16.5, 19.0)], false, false);
            polyline(&[(7.5, 19.0), (4.0, 19.0), (4.0, 15.5)], false, false);
            if name == "camera.viewfinder" {
                dc.DrawEllipse(&ell(p(12.0, 12.0), 3.2 * s, 3.2 * s), br, sw, st_ref);
            } else {
                line(12.0, 9.5, 12.0, 14.5);
                line(9.5, 12.0, 14.5, 12.0);
            }
        }
        "tray.full" => {
            dc.DrawRoundedRectangle(&rr(r2(3.5, 5.0, 17.0, 14.0), 2.6 * s, 2.6 * s), br, sw, st_ref);
            polyline(&[(3.8, 13.5), (8.2, 13.5), (9.6, 15.8), (14.4, 15.8), (15.8, 13.5), (20.2, 13.5)], false, false);
            line(7.5, 8.8, 16.5, 8.8);
            line(8.5, 11.2, 15.5, 11.2);
        }
        "tray.and.arrow.down" => {
            polyline(&[(4.0, 13.0), (4.0, 18.5), (20.0, 18.5), (20.0, 13.0)], false, false);
            line(12.0, 4.5, 12.0, 13.5);
            polyline(&[(8.5, 10.2), (12.0, 13.8), (15.5, 10.2)], false, false);
        }
        "gauge.with.dots.needle.50percent" | "speedometer" => {
            polyline(
                &[(4.5, 16.5), (4.5, 11.0), (7.5, 6.8), (12.0, 5.2), (16.5, 6.8), (19.5, 11.0), (19.5, 16.5)],
                false,
                false,
            );
            line(12.0, 15.5, 15.8, 9.8);
            dc.FillEllipse(&ell(p(12.0, 15.5), 1.9 * s, 1.9 * s), br);
        }
        "eye" => {
            polyline(&[(3.0, 12.0), (7.0, 7.2), (12.0, 6.0), (17.0, 7.2), (21.0, 12.0), (17.0, 16.8), (12.0, 18.0), (7.0, 16.8)], true, false);
            dc.DrawEllipse(&ell(p(12.0, 12.0), 3.0 * s, 3.0 * s), br, sw, st_ref);
            dc.FillEllipse(&ell(p(12.0, 12.0), 1.3 * s, 1.3 * s), br);
        }
        "eye.slash" => {
            polyline(&[(3.0, 12.0), (7.0, 7.4), (12.0, 6.2), (17.0, 7.4), (21.0, 12.0), (17.0, 16.6), (12.0, 17.8), (7.0, 16.6)], true, false);
            line(4.2, 4.2, 19.8, 19.8);
        }
        "wand.and.rays" | "wand.and.stars" => {
            line(5.0, 19.0, 15.5, 8.5);
            line(15.5, 4.0, 15.5, 6.2);
            line(19.5, 8.5, 17.3, 8.5);
            line(18.6, 5.4, 17.2, 6.8);
            line(12.2, 5.4, 13.6, 6.8);
            line(18.6, 11.6, 17.2, 10.2);
        }
        "checkmark.circle.fill" => {
            dc.FillEllipse(&ell(p(12.0, 12.0), 9.0 * s, 9.0 * s), br);
            br.SetColor(&Cor { r: 0.0, g: 0.0, b: 0.0, a: color.a });
            polyline(&[(7.8, 12.2), (10.8, 15.2), (16.5, 9.2)], false, false);
            br.SetColor(&color);
        }
        "checkmark.circle" => {
            dc.DrawEllipse(&ell(p(12.0, 12.0), 8.5 * s, 8.5 * s), br, sw, st_ref);
            polyline(&[(8.0, 12.2), (10.8, 15.0), (16.2, 9.4)], false, false);
        }
        "xmark" => {
            line(6.5, 6.5, 17.5, 17.5);
            line(17.5, 6.5, 6.5, 17.5);
        }
        "xmark.circle.fill" => {
            dc.FillEllipse(&ell(p(12.0, 12.0), 9.0 * s, 9.0 * s), br);
            br.SetColor(&Cor { r: 0.0, g: 0.0, b: 0.0, a: color.a });
            line(8.8, 8.8, 15.2, 15.2);
            line(15.2, 8.8, 8.8, 15.2);
            br.SetColor(&color);
        }
        "plus" => {
            line(12.0, 5.5, 12.0, 18.5);
            line(5.5, 12.0, 18.5, 12.0);
        }
        "minus" => {
            line(5.5, 12.0, 18.5, 12.0);
        }
        "ellipsis" => {
            for x in [6.5, 12.0, 17.5] {
                dc.FillEllipse(&ell(p(x, 12.0), 1.6 * s, 1.6 * s), br);
            }
        }
        "gearshape" => {
            dc.DrawEllipse(&ell(p(12.0, 12.0), 5.6 * s, 5.6 * s), br, sw, st_ref);
            dc.DrawEllipse(&ell(p(12.0, 12.0), 2.3 * s, 2.3 * s), br, sw, st_ref);
            for i in 0..8 {
                let a = i as f32 * std::f32::consts::FRAC_PI_4;
                let (sn, cs) = a.sin_cos();
                line(12.0 + cs * 6.4, 12.0 + sn * 6.4, 12.0 + cs * 8.6, 12.0 + sn * 8.6);
            }
        }
        "backward.fill" => {
            polyline(&[(11.5, 6.5), (4.0, 12.0), (11.5, 17.5)], true, true);
            polyline(&[(19.5, 6.5), (12.0, 12.0), (19.5, 17.5)], true, true);
        }
        "chevron.up" => {
            polyline(&[(6.0, 15.0), (12.0, 9.0), (18.0, 15.0)], false, false);
        }
        "chevron.right" => {
            polyline(&[(9.0, 6.0), (15.0, 12.0), (9.0, 18.0)], false, false);
        }
        "stopwatch" => {
            dc.DrawEllipse(&ell(p(12.0, 13.2), 7.2 * s, 7.2 * s), br, sw, st_ref);
            line(9.5, 3.8, 14.5, 3.8);
            line(12.0, 3.8, 12.0, 6.0);
            line(12.0, 13.2, 15.2, 10.2);
            line(17.5, 6.8, 19.2, 8.5);
        }
        "pause.circle" => {
            dc.DrawEllipse(&ell(p(12.0, 12.0), 8.5 * s, 8.5 * s), br, sw, st_ref);
            line(9.8, 8.5, 9.8, 15.5);
            line(14.2, 8.5, 14.2, 15.5);
        }
        "cup.and.saucer.fill" | "cup.and.saucer" => {
            let filled = name.ends_with(".fill");
            if filled {
                dc.FillRoundedRectangle(&rr(r2(4.5, 6.5, 11.5, 9.5), 2.8 * s, 2.8 * s), br);
            } else {
                dc.DrawRoundedRectangle(&rr(r2(4.5, 6.5, 11.5, 9.5), 2.8 * s, 2.8 * s), br, sw, st_ref);
            }
            polyline(&[(16.0, 8.5), (19.2, 8.5), (19.2, 12.8), (16.0, 12.8)], false, false);
            line(4.0, 18.5, 18.5, 18.5);
        }
        "infinity" => {
            dc.DrawEllipse(&ell(p(8.2, 12.0), 3.8 * s, 3.4 * s), br, sw, st_ref);
            dc.DrawEllipse(&ell(p(15.8, 12.0), 3.8 * s, 3.4 * s), br, sw, st_ref);
        }
        "mic.fill" => {
            dc.FillRoundedRectangle(&rr(r2(8.8, 4.0, 6.4, 10.2), 3.2 * s, 3.2 * s), br);
            polyline(&[(6.2, 11.5), (6.8, 15.2), (9.5, 17.2), (14.5, 17.2), (17.2, 15.2), (17.8, 11.5)], false, false);
            line(12.0, 17.2, 12.0, 20.2);
            line(8.8, 20.2, 15.2, 20.2);
        }
        "mic.slash.fill" => {
            dc.FillRoundedRectangle(&rr(r2(8.8, 4.0, 6.4, 10.2), 3.2 * s, 3.2 * s), br);
            line(12.0, 17.2, 12.0, 20.2);
            line(8.8, 20.2, 15.2, 20.2);
            line(4.5, 4.5, 19.5, 19.5);
        }
        "capslock" | "capslock.fill" => {
            let filled = name.ends_with(".fill");
            polyline(&[(12.0, 4.2), (19.0, 12.2), (15.0, 12.2), (15.0, 15.6), (9.0, 15.6), (9.0, 12.2), (5.0, 12.2)], true, filled);
            if filled {
                dc.FillRoundedRectangle(&rr(r2(8.5, 17.8, 7.0, 2.4), 1.0 * s, 1.0 * s), br);
            } else {
                line(8.5, 19.0, 15.5, 19.0);
            }
        }
        "pin.slash" => {
            line(8.0, 5.0, 16.0, 5.0);
            line(12.0, 5.0, 12.0, 19.5);
            line(4.5, 4.5, 19.5, 19.5);
        }
        "video.fill" => {
            dc.FillRoundedRectangle(&rr(r2(3.5, 7.0, 12.0, 10.0), 2.5 * s, 2.5 * s), br);
            polyline(&[(15.5, 10.2), (20.5, 7.5), (20.5, 16.5), (15.5, 13.8)], true, true);
        }
        "video.slash" => {
            dc.DrawRoundedRectangle(&rr(r2(3.5, 7.0, 12.0, 10.0), 2.5 * s, 2.5 * s), br, sw, st_ref);
            polyline(&[(15.5, 10.2), (20.5, 7.5), (20.5, 16.5), (15.5, 13.8)], true, false);
            line(4.2, 4.2, 19.8, 19.8);
        }
        // ---- P2: Páginas internas
        "shuffle" => {
            polyline(&[(4.0, 8.0), (9.0, 8.0), (15.0, 16.0), (19.5, 16.0)], false, false);
            polyline(&[(4.0, 16.0), (9.0, 16.0), (15.0, 8.0), (19.5, 8.0)], false, false);
            polyline(&[(17.0, 5.8), (19.8, 8.0), (17.0, 10.2)], false, false);
            polyline(&[(17.0, 13.8), (19.8, 16.0), (17.0, 18.2)], false, false);
        }
        "quote.bubble" => {
            dc.DrawRoundedRectangle(&rr(r2(4.0, 4.5, 16.0, 12.5), 3.5 * s, 3.5 * s), br, sw, st_ref);
            polyline(&[(8.5, 17.0), (7.5, 20.5), (12.0, 17.0)], false, false);
            line(8.2, 9.5, 15.8, 9.5);
            line(8.2, 12.8, 13.2, 12.8);
        }
        "doc.on.doc" => {
            dc.DrawRoundedRectangle(&rr(r2(8.5, 4.0, 10.5, 13.5), 2.0 * s, 2.0 * s), br, sw, st_ref);
            polyline(&[(8.5, 7.0), (5.5, 7.0), (5.5, 20.0), (15.5, 20.0), (15.5, 17.5)], false, false);
        }
        "pencil" => {
            polyline(&[(5.5, 18.5), (7.0, 14.0), (16.5, 4.5), (19.5, 7.5), (10.0, 17.0)], true, false);
        }
        "line.3.horizontal.decrease.circle" => {
            dc.DrawEllipse(&ell(p(12.0, 12.0), 8.5 * s, 8.5 * s), br, sw, st_ref);
            line(7.5, 9.2, 16.5, 9.2);
            line(9.2, 12.2, 14.8, 12.2);
            line(10.8, 15.2, 13.2, 15.2);
        }
        "arrow.up.forward.app" => {
            dc.DrawRoundedRectangle(&rr(r2(4.5, 4.5, 15.0, 15.0), 3.2 * s, 3.2 * s), br, sw, st_ref);
            line(9.0, 15.0, 15.2, 8.8);
            polyline(&[(10.2, 8.8), (15.2, 8.8), (15.2, 13.8)], false, false);
        }
        "cpu" => {
            dc.DrawRoundedRectangle(&rr(r2(6.5, 6.5, 11.0, 11.0), 2.0 * s, 2.0 * s), br, sw, st_ref);
            dc.DrawRoundedRectangle(&rr(r2(9.5, 9.5, 5.0, 5.0), 0.8 * s, 0.8 * s), br, sw * 0.8, st_ref);
            for d in [9.0, 12.0, 15.0] {
                line(d, 3.5, d, 6.2);
                line(d, 17.8, d, 20.5);
                line(3.5, d, 6.2, d);
                line(17.8, d, 20.5, d);
            }
        }
        "memorychip" => {
            dc.DrawRoundedRectangle(&rr(r2(4.0, 7.0, 16.0, 10.0), 2.0 * s, 2.0 * s), br, sw, st_ref);
            for x in [7.2, 10.4, 13.6, 16.8] {
                line(x, 10.0, x, 14.0);
                line(x, 17.2, x, 20.0);
                line(x, 4.0, x, 6.8);
            }
        }
        "internaldrive" => {
            dc.DrawRoundedRectangle(&rr(r2(3.5, 7.5, 17.0, 9.0), 2.5 * s, 2.5 * s), br, sw, st_ref);
            dc.FillEllipse(&ell(p(16.8, 12.0), 1.3 * s, 1.3 * s), br);
            line(7.0, 12.0, 12.5, 12.0);
        }
        "circle.circle" => {
            dc.DrawEllipse(&ell(p(12.0, 12.0), 8.0 * s, 8.0 * s), br, sw, st_ref);
            dc.FillEllipse(&ell(p(12.0, 12.0), 3.0 * s, 3.0 * s), br);
        }
        "arrow.clockwise" => {
            polyline(&[(18.5, 12.0), (17.5, 16.8), (13.0, 19.2), (7.8, 18.0), (5.0, 13.5), (6.0, 8.2), (10.5, 5.2), (16.0, 6.2), (18.2, 8.5)], false, false);
            polyline(&[(18.5, 5.0), (18.5, 9.0), (14.5, 9.0)], false, false);
        }
        "exclamationmark.triangle.fill" => {
            polyline(&[(12.0, 4.2), (20.2, 18.8), (3.8, 18.8)], true, true);
            br.SetColor(&Cor { r: 0.0, g: 0.0, b: 0.0, a: color.a });
            line(12.0, 9.5, 12.0, 14.2);
            dc.FillEllipse(&ell(p(12.0, 16.6), 1.1 * s, 1.1 * s), br);
            br.SetColor(&color);
        }
        "eyedropper" => {
            line(6.0, 18.0, 14.8, 9.2);
            line(12.5, 6.8, 17.2, 11.5);
            dc.FillEllipse(&ell(p(17.5, 6.5), 2.5 * s, 2.5 * s), br);
        }
        "moon.fill" => {
            polyline(
                &[(15.5, 5.0), (11.0, 6.2), (8.2, 10.2), (8.8, 15.2), (12.5, 18.4), (17.5, 18.6), (13.8, 16.2), (12.5, 12.0), (13.8, 7.8)],
                true,
                true,
            );
        }
        "lock.fill" => {
            dc.FillRoundedRectangle(&rr(r2(5.5, 10.5, 13.0, 9.5), 2.4 * s, 2.4 * s), br);
            polyline(&[(8.2, 10.5), (8.2, 7.2), (9.8, 5.2), (14.2, 5.2), (15.8, 7.2), (15.8, 10.5)], false, false);
        }
        "display" => {
            dc.DrawRoundedRectangle(&rr(r2(3.5, 4.5, 17.0, 12.0), 2.2 * s, 2.2 * s), br, sw, st_ref);
            line(9.0, 19.5, 15.0, 19.5);
            line(12.0, 16.5, 12.0, 19.5);
        }
        "trash.fill" => {
            line(5.0, 6.8, 19.0, 6.8);
            line(9.5, 4.5, 14.5, 4.5);
            dc.FillRoundedRectangle(&rr(r2(6.8, 8.2, 10.4, 11.8), 1.8 * s, 1.8 * s), br);
        }
        "codex.mark" => {
            // </>
            polyline(&[(8.5, 8.0), (4.5, 12.0), (8.5, 16.0)], false, false);
            line(13.5, 6.5, 10.5, 17.5);
            polyline(&[(15.5, 8.0), (19.5, 12.0), (15.5, 16.0)], false, false);
        }
        // ---- Glifos autocontidos para ícones comuns (garantem nitidez mesmo sem pasta icones/simbolos)
        "slider.horizontal.3" => {
            line(4.0, 6.5, 20.0, 6.5);
            dc.FillEllipse(&ell(p(9.0, 6.5), 2.2 * s, 2.2 * s), br);
            line(4.0, 12.0, 20.0, 12.0);
            dc.FillEllipse(&ell(p(15.5, 12.0), 2.2 * s, 2.2 * s), br);
            line(4.0, 17.5, 20.0, 17.5);
            dc.FillEllipse(&ell(p(10.5, 17.5), 2.2 * s, 2.2 * s), br);
        }
        "music.note" => {
            polyline(&[(9.5, 17.0), (9.5, 6.5), (18.5, 4.5), (18.5, 15.0)], false, false);
            dc.FillEllipse(&ell(p(7.2, 17.5), 2.6 * s, 2.1 * s), br);
            dc.FillEllipse(&ell(p(16.2, 15.5), 2.6 * s, 2.1 * s), br);
        }
        "calendar" => {
            dc.DrawRoundedRectangle(&rr(r2(4.0, 5.5, 16.0, 14.5), 2.8 * s, 2.8 * s), br, sw, st_ref);
            line(4.2, 10.0, 19.8, 10.0);
            line(8.2, 3.8, 8.2, 6.6);
            line(15.8, 3.8, 15.8, 6.6);
            for (dx, dy) in [(8.0, 13.5), (12.0, 13.5), (16.0, 13.5), (8.0, 16.8), (12.0, 16.8)] {
                dc.FillEllipse(&ell(p(dx, dy), 1.0 * s, 1.0 * s), br);
            }
        }
        "timer" => {
            dc.DrawEllipse(&ell(p(12.0, 13.0), 7.6 * s, 7.6 * s), br, sw, st_ref);
            line(9.5, 3.5, 14.5, 3.5);
            line(12.0, 3.5, 12.0, 5.4);
            line(12.0, 13.0, 15.6, 9.4);
            dc.FillEllipse(&ell(p(12.0, 13.0), 1.2 * s, 1.2 * s), br);
        }
        "note.text" => {
            dc.DrawRoundedRectangle(&rr(r2(4.5, 4.0, 15.0, 16.0), 2.6 * s, 2.6 * s), br, sw, st_ref);
            line(8.0, 9.0, 16.0, 9.0);
            line(8.0, 12.5, 16.0, 12.5);
            line(8.0, 16.0, 13.0, 16.0);
        }
        "sparkles" => {
            polyline(&[(10.0, 4.0), (11.5, 9.5), (17.0, 11.0), (11.5, 12.5), (10.0, 18.0), (8.5, 12.5), (3.0, 11.0), (8.5, 9.5)], true, true);
            polyline(&[(18.0, 14.0), (18.8, 16.6), (21.4, 17.4), (18.8, 18.2), (18.0, 20.8), (17.2, 18.2), (14.6, 17.4), (17.2, 16.6)], true, true);
        }
        "play.fill" => {
            polyline(&[(7.0, 5.2), (19.0, 12.0), (7.0, 18.8)], true, true);
        }
        "pause.fill" => {
            dc.FillRoundedRectangle(&rr(r2(6.5, 5.5, 4.0, 13.0), 1.2 * s, 1.2 * s), br);
            dc.FillRoundedRectangle(&rr(r2(13.5, 5.5, 4.0, 13.0), 1.2 * s, 1.2 * s), br);
        }
        "forward.fill" => {
            polyline(&[(4.5, 6.5), (12.0, 12.0), (4.5, 17.5)], true, true);
            polyline(&[(12.5, 6.5), (20.0, 12.0), (12.5, 17.5)], true, true);
        }
        "speaker.wave.2.fill" => {
            polyline(&[(3.5, 9.5), (7.5, 9.5), (12.0, 5.5), (12.0, 18.5), (7.5, 14.5), (3.5, 14.5)], true, true);
            polyline(&[(15.5, 9.2), (17.0, 12.0), (15.5, 14.8)], false, false);
            polyline(&[(18.5, 6.8), (20.8, 12.0), (18.5, 17.2)], false, false);
        }
        "speaker.slash.fill" => {
            polyline(&[(3.5, 9.5), (7.5, 9.5), (12.0, 5.5), (12.0, 18.5), (7.5, 14.5), (3.5, 14.5)], true, true);
            line(15.5, 9.2, 20.5, 14.8);
            line(20.5, 9.2, 15.5, 14.8);
        }
        "sun.max.fill" => {
            dc.FillEllipse(&ell(p(12.0, 12.0), 4.4 * s, 4.4 * s), br);
            for i in 0..8 {
                let a = i as f32 * std::f32::consts::FRAC_PI_4;
                let (sn, cs) = a.sin_cos();
                line(12.0 + cs * 6.8, 12.0 + sn * 6.8, 12.0 + cs * 9.2, 12.0 + sn * 9.2);
            }
        }
        "chevron.left" => {
            polyline(&[(15.0, 6.0), (9.0, 12.0), (15.0, 18.0)], false, false);
        }
        "chevron.down" => {
            polyline(&[(6.0, 9.0), (12.0, 15.0), (18.0, 9.0)], false, false);
        }
        "magnifyingglass" => {
            dc.DrawEllipse(&ell(p(10.5, 10.5), 5.8 * s, 5.8 * s), br, sw, st_ref);
            line(15.0, 15.0, 19.8, 19.8);
        }
        "pin" | "pin.fill" => {
            let filled = name.ends_with(".fill");
            polyline(&[(8.5, 4.8), (15.5, 4.8), (14.5, 10.5), (17.2, 13.0), (6.8, 13.0), (9.5, 10.5)], true, filled);
            line(12.0, 13.0, 12.0, 20.0);
        }
        "trash" => {
            line(5.0, 6.8, 19.0, 6.8);
            line(9.5, 4.5, 14.5, 4.5);
            dc.DrawRoundedRectangle(&rr(r2(6.8, 8.2, 10.4, 11.8), 1.8 * s, 1.8 * s), br, sw, st_ref);
            line(10.2, 11.0, 10.2, 17.0);
            line(13.8, 11.0, 13.8, 17.0);
        }
        "link" => {
            dc.DrawRoundedRectangle(&rr(r2(3.5, 8.5, 8.8, 7.0), 3.4 * s, 3.4 * s), br, sw, st_ref);
            dc.DrawRoundedRectangle(&rr(r2(11.7, 8.5, 8.8, 7.0), 3.4 * s, 3.4 * s), br, sw, st_ref);
            line(9.0, 12.0, 15.0, 12.0);
        }
        "desktopcomputer" => {
            dc.DrawRoundedRectangle(&rr(r2(3.5, 4.5, 17.0, 12.0), 2.2 * s, 2.2 * s), br, sw, st_ref);
            line(8.5, 19.8, 15.5, 19.8);
            line(12.0, 16.5, 12.0, 19.8);
        }
        "arrow.down.circle.fill" => {
            dc.FillEllipse(&ell(p(12.0, 12.0), 9.0 * s, 9.0 * s), br);
            br.SetColor(&Cor { r: 0.0, g: 0.0, b: 0.0, a: color.a });
            line(12.0, 7.5, 12.0, 15.8);
            polyline(&[(8.8, 12.6), (12.0, 16.0), (15.2, 12.6)], false, false);
            br.SetColor(&color);
        }
        "arrow.counterclockwise" => {
            polyline(&[(5.5, 12.0), (6.5, 16.8), (11.0, 19.2), (16.2, 18.0), (19.0, 13.5), (18.0, 8.2), (13.5, 5.2), (8.0, 6.2), (5.8, 8.5)], false, false);
            polyline(&[(5.5, 5.0), (5.5, 9.0), (9.5, 9.0)], false, false);
        }
        "arrow.uturn.backward" => {
            polyline(&[(8.5, 6.0), (4.8, 9.5), (8.5, 13.0)], false, false);
            polyline(&[(5.2, 9.5), (15.5, 9.5), (18.8, 12.0), (18.8, 16.2), (15.5, 18.5), (8.5, 18.5)], false, false);
        }
        "battery.100percent" | "battery.100percent.bolt" => {
            dc.DrawRoundedRectangle(&rr(r2(3.5, 7.5, 15.5, 9.0), 2.2 * s, 2.2 * s), br, sw, st_ref);
            dc.FillRoundedRectangle(&rr(r2(19.6, 10.2, 1.8, 3.6), 0.7 * s, 0.7 * s), br);
            if name.ends_with(".bolt") {
                polyline(&[(12.2, 9.2), (9.6, 12.4), (12.0, 12.4), (10.6, 15.2), (13.4, 11.8), (11.2, 11.8)], true, true);
            } else {
                dc.FillRoundedRectangle(&rr(r2(5.8, 9.6, 10.8, 4.8), 1.0 * s, 1.0 * s), br);
            }
        }
        "airplay.audio" => {
            dc.DrawEllipse(&ell(p(12.0, 11.5), 7.5 * s, 7.5 * s), br, sw, st_ref);
            dc.DrawEllipse(&ell(p(12.0, 11.5), 4.2 * s, 4.2 * s), br, sw, st_ref);
            polyline(&[(8.2, 19.5), (12.0, 14.5), (15.8, 19.5)], true, true);
        }
        "list.bullet" => {
            for y in [7.2, 12.0, 16.8] {
                dc.FillEllipse(&ell(p(5.5, y), 1.3 * s, 1.3 * s), br);
                line(9.2, y, 19.2, y);
            }
        }
        "photo.on.rectangle.angled" => {
            dc.DrawRoundedRectangle(&rr(r2(4.2, 5.5, 15.6, 13.0), 2.4 * s, 2.4 * s), br, sw, st_ref);
            dc.FillEllipse(&ell(p(9.0, 9.6), 1.5 * s, 1.5 * s), br);
            polyline(&[(6.0, 16.2), (10.5, 12.0), (13.8, 14.8), (16.0, 12.8), (18.4, 16.2)], false, false);
        }
        "rectangle.3.group" => {
            dc.DrawRoundedRectangle(&rr(r2(3.5, 5.0, 8.0, 6.2), 1.8 * s, 1.8 * s), br, sw, st_ref);
            dc.DrawRoundedRectangle(&rr(r2(13.0, 5.0, 7.5, 14.0), 1.8 * s, 1.8 * s), br, sw, st_ref);
            dc.DrawRoundedRectangle(&rr(r2(3.5, 12.8, 8.0, 6.2), 1.8 * s, 1.8 * s), br, sw, st_ref);
        }
        "folder" => {
            polyline(&[(3.5, 7.0), (9.0, 7.0), (11.0, 9.2), (20.5, 9.2), (20.5, 18.5), (3.5, 18.5)], true, false);
        }
        "network" => {
            dc.DrawEllipse(&ell(p(12.0, 12.0), 8.2 * s, 8.2 * s), br, sw, st_ref);
            dc.DrawEllipse(&ell(p(12.0, 12.0), 3.8 * s, 8.2 * s), br, sw * 0.85, st_ref);
            line(4.2, 9.5, 19.8, 9.5);
            line(4.2, 14.5, 19.8, 14.5);
        }
        "checkmark" => {
            polyline(&[(5.5, 12.5), (10.0, 17.0), (18.8, 7.5)], false, false);
        }
        _ => return false,
    }
    true
}
