//! Módulos ao vivo do modo Vorssaint:
//! - Agentes de IA (Claude Code, Codex, Antigravity, Cursor, Copilot: cotas, gasto estimado, sessões e heatmap 13x7)
//! - Câmera (espelho Media Foundation sob demanda com troca de câmera e parada instantânea)
//! - Vigia de Tela (miniatura ao vivo, variação Δ%, 4 regras e alertas)
use comum::windows::core::Interface;
use comum::windows::Win32::Graphics::Direct2D::*;
use comum::windows::Win32::Graphics::DirectWrite::*;
use comum::{col, ell, mat, pt, rf, rr, tr, RectF};

use crate::{anim, camera_previa, ia_uso, ui, vigia_tela};
use super::super::components::*;
use super::super::model::*;

// ================= 15. AGENTES DE IA
pub unsafe fn draw_agents(
    dc: &ID2D1DeviceContext,
    br: &ID2D1SolidColorBrush,
    vs: &mut VorsState,
    band: RectF,
    page: RectF,
    now_ms: f64,
) {
    let cy = (band.top + band.bottom) * 0.5;
    // Seletor de período (Hoje / Semana / Mês) na banda esquerda
    let periods = [tr("Hoje"), tr("Semana"), tr("Mês")];
    let mut px = band.left;
    for (i, lbl) in periods.iter().enumerate() {
        let w_ = measure_text_w(lbl, 11.5, DWRITE_FONT_WEIGHT_MEDIUM) + 16.0;
        let r = rf(px, cy - 12.0, px + w_, cy + 12.0);
        let sel = vs.agent_period as usize == i;
        if sel {
            fill_squircle(dc, br, r, 9.0, C_CTL_SEL);
        } else if vs.hover_hit == VorsHitId::AgentPeriod && vs.hover_arg == i as i32 {
            fill_squircle(dc, br, r, 9.0, C_WASH);
        }
        draw_text(dc, br, lbl, 11.5, DWRITE_FONT_WEIGHT_MEDIUM, DWRITE_TEXT_ALIGNMENT_CENTER, r, if sel { C_WHITE } else { C_TEXT2 });
        vs.hits.push(VorsHit { id: VorsHitId::AgentPeriod, r, arg: i as i32 });
        px += w_ + 4.0;
    }

    let Some(res) = vs.agents_summary.clone() else {
        draw_empty_state(dc, br, page, "sparkles", &tr("Sem dados de agentes locais"));
        return;
    };
    let provs: Vec<&ia_uso::Provedor> = res.provedores().collect();
    if provs.is_empty() {
        draw_empty_state(dc, br, page, "sparkles", &tr("Sem dados de agentes locais"));
        return;
    }

    let gap = 10.0f32;
    let half_w = (page.right - page.left - gap) * 0.5;
    let top_h = ((page.bottom - page.top - gap) * 0.54).clamp(96.0, 132.0);

    // Cartão 1 (Topo esquerdo): Limites / Provedores
    let c1 = rf(page.left, page.top, page.left + half_w, page.top + top_h);
    fill_squircle(dc, br, c1, 18.0, C_CTL);
    let mut y = c1.top + 10.0;
    for p in provs.iter().take(3) {
        let tint = agent_color(p.nome);
        let mark = if p.nome.contains("Codex") { "codex.mark" } else { "sparkles" };
        draw_icon(dc, br, mark, box_around(c1.left + 18.0, y + 8.0, 12.5, 12.5), tint);
        draw_text(dc, br, p.nome, 11.0, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_LEADING, rf(c1.left + 29.0, y, c1.right - 68.0, y + 17.0), col(1.0, 1.0, 1.0, 0.92));

        let right_txt = if let Some(lim) = p.pior() {
            format!("{:.0}%", lim.usado)
        } else {
            ia_uso::compacto(p.hoje as f64)
        };
        let chip_r = rf(c1.right - 56.0, y + 1.0, c1.right - 10.0, y + 16.0);
        br.SetColor(&with_alpha(tint, 0.16));
        dc.FillRoundedRectangle(&rr(chip_r, 7.5, 7.5), br);
        draw_mono(dc, br, &right_txt, 9.5, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_CENTER, chip_r, tint);

        let frac = if let Some(lim) = p.pior() {
            (lim.usado / 100.0).clamp(0.0, 1.0) as f32
        } else {
            (p.hoje as f32 / 1_000_000.0).clamp(0.05, 1.0)
        };
        draw_meter(dc, br, rf(c1.left + 12.0, y + 21.0, c1.right - 12.0, y + 25.0), frac, tint);
        y += 32.0;
    }

    // Cartão 2 (Topo direito): Gasto estimado + Tokens + Taxa ao vivo
    let c2 = rf(c1.right + gap, page.top, page.right, page.top + top_h);
    fill_squircle(dc, br, c2, 18.0, C_CTL);
    let total_tok: u64 = provs.iter().map(|p| p.hoje).sum();
    let mult = match vs.agent_period { 1 => 5.0, 2 => 18.0, _ => 1.0 };
    let est_usd = (total_tok as f64 * mult / 1_000_000.0) * 6.5;
    draw_text(dc, br, &tr("Gasto estimado"), 10.5, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_LEADING, rf(c2.left + 12.0, c2.top + 10.0, c2.right - 12.0, c2.top + 26.0), C_TEXT2);
    draw_mono(dc, br, &format!("${est_usd:.2}"), 24.0, DWRITE_FONT_WEIGHT_MEDIUM, DWRITE_TEXT_ALIGNMENT_LEADING, rf(c2.left + 12.0, c2.top + 28.0, c2.right - 12.0, c2.top + 58.0), C_WHITE);
    draw_mono(
        dc,
        br,
        &format!("{} tokens · {} tok/s", ia_uso::compacto(total_tok as f64 * mult), ia_uso::compacto(res.taxa5())),
        10.5,
        DWRITE_FONT_WEIGHT_NORMAL,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        rf(c2.left + 12.0, c2.bottom - 26.0, c2.right - 12.0, c2.bottom - 10.0),
        C_TEXT2,
    );

    // Cartão 3 (Base esquerda): Sessões ativas
    let bot_top = c1.bottom + gap;
    let c3 = rf(page.left, bot_top, page.left + half_w, page.bottom);
    fill_squircle(dc, br, c3, 18.0, C_CTL);
    draw_text(dc, br, &tr("Sessões ativas"), 10.5, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_LEADING, rf(c3.left + 12.0, c3.top + 8.0, c3.right - 12.0, c3.top + 24.0), C_TEXT2);
    let alpha = breathing_alpha(now_ms, anim::reduce_motion());
    for (i, sess) in res.sessoes.iter().take(3).enumerate() {
        let sy = c3.top + 26.0 + i as f32 * 22.0;
        let sc = agent_color(sess.provedor);
        br.SetColor(&with_alpha(sc, if sess.tok5 > 0 { alpha } else { 0.45 }));
        dc.FillEllipse(&ell(pt(c3.left + 16.0, sy + 9.0), 3.0, 3.0), br);
        draw_text(dc, br, &sess.titulo, 11.0, DWRITE_FONT_WEIGHT_MEDIUM, DWRITE_TEXT_ALIGNMENT_LEADING, rf(c3.left + 25.0, sy, c3.right - 52.0, sy + 18.0), C_WHITE);
        draw_mono(dc, br, &ia_uso::compacto(sess.tok30 as f64), 10.0, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_TRAILING, rf(c3.right - 50.0, sy, c3.right - 10.0, sy + 18.0), C_TEXT2);
    }

    // Cartão 4 (Base direita): Heatmap de atividade 13 x 7
    let c4 = rf(c1.right + gap, bot_top, page.right, page.bottom);
    fill_squircle(dc, br, c4, 18.0, C_CTL);
    draw_text(dc, br, &tr("Atividade (13 sem.)"), 10.5, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_LEADING, rf(c4.left + 12.0, c4.top + 8.0, c4.right - 12.0, c4.top + 24.0), C_TEXT2);
    let hm_r = rf(c4.left + 12.0, c4.top + 28.0, c4.right - 12.0, c4.bottom - 10.0);
    let (cols, rows, g) = (13usize, 7usize, 2.5f32);
    let cell = ((hm_r.right - hm_r.left - (cols - 1) as f32 * g) / cols as f32)
        .min((hm_r.bottom - hm_r.top - (rows - 1) as f32 * g) / rows as f32)
        .max(3.0);
    let primary_c = agent_color(provs[0].nome);
    let mut hourly = [0u64; 24];
    for p in &provs {
        for h in 0..24 {
            hourly[h] += p.por_hora[h];
        }
    }
    let peak = hourly.iter().copied().max().unwrap_or(1).max(1) as f32;
    for col_i in 0..cols {
        for row_i in 0..rows {
            let idx = (col_i * 7 + row_i) % 24;
            let level = (hourly[idx] as f32 / peak).clamp(0.0, 1.0);
            let op = if level <= 0.01 { 0.07 } else if level < 0.25 { 0.28 } else if level < 0.55 { 0.48 } else if level < 0.8 { 0.68 } else { 0.92 };
            let x = hm_r.left + col_i as f32 * (cell + g);
            let y = hm_r.top + row_i as f32 * (cell + g);
            br.SetColor(&with_alpha(primary_c, op));
            dc.FillRoundedRectangle(&rr(rf(x, y, x + cell, y + cell), 2.0, 2.0), br);
        }
    }
}

