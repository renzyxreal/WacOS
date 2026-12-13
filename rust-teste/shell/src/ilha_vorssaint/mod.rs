//! Modo Vorssaint da Ilha Dinâmica (opt-in via `ilha_modo = "vorssaint"`, desligado por padrão).
//! Implementação nativa em Rust + Direct2D + Win32, inspirada no layout e nos 16 módulos
//! do Dynamic Island do Vorssaint, reaproveitando o host de janela, SMTC, DPAPI, notificações
//! e telemetria local do WacOS sem regredir nenhum modo existente.

pub mod activities;
pub mod components;
pub mod config;
pub mod fixtures;
pub mod glifos;
pub mod input;
pub mod layout;
pub mod model;
pub mod pages;
pub mod render;
pub mod services;

use std::sync::atomic::{AtomicBool, Ordering};

use comum::windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use comum::windows::Win32::Graphics::Direct2D::ID2D1DeviceContext;
use comum::windows::Win32::Graphics::Gdi::SetWindowRgn;
use comum::windows::Win32::UI::Controls::WM_MOUSELEAVE;
use comum::windows::Win32::UI::Input::KeyboardAndMouse::{
    GetCapture, ReleaseCapture, SetCapture, SetFocus, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT,
};
use comum::windows::Win32::UI::WindowsAndMessaging::*;
use comum::{tr, Global};

use crate::{anim, audio_sessoes, camera_previa, ia_uso, manter_acordado, shell, vigia_tela};
use components::*;
use model::*;

static VS: Global<Option<VorsState>> = Global::new(None);
static HOOKS_REG: AtomicBool = AtomicBool::new(false);

pub fn state() -> &'static mut VorsState {
    VS.get().get_or_insert_with(VorsState::default)
}

pub fn active() -> bool {
    let vs = state();
    vs.cfg.ativo || vs.foto_mode.is_some()
}

pub fn set_monitor_bounds(mon_w_pt: f32, mon_h_pt: f32) {
    let vs = state();
    vs.mon_w_pt = mon_w_pt.max(360.0);
    vs.mon_h_pt = mon_h_pt.max(260.0);
}

pub fn wmax() -> f32 {
    let vs = state();
    layout::window_wmax(&vs.cfg, vs.mon_w_pt)
}

pub fn hmax() -> f32 {
    let vs = state();
    layout::window_hmax(&vs.cfg, vs.mon_h_pt)
}

fn wake_ui() {
    super::post(super::WM_IL_VORS, 0, 0);
}

pub fn notify_host() {
    wake_ui();
}

fn watch_cb(triggered: bool) {
    super::post(super::WM_IL_VORS, if triggered { 2 } else { 1 }, 0);
}

pub fn is_interacting() -> bool {
    if !active() {
        return false;
    }
    let vs = state();
    vs.open || vs.hover_in || vs.pinned || vs.menu_active || vs.dragging_slider.is_some() || vs.timer.dragging_ruler
}

pub fn stop_live_capture() {
    camera_previa::parar();
    let vs = state();
    vs.cam_bmp = None;
    vs.cam_bmp_gen = 0;
}

pub fn reload() {
    let vs = state();
    let st = super::s();
    let was = vs.cfg.ativo;
    let old_cfg = vs.cfg.clone();
    let old_dim = (layout::window_wmax(&vs.cfg, vs.mon_w_pt), layout::window_hmax(&vs.cfg, vs.mon_h_pt));
    vs.cfg = config::ler();
    let new_dim = (layout::window_wmax(&vs.cfg, vs.mon_w_pt), layout::window_hmax(&vs.cfg, vs.mon_h_pt));
    let vis_mods = vs.visible_modules();
    if !vis_mods.contains(&vs.highlighted_section) {
        vs.highlighted_section = vis_mods[0];
        vs.section_row = 0;
    }
    let master_on = st.on;
    ia_uso::ilha_subscreve(vs.cfg.ativo && master_on);
    if vs.cfg.ativo && !HOOKS_REG.swap(true, Ordering::SeqCst) {
        manter_acordado::registrar_aviso(wake_ui);
        camera_previa::registrar_aviso(wake_ui);
        vigia_tela::registrar_aviso(watch_cb);
    }
    if was != vs.cfg.ativo || !master_on {
        stop_live_capture();
        if !vs.cfg.ativo || !master_on {
            vigia_tela::parar();
        }
        vs.open = false;
        vs.showing_sections = false;
        vs.notice = None;
        vs.hover_in = false;
        vs.hover_hit = VorsHitId::None;
        vs.dragging_slider = None;
        vs.timer.dragging_ruler = false;
        vs.rgn_cache = None;
        st.rgn = comum::windows::Win32::Foundation::RECT::default();
        if !st.wnd.0.is_null() {
            unsafe {
                let _ = KillTimer(st.wnd, super::TM_VORS);
                let _ = KillTimer(st.wnd, super::TM_HOVER);
                let _ = KillTimer(st.wnd, super::TM_LEAVE);
                let _ = KillTimer(st.wnd, super::TM_FORA);
            }
        }
        if st.shown && st.foto.is_none() {
            unsafe {
                let _ = ShowWindow(st.wnd, SW_HIDE);
            }
            st.shown = false;
        }
    }
    if vs.cfg.ativo {
        let changed_layout = was != vs.cfg.ativo
            || (old_dim.0 - new_dim.0).abs() > 0.5
            || (old_dim.1 - new_dim.1).abs() > 0.5
            || old_cfg != vs.cfg;
        if changed_layout {
            vs.rgn_cache = None;
            st.rgn = comum::windows::Win32::Foundation::RECT::default();
            if st.foto.is_none() && !st.wnd.0.is_null() {
                super::place();
            }
        }
        sync_targets(false);
        set_region();
        if changed_layout && st.shown && st.foto.is_none() && !st.running {
            super::paint();
        }
    }
}

