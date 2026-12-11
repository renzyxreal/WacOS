//! Fundo do painel do tempo, desenhado em Direct2D com as condições do Open-Meteo.

use comum::app2d::{circle, fill, line, pop_clip, push_clip, rt};
use comum::windows::Win32::Graphics::Direct2D::ID2D1RadialGradientBrush;
use comum::{ell, linear, pt, radial, rgb, Cor, Ponto, RectF};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sky {
    Clear,
    Clouds(u8),
    Fog,
    Rain(u8),
    Snow(u8),
    Storm,
    Unknown,
}

impl Sky {
    pub fn from_code(code: i32) -> Self {
        match code {
            0 => Self::Clear,
            1..=3 => Self::Clouds(code as u8),
            45 | 48 => Self::Fog,
            51 | 53 | 55 | 56 | 57 => Self::Rain(1),
            61 | 63 | 66 | 80 | 81 => Self::Rain(2),
            65 | 67 | 82 => Self::Rain(3),
            71 | 77 | 85 => Self::Snow(1),
            73 | 75 | 86 => Self::Snow(2),
            95..=97 | 99 => Self::Storm,
            _ => Self::Unknown,
        }
    }

    pub fn moves(self, day: bool) -> bool {
        self != Self::Unknown && !(self == Self::Clear && day)
    }

    pub fn colors(self, day: bool) -> (Cor, Cor) {
        let (top, horizon) = match (self, day) {
            (Self::Clear | Self::Clouds(1..=2), true) => ((22, 81, 148), (50, 124, 165)),
            (Self::Clear | Self::Clouds(1..=2), false) => ((12, 19, 46), (40, 53, 95)),
            (Self::Clouds(_), true) => ((48, 66, 91), (81, 109, 133)),
            (Self::Clouds(_), false) => ((21, 29, 52), (53, 67, 91)),
            (Self::Fog, true) => ((44, 68, 77), (85, 116, 120)),
            (Self::Fog, false) => ((24, 38, 49), (55, 77, 83)),
            (Self::Rain(_), true) => ((31, 53, 77), (57, 85, 108)),
            (Self::Rain(_), false) => ((12, 23, 43), (37, 54, 73)),
            (Self::Snow(_), true) => ((47, 63, 94), (87, 113, 145)),
            (Self::Snow(_), false) => ((16, 28, 54), (54, 72, 105)),
            (Self::Storm, true) => ((26, 32, 56), (55, 66, 95)),
            (Self::Storm, false) => ((14, 17, 38), (39, 46, 73)),
            (Self::Unknown, _) => ((38, 57, 80), (65, 90, 112)),
        };
        (rgb(top.0, top.1, top.2, 1.0), rgb(horizon.0, horizon.1, horizon.2, 1.0))
    }
}

pub fn draw(area: RectF, sky: Sky, day: bool, seconds: f32) {
    let (width, height) = (area.right - area.left, area.bottom - area.top);
    if width <= 0.0 || height <= 0.0 {
        return;
    }
    let (top, horizon) = sky.colors(day);
    unsafe {
        let stops = [(0.0, top), (0.65, horizon), (1.0, top)];
        if let Some(brush) = linear(rt(), &stops, pt(area.left, area.top), pt(area.right, area.bottom)) {
            rt().FillRectangle(&area, &brush);
        } else {
            fill(area, top, 0.0);
        }
    }
    push_clip(area);
    if matches!(sky, Sky::Clear | Sky::Clouds(1..=2)) {
        if day {
            daylight(area, sky);
        } else {
            stars(area, seconds);
        }
    }
    match sky {
        Sky::Clouds(density) => clouds(area, seconds, density, day),
        Sky::Fog => fog(area, seconds, day),
        Sky::Rain(level) => {
            clouds(area, seconds, 3, false);
            rain(area, seconds, level);
        }
        Sky::Snow(level) => {
            clouds(area, seconds, 2, day);
            snow(area, seconds, level);
        }
        Sky::Storm => {
            clouds(area, seconds, 3, false);
            storm_light(area, seconds);
            rain(area, seconds, 3);
        }
        Sky::Clear | Sky::Unknown => {}
    }
    pop_clip();
}

fn point(area: RectF, x: f32, y: f32) -> Ponto {
    pt(area.left + (area.right - area.left) * x, area.top + (area.bottom - area.top) * y)
}

