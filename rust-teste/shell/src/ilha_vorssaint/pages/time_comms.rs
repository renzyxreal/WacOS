//! Módulos de tempo e comunicação do modo Vorssaint:
//! - Timer (Regressivo com régua arrastável 1–180m, Cronômetro, Pomodoro, relógio gigante 62 pt thin)
//! - Calendário (faixa semanal 52 pt + grade mensal alternável + agenda com barras coloridas e Entrar)
//! - Notificações (bandeja de cartões 240 pt com abrir, descartar e limpar com confirmação)
use comum::windows::Win32::Graphics::Direct2D::*;
use comum::windows::Win32::Graphics::DirectWrite::*;
use comum::{col, ell, pt, rf, rr, tr, RectF};

use super::super::components::*;
use super::super::model::*;

// ================= 11. TIMER (REGRESSIVO + CRONÔMETRO + POMODORO)
pub unsafe fn draw_timer(
    dc: &ID2D1DeviceContext,
    br: &ID2D1SolidColorBrush,
    vs: &mut VorsState,
    band: RectF,
    page: RectF,
) {
    let cy = (band.top + band.bottom) * 0.5;
    if vs.timer.running || vs.timer.finished {
        // Banda em execução: fase + ciclo à esquerda, X parar à direita
        let phase_lbl = match vs.timer.mode {
            TimerMode::Countdown => tr("Timer"),
            TimerMode::Stopwatch => tr("Cronômetro"),
            TimerMode::Pomodoro => match vs.timer.pomo_phase {
                PomodoroPhase::Focus => format!("{} · {}/{}", tr("Foco"), vs.timer.pomo_current_cycle, vs.timer.pomo_cycles),
                PomodoroPhase::ShortBreak => tr("Pausa curta"),
                PomodoroPhase::LongBreak => tr("Pausa longa"),
            },
        };
        draw_text(dc, br, &phase_lbl, 13.0, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_LEADING, rf(band.left + 2.0, band.top, band.right - 72.0, band.bottom), C_ORANGE);

        let stop_r = rf(band.right - 28.0, cy - 14.0, band.right, cy + 14.0);
        draw_icon_btn(dc, br, stop_r, "xmark", false, vs.hover_hit == VorsHitId::TimerStop, None);
        vs.hits.push(VorsHit { id: VorsHitId::TimerStop, r: stop_r, arg: 0 });

        if vs.timer.mode == TimerMode::Pomodoro {
            let next_r = rf(stop_r.left - 34.0, cy - 14.0, stop_r.left - 6.0, cy + 14.0);
            draw_icon_btn(dc, br, next_r, "forward.fill", false, vs.hover_hit == VorsHitId::TimerNextPhase, Some(C_ORANGE));
            vs.hits.push(VorsHit { id: VorsHitId::TimerNextPhase, r: next_r, arg: 0 });
        }

        // Corpo em execução: círculo laranja 52 pt (pausar/retomar) + relógio gigante 62 pt thin tabular
        let pcy = (page.top + page.bottom) * 0.5;
        let btn_c = pt(page.left + 32.0, pcy);
        let btn_r = box_around(btn_c.x, btn_c.y, 52.0, 52.0);
        br.SetColor(&with_alpha(C_ORANGE, if vs.hover_hit == VorsHitId::TimerPause { 0.38 } else { 0.28 }));
        dc.FillEllipse(&ell(btn_c, 26.0, 26.0), br);
        let play_sym = if vs.timer.paused || vs.timer.finished { "play.fill" } else { "pause.fill" };
        draw_icon(dc, br, play_sym, box_around(btn_c.x, btn_c.y, 22.0, 22.0), C_ORANGE);
        vs.hits.push(VorsHit { id: if vs.timer.finished { VorsHitId::TimerStart } else { VorsHitId::TimerPause }, r: btn_r, arg: 0 });

        let clock = vs.timer.display_clock();
        let sz = if clock.len() > 5 { 46.0 } else { 60.0 };
        draw_mono(
            dc,
            br,
            &clock,
            sz,
            DWRITE_FONT_WEIGHT_THIN,
            DWRITE_TEXT_ALIGNMENT_TRAILING,
            rf(btn_r.right + 12.0, page.top, page.right - 4.0, page.bottom),
            C_ORANGE,
        );
        return;
    }

    // Banda em configuração: 3 abas com sublinhado laranja 2 pt + pílula Iniciar
    let start_w = 66.0f32;
    let start_r = rf(band.right - start_w, cy - 14.0, band.right, cy + 14.0);
    let tabs_limit = start_r.left - 8.0;
    let tabs = [tr("Regressivo"), tr("Cronômetro"), "Pomodoro".into()];
    let tight = tabs_limit - band.left < 244.0;
    let tab_pt = if tight { 11.0 } else { 12.0 };
    let tab_gap = if tight { 6.0 } else { 10.0 };
    let mut tx = band.left;
    for (i, lbl) in tabs.iter().enumerate() {
        let w_ = measure_text_w(lbl, tab_pt, DWRITE_FONT_WEIGHT_MEDIUM) + 8.0;
        let max_r = (tx + w_).min(tabs_limit);
        if max_r <= tx + 16.0 {
            break;
        }
        let r = rf(tx, band.top, max_r, band.bottom);
        let sel = vs.timer.mode as usize == i;
        let hov = vs.hover_hit == VorsHitId::TimerTab && vs.hover_arg == i as i32;
        if hov && !sel {
            fill_squircle(dc, br, rf(r.left, cy - 12.0, r.right, cy + 12.0), 7.0, C_WASH);
        }
        draw_text(dc, br, lbl, tab_pt, DWRITE_FONT_WEIGHT_MEDIUM, DWRITE_TEXT_ALIGNMENT_CENTER, r, if sel { C_WHITE } else if hov { col(1.0, 1.0, 1.0, 0.85) } else { col(1.0, 1.0, 1.0, 0.5) });
        if sel {
            br.SetColor(&C_ORANGE);
            dc.FillRoundedRectangle(&rr(rf(r.left + 2.0, r.bottom - 4.0, r.right - 2.0, r.bottom - 2.0), 1.0, 1.0), br);
        }
        vs.hits.push(VorsHit { id: VorsHitId::TimerTab, r, arg: i as i32 });
        tx = max_r + tab_gap;
    }

    draw_pill_btn(dc, br, start_r, &tr("Iniciar"), with_alpha(C_ORANGE, 0.20), C_ORANGE, vs.hover_hit == VorsHitId::TimerStart);
    vs.hits.push(VorsHit { id: VorsHitId::TimerStart, r: start_r, arg: 0 });

    match vs.timer.mode {
        TimerMode::Countdown => {
            // Régua horizontal arrastável (1..180 min, 14 pt por minuto, barras 4x38 r2) + relógio 26 thin laranja
            let clock_w = 92.0f32;
            let ruler_r = rf(page.left, page.top + 4.0, page.right - clock_w - 8.0, page.top + 86.0);
            draw_timer_ruler(dc, br, ruler_r, vs.timer.selected_minutes);
            vs.hits.push(VorsHit { id: VorsHitId::TimerRuler, r: ruler_r, arg: 0 });

            let txt = format!("{:02}:00", vs.timer.selected_minutes);
            draw_mono(dc, br, &txt, 26.0, DWRITE_FONT_WEIGHT_THIN, DWRITE_TEXT_ALIGNMENT_TRAILING, rf(ruler_r.right + 4.0, page.top + 14.0, page.right, page.top + 74.0), C_ORANGE);
        }
        TimerMode::Stopwatch => {
            draw_mono(dc, br, "00:00", 54.0, DWRITE_FONT_WEIGHT_THIN, DWRITE_TEXT_ALIGNMENT_CENTER, page, C_ORANGE);
        }
        TimerMode::Pomodoro => {
            let txt = format!("{:02}:00", vs.timer.pomo_focus_min);
            draw_mono(dc, br, &txt, 46.0, DWRITE_FONT_WEIGHT_THIN, DWRITE_TEXT_ALIGNMENT_CENTER, rf(page.left, page.top, page.right, page.top + 74.0), C_ORANGE);
            let row_y = page.top + 82.0;
            let presets = [
                (tr("Foco"), format!("{}m", vs.timer.pomo_focus_min)),
                (tr("Pausa curta"), format!("{}m", vs.timer.pomo_short_min)),
                (tr("Pausa longa"), format!("{}m", vs.timer.pomo_long_min)),
                (tr("Ciclos"), format!("{}×", vs.timer.pomo_cycles)),
            ];
            let cw = (page.right - page.left - 24.0) / 4.0;
            for (i, (k, v)) in presets.iter().enumerate() {
                let x = page.left + i as f32 * (cw + 8.0);
                let r = rf(x, row_y, x + cw, row_y + 44.0);
                fill_squircle(dc, br, r, 10.0, if vs.hover_hit == VorsHitId::TimerPomoPreset && vs.hover_arg == i as i32 { C_CTL_SEL } else { C_CTL });
                draw_text(dc, br, k, 9.5, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_CENTER, rf(r.left, r.top + 4.0, r.right, r.top + 19.0), C_TEXT2);
                draw_mono(dc, br, v, 12.5, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_CENTER, rf(r.left, r.top + 20.0, r.right, r.bottom - 4.0), C_ORANGE);
                vs.hits.push(VorsHit { id: VorsHitId::TimerPomoPreset, r, arg: i as i32 });
            }
        }
    }
}

