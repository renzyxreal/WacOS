//! Renderização Direct2D do modo Vorssaint:
//! - Silhueta pura `#000` (Cápsula ou Notch cúbico κ), contorno claro opcional, vidro opcional
//! - 5 círculos rápidos flutuantes (44 pt) ao redor da ilha aberta
//! - Banda superior (`NotchBand`, 36 pt) sem título de página, com botão de seções/voltar, pin e controles da página
//! - Galeria de Seções (grade 4/5 colunas, squircles r16, acentos rosa/vermelho/laranja, checkmark, paginação por pontos e busca desdobrável)
//! - Despacho para os 16 módulos em `pages::draw_module`.
use comum::windows::Win32::Graphics::Direct2D::*;
use comum::windows::Win32::Graphics::DirectWrite::*;
use comum::vorssaint::CircleAction;
use comum::{col, ell, mat, pt, rf, rr, tr, Cor, RectF};

use crate::anim;
use super::activities;
use super::components::*;
use super::config::{Silhueta, TamanhoAberto};
use super::layout::*;
use super::model::*;
use super::pages;

#[inline]
fn ease_out_cubic(t: f32) -> f32 {
    let u = 1.0 - t.clamp(0.0, 1.0);
    1.0 - u * u * u
}

#[inline]
fn ease_out_quart(t: f32) -> f32 {
    let u = 1.0 - t.clamp(0.0, 1.0);
    let u2 = u * u;
    1.0 - u2 * u2
}

/// Retângulo atual da superfície animada centrado em `wmax`.
pub fn surface_rect(vs: &VorsState, wmax_pt: f32) -> RectF {
    let w = vs.spr_w.x.max(20.0);
    let h = vs.spr_h.x.max(12.0);
    let x = ((wmax_pt - w) * 0.5).max(0.0);
    rf(x, 0.0, x + w, h)
}

