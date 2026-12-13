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

// ================= 15. AGENTES DE IA (T3 CODE + COMPLEMENTO CODEXBAR)
pub unsafe fn draw_agents(
    dc: &ID2D1DeviceContext,
    br: &ID2D1SolidColorBrush,
    vs: &mut VorsState,
    band: RectF,
    page: RectF,
    now_ms: f64,
) {
    let cy = (band.top + band.bottom) * 0.5;
    let res_opt = vs.agents_summary.clone();
    let t3_live = res_opt.as_ref().is_some_and(|r| r.t3_code.rodando);
    let t3_inst = res_opt.as_ref().is_some_and(|r| r.t3_code.instalado);
    let cb_has_source = res_opt.as_ref().is_some_and(|r| r.codexbar_origem.is_some());
    let cb_inst = cb_has_source || comum::codexbar::instalado();
    let cb_fase = comum::codexbar::FASE.load(std::sync::atomic::Ordering::SeqCst);

    // Lado direito da banda: botão T3 Code + Atualizar / +CodexBar
    let mut rx = band.right;
    if cb_inst || vs.agent_view_codexbar {
        let ref_r = rf(rx - 26.0, cy - 13.0, rx, cy + 13.0);
        draw_icon_btn(dc, br, ref_r, "arrow.clockwise", false, vs.hover_hit == VorsHitId::AgentCodexBarRefresh, None);
        vs.hits.push(VorsHit { id: VorsHitId::AgentCodexBarRefresh, r: ref_r, arg: 0 });
        rx = ref_r.left - 6.0;
    } else {
        let lbl = "+ CodexBar";
        let bw = measure_text_w(lbl, 10.0, DWRITE_FONT_WEIGHT_SEMI_BOLD) + 14.0;
        let inst_r = rf(rx - bw, cy - 12.0, rx, cy + 12.0);
        let hov = vs.hover_hit == VorsHitId::AgentCodexBarAction;
        fill_squircle(dc, br, inst_r, 9.0, if hov { with_alpha(C_AG_CODEX, 0.30) } else { with_alpha(C_AG_CODEX, 0.16) });
        draw_text(dc, br, lbl, 10.0, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_CENTER, inst_r, C_AG_CODEX);
        vs.hits.push(VorsHit { id: VorsHitId::AgentCodexBarAction, r: inst_r, arg: 0 });
        rx = inst_r.left - 6.0;
    }

    if t3_inst || t3_live {
        let t3_lbl = "T3 Code";
        let bw = measure_text_w(t3_lbl, 10.0, DWRITE_FONT_WEIGHT_SEMI_BOLD) + 22.0;
        let t3_r = rf(rx - bw, cy - 12.0, rx, cy + 12.0);
        let hov = vs.hover_hit == VorsHitId::AgentOpenT3;
        fill_squircle(dc, br, t3_r, 9.0, if hov { C_CTL_SEL } else { C_CTL });
        br.SetColor(&if t3_live { C_GREEN } else { C_TEXT3 });
        dc.FillEllipse(&ell(pt(t3_r.left + 9.0, cy), 3.0, 3.0), br);
        draw_text(dc, br, t3_lbl, 10.0, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_LEADING, rf(t3_r.left + 16.0, t3_r.top, t3_r.right - 4.0, t3_r.bottom), C_WHITE);
        vs.hits.push(VorsHit { id: VorsHitId::AgentOpenT3, r: t3_r, arg: 0 });
        rx = t3_r.left - 6.0;
    }

    // Lado esquerdo da banda: períodos (Hoje / Semana / Mês) + aba CodexBar (Cotas)
    let mut px = band.left;
    let periods = [tr("Hoje"), tr("Semana"), tr("Mês")];
    for (i, lbl) in periods.iter().enumerate() {
        let w_ = measure_text_w(lbl, 11.0, DWRITE_FONT_WEIGHT_MEDIUM) + 14.0;
        if px + w_ > rx - 60.0 {
            break;
        }
        let r = rf(px, cy - 12.0, px + w_, cy + 12.0);
        let sel = !vs.agent_view_codexbar && vs.agent_period as usize == i;
        if sel {
            fill_squircle(dc, br, r, 9.0, C_CTL_SEL);
        } else if vs.hover_hit == VorsHitId::AgentPeriod && vs.hover_arg == i as i32 {
            fill_squircle(dc, br, r, 9.0, C_WASH);
        }
        draw_text(dc, br, lbl, 11.0, DWRITE_FONT_WEIGHT_MEDIUM, DWRITE_TEXT_ALIGNMENT_CENTER, r, if sel { C_WHITE } else { C_TEXT2 });
        vs.hits.push(VorsHit { id: VorsHitId::AgentPeriod, r, arg: i as i32 });
        px += w_ + 3.0;
    }
    let cb_lbl = "CodexBar";
    let cb_w = measure_text_w(cb_lbl, 11.0, DWRITE_FONT_WEIGHT_SEMI_BOLD) + 16.0;
    if px + cb_w <= rx {
        let r = rf(px + 2.0, cy - 12.0, px + 2.0 + cb_w, cy + 12.0);
        let sel = vs.agent_view_codexbar;
        if sel {
            fill_squircle(dc, br, r, 9.0, with_alpha(C_AG_CODEX, 0.24));
        } else if vs.hover_hit == VorsHitId::AgentViewToggle {
            fill_squircle(dc, br, r, 9.0, C_WASH);
        }
        draw_text(dc, br, cb_lbl, 11.0, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_CENTER, r, if sel { C_AG_CODEX } else { C_TEXT2 });
        vs.hits.push(VorsHit { id: VorsHitId::AgentViewToggle, r, arg: if sel { 0 } else { 1 } });
    }

    // Modo dedicado CodexBar (cotas 5h/semanais, reset countdown, ritmo/pacing, planos e instalador)
    if vs.agent_view_codexbar {
        draw_agents_codexbar_view(dc, br, vs, page, res_opt.as_deref(), cb_inst, cb_fase);
        return;
    }

    let Some(res) = res_opt else {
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
    let top_h = ((page.bottom - page.top - gap) * 0.54).clamp(98.0, 134.0);

    // Cartão 1 (Topo esquerdo): Provedores & Cotas
    let c1 = rf(page.left, page.top, page.left + half_w, page.top + top_h);
    fill_squircle(dc, br, c1, 18.0, C_CTL);
    let mut y = c1.top + 10.0;
    for p in provs.iter().take(3) {
        let title = p.titulo();
        let tint = agent_color(title);
        let mark = if title.contains("Codex") { "codex.mark" } else { "sparkles" };
        draw_icon(dc, br, mark, box_around(c1.left + 17.0, y + 8.0, 12.0, 12.0), tint);
        draw_text(dc, br, title, 10.8, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_LEADING, rf(c1.left + 27.0, y, c1.right - 68.0, y + 17.0), col(1.0, 1.0, 1.0, 0.92));

        let right_txt = if let Some(lim) = p.pior() {
            format!("{:.0}%", lim.usado)
        } else if p.custo_hoje_usd > 0.01 && vs.agent_period == 0 {
            format!("${:.2}", p.custo_hoje_usd)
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
            (p.hoje as f32 / 1_000_000.0).clamp(0.06, 1.0)
        };
        draw_meter(dc, br, rf(c1.left + 12.0, y + 20.5, c1.right - 12.0, y + 24.5), frac, tint);
        y += 31.0;
    }

    // Cartão 2 (Topo direito): Gasto real por modelo (T3 Code / CodexBar) + Economia de cache + Taxa ao vivo
    let c2 = rf(c1.right + gap, page.top, page.right, page.top + top_h);
    fill_squircle(dc, br, c2, 18.0, C_CTL);
    let real_usd = match vs.agent_period {
        1 => {
            let s: f64 = provs.iter().map(|p| p.custo_semana_usd).sum();
            if s > 0.0 { s } else { res.t3_code.custo_semana_usd }
        }
        2 => {
            let s: f64 = provs.iter().map(|p| p.custo_mes_usd).sum();
            if s > 0.0 { s } else { res.t3_code.custo_mes_usd }
        }
        _ => {
            let s: f64 = provs.iter().map(|p| p.custo_hoje_usd).sum();
            if s > 0.0 { s } else { res.t3_code.custo_hoje_usd }
        }
    };
    let total_tok: u64 = provs.iter().map(|p| p.hoje).sum();
    let mult = match vs.agent_period { 1 => 5.0, 2 => 18.0, _ => 1.0 };
    let shown_usd = if real_usd > 0.005 { real_usd } else { (total_tok as f64 * mult / 1_000_000.0) * 6.5 };
    let saved_usd = res.t3_code.economia_cache_usd.max(provs.iter().map(|p| p.economia_cache_usd).sum::<f64>());
    let src_tag = if let Some(cb) = &res.codexbar_origem {
        if res.t3_code.instalado { "T3 + CodexBar" } else { cb.as_str() }
    } else if res.t3_code.instalado {
        "T3 Code"
    } else {
        "Local"
    };

    draw_text(dc, br, &tr("Gasto estimado"), 10.5, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_LEADING, rf(c2.left + 12.0, c2.top + 9.0, c2.right - 76.0, c2.top + 25.0), C_TEXT2);
    draw_text(dc, br, src_tag, 9.0, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_TRAILING, rf(c2.right - 92.0, c2.top + 10.0, c2.right - 10.0, c2.top + 24.0), with_alpha(C_AG_CODEX, 0.90));
    draw_mono(dc, br, &format!("${shown_usd:.2}"), 24.0, DWRITE_FONT_WEIGHT_MEDIUM, DWRITE_TEXT_ALIGNMENT_LEADING, rf(c2.left + 12.0, c2.top + 23.0, c2.right - 12.0, c2.top + 57.0), C_WHITE);
    if saved_usd > 0.05 {
        draw_mono(
            dc,
            br,
            &format!("{} ${saved_usd:.2}", tr("Economia cache")),
            9.5,
            DWRITE_FONT_WEIGHT_MEDIUM,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            rf(c2.left + 12.0, c2.top + 58.0, c2.right - 12.0, c2.top + 74.0),
            C_GREEN,
        );
    }
    let tok_shown = match vs.agent_period {
        1 if res.t3_code.tokens_semana > 0 => res.t3_code.tokens_semana as f64,
        2 if res.t3_code.tokens_mes > 0 => res.t3_code.tokens_mes as f64,
        0 if res.t3_code.tokens_hoje > total_tok => res.t3_code.tokens_hoje as f64,
        _ => total_tok as f64 * mult,
    };
    draw_mono(
        dc,
        br,
        &format!("{} tokens · {} tok/s", ia_uso::compacto(tok_shown), ia_uso::compacto(res.taxa5())),
        10.0,
        DWRITE_FONT_WEIGHT_NORMAL,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        rf(c2.left + 12.0, c2.bottom - 22.0, c2.right - 12.0, c2.bottom - 7.0),
        C_TEXT2,
    );

    // Cartão 3 (Base esquerda): Sessões ativas (clicar abre/foca o T3 Code quando disponível)
    let bot_top = c1.bottom + gap;
    let c3 = rf(page.left, bot_top, page.left + half_w, page.bottom);
    let c3_hov = t3_inst && vs.hover_hit == VorsHitId::AgentOpenT3 && vs.hover_arg == 1;
    fill_squircle(dc, br, c3, 18.0, if c3_hov { C_CTL_SEL } else { C_CTL });
    draw_text(dc, br, &tr("Sessões ativas"), 10.5, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_LEADING, rf(c3.left + 12.0, c3.top + 7.0, c3.right - 12.0, c3.top + 22.0), C_TEXT2);
    let alpha = breathing_alpha(now_ms, anim::reduce_motion());
    for (i, sess) in res.sessoes.iter().take(3).enumerate() {
        let sy = c3.top + 23.0 + i as f32 * 19.0;
        let sc = agent_color(sess.provedor);
        br.SetColor(&with_alpha(sc, if sess.tok5 > 0 { alpha } else { 0.45 }));
        dc.FillEllipse(&ell(pt(c3.left + 16.0, sy + 8.5), 3.0, 3.0), br);
        draw_text(dc, br, &sess.titulo, 10.8, DWRITE_FONT_WEIGHT_MEDIUM, DWRITE_TEXT_ALIGNMENT_LEADING, rf(c3.left + 25.0, sy, c3.right - 52.0, sy + 17.0), C_WHITE);
        draw_mono(dc, br, &ia_uso::compacto(sess.tok30 as f64), 9.8, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_TRAILING, rf(c3.right - 50.0, sy, c3.right - 10.0, sy + 17.0), C_TEXT2);
    }
    if t3_inst {
        vs.hits.push(VorsHit { id: VorsHitId::AgentOpenT3, r: c3, arg: 1 });
    }

    // Cartão 4 (Base direita): Heatmap real de 91 dias (13 x 7) vindo do T3 Code (ou fallback 24h)
    let c4 = rf(c1.right + gap, bot_top, page.right, page.bottom);
    fill_squircle(dc, br, c4, 18.0, C_CTL);
    let mut daily = *res.t3_code.diario_91;
    let has_real_91 = daily.iter().any(|&v| v > 0);
    let hm_title = if has_real_91 { tr("Atividade (13 sem.)") } else { tr("Atividade (24h)") };
    draw_text(dc, br, &hm_title, 10.5, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_LEADING, rf(c4.left + 12.0, c4.top + 7.0, c4.right - 12.0, c4.top + 22.0), C_TEXT2);
    let hm_r = rf(c4.left + 12.0, c4.top + 26.0, c4.right - 12.0, c4.bottom - 9.0);
    let (cols, rows, g) = (13usize, 7usize, 2.5f32);
    let hm_w = (hm_r.right - hm_r.left).max(1.0);
    let hm_h = (hm_r.bottom - hm_r.top).max(1.0);
    let cell = ((hm_w - (cols - 1) as f32 * g) / cols as f32)
        .min((hm_h - (rows - 1) as f32 * g) / rows as f32)
        .max(3.0);
    let grid_w = cols as f32 * cell + (cols - 1) as f32 * g;
    let grid_h = rows as f32 * cell + (rows - 1) as f32 * g;
    let x0 = hm_r.left + ((hm_w - grid_w) * 0.5).max(0.0);
    let y0 = hm_r.top + ((hm_h - grid_h) * 0.5).max(0.0);
    let primary_c = agent_color(provs[0].titulo());
    if !has_real_91 {
        let mut hourly = [0u64; 24];
        for p in &provs {
            for h in 0..24 {
                hourly[h] += p.por_hora[h];
            }
        }
        for i in 0..91 {
            daily[i] = hourly[i % 24];
        }
    }
    let peak = daily.iter().copied().max().unwrap_or(1).max(1) as f32;
    for col_i in 0..cols {
        for row_i in 0..rows {
            let idx = (col_i * 7 + row_i).min(90);
            let level = (daily[idx] as f32 / peak).clamp(0.0, 1.0);
            let op = if level <= 0.01 { 0.07 } else if level < 0.25 { 0.28 } else if level < 0.55 { 0.50 } else if level < 0.8 { 0.72 } else { 0.94 };
            let x = x0 + col_i as f32 * (cell + g);
            let y = y0 + row_i as f32 * (cell + g);
            br.SetColor(&with_alpha(primary_c, op));
            dc.FillRoundedRectangle(&rr(rf(x, y, x + cell, y + cell), 2.0, 2.0), br);
        }
    }
}

/// Sub-visão estilo CodexBar dentro do módulo Agentes: cotas 5h + semanais, contagem regressiva de reset,
/// ritmo (pacing), planos, estado do provedor e instalador 1-clique do CodexBarCLI.
unsafe fn draw_agents_codexbar_view(
    dc: &ID2D1DeviceContext,
    br: &ID2D1SolidColorBrush,
    vs: &mut VorsState,
    page: RectF,
    res_opt: Option<&ia_uso::Resumo>,
    cb_inst: bool,
    cb_fase: u8,
) {
    let show_banner = !cb_inst || cb_fase == 1 || cb_fase == 2 || vs.foto_mode.as_deref() == Some("agents-install");
    let footer_h = if show_banner { 44.0 } else { 20.0 };
    let list_r = rf(page.left, page.top, page.right, (page.bottom - footer_h - 6.0).max(page.top + 40.0));

    let provs: Vec<&ia_uso::Provedor> = res_opt.map(|r| r.provedores().collect()).unwrap_or_default();
    let agora = res_opt.map(|r| r.agora).unwrap_or_else(ia_uso::agora);

    if provs.is_empty() {
        draw_empty_state(dc, br, list_r, "sparkles", &tr("Sem cotas do CodexBar ainda"));
    } else {
        let row_h = 56.0f32;
        let gap = 7.0f32;
        let max_s = (provs.len() as f32 * (row_h + gap) - (list_r.bottom - list_r.top)).max(0.0);
        vs.agent_cb_scroll = vs.agent_cb_scroll.clamp(0.0, max_s);

        dc.PushAxisAlignedClip(&list_r, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
        for (i, p) in provs.iter().enumerate() {
            let y = list_r.top + i as f32 * (row_h + gap) - vs.agent_cb_scroll;
            if y + row_h < list_r.top || y > list_r.bottom {
                continue;
            }
            let r = rf(list_r.left, y, list_r.right, y + row_h);
            fill_squircle(dc, br, r, 14.0, C_CTL);

            let title = p.titulo();
            let tint = agent_color(title);
            let mark = if title.contains("Codex") { "codex.mark" } else { "sparkles" };
            draw_icon(dc, br, mark, box_around(r.left + 16.0, r.top + 15.0, 12.5, 12.5), tint);
            let tw = measure_text_w(title, 11.5, DWRITE_FONT_WEIGHT_SEMI_BOLD);
            draw_text(dc, br, title, 11.5, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_LEADING, rf(r.left + 27.0, r.top + 6.0, r.left + 32.0 + tw, r.top + 23.0), C_WHITE);

            // Badge de plano (Pro, Max, AI Ultra…)
            let mut hx = r.left + 34.0 + tw;
            if let Some(plan) = &p.plano {
                let pw = measure_text_w(plan, 9.0, DWRITE_FONT_WEIGHT_SEMI_BOLD) + 12.0;
                let pr = rf(hx, r.top + 8.0, hx + pw, r.top + 22.0);
                fill_squircle(dc, br, pr, 6.0, col(1.0, 1.0, 1.0, 0.10));
                draw_text(dc, br, plan, 9.0, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_CENTER, pr, col(1.0, 1.0, 1.0, 0.80));
                hx += pw + 6.0;
            }
            // Bolinha de status operacional (CodexBar statuspage)
            if let Some(ok) = p.status_ok {
                br.SetColor(&if ok { C_GREEN } else { C_ORANGE });
                dc.FillEllipse(&ell(pt(hx + 3.0, r.top + 15.0), 3.0, 3.0), br);
            }

            // Badge de ritmo (pacing) à direita do cabeçalho
            if let Some(l0) = p.limites.first() {
                if let Some(pace) = l0.ritmo(agora) {
                    let (p_lbl, p_col) = if pace > 1.18 {
                        (tr("Acelerado"), C_ORANGE)
                    } else if pace < 0.85 {
                        (tr("Folgado"), C_BLUE)
                    } else {
                        (tr("No ritmo"), C_GREEN)
                    };
                    let pw = measure_text_w(&p_lbl, 9.0, DWRITE_FONT_WEIGHT_SEMI_BOLD) + 12.0;
                    let pr = rf(r.right - 10.0 - pw, r.top + 8.0, r.right - 10.0, r.top + 22.0);
                    fill_squircle(dc, br, pr, 6.0, with_alpha(p_col, 0.16));
                    draw_text(dc, br, &p_lbl, 9.0, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_CENTER, pr, p_col);
                }
            }

            // Duas colunas de cotas (Sessão 5h + Semanal / Gasto)
            let half = (r.right - r.left - 32.0) * 0.5;
            let bar_y = r.top + 38.0;
            if let Some(l1) = p.limites.first() {
                let left_r = rf(r.left + 12.0, r.top + 24.0, r.left + 12.0 + half, r.bottom - 4.0);
                let reset_s = if l1.zera_em > agora {
                    format!("{} {}", tr("Zera em"), ia_uso::tempo(l1.zera_em - agora))
                } else if let Some(rt) = &l1.reset_texto {
                    rt.clone()
                } else {
                    l1.nome()
                };
                draw_text(dc, br, &reset_s, 9.2, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_LEADING, rf(left_r.left, left_r.top, left_r.right - 36.0, left_r.top + 13.0), C_TEXT2);
                let c1 = if l1.usado >= 85.0 { C_RED } else if l1.usado >= 65.0 { C_ORANGE } else { tint };
                draw_mono(dc, br, &format!("{:.0}%", l1.usado), 9.8, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_TRAILING, rf(left_r.right - 36.0, left_r.top, left_r.right, left_r.top + 13.0), c1);
                draw_meter(dc, br, rf(left_r.left, bar_y, left_r.right, bar_y + 4.5), (l1.usado / 100.0) as f32, c1);
            } else {
                let txt = format!("{} tokens · {} tok/s", ia_uso::compacto(p.hoje as f64), ia_uso::compacto(p.taxa5()));
                draw_mono(dc, br, &txt, 10.0, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_LEADING, rf(r.left + 12.0, r.top + 30.0, r.left + 12.0 + half, r.bottom - 6.0), C_TEXT2);
            }

            let right_x = r.left + 20.0 + half;
            let right_r = rf(right_x, r.top + 24.0, r.right - 12.0, r.bottom - 4.0);
            if let Some(l2) = p.limites.get(1) {
                let lbl = if l2.zera_em > agora {
                    format!("{} · {}", l2.nome(), ia_uso::tempo(l2.zera_em - agora))
                } else {
                    l2.nome()
                };
                draw_text(dc, br, &lbl, 9.2, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_LEADING, rf(right_r.left, right_r.top, right_r.right - 36.0, right_r.top + 13.0), C_TEXT2);
                let c2 = if l2.usado >= 85.0 { C_RED } else if l2.usado >= 65.0 { C_ORANGE } else { C_MINT };
                draw_mono(dc, br, &format!("{:.0}%", l2.usado), 9.8, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_TRAILING, rf(right_r.right - 36.0, right_r.top, right_r.right, right_r.top + 13.0), c2);
                draw_meter(dc, br, rf(right_r.left, bar_y, right_r.right, bar_y + 4.5), (l2.usado / 100.0) as f32, c2);
            } else if p.custo_hoje_usd > 0.005 || p.custo_mes_usd > 0.005 {
                let s = format!("${:.2} {} · ${:.2} 30d", p.custo_hoje_usd, tr("Hoje"), p.custo_mes_usd);
                draw_mono(dc, br, &s, 9.8, DWRITE_FONT_WEIGHT_MEDIUM, DWRITE_TEXT_ALIGNMENT_TRAILING, rf(right_r.left, r.top + 30.0, right_r.right, r.bottom - 6.0), C_TEXT2);
            }
        }
        dc.PopAxisAlignedClip();
    }

    // Rodapé do complemento CodexBar (instalador 1-clique com progresso ao vivo ou origem ativa)
    if show_banner {
        let foot = rf(page.left, page.bottom - footer_h, page.right, page.bottom);
        fill_squircle(dc, br, foot, 12.0, with_alpha(C_AG_CODEX, 0.11));
        stroke_squircle(dc, br, foot, 12.0, 0.7, with_alpha(C_AG_CODEX, 0.25));
        let (title, btn_lbl) = if cb_fase == 1 {
            let f = comum::codexbar::FEITO.load(std::sync::atomic::Ordering::Relaxed);
            let t = comum::codexbar::TOTAL.load(std::sync::atomic::Ordering::Relaxed).max(1);
            let pct = (f as f64 * 100.0 / t as f64).round();
            (format!("{} {pct:.0}%", tr("Baixando…")), tr("Cancelar"))
        } else if cb_fase == 2 {
            (tr("Conferindo…"), tr("Cancelar"))
        } else {
            (tr("Cotas 5h/semanais, reset e 60+ provedores"), tr("Instalar CodexBar"))
        };
        let bw = (measure_text_w(&btn_lbl, 11.5, DWRITE_FONT_WEIGHT_SEMI_BOLD) + 28.0).clamp(96.0, 168.0);
        let btn = rf(foot.right - 8.0 - bw, foot.top + 9.0, foot.right - 8.0, foot.bottom - 9.0);
        draw_text(dc, br, "CodexBar v0.87.0", 10.5, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_LEADING, rf(foot.left + 12.0, foot.top + 5.0, btn.left - 8.0, foot.top + 20.0), C_WHITE);
        draw_text(dc, br, &title, 9.2, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_LEADING, rf(foot.left + 12.0, foot.top + 21.0, btn.left - 8.0, foot.bottom - 4.0), C_TEXT2);
        draw_pill_btn(dc, br, btn, &btn_lbl, with_alpha(C_AG_CODEX, 0.26), C_WHITE, vs.hover_hit == VorsHitId::AgentCodexBarAction);
        vs.hits.push(VorsHit { id: VorsHitId::AgentCodexBarAction, r: btn, arg: 0 });
    } else {
        let src = res_opt
            .and_then(|r| r.codexbar_origem.as_deref())
            .unwrap_or_else(|| comum::codexbar::resumo_transporte(&ia_uso::codexbar_url()));
        let foot = rf(page.left, page.bottom - 18.0, page.right, page.bottom);
        draw_text(
            dc,
            br,
            &format!("{src} · {}", comum::codexbar::REL),
            9.5,
            DWRITE_FONT_WEIGHT_MEDIUM,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            foot,
            C_TEXT3,
        );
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

    // Desligada: limpa textura antiga e desenha placa 56x56 + texto + pílula "Iniciar câmera"
    if vs.cam_bmp.is_some() {
        vs.cam_bmp = None;
        vs.cam_bmp_gen = 0;
    }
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