// ================= 12. CÂMERA (ESPELHO MEDIA FOUNDATION SOB DEMANDA)
pub unsafe fn draw_camera(
    dc: &ID2D1DeviceContext,
    br: &ID2D1SolidColorBrush,
    vs: &mut VorsState,
    band: RectF,
    page: RectF,
) {
    let cam = vs.foto_cam_state.clone().unwrap_or_else(camera_previa::estado);
    let cy = (band.top + band.bottom) * 0.5;

    let dev_name = cam
        .dispositivos
        .iter()
        .find(|d| d.link == cam.dispositivo_atual)
        .or_else(|| cam.dispositivos.first())
        .map(|d| d.nome.as_str())
        .unwrap_or("Camera");

    if cam.rodando {
        let dev_r = rf(band.left, cy - 14.0, (band.right - 96.0).max(band.left + 80.0), cy + 14.0);
        if vs.hover_hit == VorsHitId::CamSwitchDevice {
            fill_squircle(dc, br, dev_r, 9.0, C_WASH);
        }
        draw_text(dc, br, dev_name, 12.0, DWRITE_FONT_WEIGHT_MEDIUM, DWRITE_TEXT_ALIGNMENT_LEADING, rf(dev_r.left + 6.0, dev_r.top, dev_r.right - 16.0, dev_r.bottom), col(1.0, 1.0, 1.0, 0.88));
        if cam.dispositivos.len() > 1 {
            draw_icon(dc, br, "chevron.down", box_around(dev_r.right - 8.0, cy, 9.0, 9.0), C_TEXT2);
            vs.hits.push(VorsHit { id: VorsHitId::CamSwitchDevice, r: dev_r, arg: 0 });
        }
        let stop_r = rf(band.right - 72.0, cy - 13.0, band.right, cy + 13.0);
        draw_pill_btn(dc, br, stop_r, &tr("Parar"), with_alpha(C_RED, 0.24), C_RED, vs.hover_hit == VorsHitId::CamStop);
        vs.hits.push(VorsHit { id: VorsHitId::CamStop, r: stop_r, arg: 0 });

        // Moldura espelho (squircle r14 + borda w.14)
        fill_squircle(dc, br, page, 14.0, C_BG);
        stroke_squircle(dc, br, page, 14.0, 1.0, col(1.0, 1.0, 1.0, 0.14));
        let inner = rf(page.left + 6.0, page.top + 6.0, page.right - 6.0, page.bottom - 6.0);
        if let Some(q) = &cam.quadro {
            if q.geracao != vs.cam_bmp_gen || vs.cam_bmp.is_none() {
                vs.cam_bmp = ui::bitmap(&dc.cast().unwrap(), q.w, q.h, &q.px);
                vs.cam_bmp_gen = q.geracao;
            }
        }
        if let Some(bmp) = &vs.cam_bmp {
            draw_fitted_bitmap(dc, bmp, inner, 10.0);
        } else {
            draw_empty_state(dc, br, inner, "web.camera", &tr("Lendo…"));
        }
        return;
    }

    // Desligada: placa 56x56 + texto + pílula "Iniciar câmera"
    let cx = (page.left + page.right) * 0.5;
    let cy_p = (page.top + page.bottom) * 0.5 - 24.0;
    let plate = box_around(cx, cy_p, 56.0, 56.0);
    fill_squircle(dc, br, plate, 18.0, C_EMPTY_PLATE);
    draw_icon(dc, br, "web.camera", box_around(cx, cy_p, 28.0, 28.0), col(1.0, 1.0, 1.0, 0.7));
    let hint = cam.erro.unwrap_or_else(|| tr("Espelho rápido antes de uma chamada"));
    draw_text(dc, br, &hint, 11.5, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_CENTER, rf(page.left + 16.0, plate.bottom + 8.0, page.right - 16.0, plate.bottom + 28.0), C_TEXT2);
    let btn_r = rf(cx - 66.0, plate.bottom + 36.0, cx + 66.0, plate.bottom + 64.0);
    draw_pill_btn(dc, br, btn_r, &tr("Iniciar câmera"), C_CTL_SEL, C_WHITE, vs.hover_hit == VorsHitId::CamStart);
    vs.hits.push(VorsHit { id: VorsHitId::CamStart, r: btn_r, arg: 0 });
}

