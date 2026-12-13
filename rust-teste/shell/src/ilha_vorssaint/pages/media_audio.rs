//! Módulos de mídia e áudio do modo Vorssaint: Controles (Home), Mixer e Música.
use comum::windows::core::Interface;
use comum::windows::Win32::Graphics::Direct2D::*;
use comum::windows::Win32::Graphics::DirectWrite::*;
use comum::{col, ell, mat, pt, rf, tr, Cor, RectF};

use crate::{anim, manter_acordado};
use super::super::components::*;
use super::super::model::*;

// ================= 1. CONTROLES (HOME)
pub unsafe fn draw_controls(
    dc: &ID2D1DeviceContext,
    br: &ID2D1SolidColorBrush,
    vs: &mut VorsState,
    band: RectF,
    page: RectF,
    media_title: &str,
    media_artist: &str,
    media_has: bool,
    media_playing: bool,
    media_tint: Cor,
    media_art: Option<&ID2D1Bitmap>,
) {
    // Banda superior: Volume (com mudo + saída) e Brilho lado a lado
    let bw = (band.right - band.left).max(80.0);
    let half = (bw - 12.0) * 0.5;
    let cy = (band.top + band.bottom) * 0.5;

    // Volume à esquerda
    let vr = rf(band.left, cy - 14.0, band.left + half, cy + 14.0);
    let mute_r = rf(vr.left, vr.top + 3.0, vr.left + 22.0, vr.bottom - 3.0);
    if vs.hover_hit == VorsHitId::CtrlVolMute {
        fill_squircle(dc, br, mute_r, 6.0, C_WASH);
    }
    let vol_sym = if vs.audio.mudo_saida || vs.audio.vol_saida <= 0.005 {
        "speaker.slash.fill"
    } else {
        "speaker.wave.2.fill"
    };
    draw_icon(
        dc,
        br,
        vol_sym,
        box_around((mute_r.left + mute_r.right) * 0.5, cy, 13.0, 13.0),
        if vs.audio.mudo_saida { C_RED } else { C_WHITE },
    );
    vs.hits.push(VorsHit { id: VorsHitId::CtrlVolMute, r: mute_r, arg: 0 });

    let out_r = rf(vr.right - 18.0, vr.top + 2.0, vr.right, vr.bottom - 2.0);
    if vs.hover_hit == VorsHitId::CtrlVolOutput {
        fill_squircle(dc, br, out_r, 6.0, C_WASH);
    }
    draw_icon(dc, br, "chevron.down", box_around((out_r.left + out_r.right) * 0.5, cy, 9.5, 9.5), if vs.hover_hit == VorsHitId::CtrlVolOutput { C_WHITE } else { C_TEXT2 });
    vs.hits.push(VorsHit { id: VorsHitId::CtrlVolOutput, r: out_r, arg: 0 });

    let vsl_r = rf(mute_r.right + 4.0, vr.top + 2.0, out_r.left - 4.0, vr.bottom - 2.0);
    draw_level_slider(
        dc,
        br,
        vsl_r,
        if vs.audio.mudo_saida { 0.0 } else { vs.audio.vol_saida },
        C_WHITE,
        vs.hover_hit == VorsHitId::CtrlVolSlider,
    );
    vs.hits.push(VorsHit { id: VorsHitId::CtrlVolSlider, r: vsl_r, arg: 0 });

    // Brilho à direita
    let br_r = rf(band.left + half + 12.0, cy - 14.0, band.right, cy + 14.0);
    draw_icon(dc, br, "sun.max.fill", box_around(br_r.left + 10.0, cy, 13.0, 13.0), C_WHITE);
    let bsl_r = rf(br_r.left + 24.0, br_r.top + 2.0, br_r.right, br_r.bottom - 2.0);
    draw_level_slider(dc, br, bsl_r, vs.brightness_val, C_WHITE, vs.hover_hit == VorsHitId::CtrlBriSlider);
    vs.hits.push(VorsHit { id: VorsHitId::CtrlBriSlider, r: bsl_r, arg: 0 });

    // Cartão de música (76 pt, squircle r18)
    let card_h = 76.0f32;
    let card = rf(page.left, page.top, page.right, page.top + card_h);
    fill_squircle(dc, br, card, 18.0, C_CTL);
    let art_r = rf(card.left + 12.0, card.top + 10.0, card.left + 68.0, card.top + 66.0);
    draw_squircle_art(dc, br, art_r, 10.6, media_art, if media_has { media_tint } else { C_TEXT3 }, media_has);

    let txt_r = rf(art_r.right + 12.0, card.top + 14.0, card.right - 122.0, card.bottom - 14.0);
    let title = if media_has && !media_title.is_empty() { media_title } else { &tr("Nada tocando") };
    draw_text(
        dc,
        br,
        title,
        13.0,
        DWRITE_FONT_WEIGHT_SEMI_BOLD,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        rf(txt_r.left, txt_r.top + 4.0, txt_r.right, txt_r.top + 24.0),
        if media_has { C_WHITE } else { C_TEXT2 },
    );
    if media_has && !media_artist.is_empty() {
        draw_text(
            dc,
            br,
            media_artist,
            11.0,
            DWRITE_FONT_WEIGHT_NORMAL,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            rf(txt_r.left, txt_r.top + 24.0, txt_r.right, txt_r.bottom),
            C_TEXT2,
        );
    }

    // Controles de transporte no cartão (36x36)
    let t_cy = (card.top + card.bottom) * 0.5;
    let next_r = box_around(card.right - 22.0, t_cy, 32.0, 32.0);
    let play_r = box_around(card.right - 60.0, t_cy, 36.0, 36.0);
    let prev_r = box_around(card.right - 98.0, t_cy, 32.0, 32.0);
    for (id, r, sym, sz) in [
        (VorsHitId::CtrlMusicPrev, prev_r, "backward.fill", 15.0),
        (VorsHitId::CtrlMusicPlay, play_r, if media_playing { "pause.fill" } else { "play.fill" }, 20.0),
        (VorsHitId::CtrlMusicNext, next_r, "forward.fill", 15.0),
    ] {
        if vs.hover_hit == id {
            fill_squircle(dc, br, r, 10.0, C_WASH);
        }
        draw_icon(dc, br, sym, box_around((r.left + r.right) * 0.5, t_cy, sz, sz), C_WHITE);
        vs.hits.push(VorsHit { id, r, arg: 0 });
    }

    // Rail de atalhos rápidos (círculos de 40 pt, estilo Vorssaint)
    let rail_top = card.bottom + 12.0;
    let ka_on = vs.foto_keep_awake.as_ref().map(|k| k.ativo).unwrap_or_else(manter_acordado::ativo);
    let timer_on = vs.timer.active();
    let mic_muted = vs.audio.mudo_mic;
    let shortcuts: [(&str, String, bool, Cor); 4] = [
        ("speaker.wave.2", tr("Mixer"), false, C_BLUE),
        ("cup.and.saucer.fill", tr("Acordado"), ka_on, C_YELLOW),
        ("timer", if timer_on { vs.timer.compact_reading() } else { tr("Timer") }, timer_on, C_ORANGE),
        ("calendar", tr("Calendário"), false, C_RED),
    ];
    let extra: [(&str, String, bool, Cor); 2] = [
        (if mic_muted { "mic.slash.fill" } else { "mic.fill" }, tr("Mudo Mic"), mic_muted, C_RED),
        ("camera.viewfinder", tr("Capturas"), false, C_BLUE),
    ];

    let avail_w = page.right - page.left;
    let show_n = if avail_w >= 460.0 { 6 } else { 4 };
    let gap = 8.0f32;
    let cell_w = (avail_w - (show_n - 1) as f32 * gap) / show_n as f32;
    for i in 0..show_n {
        let (sym, label, active, accent) = if i < 4 { &shortcuts[i] } else { &extra[i - 4] };
        let x = page.left + i as f32 * (cell_w + gap);
        let r = rf(x, rail_top, x + cell_w, rail_top + 74.0);
        let hovered = vs.hover_hit == VorsHitId::CtrlShortcut && vs.hover_arg == i as i32;
        if hovered {
            fill_squircle(dc, br, r, 14.0, C_WASH);
        }
        let cx = (r.left + r.right) * 0.5;
        let cy_c = r.top + 24.0;
        br.SetColor(&if *active { *accent } else { col(1.0, 1.0, 1.0, 0.075) });
        dc.FillEllipse(&ell(pt(cx, cy_c), 20.0, 20.0), br);
        draw_icon(dc, br, sym, box_around(cx, cy_c, 17.0, 17.0), if *active { C_BG } else { col(1.0, 1.0, 1.0, 0.88) });
        draw_text(
            dc,
            br,
            label,
            10.5,
            if *active { DWRITE_FONT_WEIGHT_SEMI_BOLD } else { DWRITE_FONT_WEIGHT_MEDIUM },
            DWRITE_TEXT_ALIGNMENT_CENTER,
            rf(r.left + 2.0, r.top + 48.0, r.right - 2.0, r.bottom - 2.0),
            if *active { C_WHITE } else { C_TEXT2 },
        );
        vs.hits.push(VorsHit { id: VorsHitId::CtrlShortcut, r, arg: i as i32 });
    }
}