pub unsafe fn paint_vorssaint(
    dc: &ID2D1DeviceContext,
    vs: &mut VorsState,
    wmax_pt: f32,
    bar_pt: f32,
    now_ms: f64,
    media_title: &str,
    media_artist: &str,
    media_has: bool,
    media_playing: bool,
    media_shuffle: bool,
    media_pos: f64,
    media_len: f64,
    media_tint: Cor,
    media_art: Option<&ID2D1Bitmap>,
    priv_bits: i32,
    clips: &[String],
    shelf: &[String],
    cpu_now: f32,
    mem_now: f32,
    net_down: f64,
    net_up: f64,
    cpu_hist: &[f32],
    mem_hist: &[f32],
    net_hist: &[f32],
    foto_glass: bool,
) {
    let Ok(br) = dc.CreateSolidColorBrush(&C_BG, None) else { return };
    vs.hits.clear();

    let surf = surface_rect(vs, wmax_pt);
    let alpha = vs.spr_a.x.clamp(0.0, 1.0);
    if alpha <= 0.01 {
        return;
    }

    // 1. Círculos rápidos flutuantes (ações e visibilidade personalizadas por slot + easing tátil)
    let circles_p = vs.spr_circles.x.clamp(0.0, 1.0);
    if vs.cfg.custom.any_circle_visible(vs.cfg.circulos) && circles_p > 0.02 && vs.open {
        let specs = quick_circles(surf, &vs.cfg, bar_pt, vs.showing_sections, circles_p);
        let ka_on = vs.foto_keep_awake.as_ref().map(|k| k.ativo).unwrap_or_else(crate::manter_acordado::ativo);
        for c in specs {
            let cx = (c.rect.left + c.rect.right) * 0.5;
            let cy = (c.rect.top + c.rect.bottom) * 0.5;
            let cp = if vs.foto_mode.is_some() {
                circles_p
            } else {
                ease_out_cubic(((circles_p * 1.18) - c.id as f32 * 0.04).clamp(0.0, 1.0))
            };
            let hovered = vs.hover_hit == VorsHitId::QuickCircle && vs.hover_arg == c.id;
            let hv = if vs.foto_mode.is_some() {
                if hovered { 1.0 } else { 0.0 }
            } else {
                vs.circle_hover.get(c.id as usize).copied().unwrap_or(0.0)
            };
            let scale_hov = 1.0 + 0.065 * ease_out_cubic(hv);
            let rad = CIRCLE_D * 0.5 * (0.45 + 0.55 * cp) * scale_hov;
            let selected = match c.action {
                CircleAction::Sections => vs.showing_sections,
                CircleAction::Pin => vs.pinned,
                CircleAction::KeepAwake => ka_on,
                CircleAction::MicMute => vs.audio.mudo_mic,
                CircleAction::Timer => (!vs.showing_sections && vs.active_module == VorsModule::Timer) || vs.timer.active(),
                other => other
                    .module_index()
                    .and_then(VorsModule::from_index)
                    .is_some_and(|m| !vs.showing_sections && vs.active_module == m),
            };
            br.SetColor(&fade(C_BG, alpha * cp));
            dc.FillEllipse(&ell(pt(cx, cy), rad, rad), &br);
            if hv > 0.005 {
                // Multiplica o alfa (fade) em vez de substituir — evita o círculo ficar branco opaco no hover!
                br.SetColor(&fade(col(1.0, 1.0, 1.0, 0.14 * hv), alpha * cp));
                dc.FillEllipse(&ell(pt(cx, cy), rad, rad), &br);
            }
            let stroke_a = if selected || vs.cfg.alto_contraste {
                0.60
            } else {
                0.16 + 0.20 * hv
            };
            br.SetColor(&col(1.0, 1.0, 1.0, stroke_a * alpha * cp));
            dc.DrawEllipse(&ell(pt(cx, cy), rad - 0.5, rad - 0.5), &br, 0.85, None);
            let sym = match c.action {
                CircleAction::Pin if vs.pinned => "pin.fill",
                CircleAction::MicMute if vs.audio.mudo_mic => "mic.slash.fill",
                _ => c.symbol,
            };
            let ic_tint = match c.action {
                CircleAction::Timer if vs.timer.active() => C_ORANGE,
                CircleAction::Music if media_playing => C_PINK,
                CircleAction::Calendar => C_RED,
                CircleAction::Agents => C_AG_ANTIGRAVITY,
                CircleAction::Watch => C_PURPLE,
                CircleAction::KeepAwake if ka_on => C_YELLOW,
                CircleAction::MicMute if vs.audio.mudo_mic => C_RED,
                _ => C_WHITE,
            };
            let ic_sz = 17.0 * (0.45 + 0.55 * cp) * (1.0 + 0.045 * hv);
            draw_icon(
                dc,
                &br,
                sym,
                box_around(cx, cy, ic_sz, ic_sz),
                fade(ic_tint, alpha * cp),
            );
            if circles_p > 0.70 {
                vs.hits.push(VorsHit { id: VorsHitId::QuickCircle, r: c.rect, arg: c.id });
            }
        }
    }

    // 2. Corpo principal mascarado pela silhueta exata (Cápsula ou Notch cúbico κ com proporções personalizadas)
    let Some(geo) = build_silhouette(surf, &vs.cfg, vs.open, bar_pt, false) else { return };
    let lp = D2D1_LAYER_PARAMETERS1 {
        contentBounds: surf,
        geometricMask: std::mem::ManuallyDrop::new(Some(geo)),
        maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
        maskTransform: mat::ident(),
        opacity: alpha,
        opacityBrush: std::mem::ManuallyDrop::new(None),
        layerOptions: D2D1_LAYER_OPTIONS1_NONE,
    };
    dc.PushLayer(&lp, None);

    // Fundo puro #000 (ou vidro desfocado opcional quando ilha_vidro=1 e aberta)
    if (vs.cfg.vidro || foto_glass) && vs.open {
        if vs.foto_mode.is_some() {
            crate::backdrop::foto_vidro(dc, surf, 0.0, col(0.06, 0.06, 0.08, 0.68));
        } else {
            br.SetColor(&col(0.04, 0.04, 0.05, 0.90));
            dc.FillRectangle(&surf, &br);
        }
    } else {
        br.SetColor(&C_BG);
        dc.FillRectangle(&surf, &br);
    }

    if vs.open {
        // Animação de revelação da página ao abrir / trocar (curva e velocidade configuráveis, respeita Reduzir Movimento)
        let mut prev_xf = Default::default();
        dc.GetTransform(&mut prev_xf);
        let reduce = anim::reduce_motion();
        let easing = vs.cfg.custom.easing;
        let speed_pct = vs.cfg.custom.anim_speed_pct;
        let open_dur = easing.open_reveal_ms(speed_pct, reduce);
        let page_dur = easing.page_glide_ms(speed_pct, reduce);
        let dt_open = if open_dur > 0.0 { ((now_ms - vs.open_at) / open_dur).clamp(0.0, 1.0) as f32 } else { 1.0 };
        let dt_page = if page_dur > 0.0 { ((now_ms - vs.page_at) / page_dur).clamp(0.0, 1.0) as f32 } else { 1.0 };
        let animating_open = vs.foto_mode.is_none() && !reduce && dt_open < 1.0;
        let animating_page = vs.foto_mode.is_none() && !reduce && !animating_open && dt_page < 1.0;
        let mut pushed_fade = false;
        if animating_open {
            let ease = easing.curve(dt_open);
            let sc = 0.90 + 0.10 * ease;
            let dy = -6.0 * (1.0 - ease);
            let cx = (surf.left + surf.right) * 0.5;
            let xf = mat::mul(&mat::scale(sc, sc, cx, surf.top), &mat::trans(0.0, dy));
            dc.SetTransform(&mat::mul(&xf, &prev_xf));
            let fade_a = ease_out_cubic((dt_open * 2.2).clamp(0.0, 1.0));
            if fade_a < 0.995 {
                let flp = D2D1_LAYER_PARAMETERS1 {
                    contentBounds: surf,
                    geometricMask: std::mem::ManuallyDrop::new(None),
                    maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                    maskTransform: mat::ident(),
                    opacity: fade_a,
                    opacityBrush: std::mem::ManuallyDrop::new(None),
                    layerOptions: D2D1_LAYER_OPTIONS1_NONE,
                };
                dc.PushLayer(&flp, None);
                pushed_fade = true;
            }
        } else if animating_page {
            let ease = easing.curve(dt_page);
            let sc = 0.975 + 0.025 * ease;
            let dy = 7.0 * (1.0 - ease);
            let cx = (surf.left + surf.right) * 0.5;
            let cy = (surf.top + surf.bottom) * 0.5;
            let xf = mat::mul(&mat::scale(sc, sc, cx, cy), &mat::trans(0.0, dy));
            dc.SetTransform(&mat::mul(&xf, &prev_xf));
            let fade_a = 0.25 + 0.75 * ease;
            let flp = D2D1_LAYER_PARAMETERS1 {
                contentBounds: surf,
                geometricMask: std::mem::ManuallyDrop::new(None),
                maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                maskTransform: mat::ident(),
                opacity: fade_a,
                opacityBrush: std::mem::ManuallyDrop::new(None),
                layerOptions: D2D1_LAYER_OPTIONS1_NONE,
            };
            dc.PushLayer(&flp, None);
            pushed_fade = true;
        }

        draw_open(
            dc,
            &br,
            vs,
            surf,
            now_ms,
            media_title,
            media_artist,
            media_has,
            media_playing,
            media_shuffle,
            media_pos,
            media_len,
            media_tint,
            media_art,
            clips,
            shelf,
            cpu_now,
            mem_now,
            net_down,
            net_up,
            cpu_hist,
            mem_hist,
            net_hist,
        );

        if pushed_fade {
            dc.PopLayer();
        }
        dc.SetTransform(&prev_xf);
    } else {
        activities::draw_closed(
            dc,
            &br,
            vs,
            surf,
            bar_pt,
            now_ms,
            media_title,
            media_artist,
            media_has,
            media_playing,
            media_tint,
            media_art,
            priv_bits,
        );
    }

    // Contorno claro opcional (2 pt recortado por dentro -> 1 pt visível)
    if vs.cfg.contorno || vs.cfg.alto_contraste {
        let open_top = vs.cfg.silhueta == Silhueta::Notch;
        if let Some(og) = build_silhouette(surf, &vs.cfg, vs.open, bar_pt, open_top) {
            br.SetColor(&col(1.0, 1.0, 1.0, if vs.cfg.alto_contraste { 0.72 } else { 0.42 }));
            dc.DrawGeometry(&og, &br, 2.0, None);
        }
    }

    dc.PopLayer();
    let _ = std::mem::ManuallyDrop::into_inner(lp.geometricMask);
}

