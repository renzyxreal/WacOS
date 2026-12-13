//! Roteamento de entrada (mouse, roda, arrasto de sliders/régua, menu de contexto e teclado
//! com proteção AltGr para layouts CZ/DE/PL) do modo Vorssaint.
use comum::ctxmenu::Item;
use comum::windows::Win32::Foundation::{HWND, LPARAM, POINT, WPARAM};
use comum::windows::Win32::UI::Input::KeyboardAndMouse::*;
use comum::windows::Win32::UI::WindowsAndMessaging::*;
use comum::{get_x_lparam, get_y_lparam, tr, Ponto};

use crate::{anim, audio_sessoes, camera_previa, central, manter_acordado, notificacoes, shell, vigia_tela};
use super::activities;
use super::layout::open_target_size;
use super::model::*;
use super::services;

pub fn hit_at(vs: &VorsState, p: Ponto) -> Option<VorsHit> {
    vs.hits.iter().rev().find(|h| {
        if h.id == VorsHitId::QuickCircle {
            super::layout::point_in_circle(h.r, p.x, p.y)
        } else {
            p.x >= h.r.left && p.x < h.r.right && p.y >= h.r.top && p.y < h.r.bottom
        }
    }).copied()
}

pub fn set_module(vs: &mut VorsState, m: VorsModule) {
    if vs.active_module == VorsModule::Camera && m != VorsModule::Camera {
        camera_previa::parar();
    }
    vs.active_module = m;
    vs.showing_sections = false;
    vs.sys_detail = None;
    vs.color_picker_active = false;
    vs.page_at = anim::now();
    vs.tools_confirm_trash = false;
    vs.notifs_confirm_clear = false;
    let now = anim::now();
    match m {
        VorsModule::Controls | VorsModule::Mixer => {
            vs.audio = audio_sessoes::ler_snapshot();
            vs.audio_read_at = now;
        }
        VorsModule::Calendar => services::refresh_calendar(vs, now),
        VorsModule::Downloads => services::refresh_downloads(vs, now),
        VorsModule::Captures => services::refresh_captures(vs, now),
        VorsModule::Scratchpad => vs.pad.ensure_loaded(),
        VorsModule::Camera => {
            camera_previa::atualizar_lista();
        }
        VorsModule::Notifications => {
            let (acc, list) = notificacoes::lista_detalhada();
            vs.notifs_access = acc;
            vs.notifs = list;
            vs.notifs_rev = notificacoes::revision();
        }
        VorsModule::Agents => {
            vs.agents_summary = crate::ia_uso::resumo_ilha();
            vs.agents_gen = crate::ia_uso::geracao();
        }
        _ => {}
    }
}

pub fn open_island(vs: &mut VorsState, hwnd: HWND, by_hover: bool, module: Option<VorsModule>) {
    if !vs.open {
        let fg = unsafe { GetForegroundWindow() };
        if !fg.0.is_null() && fg != hwnd {
            vs.prev_foreground = fg.0 as isize;
        }
        vs.open = true;
        vs.open_at = anim::now();
        vs.open_by_hover = by_hover;
        vs.show_activity_picker = false;
        vs.keyboard_focus = false;
        if !by_hover && !hwnd.0.is_null() {
            unsafe {
                let _ = SetForegroundWindow(hwnd);
                let _ = SetFocus(hwnd);
            }
        }
    }
    let target = module.unwrap_or(vs.active_module);
    set_module(vs, target);
    let (tw, th) = open_target_size(vs);
    vs.spr_w.retarget(tw);
    vs.spr_h.retarget(th);
    vs.spr_circles.retarget(if vs.cfg.circulos { 1.0 } else { 0.0 });
}

pub fn collapse_island(vs: &mut VorsState, hwnd: HWND) {
    if !vs.open {
        return;
    }
    vs.open = false;
    vs.showing_sections = false;
    vs.section_search_focused = false;
    vs.pad.editing = false;
    vs.clip_search_open = false;
    vs.color_picker_active = false;
    vs.dragging_slider = None;
    vs.timer.dragging_ruler = false;
    vs.press_hit = VorsHitId::None;
    vs.press_arg = -1;
    vs.spr_circles.retarget(0.0);
    super::stop_live_capture();
    unsafe {
        if !hwnd.0.is_null() && GetCapture() == hwnd {
            let _ = ReleaseCapture();
        }
    }
    // Devolve o foco à janela anterior (essencial para colar da Transferência)
    if vs.prev_foreground != 0 {
        let prev = HWND(vs.prev_foreground as *mut _);
        unsafe {
            if GetForegroundWindow() == hwnd && IsWindow(prev).as_bool() {
                let _ = SetForegroundWindow(prev);
            }
        }
    }
}

/// Menu de contexto ao clicar com o botão direito na ilha aberta (exato do Vorssaint):
/// Seções/Voltar · Fixar/Desafixar · Ajustes · --- · Recolher
pub fn show_context_menu(vs: &mut VorsState, hwnd: HWND, screen_pt: POINT) -> bool {
    let items = vec![
        Item::new(if vs.showing_sections { tr("Voltar") } else { tr("Seções") }, 1),
        Item::new(if vs.pinned { tr("Desafixar") } else { tr("Fixar") }, 2).checked(vs.pinned),
        Item::new(tr("Ajustes…"), 3),
        Item::sep(),
        Item::new(tr("Recolher"), 4),
    ];
    vs.menu_active = true;
    let picked = comum::ctxmenu::show_items(hwnd, screen_pt, &items);
    vs.menu_active = false;
    match picked {
        1 => {
            vs.showing_sections = !vs.showing_sections;
            vs.section_query.clear();
            vs.page_at = anim::now();
            if vs.showing_sections {
                super::stop_live_capture();
            }
            true
        }
        2 => {
            vs.pinned = !vs.pinned;
            true
        }
        3 => {
            collapse_island(vs, hwnd);
            shell::open_settings("ilha");
            true
        }
        4 => {
            vs.pinned = false;
            collapse_island(vs, hwnd);
            true
        }
        _ => false,
    }
}

