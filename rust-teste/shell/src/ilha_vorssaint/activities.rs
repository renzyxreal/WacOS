//! Estados fechados, faixas compactas de atividade, seletor de atividades (hover) e avisos/HUDs
//! do modo Vorssaint.
//! Prioridade automática das atividades:
//!   Timer -> Watch -> Downloads -> Agents -> Calendar -> Music -> KeepAwake
use comum::windows::Win32::Graphics::Direct2D::*;
use comum::windows::Win32::Graphics::DirectWrite::*;
use comum::windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use comum::{col, ell, pt, rf, rr, tr, Cor, RectF};

use crate::{anim, ia_uso, manter_acordado, vigia_tela};
use super::components::*;
use super::config::{Repouso, Silhueta};
use super::layout::{capsule_gap, notch_shoulder_for, shoulder_of_cfg};
use super::model::*;

/// Coleta todas as atividades compactas ativas no momento, já na ordem de prioridade do Vorssaint.
pub fn active_activities(vs: &VorsState, has_media_playing: bool) -> Vec<CompactActivity> {
    if !vs.foto_active_activities.is_empty() {
        return vs.foto_active_activities.clone();
    }
    let mut list = Vec::new();
    if vs.timer.active() {
        list.push(CompactActivity::Timer);
    }
    let watch_on = vs
        .foto_watch
        .as_ref()
        .map(|w| w.situacao != vigia_tela::Situacao::Inativo)
        .unwrap_or_else(vigia_tela::ativo);
    if watch_on {
        list.push(CompactActivity::Watch);
    }
    if vs.downloads.iter().any(|d| d.active) {
        list.push(CompactActivity::Downloads);
    }
    let agent_active = vs
        .agents_summary
        .as_ref()
        .is_some_and(|r| r.provedores().any(|p| p.tok5 > 0));
    if agent_active {
        list.push(CompactActivity::Agents);
    }
    if next_upcoming_event(vs).is_some() {
        list.push(CompactActivity::Calendar);
    }
    if has_media_playing {
        list.push(CompactActivity::Music);
    }
    let ka_on = vs
        .foto_keep_awake
        .as_ref()
        .map(|k| k.ativo)
        .unwrap_or_else(manter_acordado::ativo);
    if ka_on {
        list.push(CompactActivity::KeepAwake);
    }
    list
}

/// Escolhe a atividade principal atual e a acompanhante (se ainda válidas).
pub fn resolve_activity(vs: &VorsState, active: &[CompactActivity]) -> (Option<CompactActivity>, Option<CompactActivity>) {
    if active.is_empty() {
        return (None, None);
    }
    let primary = vs
        .selected_activity
        .filter(|a| active.contains(a))
        .unwrap_or(active[0]);
    let companion = vs
        .companion_activity
        .filter(|c| active.contains(c) && primary.can_pair_with(*c));
    (Some(primary), companion)
}

/// Próximo evento de calendário em andamento ou nos próximos 60 minutos.
pub fn next_upcoming_event(vs: &VorsState) -> Option<&CalEvent> {
    let now_min = super::pages::now_unix_minutes();
    vs.cal_events
        .iter()
        .filter(|e| !e.all_day && e.end_min > now_min && e.start_min <= now_min + 60)
        .min_by_key(|e| e.start_min)
}