/// Desenha a ilha aberta: banda superior (`NotchBand`), galeria de seções ou página ativa.
unsafe fn draw_open(
    dc: &ID2D1DeviceContext,
    br: &ID2D1SolidColorBrush,
    vs: &mut VorsState,
    surf: RectF,
    now_ms: f64,
    media_title: &str,
    media_artist: &str,
    media_has: bool,
    media_playing: bool,
    media_shuffle: bool,
    media_pos: f64,
    media_len: f64,
    media_tint: Cor,
    media_art: Option<&ID2D1Bitmap>,
    clips: &[String],
    shelf: &[String],
    cpu_now: f32,
    mem_now: f32,
    net_down: f64,
    net_up: f64,
    cpu_hist: &[f32],
    mem_hist: &[f32],
    net_hist: &[f32],
) {
    let has_band = vs.showing_sections || vs.active_module.has_top_band() || vs.sys_detail.is_some();
    let band = band_rect(surf, &vs.cfg);
    let page = page_rect(surf, &vs.cfg, has_band);

    // Reserva espaço na banda para o botão Voltar/Seções à esquerda e Pin à direita
    let mut band_left = band.left;
    let mut band_right = band.right;
    let has_sections_circle = vs.cfg.custom.has_sections_circle(vs.cfg.circulos);

    if has_band {
        let show_leading = vs.showing_sections || vs.sys_detail.is_some() || !has_sections_circle;
        if show_leading {
            let btn_r = rf(band.left, band.top + 4.0, band.left + 28.0, band.top + 32.0);
            let sym = if vs.showing_sections || vs.sys_detail.is_some() {
                "chevron.left"
            } else {
                "square.grid.2x2"
            };
            let hit_id = if vs.sys_detail.is_some() && !vs.showing_sections {
                VorsHitId::SysBack
            } else {
                VorsHitId::BackOrSections
            };
            draw_icon_btn(dc, br, btn_r, sym, false, vs.hover_hit == hit_id, None);
            vs.hits.push(VorsHit { id: hit_id, r: btn_r, arg: 0 });
            band_left = btn_r.right + 6.0;
        }
        if vs.pinned {
            let pin_r = rf(band.right - 28.0, band.top + 4.0, band.right, band.top + 32.0);
            draw_icon_btn(dc, br, pin_r, "pin.fill", true, vs.hover_hit == VorsHitId::PinButton, Some(C_WHITE));
            vs.hits.push(VorsHit { id: VorsHitId::PinButton, r: pin_r, arg: 0 });
            band_right = pin_r.left - 6.0;
        }
    }

    let band_inner = rf(band_left, band.top, band_right.max(band_left), band.bottom);

    if vs.showing_sections {
        draw_sections_band(dc, br, vs, band_inner);
        draw_sections_gallery(dc, br, vs, page);
    } else {
        pages::draw_module(
            dc,
            br,
            vs,
            band_inner,
            page,
            now_ms,
            media_title,
            media_artist,
            media_has,
            media_playing,
            media_shuffle,
            media_pos,
            media_len,
            media_tint,
            media_art,
            clips,
            shelf,
            cpu_now,
            mem_now,
            net_down,
            net_up,
            cpu_hist,
            mem_hist,
            net_hist,
        );
    }

    // Sobreposição de leitura de volume/brilho enquanto aberta (dentro de `band_inner` e bloqueando cliques abaixo)
    if let Some(n) = &vs.notice {
        if n.kind.is_level() && (now_ms < n.expires_at || vs.foto_mode.is_some()) && (vs.showing_sections || vs.active_module != VorsModule::Controls) {
            let right_edge = band_inner.right;
            let lvl_r = rf((right_edge - 170.0).max(band_inner.left), band.top + 4.0, right_edge, band.top + 32.0);
            br.SetColor(&C_BG);
            dc.FillRoundedRectangle(&rr(lvl_r, 14.0, 14.0), br);
            br.SetColor(&C_HAIR);
            dc.DrawRoundedRectangle(&rr(lvl_r, 14.0, 14.0), br, 0.8, None);
            let cy = (lvl_r.top + lvl_r.bottom) * 0.5;
            let val = n.level.unwrap_or(0.0).clamp(0.0, 1.0);
            draw_icon(dc, br, n.symbol, box_around(lvl_r.left + 14.0, cy, 13.0, 13.0), if n.muted { C_RED } else { C_WHITE });
            draw_meter(dc, br, rf(lvl_r.left + 26.0, cy - 2.5, lvl_r.right - 40.0, cy + 2.5), if n.muted { 0.0 } else { val }, C_WHITE);
            draw_mono(dc, br, &format!("{}%", (val * 100.0).round() as i32), 11.0, DWRITE_FONT_WEIGHT_MEDIUM, DWRITE_TEXT_ALIGNMENT_TRAILING, rf(lvl_r.right - 38.0, lvl_r.top, lvl_r.right - 8.0, lvl_r.bottom), C_WHITE);
            vs.hits.push(VorsHit { id: VorsHitId::NoticeBody, r: lvl_r, arg: 0 });
        }
    }

    // Sem banda no Sistema (quando nenhum círculo rápido abre Seções), garante saída para Seções no canto superior direito
    if !vs.showing_sections && vs.active_module == VorsModule::System && vs.sys_detail.is_none() && !has_sections_circle {
        let sr = rf(page.right - 26.0, page.top - 10.0, page.right, page.top + 16.0);
        draw_icon_btn(dc, br, sr, "square.grid.2x2", false, vs.hover_hit == VorsHitId::BackOrSections, None);
        vs.hits.push(VorsHit { id: VorsHitId::BackOrSections, r: sr, arg: 0 });
    }
}

