#[path = "controls.rs"]
mod controls;
#[path = "manager.rs"]
mod manager;
use crate::ops::Op;
fn mount_name(d: &Volume) -> String {
    if d.blank() {
        d.code()
    } else {
        format!("{}:", d.code())
    }
}
#[path = "dashboard.rs"]
mod dashboard;
pub(super) fn place_cursor(x: f32, extend: bool) {
    controls::place_cursor(x, extend);
}
use super::{app, Action, Volume};
use ::windows::Win32::Graphics::{Direct2D::D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, DirectWrite::*};
use ::windows::Win32::Storage::FileSystem::*;
use comum::{app2d::*, *};

pub fn fonts() {
    let bold = DWRITE_FONT_WEIGHT_SEMI_BOLD;
    let center = DWRITE_TEXT_ALIGNMENT_CENTER;
    let end = DWRITE_TEXT_ALIGNMENT_TRAILING;
    app().fonts = vec![
        fmt_w(12., bold),
        fmt(13.),
        fmt_w(14., bold),
        fmt_w(16., bold),
        fmt_w(21., bold),
        fmt_wa(19., DWRITE_FONT_WEIGHT_NORMAL, center),
        fmt_wa(13., DWRITE_FONT_WEIGHT_NORMAL, end),
        fmt_wa(12., DWRITE_FONT_WEIGHT_NORMAL, center),
        fmt_wa(13., bold, center),
        fmt_full(13., DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_LEADING, true, None),
        fmt_wa(14., DWRITE_FONT_WEIGHT_NORMAL, end),
        fmt_full(16., DWRITE_FONT_WEIGHT_NORMAL, center, false, Some(&icon_family())),
        fmt(14.),
        fmt_w(17., bold),
        fmt_wa(11.8, DWRITE_FONT_WEIGHT_NORMAL, center),
        fmt_w(27., DWRITE_FONT_WEIGHT_BOLD),
        fmt(11.5),
        fmt_wa(11.5, DWRITE_FONT_WEIGHT_NORMAL, end),
        fmt_wa(11., DWRITE_FONT_WEIGHT_NORMAL, center),
    ];
}
fn label(t: &str, font: usize, r: RectF, c: Cor) {
    text(t, &app().fonts[font], r, c);
}
fn bytes(n: u64) -> String {
    let mut value = n as f64;
    let mut unit = "bytes";
    for u in ["KB", "MB", "GB", "TB"] {
        if value < 1000. {
            break;
        }
        value /= 1000.;
        unit = u;
    }
    let mut number = format!("{value:.2}");
    if number.ends_with(".00") {
        number.truncate(number.len() - 3);
    }
    if matches!(idioma::current(), idioma::RU | idioma::PT) {
        number = number.replace('.', ",");
    }
    format!("{} {}", number, tr(unit))
}
fn name(d: &Volume) -> String {
    if d.blank() {
        return tr("Não alocado");
    }
    if !d.label.is_empty() {
        return d.label.clone();
    }
    if d.external() {
        tr("Sem nome")
    } else {
        tr("Disco local")
    }
}
fn kind(d: &Volume) -> String {
    tr(if d.blank() {
        "Não alocado"
    } else if d.system {
        "Volume do sistema"
    } else if d.removable && d.bus == BusTypeUsb {
        "Volume USB removível"
    } else if d.external() {
        "Volume externo"
    } else {
        "Volume interno"
    })
}
fn connection(d: &Volume) -> String {
    [
        (BusTypeUsb, "USB"),
        (BusTypeNvme, "NVMe"),
        (BusTypeSata, "SATA"),
        (BusTypeScsi, "SCSI"),
        (BusTypeSd, "SD"),
        (BusTypeMmc, "MMC"),
        (BusType1394, "FireWire"),
        (BusTypeAta, "ATA"),
        (BusTypeRAID, "RAID"),
        (BusTypeSas, "SAS"),
        (BusTypeVirtual, "VHD"),
        (BusTypeFileBackedVirtual, "VHD"),
    ]
    .into_iter()
    .find(|(b, _)| *b == d.bus)
    .map_or("—", |(_, s)| s)
    .into()
}