// ================= 2. MIXER DE VOLUME (SAÍDA + MIC + POR APLICATIVO)
pub unsafe fn draw_mixer(
    dc: &ID2D1DeviceContext,
    br: &ID2D1SolidColorBrush,
    vs: &mut VorsState,
    band: RectF,
    page: RectF,
) {
    // Banda: seletor de saída padrão à esquerda
    let cy = (band.top + band.bottom) * 0.5;
    let out_name = if vs.audio.nome_saida.is_empty() {
        tr("Saída")
    } else {
        middle_truncate(&vs.audio.nome_saida, (band.right - band.left - 34.0).max(80.0), 12.0, DWRITE_FONT_WEIGHT_MEDIUM)
    };
    let menu_w = (measure_text_w(&out_name, 12.0, DWRITE_FONT_WEIGHT_MEDIUM) + 28.0).min(band.right - band.left);
    let menu_r = rf(band.left, cy - 14.0, band.left + menu_w, cy + 14.0);
    if vs.hover_hit == VorsHitId::MixerOutputMenu {
        fill_squircle(dc, br, menu_r, 9.0, C_WASH);
    }
    draw_text(dc, br, &out_name, 12.0, DWRITE_FONT_WEIGHT_MEDIUM, DWRITE_TEXT_ALIGNMENT_LEADING, rf(menu_r.left + 6.0, menu_r.top, menu_r.right - 18.0, menu_r.bottom), col(1.0, 1.0, 1.0, 0.88));
    draw_icon(dc, br, "chevron.down", box_around(menu_r.right - 10.0, cy, 9.0, 9.0), C_TEXT2);
    vs.hits.push(VorsHit { id: VorsHitId::MixerOutputMenu, r: menu_r, arg: 0 });

    let mut x = page.left;
    let fader_h = (page.bottom - page.top - 78.0).clamp(52.0, 152.0);
    let fader_top = page.top + 32.0;

    // Coluna Saída Principal (72 pt)
    draw_mixer_column(
        dc,
        br,
        vs,
        rf(x, page.top, x + 70.0, page.bottom),
        fader_top,
        fader_h,
        &tr("Saída"),
        if vs.audio.mudo_saida { "speaker.slash.fill" } else { "speaker.wave.2.fill" },
        vs.audio.vol_saida,
        vs.audio.mudo_saida,
        false,
        false,
        VorsHitId::MixerMasterSlider,
        VorsHitId::MixerMasterMute,
        None,
        0,
    );
    x += 74.0;

    // Coluna Microfone (72 pt, se disponível)
    if vs.audio.tem_mic {
        draw_mixer_column(
            dc,
            br,
            vs,
            rf(x, page.top, x + 70.0, page.bottom),
            fader_top,
            fader_h,
            &tr("Microfone"),
            if vs.audio.mudo_mic { "mic.slash.fill" } else { "mic.fill" },
            vs.audio.vol_mic,
            vs.audio.mudo_mic,
            false,
            false,
            VorsHitId::MixerMicSlider,
            VorsHitId::MixerMicMute,
            None,
            0,
        );
        x += 74.0;
    }

    // Divisor vertical 1 pt
    br.SetColor(&C_HAIR);
    dc.FillRectangle(&rf(x + 2.0, page.top + 10.0, x + 3.0, page.bottom - 10.0), br);
    x += 12.0;

    // Colunas de aplicativos (92 pt cada)
    let apps_area = rf(x, page.top, page.right, page.bottom);
    if vs.audio.apps.is_empty() {
        draw_empty_state(dc, br, apps_area, "speaker.wave.2", &tr("Nenhum app tocando áudio"));
        return;
    }

    dc.PushAxisAlignedClip(&apps_area, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
    let col_w = 88.0f32;
    let gap = 8.0f32;
    let apps_snap = vs.audio.apps.clone();
    let max_scroll = ((apps_snap.len() as f32 * (col_w + gap)) - (apps_area.right - apps_area.left)).max(0.0);
    vs.mixer_scroll = vs.mixer_scroll.clamp(0.0, max_scroll);
    for (i, app) in apps_snap.iter().enumerate() {
        let cx0 = apps_area.left + i as f32 * (col_w + gap) - vs.mixer_scroll;
        if cx0 + col_w < apps_area.left || cx0 > apps_area.right {
            continue;
        }
        let pinned = vs.pinned_apps.contains(&app.exe.to_lowercase());
        let hit_start = vs.hits.len();
        draw_mixer_column(
            dc,
            br,
            vs,
            rf(cx0, page.top, cx0 + col_w, page.bottom),
            fader_top,
            fader_h,
            &app.nome,
            if app.mudo { "speaker.slash.fill" } else { "speaker.wave.2" },
            app.volume,
            app.mudo,
            app.tocando,
            pinned,
            VorsHitId::MixerAppSlider,
            VorsHitId::MixerAppMute,
            Some(VorsHitId::MixerAppReset),
            i as i32,
        );
        let mut kept = hit_start;
        for idx in hit_start..vs.hits.len() {
            if let Some(cr) = super::clip_hit(vs.hits[idx].r, apps_area) {
                vs.hits[kept] = VorsHit { r: cr, ..vs.hits[idx] };
                kept += 1;
            }
        }
        vs.hits.truncate(kept);
    }
    dc.PopAxisAlignedClip();
}

#[allow(clippy::too_many_arguments)]
unsafe fn draw_mixer_column(
    dc: &ID2D1DeviceContext,
    br: &ID2D1SolidColorBrush,
    vs: &mut VorsState,
    col_r: RectF,
    fader_top: f32,
    fader_h: f32,
    name: &str,
    sym: &str,
    vol: f32,
    muted: bool,
    playing: bool,
    pinned: bool,
    slider_id: VorsHitId,
    mute_id: VorsHitId,
    reset_id: Option<VorsHitId>,
    arg: i32,
) {
    let cx = (col_r.left + col_r.right) * 0.5;
    // Cabeçalho com nome + ponto verde tocando (com recuo para não sobrepor pin nem ponto)
    let hdr_r = rf(col_r.left + if pinned { 16.0 } else { 4.0 }, col_r.top + 4.0, col_r.right - if playing { 14.0 } else { 4.0 }, col_r.top + 24.0);
    draw_text(dc, br, name, 11.0, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_CENTER, hdr_r, C_WHITE);
    if playing {
        br.SetColor(&C_GREEN);
        dc.FillEllipse(&ell(pt(col_r.right - 8.0, col_r.top + 14.0), 3.2, 3.2), br);
    }
    if pinned {
        draw_icon(dc, br, "pin.fill", box_around(col_r.left + 8.0, col_r.top + 14.0, 9.0, 9.0), C_TEXT2);
    }

    // Fader vertical em cápsula (28 pt dentro de coluna 40 pt)
    let fader_r = rf(cx - 14.0, fader_top, cx + 14.0, fader_top + fader_h);
    let hovered = vs.hover_hit == slider_id && vs.hover_arg == arg;
    draw_vertical_fader(dc, br, fader_r, vol, muted, hovered);
    vs.hits.push(VorsHit { id: slider_id, r: rf(cx - 20.0, fader_top, cx + 20.0, fader_top + fader_h), arg });

    // Porcentagem tabular
    let pct = if muted { 0 } else { (vol * 100.0).round() as i32 };
    let pct_r = rf(col_r.left, fader_r.bottom + 6.0, col_r.right, fader_r.bottom + 22.0);
    draw_mono(dc, br, &format!("{pct}%"), 11.5, DWRITE_FONT_WEIGHT_MEDIUM, DWRITE_TEXT_ALIGNMENT_CENTER, pct_r, if muted { C_TEXT3 } else { C_WHITE });

    // Botão mudo (+ reset opcional)
    let mut_r = box_around(cx, (fader_r.bottom + 36.0).min(col_r.bottom - 12.0), 26.0, 24.0);
    let m_hov = vs.hover_hit == mute_id && vs.hover_arg == arg;
    if muted {
        fill_squircle(dc, br, mut_r, 6.0, with_alpha(C_RED, 0.22));
    } else if m_hov {
        fill_squircle(dc, br, mut_r, 6.0, C_WASH);
    }
    draw_icon(dc, br, sym, box_around((mut_r.left + mut_r.right) * 0.5, (mut_r.top + mut_r.bottom) * 0.5, 13.0, 13.0), if muted { C_RED } else { C_ICON_DIM });
    vs.hits.push(VorsHit { id: mute_id, r: mut_r, arg });

    if let Some(rid) = reset_id {
        if (vol - 1.0).abs() > 0.04 || muted {
            let rr_ = box_around(mut_r.left - 16.0, (mut_r.top + mut_r.bottom) * 0.5, 20.0, 20.0);
            let r_hov = vs.hover_hit == rid && vs.hover_arg == arg;
            if r_hov {
                fill_squircle(dc, br, rr_, 6.0, C_WASH);
            }
            draw_icon(dc, br, "arrow.counterclockwise", box_around((rr_.left + rr_.right) * 0.5, (rr_.top + rr_.bottom) * 0.5, 11.0, 11.0), if r_hov { C_WHITE } else { C_TEXT2 });
            vs.hits.push(VorsHit { id: rid, r: rr_, arg });
        }
    }
}

// ================= 3. MÚSICA (PLAYER COMPLETO + LETRA SINCRONIZADA + FILA/FONTES)
#[allow(clippy::too_many_arguments)]
pub unsafe fn draw_music(
    dc: &ID2D1DeviceContext,
    br: &ID2D1SolidColorBrush,
    vs: &mut VorsState,
    page: RectF,
    now_ms: f64,
    title: &str,
    artist: &str,
    has: bool,
    playing: bool,
    shuffle: bool,
    pos: f64,
    len: f64,
    tint: Cor,
    art: Option<&ID2D1Bitmap>,
) {
    // Cabeçalho: capa 56 pt (escala 0.94 pausada), título 14 semibold, artista 13 secundário,
    // botões Letra (quote.bubble) e Fila (list.bullet) + equalizador
    let art_side = if playing || !has { 56.0 } else { 52.6 };
    let art_off = (56.0 - art_side) * 0.5;
    let art_r = rf(page.left + art_off, page.top + art_off, page.left + art_off + art_side, page.top + art_off + art_side);
    draw_squircle_art(dc, br, art_r, 10.6, art, if has { tint } else { C_TEXT3 }, has);

    // Botões superiores direitos: Letra e Fila (+ Seções se nenhum círculo rápido abre Seções)
    let mut rx = page.right;
    if !vs.cfg.custom.has_sections_circle(vs.cfg.circulos) {
        let sr = rf(rx - 28.0, page.top, rx, page.top + 28.0);
        draw_icon_btn(dc, br, sr, "square.grid.2x2", false, vs.hover_hit == VorsHitId::BackOrSections, None);
        vs.hits.push(VorsHit { id: VorsHitId::BackOrSections, r: sr, arg: 0 });
        rx -= 32.0;
    }
    let qr = rf(rx - 28.0, page.top, rx, page.top + 28.0);
    draw_icon_btn(dc, br, qr, "list.bullet", vs.music_show_queue, vs.hover_hit == VorsHitId::MusicQueueToggle, None);
    vs.hits.push(VorsHit { id: VorsHitId::MusicQueueToggle, r: qr, arg: 0 });
    rx -= 32.0;

    let lr = rf(rx - 28.0, page.top, rx, page.top + 28.0);
    draw_icon_btn(dc, br, lr, "quote.bubble", vs.music_show_lyrics, vs.hover_hit == VorsHitId::MusicLyricsToggle, None);
    vs.hits.push(VorsHit { id: VorsHitId::MusicLyricsToggle, r: lr, arg: 0 });

    // Equalizador à direita abaixo dos botões
    draw_equalizer_7(dc, br, page.right - 16.0, page.top + 44.0, 14.0, if has { tint } else { C_TEXT3 }, has && playing, (now_ms / 1000.0) as f32, anim::reduce_motion());

    let txt_l = page.left + 70.0;
    let txt_r = (lr.left - 8.0).max(txt_l + 60.0);
    let shown_title = if has && !title.is_empty() { title } else { &tr("Nada tocando") };
    draw_text(dc, br, shown_title, 14.0, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_LEADING, rf(txt_l, page.top + 10.0, txt_r, page.top + 32.0), if has { C_WHITE } else { C_TEXT2 });
    if has && !artist.is_empty() {
        draw_text(dc, br, artist, 12.5, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_LEADING, rf(txt_l, page.top + 31.0, txt_r, page.top + 52.0), C_TEXT2);
    }

    // Timeline (14 pt abaixo da capa)
    let tl_y = page.top + 70.0;
    let frac = if len > 1.0 { (pos / len).clamp(0.0, 1.0) as f32 } else { 0.0 };
    let fmt_t = |s: f64| {
        let s = s.max(0.0).floor() as i64;
        format!("{}:{:02}", s / 60, s % 60)
    };
    draw_mono(dc, br, &fmt_t(pos), 10.0, DWRITE_FONT_WEIGHT_MEDIUM, DWRITE_TEXT_ALIGNMENT_LEADING, rf(page.left, tl_y, page.left + 36.0, tl_y + 16.0), C_TEXT2);
    let rem = if len > 1.0 { format!("-{}", fmt_t((len - pos).max(0.0))) } else { "--:--".into() };
    draw_mono(dc, br, &rem, 10.0, DWRITE_FONT_WEIGHT_MEDIUM, DWRITE_TEXT_ALIGNMENT_TRAILING, rf(page.right - 40.0, tl_y, page.right, tl_y + 16.0), C_TEXT2);
    let seek_r = rf(page.left + 40.0, tl_y, page.right - 44.0, tl_y + 16.0);
    draw_level_slider(dc, br, seek_r, frac, if has { tint } else { C_TEXT3 }, vs.hover_hit == VorsHitId::MusicSeek);
    vs.hits.push(VorsHit { id: VorsHitId::MusicSeek, r: seek_r, arg: 0 });

    // Barra de transporte em 5 slots iguais (44 pt de altura)
    let tr_top = tl_y + 24.0;
    let tr_cy = tr_top + 22.0;
    let slot_w = (page.right - page.left) / 5.0;
    let slots = [
        (VorsHitId::MusicShuffle, "shuffle", 16.0, if shuffle { tint } else { C_ICON_DIM }, shuffle),
        (VorsHitId::MusicPrev, "backward.fill", 19.0, C_WHITE, false),
        (VorsHitId::MusicPlay, if playing { "pause.fill" } else { "play.fill" }, 26.0, C_WHITE, false),
        (VorsHitId::MusicNext, "forward.fill", 19.0, C_WHITE, false),
        (VorsHitId::MusicOutput, "airplay.audio", 16.5, C_ICON_DIM, false),
    ];
    for (i, (id, sym, sz, col_ic, active_pill)) in slots.into_iter().enumerate() {
        let cx = page.left + (i as f32 + 0.5) * slot_w;
        let hit_r = box_around(cx, tr_cy, 42.0, 42.0);
        let hovered = vs.hover_hit == id;
        if active_pill {
            fill_squircle(dc, br, box_around(cx, tr_cy, 36.0, 36.0), 11.0, if hovered { col(1.0, 1.0, 1.0, 0.17) } else { C_CTL_SEL });
        } else if hovered {
            fill_squircle(dc, br, hit_r, 12.0, C_WASH);
        }
        draw_icon(dc, br, sym, box_around(cx, tr_cy, sz, sz), col_ic);
        vs.hits.push(VorsHit { id, r: hit_r, arg: 0 });
    }

    // Painel expansível de Letra sincronizada ou Fila/Saída abaixo do player
    if vs.music_show_lyrics || vs.music_show_queue {
        let sub = rf(page.left, tr_top + 52.0, page.right, page.bottom);
        fill_squircle(dc, br, sub, 14.0, C_CTL);
        if vs.music_show_lyrics {
            let line = crate::letra::texto(pos);
            if line.is_empty() {
                draw_empty_state(dc, br, sub, "quote.bubble", &tr("Sem letra sincronizada para esta faixa"));
            } else {
                draw_text_wrap(
                    dc,
                    br,
                    &line,
                    16.5,
                    DWRITE_FONT_WEIGHT_BOLD,
                    DWRITE_TEXT_ALIGNMENT_CENTER,
                    rf(sub.left + 16.0, sub.top + 48.0, sub.right - 16.0, sub.bottom - 16.0),
                    C_WHITE,
                );
            }
        } else if has {
            let cy_q = (sub.top + sub.bottom) * 0.5;
            draw_icon(dc, br, "list.bullet", box_around((sub.left + sub.right) * 0.5, cy_q - 44.0, 22.0, 22.0), C_TEXT2);
            draw_text(dc, br, title, 13.0, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_CENTER, rf(sub.left + 16.0, cy_q - 24.0, sub.right - 16.0, cy_q - 4.0), C_WHITE);
            draw_text(dc, br, artist, 11.5, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_CENTER, rf(sub.left + 16.0, cy_q - 4.0, sub.right - 16.0, cy_q + 14.0), C_TEXT2);
            draw_text_wrap(dc, br, &tr("O Windows Media Control não expõe a fila futura deste player."), 11.0, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_CENTER, rf(sub.left + 20.0, cy_q + 20.0, sub.right - 20.0, sub.bottom - 10.0), C_TEXT3);
        } else {
            draw_empty_state(dc, br, sub, "list.bullet", &tr("Nada tocando"));
        }
    }
}

pub unsafe fn draw_squircle_art(
    dc: &ID2D1DeviceContext,
    br: &ID2D1SolidColorBrush,
    r: RectF,
    radius: f32,
    art: Option<&ID2D1Bitmap>,
    tint: Cor,
    has: bool,
) {
    if let Some(bmp) = art {
        if let Ok(geo) = crate::ui::d2d().CreatePathGeometry() {
            if let Ok(sk) = geo.Open() {
                comum::squircle::sq_retangulo(&sk, r, radius);
                if sk.Close().is_ok() {
                    let lp = D2D1_LAYER_PARAMETERS1 {
                        contentBounds: r,
                        geometricMask: std::mem::ManuallyDrop::new(Some(geo.cast().unwrap())),
                        maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                        maskTransform: mat::ident(),
                        opacity: 1.0,
                        opacityBrush: std::mem::ManuallyDrop::new(None),
                        layerOptions: D2D1_LAYER_OPTIONS1_NONE,
                    };
                    dc.PushLayer(&lp, None);
                    dc.DrawBitmap(bmp, Some(&r), 1.0, D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, None, None);
                    dc.PopLayer();
                    let _ = std::mem::ManuallyDrop::into_inner(lp.geometricMask);
                    stroke_squircle(dc, br, r, radius, 0.7, C_HAIR);
                    return;
                }
            }
        }
    }
    fill_squircle(dc, br, r, radius, if has { with_alpha(tint, 0.22) } else { col(1.0, 1.0, 1.0, 0.05) });
    stroke_squircle(dc, br, r, radius, 0.7, C_HAIR);
    draw_icon(dc, br, "music.note", box_around((r.left + r.right) * 0.5, (r.top + r.bottom) * 0.5, 22.0, 22.0), if has { tint } else { col(1.0, 1.0, 1.0, 0.45) });
}