fn noise(seed: u32) -> f32 {
    let seed = seed.wrapping_add(1).wrapping_mul(0x9e37_79b9);
    let seed = (seed ^ (seed >> 16)).wrapping_mul(0x85eb_ca6b);
    ((seed ^ (seed >> 13)) >> 8) as f32 / 16_777_216.0
}

fn soft_brush(tint: Cor) -> Option<ID2D1RadialGradientBrush> {
    let fade = |a| Cor { a: tint.a * a, ..tint };
    let stops = [(0.0, tint), (0.38, fade(0.72)), (0.72, fade(0.24)), (1.0, fade(0.0))];
    unsafe { radial(rt(), &stops, pt(0.0, 0.0), pt(0.0, 0.0), 1.0, 1.0) }
}

fn glow(brush: &ID2D1RadialGradientBrush, center: Ponto, rx: f32, ry: f32, opacity: f32) {
    unsafe {
        brush.SetCenter(center);
        brush.SetRadiusX(rx);
        brush.SetRadiusY(ry);
        brush.SetOpacity(opacity);
        rt().FillEllipse(&ell(center, rx, ry), brush);
    }
}

fn daylight(area: RectF, sky: Sky) {
    let sun = point(area, 0.84, 0.16);
    let radius = (area.right - area.left).min(area.bottom - area.top);
    if let Some(light) = soft_brush(rgb(255, 218, 149, 0.52)) {
        glow(&light, sun, radius * 0.48, radius * 0.40, 0.68);
        glow(&light, sun, radius * 0.19, radius * 0.19, 0.83);
    }
    if matches!(sky, Sky::Clear | Sky::Clouds(1)) {
        circle(sun, (radius * 0.023).clamp(7.0, 20.0), rgb(255, 242, 202, 0.88), true, 0.0);
    }
}

fn stars(area: RectF, seconds: f32) {
    for i in 0..62 {
        let k = i * 7;
        let c = point(area, noise(k), noise(k + 1) * 0.82);
        let flicker = (seconds * 0.85 + noise(k + 2) * 15.0).sin();
        let alpha = (0.16 + noise(k + 3) * 0.49 + flicker * 0.12) * (1.0 - noise(k + 1) * 0.54);
        circle(c, 0.45 + noise(k + 4) * 0.9, rgb(211, 230, 255, alpha), true, 0.0);
    }
}

fn clouds(area: RectF, seconds: f32, density: u8, day: bool) {
    let (width, height) = (area.right - area.left, area.bottom - area.top);
    let tint = if day { rgb(222, 240, 252, 0.66) } else { rgb(143, 162, 192, 0.48) };
    let stops = [(0.0, tint), (0.46, Cor { a: tint.a * 0.80, ..tint }), (0.76, Cor { a: tint.a * 0.31, ..tint }), (1.0, Cor { a: 0.0, ..tint })];
    let Some(light) = (unsafe { radial(rt(), &stops, pt(0.0, 0.0), pt(0.0, 0.0), 1.0, 1.0) }) else { return };
    let Some(shade) = soft_brush(rgb(8, 18, 37, 0.53)) else { return };
    let count = u32::from(density) + 2;
    let bank_width = (width * (0.14 + f32::from(density) * 0.04)).clamp(88.0, 360.0);
    for i in 0..count {
        let k = i * 51;
        let span = width + 4.0 * bank_width;
        let phase = (i as f32 / count as f32 + noise(k) * 0.13 + seconds * (3.5 + noise(k + 1) * 4.0) / span).rem_euclid(1.0);
        let x = area.left - 2.0 * bank_width + phase * span;
        let y = area.top + height * (0.15 + (i % 3) as f32 * 0.11 + noise(k + 2) * 0.057);
        let ry = (height * (0.074 + noise(k + 3) * 0.075)).clamp(32.0, 120.0);
        // A sombra e os volumes menores dão profundidade sem contornos duros.
        glow(&shade, pt(x, y + ry * 0.46), bank_width * 1.35, ry, 0.67);
        glow(&light, pt(x, y + ry * 0.16), bank_width * 1.33, ry * 0.72, 0.53);
        for j in 0..7 {
            let n = k + 5 + j * 5;
            let px = x + (j as f32 / 6.0 - 0.5) * bank_width * 1.85;
            let py = y - ry * (0.11 + noise(n) * 0.69);
            glow(&light, pt(px, py), bank_width * (0.27 + noise(n + 1) * 0.35), ry * (0.43 + noise(n + 2) * 0.62), 0.34 + noise(n + 3) * 0.49);
        }
    }
}