/// Trata teclado quando a ilha aberta está em foco.
/// Proteção AltGr: `Ctrl+Alt+letra` só dispara quando o Alt DIREITO (`VK_RMENU`) NÃO está pressionado,
/// preservando `@ { } [ ] # &` em teclados tcheco, alemão, polonês, etc.
pub fn handle_keydown(vs: &mut VorsState, hwnd: HWND, vk: u32, clips: &[String]) -> bool {
    if !vs.open {
        return false;
    }
    let ctrl = unsafe { GetKeyState(VK_CONTROL.0 as i32) < 0 };
    let lalt = unsafe { GetKeyState(VK_LMENU.0 as i32) < 0 };
    let ralt = unsafe { GetKeyState(VK_RMENU.0 as i32) < 0 };
    let shift = unsafe { GetKeyState(VK_SHIFT.0 as i32) < 0 };

    // Escape em camadas: edição -> busca -> galeria/detalhe -> recolher
    if vk == VK_ESCAPE.0 as u32 {
        if vs.color_picker_active {
            vs.color_picker_active = false;
            return true;
        }
        if vs.pad.editing {
            vs.pad.editing = false;
            vs.pad.save();
            return true;
        }
        if vs.clip_search_open && !vs.clip_query.is_empty() {
            vs.clip_query.clear();
            return true;
        }
        if vs.showing_sections {
            if !vs.section_query.is_empty() {
                vs.section_query.clear();
                vs.section_row = 0;
            } else {
                vs.showing_sections = false;
            }
            return true;
        }
        if vs.sys_detail.is_some() {
            vs.sys_detail = None;
            return true;
        }
        vs.pinned = false;
        collapse_island(vs, hwnd);
        return true;
    }

    // Ctrl+K -> alternar Galeria de Seções
    if ctrl && !lalt && !ralt && vk == b'K' as u32 {
        vs.showing_sections = !vs.showing_sections;
        vs.section_query.clear();
        vs.section_row = 0;
        vs.keyboard_focus = true;
        vs.page_at = anim::now();
        if vs.showing_sections {
            super::stop_live_capture();
        }
        return true;
    }

    // Ctrl+, -> Ajustes da Ilha
    if ctrl && !lalt && !ralt && vk == VK_OEM_COMMA.0 as u32 {
        collapse_island(vs, hwnd);
        shell::open_settings("ilha");
        return true;
    }

    // Ctrl+Tab / Ctrl+Shift+Tab -> próximo / anterior módulo visível na ordem customizada
    if ctrl && !lalt && !ralt && vk == VK_TAB.0 as u32 {
        let next = vs.cycle_visible_module(vs.active_module, shift);
        set_module(vs, next);
        return true;
    }

    // Ctrl+Alt+letra (APENAS Alt esquerdo, nunca AltGr!) -> ir direto ao módulo visível
    if ctrl && lalt && !ralt && (b'A' as u32..=b'Z' as u32).contains(&vk) {
        let ch = (vk as u8) as char;
        if let Some(m) = VorsModule::from_key(ch) {
            if vs.is_module_visible(m) {
                set_module(vs, m);
                return true;
            }
        }
    }

    // Navegação na Galeria de Seções
    if vs.showing_sections {
        vs.keyboard_focus = true;
        let list = vs.filtered_sections();
        if vk == VK_BACK.0 as u32 && !vs.section_query.is_empty() {
            vs.section_query.pop();
            vs.section_row = 0;
            return true;
        }
        if vk == VK_RETURN.0 as u32 {
            let pick = if list.contains(&vs.highlighted_section) {
                vs.highlighted_section
            } else if let Some(&first) = list.first() {
                first
            } else {
                return true;
            };
            set_module(vs, pick);
            return true;
        }
        if !list.is_empty() {
            let pos = list.iter().position(|&m| m == vs.highlighted_section).unwrap_or(0);
            let cols = vs.gallery_cols.max(1);
            let vis_rows = vs.gallery_visible_rows.max(1);
            let next_pos = match vk {
                x if x == VK_RIGHT.0 as u32 || (x == VK_TAB.0 as u32 && !shift) => (pos + 1).min(list.len() - 1),
                x if x == VK_LEFT.0 as u32 || (x == VK_TAB.0 as u32 && shift) => pos.saturating_sub(1),
                x if x == VK_DOWN.0 as u32 => (pos + cols).min(list.len() - 1),
                x if x == VK_UP.0 as u32 => pos.saturating_sub(cols),
                _ => pos,
            };
            if next_pos != pos || !list.contains(&vs.highlighted_section) {
                vs.highlighted_section = list[next_pos];
                let row = next_pos / cols;
                if row < vs.section_row {
                    vs.section_row = row;
                } else if row >= vs.section_row + vis_rows {
                    vs.section_row = row + 1 - vis_rows;
                }
                return true;
            }
        }
        return false;
    }

    // Atalhos específicos por página
    match vs.active_module {
        VorsModule::Music if vk == VK_SPACE.0 as u32 => {
            super::super::media_cmd(1, 0.0);
            return true;
        }
        VorsModule::Clipboard => {
            if ctrl && (b'1' as u32..=b'9' as u32).contains(&vk) {
                let idx = (vk - b'1' as u32) as usize;
                return paste_clip_index(vs, hwnd, clips, idx);
            }
            if vk == VK_BACK.0 as u32 && !vs.clip_query.is_empty() {
                vs.clip_query.pop();
                return true;
            }
            if vk == VK_RETURN.0 as u32 {
                return paste_clip_index(vs, hwnd, clips, vs.clip_highlight);
            }
            if vk == VK_DOWN.0 as u32 {
                vs.clip_highlight = (vs.clip_highlight + 1).min(clips.len().saturating_sub(1));
                return true;
            }
            if vk == VK_UP.0 as u32 {
                vs.clip_highlight = vs.clip_highlight.saturating_sub(1);
                return true;
            }
        }
        VorsModule::Timer => {
            if !vs.timer.running {
                match vk {
                    x if x == VK_LEFT.0 as u32 => {
                        vs.timer.selected_minutes = (vs.timer.selected_minutes - 1).clamp(1, 180);
                        return true;
                    }
                    x if x == VK_RIGHT.0 as u32 => {
                        vs.timer.selected_minutes = (vs.timer.selected_minutes + 1).clamp(1, 180);
                        return true;
                    }
                    x if x == VK_HOME.0 as u32 => {
                        vs.timer.selected_minutes = 1;
                        return true;
                    }
                    x if x == VK_END.0 as u32 => {
                        vs.timer.selected_minutes = 180;
                        return true;
                    }
                    x if x == VK_RETURN.0 as u32 => {
                        vs.timer.start(anim::now());
                        return true;
                    }
                    _ => {}
                }
            } else if vk == VK_SPACE.0 as u32 {
                vs.timer.toggle_pause(anim::now());
                return true;
            }
        }
        VorsModule::Scratchpad => {
            if ctrl && vk == b'T' as u32 {
                vs.pad.add_tab();
                return true;
            }
            if ctrl && vk == b'W' as u32 {
                vs.pad.close_current_tab();
                return true;
            }
            if ctrl && vk == b'C' as u32 && !vs.pad.editing {
                copy_text_to_clipboard(&vs.pad.active_tab().body);
                vs.pad.copied_at = anim::now();
                return true;
            }
            if vk == VK_BACK.0 as u32 && vs.pad.editing {
                let body = &mut vs.pad.active_tab_mut().body;
                if !body.is_empty() {
                    body.pop();
                    vs.pad.save();
                }
                return true;
            }
            if vk == VK_RETURN.0 as u32 && vs.pad.editing {
                vs.pad.active_tab_mut().body.push('\n');
                vs.pad.save();
                return true;
            }
        }
        VorsModule::Tools => {
            if !ctrl && !lalt && !ralt && (b'1' as u32..=b'9' as u32).contains(&vk) {
                let idx = (vk - b'1' as u32) as i32;
                run_tool_action(vs, hwnd, idx);
                return true;
            }
        }
        _ => {}
    }

    false
}