pub fn want_visible() -> bool {
    let st = super::s();
    let vs = state();
    if st.overview || st.full || (!st.on && !st.temp) {
        return false;
    }
    if vs.open || vs.notice.is_some() || st.priv_ != 0 {
        return true;
    }
    if vs.cfg.esconder_ociosa {
        let acts = activities::active_activities(vs, st.m.has && st.m.playing);
        return !acts.is_empty() || vs.hover_in;
    }
    true
}

pub fn sync_targets(snap_now: bool) {
    let st = super::s();
    let vs = state();
    let now = anim::now();
    // Limpa aviso expirado
    if let Some(n) = &vs.notice {
        if vs.foto_mode.is_none() && now >= n.expires_at {
            vs.notice = None;
        }
    }

    let visible = want_visible();
    let (tw, th) = if !visible {
        (96.0, 14.0)
    } else if vs.open {
        layout::open_target_size(vs)
    } else {
        activities::closed_target_size(vs, st.bar_pt, st.m.has, st.m.has && st.m.playing, st.priv_, now)
    };
    let ta = if visible { 1.0 } else { 0.0 };
    let tc = if visible && vs.open && vs.cfg.custom.any_circle_visible(vs.cfg.circulos) { 1.0 } else { 0.0 };

    if snap_now {
        vs.spr_w.set_immediate(tw);
        vs.spr_h.set_immediate(th);
        vs.spr_a.set_immediate(ta);
        vs.spr_circles.set_immediate(tc);
    } else {
        vs.spr_w.retarget(tw);
        vs.spr_h.retarget(th);
        vs.spr_a.retarget(ta);
        vs.spr_circles.retarget(tc);
    }

    if visible && !st.shown {
        if !snap_now {
            vs.spr_w.set_immediate(tw * 0.85);
            vs.spr_h.set_immediate(th * 0.7);
            vs.spr_a.set_immediate(0.0);
            vs.spr_w.retarget(tw);
            vs.spr_h.retarget(th);
            vs.spr_a.retarget(1.0);
        }
        super::place();
        st.shown = true;
        if st.foto.is_none() {
            super::paint();
            unsafe {
                let _ = ShowWindow(st.wnd, SW_SHOWNOACTIVATE);
                let _ = SetWindowPos(st.wnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            }
        }
    }
    if st.foto.is_none() {
        super::start_frames();
        update_timers();
    }
}

pub fn update_timers() {
    let st = super::s();
    let vs = state();
    if st.wnd.0.is_null() || st.foto.is_some() {
        return;
    }
    let need_tick = vs.timer.running
        || vs.notice.is_some()
        || vs.color_picker_active
        || (st.shown && !vs.open && st.m.has && st.m.playing)
        || (st.shown && vs.open && matches!(vs.active_module, VorsModule::System | VorsModule::Music | VorsModule::Agents | VorsModule::Timer))
        || (st.shown && vs.hover_cover_since > 0.0 && !vs.open);
    unsafe {
        if need_tick && !crate::leve::tela_apagada() {
            let ms = if vs.color_picker_active || (st.m.has && st.m.playing) {
                if crate::leve::economia() { 100 } else { 33 }
            } else {
                250
            };
            SetTimer(st.wnd, super::TM_VORS, ms, None);
        } else {
            let _ = KillTimer(st.wnd, super::TM_VORS);
        }
        if vs.open && !vs.pinned {
            SetTimer(st.wnd, super::TM_FORA, 50, None);
        } else {
            let _ = KillTimer(st.wnd, super::TM_FORA);
        }
    }
}

pub fn step_frame(dt_ms: f32) -> bool {
    let st = super::s();
    let vs = state();
    let now = anim::now();
    let reduce = anim::reduce_motion();

    // Avança o timer independente
    if vs.timer.tick(now) {
        if vs.cfg.sons {
            shell::sound("Glass");
        }
        vs.push_notice(
            VorsNotice {
                kind: NoticeKind::TimerDone,
                title: tr("Timer concluído"),
                detail: vs.timer.display_clock(),
                level: None,
                muted: false,
                tint: C_ORANGE,
                symbol: "timer",
                shown_at: now,
                expires_at: now + NoticeKind::TimerDone.default_duration_ms(),
                expanded: false,
                target_module: Some(VorsModule::Timer),
            },
            now,
        );
        sync_targets(false);
    }

    // Expira avisos
    if let Some(n) = &vs.notice {
        if vs.foto_mode.is_none() && now >= n.expires_at {
            vs.notice = None;
            sync_targets(false);
        }
    }

    let easing = vs.cfg.custom.easing;
    let speed_pct = vs.cfg.custom.anim_speed_pct;
    let (w_dur, w_b) = easing.spring_w(vs.spr_w.t > vs.spr_w.x, speed_pct, reduce);
    let (h_dur, h_b) = easing.spring_h(vs.spr_h.t > vs.spr_h.x, speed_pct, reduce);
    let (c_dur, c_b) = easing.spring_circles(vs.spr_circles.t > 0.5, speed_pct, reduce);
    let a_dur = if reduce { 0.14 } else { (0.22 / (speed_pct as f32 / 100.0)).clamp(0.10, 0.44) };

    let mut moving = false;
    moving |= vs.spr_w.step(dt_ms, w_dur, w_b, 0.05);
    moving |= vs.spr_h.step(dt_ms, h_dur, h_b, 0.05);
    moving |= vs.spr_a.step(dt_ms, a_dur, 0.0, 0.004);
    moving |= vs.spr_circles.step(dt_ms, c_dur, c_b, 0.004);

    // Easing exponencial independente da taxa de atualização (60/120/144/240 Hz) para hover e campo de busca
    let dt_s = (dt_ms / 1000.0).clamp(0.001, 0.05);
    let hover_tau = easing.hover_tau(speed_pct);
    let ease_to = |cur: &mut f32, target: f32, tau: f32| -> bool {
        if reduce {
            let changed = (*cur - target).abs() > 0.001;
            *cur = target;
            return changed;
        }
        let k = 1.0 - (-dt_s / tau).exp();
        let next = *cur + (target - *cur) * k;
        if (target - next).abs() < 0.003 {
            let changed = (*cur - target).abs() > 0.001;
            *cur = target;
            changed
        } else {
            *cur = next;
            true
        }
    };
    for i in 0..5 {
        let tgt = if vs.open && vs.hover_hit == VorsHitId::QuickCircle && vs.hover_arg == i as i32 { 1.0 } else { 0.0 };
        moving |= ease_to(&mut vs.circle_hover[i], tgt, hover_tau);
    }
    let search_exp = vs.showing_sections
        && (vs.section_search_focused
            || !vs.section_query.is_empty()
            || vs.hover_hit == VorsHitId::GallerySearch
            || vs.hover_hit == VorsHitId::GallerySearchClear);
    moving |= ease_to(&mut vs.spr_search, if search_exp { 1.0 } else { 0.0 }, (hover_tau * 1.15).clamp(0.025, 0.18));
    let tile_hov = vs.showing_sections && vs.hover_hit == VorsHitId::GalleryTile;
    moving |= ease_to(&mut vs.hover_tile_ease, if tile_hov { 1.0 } else { 0.0 }, (hover_tau * 0.85).clamp(0.02, 0.14));

    let open_ms = easing.open_reveal_ms(speed_pct, reduce) + 40.0;
    let page_ms = easing.page_glide_ms(speed_pct, reduce) + 40.0;
    moving |= (!reduce && now - vs.open_at < open_ms) || (!reduce && now - vs.page_at < page_ms);

    if !moving && !want_visible() && st.shown {
        unsafe {
            let _ = ShowWindow(st.wnd, SW_HIDE);
        }
        st.shown = false;
    }
    moving
}

pub unsafe fn paint_on(dc: &ID2D1DeviceContext) {
    let st = super::s();
    let vs = state();
    let now = anim::now();
    // Atualiza dados leves quando a página relevante está visível
    if vs.open && vs.foto_mode.is_none() {
        if matches!(vs.active_module, VorsModule::Controls | VorsModule::Mixer) && now - vs.audio_read_at > 1200.0 && vs.dragging_slider.is_none() {
            vs.audio = audio_sessoes::ler_snapshot();
            vs.audio_read_at = now;
        }
        if vs.active_module == VorsModule::System && now - st.stats_at >= 1000.0 {
            super::sample_stats();
        }
        if vs.active_module == VorsModule::Agents {
            let g = ia_uso::geracao();
            if g != vs.agents_gen || vs.agents_summary.is_none() {
                vs.agents_summary = ia_uso::resumo_ilha();
                vs.agents_gen = g;
            }
        }
        if vs.active_module == VorsModule::Notifications {
            let rev = crate::notificacoes::revision();
            if rev != vs.notifs_rev {
                let (acc, list) = crate::notificacoes::lista_detalhada();
                vs.notifs_access = acc;
                vs.notifs = list;
                vs.notifs_rev = rev;
            }
        }
    }

    let clips_vec: Vec<String> = st.clips.iter().cloned().collect();
    let cpu_hist: Vec<f32> = st.st.cpu.iter().copied().collect();
    let mem_hist: Vec<f32> = st.st.mem.iter().copied().collect();
    let net_hist: Vec<f32> = st.st.net.iter().copied().collect();
    let pos = if st.m.has {
        (st.m.pos + if st.m.playing && st.foto.is_none() && vs.foto_mode.is_none() { (now - st.m.at) / 1000.0 } else { 0.0 }).clamp(0.0, st.m.len.max(0.0))
    } else {
        0.0
    };

    render::paint_vorssaint(
        dc,
        vs,
        wmax(),
        st.bar_pt,
        now,
        &st.m.title,
        &st.m.artist,
        st.m.has,
        st.m.playing,
        st.m.shuffle,
        pos,
        st.m.len,
        st.m.tint,
        st.art.as_ref(),
        st.priv_,
        &clips_vec,
        &st.shelf,
        st.st.cpu_now,
        st.st.mem_now,
        st.st.down,
        st.st.up,
        &cpu_hist,
        &mem_hist,
        &net_hist,
        super::VIDRO_FOTO.load(Ordering::Relaxed),
    );
}

pub fn set_region() {
    let st = super::s();
    let vs = state();
    if st.foto.is_some() || st.wnd.0.is_null() {
        return;
    }
    let k = super::sc();
    let surf = render::surface_rect(vs, wmax());
    let show_c = vs.open && vs.cfg.custom.any_circle_visible(vs.cfg.circulos) && vs.spr_circles.x > 0.1;
    let key = (
        (surf.left * k).round() as i32,
        (surf.top * k).round() as i32,
        (surf.right * k).round() as i32,
        (surf.bottom * k).round() as i32,
        show_c,
        if show_c { (vs.spr_circles.x * 100.0).round() as i32 } else { 0 },
    );
    if vs.rgn_cache == Some(key) {
        return;
    }
    let circles = layout::quick_circles(surf, &vs.cfg, st.bar_pt, vs.showing_sections, vs.spr_circles.x);
    unsafe {
        let rgn = layout::build_window_region(surf, &vs.cfg, &circles, show_c, k);
        if !rgn.is_invalid() {
            if SetWindowRgn(st.wnd, rgn, false) != 0 {
                vs.rgn_cache = Some(key);
                st.rgn = comum::windows::Win32::Foundation::RECT::default();
            } else {
                let _ = comum::windows::Win32::Graphics::Gdi::DeleteObject(rgn);
            }
        }
    }
}

pub fn close() {
    let st = super::s();
    let vs = state();
    input::collapse_island(vs, st.wnd);
    sync_targets(false);
}

pub fn hide_now() {
    let vs = state();
    vs.open = false;
    vs.showing_sections = false;
    vs.notice = None;
    vs.hover_in = false;
    vs.hover_hit = VorsHitId::None;
    vs.dragging_slider = None;
    vs.timer.dragging_ruler = false;
    vs.rgn_cache = None;
    stop_live_capture();
    vs.spr_a.set_immediate(0.0);
    vs.spr_circles.set_immediate(0.0);
}

// ================= Eventos vindos do host WacOS -> HUDs Vorssaint
pub fn on_volume(level: f32, muted: bool) {
    let vs = state();
    if !vs.cfg.mostrar_volume {
        return;
    }
    vs.audio.vol_saida = level;
    vs.audio.mudo_saida = muted;
    let now = anim::now();
    vs.push_notice(
        VorsNotice {
            kind: NoticeKind::Volume,
            title: tr("Volume"),
            detail: String::new(),
            level: Some(level),
            muted,
            tint: C_WHITE,
            symbol: "speaker.wave.2.fill",
            shown_at: now,
            expires_at: now + NoticeKind::Volume.default_duration_ms(),
            expanded: false,
            target_module: Some(VorsModule::Mixer),
        },
        now,
    );
    sync_targets(false);
}

pub fn on_brightness(pct: i32) -> bool {
    let vs = state();
    let lvl = (pct.clamp(0, 100) as f32) / 100.0;
    vs.brightness_val = lvl;
    if !vs.cfg.mostrar_volume {
        return false;
    }
    let now = anim::now();
    vs.push_notice(
        VorsNotice {
            kind: NoticeKind::Brightness,
            title: tr("Brilho"),
            detail: String::new(),
            level: Some(lvl),
            muted: false,
            tint: C_WHITE,
            symbol: "sun.max.fill",
            shown_at: now,
            expires_at: now + NoticeKind::Brightness.default_duration_ms(),
            expanded: false,
            target_module: Some(VorsModule::Controls),
        },
        now,
    );
    sync_targets(false);
    true
}

pub fn on_caps(on: bool) {
    let vs = state();
    let now = anim::now();
    vs.push_notice(
        VorsNotice {
            kind: NoticeKind::CapsLock,
            title: "Caps Lock".into(),
            detail: tr(if on { "Ligado" } else { "Desligado" }),
            level: None,
            muted: false,
            tint: C_WHITE,
            symbol: if on { "capslock.fill" } else { "capslock" },
            shown_at: now,
            expires_at: now + NoticeKind::CapsLock.default_duration_ms(),
            expanded: false,
            target_module: None,
        },
        now,
    );
    sync_targets(false);
}

pub fn on_copied() {
    let vs = state();
    if !vs.cfg.mostrar_copiado || vs.open {
        return;
    }
    let now = anim::now();
    vs.push_notice(
        VorsNotice {
            kind: NoticeKind::Copied,
            title: tr("Copiado"),
            detail: String::new(),
            level: None,
            muted: false,
            tint: C_WHITE,
            symbol: "doc.on.clipboard",
            shown_at: now,
            expires_at: now + NoticeKind::Copied.default_duration_ms(),
            expanded: false,
            target_module: Some(VorsModule::Clipboard),
        },
        now,
    );
    sync_targets(false);
}

pub fn on_notification(app: &str, titulo: &str, texto: &str) {
    let vs = state();
    if !vs.cfg.mostrar_notificacoes {
        return;
    }
    if vs.cfg.sons {
        shell::sound("Pop");
    }
    let now = anim::now();
    let title = if titulo.is_empty() { app.to_string() } else { titulo.to_string() };
    let detail = if !texto.is_empty() { texto.to_string() } else { app.to_string() };
    vs.push_notice(
        VorsNotice {
            kind: NoticeKind::Notification,
            title,
            detail,
            level: None,
            muted: false,
            tint: C_WHITE,
            symbol: "bell",
            shown_at: now,
            expires_at: now + NoticeKind::Notification.default_duration_ms(),
            expanded: false,
            target_module: Some(VorsModule::Notifications),
        },
        now,
    );
    sync_targets(false);
}

pub fn on_download(full_path: &str) {
    let vs = state();
    let now = anim::now();
    let name = full_path.rsplit('\\').next().unwrap_or(full_path).to_string();
    vs.downloads_read_at = -1e9;
    services::refresh_downloads(vs, now);
    vs.push_notice(
        VorsNotice {
            kind: NoticeKind::DownloadDone,
            title: tr("Download concluído"),
            detail: name,
            level: None,
            muted: false,
            tint: C_GREEN,
            symbol: "arrow.down.circle.fill",
            shown_at: now,
            expires_at: now + NoticeKind::DownloadDone.default_duration_ms(),
            expanded: false,
            target_module: Some(VorsModule::Downloads),
        },
        now,
    );
    sync_targets(false);
}

pub fn on_battery(pct: i32, ac: bool) {
    let vs = state();
    let now = anim::now();
    let tint = if !ac && pct <= 10 {
        C_RED
    } else if !ac && pct <= 20 {
        C_ORANGE
    } else {
        C_WHITE
    };
    vs.push_notice(
        VorsNotice {
            kind: NoticeKind::Battery,
            title: format!("{pct}%"),
            detail: tr(if ac { "Carregando" } else { "Bateria" }),
            level: None,
            muted: false,
            tint,
            symbol: if ac { "battery.100percent.bolt" } else { "battery.100percent" },
            shown_at: now,
            expires_at: now + NoticeKind::Battery.default_duration_ms(),
            expanded: false,
            target_module: Some(VorsModule::System),
        },
        now,
    );
    sync_targets(false);
}

pub fn on_capture(copied: bool) {
    let vs = state();
    let now = anim::now();
    vs.captures_read_at = -1e9;
    services::refresh_captures(vs, now);
    vs.push_notice(
        VorsNotice {
            kind: NoticeKind::Capture,
            title: tr(if copied { "Captura copiada" } else { "Captura salva" }),
            detail: String::new(),
            level: None,
            muted: false,
            tint: C_WHITE,
            symbol: "camera.viewfinder",
            shown_at: now,
            expires_at: now + NoticeKind::Capture.default_duration_ms(),
            expanded: false,
            target_module: Some(VorsModule::Captures),
        },
        now,
    );
    sync_targets(false);
}

pub fn on_info(texto: &str) {
    let vs = state();
    let now = anim::now();
    vs.push_notice(
        VorsNotice {
            kind: NoticeKind::Info,
            title: texto.to_string(),
            detail: String::new(),
            level: None,
            muted: false,
            tint: C_WHITE,
            symbol: "sparkles",
            shown_at: now,
            expires_at: now + NoticeKind::Info.default_duration_ms(),
            expanded: false,
            target_module: None,
        },
        now,
    );
    sync_targets(false);
}

pub fn on_drag_enter() {
    let st = super::s();
    let vs = state();
    input::open_island(vs, st.wnd, false, Some(VorsModule::Files));
    sync_targets(false);
}

// ================= Mensagens Win32 do modo Vorssaint
pub unsafe fn proc_msg(h: HWND, m: u32, wp: WPARAM, l: LPARAM) -> Option<LRESULT> {
    let st = super::s();
    let vs = state();
    match m {
        x if x == super::WM_IL_VORS => {
            if wp.0 == 2 {
                // Vigia disparou
                let w_st = vigia_tela::estado();
                if vs.cfg.sons {
                    shell::sound("Glass");
                }
                let now = anim::now();
                vs.push_notice(
                    VorsNotice {
                        kind: NoticeKind::WatchAlert,
                        title: w_st.titulo,
                        detail: w_st.resumo,
                        level: None,
                        muted: false,
                        tint: C_PURPLE,
                        symbol: "eye",
                        shown_at: now,
                        expires_at: now + NoticeKind::WatchAlert.default_duration_ms(),
                        expanded: false,
                        target_module: Some(VorsModule::Watch),
                    },
                    now,
                );
            }
            sync_targets(false);
            if !st.running && st.shown {
                super::paint();
            }
            Some(LRESULT(0))
        }
        WM_TIMER if wp.0 == super::TM_VORS => {
            let now = anim::now();
            if vs.color_picker_active {
                if let Some(rgb) = services::sample_cursor_rgb() {
                    vs.picked_rgb = rgb;
                }
            }
            if vs.timer.tick(now) {
                if vs.cfg.sons {
                    shell::sound("Glass");
                }
                vs.push_notice(
                    VorsNotice {
                        kind: NoticeKind::TimerDone,
                        title: tr("Timer concluído"),
                        detail: vs.timer.display_clock(),
                        level: None,
                        muted: false,
                        tint: C_ORANGE,
                        symbol: "timer",
                        shown_at: now,
                        expires_at: now + NoticeKind::TimerDone.default_duration_ms(),
                        expanded: false,
                        target_module: Some(VorsModule::Timer),
                    },
                    now,
                );
                sync_targets(false);
            }
            if let Some(n) = &mut vs.notice {
                if now >= n.expires_at {
                    vs.notice = None;
                    sync_targets(false);
                } else if n.kind == NoticeKind::Notification && !n.expanded && vs.hover_in && now - vs.hover_since > 260.0 {
                    n.expanded = true;
                    n.expires_at = now + 8000.0;
                    sync_targets(false);
                }
            }
            if !vs.open && vs.hover_cover_since > 0.0 && now - vs.hover_cover_since >= 280.0 && vs.spr_w.t < 254.0 {
                sync_targets(false);
            }
            if st.shown && !st.running {
                super::paint();
            }
            Some(LRESULT(0))
        }
        WM_TIMER if wp.0 == super::TM_HOVER => {
            let _ = KillTimer(h, super::TM_HOVER);
            if vs.hover_in && !vs.open && vs.cfg.abrir_passar {
                input::open_island(vs, h, true, None);
                sync_targets(false);
            }
            Some(LRESULT(0))
        }
        WM_TIMER if wp.0 == super::TM_LEAVE => {
            let _ = KillTimer(h, super::TM_LEAVE);
            if vs.menu_active || GetCapture() == h || vs.dragging_slider.is_some() || vs.timer.dragging_ruler || st.drag_in {
                return Some(LRESULT(0));
            }
            // Envelope de hover: evita fechar ao atravessar o corredor transparente de 16 pt até os círculos rápidos visíveis!
            if vs.open && vs.open_by_hover && !vs.pinned && vs.cfg.custom.any_circle_visible(vs.cfg.circulos) {
                let mut cp = POINT::default();
                if GetCursorPos(&mut cp).is_ok() && comum::windows::Win32::Graphics::Gdi::ScreenToClient(h, &mut cp).as_bool() {
                    let k = super::sc().max(0.5);
                    let px = cp.x as f32 / k;
                    let py = cp.y as f32 / k;
                    let surf = render::surface_rect(vs, wmax());
                    let pad_l = if vs.cfg.custom.has_left_circles(vs.cfg.circulos) { layout::CIRCLE_GAP_X + layout::CIRCLE_D + 10.0 } else { 8.0 };
                    let pad_r = if vs.cfg.custom.has_right_circles(vs.cfg.circulos) { layout::CIRCLE_GAP_X + layout::CIRCLE_D + 10.0 } else { 8.0 };
                    let pad_b = if vs.cfg.custom.has_bottom_circle(vs.cfg.circulos) { 14.0 + layout::CIRCLE_D + 10.0 } else { 8.0 };
                    if px >= surf.left - pad_l && px <= surf.right + pad_r && py >= 0.0 && py <= surf.bottom + pad_b {
                        SetTimer(h, super::TM_LEAVE, 220, None);
                        return Some(LRESULT(0));
                    }
                }
            }
            if !vs.hover_in {
                vs.show_activity_picker = false;
                if vs.open && vs.open_by_hover && !vs.pinned {
                    input::collapse_island(vs, h);
                }
                sync_targets(false);
            }
            Some(LRESULT(0))
        }
        WM_TIMER if wp.0 == super::TM_FORA => {
            if !vs.open || vs.pinned {
                let _ = KillTimer(h, super::TM_FORA);
            } else if !vs.menu_active && GetCapture() != h && vs.dragging_slider.is_none() && !vs.timer.dragging_ruler && !st.drag_in {
                let pressed = [comum::windows::Win32::UI::Input::KeyboardAndMouse::VK_LBUTTON, comum::windows::Win32::UI::Input::KeyboardAndMouse::VK_RBUTTON]
                    .iter()
                    .any(|k| comum::windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState(k.0 as i32) as u16 & 0x8001 != 0);
                if pressed {
                    let mut c = POINT::default();
                    let _ = GetCursorPos(&mut c);
                    let under = WindowFromPoint(c);
                    let ours = under == h || GetAncestor(under, GA_ROOT) == h;
                    if !ours {
                        input::collapse_island(vs, h);
                        sync_targets(false);
                    }
                }
            }
            Some(LRESULT(0))
        }
        WM_CAPTURECHANGED | WM_CANCELMODE => {
            vs.press_hit = VorsHitId::None;
            vs.press_arg = -1;
            vs.dragging_slider = None;
            vs.timer.dragging_ruler = false;
            Some(LRESULT(0))
        }
        WM_MOUSEMOVE => {
            let p = input::pt_from_lparam(l, super::sc());
            vs.mouse_pt = (p.x, p.y);
            let now = anim::now();
            if !vs.hover_in {
                vs.hover_in = true;
                vs.hover_since = now;
                let mut tme = TRACKMOUSEEVENT {
                    cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: h,
                    dwHoverTime: 0,
                };
                let _ = TrackMouseEvent(&mut tme);
                let _ = KillTimer(h, super::TM_LEAVE);
                if !vs.open {
                    if input::should_show_activity_picker(vs, st.m.has && st.m.playing) {
                        vs.show_activity_picker = true;
                    } else if vs.cfg.abrir_passar {
                        SetTimer(h, super::TM_HOVER, 250, None);
                    }
                    sync_targets(false);
                }
            }
            // Hover na capa ou barras da música fechada
            if !vs.open && st.m.has && st.m.playing {
                let surf = render::surface_rect(vs, wmax());
                let over_left = p.x >= surf.left && p.x <= surf.left + 44.0;
                let over_right = p.x >= surf.right - 40.0 && p.x <= surf.right;
                if over_left {
                    if vs.hover_cover_since == 0.0 {
                        vs.hover_cover_since = now;
                        update_timers();
                    }
                } else if vs.hover_cover_since != 0.0 {
                    vs.hover_cover_since = 0.0;
                    sync_targets(false);
                }
                if vs.hover_bars != over_right {
                    vs.hover_bars = over_right;
                    if !st.running {
                        super::paint();
                    }
                }
            }
            if input::is_valid_wparam_lbutton(wp) && input::handle_drag_move(vs, p) {
                if !st.running {
                    super::paint();
                }
                return Some(LRESULT(0));
            }
            let ht = input::hit_at(vs, p);
            let (id, arg) = ht.map(|x| (x.id, x.arg)).unwrap_or((VorsHitId::None, -1));
            if id != vs.hover_hit || arg != vs.hover_arg {
                let anim_hover = matches!(
                    (vs.hover_hit, id),
                    (VorsHitId::QuickCircle, _)
                        | (_, VorsHitId::QuickCircle)
                        | (VorsHitId::GalleryTile, _)
                        | (_, VorsHitId::GalleryTile)
                        | (VorsHitId::GallerySearch, _)
                        | (_, VorsHitId::GallerySearch)
                        | (VorsHitId::GallerySearchClear, _)
                        | (_, VorsHitId::GallerySearchClear)
                );
                vs.hover_hit = id;
                vs.hover_arg = arg;
                if anim_hover {
                    super::start_frames();
                } else if !st.running {
                    super::paint();
                }
            }
            Some(LRESULT(0))
        }
        WM_MOUSELEAVE => {
            vs.hover_in = false;
            vs.hover_cover_since = 0.0;
            vs.hover_bars = false;
            vs.hover_hit = VorsHitId::None;
            vs.hover_arg = -1;
            let _ = KillTimer(h, super::TM_HOVER);
            SetTimer(h, super::TM_LEAVE, 180, None);
            sync_targets(false);
            Some(LRESULT(0))
        }
        WM_LBUTTONDOWN => {
            let p = input::pt_from_lparam(l, super::sc());
            if vs.open {
                let fg = GetForegroundWindow();
                if !fg.0.is_null() && fg != h {
                    vs.prev_foreground = fg.0 as isize;
                }
                if vs.open_by_hover || fg != h {
                    vs.open_by_hover = false;
                    let _ = SetForegroundWindow(h);
                    let _ = SetFocus(h);
                }
            } else {
                vs.open_by_hover = false;
            }
            if input::handle_mousedown(vs, p) {
                SetCapture(h);
                if !st.running {
                    super::paint();
                }
                return Some(LRESULT(0));
            }
            if let Some(ht) = input::hit_at(vs, p) {
                vs.press_hit = ht.id;
                vs.press_arg = ht.arg;
                SetCapture(h);
                if !st.running {
                    super::paint();
                }
            }
            Some(LRESULT(0))
        }
        WM_LBUTTONUP => {
            let p = input::pt_from_lparam(l, super::sc());
            let was_drag = vs.dragging_slider.take().is_some() || vs.timer.dragging_ruler;
            vs.timer.dragging_ruler = false;
            let (pid, parg) = (vs.press_hit, vs.press_arg);
            vs.press_hit = VorsHitId::None;
            if GetCapture() == h {
                let _ = ReleaseCapture();
            }
            if was_drag {
                if !st.running {
                    super::paint();
                }
                return Some(LRESULT(0));
            }
            if pid != VorsHitId::None {
                if let Some(ht) = input::hit_at(vs, p) {
                    if ht.id == pid && ht.arg == parg {
                        let clips_vec: Vec<String> = st.clips.iter().cloned().collect();
                        if input::handle_click(vs, h, ht, &clips_vec, &mut st.shelf) {
                            sync_targets(false);
                            if !st.running {
                                super::paint();
                            }
                        }
                        return Some(LRESULT(0));
                    }
                }
            }
            Some(LRESULT(0))
        }
        WM_RBUTTONUP => {
            if vs.open {
                let _ = SetForegroundWindow(h);
                let mut sp = POINT::default();
                let _ = GetCursorPos(&mut sp);
                if input::show_context_menu(vs, h, sp) {
                    sync_targets(false);
                    if !st.running {
                        super::paint();
                    }
                }
            }
            Some(LRESULT(0))
        }
        WM_MOUSEWHEEL => {
            let delta = ((wp.0 >> 16) as u16 as i16) as i32;
            let mut sp = POINT { x: comum::get_x_lparam(l), y: comum::get_y_lparam(l) };
            let p = if comum::windows::Win32::Graphics::Gdi::ScreenToClient(h, &mut sp).as_bool() {
                let k = super::sc().max(0.5);
                comum::pt(sp.x as f32 / k, sp.y as f32 / k)
            } else {
                comum::pt(vs.mouse_pt.0, vs.mouse_pt.1)
            };
            vs.wheel_accum += delta;
            let steps = vs.wheel_accum / 120;
            if steps != 0 {
                vs.wheel_accum -= steps * 120;
                if input::handle_wheel(vs, steps * 120, p) {
                    if !st.running {
                        super::paint();
                    }
                    return Some(LRESULT(0));
                }
            } else if vs.open {
                return Some(LRESULT(0));
            }
            None
        }
        WM_KEYDOWN | WM_SYSKEYDOWN => {
            let clips_vec: Vec<String> = st.clips.iter().cloned().collect();
            if input::handle_keydown(vs, h, wp.0 as u32, &clips_vec) {
                sync_targets(false);
                if !st.running {
                    super::paint();
                }
                return Some(LRESULT(0));
            }
            None
        }
        WM_CHAR => {
            if input::handle_char(vs, wp.0 as u32) {
                sync_targets(false);
                if !st.running {
                    super::paint();
                }
                return Some(LRESULT(0));
            }
            None
        }
        _ => None,
    }
}
