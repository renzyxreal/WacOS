use super::*;
use crate::volume::Health;

pub(super) fn status(d: &Volume) -> String {
    tr(if d.unrecognized {
        "Não foi possível identificar o sistema de arquivos."
    } else {
        match d.health {
            Health::Healthy => "O Windows não informou problemas no volume.",
            Health::Repair => "O Windows recomenda o reparo completo do sistema de arquivos.",
            Health::Warning => "O Windows informou um aviso sobre o volume.",
            Health::Failed => "O Windows detectou uma falha no volume.",
            Health::Unknown => "Não foi possível verificar o estado do volume.",
        }
    })
}

fn finder(x: f32, y: f32, s: f32) {
    let target = rt();
    if app().badge.as_ref().is_none_or(|(t, _)| t != target) {
        app().badge =
            load_bitmap_bytes(target, include_bytes!("../../../../icones/sequoia/Finder.png")).map(|b| (target.clone(), b));
    }
    if let Some((_, bitmap)) = &app().badge {
        unsafe {
            rt().DrawBitmap(bitmap, Some(&rf(x, y, x + s, y + s)), 1., D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None);
        }
    }
}

fn table(p: &Palette, d: &Volume, r: RectF) {
    let space = |v| if d.ready() { bytes(v) } else { "—".to_string() };
    let rows = [
        ("Ponto de montagem", d.root()),
        ("Tipo de volume", kind(d)),
        ("Capacidade", size_text(d)),
        ("Sistema de arquivos", format_name(d)),
        ("Disponível no volume", space(d.free)),
        ("Conexão", connection(d)),
        ("Espaço usado", space(d.capacity.saturating_sub(d.free))),
        ("Dispositivo", d.disk.map_or_else(|| "—".into(), |n| format!("disk{n}s{}", d.partition.number))),
        ("Esquema de partição", scheme(d)),
        ("Acesso ao volume", access(d)),
    ];
    let mid = (r.left + r.right) / 2.;
    let dy = (r.bottom - r.top) / 5.;
    fill(r, if p.night { gray(42) } else { WHITE }, 4.);
    stroke_rect(r, p.border, 4., 1.);
    line(pt(mid, r.top + 10.), pt(mid, r.bottom - 10.), p.border, 0.8);
    for (i, (k, value)) in rows.into_iter().enumerate() {
        let (l, end) = if i % 2 == 0 { (r.left + 10., mid - 10.) } else { (mid + 10., r.right - 10.) };
        let y = r.top + (i / 2) as f32 * dy;
        if i >= 2 {
            line(pt(l, y), pt(end, y), p.border, 0.7);
        }
        let key = tr(k);
        let compact = text_w(&app().fonts[1], &key) + text_w(&app().fonts[6], &value) + 9. > end - l;
        let (kf, vf) = if compact { (16, 17) } else { (1, 6) };
        let split = (l + text_w(&app().fonts[kf], &key) + 7.).min(end - text_w(&app().fonts[vf], &value)).max(l + 0.38 * (end - l));
        label(&key, kf, rf(l, y, split, y + dy), p.fg);
        label(&value, vf, rf(split, y, end, y + dy), p.fg);
    }
}

fn other_volumes(d: &Volume, all: &[Volume]) -> (u64, usize) {
    if d.disk.is_none() || !d.ready() {
        return (0, 0);
    }
    all.iter()
        .filter(|v| v.letter != d.letter && v.disk == d.disk && v.ready() && v.partition.number != d.partition.number)
        .fold((0, 0), |(sum, n), v| (sum.saturating_add(v.capacity), n + 1))
}