unsafe fn draw_timer_ruler(dc: &ID2D1DeviceContext, br: &ID2D1SolidColorBrush, r: RectF, selected_min: i32) {
    let cx = (r.left + r.right) * 0.5;
    let step = 14.0f32;
    let half_ticks = ((r.right - r.left) / step * 0.55).ceil() as i32 + 1;
    dc.PushAxisAlignedClip(&r, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
    for d in -half_ticks..=half_ticks {
        let m = selected_min + d;
        if !(1..=180).contains(&m) {
            continue;
        }
        let x = cx + d as f32 * step;
        let edge_fade = (1.0 - ((x - cx).abs() / ((r.right - r.left) * 0.52)).powi(2)).clamp(0.08, 1.0);
        let major = m == 1 || m % 5 == 0;
        let past = m > selected_min;
        let alpha = (if past { 0.35 } else { 0.90 }) * edge_fade;
        let th = if major { 36.0 } else { 22.0 };
        let bar_y = r.top + 20.0 + (36.0 - th) * 0.5;
        br.SetColor(&if m == selected_min { C_ORANGE } else { col(1.0, 1.0, 1.0, alpha) });
        dc.FillRoundedRectangle(&rr(rf(x - 1.8, bar_y, x + 1.8, bar_y + th), 1.8, 1.8), br);
        if major {
            draw_mono(dc, br, &m.to_string(), 11.0, DWRITE_FONT_WEIGHT_MEDIUM, DWRITE_TEXT_ALIGNMENT_CENTER, rf(x - 16.0, r.top, x + 16.0, r.top + 16.0), col(1.0, 1.0, 1.0, alpha));
        }
    }
    // Ponteiro laranja na base
    br.SetColor(&C_ORANGE);
    dc.FillEllipse(&ell(pt(cx, r.bottom - 8.0), 3.2, 3.2), br);
    dc.PopAxisAlignedClip();
}

// ================= 9. CALENDÁRIO (FAIXA SEMANAL / GRADE MENSAL + AGENDA)
pub unsafe fn draw_calendar(
    dc: &ID2D1DeviceContext,
    br: &ID2D1SolidColorBrush,
    vs: &mut VorsState,
    band: RectF,
    page: RectF,
) {
    let cy = (band.top + band.bottom) * 0.5;
    let months = ["Jan", "Fev", "Mar", "Abr", "Mai", "Jun", "Jul", "Ago", "Set", "Out", "Nov", "Dez"];
    let m_name = tr(months[(vs.cal_month.saturating_sub(1) as usize).min(11)]);
    let title = format!("{m_name} {}", vs.cal_year);
    let tw = measure_text_w(&title, 13.0, DWRITE_FONT_WEIGHT_SEMI_BOLD) + 22.0;
    let mt_r = rf(band.left, cy - 14.0, band.left + tw, cy + 14.0);
    if vs.cal_show_month_grid || vs.hover_hit == VorsHitId::CalMonthToggle {
        fill_squircle(dc, br, mt_r, 9.0, if vs.cal_show_month_grid { C_CTL_SEL } else { C_WASH });
    }
    draw_text(dc, br, &title, 13.0, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_CENTER, mt_r, C_WHITE);
    vs.hits.push(VorsHit { id: VorsHitId::CalMonthToggle, r: mt_r, arg: 0 });

    // Controles à direita: < · Hoje · > · Abrir app
    let open_r = rf(band.right - 28.0, cy - 14.0, band.right, cy + 14.0);
    let next_r = rf(open_r.left - 32.0, cy - 14.0, open_r.left - 4.0, cy + 14.0);
    let today_r = rf(next_r.left - 32.0, cy - 14.0, next_r.left - 4.0, cy + 14.0);
    let prev_r = rf(today_r.left - 32.0, cy - 14.0, today_r.left - 4.0, cy + 14.0);
    for (id, r, sym) in [
        (VorsHitId::CalPrev, prev_r, "chevron.left"),
        (VorsHitId::CalToday, today_r, "circle.circle"),
        (VorsHitId::CalNext, next_r, "chevron.right"),
        (VorsHitId::CalOpenApp, open_r, "arrow.up.forward.app"),
    ] {
        draw_icon_btn(dc, br, r, sym, false, vs.hover_hit == id, None);
        vs.hits.push(VorsHit { id, r, arg: 0 });
    }

    let today = local_today_days();
    let dows: [String; 7] = ["Dom", "Seg", "Ter", "Qua", "Qui", "Sex", "Sáb"]
        .map(|k| tr(k).chars().next().map(|c| c.to_string()).unwrap_or_else(|| k[..1].into()));

    let agenda_r = if vs.cal_show_month_grid {
        // Layout lado a lado: grade mensal 196 pt + divisor + agenda
        let grid_w = 196.0f32.min((page.right - page.left) * 0.45);
        let gr = rf(page.left, page.top, page.left + grid_w, page.bottom);
        let cw = grid_w / 7.0;
        for (i, d) in dows.iter().enumerate() {
            draw_text(dc, br, d, 9.5, DWRITE_FONT_WEIGHT_MEDIUM, DWRITE_TEXT_ALIGNMENT_CENTER, rf(gr.left + i as f32 * cw, gr.top, gr.left + (i + 1) as f32 * cw, gr.top + 16.0), C_TEXT3);
        }
        let first_day = ymd_to_days(vs.cal_year, vs.cal_month, 1);
        let start_wd = weekday_of_days(first_day) as usize;
        let dim = days_in_month(vs.cal_year, vs.cal_month);
        let row_h = ((gr.bottom - gr.top - 20.0) / 6.0).clamp(24.0, 34.0);
        for d in 1..=dim {
            let slot = start_wd + (d - 1) as usize;
            let col_i = slot % 7;
            let row_i = slot / 7;
            let day_id = first_day + (d - 1) as i64;
            let cx = gr.left + (col_i as f32 + 0.5) * cw;
            let cy_d = gr.top + 20.0 + (row_i as f32 + 0.5) * row_h;
            draw_cal_day_cell(dc, br, vs, cx, cy_d, d, day_id, today);
        }
        br.SetColor(&C_HAIR);
        dc.FillRectangle(&rf(gr.right + 8.0, page.top + 4.0, gr.right + 9.0, page.bottom - 4.0), br);
        rf(gr.right + 18.0, page.top, page.right, page.bottom)
    } else {
        // Faixa semanal (52 pt) + agenda abaixo
        let week_r = rf(page.left, page.top, page.right, page.top + 52.0);
        let wd = weekday_of_days(vs.cal_selected_day) as i64;
        let sun = vs.cal_selected_day - wd;
        let cw = (week_r.right - week_r.left) / 7.0;
        for i in 0..7i64 {
            let day_id = sun + i;
            let (_, _, dom) = days_to_ymd(day_id);
            let cx = week_r.left + (i as f32 + 0.5) * cw;
            draw_text(dc, br, &dows[i as usize], 9.5, DWRITE_FONT_WEIGHT_MEDIUM, DWRITE_TEXT_ALIGNMENT_CENTER, rf(cx - 14.0, week_r.top, cx + 14.0, week_r.top + 14.0), C_TEXT3);
            draw_cal_day_cell(dc, br, vs, cx, week_r.top + 32.0, dom, day_id, today);
        }
        rf(page.left, week_r.bottom + 10.0, page.right, page.bottom)
    };

    // Agenda do dia selecionado
    let day_start_min = vs.cal_selected_day * 1440;
    let day_end_min = day_start_min + 1440;
    let now_min = super::now_unix_minutes();
    let mut day_events: Vec<(usize, CalEvent)> = vs
        .cal_events
        .iter()
        .enumerate()
        .filter(|(_, e)| e.end_min > day_start_min && e.start_min < day_end_min)
        .map(|(i, e)| (i, e.clone()))
        .collect();
    if day_events.is_empty() {
        draw_empty_state(dc, br, agenda_r, "calendar", &tr("Sem eventos neste dia"));
        return;
    }

    let palette = [C_BLUE, C_RED, C_ORANGE, C_GREEN, C_PURPLE, C_YELLOW, col(0.67, 0.56, 0.41, 1.0)];
    let card_h = 54.0f32;
    let gap = 8.0f32;
    let max_cs = (day_events.len() as f32 * (card_h + gap) - gap - (agenda_r.bottom - agenda_r.top)).max(0.0);
    vs.cal_scroll = vs.cal_scroll.clamp(0.0, max_cs);
    dc.PushAxisAlignedClip(&agenda_r, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
    for (idx, (orig_i, ev)) in day_events.drain(..).enumerate() {
        let y = agenda_r.top + idx as f32 * (card_h + gap) - vs.cal_scroll;
        if y + card_h < agenda_r.top || y > agenda_r.bottom {
            continue;
        }
        let r = rf(agenda_r.left, y, agenda_r.right, y + card_h);
        let c = palette[ev.color.rem_euclid(7) as usize];
        let ongoing = !ev.all_day && ev.start_min <= now_min && ev.end_min > now_min;
        fill_squircle(dc, br, r, 11.0, with_alpha(c, if ongoing { 0.20 } else { 0.11 }));
        stroke_squircle(dc, br, r, 11.0, 0.7, col(1.0, 1.0, 1.0, 0.06));
        br.SetColor(&c);
        dc.FillRoundedRectangle(&rr(rf(r.left + 6.0, r.top + 8.0, r.left + 9.0, r.bottom - 8.0), 1.5, 1.5), br);

        let right_lim = if ev.meeting_url.is_some() { r.right - 66.0 } else { r.right - 10.0 };
        draw_text(dc, br, &ev.title, 12.5, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_LEADING, rf(r.left + 16.0, r.top + 7.0, right_lim, r.top + 27.0), C_WHITE);
        let time_str = if ev.all_day {
            tr("Dia inteiro")
        } else {
            let sm = ev.start_min.rem_euclid(1440);
            let em = ev.end_min.rem_euclid(1440);
            format!("{:02}:{:02} – {:02}:{:02}", sm / 60, sm % 60, em / 60, em % 60)
        };
        let badge = if ongoing { format!("{} · {time_str}", tr("Agora")) } else { time_str };
        draw_mono(dc, br, &badge, 10.5, DWRITE_FONT_WEIGHT_MEDIUM, DWRITE_TEXT_ALIGNMENT_LEADING, rf(r.left + 16.0, r.top + 28.0, right_lim, r.bottom - 6.0), if ongoing { C_MINT } else { col(1.0, 1.0, 1.0, 0.72) });

        if ev.meeting_url.is_some() {
            let jr = rf(r.right - 60.0, r.top + 14.0, r.right - 8.0, r.bottom - 14.0);
            draw_pill_btn(dc, br, jr, &tr("Entrar"), with_alpha(C_MINT, 0.22), C_MINT, vs.hover_hit == VorsHitId::CalJoin && vs.hover_arg == orig_i as i32);
            if let Some(cr) = super::clip_hit(jr, agenda_r) {
                vs.hits.push(VorsHit { id: VorsHitId::CalJoin, r: cr, arg: orig_i as i32 });
            }
        }
    }
    dc.PopAxisAlignedClip();
}

unsafe fn draw_cal_day_cell(
    dc: &ID2D1DeviceContext,
    br: &ID2D1SolidColorBrush,
    vs: &mut VorsState,
    cx: f32,
    cy: f32,
    dom: u32,
    day_id: i64,
    today: i64,
) {
    let is_today = day_id == today;
    let is_sel = day_id == vs.cal_selected_day;
    let r = box_around(cx, cy, 26.0, 26.0);
    if is_sel {
        br.SetColor(&if is_today { C_CAL_TODAY } else { C_WHITE });
        dc.FillEllipse(&ell(pt(cx, cy), 13.0, 13.0), br);
    } else if is_today {
        br.SetColor(&with_alpha(C_CAL_TODAY, 0.25));
        dc.FillEllipse(&ell(pt(cx, cy), 13.0, 13.0), br);
    } else if vs.hover_hit == VorsHitId::CalDay && vs.hover_arg == day_id as i32 {
        br.SetColor(&C_WASH);
        dc.FillEllipse(&ell(pt(cx, cy), 13.0, 13.0), br);
    }
    let fg = if is_sel && !is_today { C_BG } else if is_today { C_WHITE } else { col(1.0, 1.0, 1.0, 0.88) };
    draw_mono(dc, br, &dom.to_string(), 11.5, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_CENTER, r, fg);

    // Pontinho de evento abaixo do dia
    let d0 = day_id * 1440;
    let d1 = d0 + 1440;
    let has_ev = vs.cal_events.iter().any(|e| e.end_min > d0 && e.start_min < d1);
    if has_ev {
        br.SetColor(&if is_sel { C_WHITE } else { C_BLUE });
        dc.FillEllipse(&ell(pt(cx, cy + 16.0), 1.8, 1.8), br);
    }
    vs.hits.push(VorsHit { id: VorsHitId::CalDay, r, arg: day_id as i32 });
}

// ================= 10. NOTIFICAÇÕES
pub unsafe fn draw_notifications(
    dc: &ID2D1DeviceContext,
    br: &ID2D1SolidColorBrush,
    vs: &mut VorsState,
    band: RectF,
    page: RectF,
) {
    let cy = (band.top + band.bottom) * 0.5;
    if !vs.notifs.is_empty() {
        if vs.notifs_confirm_clear {
            let cf = rf(band.right - 92.0, cy - 13.0, band.right, cy + 13.0);
            draw_pill_btn(dc, br, cf, &tr("Confirmar?"), with_alpha(C_RED, 0.25), C_RED, vs.hover_hit == VorsHitId::NotifClearAll);
            vs.hits.push(VorsHit { id: VorsHitId::NotifClearAll, r: cf, arg: 0 });
        } else {
            let tr_r = rf(band.right - 28.0, cy - 14.0, band.right, cy + 14.0);
            draw_icon_btn(dc, br, tr_r, "trash", false, vs.hover_hit == VorsHitId::NotifClearAll, None);
            vs.hits.push(VorsHit { id: VorsHitId::NotifClearAll, r: tr_r, arg: 0 });
        }
    }

    if vs.notifs.is_empty() {
        let msg = if vs.notifs_access == 0 {
            tr("Ative o acesso a notificações nas Configurações do Windows")
        } else {
            tr("Nenhuma notificação")
        };
        draw_empty_state(dc, br, page, "bell", &msg);
        return;
    }

    let cw = ((page.right - page.left - 8.0) * 0.5).clamp(190.0, 260.0);
    let ch = 92.0f32;
    let gap = 8.0f32;
    let list = vs.notifs.clone();
    let total_rows = list.len().div_ceil(2);
    let max_ns = (total_rows as f32 * (ch + gap) - gap - (page.bottom - page.top)).max(0.0);
    vs.notifs_scroll = vs.notifs_scroll.clamp(0.0, max_ns);
    dc.PushAxisAlignedClip(&page, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
    for (i, n) in list.iter().enumerate() {
        let c = i % 2;
        let row = i / 2;
        let x = page.left + c as f32 * (cw + gap);
        let y = page.top + row as f32 * (ch + gap) - vs.notifs_scroll;
        if y + ch < page.top || y > page.bottom {
            continue;
        }
        let r = rf(x, y, x + cw, y + ch);
        let n_hov = (vs.hover_hit == VorsHitId::NotifOpen || vs.hover_hit == VorsHitId::NotifDismiss) && vs.hover_arg == i as i32;
        fill_squircle(dc, br, r, 14.0, if n_hov { C_CTL_SEL } else { col(1.0, 1.0, 1.0, 0.06) });
        draw_icon(dc, br, "bell", box_around(r.left + 18.0, r.top + 18.0, 13.0, 13.0), C_TEXT2);
        draw_text(dc, br, &n.app, 10.5, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_LEADING, rf(r.left + 30.0, r.top + 10.0, r.right - 56.0, r.top + 26.0), C_TEXT2);

        let dis_r = box_around(r.right - 18.0, r.top + 18.0, 22.0, 22.0);
        let opn_r = box_around(r.right - 42.0, r.top + 18.0, 22.0, 22.0);
        draw_icon_btn(dc, br, opn_r, "arrow.up.forward.app", false, vs.hover_hit == VorsHitId::NotifOpen && vs.hover_arg == i as i32, None);
        draw_icon_btn(dc, br, dis_r, "xmark", false, vs.hover_hit == VorsHitId::NotifDismiss && vs.hover_arg == i as i32, None);

        draw_text(dc, br, &n.title, 12.0, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_LEADING, rf(r.left + 12.0, r.top + 28.0, r.right - 12.0, r.top + 45.0), C_WHITE);
        draw_text_wrap(dc, br, &n.body, 11.0, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_LEADING, rf(r.left + 12.0, r.top + 46.0, r.right - 12.0, r.bottom - 8.0), col(1.0, 1.0, 1.0, 0.78));

        if let Some(cr) = super::clip_hit(rf(r.left, r.top + 28.0, r.right, r.bottom), page) {
            vs.hits.push(VorsHit { id: VorsHitId::NotifOpen, r: cr, arg: i as i32 });
        }
        if let Some(cr) = super::clip_hit(opn_r, page) {
            vs.hits.push(VorsHit { id: VorsHitId::NotifOpen, r: cr, arg: i as i32 });
        }
        if let Some(cr) = super::clip_hit(dis_r, page) {
            vs.hits.push(VorsHit { id: VorsHitId::NotifDismiss, r: cr, arg: i as i32 });
        }
    }
    dc.PopAxisAlignedClip();
}