const WHITE: Cor = col(1., 1., 1., 1.);
pub(super) const TOP: f32 = 59.;
struct Palette {
    night: bool,
    fg: Cor,
    dim: Cor,
    border: Cor,
    bg: Cor,
    empty: Cor,
    blue: Cor,
    shade: Cor,
    side: Cor,
    focus: Cor,
}
fn gray(g: i32) -> Cor {
    rgb(g, g, g, 1.)
}
fn palette() -> Palette {
    let night = dark();
    let pair = |day, night_color| if night { night_color } else { day };
    Palette {
        night,
        fg: pair(gray(39), gray(240)),
        dim: pair(gray(88), gray(191)),
        border: pair(rgb(0, 0, 0, 0.22), rgb(255, 255, 255, 0.38)),
        bg: pair(gray(247), rgb(35, 35, 34, 1.)),
        empty: pair(gray(218), gray(44)),
        blue: pair(rgb(36, 152, 218, 1.), rgb(39, 155, 242, 1.)),
        shade: pair(rgb(0, 0, 0, 0.075), rgb(255, 255, 255, 0.1)),
        side: pair(rgb(228, 232, 236, 1.), rgb(38, 40, 43, 1.)),
        focus: pair(rgb(39, 125, 203, 1.), rgb(28, 92, 190, 1.)),
    }
}
fn gradient(r: RectF, from: i32, to: i32) {
    for i in 0..18 {
        let y = |k: i32| r.top + (r.bottom - r.top) * (k as f32) / 18.;
        fill(rf(r.left, y(i), r.right, y(i + 1) + 0.4), gray(from + (to - from) * i / 18), 0.);
    }
}
fn bezel(p: &Palette, r: RectF, hit: Action, enabled: bool) {
    let pressed = enabled && app().pressed == Some(hit);
    fill(rf(r.left, r.top + 1., r.right, r.bottom + 1.), rgb(0, 0, 0, 0.24), 4.);
    fill(r, if p.night { gray(106) } else { gray(252) }, 4.);
    if enabled && app().hot == Some(hit) {
        fill(r, p.shade, 4.);
    }
    if pressed {
        fill(r, rgb(0, 0, 0, 0.15), 4.);
    }
    stroke_rect(r, if p.night { rgb(255, 255, 255, 0.13) } else { rgb(0, 0, 0, 0.16) }, 4., 0.8);
}
fn button(action: Action, r: RectF, enabled: bool) {
    if enabled && !app().busy() && app().form.is_none() && !app().info && !app().manager {
        bar_button(r);
        app().hits.push((r, action));
    }
}
pub(super) fn width_side(w: f32) -> f32 {
    (w * 0.232).clamp(182., 300.)
}
fn toolbar(p: &Palette, w: f32) {
    let side = width_side(w);
    let right = w - if bar() > 0. && semaforo::direita() { 89. } else { 9. };
    let idle = !app().busy() && !app().info && !app().manager && app().form.is_none();
    let dim = Cor { a: 0.43, ..p.dim };
    let glyph = if idle { p.fg } else { dim };
    gradient(rf(side, 0., w, TOP), if p.night { 58 } else { 246 }, if p.night { 54 } else { 238 });
    fill(rf(side, TOP - 1., w, TOP), rgb(0, 0, 0, if p.night { 0.52 } else { 0.15 }), 0.);
    let left = side + 15.;
    let view = rf(left, 10., left + 48., TOP - 6.);
    button(Action::View, view, true);
    if app().hot == Some(Action::View) {
        fill(view, p.shade, 5.);
    }
    let y = TOP * 0.5 - 4.;
    stroke_rect(rf(left + 7., y - 6., left + 23., y + 6.), glyph, 2., 1.1);
    line(pt(left + 13., y - 6.), pt(left + 13., y + 6.), glyph, 0.9);
    for dy in [-3., 0., 3.] {
        line(pt(left + 8.8, y + dy), pt(left + 11., y + dy), glyph, 0.8);
    }
    polyline(&[pt(left + 32., y - 1.6), pt(left + 35.5, y + 1.6), pt(left + 39., y - 1.6)], glyph, 1.3, false);
    label(&tr("Modo de visualização"), 14, rf(left + 1., TOP - 20., left + 47., TOP - 3.), glyph);
    let title = tr("Utilitário de Disco");
    let title_x = left + 57.;
    let tight = right - title_x < 535.;
    let title_id = if tight { 2 } else { 13 };
    let title_w = text_w(&app().fonts[title_id], &title);
    let start = title_x + title_w + 12.;
    let avail = right - start;
    let labels = avail >= 355.;
    let nav = avail > 420.;
    let d = app().selected().cloned();
    let actions = [
        (Action::Check, "Primeiros Socorros", "\u{e95e}", d.is_some(), 112.),
        (Action::Manage, "Partições", "\u{eb05}", d.is_some(), 96.),
        (Action::Erase, "Apagar este volume", "\u{e75c}", d.as_ref().is_some_and(Volume::can_erase), 76.),
        (Action::Open, "No Finder", "\u{e8b7}", d.as_ref().is_some_and(Volume::ready), 92.),
        (Action::Info, "Propriedades do volume", "\u{e946}", d.is_some(), 94.),
    ];
    let factor = (avail / if nav { 548. } else { 470. }).clamp(0.32, 1.22);
    let compact = labels && factor < 0.92;
    let mut x = right - factor * if nav { 548. } else { 470. };
    label(&title, title_id, rf(title_x, 1., x - 2., TOP - 1.), glyph);
    let cy = if labels { 21. } else { TOP * 0.5 };
    if nav {
        let c = x + 39. * factor;
        let i = app().current.unwrap_or(0);
        let count = app().volumes.len();
        for (center, idx, sign, on) in [(c - 14., i.saturating_sub(1), -1., i > 0), (c + 14., i + 1, 1., i + 1 < count)] {
            let area = rf(center - 13., 6., center + 13., 35.);
            let action = Action::Select(idx);
            button(action, area, on);
            if on && app().hot == Some(action) {
                fill(area, p.shade, 4.);
            }
            let col = if on && idle { p.fg } else { dim };
            polyline(
                &[pt(center - 5., cy - sign * 2.5), pt(center, cy + sign * 2.5), pt(center + 5., cy - sign * 2.5)],
                col,
                1.35,
                false,
            );
        }
        line(pt(c, 14.), pt(c, 28.), p.border, 0.7);
        label(&tr("Navegar nos volumes"), 14, rf(x, 33., x + 78. * factor, TOP - 4.), glyph);
        x += 78. * factor;
    }
    let widths = actions.map(|(_, key, _, _, _)| text_w(&app().fonts[18], &tr(key)) + 8.);
    let min_size = widths.iter().sum::<f32>();
    let room = factor * 470.;
    for (i, (a, key, symbol, enabled, width)) in actions.into_iter().enumerate() {
        let adv = if compact { widths[i] + (room - min_size) / 5. } else { factor * width };
        let r = rf(x + 1., 5., x + adv - 1., TOP - 4.);
        let cx = (r.left + r.right) * 0.5;
        let c = if enabled && idle { p.dim } else { dim };
        button(a, r, enabled);
        if enabled && idle && (app().hot == Some(a) || app().pressed == Some(a)) {
            fill(r, if app().pressed == Some(a) { p.border } else { p.shade }, 6.);
        }
        if a == Action::Check {
            polyline(
                &[
                    pt(cx - 6., cy - 6.),
                    pt(cx - 8., cy - 6.),
                    pt(cx - 8., cy - 1.),
                    pt(cx - 7., cy + 1.),
                    pt(cx - 4., cy + 2.),
                    pt(cx - 1., cy + 1.),
                    pt(cx, cy - 1.),
                    pt(cx, cy - 6.),
                    pt(cx - 2., cy - 6.),
                ],
                c,
                1.15,
                false,
            );
            polyline(
                &[
                    pt(cx - 4., cy + 2.),
                    pt(cx - 4., cy + 5.),
                    pt(cx - 2., cy + 7.),
                    pt(cx + 3., cy + 7.),
                    pt(cx + 5., cy + 5.),
                    pt(cx + 5., cy - 1.),
                ],
                c,
                1.15,
                false,
            );
            circle(pt(cx + 5., cy - 3.), 2.1, c, false, 1.15);
        } else if a == Action::Manage {
            circle(pt(cx, cy), 7.8, c, false, 1.15);
            polyline(&[pt(cx, cy - 7.5), pt(cx, cy), pt(cx + 7.5, cy)], c, 1.1, false);
            line(pt(cx, cy), pt(cx - 5.3, cy + 5.3), c, 1.1);
        } else {
            label(symbol, 11, rf(cx - 15., cy - 12., cx + 15., cy + 12.), c);
        }
        if labels {
            label(
                &tr(key),
                if compact { 18 } else { 14 },
                rf(r.left, 33., r.right, TOP - 4.),
                if enabled && idle { p.dim } else { dim },
            );
        }
        x += adv;
    }
}
fn layers(x: f32, y: f32, c: Cor) {
    let a = |i: f32, j: f32| pt(x + i, y + j);
    polyline(&[a(0., 5.), a(7.7, 0.8), a(15.4, 5.), a(7.7, 9.3)], c, 1.25, true);
    for dy in [8.6, 12.2] {
        polyline(&[a(0., dy), a(7.7, dy + 4.2), a(15.4, dy)], c, 1.15, false);
    }
}
fn outline_disk(x: f32, y: f32, c: Cor) {
    let l = |a, b| pt(x + a, y + b);
    let mut path = Vec::with_capacity(24);
    let mut corner = |a: (f32, f32), b: (f32, f32), d: (f32, f32)| {
        for i in 0..=5 {
            let t = i as f32 / 5.;
            let u = 1. - t;
            path.push(l(u * u * a.0 + 2. * u * t * b.0 + t * t * d.0, u * u * a.1 + 2. * u * t * b.1 + t * t * d.1));
        }
    };
    corner((2.3, 4.), (2.9, 2.4), (4.5, 2.4));
    corner((11.5, 2.4), (13.1, 2.4), (13.7, 4.));
    corner((16., 9.2), (16.5, 10.5), (16., 12.1));
    corner((0., 12.1), (-0.5, 10.5), (0., 9.2));
    path.push(l(0., 9.2));
    path.push(l(2.3, 4.));
    polyline(&path, c, 1., false);
    fill(rf(x - 0.1, y + 9.3, x + 16.1, y + 14.2), rgb(16, 87, 162, 0.14), 2.);
    stroke_rect(rf(x - 0.1, y + 9.3, x + 16.1, y + 14.2), c, 2.2, 1.1);
    circle(l(12.9, 11.8), 0.84, c, true, 0.);
}
fn device_name(v: &Volume) -> String {
    if !v.model.is_empty() {
        return v.model.clone();
    }
    let disk = v.disk.map(|i| format!("{} {}", tr("Disco"), i)).unwrap_or_else(|| tr("Disco"));
    if v.bus == BusTypeUnknown {
        disk
    } else {
        format!("{disk} · {}", connection(v))
    }
}
fn sidebar(p: &Palette, side: f32, h: f32) {
    let mut y = TOP - 3.;
    let mut rows = Vec::new();
    let mut group = None;
    let mut last = None;
    let flat = app().flat;
    for i in 0..app().volumes.len() {
        let d = app().volumes[i].clone();
        let header = group != Some(d.external());
        if header {
            y += 30.;
            group = Some(d.external());
        }
        let parent = !flat && d.disk.is_some() && (header || last != d.disk);
        last = d.disk;
        let collapsed = !flat && d.disk.is_some_and(|id| app().collapsed.contains(&id));
        if parent {
            y += 32.;
        }
        rows.push((i, header, parent, collapsed, y));
        if !collapsed {
            y += 32.;
            if app().reveal && app().current == Some(i) {
                let min = (y - h + 4.).max(0.);
                app().scroll = app().scroll.clamp(min, (y - TOP - 92.).max(min));
            }
        }
    }
    app().reveal = false;
    app().max_scroll = (y - h + 10.).max(0.);
    app().scroll = app().scroll.min(app().max_scroll);
    fill(rf(0., 0., side, h), p.side, 0.);
    for i in 0..96 {
        let t = i as f32 / 96.;
        let alpha = 0.16 * (1. - ((t - 0.37).abs() * 3.5).min(1.)).powi(2);
        let tint = |channel: f32, blue: f32| channel + (blue / 255. - channel) * alpha;
        let tone = col(tint(p.side.r, 40.), tint(p.side.g, 114.), tint(p.side.b, 183.), 1.);
        fill(rf(0., h * t, side, h * (t + 1. / 96.) + 0.6), tone, 0.);
    }
    fill(rf(side - 1., 0., side, h), rgb(0, 0, 0, 0.47), 0.);
    push_clip(rf(0., TOP, side - 1., h));
    let active = app().selected().and_then(|d| d.disk);
    for (i, header, parent, collapsed, row) in rows {
        let d = app().volumes[i].clone();
        let y = row - app().scroll;
        if y + 32. < TOP || y - 62. > h {
            continue;
        }
        let y0 = if parent { y - 32. } else { y };
        if header {
            let t = if d.external() { "Externos" } else { "Internos" };
            label(&tr(t), 0, rf(17., y0 - 23., side - 7., y0), Cor { a: 0.76, ..p.dim });
        }
        let row_hit = |a: Action, yy: f32, on: bool| {
            let r = rf(10., yy + 0.3, side - 11., yy + 31.7);
            if on {
                fill(r, p.focus, 6.);
            } else if app().hot == Some(a) {
                fill(r, p.shade, 6.);
            }
            if r.bottom > TOP && !app().busy() {
                app().hits.push((rf(0., yy.max(TOP), side - 1., yy + 32.), a));
            }
            if on {
                WHITE
            } else {
                p.fg
            }
        };
        if parent {
            if let Some(id) = d.disk {
                let c = row_hit(Action::ToggleDisk(id), y0, collapsed && Some(id) == active);
                let cy = y0 + 16.;
                let arrow = if collapsed {
                    [pt(18., cy - 4.), pt(22., cy), pt(18., cy + 4.)]
                } else {
                    [pt(16., cy - 2.), pt(20., cy + 2.), pt(24., cy - 2.)]
                };
                polyline(&arrow, c, 1.3, false);
                layers(34., y0 + 7.5, if collapsed && Some(id) == active { WHITE } else { p.blue });
                label(
                    &device_name(&d),
                    if side < 210. { 1 } else { 12 },
                    rf(if side < 210. { 55. } else { 60. }, y0, side - 15., y0 + 32.),
                    c,
                );
            }
        }
        if !collapsed {
            let c = row_hit(Action::Select(i), y, app().current == Some(i));
            let x = if flat || d.disk.is_none() {
                34.
            } else if side < 210. {
                39.
            } else {
                52.
            };
            outline_disk(x, y + 7.5, if app().current == Some(i) { WHITE } else { p.blue });
            let caption = name(&d);
            let start = x + if side < 210. { 22. } else { 26. };
            let caption_font = if text_w(&app().fonts[12], &caption) > side - 36. - start { 16 } else { 12 };
            label(&caption, caption_font, rf(start, y, side - 36., y + 32.), c);
            label(&if d.blank() { String::new() } else { mount_name(&d) }, 6, rf(side - 39., y, side - 20., y + 32.), c);
        }
    }
    if app().max_scroll > 0. {
        let range = h - TOP;
        let thumb = range * range / (app().max_scroll + range);
        let y = TOP + (range - thumb) * app().scroll / app().max_scroll;
        fill(rf(side - 6., y, side - 2., y + thumb), p.border, 2.);
    }
    pop_clip();
}
fn large_drive(x: f32, y: f32, size: f32) {
    let target = rt();
    if app().icon.as_ref().is_none_or(|(t, _)| t != target) {
        app().icon = load_bitmap_bytes(target, include_bytes!("../volume.png")).map(|b| (target.clone(), b));
    }
    if let Some((_, bitmap)) = &app().icon {
        unsafe {
            rt().DrawBitmap(bitmap, Some(&rf(x, y, x + size, y + size)), 1., D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None);
        }
    }
}