/// Largura e altura alvo quando a ilha está fechada (repouso, faixa de atividade, seletor ou aviso).
pub fn closed_target_size(vs: &VorsState, bar_pt: f32, has_media: bool, has_media_playing: bool, priv_bits: i32, now_ms: f64) -> (f32, f32) {
    let h = bar_pt.max(26.0);
    let hover_extra_w = if vs.hover_in && !vs.open && !vs.show_activity_picker { 16.0 } else { 0.0 };
    let hover_extra_h = if vs.hover_in && !vs.open && vs.cfg.silhueta == Silhueta::Notch && !vs.show_activity_picker { 5.0 } else { 0.0 };
    let priv_w = if priv_bits != 0 { 14.0 } else { 0.0 };

    let is_notch = vs.cfg.silhueta == Silhueta::Notch;
    let notch_pad = |hh: f32| if is_notch { 2.0 * shoulder_of_cfg(hh, &vs.cfg) } else { 0.0 };
    let clamp_w = |w: f32| vs.cfg.custom.clamp_closed_width(w, vs.mon_w_pt);

    // Aviso / HUD tem precedência quando ativo
    if let Some(n) = &vs.notice {
        if now_ms < n.expires_at || vs.foto_mode.is_some() {
            if n.expanded && n.kind == NoticeKind::Notification {
                return (clamp_w(400.0 + notch_pad(146.0)), 146.0);
            }
            let w = if n.kind.is_level() {
                if is_notch { 268.0 } else { 196.0 }
            } else if n.kind == NoticeKind::Notification {
                340.0
            } else if n.kind == NoticeKind::TrackChange {
                260.0
            } else {
                let tw = measure_text_w(&n.title, 12.0, DWRITE_FONT_WEIGHT_SEMI_BOLD)
                    + if n.detail.is_empty() { 0.0 } else { 10.0 + measure_text_w(&n.detail, 11.5, DWRITE_FONT_WEIGHT_MEDIUM) };
                (tw + 62.0).clamp(150.0, 340.0)
            };
            let nh = if n.kind == NoticeKind::Notification { h.max(34.0) } else { h };
            return (clamp_w(w + notch_pad(nh)), nh);
        }
    }

    let acts = active_activities(vs, has_media_playing);
    let (primary, companion) = resolve_activity(vs, &acts);

    let mut base_w = if let Some(act) = primary {
        let strip_w = match act {
            CompactActivity::Music => {
                if vs.hover_cover_since > 0.0 && now_ms - vs.hover_cover_since >= 280.0 {
                    256.0
                } else if vs.cfg.silhueta == Silhueta::Notch {
                    244.0
                } else {
                    148.0
                }
            }
            CompactActivity::Timer => if vs.cfg.silhueta == Silhueta::Notch { 236.0 } else { 146.0 },
            CompactActivity::Downloads => 240.0,
            CompactActivity::Agents => 196.0,
            CompactActivity::Calendar => 268.0,
            CompactActivity::KeepAwake => if vs.cfg.silhueta == Silhueta::Notch { 226.0 } else { 138.0 },
            CompactActivity::Watch => 224.0,
        };
        if companion.is_some() { strip_w + 26.0 } else { strip_w }
    } else {
        // Estado de repouso
        match vs.cfg.repouso {
            Repouso::Musica if has_media => if vs.cfg.silhueta == Silhueta::Notch { 228.0 } else { 146.0 },
            Repouso::Bateria => if vs.cfg.silhueta == Silhueta::Notch { 218.0 } else { 134.0 },
            Repouso::Agentes => if vs.cfg.silhueta == Silhueta::Notch { 222.0 } else { 138.0 },
            _ => if vs.cfg.silhueta == Silhueta::Notch { 146.0 } else { 120.0 },
        }
    };

    base_w += priv_w + hover_extra_w;

    // Seletor de atividades suspenso quando 2+ atividades competem sob o ponteiro
    if vs.show_activity_picker && acts.len() >= 2 {
        let cols = acts.len().min(3);
        let rows = acts.len().div_ceil(cols);
        let has_pairings = primary.is_some_and(|p| acts.iter().any(|&c| p.can_pair_with(c)));
        let picker_h = h + rows as f32 * 32.0 + (rows.saturating_sub(1)) as f32 * 6.0 + 26.0 + if has_pairings { 26.0 } else { 0.0 };
        let picker_w = (cols as f32 * 112.0 + (cols - 1) as f32 * 6.0 + 40.0).max(base_w + 36.0) + notch_pad(picker_h);
        return (clamp_w(picker_w), picker_h);
    }

    let final_h = h + hover_extra_h;
    (clamp_w(base_w + notch_pad(final_h)), final_h)
}

