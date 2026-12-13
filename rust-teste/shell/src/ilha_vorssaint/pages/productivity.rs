//! Módulos de produtividade do modo Vorssaint: Transferência (Clipboard), Arquivos (Shelf),
//! Downloads e Bloco Rápido (Scratchpad).
use comum::windows::Win32::Graphics::Direct2D::*;
use comum::windows::Win32::Graphics::DirectWrite::*;
use comum::{col, rf, rr, tr, RectF};

use super::super::components::*;
use super::super::input::filtered_clips;
use super::super::model::*;

// ================= 4. TRANSFERÊNCIA (CLIPBOARD)
pub unsafe fn draw_clipboard(
    dc: &ID2D1DeviceContext,
    br: &ID2D1SolidColorBrush,
    vs: &mut VorsState,
    band: RectF,
    page: RectF,
    now_ms: f64,
    clips: &[String],
) {
    let cy = (band.top + band.bottom) * 0.5;
    // Banda esquerda: lupa (se busca fechada) ou rótulo
    if !vs.clip_search_open && vs.clip_query.is_empty() {
        let sr = rf(band.left, cy - 14.0, band.left + 28.0, cy + 14.0);
        draw_icon_btn(dc, br, sr, "magnifyingglass", false, vs.hover_hit == VorsHitId::ClipSearch, None);
        vs.hits.push(VorsHit { id: VorsHitId::ClipSearch, r: sr, arg: 0 });
    }
    // Banda direita: filtro fixados, compacto/confortável, limpar
    let clr_r = rf(band.right - 28.0, cy - 14.0, band.right, cy + 14.0);
    draw_icon_btn(dc, br, clr_r, "trash", false, vs.hover_hit == VorsHitId::ClipClear, None);
    vs.hits.push(VorsHit { id: VorsHitId::ClipClear, r: clr_r, arg: 0 });

    let cmp_r = rf(clr_r.left - 34.0, cy - 14.0, clr_r.left - 6.0, cy + 14.0);
    draw_icon_btn(dc, br, cmp_r, "list.bullet", vs.clip_compact, vs.hover_hit == VorsHitId::ClipCompactToggle, None);
    vs.hits.push(VorsHit { id: VorsHitId::ClipCompactToggle, r: cmp_r, arg: 0 });

    let pin_r = rf(cmp_r.left - 34.0, cy - 14.0, cmp_r.left - 6.0, cy + 14.0);
    draw_icon_btn(dc, br, pin_r, "line.3.horizontal.decrease.circle", vs.clip_pinned_only, vs.hover_hit == VorsHitId::ClipPinFilter, None);
    vs.hits.push(VorsHit { id: VorsHitId::ClipPinFilter, r: pin_r, arg: 0 });

    let mut top = page.top;
    if vs.clip_search_open || !vs.clip_query.is_empty() {
        let sf = rf(page.left, top, page.right, top + 34.0);
        fill_squircle(dc, br, sf, 12.0, C_CTL);
        stroke_squircle(dc, br, sf, 12.0, 1.0, col(1.0, 1.0, 1.0, 0.24));
        let scy = (sf.top + sf.bottom) * 0.5;
        draw_icon(dc, br, "magnifyingglass", box_around(sf.left + 16.0, scy, 13.0, 13.0), C_TEXT2);
        let txt = if vs.clip_query.is_empty() { tr("Buscar") } else { vs.clip_query.clone() };
        draw_text(
            dc,
            br,
            &txt,
            12.0,
            DWRITE_FONT_WEIGHT_NORMAL,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            rf(sf.left + 32.0, sf.top, sf.right - 12.0, sf.bottom),
            if vs.clip_query.is_empty() { C_TEXT3 } else { C_WHITE },
        );
        top += 42.0;
    }

    let list_r = rf(page.left, top, page.right, page.bottom);
    let items = filtered_clips(vs, clips);
    if items.is_empty() {
        draw_empty_state(dc, br, list_r, "doc.on.clipboard", &tr("Sem resultados"));
        return;
    }

    let card_h = if vs.clip_compact { 50.0f32 } else { 82.0f32 };
    let gap = 8.0f32;
    let total_h = items.len() as f32 * (card_h + gap);
    vs.clip_scroll = vs.clip_scroll.clamp(0.0, (total_h - (list_r.bottom - list_r.top)).max(0.0));

    dc.PushAxisAlignedClip(&list_r, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
    for (i, txt) in items.iter().enumerate() {
        let y = list_r.top + i as f32 * (card_h + gap) - vs.clip_scroll;
        if y + card_h < list_r.top || y > list_r.bottom {
            continue;
        }
        let r = rf(list_r.left, y, list_r.right, y + card_h);
        let pinned = vs.clip_pinned.contains(txt);
        let hovered = (vs.hover_hit == VorsHitId::ClipCard
            || vs.hover_hit == VorsHitId::ClipCopyBtn
            || vs.hover_hit == VorsHitId::ClipPinBtn
            || vs.hover_hit == VorsHitId::ClipDelBtn)
            && vs.hover_arg == i as i32;
        let hi = vs.clip_highlight == i;

        let bg = if hovered {
            if pinned { col(1.0, 1.0, 1.0, 0.16) } else { C_CTL_SEL }
        } else {
            C_CTL
        };
        fill_squircle(dc, br, r, 14.0, bg);
        if hi {
            stroke_squircle(dc, br, rf(r.left + 0.5, r.top + 0.5, r.right - 0.5, r.bottom - 0.5), 14.0, 1.0, col(1.0, 1.0, 1.0, 0.34));
        }

        let preview = txt.trim().replace('\r', "").replace('\n', " ");
        let body_r = rf(r.left + 12.0, r.top + 8.0, r.right - 92.0, r.bottom - if vs.clip_compact { 8.0 } else { 24.0 });
        draw_text_wrap(dc, br, &preview, 12.0, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_LEADING, body_r, C_WHITE);

        // Rodapé / atalho Ctrl+1..9
        if !vs.clip_compact {
            let foot_y = r.bottom - 20.0;
            if pinned {
                draw_icon(dc, br, "pin.fill", box_around(r.left + 17.0, foot_y + 7.0, 10.0, 10.0), C_ORANGE);
            }
            let len_lbl = format!("{} {}", txt.chars().count(), tr("caracteres"));
            draw_text(
                dc,
                br,
                &len_lbl,
                9.5,
                DWRITE_FONT_WEIGHT_NORMAL,
                DWRITE_TEXT_ALIGNMENT_LEADING,
                rf(r.left + if pinned { 28.0 } else { 12.0 }, foot_y, r.right - 80.0, r.bottom - 4.0),
                C_TEXT3,
            );
        }
        if i < 9 && !hovered {
            draw_mono(
                dc,
                br,
                &format!("Ctrl+{}", i + 1),
                9.5,
                DWRITE_FONT_WEIGHT_MEDIUM,
                DWRITE_TEXT_ALIGNMENT_TRAILING,
                rf(r.right - 52.0, r.bottom - 20.0, r.right - 10.0, r.bottom - 4.0),
                C_TEXT3,
            );
        }

        // Botões rápidos no hover (copiar -> ✓, fixar, apagar)
        if hovered {
            let cy_b = (r.top + r.bottom) * 0.5;
            let del_r = box_around(r.right - 18.0, cy_b, 24.0, 24.0);
            let pin_b = box_around(r.right - 44.0, cy_b, 24.0, 24.0);
            let cpy_r = box_around(r.right - 70.0, cy_b, 24.0, 24.0);
            let just_copied = vs.clip_copied_idx == i as i32 && now_ms - vs.clip_copied_at < 1600.0;
            draw_icon_btn(dc, br, cpy_r, if just_copied { "checkmark" } else { "doc.on.doc" }, just_copied, vs.hover_hit == VorsHitId::ClipCopyBtn && vs.hover_arg == i as i32, if just_copied { Some(C_GREEN) } else { None });
            draw_icon_btn(dc, br, pin_b, if pinned { "pin.fill" } else { "pin" }, pinned, vs.hover_hit == VorsHitId::ClipPinBtn && vs.hover_arg == i as i32, if pinned { Some(C_ORANGE) } else { None });
            draw_icon_btn(dc, br, del_r, "trash", false, vs.hover_hit == VorsHitId::ClipDelBtn && vs.hover_arg == i as i32, None);
            if let Some(cr) = super::clip_hit(r, list_r) {
                vs.hits.push(VorsHit { id: VorsHitId::ClipCard, r: cr, arg: i as i32 });
            }
            if let Some(cr) = super::clip_hit(cpy_r, list_r) {
                vs.hits.push(VorsHit { id: VorsHitId::ClipCopyBtn, r: cr, arg: i as i32 });
            }
            if let Some(cr) = super::clip_hit(pin_b, list_r) {
                vs.hits.push(VorsHit { id: VorsHitId::ClipPinBtn, r: cr, arg: i as i32 });
            }
            if let Some(cr) = super::clip_hit(del_r, list_r) {
                vs.hits.push(VorsHit { id: VorsHitId::ClipDelBtn, r: cr, arg: i as i32 });
            }
        } else if let Some(cr) = super::clip_hit(r, list_r) {
            vs.hits.push(VorsHit { id: VorsHitId::ClipCard, r: cr, arg: i as i32 });
        }
    }
    dc.PopAxisAlignedClip();
}

// ================= 6. ARQUIVOS (ESTANTE / SHELF)
pub unsafe fn draw_files(
    dc: &ID2D1DeviceContext,
    br: &ID2D1SolidColorBrush,
    vs: &mut VorsState,
    band: RectF,
    page: RectF,
    shelf: &[String],
) {
    let cy = (band.top + band.bottom) * 0.5;
    let hint = if !vs.selected_files.is_empty() {
        format!("{} {}", vs.selected_files.len(), tr("selecionados"))
    } else if shelf.is_empty() {
        tr("Arquivos")
    } else {
        format!("{} {}", shelf.len(), tr("Arquivos"))
    };
    draw_text(dc, br, &hint, 12.0, DWRITE_FONT_WEIGHT_MEDIUM, DWRITE_TEXT_ALIGNMENT_LEADING, rf(band.left + 4.0, band.top, band.right - 104.0, band.bottom), C_TEXT2);

    // Ações na banda direita: Compactar ZIP, Abrir pasta, Limpar
    let clr_r = rf(band.right - 28.0, cy - 14.0, band.right, cy + 14.0);
    draw_icon_btn(dc, br, clr_r, "trash", false, vs.hover_hit == VorsHitId::FileClear, None);
    vs.hits.push(VorsHit { id: VorsHitId::FileClear, r: clr_r, arg: 0 });

    let fld_r = rf(clr_r.left - 34.0, cy - 14.0, clr_r.left - 6.0, cy + 14.0);
    draw_icon_btn(dc, br, fld_r, "folder", false, vs.hover_hit == VorsHitId::FileOpenFolder, None);
    vs.hits.push(VorsHit { id: VorsHitId::FileOpenFolder, r: fld_r, arg: 0 });

    let zip_r = rf(fld_r.left - 34.0, cy - 14.0, fld_r.left - 6.0, cy + 14.0);
    draw_icon_btn(dc, br, zip_r, "wand.and.stars", false, vs.hover_hit == VorsHitId::FileCompress, None);
    vs.hits.push(VorsHit { id: VorsHitId::FileCompress, r: zip_r, arg: 0 });

    if shelf.is_empty() {
        // Zona tracejada de soltura (estilo Vorssaint)
        let dash_props = D2D1_STROKE_STYLE_PROPERTIES {
            dashStyle: D2D1_DASH_STYLE_DASH,
            ..Default::default()
        };
        if let Ok(st) = crate::ui::d2d().CreateStrokeStyle(&dash_props, None) {
            br.SetColor(&col(1.0, 1.0, 1.0, 0.20));
            dc.DrawRoundedRectangle(&rr(rf(page.left + 2.0, page.top + 4.0, page.right - 2.0, page.bottom - 4.0), 18.0, 18.0), br, 1.0, Some(&st));
        }
        draw_empty_state(dc, br, page, "tray.and.arrow.down", &tr("Arraste arquivos para cá"));
        return;
    }

    let gap = 10.0f32;
    let page_w = (page.right - page.left).max(80.0);
    let cols = (((page_w + gap) / (78.0 + gap)).floor() as usize).max(1);
    let tile_w = (page_w - (cols - 1) as f32 * gap) / cols as f32;
    let tile_h = 82.0f32;
    let total_rows = shelf.len().div_ceil(cols);
    let max_fs = (total_rows as f32 * (tile_h + gap) - gap - (page.bottom - page.top)).max(0.0);
    vs.files_scroll = vs.files_scroll.clamp(0.0, max_fs);
    dc.PushAxisAlignedClip(&page, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
    for (i, path) in shelf.iter().enumerate() {
        let c = i % cols;
        let row = i / cols;
        let x = page.left + c as f32 * (tile_w + gap);
        let y = page.top + row as f32 * (tile_h + gap) - vs.files_scroll;
        if y + tile_h < page.top || y > page.bottom {
            continue;
        }
        let r = rf(x, y, x + tile_w, y + tile_h);
        let sel = vs.selected_files.contains(&i);
        let hov = vs.hover_hit == VorsHitId::FileTile && vs.hover_arg == i as i32;
        if sel {
            fill_squircle(dc, br, r, 10.0, with_alpha(C_BLUE, if hov { 0.24 } else { 0.18 }));
            stroke_squircle(dc, br, r, 10.0, 1.8, C_BLUE);
        } else if hov {
            fill_squircle(dc, br, r, 10.0, C_WASH);
        }
        let well = rf(r.left + 7.0, r.top + 6.0, r.right - 7.0, r.top + 50.0);
        fill_squircle(dc, br, well, 8.0, col(1.0, 1.0, 1.0, 0.06));
        let is_dir = std::path::Path::new(path).is_dir();
        draw_icon(
            dc,
            br,
            if is_dir { "folder" } else { "doc.on.doc" },
            box_around((well.left + well.right) * 0.5, (well.top + well.bottom) * 0.5, 22.0, 22.0),
            if is_dir { C_BLUE } else { col(1.0, 1.0, 1.0, 0.85) },
        );
        if sel {
            draw_icon(dc, br, "checkmark.circle.fill", box_around(r.right - 10.0, r.top + 10.0, 12.0, 12.0), C_BLUE);
        }
        let fname = path.rsplit('\\').next().unwrap_or(path);
        let trunc = middle_truncate(fname, tile_w - 8.0, 10.0, DWRITE_FONT_WEIGHT_NORMAL);
        draw_text(dc, br, &trunc, 10.0, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_CENTER, rf(r.left + 3.0, well.bottom + 4.0, r.right - 3.0, r.bottom - 2.0), C_TEXT2);
        if let Some(cr) = super::clip_hit(r, page) {
            vs.hits.push(VorsHit { id: VorsHitId::FileTile, r: cr, arg: i as i32 });
        }
    }
    dc.PopAxisAlignedClip();
}

// ================= 13. DOWNLOADS
pub unsafe fn draw_downloads(
    dc: &ID2D1DeviceContext,
    br: &ID2D1SolidColorBrush,
    vs: &mut VorsState,
    band: RectF,
    page: RectF,
) {
    let cy = (band.top + band.bottom) * 0.5;
    let fld_r = rf(band.left, cy - 14.0, band.left + 112.0, cy + 14.0);
    if vs.hover_hit == VorsHitId::DownOpenFolder {
        fill_squircle(dc, br, fld_r, 9.0, C_WASH);
    }
    draw_icon(dc, br, "folder", box_around(fld_r.left + 12.0, cy, 13.0, 13.0), C_TEXT2);
    draw_text(dc, br, "Downloads", 12.0, DWRITE_FONT_WEIGHT_MEDIUM, DWRITE_TEXT_ALIGNMENT_LEADING, rf(fld_r.left + 24.0, fld_r.top, fld_r.right - 4.0, fld_r.bottom), col(1.0, 1.0, 1.0, 0.88));
    vs.hits.push(VorsHit { id: VorsHitId::DownOpenFolder, r: fld_r, arg: 0 });

    if vs.downloads.is_empty() {
        draw_empty_state(dc, br, page, "arrow.down.circle", &tr("Nenhum download recente"));
        return;
    }

    let card_h = 54.0f32;
    let gap = 8.0f32;
    let items = vs.downloads.clone();
    let max_s = (items.len() as f32 * (card_h + gap) - (page.bottom - page.top)).max(0.0);
    vs.downloads_scroll = vs.downloads_scroll.clamp(0.0, max_s);

    dc.PushAxisAlignedClip(&page, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
    for (i, d) in items.iter().enumerate() {
        let y = page.top + i as f32 * (card_h + gap) - vs.downloads_scroll;
        if y + card_h < page.top || y > page.bottom {
            continue;
        }
        let r = rf(page.left, y, page.right, y + card_h);
        let d_hov = (vs.hover_hit == VorsHitId::DownOpen || vs.hover_hit == VorsHitId::DownReveal || vs.hover_hit == VorsHitId::DownToShelf) && vs.hover_arg == i as i32;
        fill_squircle(dc, br, r, 14.0, if d_hov { C_CTL_SEL } else { col(1.0, 1.0, 1.0, 0.07) });
        let c_y = (r.top + r.bottom) * 0.5;
        let sym = if d.active { "arrow.down.circle" } else { "checkmark.circle.fill" };
        let col_i = if d.active { C_BLUE } else { C_GREEN };
        draw_icon(dc, br, sym, box_around(r.left + 20.0, c_y, 18.0, 18.0), col_i);

        let name = middle_truncate(&d.name, (r.right - r.left - 134.0).max(80.0), 12.0, DWRITE_FONT_WEIGHT_MEDIUM);
        draw_text(dc, br, &name, 12.0, DWRITE_FONT_WEIGHT_MEDIUM, DWRITE_TEXT_ALIGNMENT_LEADING, rf(r.left + 38.0, r.top + 8.0, r.right - 92.0, r.top + 28.0), C_WHITE);
        let sub = if d.active {
            format!("{} · {}", tr("Baixando…"), fmt_bytes(d.size_bytes))
        } else {
            fmt_bytes(d.size_bytes)
        };
        draw_mono(dc, br, &sub, 10.5, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_LEADING, rf(r.left + 38.0, r.top + 28.0, r.right - 92.0, r.bottom - 8.0), C_TEXT2);

        // Ações rápidas à direita: Pasta, Estante
        let sh_r = box_around(r.right - 20.0, c_y, 26.0, 26.0);
        let rv_r = box_around(r.right - 50.0, c_y, 26.0, 26.0);
        draw_icon_btn(dc, br, rv_r, "folder", false, vs.hover_hit == VorsHitId::DownReveal && vs.hover_arg == i as i32, None);
        draw_icon_btn(dc, br, sh_r, "tray.and.arrow.down", false, vs.hover_hit == VorsHitId::DownToShelf && vs.hover_arg == i as i32, None);
        if let Some(cr) = super::clip_hit(rf(r.left, r.top, rv_r.left - 4.0, r.bottom), page) {
            vs.hits.push(VorsHit { id: VorsHitId::DownOpen, r: cr, arg: i as i32 });
        }
        if let Some(cr) = super::clip_hit(rv_r, page) {
            vs.hits.push(VorsHit { id: VorsHitId::DownReveal, r: cr, arg: i as i32 });
        }
        if let Some(cr) = super::clip_hit(sh_r, page) {
            vs.hits.push(VorsHit { id: VorsHitId::DownToShelf, r: cr, arg: i as i32 });
        }
    }
    dc.PopAxisAlignedClip();
}

// ================= 14. BLOCO RÁPIDO (SCRATCHPAD: ATÉ 12 ABAS CIFRADAS COM DPAPI)
pub unsafe fn draw_scratchpad(
    dc: &ID2D1DeviceContext,
    br: &ID2D1SolidColorBrush,
    vs: &mut VorsState,
    band: RectF,
    page: RectF,
    now_ms: f64,
) {
    vs.pad.ensure_loaded();
    let cy = (band.top + band.bottom) * 0.5;

    // Botões à direita da banda: Copiar tudo, Prévia/Editar, Abrir Notas
    let open_r = rf(band.right - 28.0, cy - 14.0, band.right, cy + 14.0);
    draw_icon_btn(dc, br, open_r, "arrow.up.forward.app", false, vs.hover_hit == VorsHitId::PadOpenNotes, None);
    vs.hits.push(VorsHit { id: VorsHitId::PadOpenNotes, r: open_r, arg: 0 });

    let copied = now_ms - vs.pad.copied_at < 1500.0;
    let cpy_r = rf(open_r.left - 32.0, cy - 14.0, open_r.left - 4.0, cy + 14.0);
    draw_icon_btn(dc, br, cpy_r, if copied { "checkmark" } else { "doc.on.doc" }, copied, vs.hover_hit == VorsHitId::PadCopyAll, if copied { Some(C_GREEN) } else { None });
    vs.hits.push(VorsHit { id: VorsHitId::PadCopyAll, r: cpy_r, arg: 0 });

    let prv_r = rf(cpy_r.left - 32.0, cy - 14.0, cpy_r.left - 4.0, cy + 14.0);
    draw_icon_btn(dc, br, prv_r, if vs.pad.preview { "pencil" } else { "eye" }, vs.pad.preview, vs.hover_hit == VorsHitId::PadTogglePreview, None);
    vs.hits.push(VorsHit { id: VorsHitId::PadTogglePreview, r: prv_r, arg: 0 });

    // Cápsulas de abas na banda esquerda (h 22) + botão '+'
    let mut tx = band.left;
    let tabs_limit = prv_r.left - 34.0;
    for i in 0..vs.pad.tabs.len() {
        let title = &vs.pad.tabs[i].title;
        let tw = (measure_text_w(title, 11.0, DWRITE_FONT_WEIGHT_MEDIUM) + 18.0).clamp(44.0, 90.0);
        if tx + tw > tabs_limit {
            break;
        }
        let r = rf(tx, cy - 11.0, tx + tw, cy + 11.0);
        let sel = i == vs.pad.current;
        let tab_hov = vs.hover_hit == VorsHitId::PadTab && vs.hover_arg == i as i32;
        br.SetColor(&col(1.0, 1.0, 1.0, if sel { if tab_hov { 0.20 } else { 0.16 } } else if tab_hov { 0.11 } else { 0.055 }));
        dc.FillRoundedRectangle(&rr(r, 11.0, 11.0), br);
        draw_text(dc, br, title, 11.0, DWRITE_FONT_WEIGHT_MEDIUM, DWRITE_TEXT_ALIGNMENT_CENTER, r, if sel || tab_hov { C_WHITE } else { C_TEXT2 });
        vs.hits.push(VorsHit { id: VorsHitId::PadTab, r, arg: i as i32 });
        tx += tw + 5.0;
    }
    if vs.pad.tabs.len() < 12 && tx + 22.0 <= prv_r.left - 6.0 {
        let plus_r = rf(tx, cy - 11.0, tx + 22.0, cy + 11.0);
        draw_icon_btn(dc, br, plus_r, "plus", false, vs.hover_hit == VorsHitId::PadAddTab, None);
        vs.hits.push(VorsHit { id: VorsHitId::PadAddTab, r: plus_r, arg: 0 });
    }

    // Corpo do editor / prévia Markdown
    fill_squircle(dc, br, page, 12.0, C_CTL);
    if vs.pad.editing {
        stroke_squircle(dc, br, page, 12.0, 1.0, col(1.0, 1.0, 1.0, 0.28));
    }
    let inner = rf(page.left + 12.0, page.top + 10.0, page.right - 12.0, page.bottom - 10.0);
    let body = vs.pad.active_tab().body.clone();
    if body.is_empty() && !vs.pad.editing {
        draw_text_wrap(dc, br, &tr("Escreva suas notas rápidas…"), 13.0, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_LEADING, inner, C_TEXT3);
    } else if vs.pad.preview {
        // Prévia leve estilo Markdown (títulos # e checklists - [ ] / - [x])
        let mut y = inner.top - vs.pad.scroll;
        dc.PushAxisAlignedClip(&inner, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
        for line in body.lines() {
            let trimmed = line.trim_start();
            if let Some(h) = trimmed.strip_prefix("# ") {
                draw_text(dc, br, h, 15.0, DWRITE_FONT_WEIGHT_BOLD, DWRITE_TEXT_ALIGNMENT_LEADING, rf(inner.left, y, inner.right, y + 22.0), C_WHITE);
                y += 24.0;
            } else if let Some(t) = trimmed.strip_prefix("- [x] ").or_else(|| trimmed.strip_prefix("- [X] ")) {
                draw_icon(dc, br, "checkmark.circle.fill", box_around(inner.left + 7.0, y + 9.0, 12.0, 12.0), C_GREEN);
                draw_text(dc, br, t, 12.5, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_LEADING, rf(inner.left + 20.0, y, inner.right, y + 18.0), C_TEXT2);
                y += 20.0;
            } else if let Some(t) = trimmed.strip_prefix("- [ ] ") {
                draw_icon(dc, br, "circle.circle", box_around(inner.left + 7.0, y + 9.0, 12.0, 12.0), C_TEXT2);
                draw_text(dc, br, t, 12.5, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_LEADING, rf(inner.left + 20.0, y, inner.right, y + 18.0), C_WHITE);
                y += 20.0;
            } else {
                draw_text(dc, br, line, 12.5, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_LEADING, rf(inner.left, y, inner.right, y + 18.0), col(1.0, 1.0, 1.0, 0.88));
                y += 19.0;
            }
        }
        dc.PopAxisAlignedClip();
    } else {
        let mut shown = body;
        if vs.pad.editing && ((now_ms / 520.0) as u64 % 2 == 0) {
            shown.push('|');
        }
        draw_text_wrap(dc, br, &shown, 13.0, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_LEADING, inner, C_WHITE);
    }
    vs.hits.push(VorsHit { id: VorsHitId::PadEditor, r: page, arg: 0 });
}
