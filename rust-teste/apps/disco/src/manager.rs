use super::*;
pub(super) fn task_button(p: &Palette, d: &Volume, op: Op, r: RectF) {
    let a = Action::Task(op);
    if op.allowed(d) {
        bezel(p, r, a, true);
        let fg = if op == Op::Delete {
            if p.night {
                rgb(255, 191, 181, 1.)
            } else {
                rgb(184, 40, 38, 1.)
            }
        } else {
            p.fg
        };
        label(&tr(op.key()), 8, r, fg);
        app().hits.push((r, a));
    } else {
        fill(r, p.shade, 5.);
        stroke_rect(r, p.border, 5., 0.6);
        label(&tr(op.key()), 8, r, Cor { a: 0.66, ..p.dim });
    }
}
pub(super) fn draw(p: &Palette, d: &Volume, w: f32, h: f32) {
    let layout = &d.layout;
    app().hits.clear();
    fill(rf(0., 0., w, h), rgb(0, 0, 0, 0.18), 0.);
    let x = (w - 562.) / 2.;
    let right = x + 562.;
    let y = TOP;
    let bottom = y + 372.;
    for i in (1..=12).rev() {
        let k = i as f32;
        fill(rf(x - k, y, right + k, bottom + k * 1.25), rgb(0, 0, 0, 0.024), k);
    }
    let area = rf(x, y, right, bottom);
    fill(area, if p.night { rgb(57, 57, 59, 1.) } else { gray(242) }, 0.);
    stroke_rect(area, rgb(0, 0, 0, 0.63), 0., 1.);
    let left = x + 24.;
    let end = right - 24.;
    large_drive(left, y + 16., 52.);
    label(&format!("{}  ·  {}", tr("Partições"), device_name(d)), 3, rf(left + 65., y + 13., end, y + 42.), p.fg);
    label(
        &format!("disk{}  ·  {}  ·  {}  ·  {}", d.disk.unwrap_or_default(), connection(d), scheme(d), bytes(layout.bytes)),
        1,
        rf(left + 65., y + 40., end, y + 62.),
        p.dim,
    );
    let bar = rf(left, y + 84., end, y + 124.);
    fill(bar, p.empty, 5.);
    if layout.bytes > 0 {
        let pos = |n: u64| left + (end - left) * (n as f64 / layout.bytes as f64).clamp(0., 1.) as f32;
        for slot in &layout.slots {
            let l = pos(slot.start);
            let r = pos(slot.start.saturating_add(slot.len));
            if r - l < 0.9 {
                continue;
            }
            let rect = rf(l, bar.top, r, bar.bottom);
            let selected = d.partition.number == slot.number && !d.blank();
            let index = app()
                .volumes
                .iter()
                .position(|v| v.disk == d.disk && v.partition.number == slot.number && slot.letter == Some(v.letter));
            let hit = index.map(Action::Select);
            let hot = hit.is_some() && app().hot == hit;
            let col = if selected {
                rgb(32, 112, 171, 1.)
            } else if hot {
                rgb(80, 131, 164, 1.)
            } else {
                gray(111)
            };
            fill(rect, col, if r - l > 18. { 4. } else { 0. });
            if let Some(a) = hit {
                app().hits.push((rect, a))
            }
            stroke_rect(rect, if selected { p.blue } else { p.border }, if r - l > 18. { 4. } else { 0. }, 0.8);
            if r - l > 35. {
                let id = slot.letter.map_or_else(|| format!("#{}", slot.number), |c| format!("{}:", c as char));
                let caption = if r - l > 151. { format!("{}  ·  {}", id, bytes(slot.len)) } else { id };
                label(&caption, 8, rect, WHITE);
            }
        }
    }
    stroke_rect(bar, p.border, 5., 0.9);
    let sel = if d.blank() { name(d) } else { format!("{}  {}  ·  {}", mount_name(d), name(d), format_name(d)) };
    label(&sel, 0, rf(left, y + 128., left + 239., y + 154.), p.fg);
    label(
        &format!("{}  ·  {} {}", tr("Maior espaço livre"), layout.room(), tr("MiB")),
        17,
        rf(left + 242., y + 128., end, y + 154.),
        p.dim,
    );
    let hint = if !layout.valid() {
        "O mapa de partições não está disponível."
    } else if !layout.writable || (!d.managed() && !d.blank()) {
        "Disco protegido. As alterações estão desativadas."
    } else if layout.can_create() {
        "É possível criar uma partição no espaço não alocado. Selecione um volume no mapa para editá-lo."
    } else if d.fs.eq_ignore_ascii_case("exFAT") {
        "Não há espaço não alocado suficiente. O Windows não pode reduzir exFAT. O espaço livre dentro do volume não cria uma partição."
    } else if Op::Resize.allowed(d) {
        "Reduza o volume para liberar espaço para uma nova partição. Mínimo de 32 MiB."
    } else {
        "Não há espaço disponível para outra partição."
    };
    label(&tr(hint), 9, rf(left, y + 153., end, y + 203.), p.dim);
    line(pt(left, y + 211.), pt(end, y + 211.), p.border, 0.8);
    for (i, op) in [Op::Create, Op::Resize, Op::Delete, Op::Rename, Op::Letter, Op::Eject].into_iter().enumerate() {
        let a = left + (i % 3) as f32 * 175.;
        let b = y + 229. + 42. * (i / 3) as f32;
        task_button(p, d, op, rf(a, b, a + 164., b + 28.));
    }
    sheet_button(p, Action::Cancel, rf(end - 104., bottom - 46., end, bottom - 20.), "Concluir", true);
}
pub(super) fn first_aid(p: &Palette, d: &Volume, x: f32, end: f32, bottom: f32) {
    let left = x + 24.;
    let right = end - 24.;
    let sep = |y| line(pt(left, TOP + y), pt(right, TOP + y), p.border, 0.8);
    sep(98.);
    label(&tr("Sistema de arquivos"), 2, rf(left, TOP + 105., right, TOP + 130.), p.fg);
    label(&dashboard::status(d), 9, rf(left, TOP + 127., right, TOP + 157.), p.dim);
    task_button(p, d, Op::Scan, rf(left, TOP + 162., left + 151., TOP + 187.));
    task_button(p, d, Op::Repair, rf(left + 163., TOP + 162., left + 323., TOP + 187.));
    sep(202.);
    use crate::ops::Media;
    let medium = if d.external() {
        connection(d)
    } else {
        match d.layout.media {
            Media::Ssd => "SSD".into(),
            Media::Hdd => "HDD".into(),
            _ => connection(d),
        }
    };
    label(&format!("{}  ·  {}", tr("Otimização"), medium), 2, rf(left, TOP + 208., right, TOP + 234.), p.fg);
    let note = if d.external() {
        "A desfragmentação de unidades USB e cartões está desativada. A verificação online requer NTFS."
    } else if Op::Trim.allowed(d) {
        "Para este SSD, use TRIM para informar quais blocos estão livres. A desfragmentação está desativada."
    } else if Op::Defrag.allowed(d) {
        "Analise o disco para saber se o Windows recomenda a desfragmentação."
    } else {
        "A otimização exige um volume NTFS íntegro em um HDD ou SSD identificado."
    };
    label(&tr(note), 9, rf(left, TOP + 233., right, TOP + 280.), p.dim);
    if d.layout.media == Media::Ssd && !d.external() {
        task_button(p, d, Op::Trim, rf(left, TOP + 282., left + 198., TOP + 307.));
    } else {
        task_button(p, d, Op::Analyze, rf(left, TOP + 282., left + 151., TOP + 307.));
        task_button(p, d, Op::Defrag, rf(left + 163., TOP + 282., left + 323., TOP + 307.));
    }
    sheet_button(p, Action::Cancel, rf(right - 96., bottom - 42., right, bottom - 18.), "Concluir", true);
}