fn format_name(d: &Volume) -> String {
    if d.unrecognized {
        tr("Não reconhecido")
    } else if !d.ready() {
        tr("Indisponível")
    } else {
        d.fs.clone()
    }
}
fn scheme(d: &Volume) -> String {
    if d.partition.scheme.is_empty() {
        "—".into()
    } else {
        d.partition.scheme.into()
    }
}
fn size_text(d: &Volume) -> String {
    if d.capacity > 0 {
        bytes(d.capacity)
    } else {
        "—".into()
    }
}
fn access(d: &Volume) -> String {
    if d.read_only {
        tr("Somente leitura")
    } else if d.ready() {
        tr("Leitura e gravação")
    } else {
        tr("Indisponível")
    }
}
fn sheet_button(p: &Palette, action: Action, r: RectF, title: &str, focus: bool) {
    bezel(p, r, action, true);
    if focus {
        stroke_rect(rf(r.left - 2.5, r.top - 2.5, r.right + 2.5, r.bottom + 2.5), p.blue, 5., 2.);
    }
    label(&tr(title), 8, r, p.fg);
    app().hits.push((r, action));
}
fn sheet(p: &Palette, d: &Volume, w: f32, h: f32, info: bool) {
    app().hits.clear();
    fill(rf(0., 0., w, h), rgb(0, 0, 0, 0.17), 0.);
    let x = (w - 492.) / 2.;
    let end = x + 492.;
    let bottom = TOP
        + if info && app().diagnostic.is_some() {
            365.
        } else if info {
            315.
        } else {
            296.
        };
    for i in (1..=12).rev() {
        let k = i as f32;
        fill(rf(x - k, TOP, end + k, bottom + k * 1.25), rgb(0, 0, 0, 0.024), k);
    }
    let area = rf(x, TOP, end, bottom);
    fill(area, if p.night { rgb(57, 57, 59, 1.) } else { gray(242) }, 0.);
    stroke_rect(area, rgb(0, 0, 0, 0.68), 0., 1.);
    stroke_rect(rf(x + 1., TOP + 1., end - 1., bottom - 1.), rgb(255, 255, 255, 0.17), 0., 0.8);
    large_drive(x + 20., TOP + 21., 66.);
    let title = if info {
        format!(
            "{}  ·  {}",
            tr(if app().diagnostic.is_some() { "Primeiros Socorros" } else { "Propriedades do volume" }),
            mount_name(d)
        )
    } else if let Some(op) = app().form.as_ref().map(|f| f.plan.op).filter(|op| *op != Op::Format) {
        format!("{} · {}  «{}»", tr(op.key()), mount_name(d), name(d))
    } else {
        format!("{} «{}» ({}:)?", tr("Apagar o volume"), name(d), d.letter as char)
    };
    label(&title, 2, rf(x + 99., TOP + 16., end - 16., TOP + 42.), p.fg);
    if info && app().diagnostic.is_some() {
        label(&format!("{}  ·  {}", name(d), size_text(d)), 1, rf(x + 99., TOP + 40., end - 16., TOP + 63.), p.fg);
        label(&format!("{}  ·  {}", device_name(d), format_name(d)), 1, rf(x + 99., TOP + 62., end - 16., TOP + 84.), p.dim);
        manager::first_aid(p, d, x, end, bottom);
        return;
    }
    if info {
        label(&format!("{}  ·  {}", device_name(d), connection(d)), 1, rf(x + 99., TOP + 41., end - 16., TOP + 64.), p.fg);
        label(&format!("{}  ·  {}", format_name(d), size_text(d)), 1, rf(x + 99., TOP + 62., end - 16., TOP + 82.), p.dim);
        for (index, (k, v)) in [
            ("Ponto de montagem", d.root()),
            ("Esquema de partição", scheme(d)),
            ("Partição do disco", d.partition.number.to_string()),
            ("Tipo de volume", kind(d)),
            if d.unrecognized && d.can_erase() {
                ("Proteção contra gravação", tr("Não"))
            } else {
                ("Acesso ao volume", access(d))
            },
            ("Dispositivo", d.disk.map_or_else(|| "—".into(), |id| format!("disk{id}"))),
        ]
        .into_iter()
        .enumerate()
        {
            let y = TOP + 97. + index as f32 * 26.;
            line(pt(x + 24., y), pt(end - 24., y), p.border, 0.8);
            label(&tr(k), 1, rf(x + 24., y, x + 211., y + 26.), p.dim);
            label(&v, 6, rf(x + 218., y, end - 24., y + 26.), p.fg);
        }
        sheet_button(p, Action::Cancel, rf(end - 124., bottom - 45., end - 24., bottom - 20.), "Concluir", true);
        return;
    }
    if let Some(f) = app().form.clone() {
        controls::draw(p, &f, x, bottom, w, h)
    }
}
pub fn paint() {
    if !begin_paint() {
        return;
    }
    app().hits.clear();
    let sz = size();
    let (w, h) = (sz.width, sz.height);
    let p = palette();
    clear(p.bg);
    if w < 520. || h < 290. {
        end_paint();
        return;
    }
    let side = width_side(w);
    sidebar(&p, side, h);
    toolbar(&p, w);
    let gap = ((w - side) * 0.046).clamp(18., 52.);
    let d = app().selected().cloned();
    if let Some(v) = &d {
        dashboard::details(&p, v, side + gap, w - gap, h);
    } else if !app().busy() {
        label(&tr("Nenhum volume local encontrado."), 8, rf(side, TOP, w, h - 48.), p.dim);
    }
    let note = if app().scan.is_some() {
        tr("Atualizando discos…")
    } else if !app().status.is_empty() {
        app().status.clone()
    } else if let Some(v) = &d {
        if matches!(v.health, crate::volume::Health::Repair | crate::volume::Health::Warning | crate::volume::Health::Failed) {
            dashboard::status(v)
        } else if v.guard == crate::volume::Guard::Paging {
            tr("Este volume contém o arquivo de paginação do Windows.")
        } else if v.guard == crate::volume::Guard::System {
            tr("O disco do sistema está protegido.")
        } else if v.read_only {
            tr("Somente leitura")
        } else if v.unrecognized && v.can_erase() {
            tr("O Windows não reconhece o sistema de arquivos deste volume. Os dados podem ainda estar presentes.")
        } else if v.blank() {
            tr("Use Partições para criar um volume.")
        } else if !v.can_erase() {
            tr("O disco não permite formatação segura.")
        } else if v.can_erase() {
            tr("A formatação altera apenas o volume selecionado.")
        } else {
            String::new()
        }
    } else {
        String::new()
    };
    label(&note, 9, rf(side + gap, h - 48., w - gap, h - 3.), p.dim);
    if let Some(v) = app().form.clone() {
        sheet(&p, &v.plan.volume, w, h, false);
    } else if app().manager {
        if let Some(v) = d {
            manager::draw(&p, &v, w, h)
        }
    } else if app().info {
        if let Some(v) = d {
            sheet(&p, &v, w, h, true);
        }
    }
    end_paint();
}