pub(super) fn details(p: &Palette, d: &Volume, l: f32, end: f32, h: f32) {
    let span = end - l;
    let k = ((h - TOP - 49.) / 450.).clamp(0.7, 1.);
    let cy = TOP + 63. * k;
    let s = 72. * k;
    large_drive(l - 3., cy - s / 2., s);
    if d.system {
        finder(l + s * 0.49, cy + 1., s * 0.51);
    }
    let left = l + s + 15.;
    let (others, count) = other_volumes(d, &app().volumes);
    let total = d.capacity.saturating_add(others);
    let cap_w = (span * 0.275).clamp(130., 246.);
    let frame = rf(end - cap_w, cy - 23., end, cy + 19.);
    let limit = frame.left - 12.;
    let title = name(d);
    let font = if text_w(&app().fonts[15], &title) <= limit - left {
        15
    } else if text_w(&app().fonts[4], &title) <= limit - left {
        4
    } else {
        3
    };
    label(&title, font, rf(left, cy - 36., limit, cy - 4.), p.fg);
    label(&format!("{} · {}", kind(d), format_name(d)), 1, rf(left, cy - 6., limit, cy + 13.), p.dim);
    label(&format!("{}  ·  {}", mount_name(d), device_name(d)), 1, rf(left, cy + 13., limit, cy + 32.), p.dim);
    stroke_rect(frame, Cor { a: 0.65, ..p.dim }, 4., 1.1);
    label(&if total == 0 { "—".into() } else { bytes(total) }, 5, frame, p.dim);
    if count > 0 {
        label(&format!("{} ({})", tr("Volumes no disco"), count + 1), 14, rf(frame.left, cy + 19., end, cy + 39.), p.dim);
    }
    let sep = TOP + 126. * k;
    line(pt(l, sep), pt(end, sep), p.border, 0.75);
    let y = sep + 29. * k;
    let bar = rf(l + 2., y, end - 2., y + 27. * k);
    let used = d.capacity.saturating_sub(d.free);
    let blue = if p.night { rgb(40, 105, 143, 1.) } else { rgb(62, 157, 221, 1.) };
    let other = if p.night { gray(107) } else { gray(162) };
    fill(bar, p.empty, 4.);
    if d.ready() {
        let pos = |n: u64| bar.left + (n as f64 / total as f64) as f32 * (bar.right - bar.left);
        let a = if others == 0 { bar.left + d.usage() * (bar.right - bar.left) } else { pos(used) };
        let b = pos(used.saturating_add(others));
        if others > 0 {
            push_clip(rf(a, y, b, bar.bottom));
            fill(bar, other, 4.);
            pop_clip();
        }
        if used > 0 {
            push_clip(rf(bar.left, y, a, bar.bottom));
            fill(bar, blue, 4.);
            stroke_rect(bar, p.blue, 4., 1.25);
            pop_clip();
        }
        if a > bar.left + 1. && a < bar.right - 1. {
            line(pt(a, y), pt(a, bar.bottom), p.blue, 1.)
        }
        if others > 0 {
            line(pt(b, y), pt(b, bar.bottom), p.dim, 0.8);
        }
        let mut legend = vec![("Espaço usado", used, blue)];
        if others > 0 {
            legend.push(("Outros volumes", others, other))
        }
        legend.push(("Espaço livre", d.free, p.empty));
        let width = (span - 4.) / legend.len() as f32;
        let yy = bar.bottom + 9.;
        for (i, (key, val, c)) in legend.into_iter().enumerate() {
            let x = bar.left + width * i as f32;
            let dot = rf(x, yy + 4., x + 11., yy + 15.);
            fill(dot, c, 3.);
            stroke_rect(dot, if i == 0 { p.blue } else { p.border }, 3., 1.);
            label(&tr(key), 0, rf(x + 18., yy, x + width - 4., yy + 19.), p.fg);
            label(&bytes(val), 1, rf(x + 18., yy + 20., x + width - 4., yy + 40.), p.dim);
        }
    } else {
        push_clip(rf(bar.left + 3., y + 1., bar.right - 3., bar.bottom - 1.));
        let mut x = l;
        while x < end + 30. {
            line(pt(x, y), pt(x - 16., bar.bottom), Cor { a: 0.6, ..blue }, 6.);
            x += 13.;
        }
        pop_clip();
        label(
            &if d.blank() {
                format!("{}  ·  {} {}", tr("Maior espaço livre"), d.layout.room(), tr("MiB"))
            } else {
                tr("O espaço livre e o espaço usado são desconhecidos.")
            },
            1,
            rf(l, bar.bottom + 7., end, bar.bottom + 44.),
            p.dim,
        );
    }
    stroke_rect(bar, p.border, 4., 1.);
    let top = bar.bottom + 51. + 27. * k;
    let bottom = (top + 182. * k).min(h - 44.);
    table(p, d, rf(l, top, end, bottom));
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exclude_aliases_and_unrelated_disks() {
        let d = crate::volume::tests::usb();
        let mut neighbor = d.clone();
        neighbor.letter = b'G';
        neighbor.partition.number = 2;
        let mut alias = d.clone();
        alias.letter = b'H';
        let mut elsewhere = neighbor.clone();
        elsewhere.disk = Some(5);
        assert_eq!(other_volumes(&d, &[d.clone(), neighbor, alias, elsewhere]), (d.capacity, 1));
    }
}
