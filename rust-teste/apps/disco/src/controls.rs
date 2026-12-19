use super::*;
use crate::erase::{self, Focus, Form};
fn bounds(x: f32, y: f32) -> RectF {
    rf(x + 141., TOP + y, x + 420., TOP + y + 22.)
}
fn focus(p: &Palette, r: RectF) {
    stroke_rect(rf(r.left - 1.6, r.top - 1.6, r.right + 1.6, r.bottom + 1.6), Cor { a: 0.78, ..p.blue }, 3.5, 2.7);
}
pub(super) fn place_cursor(x: f32, extend: bool) {
    let left = (size().width - 492.) / 2. + 141. + 5.;
    let font = app().fonts[12].clone();
    let Some(f) = app().form.as_mut() else { return };
    f.focus = Focus::Input;
    let pos = x - left + f.offset;
    let mut prev = 0.;
    let mut caret = 0;
    for (i, c) in f.edit.text.char_indices() {
        let next = i + c.len_utf8();
        let width = text_w(&font, &f.edit.text[..next]);
        if pos < (prev + width) * 0.5 {
            break;
        }
        prev = width;
        caret = next;
    }
    f.edit.place(caret, extend);
}
fn input(p: &Palette, f: &Form, r: RectF) {
    let focused = f.focus == Focus::Input;
    let bg = if p.night { rgb(56, 60, 63, 1.) } else { WHITE };
    fill(r, bg, 2.);
    stroke_rect(r, p.border, 2., 0.9);
    if focused {
        focus(p, r)
    }
    let e = &f.edit;
    let font = &app().fonts[12].clone();
    let measure = |n: usize| text_w(font, &e.text[..n]);
    let cursor = measure(e.caret);
    let width = r.right - r.left - 11.;
    let offset = f.offset.min((measure(e.text.len()) - width).max(0.)).max(cursor - width).min(cursor);
    if let Some(editor) = app().form.as_mut() {
        editor.offset = offset
    }
    let start = r.left + 5. - offset;
    let clip = rf(r.left + 4., r.top + 1., r.right - 4., r.bottom - 1.);
    push_clip(clip);
    let range = e.range();
    let selection = rf(start + measure(range.start), r.top + 1., start + measure(range.end), r.bottom - 1.);
    let rect = rf(start, r.top, start + 3500., r.bottom);
    if focused && !range.is_empty() {
        fill(selection, if p.night { rgb(60, 102, 146, 1.) } else { rgb(183, 215, 253, 1.) }, 0.);
    }
    label(&e.text, 12, rect, p.fg);
    if focused && range.is_empty() {
        fill(rf(start + cursor, r.top + 2., start + cursor + 1.1, r.bottom - 2.), p.fg, 0.);
    }
    pop_clip();
    app().hits.push((r, Action::Field));
}
fn selector(p: &Palette, f: &Form, r: RectF) {
    bezel(p, r, Action::Format, true);
    if f.focus == Focus::Format {
        focus(p, r)
    }
    label(f.plan.fs.id(), 12, rf(r.left + 8., r.top, r.right - 23., r.bottom), p.fg);
    let x = r.right - 9.;
    let y = r.top + 11.;
    let blue = if p.night { rgb(24, 103, 200, 1.) } else { rgb(40, 128, 242, 1.) };
    fill(rf(x - 9., r.top, r.right, r.bottom), blue, 3.);
    fill(rf(x - 9., r.top, x - 4., r.bottom), blue, 0.);
    for sign in [-1., 1.] {
        polyline(&[pt(x - 3.5, y + sign * 2.), pt(x, y + sign * 5.4), pt(x + 3.5, y + sign * 2.)], WHITE, 1.3, false);
    }
    app().hits.push((r, Action::Format));
}
fn choices(p: &Palette, f: &Form, r: RectF, w: f32, h: f32) {
    let Some(selected) = f.menu else { return };
    let options: Vec<_> = erase::formats(&f.plan.volume).collect();
    let y = r.top - 4. - options.iter().position(|x| *x == f.plan.fs).unwrap_or(0) as f32 * 25.;
    let area = rf(r.left - 3., y, r.right + 3., y + 8. + options.len() as f32 * 25.);
    app().hits.clear();
    for i in 1..=8 {
        let d = i as f32;
        fill(rf(area.left - d, y - d * 0.4, area.right + d, area.bottom + d * 1.35), rgb(0, 0, 0, 0.043), 6. + d);
    }
    fill(area, if p.night { gray(62) } else { gray(252) }, 7.);
    stroke_rect(area, p.border, 7., 0.7);
    let active = if let Some(Action::Choose(fs)) = app().hot { fs } else { selected };
    for (i, fs) in options.iter().enumerate() {
        let top = y + 4. + i as f32 * 25.;
        let row = rf(r.left, top, r.right, top + 25.);
        let c = if *fs == active {
            fill(row, rgb(24, 107, 208, 1.), 4.);
            WHITE
        } else {
            p.fg
        };
        if *fs == f.plan.fs {
            polyline(&[pt(r.left + 6., top + 12.), pt(r.left + 9., top + 15.), pt(r.left + 15., top + 8.)], c, 1.6, false);
        }
        label(fs.id(), 12, rf(r.left + 21., top, r.right - 5., top + 25.), c);
        app().hits.push((row, Action::Choose(*fs)));
    }
    app().hits.push((rf(0., 0., w, h), Action::Shade));
}
fn primary(p: &Palette, a: Action, r: RectF, title: &str, on: bool, focused: bool) {
    if on {
        sheet_button(p, a, r, title, focused);
        if a == Action::Commit {
            fill(r, if app().pressed == Some(a) { rgb(157, 50, 45, 1.) } else { rgb(198, 53, 47, 1.) }, 4.);
            label(&tr(title), 8, r, WHITE);
        }
    } else {
        fill(r, p.shade, 4.);
        label(&tr(title), 8, r, Cor { a: 0.63, ..p.dim });
    }
}
pub(super) fn draw(p: &Palette, f: &Form, x: f32, bottom: f32, w: f32, h: f32) {
    let end = x + 492.;
    let v = &f.plan.volume;
    let op = f.plan.op;
    let message = if op != Op::Format {
        op.warning()
    } else if f.reviewing {
        "Todos os arquivos do volume serão apagados. Confira o disco e o formato antes de confirmar. Não é possível desfazer."
    } else if v.guard == crate::volume::Guard::Repair {
        "O Windows indica que o volume precisa de reparo. A formatação apagará todos os arquivos. Verifique a unidade e escolha um formato."
    } else if v.unrecognized {
        "O sistema de arquivos não é reconhecido. Pode haver dados neste volume. A formatação apagará todo o conteúdo. Escolha um nome e um formato."
    } else {
        "A formatação rápida apagará todos os dados deste volume. Não é possível desfazer. Escolha um nome e um formato."
    };
    label(&tr(message), 9, rf(x + 99., TOP + 40., end - 19., TOP + 106.), p.fg);
    let device =
        format!("{}  ·  {}  ·  {}", mount_name(v), if v.blank() { bytes(v.layout.bytes) } else { size_text(v) }, device_name(v));
    label(&device, 0, rf(x + 99., TOP + 104., end - 16., TOP + 125.), p.dim);
    let cancel = rf(end - 246., bottom - 43., end - 147., bottom - 20.);
    let next = rf(end - 134., bottom - 43., end - 23., bottom - 20.);
    sheet_button(p, Action::Cancel, cancel, "Cancelar", f.focus == Focus::Cancel);
    let field = |key: &str, y: f32| {
        let r = bounds(x, y);
        label(&tr(key), 10, rf(x + 10., r.top, r.left - 10., r.bottom), p.fg);
        r
    };
    let hint = |msg: &str, bad: bool| {
        label(
            &tr(msg),
            14,
            rf(x + 9., TOP + 222., end - 9., TOP + 247.),
            if bad {
                if p.night {
                    rgb(255, 154, 141, 1.)
                } else {
                    rgb(169, 30, 18, 1.)
                }
            } else {
                p.dim
            },
        )
    };
    let details = if v.blank() {
        format!("{}  ·  {}", v.code(), scheme(v))
    } else {
        format!("disk{}  ·  #{}  ·  {}  ·  {}", v.disk.unwrap_or_default(), v.partition.number, scheme(v), format_name(v))
    };
    let param = match op {
        Op::Resize | Op::Create => "Tamanho (MiB)",
        Op::Letter => "Nova letra",
        _ => "Nome do volume",
    };
    if f.reviewing {
        if op == Op::Format {
            let r = field("Nome do volume", 135.);
            label(&f.plan.name, 12, r, p.fg);
            let r = field("Formato do volume", 163.);
            label(&format!("{}  ·  {}  ·  {}", f.plan.fs.id(), scheme(v), tr("Sem alterações")), 12, r, p.fg);
        } else {
            label(&details, 12, field("Dispositivo", 135.), p.fg);
            if op.needs_value() {
                label(&f.plan.name, 12, field(param, 163.), p.fg);
            } else {
                label(&name(v), 12, field("Nome do volume", 163.), p.fg);
            }
        }
        let r = bounds(x, 197.);
        label(&format!("{} {}", tr("Digite"), f.challenge()), 10, rf(x + 9., r.top, r.left - 10., r.bottom), p.fg);
        input(p, f, r);
        let bad = !f.matches() && !f.edit.text.is_empty();
        hint(
            if f.matches() {
                "Confira a operação e confirme no botão abaixo."
            } else if v.blank() {
                "Digite o identificador completo do disco."
            } else {
                "Use a letra latina da unidade, com ou sem dois-pontos."
            },
            bad,
        );
        primary(
            p,
            Action::Commit,
            next,
            match op {
                Op::Format => "Apagar este volume",
                Op::Delete => "Excluir",
                _ => "Confirmar",
            },
            f.matches(),
            f.focus == Focus::Continue,
        );
    } else if op != Op::Format {
        label(&details, 12, field("Dispositivo", 135.), p.fg);
        if op.needs_value() {
            input(p, f, field(param, 165.));
            let help = match op {
                Op::Letter => format!(
                    "{}  {}",
                    tr("Letras livres"),
                    crate::ops::letters(v).map(|c| (c as char).to_string()).collect::<Vec<_>>().join("  ")
                ),
                Op::Create => format!("{}  {} {}", tr("Maior espaço livre"), v.layout.room(), tr("MiB")),
                Op::Resize => format!("{}  {} {}", tr("Tamanho atual"), v.partition.length / crate::ops::MIB, tr("MiB")),
                _ => String::new(),
            };
            label(&help, 14, rf(x + 16., TOP + 191., end - 16., TOP + 217.), p.dim);
            if f.draft().is_none() {
                if let Some(msg) = op.error(v, &f.edit.text) {
                    hint(msg, true)
                }
            }
        } else {
            label(&name(v), 12, field("Nome do volume", 165.), p.fg);
            hint("A próxima etapa exige confirmação.", false);
        }
        primary(p, Action::Continue, next, "Continuar…", f.draft().is_some(), f.focus == Focus::Continue);
    } else {
        input(p, f, field("Nome do volume", 135.));
        let menu = field("Formato do volume", 166.);
        selector(p, f, menu);
        let r = field("Esquema atual", 197.);
        fill(r, p.shade, 3.);
        stroke_rect(r, p.border, 3., 0.6);
        label(&format!("{}  ·  {}", scheme(v), tr("Sem alterações")), 12, rf(r.left + 8., r.top, r.right - 6., r.bottom), p.dim);
        let error = f.plan.fs.error(&f.edit.text);
        if let Some(msg) = error {
            label(
                &tr(msg),
                7,
                rf(x + 8., TOP + 221., end - 8., TOP + 246.),
                if p.night { rgb(255, 154, 141, 1.) } else { rgb(169, 30, 18, 1.) },
            );
        }
        if error.is_none() {
            hint(
                if v.supported.is_some() {
                    "A lista mostra os formatos oferecidos pelo Windows para este volume."
                } else {
                    "O Windows não informou a lista. Formatos limitados pelo tamanho do volume."
                },
                false,
            );
        }
        primary(p, Action::Continue, next, "Continuar…", error.is_none(), f.focus == Focus::Continue);
        choices(p, f, menu, w, h);
    }
}