// ================= 16. VIGIA DE TELA (WATCH)
pub unsafe fn draw_watch(
    dc: &ID2D1DeviceContext,
    br: &ID2D1SolidColorBrush,
    vs: &mut VorsState,
    band: RectF,
    page: RectF,
) {
    let w_st = vs.foto_watch.clone().unwrap_or_else(vigia_tela::estado);
    let cy = (band.top + band.bottom) * 0.5;

    if w_st.situacao == vigia_tela::Situacao::Inativo {
        let cx = (page.left + page.right) * 0.5;
        let cy_p = (page.top + page.bottom) * 0.5 - 28.0;
        let plate = box_around(cx, cy_p, 56.0, 56.0);
        fill_squircle(dc, br, plate, 18.0, C_EMPTY_PLATE);
        draw_icon(dc, br, "eye", box_around(cx, cy_p, 26.0, 26.0), with_alpha(C_PURPLE, 0.85));
        draw_text(dc, br, &tr(w_st.regra.rotulo()), 12.0, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_CENTER, rf(page.left + 16.0, plate.bottom + 8.0, page.right - 16.0, plate.bottom + 28.0), C_TEXT2);
        let btn_r = rf(cx - 72.0, plate.bottom + 36.0, cx + 72.0, plate.bottom + 64.0);
        draw_pill_btn(dc, br, btn_r, &tr("Escolher janela"), with_alpha(C_PURPLE, 0.24), C_PURPLE, vs.hover_hit == VorsHitId::WatchStart);
        vs.hits.push(VorsHit { id: VorsHitId::WatchStart, r: btn_r, arg: 0 });
        return;
    }

    // Banda ativa: ícone roxo + título da janela, viewfinder + xmark à direita
    draw_icon(dc, br, "eye", box_around(band.left + 10.0, cy, 14.0, 14.0), C_PURPLE);
    draw_text(dc, br, &w_st.titulo, 12.0, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_LEADING, rf(band.left + 24.0, band.top, band.right - 68.0, band.bottom), col(1.0, 1.0, 1.0, 0.9));
    let stop_r = rf(band.right - 28.0, cy - 14.0, band.right, cy + 14.0);
    let pick_r = rf(stop_r.left - 32.0, cy - 14.0, stop_r.left - 4.0, cy + 14.0);
    draw_icon_btn(dc, br, pick_r, "viewfinder", false, vs.hover_hit == VorsHitId::WatchStart, None);
    draw_icon_btn(dc, br, stop_r, "xmark", false, vs.hover_hit == VorsHitId::WatchStop, None);
    vs.hits.push(VorsHit { id: VorsHitId::WatchStart, r: pick_r, arg: 0 });
    vs.hits.push(VorsHit { id: VorsHitId::WatchStop, r: stop_r, arg: 0 });

    // Cartão principal com miniatura + leitura
    let card = rf(page.left, page.top, page.right, page.bottom - 38.0);
    fill_squircle(dc, br, card, 14.0, col(1.0, 1.0, 1.0, 0.07));
    let preview_r = rf(card.left + 10.0, card.top + 10.0, card.right - 10.0, card.bottom - 36.0);
    if let Some(m) = &w_st.miniatura {
        if m.geracao != vs.watch_bmp_gen || vs.watch_bmp.is_none() {
            vs.watch_bmp = ui::bitmap(&dc.cast().unwrap(), m.w, m.h, &m.px);
            vs.watch_bmp_gen = m.geracao;
        }
    }
    if let Some(bmp) = &vs.watch_bmp {
        draw_fitted_bitmap(dc, bmp, preview_r, 8.0);
    } else {
        fill_squircle(dc, br, preview_r, 8.0, col(1.0, 1.0, 1.0, 0.04));
        draw_icon(dc, br, "eye", box_around((preview_r.left + preview_r.right) * 0.5, (preview_r.top + preview_r.bottom) * 0.5, 24.0, 24.0), with_alpha(C_PURPLE, 0.7));
    }
    let status_c = match w_st.situacao {
        vigia_tela::Situacao::Disparado => C_GREEN,
        vigia_tela::Situacao::Fechada => C_TEXT2,
        _ => C_WHITE,
    };
    draw_mono(dc, br, &w_st.resumo, 13.5, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_LEADING, rf(card.left + 12.0, card.bottom - 30.0, card.right - 12.0, card.bottom - 8.0), status_c);

    // Linha de regra clicável na base
    let rule_r = rf(page.left, page.bottom - 30.0, page.left + 190.0, page.bottom - 2.0);
    draw_pill_btn(dc, br, rule_r, &tr(w_st.regra.rotulo()), C_CTL_SEL, C_WHITE, vs.hover_hit == VorsHitId::WatchRule);
    vs.hits.push(VorsHit { id: VorsHitId::WatchRule, r: rule_r, arg: 0 });
}