pub fn handle_char(vs: &mut VorsState, ch_u32: u32) -> bool {
    if !vs.open {
        return false;
    }
    let Some(ch) = char::from_u32(ch_u32) else { return false };
    if ch.is_control() {
        return false;
    }
    if vs.showing_sections {
        vs.section_search_focused = true;
        vs.section_query.push(ch);
        vs.section_row = 0;
        let list = vs.filtered_sections();
        if let Some(&first) = list.first() {
            vs.highlighted_section = first;
        }
        return true;
    }
    if vs.active_module == VorsModule::Clipboard {
        vs.clip_search_open = true;
        vs.clip_query.push(ch);
        vs.clip_highlight = 0;
        return true;
    }
    if vs.active_module == VorsModule::Scratchpad && vs.pad.editing {
        vs.pad.active_tab_mut().body.push(ch);
        vs.pad.save();
        return true;
    }
    false
}

pub fn handle_wheel(vs: &mut VorsState, delta: i32, p: Ponto) -> bool {
    let steps = (delta as f32 / 120.0).round() as i32;
    if steps == 0 || !vs.open {
        return false;
    }
    if vs.showing_sections {
        if steps < 0 {
            vs.section_row = vs.section_row.saturating_add((-steps) as usize);
        } else {
            vs.section_row = vs.section_row.saturating_sub(steps as usize);
        }
        return true;
    }
    // Roda sobre slider de volume/brilho ajusta em passos de 5%
    if let Some(h) = hit_at(vs, p) {
        match h.id {
            VorsHitId::CtrlVolSlider | VorsHitId::MixerMasterSlider => {
                let v = (vs.audio.vol_saida + steps as f32 * 0.05).clamp(0.0, 1.0);
                vs.audio.vol_saida = v;
                vs.audio.mudo_saida = v <= 0.005;
                audio_sessoes::definir_volume_saida(v);
                return true;
            }
            VorsHitId::MixerMicSlider => {
                let v = (vs.audio.vol_mic + steps as f32 * 0.05).clamp(0.0, 1.0);
                vs.audio.vol_mic = v;
                vs.audio.mudo_mic = v <= 0.005;
                audio_sessoes::definir_volume_mic(v);
                return true;
            }
            VorsHitId::MixerAppSlider => {
                if let Some(app) = vs.audio.apps.get_mut(h.arg as usize) {
                    app.volume = (app.volume + steps as f32 * 0.05).clamp(0.0, 1.0);
                    app.mudo = app.volume <= 0.005;
                    audio_sessoes::definir_app_audio(&app.exe, Some(app.volume), None);
                }
                return true;
            }
            VorsHitId::CtrlBriSlider => {
                let v = (vs.brightness_val + steps as f32 * 0.05).clamp(0.0, 1.0);
                vs.brightness_val = v;
                central::ilha_brilho(v);
                return true;
            }
            VorsHitId::TimerRuler => {
                vs.timer.selected_minutes = (vs.timer.selected_minutes - steps).clamp(1, 180);
                return true;
            }
            _ => {}
        }
    }
    let scroll_delta = -steps as f32 * 36.0;
    match vs.active_module {
        VorsModule::Mixer => vs.mixer_scroll = (vs.mixer_scroll + scroll_delta).max(0.0),
        VorsModule::Clipboard => vs.clip_scroll = (vs.clip_scroll + scroll_delta).max(0.0),
        VorsModule::Captures => vs.captures_scroll = (vs.captures_scroll + scroll_delta).max(0.0),
        VorsModule::Files => vs.files_scroll = (vs.files_scroll + scroll_delta).max(0.0),
        VorsModule::Calendar => vs.cal_scroll = (vs.cal_scroll + scroll_delta).max(0.0),
        VorsModule::Notifications => vs.notifs_scroll = (vs.notifs_scroll + scroll_delta).max(0.0),
        VorsModule::Downloads => vs.downloads_scroll = (vs.downloads_scroll + scroll_delta).max(0.0),
        VorsModule::Scratchpad => vs.pad.scroll = (vs.pad.scroll + scroll_delta).max(0.0),
        VorsModule::Agents if vs.agent_view_codexbar => vs.agent_cb_scroll = (vs.agent_cb_scroll + scroll_delta).max(0.0),
        _ => return false,
    }
    true
}