/// Desenha o conteúdo do estado fechado dentro da superfície `surf`.
pub unsafe fn draw_closed(
    dc: &ID2D1DeviceContext,
    br: &ID2D1SolidColorBrush,
    vs: &mut VorsState,
    surf: RectF,
    bar_pt: f32,
    now_ms: f64,
    media_title: &str,
    media_artist: &str,
    media_has: bool,
    media_playing: bool,
    media_tint: Cor,
    media_art: Option<&ID2D1Bitmap>,
    priv_bits: i32,
) {
    let reduce = anim::reduce_motion();
    let gap = if vs.cfg.silhueta == Silhueta::Capsula { capsule_gap(bar_pt) } else { 0.0 };
    let shoulder = notch_shoulder_for(surf, &vs.cfg);
    let pad_x = if vs.cfg.silhueta == Silhueta::Notch { shoulder + 10.0 } else { 12.0 };
    let body = rf(surf.left + pad_x, surf.top + gap, surf.right - pad_x, (surf.top + bar_pt.max(26.0) - gap).min(surf.bottom - gap));
    let cy = (body.top + body.bottom) * 0.5;
    let body_h = (body.bottom - body.top).max(18.0);

    // 1. Aviso / HUD ativo
    if let Some(n) = vs.notice.clone() {
        if now_ms < n.expires_at || vs.foto_mode.is_some() {
            draw_notice(dc, br, vs, &n, surf, body, media_art);
            return;
        }
    }

    // 2. Atividade compacta ativa ou repouso
    let acts = active_activities(vs, media_playing);
    let (primary, companion) = resolve_activity(vs, &acts);

    // Reserva ponto de privacidade (câmera verde / microfone laranja) à direita, se ativo
    let right_limit = if priv_bits != 0 {
        let dot_x = body.right - 6.0;
        let c = if priv_bits & 2 != 0 { C_GREEN } else { C_ORANGE };
        br.SetColor(&c);
        dc.FillEllipse(&ell(pt(dot_x, cy), 3.0, 3.0), br);
        body.right - 14.0
    } else {
        body.right
    };
    let strip_r = rf(body.left, body.top, right_limit, body.bottom);

    // Registra o hit pai da faixa fechada ANTES dos controles filhos (ex.: Play/Pause no hover das barras)
    vs.hits.push(VorsHit { id: VorsHitId::CompactStrip, r: strip_r, arg: primary.map(|a| a as i32).unwrap_or(-1) });

    if let Some(act) = primary {
        draw_activity_strip(
            dc,
            br,
            vs,
            act,
            companion,
            strip_r,
            body_h,
            now_ms,
            reduce,
            media_title,
            media_artist,
            media_playing,
            media_tint,
            media_art,
        );
    } else {
        draw_resting(dc, br, vs, strip_r, body_h, now_ms, reduce, media_has, media_playing, media_tint, media_art);
    }

    // 3. Seletor de atividades suspenso quando 2+ atividades competem sob o ponteiro
    if vs.show_activity_picker && acts.len() >= 2 {
        draw_activity_picker(dc, br, vs, surf, body.bottom + 8.0, &acts, primary, companion);
    }
}

unsafe fn draw_resting(
    dc: &ID2D1DeviceContext,
    br: &ID2D1SolidColorBrush,
    vs: &VorsState,
    r: RectF,
    body_h: f32,
    now_ms: f64,
    reduce: bool,
    media_has: bool,
    media_playing: bool,
    media_tint: Cor,
    media_art: Option<&ID2D1Bitmap>,
) {
    let cy = (r.top + r.bottom) * 0.5;
    match vs.cfg.repouso {
        Repouso::Musica if media_has => {
            let side = (body_h - 6.0).clamp(12.0, 18.0);
            let art_r = rf(r.left + 2.0, cy - side * 0.5, r.left + 2.0 + side, cy + side * 0.5);
            draw_round_art(dc, br, art_r, media_art, media_tint);
            draw_equalizer_7(dc, br, r.right - 14.0, cy, (body_h - 9.0).clamp(6.0, 12.0), media_tint, media_playing, (now_ms / 1000.0) as f32, reduce);
        }
        Repouso::Bateria => {
            let (pct, ac) = read_battery();
            let sym = if ac { "battery.100percent.bolt" } else { "battery.100percent" };
            let tint = if !ac && pct <= 10 {
                C_RED
            } else if !ac && pct <= 20 {
                C_ORANGE
            } else {
                col(1.0, 1.0, 1.0, 0.9)
            };
            draw_icon(dc, br, sym, box_around(r.left + 10.0, cy, 13.0, 13.0), tint);
            draw_mono(dc, br, &format!("{pct}%"), 11.0, DWRITE_FONT_WEIGHT_MEDIUM, DWRITE_TEXT_ALIGNMENT_TRAILING, rf(r.left + 22.0, r.top, r.right - 2.0, r.bottom), tint);
        }
        Repouso::Agentes => {
            let pct = vs.agents_summary.as_ref().and_then(|s| s.pior_pct()).unwrap_or(0.0).clamp(0.0, 100.0);
            let cx = r.left + 10.0;
            br.SetColor(&col(1.0, 1.0, 1.0, 0.18));
            dc.DrawEllipse(&ell(pt(cx, cy), 5.5, 5.5), br, 1.8, None);
            br.SetColor(&C_AG_CODEX);
            dc.FillEllipse(&ell(pt(cx, cy), 2.2, 2.2), br);
            draw_mono(dc, br, &format!("{pct:.0}%"), 10.5, DWRITE_FONT_WEIGHT_MEDIUM, DWRITE_TEXT_ALIGNMENT_TRAILING, rf(r.left + 20.0, r.top, r.right - 2.0, r.bottom), C_TEXT2);
        }
        _ => {}
    }
}