unsafe fn draw_fitted_bitmap(dc: &ID2D1DeviceContext, bmp: &ID2D1Bitmap, box_r: RectF, rad: f32) {
    let sz = bmp.GetSize();
    if sz.width <= 0.0 || sz.height <= 0.0 {
        return;
    }
    let bw = box_r.right - box_r.left;
    let bh = box_r.bottom - box_r.top;
    let k = (bw / sz.width).min(bh / sz.height);
    let dw = sz.width * k;
    let dh = sz.height * k;
    let dst = rf(
        box_r.left + (bw - dw) * 0.5,
        box_r.top + (bh - dh) * 0.5,
        box_r.left + (bw + dw) * 0.5,
        box_r.top + (bh + dh) * 0.5,
    );
    if let Ok(geo) = ui::d2d().CreateRoundedRectangleGeometry(&rr(dst, rad, rad)) {
        let lp = D2D1_LAYER_PARAMETERS1 {
            contentBounds: dst,
            geometricMask: std::mem::ManuallyDrop::new(Some(geo.cast().unwrap())),
            maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
            maskTransform: mat::ident(),
            opacity: 1.0,
            opacityBrush: std::mem::ManuallyDrop::new(None),
            layerOptions: D2D1_LAYER_OPTIONS1_NONE,
        };
        dc.PushLayer(&lp, None);
        dc.DrawBitmap(bmp, Some(&dst), 1.0, D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, None, None);
        dc.PopLayer();
        let _ = std::mem::ManuallyDrop::into_inner(lp.geometricMask);
    } else {
        dc.DrawBitmap(bmp, Some(&dst), 1.0, D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, None, None);
    }
}