pub fn handle_drag_move(vs: &mut VorsState, p: Ponto) -> bool {
    if vs.timer.dragging_ruler {
        let dx = p.x - vs.timer.drag_start_x;
        let mins = (vs.timer.drag_start_min - dx / 14.0).round() as i32;
        vs.timer.selected_minutes = mins.clamp(1, 180);
        return true;
    }
    let Some((id, arg, rect)) = vs.dragging_slider else { return false };
    match id {
        VorsHitId::CtrlVolSlider => {
            let v = ((p.x - rect.left) / (rect.right - rect.left).max(1.0)).clamp(0.0, 1.0);
            vs.audio.vol_saida = v;
            vs.audio.mudo_saida = v <= 0.005;
            audio_sessoes::definir_volume_saida(v);
        }
        VorsHitId::CtrlBriSlider => {
            let v = ((p.x - rect.left) / (rect.right - rect.left).max(1.0)).clamp(0.0, 1.0);
            vs.brightness_val = v;
            central::ilha_brilho(v);
        }
        VorsHitId::MixerMasterSlider => {
            let v = (1.0 - (p.y - rect.top) / (rect.bottom - rect.top).max(1.0)).clamp(0.0, 1.0);
            vs.audio.vol_saida = v;
            vs.audio.mudo_saida = v <= 0.005;
            audio_sessoes::definir_volume_saida(v);
        }
        VorsHitId::MixerMicSlider => {
            let v = (1.0 - (p.y - rect.top) / (rect.bottom - rect.top).max(1.0)).clamp(0.0, 1.0);
            vs.audio.vol_mic = v;
            vs.audio.mudo_mic = v <= 0.005;
            audio_sessoes::definir_volume_mic(v);
        }
        VorsHitId::MixerAppSlider => {
            let v = (1.0 - (p.y - rect.top) / (rect.bottom - rect.top).max(1.0)).clamp(0.0, 1.0);
            if let Some(app) = vs.audio.apps.get_mut(arg as usize) {
                app.volume = v;
                app.mudo = v <= 0.005;
                audio_sessoes::definir_app_audio(&app.exe, Some(v), None);
            }
        }
        VorsHitId::MusicSeek => {
            let frac = ((p.x - rect.left) / (rect.right - rect.left).max(1.0)).clamp(0.0, 1.0) as f64;
            let len = super::super::s().m.len;
            let now = anim::now();
            if len > 1.0 && now - vs.last_seek_at >= 75.0 {
                vs.last_seek_at = now;
                super::super::media_cmd(5, frac * len);
            }
        }
        _ => return false,
    }
    true
}

pub fn handle_mousedown(vs: &mut VorsState, p: Ponto) -> bool {
    let Some(h) = hit_at(vs, p) else { return false };
    vs.press_hit = h.id;
    vs.press_arg = h.arg;
    match h.id {
        VorsHitId::CtrlVolSlider
        | VorsHitId::CtrlBriSlider
        | VorsHitId::MixerMasterSlider
        | VorsHitId::MixerMicSlider
        | VorsHitId::MixerAppSlider
        | VorsHitId::MusicSeek => {
            vs.dragging_slider = Some((h.id, h.arg, h.r));
            handle_drag_move(vs, p);
            true
        }
        VorsHitId::TimerRuler => {
            vs.timer.dragging_ruler = true;
            vs.timer.drag_start_x = p.x;
            vs.timer.drag_start_min = vs.timer.selected_minutes as f32;
            true
        }
        _ => false,
    }
}