unsafe fn draw_activity_strip(
    dc: &ID2D1DeviceContext,
    br: &ID2D1SolidColorBrush,
    vs: &mut VorsState,
    act: CompactActivity,
    companion: Option<CompactActivity>,
    r: RectF,
    body_h: f32,
    now_ms: f64,
    reduce: bool,
    media_title: &str,
    media_artist: &str,
    media_playing: bool,
    media_tint: Cor,
    media_art: Option<&ID2D1Bitmap>,
) {
    let cy = (r.top + r.bottom) * 0.5;
    let now_s = (now_ms / 1000.0) as f32;

    // Se houver acompanhante em par (ex.: Timer + Música), substitui a marca esquerda pelo acompanhante
    let draw_left_companion = |dc: &ID2D1DeviceContext, br: &ID2D1SolidColorBrush, comp: CompactActivity| {
        let slot = box_around(r.left + 10.0, cy, 14.0, 14.0);
        match comp {
            CompactActivity::Music => draw_round_art(dc, br, box_around(r.left + 10.0, cy, 16.0, 16.0), media_art, media_tint),
            CompactActivity::Downloads => draw_icon(dc, br, "arrow.down.circle.fill", slot, C_WHITE),
            CompactActivity::Agents => draw_icon(dc, br, "sparkles", slot, C_AG_CLAUDE),
            CompactActivity::Calendar => {
                br.SetColor(&C_CAL_TODAY);
                dc.FillEllipse(&ell(pt(r.left + 10.0, cy), 4.0, 4.0), br);
            }
            _ => draw_icon(dc, br, comp.symbol(), slot, C_WHITE),
        }
    };

    match act {
        CompactActivity::Music => {
            let side = (body_h - 6.0).clamp(14.0, 20.0);
            let art_r = rf(r.left + 1.0, cy - side * 0.5, r.left + 1.0 + side, cy + side * 0.5);
            draw_round_art(dc, br, art_r, media_art, media_tint);

            // Hover sobre a capa expande o título/artista
            if vs.hover_cover_since > 0.0 && now_ms - vs.hover_cover_since >= 280.0 && r.right - r.left > 190.0 {
                let tx = rf(art_r.right + 8.0, r.top, r.right - 32.0, r.bottom);
                let title_r = rf(tx.left, cy - 13.0, tx.right, cy + 1.0);
                let art_txt_r = rf(tx.left, cy - 0.5, tx.right, cy + 12.0);
                draw_text(dc, br, media_title, 10.5, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_LEADING, title_r, C_WHITE);
                draw_text(dc, br, media_artist, 9.0, DWRITE_FONT_WEIGHT_MEDIUM, DWRITE_TEXT_ALIGNMENT_LEADING, art_txt_r, C_TEXT2);
            }

            let eq_r = rf(r.right - 26.0, r.top, r.right, r.bottom);
            if vs.hover_bars {
                let sym = if media_playing { "pause.fill" } else { "play.fill" };
                draw_icon(dc, br, sym, box_around((eq_r.left + eq_r.right) * 0.5, cy, 11.0, 11.0), media_tint);
                vs.hits.push(VorsHit { id: VorsHitId::CompactMusicPlay, r: eq_r, arg: 0 });
            } else {
                draw_equalizer_7(dc, br, r.right - 13.0, cy, (body_h - 8.0).clamp(7.0, 15.0), media_tint, media_playing, now_s, reduce);
            }
        }
        CompactActivity::Timer => {
            if let Some(comp) = companion {
                draw_left_companion(dc, br, comp);
            } else {
                let sym = if vs.timer.finished {
                    "checkmark.circle"
                } else if vs.timer.paused {
                    "pause.circle"
                } else if vs.timer.mode == TimerMode::Stopwatch {
                    "stopwatch"
                } else {
                    "timer"
                };
                draw_icon(dc, br, sym, box_around(r.left + 10.0, cy, 13.5, 13.5), C_ORANGE);
            }
            let txt = vs.timer.compact_reading();
            draw_mono(dc, br, &txt, 12.5, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_TRAILING, rf(r.left + 24.0, r.top, r.right - 2.0, r.bottom), C_ORANGE);
        }
        CompactActivity::Downloads => {
            draw_icon(dc, br, "arrow.down.circle.fill", box_around(r.left + 10.0, cy, 13.5, 13.5), C_WHITE);
            let name = vs.downloads.iter().find(|d| d.active).or(vs.downloads.first()).map(|d| d.name.as_str()).unwrap_or("Download");
            let trunc = middle_truncate(name, (r.right - r.left - 86.0).max(40.0), 11.5, DWRITE_FONT_WEIGHT_MEDIUM);
            draw_text(dc, br, &trunc, 11.5, DWRITE_FONT_WEIGHT_MEDIUM, DWRITE_TEXT_ALIGNMENT_LEADING, rf(r.left + 22.0, r.top, r.right - 56.0, r.bottom), C_WHITE);
            let size_txt = vs.downloads.iter().find(|d| d.active).map(|d| fmt_bytes(d.size_bytes)).unwrap_or_else(|| "…".into());
            draw_mono(dc, br, &size_txt, 10.5, DWRITE_FONT_WEIGHT_MEDIUM, DWRITE_TEXT_ALIGNMENT_TRAILING, rf(r.right - 54.0, r.top, r.right - 2.0, r.bottom), C_TEXT2);
        }
        CompactActivity::Agents => {
            let alpha = breathing_alpha(now_ms, reduce);
            let (color, reading) = if let Some(res) = &vs.agents_summary {
                let first_c = res.provedores().next().map(|p| agent_color(p.titulo())).unwrap_or(C_AG_CLAUDE);
                let rate = res.taxa5();
                let r_txt = if rate >= 1.0 {
                    format!("{} tok/s", ia_uso::compacto(rate))
                } else if let Some(lim) = res.provedores().filter_map(|p| p.pior()).max_by(|a, b| a.usado.total_cmp(&b.usado)) {
                    if lim.zera_em > res.agora {
                        format!("{:.0}% · {}", lim.usado, ia_uso::tempo(lim.zera_em - res.agora))
                    } else {
                        format!("{:.0}%", lim.usado)
                    }
                } else {
                    let hoje: u64 = res.provedores().map(|p| p.hoje).sum();
                    ia_uso::compacto(hoje as f64)
                };
                (first_c, r_txt)
            } else {
                (C_AG_CLAUDE, "AI".into())
            };
            draw_icon(dc, br, "sparkles", box_around(r.left + 10.0, cy, 13.5, 13.5), with_alpha(color, alpha));
            draw_mono(dc, br, &reading, 12.0, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_TRAILING, rf(r.left + 24.0, r.top, r.right - 2.0, r.bottom), color);
        }
        CompactActivity::Calendar => {
            if let Some(comp) = companion {
                draw_left_companion(dc, br, comp);
            } else {
                br.SetColor(&C_CAL_TODAY);
                dc.FillEllipse(&ell(pt(r.left + 8.0, cy), 3.5, 3.5), br);
                br.SetColor(&col(1.0, 1.0, 1.0, 0.5));
                dc.DrawEllipse(&ell(pt(r.left + 8.0, cy), 4.0, 4.0), br, 0.6, None);
            }
            if let Some(ev) = next_upcoming_event(vs) {
                let now_min = super::pages::now_unix_minutes();
                let ongoing = ev.start_min <= now_min;
                let diff = if ongoing { ev.end_min - now_min } else { ev.start_min - now_min }.max(0);
                let time_txt = format!("{diff}m");
                let has_join = ev.meeting_url.is_some();
                let right_end = if has_join { r.right - 24.0 } else { r.right - 2.0 };
                draw_text(dc, br, &ev.title, 11.5, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_LEADING, rf(r.left + 18.0, r.top, right_end - 44.0, r.bottom), C_WHITE);
                draw_mono(
                    dc,
                    br,
                    &time_txt,
                    12.0,
                    DWRITE_FONT_WEIGHT_SEMI_BOLD,
                    DWRITE_TEXT_ALIGNMENT_TRAILING,
                    rf(right_end - 42.0, r.top, right_end, r.bottom),
                    if ongoing { C_MINT } else { C_WHITE },
                );
                if has_join {
                    let jc = pt(r.right - 10.0, cy);
                    br.SetColor(&col(1.0, 1.0, 1.0, 0.16));
                    dc.FillEllipse(&ell(jc, 10.0, 10.0), br);
                    draw_icon(dc, br, "video.fill", box_around(jc.x, jc.y, 10.0, 10.0), C_WHITE);
                }
            }
        }
        CompactActivity::KeepAwake => {
            let ka = vs.foto_keep_awake.clone().unwrap_or_else(manter_acordado::estado);
            draw_icon(dc, br, "cup.and.saucer.fill", box_around(r.left + 10.0, cy, 13.5, 13.5), C_YELLOW);
            let txt = manter_acordado::texto_curto(&ka);
            draw_mono(dc, br, &txt, 12.0, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_TRAILING, rf(r.left + 24.0, r.top, r.right - 2.0, r.bottom), C_YELLOW);
        }
        CompactActivity::Watch => {
            let w_st = vs.foto_watch.clone().unwrap_or_else(vigia_tela::estado);
            let hidden = w_st.situacao == vigia_tela::Situacao::Oculta;
            let alpha = if hidden { 0.65 } else { breathing_alpha(now_ms, reduce) };
            let sym = if hidden { "eye.slash" } else { "eye" };
            draw_icon(dc, br, sym, box_around(r.left + 10.0, cy, 13.5, 13.5), with_alpha(C_PURPLE, alpha));
            let label = if w_st.resumo.is_empty() { w_st.titulo.clone() } else { w_st.resumo.clone() };
            draw_mono(dc, br, &label, 11.5, DWRITE_FONT_WEIGHT_MEDIUM, DWRITE_TEXT_ALIGNMENT_TRAILING, rf(r.left + 24.0, r.top, r.right - 2.0, r.bottom), C_WHITE);
        }
    }
}