/// Busca desdobrável na banda superior da Galeria de Seções (com easing suave na abertura).
unsafe fn draw_sections_band(dc: &ID2D1DeviceContext, br: &ID2D1SolidColorBrush, vs: &mut VorsState, band: RectF) {
    let expanded = vs.section_search_focused || !vs.section_query.is_empty() || vs.hover_hit == VorsHitId::GallerySearch || vs.hover_hit == VorsHitId::GallerySearchClear;
    let exp_p = if vs.foto_mode.is_some() {
        if expanded { 1.0 } else { 0.0 }
    } else {
        ease_out_cubic(vs.spr_search)
    };
    let target_w = (band.right - band.left).min(176.0);
    let w_field = 28.0 + (target_w - 28.0) * exp_p;
    let sr = rf(band.left, band.top + 4.0, band.left + w_field, band.top + 32.0);
    if exp_p > 0.02 {
        fill_squircle(dc, br, sr, 9.0, col(1.0, 1.0, 1.0, 0.07 * exp_p));
    }
    let cy = (sr.top + sr.bottom) * 0.5;
    draw_icon(dc, br, "magnifyingglass", box_around(sr.left + 13.0, cy, 12.5, 12.5), if expanded { C_WHITE } else { C_ICON_DIM });
    // Registra o pai (GallerySearch) ANTES do filho (GallerySearchClear) para o botão X receber o clique!
    vs.hits.push(VorsHit { id: VorsHitId::GallerySearch, r: sr, arg: 0 });
    if exp_p > 0.35 {
        let clear_room = if vs.section_query.is_empty() { 8.0 } else { 24.0 };
        let txt_r = rf(sr.left + 26.0, sr.top, sr.right - clear_room, sr.bottom);
        let txt_a = ((exp_p - 0.35) / 0.65).clamp(0.0, 1.0);
        if vs.section_query.is_empty() {
            draw_text(dc, br, &tr("Buscar seções"), 11.5, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_LEADING, txt_r, fade(C_TEXT3, txt_a));
        } else {
            draw_text(dc, br, &vs.section_query, 11.5, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_LEADING, txt_r, fade(C_WHITE, txt_a));
            let clr_r = rf(sr.right - 22.0, sr.top + 4.0, sr.right - 2.0, sr.bottom - 4.0);
            draw_icon(dc, br, "xmark.circle.fill", box_around((clr_r.left + clr_r.right) * 0.5, cy, 12.0, 12.0), fade(if vs.hover_hit == VorsHitId::GallerySearchClear { C_WHITE } else { C_TEXT2 }, txt_a));
            vs.hits.push(VorsHit { id: VorsHitId::GallerySearchClear, r: clr_r, arg: 0 });
        }
    }
}