pub fn handle_click(vs: &mut VorsState, hwnd: HWND, h: VorsHit, clips: &[String], shelf: &mut Vec<String>) -> bool {
    let now = anim::now();
    match h.id {
        VorsHitId::CompactStrip => {
            let m = if h.arg >= 0 {
                CompactActivity::PRIORITY
                    .iter()
                    .copied()
                    .find(|a| *a as i32 == h.arg)
                    .map(|a| a.target_module())
            } else {
                None
            };
            open_island(vs, hwnd, false, m);
        }
        VorsHitId::CompactMusicPlay => {
            super::super::media_cmd(1, 0.0);
        }
        VorsHitId::ActivityChip => {
            if let Some(act) = CompactActivity::PRIORITY.iter().copied().find(|a| *a as i32 == h.arg) {
                vs.selected_activity = Some(act);
                if let Some(comp) = vs.companion_activity {
                    if !act.can_pair_with(comp) {
                        vs.companion_activity = None;
                    }
                }
            }
        }
        VorsHitId::ActivityCombine => {
            if vs.companion_activity.is_some() {
                vs.companion_activity = None;
            } else if let Some(cand) = CompactActivity::PRIORITY.iter().copied().find(|a| *a as i32 == h.arg) {
                vs.companion_activity = Some(cand);
            }
        }
        VorsHitId::NoticeBody | VorsHitId::NoticeOpen => {
            let target = vs.notice.as_ref().and_then(|n| n.target_module);
            vs.notice = None;
            if let Some(m) = target {
                open_island(vs, hwnd, false, Some(m));
            }
        }
        VorsHitId::NoticeClose => {
            vs.notice = None;
        }
        VorsHitId::BackOrSections => {
            vs.showing_sections = !vs.showing_sections;
            vs.section_query.clear();
            vs.section_row = 0;
            vs.page_at = now;
            if vs.showing_sections {
                super::stop_live_capture();
            }
        }
        VorsHitId::PinButton => {
            vs.pinned = !vs.pinned;
        }
        VorsHitId::QuickCircle => {
            let slot = h.arg as usize;
            if slot < comum::vorssaint::CIRCLE_SLOTS && vs.cfg.custom.circle_visible[slot] {
                use comum::vorssaint::CircleAction;
                match vs.cfg.custom.circle_actions[slot] {
                    CircleAction::Sections => {
                        vs.showing_sections = !vs.showing_sections;
                        vs.section_query.clear();
                        vs.page_at = now;
                        if vs.showing_sections {
                            super::stop_live_capture();
                        }
                    }
                    CircleAction::Settings => {
                        collapse_island(vs, hwnd);
                        shell::open_settings("ilha");
                    }
                    CircleAction::Pin => {
                        vs.pinned = !vs.pinned;
                    }
                    CircleAction::KeepAwake => {
                        manter_acordado::alternar();
                    }
                    CircleAction::MicMute => {
                        let m = audio_sessoes::alternar_mudo_mic();
                        vs.audio.mudo_mic = m;
                    }
                    CircleAction::ScreenshotArea => {
                        collapse_island(vs, hwnd);
                        services::trigger_screenshot(4);
                    }
                    other => {
                        if let Some(m) = other.module_index().and_then(VorsModule::from_index) {
                            set_module(vs, m);
                        }
                    }
                }
            }
        }
        VorsHitId::GalleryTile => {
            if let Some(m) = VorsModule::from_index(h.arg as usize) {
                set_module(vs, m);
            }
        }
        VorsHitId::GalleryDot => {
            vs.section_row = h.arg.max(0) as usize;
        }
        VorsHitId::GallerySearch => {
            vs.section_search_focused = true;
        }
        VorsHitId::GallerySearchClear => {
            vs.section_query.clear();
            vs.section_row = 0;
        }
        // Controles
        VorsHitId::CtrlVolMute | VorsHitId::MixerMasterMute => {
            let m = audio_sessoes::alternar_mudo_saida();
            vs.audio.mudo_saida = m;
        }
        VorsHitId::CtrlVolOutput | VorsHitId::MixerOutputMenu | VorsHitId::MusicOutput => {
            show_output_menu(vs, hwnd);
        }
        VorsHitId::CtrlMusicPrev | VorsHitId::MusicPrev => super::super::media_cmd(3, 0.0),
        VorsHitId::CtrlMusicPlay | VorsHitId::MusicPlay => super::super::media_cmd(1, 0.0),
        VorsHitId::CtrlMusicNext | VorsHitId::MusicNext => super::super::media_cmd(2, 0.0),
        VorsHitId::MusicShuffle => {
            let want = !super::super::s().m.shuffle;
            super::super::media_cmd(4, if want { 1.0 } else { 0.0 });
        }
        VorsHitId::MusicLyricsToggle => {
            vs.music_show_lyrics = !vs.music_show_lyrics;
            if vs.music_show_lyrics {
                vs.music_show_queue = false;
                let st = super::super::s();
                if st.m.has {
                    crate::letra::pedir(&st.m.title, &st.m.artist, if st.m.len > 1.0 { st.m.len } else { 0.0 });
                }
            }
        }
        VorsHitId::MusicQueueToggle => {
            vs.music_show_queue = !vs.music_show_queue;
            if vs.music_show_queue {
                vs.music_show_lyrics = false;
            }
        }
        VorsHitId::CtrlShortcut => match h.arg {
            0 => set_module(vs, VorsModule::Mixer),
            1 => manter_acordado::alternar(),
            2 => set_module(vs, VorsModule::Timer),
            3 => set_module(vs, VorsModule::Calendar),
            4 => {
                let m = audio_sessoes::alternar_mudo_mic();
                vs.audio.mudo_mic = m;
            }
            5 => {
                collapse_island(vs, hwnd);
                services::trigger_screenshot(4);
            }
            6 => set_module(vs, VorsModule::Scratchpad),
            7 => set_module(vs, VorsModule::Tools),
            _ => {}
        },
        // Mixer
        VorsHitId::MixerMicMute => {
            let m = audio_sessoes::alternar_mudo_mic();
            vs.audio.mudo_mic = m;
        }
        VorsHitId::MixerAppMute => {
            if let Some(app) = vs.audio.apps.get_mut(h.arg as usize) {
                app.mudo = !app.mudo;
                audio_sessoes::definir_app_audio(&app.exe, None, Some(app.mudo));
            }
        }
        VorsHitId::MixerAppReset => {
            if let Some(app) = vs.audio.apps.get_mut(h.arg as usize) {
                app.volume = 1.0;
                app.mudo = false;
                audio_sessoes::definir_app_audio(&app.exe, Some(1.0), Some(false));
            }
        }
        VorsHitId::MixerAppPin => {
            if let Some(app) = vs.audio.apps.get(h.arg as usize) {
                let k = app.exe.to_lowercase();
                if !vs.pinned_apps.remove(&k) {
                    vs.pinned_apps.insert(k);
                }
            }
        }
        // Transferência (Clipboard)
        VorsHitId::ClipSearch => vs.clip_search_open = !vs.clip_search_open,
        VorsHitId::ClipPinFilter => vs.clip_pinned_only = !vs.clip_pinned_only,
        VorsHitId::ClipCompactToggle => vs.clip_compact = !vs.clip_compact,
        VorsHitId::ClipClear => {
            super::super::s().clips.retain(|c| vs.clip_pinned.contains(c));
            super::super::save_clips();
        }
        VorsHitId::ClipCard => {
            paste_clip_index(vs, hwnd, clips, h.arg as usize);
        }
        VorsHitId::ClipCopyBtn => {
            if let Some(txt) = filtered_clips(vs, clips).get(h.arg as usize) {
                if copy_text_to_clipboard(txt) {
                    vs.clip_copied_idx = h.arg;
                    vs.clip_copied_at = now;
                }
            }
        }
        VorsHitId::ClipPinBtn => {
            if let Some(txt) = filtered_clips(vs, clips).get(h.arg as usize).cloned() {
                if !vs.clip_pinned.remove(&txt) {
                    vs.clip_pinned.insert(txt);
                }
            }
        }
        VorsHitId::ClipDelBtn => {
            if let Some(txt) = filtered_clips(vs, clips).get(h.arg as usize).cloned() {
                super::super::s().clips.retain(|c| c != &txt);
                vs.clip_pinned.remove(&txt);
                super::super::save_clips();
            }
        }
        // Capturas
        VorsHitId::CapAction => match h.arg {
            0 => {
                collapse_island(vs, hwnd);
                services::trigger_screenshot(4);
            }
            1 => {
                collapse_island(vs, hwnd);
                services::trigger_screenshot(3);
            }
            2 => {
                collapse_island(vs, hwnd);
                services::trigger_screenshot(5);
            }
            3 | 4 => {
                if vs.color_picker_active {
                    let hex = services::format_hex(vs.picked_rgb);
                    copy_text_to_clipboard(&hex);
                    vs.picked_copied_at = now;
                    vs.color_picker_active = false;
                } else {
                    vs.color_picker_active = true;
                    if let Some(rgb) = services::sample_cursor_rgb() {
                        vs.picked_rgb = rgb;
                    }
                }
            }
            _ => {}
        },
        VorsHitId::CapPickerCancel => vs.color_picker_active = false,
        VorsHitId::CapItemOpen => {
            if let Some(it) = vs.captures.get(h.arg as usize) {
                services::open_path(&it.path);
            }
        }
        VorsHitId::CapItemCopy => {
            if let Some(it) = vs.captures.get(h.arg as usize) {
                copy_text_to_clipboard(&it.path);
            }
        }
        VorsHitId::CapItemShelf => {
            if let Some(it) = vs.captures.get(h.arg as usize) {
                super::super::shelf_add(&it.path);
            }
        }
        VorsHitId::CapItemDel => {
            if (h.arg as usize) < vs.captures.len() {
                vs.captures.remove(h.arg as usize);
            }
        }
        // Arquivos (Shelf)
        VorsHitId::FileTile => {
            let i = h.arg as usize;
            if !vs.selected_files.remove(&i) {
                vs.selected_files.insert(i);
            }
        }
        VorsHitId::FileCompress => {
            let paths: Vec<String> = if vs.selected_files.is_empty() {
                shelf.clone()
            } else {
                vs.selected_files.iter().filter_map(|&i| shelf.get(i).cloned()).collect()
            };
            services::compress_files_zip(&paths);
        }
        VorsHitId::FileOpenFolder => {
            if let Some(first) = vs.selected_files.iter().next().and_then(|&i| shelf.get(i)).or_else(|| shelf.first()) {
                services::reveal_in_explorer(first);
            }
        }
        VorsHitId::FileClear => {
            if vs.selected_files.is_empty() {
                shelf.clear();
            } else {
                let sel = std::mem::take(&mut vs.selected_files);
                let mut kept = Vec::new();
                for (i, p) in shelf.drain(..).enumerate() {
                    if !sel.contains(&i) {
                        kept.push(p);
                    }
                }
                *shelf = kept;
            }
            super::super::shelf_save();
        }
        // Sistema
        VorsHitId::SysCard => {
            vs.sys_detail = Some(h.arg as usize);
            vs.page_at = now;
        }
        VorsHitId::SysBack => {
            vs.sys_detail = None;
            vs.page_at = now;
        }
        // Ferramentas
        VorsHitId::ToolTile => run_tool_action(vs, hwnd, h.arg),
        VorsHitId::ToolConfirmTrash => {
            services::empty_recycle_bin();
            vs.tools_confirm_trash = false;
            vs.tools_feedback = tr("Lixeira esvaziada");
            vs.tools_feedback_at = now;
        }
        // Calendário
        VorsHitId::CalMonthToggle => vs.cal_show_month_grid = !vs.cal_show_month_grid,
        VorsHitId::CalPrev => {
            if vs.cal_show_month_grid {
                if vs.cal_month == 1 {
                    vs.cal_month = 12;
                    vs.cal_year -= 1;
                } else {
                    vs.cal_month -= 1;
                }
            } else {
                vs.cal_selected_day -= 7;
                let (y, m, _) = days_to_ymd(vs.cal_selected_day);
                vs.cal_year = y;
                vs.cal_month = m;
            }
        }
        VorsHitId::CalNext => {
            if vs.cal_show_month_grid {
                if vs.cal_month == 12 {
                    vs.cal_month = 1;
                    vs.cal_year += 1;
                } else {
                    vs.cal_month += 1;
                }
            } else {
                vs.cal_selected_day += 7;
                let (y, m, _) = days_to_ymd(vs.cal_selected_day);
                vs.cal_year = y;
                vs.cal_month = m;
            }
        }
        VorsHitId::CalToday => {
            let t = local_today_days();
            vs.cal_selected_day = t;
            let (y, m, _) = days_to_ymd(t);
            vs.cal_year = y;
            vs.cal_month = m;
        }
        VorsHitId::CalOpenApp => services::open_calendar_app(),
        VorsHitId::CalDay => {
            vs.cal_selected_day = h.arg as i64;
        }
        VorsHitId::CalJoin => {
            if let Some(ev) = vs.cal_events.get(h.arg as usize) {
                if let Some(url) = &ev.meeting_url {
                    services::open_path(url);
                }
            }
        }
        // Notificações
        VorsHitId::NotifOpen => {
            if let Some(nt) = vs.notifs.get(h.arg as usize).cloned() {
                notificacoes::abrir_nota(&nt);
                collapse_island(vs, hwnd);
            }
        }
        VorsHitId::NotifDismiss => {
            if let Some(nt) = vs.notifs.get(h.arg as usize) {
                let id = nt.id;
                notificacoes::descartar(id);
                vs.notifs.retain(|x| x.id != id);
            }
        }
        VorsHitId::NotifClearAll => {
            if vs.notifs_confirm_clear {
                notificacoes::limpar_todas();
                vs.notifs.clear();
                vs.notifs_confirm_clear = false;
            } else {
                vs.notifs_confirm_clear = true;
            }
        }
        // Timer
        VorsHitId::TimerTab => {
            if !vs.timer.running {
                vs.timer.mode = match h.arg {
                    1 => TimerMode::Stopwatch,
                    2 => TimerMode::Pomodoro,
                    _ => TimerMode::Countdown,
                };
            }
        }
        VorsHitId::TimerStart => vs.timer.start(now),
        VorsHitId::TimerPause => vs.timer.toggle_pause(now),
        VorsHitId::TimerStop => vs.timer.stop(),
        VorsHitId::TimerNextPhase => vs.timer.next_pomodoro_phase(now),
        VorsHitId::TimerPomoPreset => match h.arg {
            0 => vs.timer.pomo_focus_min = match vs.timer.pomo_focus_min { 15 => 25, 25 => 45, 45 => 50, _ => 15 },
            1 => vs.timer.pomo_short_min = match vs.timer.pomo_short_min { 5 => 10, _ => 5 },
            2 => vs.timer.pomo_long_min = match vs.timer.pomo_long_min { 15 => 20, 20 => 30, _ => 15 },
            3 => vs.timer.pomo_cycles = match vs.timer.pomo_cycles { 2 => 4, 4 => 6, _ => 2 },
            _ => {}
        },
        // Câmera
        VorsHitId::CamStart => camera_previa::iniciar(None),
        VorsHitId::CamStop => camera_previa::parar(),
        VorsHitId::CamSwitchDevice => {
            let st = camera_previa::estado();
            if st.dispositivos.len() > 1 {
                let idx = st.dispositivos.iter().position(|d| d.link == st.dispositivo_atual).unwrap_or(0);
                let next = &st.dispositivos[(idx + 1) % st.dispositivos.len()];
                camera_previa::iniciar(Some(next.link.clone()));
            }
        }
        // Downloads
        VorsHitId::DownOpenFolder => {
            let dir = services::downloads_dir();
            services::open_path(&dir.to_string_lossy());
        }
        VorsHitId::DownOpen => {
            if let Some(d) = vs.downloads.get(h.arg as usize) {
                services::open_path(&d.path);
            }
        }
        VorsHitId::DownReveal => {
            if let Some(d) = vs.downloads.get(h.arg as usize) {
                services::reveal_in_explorer(&d.path);
            }
        }
        VorsHitId::DownToShelf => {
            if let Some(d) = vs.downloads.get(h.arg as usize) {
                super::super::shelf_add(&d.path);
            }
        }
        // Bloco Rápido (Scratchpad)
        VorsHitId::PadTab => {
            let idx = h.arg as usize;
            if idx < vs.pad.tabs.len() {
                vs.pad.current = idx;
                vs.pad.scroll = 0.0;
            }
        }
        VorsHitId::PadAddTab => vs.pad.add_tab(),
        VorsHitId::PadCloseTab => vs.pad.close_current_tab(),
        VorsHitId::PadTogglePreview => {
            vs.pad.preview = !vs.pad.preview;
            if vs.pad.preview {
                vs.pad.editing = false;
            }
        }
        VorsHitId::PadCopyAll => {
            copy_text_to_clipboard(&vs.pad.active_tab().body);
            vs.pad.copied_at = now;
        }
        VorsHitId::PadOpenNotes => services::open_notes_app(),
        VorsHitId::PadEditor => {
            vs.pad.editing = true;
            unsafe {
                let _ = SetForegroundWindow(hwnd);
                let _ = SetFocus(hwnd);
            }
        }
        // Agentes (T3 Code + complemento CodexBar)
        VorsHitId::AgentPeriod => {
            vs.agent_period = (h.arg as u8).min(2);
            vs.agent_view_codexbar = false;
            super::sync_targets(false);
        }
        VorsHitId::AgentViewToggle => {
            vs.agent_view_codexbar = h.arg != 0;
            vs.agent_cb_scroll = 0.0;
            vs.page_at = now;
            super::sync_targets(false);
        }
        VorsHitId::AgentOpenT3 => {
            let _ = crate::ia_uso::abrir_t3_code();
        }
        VorsHitId::AgentCodexBarRefresh => {
            crate::ia_uso::forcar_codexbar();
        }
        VorsHitId::AgentCodexBarAction => {
            let fase = comum::codexbar::FASE.load(std::sync::atomic::Ordering::SeqCst);
            if fase == 1 || fase == 2 {
                comum::codexbar::CANCELA.store(true, std::sync::atomic::Ordering::SeqCst);
            } else if comum::codexbar::instalado() {
                shell::open_settings("ilha");
            } else {
                shell::set_setting("codexbar_ativo", "1");
                comum::codexbar::baixa(|| {
                    crate::ia_uso::forcar_codexbar();
                    super::notify_host();
                });
            }
        }
        VorsHitId::AgentOpenPanel => {
            shell::open_settings("ilha");
        }
        // Vigia
        VorsHitId::WatchStart => {
            let target = if vs.prev_foreground != 0 {
                Some(HWND(vs.prev_foreground as *mut _))
            } else {
                None
            };
            vigia_tela::iniciar_janela(target);
        }
        VorsHitId::WatchRule => vigia_tela::alternar_regra(),
        VorsHitId::WatchStop => vigia_tela::parar(),
        _ => return false,
    }
    true
}