unsafe fn draw_activity_picker(
    dc: &ID2D1DeviceContext,
    br: &ID2D1SolidColorBrush,
    vs: &mut VorsState,
    surf: RectF,
    top_y: f32,
    acts: &[CompactActivity],
    primary: Option<CompactActivity>,
    companion: Option<CompactActivity>,
) {
    let cols = acts.len().min(3);
    let gap = 6.0f32;
    let pad_x = 18.0f32 + notch_shoulder_for(surf, &vs.cfg);
    let cw = ((surf.right - surf.left - 2.0 * pad_x - (cols - 1) as f32 * gap) / cols as f32).max(80.0);
    let ch = 32.0f32;
    for (idx, &act) in acts.iter().enumerate() {
        let col_i = idx % cols;
        let row_i = idx / cols;
        let x = surf.left + pad_x + col_i as f32 * (cw + gap);
        let y = top_y + row_i as f32 * (ch + gap);
        let r = rf(x, y, x + cw, y + ch);
        let selected = primary == Some(act);
        let hovered = vs.hover_hit == VorsHitId::ActivityChip && vs.hover_arg == act as i32;
        br.SetColor(&if selected {
            C_WHITE
        } else if hovered {
            col(1.0, 1.0, 1.0, 0.20)
        } else {
            col(1.0, 1.0, 1.0, 0.12)
        });
        dc.FillRoundedRectangle(&rr(r, 8.0, 8.0), br);
        let fg = if selected { C_BG } else { C_WHITE };
        draw_icon(dc, br, act.symbol(), box_around(r.left + 16.0, (r.top + r.bottom) * 0.5, 13.0, 13.0), fg);
        draw_text(dc, br, &act.label(), 11.5, DWRITE_FONT_WEIGHT_MEDIUM, DWRITE_TEXT_ALIGNMENT_LEADING, rf(r.left + 28.0, r.top, r.right - 8.0, r.bottom), fg);
        vs.hits.push(VorsHit { id: VorsHitId::ActivityChip, r, arg: act as i32 });
    }

    // Botão "+ Combinar" quando existe um par válido
    if let Some(p) = primary {
        if let Some(&cand) = acts.iter().find(|&&c| p.can_pair_with(c)) {
            let rows = acts.len().div_ceil(cols);
            let by = top_y + rows as f32 * (ch + gap) + 2.0;
            let br_rect = rf(surf.left + pad_x, by, surf.right - pad_x, by + 22.0);
            let comb_hov = vs.hover_hit == VorsHitId::ActivityCombine;
            if comb_hov {
                fill_squircle(dc, br, br_rect, 7.0, C_WASH);
            }
            let lbl = if let Some(comp) = companion {
                format!("{} + {} ✕", p.label(), comp.label())
            } else {
                format!("+ {} ({} + {})", tr("Combinar"), p.label(), cand.label())
            };
            draw_text(dc, br, &lbl, 11.0, DWRITE_FONT_WEIGHT_MEDIUM, DWRITE_TEXT_ALIGNMENT_CENTER, br_rect, if comb_hov { C_WHITE } else { col(1.0, 1.0, 1.0, 0.75) });
            vs.hits.push(VorsHit { id: VorsHitId::ActivityCombine, r: br_rect, arg: cand as i32 });
        }
    }
}