/// Galeria de Seções (grade 4 colunas em Compacto 480 / 5 colunas em Espaçoso 560,
/// cards 92x86 r16 contínuos, acento rosa/vermelho/laranja, atalho Ctrl+Alt+X, checkmark e pontos de paginação).
unsafe fn draw_sections_gallery(dc: &ID2D1DeviceContext, br: &ID2D1SolidColorBrush, vs: &mut VorsState, area: RectF) {
    let sections = vs.filtered_sections();
    if sections.is_empty() {
        draw_empty_state(dc, br, area, "magnifyingglass", &tr("Sem resultados"));
        return;
    }

    let indicator_w = 16.0f32;
    let grid_w = (area.right - area.left - indicator_w).max(200.0);
    let cols = if vs.cfg.tamanho == TamanhoAberto::Compacto { 4usize } else { (((grid_w + GALLERY_GAP) / 100.0).floor() as usize).clamp(4, 5) };
    let gap = GALLERY_GAP;
    let tile_w = (grid_w - (cols - 1) as f32 * gap) / cols as f32;
    let tile_h = GALLERY_TILE_H;

    // Usa a altura alvo estabilizada para evitar que os pontos de paginação pisquem 4->3->2 durante a mola
    let (tw_s, th_s) = open_target_size(vs);
    let settled_page = page_rect(rf(0.0, 0.0, tw_s, th_s), &vs.cfg, true);
    let total_rows = sections.len().div_ceil(cols);
    let visible_rows = (((settled_page.bottom - settled_page.top + gap + 0.5) / (tile_h + gap)).floor() as usize).clamp(1, GALLERY_ROWS);
    vs.gallery_cols = cols;
    vs.gallery_visible_rows = visible_rows;
    let positions = total_rows.saturating_sub(visible_rows) + 1;
    let first_row = vs.section_row.min(positions.saturating_sub(1));
    vs.section_row = first_row;

    for row in first_row..(first_row + visible_rows).min(total_rows) {
        let vr = row - first_row;
        let y = area.top + vr as f32 * (tile_h + gap);
        for c in 0..cols {
            let idx = row * cols + c;
            let Some(&module) = sections.get(idx) else { continue };
            let x = area.left + c as f32 * (tile_w + gap);
            let r = rf(x, y, x + tile_w, y + tile_h);
            let hovered = vs.hover_hit == VorsHitId::GalleryTile && vs.hover_arg == module as i32;
            let hv = if hovered {
                if vs.foto_mode.is_some() { 1.0 } else { ease_out_cubic(vs.hover_tile_ease) }
            } else {
                0.0
            };
            let highlighted = vs.keyboard_focus && vs.highlighted_section == module;
            let current = vs.active_module == module;
            let hit_r = r;
            let r = rf(r.left, r.top - 1.5 * hv, r.right, r.bottom - 1.5 * hv);

            let fill = if highlighted {
                C_TILE_HI
            } else if hv > 0.01 {
                col(1.0, 1.0, 1.0, 0.055 + 0.045 * hv)
            } else {
                C_TILE
            };
            let stroke = if highlighted {
                C_TILE_STROKE_HI
            } else if vs.cfg.alto_contraste {
                col(1.0, 1.0, 1.0, 0.40)
            } else if hv > 0.01 {
                col(1.0, 1.0, 1.0, 0.08 + 0.14 * hv)
            } else {
                C_TILE_STROKE
            };
            fill_squircle(dc, br, r, 16.0, fill);
            stroke_squircle(dc, br, rf(r.left + 0.5, r.top + 0.5, r.right - 0.5, r.bottom - 0.5), 16.0, 1.0, stroke);

            // Checkmark no canto superior direito do módulo atual
            if current {
                draw_icon(dc, br, "checkmark.circle.fill", box_around(r.right - 12.0, r.top + 12.0, 10.5, 10.5), col(1.0, 1.0, 1.0, 0.72));
            }

            let cx = (r.left + r.right) * 0.5;
            draw_icon(dc, br, module.symbol(), box_around(cx, r.top + 24.0, 22.0, 22.0), module.tile_tint());
            draw_text(
                dc,
                br,
                &module.title(),
                11.0,
                DWRITE_FONT_WEIGHT_MEDIUM,
                DWRITE_TEXT_ALIGNMENT_CENTER,
                rf(r.left + 5.0, r.top + 42.0, r.right - 5.0, r.top + 61.0),
                C_WHITE,
            );
            let key_lbl = format!("Ctrl+Alt+{}", module.shortcut_letter());
            draw_text(
                dc,
                br,
                &key_lbl,
                9.5,
                DWRITE_FONT_WEIGHT_MEDIUM,
                DWRITE_TEXT_ALIGNMENT_CENTER,
                rf(r.left + 4.0, r.top + 63.0, r.right - 4.0, r.bottom - 6.0),
                col(1.0, 1.0, 1.0, 0.55),
            );
            vs.hits.push(VorsHit { id: VorsHitId::GalleryTile, r: hit_r, arg: module as i32 });
        }
    }

    // Pontos de paginação à direita (somente quando há mais de 1 posição)
    if positions > 1 {
        let dot_x = area.right - 6.0;
        let total_dh = positions as f32 * 6.0 + (positions - 1) as f32 * 5.0;
        let start_y = (area.top + area.bottom - total_dh) * 0.5 + 3.0;
        for pos in 0..positions {
            let cy = start_y + pos as f32 * 11.0;
            let cur = pos == first_row;
            let a = if cur { 0.9 } else if vs.cfg.alto_contraste { 0.5 } else { 0.28 };
            br.SetColor(&col(1.0, 1.0, 1.0, a));
            dc.FillEllipse(&ell(pt(dot_x, cy), 3.0, 3.0), br);
            vs.hits.push(VorsHit { id: VorsHitId::GalleryDot, r: box_around(dot_x, cy, 12.0, 12.0), arg: pos as i32 });
        }
    }
}