fn run_tool_action(vs: &mut VorsState, hwnd: HWND, idx: i32) {
    let now = anim::now();
    match idx {
        0 => manter_acordado::alternar(),
        1 => services::toggle_dark_mode(),
        2 => {
            let m = audio_sessoes::alternar_mudo_mic();
            vs.audio.mudo_mic = m;
        }
        3 => {
            collapse_island(vs, hwnd);
            services::trigger_screenshot(4);
        }
        4 => {
            set_module(vs, VorsModule::Captures);
            vs.color_picker_active = true;
        }
        5 => services::toggle_desktop_icons(),
        6 => crate::mesa::toggle_hidden(),
        7 => {
            if vs.tools_confirm_trash {
                services::empty_recycle_bin();
                vs.tools_confirm_trash = false;
                vs.tools_feedback = tr("Lixeira esvaziada");
                vs.tools_feedback_at = now;
            } else {
                vs.tools_confirm_trash = true;
            }
        }
        8 => {
            collapse_island(vs, hwnd);
            services::lock_screen();
        }
        9 => {
            collapse_island(vs, hwnd);
            services::display_off();
        }
        10 => {
            collapse_island(vs, hwnd);
            services::open_spotlight();
        }
        11 => set_module(vs, VorsModule::Scratchpad),
        12 => {
            let cur = super::super::s().clips.front().cloned().unwrap_or_default();
            if let Some(cleaned) = services::clean_tracking_url(&cur) {
                copy_text_to_clipboard(&cleaned);
                vs.tools_feedback = tr("URL limpa e copiada");
            } else {
                vs.tools_feedback = tr("Nenhuma URL na transferência");
            }
            vs.tools_feedback_at = now;
        }
        13 => {
            collapse_island(vs, hwnd);
            services::open_force_quit();
        }
        _ => {}
    }
}