unsafe fn draw_notice(
    dc: &ID2D1DeviceContext,
    br: &ID2D1SolidColorBrush,
    vs: &mut VorsState,
    n: &VorsNotice,
    surf: RectF,
    body: RectF,
    media_art: Option<&ID2D1Bitmap>,
) {
    let cy = (body.top + body.bottom) * 0.5;
    if n.expanded && n.kind == NoticeKind::Notification {
        // Cartão expandido 400 pt ao descansar o ponteiro sobre um banner de notificação
        let pad = 20.0f32 + notch_shoulder_for(surf, &vs.cfg);
        let inner = rf(surf.left + pad, surf.top + 14.0, surf.right - pad, surf.bottom - 14.0);
        draw_icon(dc, br, "bell", box_around(inner.left + 13.0, inner.top + 13.0, 20.0, 20.0), C_WHITE);
        draw_text(dc, br, &n.title, 12.0, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_LEADING, rf(inner.left + 32.0, inner.top, inner.right - 30.0, inner.top + 24.0), col(1.0, 1.0, 1.0, 0.72));
        let close_r = rf(inner.right - 24.0, inner.top, inner.right, inner.top + 24.0);
        draw_icon_btn(dc, br, close_r, "xmark", false, vs.hover_hit == VorsHitId::NoticeClose, None);
        vs.hits.push(VorsHit { id: VorsHitId::NoticeClose, r: close_r, arg: 0 });

        draw_text_wrap(dc, br, &n.detail, 13.0, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_LEADING, rf(inner.left, inner.top + 32.0, inner.right, inner.bottom - 32.0), col(1.0, 1.0, 1.0, 0.86));
        let open_r = rf(inner.left, inner.bottom - 26.0, inner.left + 76.0, inner.bottom);
        draw_pill_btn(dc, br, open_r, &tr("Abrir"), C_CTL_SEL, C_WHITE, vs.hover_hit == VorsHitId::NoticeOpen);
        vs.hits.push(VorsHit { id: VorsHitId::NoticeOpen, r: open_r, arg: 0 });
        return;
    }

    if n.kind.is_level() {
        let lvl = n.level.unwrap_or(0.0).clamp(0.0, 1.0);
        let pct = (lvl * 100.0).round() as i32;
        let sym = if n.kind == NoticeKind::Volume && (n.muted || lvl <= 0.005) {
            "speaker.slash.fill"
        } else {
            n.symbol
        };
        let ic_col = if n.muted { C_RED } else { C_WHITE };
        draw_icon(dc, br, sym, box_around(body.left + 10.0, cy, 14.0, 14.0), ic_col);
        let bar_r = rf(body.left + 24.0, cy - 2.2, body.right - 38.0, cy + 2.2);
        draw_meter(dc, br, bar_r, if n.muted { 0.0 } else { lvl }, C_WHITE);
        draw_mono(dc, br, &format!("{pct}%"), 11.5, DWRITE_FONT_WEIGHT_MEDIUM, DWRITE_TEXT_ALIGNMENT_TRAILING, rf(body.right - 36.0, body.top, body.right - 2.0, body.bottom), C_WHITE);
        return;
    }

    if n.kind == NoticeKind::TrackChange {
        draw_round_art(dc, br, box_around(body.left + 10.0, cy, 16.0, 16.0), media_art, n.tint);
        draw_text(dc, br, &n.title, 11.5, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_LEADING, rf(body.left + 24.0, body.top, body.right - 4.0, body.bottom), C_WHITE);
    } else {
        draw_icon(dc, br, n.symbol, box_around(body.left + 10.0, cy, 14.0, 14.0), n.tint);
        let has_detail = !n.detail.is_empty();
        if has_detail {
            let tw = measure_text_w(&n.title, 11.5, DWRITE_FONT_WEIGHT_SEMI_BOLD).min((body.right - body.left) * 0.45);
            draw_text(dc, br, &n.title, 11.5, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_LEADING, rf(body.left + 24.0, body.top, body.left + 24.0 + tw + 4.0, body.bottom), C_WHITE);
            draw_text(dc, br, &n.detail, 11.5, DWRITE_FONT_WEIGHT_MEDIUM, DWRITE_TEXT_ALIGNMENT_LEADING, rf(body.left + 32.0 + tw, body.top, body.right - 4.0, body.bottom), col(1.0, 1.0, 1.0, 0.68));
        } else {
            draw_text(dc, br, &n.title, 12.0, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_LEADING, rf(body.left + 24.0, body.top, body.right - 4.0, body.bottom), C_WHITE);
        }
    }
    vs.hits.push(VorsHit { id: VorsHitId::NoticeBody, r: body, arg: 0 });
}

