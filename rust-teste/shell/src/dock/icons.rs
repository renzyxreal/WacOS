use super::*;

/// o ícone já é um quadrado arredondado cheio (formato dos ícones do Mac)?
pub fn is_tile_shaped(w: u32, h: u32, px: &[u8]) -> bool {
    if w == 0 || h == 0 || px.len() < (w * h * 4) as usize {
        return true;
    }
    let (mut x0, mut y0, mut x1, mut y1) = (w as i32, h as i32, -1i32, -1i32);
    for y in 0..h {
        for x in 0..w {
            if px[((y * w + x) * 4 + 3) as usize] > 40 {
                x0 = x0.min(x as i32);
                x1 = x1.max(x as i32);
                y0 = y0.min(y as i32);
                y1 = y1.max(y as i32);
            }
        }
    }
    if x1 < 0 {
        return true;
    }
    let (bw, bh) = ((x1 - x0 + 1) as f32, (y1 - y0 + 1) as f32);
    if bw / bh < 0.9 || bw / bh > 1.1 {
        return false;
    }
    let a = |fx: f32, fy: f32| {
        let (x, y) = (x0 + (fx * (bw - 1.0)) as i32, y0 + (fy * (bh - 1.0)) as i32);
        px[((y as u32 * w + x as u32) * 4 + 3) as usize]
    };
    [(0.5, 0.06), (0.06, 0.5), (0.94, 0.5), (0.5, 0.94), (0.5, 0.5)].iter().all(|q| a(q.0, q.1) >= 200)
}
/// Tahoe (issue #45): o ícone fora do formato vai para dentro do quadrado arredondado cinza (dock_icones_cinza)
/// ícone quadrado cheio de cantos vivos (Buzz, Affinity, capas de jogos): passava como "já no formato" e aparecia como
/// um quadrado reto no meio dos ícones arredondados (PR #262). Os cantos opacos da caixa do desenho denunciam; aí recorta
/// pelo mesmo quadrado arredondado do jail (raio 22,5%), com a borda suavizada.
pub fn arredonda_cantos(w: u32, h: u32, px: &mut [u8]) {
    let (w, h) = (w as i32, h as i32);
    let a = |px: &[u8], x: i32, y: i32| px[((y * w + x) * 4 + 3) as usize];
    let (mut x0, mut y0, mut x1, mut y1) = (w, h, -1, -1);
    for y in 0..h {
        for x in 0..w {
            if a(px, x, y) > 40 {
                x0 = x0.min(x);
                x1 = x1.max(x);
                y0 = y0.min(y);
                y1 = y1.max(y);
            }
        }
    }
    if x1 < 0 {
        return;
    }
    let (bw, bh) = ((x1 - x0 + 1) as f32, (y1 - y0 + 1) as f32);
    let r = bw.min(bh) * 0.225;
    let d = 1.max((bw.min(bh) * 0.02) as i32); // um pouco para dentro do canto (borda serrilhada do ícone)
    let vivos = [(x0 + d, y0 + d), (x1 - d, y0 + d), (x0 + d, y1 - d), (x1 - d, y1 - d)].iter().filter(|&&(x, y)| a(px, x, y) > 200).count();
    if vivos < 3 {
        return; // já arredondado (ou de formato próprio)
    }
    let (cx, cy) = (x0 as f32 + bw / 2.0, y0 as f32 + bh / 2.0);
    for y in 0..h {
        for x in 0..w {
            let qx = ((x as f32 + 0.5 - cx).abs() - (bw / 2.0 - r)).max(0.0);
            let qy = ((y as f32 + 0.5 - cy).abs() - (bh / 2.0 - r)).max(0.0);
            let cov = (0.5 - ((qx * qx + qy * qy).sqrt() - r)).clamp(0.0, 1.0);
            if cov >= 1.0 {
                continue;
            }
            let o = ((y * w + x) * 4) as usize;
            for c in 0..4 {
                px[o + c] = (px[o + c] as f32 * cov).round() as u8; // pré-multiplicado: tudo junto
            }
        }
    }
}
pub fn cela(w: u32, h: u32, px: &mut Vec<u8>) {
    if !tahoe() || shell::setting("dock_icones_cinza", "1") != "1" {
        return;
    }
    if is_tile_shaped(w, h, px) {
        arredonda_cantos(w, h, px);
        return;
    }
    *px = jail(w, h, px, ui::icon_style() == "escuro");
}
/// o quadrado cinza com n px de lado e o ícone no meio, levado ao tamanho certo uma vez só e colado em pixel inteiro
pub fn cela_em(n: u32, img: ui::Img, dark: bool) -> ui::Img {
    let mut d = (n as f32 * 0.70).round() as u32;
    d -= (n - d) % 2; // margens iguais dos dois lados
    let i = if img.w.max(img.h) == d { img } else { ui::reduz(img, d) };
    let mut px = fundo_da_cela(n, n, dark);
    let (ox, oy) = ((n - i.w.min(n)) / 2, (n - i.h.min(n)) / 2);
    for y in 0..i.h.min(n) {
        for x in 0..i.w.min(n) {
            let (p, o) = (((y * i.w + x) * 4) as usize, (((y + oy) * n + x + ox) * 4) as usize);
            let resto = 255 - i.px[p + 3] as u32;
            for c in 0..4 {
                px[o + c] = (i.px[p + c] as u32 + (px[o + c] as u32 * resto + 127) / 255).min(255) as u8;
            }
        }
    }
    ui::Img { w: n, h: n, px }
}
fn fundo_da_cela(w: u32, h: u32, dark: bool) -> Vec<u8> {
    let mut out = vec![0u8; (w * h * 4) as usize];
    let (ww, hh) = (w as f32, h as f32);
    let r = ww * 0.225;
    for y in 0..h {
        for x in 0..w {
            let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
            let qx = ((px - ww / 2.0).abs() - (ww / 2.0 - r)).max(0.0);
            let qy = ((py - hh / 2.0).abs() - (hh / 2.0 - r)).max(0.0);
            let dd = (qx * qx + qy * qy).sqrt() - r;
            let cov = (0.5 - dd).clamp(0.0, 1.0);
            if cov <= 0.0 {
                continue;
            }
            let t = py / hh;
            let c = if dark { 0.30 - 0.08 * t } else { 0.96 - 0.10 * t };
            let o = ((y * w + x) * 4) as usize;
            let v = (c * 255.0 * cov).round() as u8;
            out[o] = v;
            out[o + 1] = v;
            out[o + 2] = v;
            out[o + 3] = (255.0 * cov).round() as u8;
        }
    }
    out
}
pub(super) fn jail(w: u32, h: u32, src: &[u8], dark: bool) -> Vec<u8> {
    let mut out = fundo_da_cela(w, h, dark);
    let (ww, hh) = (w as f32, h as f32);
    let s = 0.70f32;
    let (ox, oy) = (ww * (1.0 - s) / 2.0, hh * (1.0 - s) / 2.0);
    for y in 0..h {
        for x in 0..w {
            let sx = (x as f32 + 0.5 - ox) / s - 0.5;
            let sy = (y as f32 + 0.5 - oy) / s - 0.5;
            if sx < -1.0 || sy < -1.0 || sx > ww || sy > hh {
                continue;
            }
            let (ix, iy) = (sx.floor() as i32, sy.floor() as i32);
            let (fx, fy) = (sx - ix as f32, sy - iy as f32);
            let mut acc = [0f32; 4];
            for k in 0..4 {
                let (xx, yy) = (ix + (k & 1), iy + (k >> 1));
                if xx < 0 || yy < 0 || xx >= w as i32 || yy >= h as i32 {
                    continue;
                }
                let wgt = (if k & 1 != 0 { fx } else { 1.0 - fx }) * (if k >> 1 != 0 { fy } else { 1.0 - fy });
                let p = ((yy as u32 * w + xx as u32) * 4) as usize;
                for c in 0..4 {
                    acc[c] += src[p + c] as f32 * wgt;
                }
            }
            let sa = acc[3] / 255.0;
            if sa <= 0.0 {
                continue;
            }
            let o = ((y * w + x) * 4) as usize;
            for c in 0..4 {
                out[o + c] = (acc[c] + out[o + c] as f32 * (1.0 - sa)).round().clamp(0.0, 255.0) as u8;
            }
        }
    }
    out
}