fn show_output_menu(vs: &mut VorsState, hwnd: HWND) {
    vs.audio = audio_sessoes::ler_snapshot();
    if vs.audio.saidas.is_empty() {
        return;
    }
    let mut items = Vec::new();
    for (i, out) in vs.audio.saidas.iter().enumerate() {
        items.push(Item::new(out.nome.clone(), (i + 1) as i32).checked(out.padrao));
    }
    let mut pt_scr = POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut pt_scr);
    }
    vs.menu_active = true;
    let pick = comum::ctxmenu::show_items(hwnd, pt_scr, &items);
    vs.menu_active = false;
    if pick > 0 {
        if let Some(out) = vs.audio.saidas.get((pick - 1) as usize) {
            audio_sessoes::trocar_saida_padrao(&out.id);
            vs.audio = audio_sessoes::ler_snapshot();
        }
    }
}

pub fn filtered_clips(vs: &VorsState, clips: &[String]) -> Vec<String> {
    let q = fold_ascii(&vs.clip_query);
    let mut out: Vec<String> = clips
        .iter()
        .filter(|c| !vs.clip_pinned_only || vs.clip_pinned.contains(*c))
        .filter(|c| q.is_empty() || fold_ascii(c).contains(&q))
        .cloned()
        .collect();
    // Fixados primeiro
    out.sort_by_key(|c| if vs.clip_pinned.contains(c) { 0 } else { 1 });
    out
}