fn fog(area: RectF, seconds: f32, day: bool) {
    let (width, height) = (area.right - area.left, area.bottom - area.top);
    let tint = if day { rgb(203, 228, 221, 0.51) } else { rgb(143, 175, 185, 0.44) };
    let Some(brush) = soft_brush(tint) else { return };
    for layer in 0..5 {
        let n = layer * 9 + 311;
        let radius = width * (0.49 + noise(n) * 0.40);
        let span = width + 2.0 * radius;
        let direction = if layer % 2 == 0 { 1.0 } else { -1.0 };
        for i in 0..3 {
            let phase = (i as f32 / 3.0 + noise(n + 1) + seconds * direction * (3.2 + layer as f32 * 2.5) / span).rem_euclid(1.0);
            let x = area.left - radius + phase * span;
            let y = area.top + height * (0.25 + layer as f32 * 0.16 + noise(n + 2 + i) * 0.068);
            glow(&brush, pt(x, y), radius, height * (0.05 + noise(n + 5 + i) * 0.11), 0.51 + noise(n + 2 + i) * 0.25);
        }
    }
}

fn storm_light(area: RectF, seconds: f32) {
    let strength = (1.0 - (seconds.rem_euclid(15.0) - 9.0).abs() / 0.53).max(0.0).powi(2);
    if strength > 0.0 {
        if let Some(brush) = soft_brush(rgb(184, 194, 240, 0.33)) {
            glow(&brush, point(area, 0.81, 0.16), (area.right - area.left) * 0.4, (area.bottom - area.top) * 0.35, strength);
        }
    }
}

fn rain(area: RectF, seconds: f32, level: u8) {
    let width = area.right - area.left;
    let height = area.bottom - area.top;
    let count = ((width / 7.0) as u32).clamp(28, 155) * u32::from(level) / 2;
    for i in 0..count {
        let k = i * 7 + 101;
        let depth = 0.3 + noise(k) * 0.7;
        let length = (6.0 + f32::from(level) * 7.0) * depth;
        let dx = length * 0.37;
        let fall = seconds * (160.0 + 320.0 * depth);
        let y = area.top - length + (noise(k + 1) * height + fall).rem_euclid(height + 2.0 * length);
        let x = area.left - length + (noise(k + 2) * width - fall * 0.37).rem_euclid(width + 2.0 * length);
        line(pt(x, y), pt(x - dx, y + length), rgb(182, 216, 247, 0.13 + depth * 0.27), 0.45 + depth * 0.72);
    }
}

fn snow(area: RectF, seconds: f32, level: u8) {
    let (width, height) = (area.right - area.left, area.bottom - area.top);
    let count = ((width / 20.0) as u32).clamp(16, 70) * u32::from(level);
    for i in 0..count {
        let k = i * 8 + 201;
        let depth = 0.34 + noise(k) * 0.66;
        let drift = (seconds * (0.52 + depth * 0.68) + noise(k + 1) * 12.0).sin() * 14.0;
        let x = area.left - 16.0 + (noise(k + 2) * width + seconds * depth * 11.0).rem_euclid(width + 32.0) + drift;
        let y = area.top - 4.0 + (noise(k + 3) * height + seconds * (13.0 + 37.0 * depth)).rem_euclid(height + 8.0);
        circle(pt(x, y), depth * (1.35 + noise(k + 4) * 1.8), rgb(232, 244, 255, depth * 0.72), true, 0.0);
    }
}

#[cfg(test)]
mod tests {
    use super::Sky;

    #[test]
    fn classifies_weather_effects_and_motion() {
        for (code, sky) in [
            (0, Sky::Clear), (1, Sky::Clouds(1)), (3, Sky::Clouds(3)), (48, Sky::Fog),
            (55, Sky::Rain(1)), (63, Sky::Rain(2)), (82, Sky::Rain(3)), (77, Sky::Snow(1)),
            (86, Sky::Snow(2)), (97, Sky::Storm), (-1, Sky::Unknown),
        ] {
            assert_eq!(Sky::from_code(code), sky);
        }
        assert!(!Sky::Clear.moves(true));
        assert!(Sky::Clear.moves(false));
        assert!(Sky::Fog.moves(false));
        assert!(!Sky::Unknown.moves(true));
    }
}
