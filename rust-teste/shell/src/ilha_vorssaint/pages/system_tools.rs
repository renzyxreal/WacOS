//! Módulos de sistema, ferramentas rápidas e capturas do modo Vorssaint:
//! - Sistema (cartões de métricas + detalhe com gráfico sparkline ao vivo)
//! - Ferramentas (grade 76x72 com 14 utilitários reais do Windows + atalhos 1–9)
//! - Capturas (botões Região/Tela cheia/Barra + Conta-gotas GDI ao vivo + galeria recente)
use comum::windows::core::w as wlit;
use comum::windows::Win32::Graphics::Direct2D::Common::{D2D1_FIGURE_BEGIN_HOLLOW, D2D1_FIGURE_END_OPEN};
use comum::windows::Win32::Graphics::Direct2D::*;
use comum::windows::Win32::Graphics::DirectWrite::*;
use comum::windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
use comum::windows::Win32::System::SystemInformation::{GetTickCount64, GlobalMemoryStatusEx, MEMORYSTATUSEX};
use comum::{col, ell, pt, rf, tr, Cor, RectF};

use crate::{manter_acordado, mesa, ui};
use super::super::activities::read_battery;
use super::super::components::*;
use super::super::model::*;
use super::super::services;

// ================= 7. SISTEMA (MONITOR + DETALHE)
#[allow(clippy::too_many_arguments)]
pub unsafe fn draw_system(
    dc: &ID2D1DeviceContext,
    br: &ID2D1SolidColorBrush,
    vs: &mut VorsState,
    band: RectF,
    page: RectF,
    cpu_now: f32,
    mem_now: f32,
    net_down: f64,
    net_up: f64,
    cpu_hist: &[f32],
    mem_hist: &[f32],
    net_hist: &[f32],
) {
    // Dispara leitor PDH/NVML de GPU & Discos do WacOS
    super::super::super::pc_olha();
    let pci = super::super::super::pc_info();

    // Memória em GB
    let mut ms = MEMORYSTATUSEX {
        dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    let (mem_used_gb, mem_tot_gb) = if GlobalMemoryStatusEx(&mut ms).is_ok() && ms.ullTotalPhys > 0 {
        (
            (ms.ullTotalPhys - ms.ullAvailPhys) as f64 / 1_073_741_824.0,
            ms.ullTotalPhys as f64 / 1_073_741_824.0,
        )
    } else {
        (0.0, 0.0)
    };

    // Disco C:
    let (mut free_b, mut tot_b) = (0u64, 0u64);
    let (disk_frac, disk_lbl) = if GetDiskFreeSpaceExW(wlit!("C:\\"), Some(&mut free_b), Some(&mut tot_b), None).is_ok() && tot_b > 0 {
        let free_gb = free_b as f64 / 1_073_741_824.0;
        let used_f = (1.0 - free_b as f64 / tot_b as f64) as f32;
        (used_f, format!("{free_gb:.0} GB {}", tr("livres")))
    } else {
        (0.0, "--".into())
    };

    let (bat_pct, bat_ac) = read_battery();
    let uptime_min = GetTickCount64() / 60_000;
    let uptime_str = format!("{}h {:02}m", uptime_min / 60, uptime_min % 60);

    // Subpágina de detalhe ao clicar em um cartão
    if let Some(detail) = vs.sys_detail {
        let titles = ["CPU", "GPU", "Memória", "Disco (C:)", "Rede", "Bateria"];
        let title = tr(titles.get(detail).copied().unwrap_or("Sistema"));
        draw_text(dc, br, &title, 13.0, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_LEADING, rf(band.left + 4.0, band.top, band.right, band.bottom), C_WHITE);

        fill_squircle(dc, br, page, 18.0, C_CTL);
        let (big_val, sub_val, hist, tint): (String, String, Vec<f32>, Cor) = match detail {
            0 => (format!("{:.0}%", cpu_now * 100.0), tr("Processador"), cpu_hist.to_vec(), C_BLUE),
            1 => (
                format!("{:.0}%", pci.gpu_now * 100.0),
                if pci.temp > 0.0 { format!("{} · {:.0}°C", pci.gpu_nome, pci.temp) } else { pci.gpu_nome.clone() },
                pci.gpu.iter().copied().collect(),
                C_PURPLE,
            ),
            2 => (format!("{:.0}%", mem_now * 100.0), format!("{mem_used_gb:.1} / {mem_tot_gb:.0} GB"), mem_hist.to_vec(), C_GREEN),
            3 => (format!("{:.0}%", disk_frac * 100.0), disk_lbl, vec![disk_frac; 12], C_ORANGE),
            4 => {
                let norm = net_hist.iter().copied().fold(100_000.0f32, f32::max);
                let h: Vec<f32> = net_hist.iter().map(|&v| (v / norm).clamp(0.0, 1.0)).collect();
                (format!("{}/s", fmt_bytes(net_down as u64)), format!("↑ {}/s", fmt_bytes(net_up as u64)), h, C_MINT)
            }
            _ => (format!("{bat_pct}%"), format!("{} · {uptime_str}", tr(if bat_ac { "Carregando" } else { "Bateria" })), vec![bat_pct as f32 / 100.0; 12], C_GREEN),
        };
        draw_mono(dc, br, &big_val, 30.0, DWRITE_FONT_WEIGHT_MEDIUM, DWRITE_TEXT_ALIGNMENT_LEADING, rf(page.left + 16.0, page.top + 12.0, page.right - 16.0, page.top + 52.0), C_WHITE);
        draw_text(dc, br, &sub_val, 12.0, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_LEADING, rf(page.left + 16.0, page.top + 52.0, page.right - 16.0, page.top + 72.0), C_TEXT2);
        draw_sparkline(dc, br, rf(page.left + 16.0, page.top + 84.0, page.right - 16.0, page.bottom - 16.0), &hist, tint);
        return;
    }

    // Grade balanceada de 6 cartões de métricas (squircle r18, 1.015 hover scale)
    let (gpu_has, gpu_val, gpu_temp) = if pci.tem_gpu {
        (true, pci.gpu_now, pci.temp)
    } else if vs.foto_mode.is_some() {
        (true, 0.24, 54.0)
    } else {
        (false, 0.0, 0.0)
    };
    let cards: [(&str, String, String, Option<f32>, Cor, Option<String>); 6] = [
        ("cpu", "CPU".into(), format!("{:.0}%", cpu_now * 100.0), Some(cpu_now), if cpu_now >= 0.85 { C_ORANGE } else { C_BLUE }, None),
        (
            "display",
            "GPU".into(),
            if gpu_has { format!("{:.0}%", gpu_val * 100.0) } else { "--".into() },
            if gpu_has { Some(gpu_val) } else { None },
            if gpu_val >= 0.85 { C_ORANGE } else { C_PURPLE },
            if gpu_temp > 0.0 { Some(format!("{:.0}°C", gpu_temp)) } else { None },
        ),
        ("memorychip", tr("Memória"), format!("{:.0}%", mem_now * 100.0), Some(mem_now), if mem_now >= 0.85 { C_ORANGE } else { C_GREEN }, Some(format!("{mem_used_gb:.1}G"))),
        ("internaldrive", tr("Disco"), format!("{:.0}%", disk_frac * 100.0), Some(disk_frac), if disk_frac >= 0.90 { C_ORANGE } else { col(0.65, 0.68, 0.78, 1.0) }, Some(disk_lbl)),
        ("network", tr("Rede"), format!("{}/s", fmt_bytes(net_down as u64)), None, C_MINT, Some(format!("↑ {}/s", fmt_bytes(net_up as u64)))),
        (
            if bat_ac { "battery.100percent.bolt" } else { "battery.100percent" },
            tr("Bateria"),
            format!("{bat_pct}%"),
            Some(bat_pct as f32 / 100.0),
            if !bat_ac && bat_pct <= 20 { C_ORANGE } else { C_GREEN },
            Some(uptime_str),
        ),
    ];

    let inset = ((page.right - page.left) * 0.012).ceil() + 1.0;
    let gap = 8.0f32;
    let cols = if page.right - page.left >= 390.0 { 3usize } else { 2usize };
    let cw = (page.right - page.left - 2.0 * inset - (cols - 1) as f32 * gap) / cols as f32;
    let ch = ((page.bottom - page.top - gap) / 2.0).clamp(66.0, 96.0);

    for (i, (sym, title, val, frac, tint, detail)) in cards.iter().enumerate() {
        let c = i % cols;
        let row = i / cols;
        let mut r = rf(
            page.left + inset + c as f32 * (cw + gap),
            page.top + row as f32 * (ch + gap),
            page.left + inset + c as f32 * (cw + gap) + cw,
            page.top + row as f32 * (ch + gap) + ch,
        );
        let hovered = vs.hover_hit == VorsHitId::SysCard && vs.hover_arg == i as i32;
        if hovered {
            let ex = cw * 0.012;
            let ey = ch * 0.012;
            r = rf(r.left - ex, r.top - ey, r.right + ex, r.bottom + ey);
        }
        fill_squircle(dc, br, r, 18.0, if hovered { C_CTL_SEL } else { C_CTL });
        draw_icon(dc, br, sym, box_around(r.left + 16.0, r.top + 15.0, 12.0, 12.0), C_TEXT2);
        draw_text(dc, br, title, 10.5, DWRITE_FONT_WEIGHT_MEDIUM, DWRITE_TEXT_ALIGNMENT_LEADING, rf(r.left + 26.0, r.top + 7.0, r.right - 10.0, r.top + 23.0), C_TEXT2);

        let val_size = if val.len() > 6 { 15.0 } else { 21.0 };
        draw_mono(dc, br, val, val_size, DWRITE_FONT_WEIGHT_MEDIUM, DWRITE_TEXT_ALIGNMENT_LEADING, rf(r.left + 12.0, r.top + 24.0, r.right - 12.0, r.top + 50.0), C_WHITE);
        if let Some(f) = frac {
            draw_meter(dc, br, rf(r.left + 12.0, r.bottom - 14.0, r.right - 12.0, r.bottom - 9.0), *f, *tint);
        } else if let Some(d) = detail {
            draw_mono(dc, br, d, 10.5, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_LEADING, rf(r.left + 12.0, r.bottom - 20.0, r.right - 12.0, r.bottom - 6.0), C_TEXT2);
        }
        if let Some(d) = detail {
            if frac.is_some() {
                draw_mono(dc, br, d, 9.5, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_TRAILING, rf(r.left + 50.0, r.top + 7.0, r.right - 10.0, r.top + 23.0), C_TEXT3);
            }
        }
        vs.hits.push(VorsHit { id: VorsHitId::SysCard, r, arg: i as i32 });
    }
}

unsafe fn draw_sparkline(dc: &ID2D1DeviceContext, br: &ID2D1SolidColorBrush, r: RectF, vals: &[f32], tint: Cor) {
    if vals.len() < 2 {
        return;
    }
    let w_ = r.right - r.left;
    let h_ = r.bottom - r.top;
    br.SetColor(&col(1.0, 1.0, 1.0, 0.06));
    dc.DrawLine(pt(r.left, r.bottom), pt(r.right, r.bottom), br, 1.0, None);
    dc.DrawLine(pt(r.left, r.top + h_ * 0.5), pt(r.right, r.top + h_ * 0.5), br, 1.0, None);

    if let Ok(geo) = ui::d2d().CreatePathGeometry() {
        if let Ok(sk) = geo.Open() {
            let n = vals.len();
            for (i, &v) in vals.iter().enumerate() {
                let x = r.left + (i as f32 / (n - 1) as f32) * w_;
                let y = r.bottom - v.clamp(0.0, 1.0) * (h_ - 6.0) - 2.0;
                if i == 0 {
                    sk.BeginFigure(pt(x, y), D2D1_FIGURE_BEGIN_HOLLOW);
                } else {
                    sk.AddLine(pt(x, y));
                }
            }
            sk.EndFigure(D2D1_FIGURE_END_OPEN);
            if sk.Close().is_ok() {
                br.SetColor(&tint);
                dc.DrawGeometry(&geo, br, 2.0, None);
            }
        }
    }
}

// ================= 8. FERRAMENTAS RÁPIDAS (TOOLS)
pub unsafe fn draw_tools(
    dc: &ID2D1DeviceContext,
    br: &ID2D1SolidColorBrush,
    vs: &mut VorsState,
    band: RectF,
    page: RectF,
    now_ms: f64,
) {
    // Feedback rápido na banda (ex.: "URL limpa e copiada", "Lixeira esvaziada")
    let fb_right = if vs.tools_confirm_trash { (band.right - 118.0).max(band.left + 40.0) } else { band.right };
    if !vs.tools_feedback.is_empty() && now_ms - vs.tools_feedback_at < 3000.0 {
        draw_text(dc, br, &vs.tools_feedback, 11.5, DWRITE_FONT_WEIGHT_MEDIUM, DWRITE_TEXT_ALIGNMENT_LEADING, rf(band.left + 4.0, band.top, fb_right, band.bottom), C_GREEN);
    }
    if vs.tools_confirm_trash {
        let cy = (band.top + band.bottom) * 0.5;
        let cf_r = rf(band.right - 110.0, cy - 13.0, band.right, cy + 13.0);
        draw_pill_btn(dc, br, cf_r, &tr("Confirmar?"), with_alpha(C_RED, 0.25), C_RED, vs.hover_hit == VorsHitId::ToolConfirmTrash);
        vs.hits.push(VorsHit { id: VorsHitId::ToolConfirmTrash, r: cf_r, arg: 0 });
    }

    let ka_on = vs.foto_keep_awake.as_ref().map(|k| k.ativo).unwrap_or_else(manter_acordado::ativo);
    let dark_on = ui::dark();
    let mic_m = vs.audio.mudo_mic;
    let desk_on = services::desktop_icons_shown();
    let hid_on = mesa::show_hidden();

    let items: [(&str, String, bool, Cor); 14] = [
        ("cup.and.saucer.fill", tr("Acordado"), ka_on, C_YELLOW),
        ("moon.fill", tr("Tema Escuro"), dark_on, C_PURPLE),
        (if mic_m { "mic.slash.fill" } else { "mic.fill" }, tr("Mudo Mic"), mic_m, C_RED),
        ("camera.viewfinder", tr("Capturas"), false, C_WHITE),
        ("eyedropper", tr("Conta-gotas"), false, C_PINK),
        ("desktopcomputer", tr("Ícones da Mesa"), desk_on, C_BLUE),
        ("eye", tr("Ocultos"), hid_on, C_MINT),
        ("trash", tr("Esvaziar Lixeira"), vs.tools_confirm_trash, C_RED),
        ("lock.fill", tr("Bloquear"), false, C_WHITE),
        ("display", tr("Apagar Tela"), false, C_WHITE),
        ("magnifyingglass", "Spotlight".into(), false, C_WHITE),
        ("note.text", tr("Bloco Rápido"), false, C_WHITE),
        ("link", tr("Limpar URL"), false, C_MINT),
        ("xmark.circle.fill", tr("Forçar Encerrar"), false, C_ORANGE),
    ];

    let gap = 6.0f32;
    let cols = if page.right - page.left >= 480.0 { 7usize } else { 5usize };
    let tw = (page.right - page.left - (cols - 1) as f32 * gap) / cols as f32;
    let compact_rows = cols == 5;
    let th = if compact_rows { 61.0f32 } else { 72.0f32 };
    let well_sz = if compact_rows { 30.0f32 } else { 34.0f32 };
    let well_cy = if compact_rows { 17.0f32 } else { 22.0f32 };

    for (i, (sym, title, active, accent)) in items.iter().enumerate() {
        let c = i % cols;
        let row = i / cols;
        let x = page.left + c as f32 * (tw + gap);
        let y = page.top + row as f32 * (th + gap);
        if y + th > page.bottom + 8.0 {
            break;
        }
        let r = rf(x, y, x + tw, y + th);
        let hovered = vs.hover_hit == VorsHitId::ToolTile && vs.hover_arg == i as i32;
        let cx = (r.left + r.right) * 0.5;
        let well = box_around(cx, r.top + well_cy, well_sz, well_sz);
        fill_squircle(dc, br, well, if compact_rows { 12.0 } else { 14.0 }, if hovered { col(1.0, 1.0, 1.0, 0.14) } else { C_CTL });
        draw_icon(dc, br, sym, box_around(cx, r.top + well_cy, if compact_rows { 15.0 } else { 16.5 }, if compact_rows { 15.0 } else { 16.5 }), if *active { *accent } else { col(1.0, 1.0, 1.0, 0.85) });
        if *active {
            br.SetColor(&C_GREEN);
            dc.FillEllipse(&ell(pt(well.right - 3.0, well.top + 3.0), 3.2, 3.2), br);
        }
        draw_text_wrap(
            dc,
            br,
            title,
            if compact_rows { 9.5 } else { 10.0 },
            DWRITE_FONT_WEIGHT_MEDIUM,
            DWRITE_TEXT_ALIGNMENT_CENTER,
            rf(r.left, well.bottom + 3.0, r.right, r.bottom),
            if hovered { C_WHITE } else { C_TEXT2 },
        );
        vs.hits.push(VorsHit { id: VorsHitId::ToolTile, r, arg: i as i32 });
    }
}

// ================= 5. CAPTURAS + CONTA-GOTAS AO VIVO
pub unsafe fn draw_captures(
    dc: &ID2D1DeviceContext,
    br: &ID2D1SolidColorBrush,
    vs: &mut VorsState,
    band: RectF,
    page: RectF,
    now_ms: f64,
) {
    let cy = (band.top + band.bottom) * 0.5;
    // Barra de ferramentas de captura na banda (Região, Tela, Snip, Cor)
    let actions = [
        (0, "camera.viewfinder", tr("Área")),
        (1, "display", tr("Tela")),
        (2, "rectangle.3.group", "Snip".into()),
        (3, "eyedropper", tr("Cor")),
    ];
    let mut ax = band.left;
    for (id, sym, lbl) in actions {
        let w_ = (measure_text_w(&lbl, 11.0, DWRITE_FONT_WEIGHT_MEDIUM) + 32.0).min(110.0);
        if ax + w_ > band.right {
            break;
        }
        let r = rf(ax, cy - 13.0, ax + w_, cy + 13.0);
        let active = id == 3 && vs.color_picker_active;
        let hov = vs.hover_hit == VorsHitId::CapAction && vs.hover_arg == id;
        fill_squircle(dc, br, r, 9.0, if active { with_alpha(C_PINK, 0.24) } else if hov { C_CTL_SEL } else { C_CTL });
        draw_icon(dc, br, sym, box_around(r.left + 13.0, cy, 12.5, 12.5), if active { C_PINK } else { C_WHITE });
        draw_text(dc, br, &lbl, 11.0, DWRITE_FONT_WEIGHT_MEDIUM, DWRITE_TEXT_ALIGNMENT_LEADING, rf(r.left + 24.0, r.top, r.right - 6.0, r.bottom), if active { C_PINK } else { C_WHITE });
        vs.hits.push(VorsHit { id: VorsHitId::CapAction, r, arg: id });
        ax += w_ + 6.0;
    }

    // Modo Conta-gotas ao vivo (amostra o pixel sob o cursor)
    if vs.color_picker_active {
        let card = rf(page.left, page.top, page.right, page.top + 86.0);
        fill_squircle(dc, br, card, 16.0, C_CTL);
        let (r8, g8, b8) = vs.picked_rgb;
        let sw = rf(card.left + 14.0, card.top + 14.0, card.left + 72.0, card.bottom - 14.0);
        fill_squircle(dc, br, sw, 12.0, col(r8 as f32 / 255.0, g8 as f32 / 255.0, b8 as f32 / 255.0, 1.0));
        stroke_squircle(dc, br, sw, 12.0, 1.0, C_HAIR);
        let hex = services::format_hex(vs.picked_rgb);
        draw_mono(dc, br, &hex, 20.0, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_LEADING, rf(sw.right + 14.0, card.top + 14.0, card.right - 110.0, card.top + 44.0), C_WHITE);
        draw_mono(dc, br, &format!("RGB({r8}, {g8}, {b8})"), 11.5, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_LEADING, rf(sw.right + 14.0, card.top + 46.0, card.right - 110.0, card.bottom - 12.0), C_TEXT2);
        let copy_r = rf(card.right - 96.0, card.top + 28.0, card.right - 14.0, card.top + 58.0);
        draw_pill_btn(dc, br, copy_r, &tr("Copiar"), with_alpha(C_PINK, 0.24), C_PINK, vs.hover_hit == VorsHitId::CapAction && vs.hover_arg == 4);
        vs.hits.push(VorsHit { id: VorsHitId::CapAction, r: copy_r, arg: 4 });
        return;
    }

    let mut cards_top = page.top;
    if now_ms - vs.picked_copied_at < 2500.0 {
        let banner = rf(page.left, page.top, page.right, page.top + 24.0);
        draw_text(dc, br, &format!("{} {}", tr("Cor copiada"), services::format_hex(vs.picked_rgb)), 11.5, DWRITE_FONT_WEIGHT_MEDIUM, DWRITE_TEXT_ALIGNMENT_LEADING, banner, C_GREEN);
        cards_top += 28.0;
    }
    let list_r = rf(page.left, cards_top, page.right, page.bottom);

    if vs.captures.is_empty() {
        draw_empty_state(dc, br, list_r, "camera.viewfinder", &tr("Nenhuma captura recente"));
        return;
    }

    // Rail de cartões de capturas recentes (236 x 84, r16)
    let cw = ((list_r.right - list_r.left - 8.0) * 0.5).clamp(180.0, 248.0);
    let ch = 78.0f32;
    let gap = 8.0f32;
    let items = vs.captures.clone();
    let total_rows = items.len().div_ceil(2);
    let max_cs = (total_rows as f32 * (ch + gap) - gap - (list_r.bottom - list_r.top)).max(0.0);
    vs.captures_scroll = vs.captures_scroll.clamp(0.0, max_cs);
    dc.PushAxisAlignedClip(&list_r, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
    for (i, cap) in items.iter().enumerate() {
        let col_i = i % 2;
        let row_i = i / 2;
        let x = list_r.left + col_i as f32 * (cw + gap);
        let y = list_r.top + row_i as f32 * (ch + gap) - vs.captures_scroll;
        if y + ch < list_r.top || y > list_r.bottom {
            continue;
        }
        let r = rf(x, y, x + cw, y + ch);
        let c_hov = (vs.hover_hit == VorsHitId::CapItemOpen || vs.hover_hit == VorsHitId::CapItemShelf) && vs.hover_arg == i as i32;
        fill_squircle(dc, br, r, 16.0, if c_hov { C_CTL_SEL } else { C_CTL });
        let thumb = rf(r.left + 10.0, r.top + 10.0, r.left + 68.0, r.bottom - 10.0);
        fill_squircle(dc, br, thumb, 8.0, col(1.0, 1.0, 1.0, 0.06));
        draw_icon(dc, br, "photo.on.rectangle.angled", box_around((thumb.left + thumb.right) * 0.5, (thumb.top + thumb.bottom) * 0.5, 22.0, 22.0), C_TEXT2);

        draw_text(dc, br, &cap.kind, 11.5, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_LEADING, rf(thumb.right + 10.0, r.top + 10.0, r.right - 10.0, r.top + 28.0), C_WHITE);
        let name = middle_truncate(&cap.name, (r.right - thumb.right - 20.0).max(50.0), 10.0, DWRITE_FONT_WEIGHT_NORMAL);
        draw_text(dc, br, &name, 10.0, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_LEADING, rf(thumb.right + 10.0, r.top + 28.0, r.right - 10.0, r.top + 44.0), C_TEXT2);

        let sh_r = rf(thumb.right + 10.0, r.bottom - 26.0, thumb.right + 34.0, r.bottom - 6.0);
        let op_r = rf(sh_r.right + 4.0, r.bottom - 26.0, sh_r.right + 28.0, r.bottom - 6.0);
        draw_icon_btn(dc, br, sh_r, "tray.and.arrow.down", false, vs.hover_hit == VorsHitId::CapItemShelf && vs.hover_arg == i as i32, None);
        draw_icon_btn(dc, br, op_r, "arrow.up.forward.app", false, vs.hover_hit == VorsHitId::CapItemOpen && vs.hover_arg == i as i32, None);
        if let Some(cr) = super::clip_hit(r, list_r) {
            vs.hits.push(VorsHit { id: VorsHitId::CapItemOpen, r: cr, arg: i as i32 });
        }
        if let Some(cr) = super::clip_hit(sh_r, list_r) {
            vs.hits.push(VorsHit { id: VorsHitId::CapItemShelf, r: cr, arg: i as i32 });
        }
    }
    dc.PopAxisAlignedClip();
}