pub fn copy_text_to_clipboard(txt: &str) -> bool {
    let st = super::super::s();
    st.self_copy = true;
    if txt.starts_with("\x01") {
        super::super::copy_text(txt);
        return true;
    }
    let ok = comum::clipboard_set_text(st.wnd, txt);
    if !ok {
        st.self_copy = false;
    }
    ok
}

fn paste_clip_index(vs: &mut VorsState, hwnd: HWND, clips: &[String], idx: usize) -> bool {
    let list = filtered_clips(vs, clips);
    let Some(txt) = list.get(idx).cloned() else { return false };
    if !copy_text_to_clipboard(&txt) {
        return false;
    }
    let prev_raw = vs.prev_foreground;
    collapse_island(vs, hwnd);
    if prev_raw == 0 {
        return true;
    }
    // Envia Ctrl+V apenas se a janela anterior realmente recebeu foco de volta
    std::thread::spawn(move || {
        let prev = HWND(prev_raw as *mut _);
        for _ in 0..8 {
            unsafe {
                if !IsWindow(prev).as_bool() {
                    return;
                }
                if GetForegroundWindow() == prev {
                    break;
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        unsafe {
            if !IsWindow(prev).as_bool() || GetForegroundWindow() != prev {
                return;
            }
            let down = |vk: VIRTUAL_KEY| INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT { wVk: vk, ..Default::default() },
                },
            };
            let up = |vk: VIRTUAL_KEY| INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT { wVk: vk, dwFlags: KEYEVENTF_KEYUP, ..Default::default() },
                },
            };
            let seq = [down(VK_CONTROL), down(VK_V), up(VK_V), up(VK_CONTROL)];
            let _ = SendInput(&seq, std::mem::size_of::<INPUT>() as i32);
        }
    });
    true
}

/// Ponto da janela em pt a partir de `LPARAM` do Win32.
pub fn pt_from_lparam(l: LPARAM, scale: f32) -> Ponto {
    comum::pt(get_x_lparam(l) as f32 / scale.max(0.5), get_y_lparam(l) as f32 / scale.max(0.5))
}

pub fn should_show_activity_picker(vs: &VorsState, has_media_playing: bool) -> bool {
    vs.hover_in && !vs.open && vs.notice.is_none() && activities::active_activities(vs, has_media_playing).len() >= 2
}

#[allow(unused_variables)]
pub fn is_valid_wparam_lbutton(wp: WPARAM) -> bool {
    (wp.0 & 1) != 0
}