pub unsafe fn draw_round_art(
    dc: &ID2D1DeviceContext,
    br: &ID2D1SolidColorBrush,
    r: RectF,
    art: Option<&ID2D1Bitmap>,
    tint: Cor,
) {
    let rad = (r.bottom - r.top) * 0.5;
    if let Some(bmp) = art {
        if let Ok(geo) = crate::ui::d2d().CreateRoundedRectangleGeometry(&rr(r, rad, rad)) {
            let lp = D2D1_LAYER_PARAMETERS1 {
                contentBounds: r,
                geometricMask: std::mem::ManuallyDrop::new(Some(comum::windows::core::Interface::cast(&geo).unwrap())),
                maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                maskTransform: comum::mat::ident(),
                opacity: 1.0,
                opacityBrush: std::mem::ManuallyDrop::new(None),
                layerOptions: D2D1_LAYER_OPTIONS1_NONE,
            };
            dc.PushLayer(&lp, None);
            dc.DrawBitmap(bmp, Some(&r), 1.0, D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, None, None);
            dc.PopLayer();
            let _ = std::mem::ManuallyDrop::into_inner(lp.geometricMask);
            return;
        }
    }
    br.SetColor(&with_alpha(tint, 0.25));
    dc.FillRoundedRectangle(&rr(r, rad, rad), br);
    draw_icon(dc, br, "music.note", box_around((r.left + r.right) * 0.5, (r.top + r.bottom) * 0.5, rad * 1.1, rad * 1.1), tint);
}

pub fn read_battery() -> (i32, bool) {
    let mut ps = SYSTEM_POWER_STATUS::default();
    if unsafe { GetSystemPowerStatus(&mut ps).is_ok() } && ps.BatteryFlag & 128 == 0 && ps.BatteryLifePercent <= 100 {
        (ps.BatteryLifePercent as i32, ps.ACLineStatus == 1)
    } else {
        (100, true)
    }
}
