//! Popups compactos de uso de CPU e Memória na barra de menus (`barra_uso_popup=1`), agrupados por aplicativo.
#![allow(dead_code)]

use std::collections::HashMap;

use comum::windows::core::*;
use comum::windows::Win32::Foundation::*;
use comum::windows::Win32::Graphics::Direct2D::*;
use comum::windows::Win32::Graphics::DirectWrite::*;
use comum::windows::Win32::Graphics::Dwm::*;
use comum::windows::Win32::Graphics::Gdi::{BeginPaint, EndPaint, GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTONEAREST, PAINTSTRUCT};
use comum::windows::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS};
use comum::windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX};
use comum::windows::Win32::System::SystemInformation::{GetSystemInfo, GetTickCount, GlobalMemoryStatusEx, MEMORYSTATUSEX, SYSTEM_INFO};
use comum::windows::Win32::System::Threading::{GetProcessTimes, OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION};
use comum::windows::Win32::UI::Controls::WM_MOUSELEAVE;
use comum::windows::Win32::UI::Input::KeyboardAndMouse::*;
use comum::windows::Win32::UI::WindowsAndMessaging::*;
use comum::*;

use crate::{anim, apps, backdrop, liquid, menubar, shell, ui};

const LARG: f32 = 304.0;
const PAD: f32 = 12.0;
const TOPO_H: f32 = 40.0;
const ROW_H: f32 = 30.0;
const FOOTER_H: f32 = 30.0;
const MAX_ROWS: usize = 8;
const WM_UB_FRAME: u32 = WM_APP + 96;
const TM_REFRESH: usize = 1;
const TM_HOVER_OUT: usize = 2;
const TM_FIRST_CPU: usize = 3;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum UsoModo {
    Cpu,
    Mem,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Alvo {
    TabCpu,
    TabMem,
    Row(usize),
    Monitor,
}

#[derive(Clone)]
pub struct AppUso {
    pub name: String,
    pub pids: usize,
    pub mem_bytes: u64,
    pub cpu_pct: f64,
    pub app_id: String,
    pub iw: u32,
    pub ih: u32,
    pub icon: Vec<u8>,
}

#[derive(Clone)]
pub(crate) struct ProcSample {
    pub pid: u32,
    pub exe: String,
    pub full_path: String,
    pub cpu_100ns: u64,
    pub mem_bytes: u64,
}

#[derive(Clone)]
pub(crate) struct AppHint {
    pub id: String,
    pub name: String,
    pub exe_base: String,
    pub folder: String,
    pub pids: Vec<u32>,
    pub iw: u32,
    pub ih: u32,
    pub icon: Vec<u8>,
}

#[derive(Default)]
struct S {
    wnd: HWND,
    back: HWND,
    s: ui::GpuSurface,
    glass: bool,
    open: bool,
    by_hover: bool,
    open_at: f64,
    closed_at: u32,
    modo: Option<UsoModo>,
    anchor: RECT,
    hover: Option<Alvo>,
    hits: Vec<(Alvo, RectF)>,
    rows: Vec<AppUso>,
    total_mem_pct: u32,
    total_cpu_pct: f64,
    prev_cpu: HashMap<u32, u64>,
    prev_at: f64,
    icons: HashMap<String, Option<ID2D1Bitmap>>,
    icons_rt: usize,
}

static SS: Global<Option<S>> = Global::new(None);
fn s() -> &'static mut S {
    SS.get().get_or_insert_with(S::default)
}

struct Pal {
    tint: Cor,
    text: Cor,
    text2: Cor,
    sep: Cor,
    hover: Cor,
    accent: Cor,
    bar_bg: Cor,
}

fn colors() -> Pal {
    let ac = ui::accent();
    if ui::dark() {
        return Pal {
            tint: crate::som::colors().tint,
            text: col(1.0, 1.0, 1.0, 0.95),
            text2: col(1.0, 1.0, 1.0, 0.58),
            sep: col(1.0, 1.0, 1.0, 0.16),
            hover: col(1.0, 1.0, 1.0, 0.10),
            accent: col(ac.r.max(0.25), ac.g.max(0.45), ac.b.max(0.85), 0.95),
            bar_bg: col(1.0, 1.0, 1.0, 0.10),
        };
    }
    Pal {
        tint: crate::som::colors().tint,
        text: col(0.0, 0.0, 0.0, 0.88),
        text2: col(0.0, 0.0, 0.0, 0.52),
        sep: col(0.0, 0.0, 0.0, 0.10),
        hover: col(0.0, 0.0, 0.0, 0.06),
        accent: ac,
        bar_bg: col(0.0, 0.0, 0.0, 0.08),
    }
}

fn raio() -> f32 {
    crate::som::menu_r()
}

fn altura() -> f32 {
    let n = s().rows.len().clamp(1, MAX_ROWS) as f32;
    TOPO_H + n * ROW_H + 8.0 + FOOTER_H
}

fn logical_cpus() -> f64 {
    unsafe {
        let mut si = SYSTEM_INFO::default();
        GetSystemInfo(&mut si);
        si.dwNumberOfProcessors.max(1) as f64
    }
}

fn folder_prefix_for_app(full_path: &str) -> String {
    let lower = full_path.replace('/', "\\").to_lowercase();
    if lower.is_empty() || lower.contains("\\windows\\") || lower.ends_with("\\explorer.exe") {
        return String::new();
    }
    match lower.rfind('\\') {
        Some(pos) if pos > 3 => lower[..pos].to_string(),
        _ => String::new(),
    }
}

fn friendly_exe_name(exe: &str) -> String {
    let stem = exe.strip_suffix(".exe").unwrap_or(exe);
    match stem {
        "wacosshell" => "WacOS Shell".to_string(),
        "wacossettings" => "System Settings".to_string(),
        "wacosfinder" => "Finder".to_string(),
        "wacosscreenshot" => "Screenshot".to_string(),
        "chrome" => "Google Chrome".to_string(),
        "msedge" => "Microsoft Edge".to_string(),
        "msedgewebview2" => "Edge WebView2".to_string(),
        "brave" => "Brave Browser".to_string(),
        "firefox" => "Firefox".to_string(),
        "code" => "VS Code".to_string(),
        "explorer" => "Windows Explorer".to_string(),
        "dwm" => "Desktop Window Manager".to_string(),
        _ => {
            let mut chars = stem.chars();
            match chars.next() {
                None => String::new(),
                Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
            }
        }
    }
}

pub(crate) fn group_processes(
    procs: &[ProcSample],
    prev_cpu: &HashMap<u32, u64>,
    elapsed_100ns: f64,
    hints: &[AppHint],
    modo: UsoModo,
) -> Vec<AppUso> {
    let mut by_pid: HashMap<u32, usize> = HashMap::new();
    let mut by_exe: HashMap<&str, usize> = HashMap::new();
    let mut by_folder: HashMap<&str, usize> = HashMap::new();
    for (idx, h) in hints.iter().enumerate() {
        for &pid in &h.pids {
            by_pid.insert(pid, idx);
        }
        if !h.exe_base.is_empty() {
            by_exe.entry(h.exe_base.as_str()).or_insert(idx);
        }
        if !h.folder.is_empty() {
            by_folder.entry(h.folder.as_str()).or_insert(idx);
        }
    }

    let mut groups: HashMap<String, AppUso> = HashMap::new();
    for p in procs {
        if p.pid == 0 || p.exe.is_empty() {
            continue;
        }
        let exe_low = p.exe.to_lowercase();
        let path_low = p.full_path.replace('/', "\\").to_lowercase();
        let matched_hint = by_pid
            .get(&p.pid)
            .copied()
            .or_else(|| by_exe.get(exe_low.as_str()).copied())
            .or_else(|| {
                if path_low.contains("\\windows\\") {
                    None
                } else {
                    by_folder
                        .iter()
                        .find(|(dir, _)| path_low.starts_with(&format!("{}\\", *dir)))
                        .map(|(_, &idx)| idx)
                }
            });

        let (key, name, app_id, iw, ih, icon) = if let Some(hi) = matched_hint {
            let h = &hints[hi];
            (format!("app:{}", h.name.to_lowercase()), h.name.clone(), h.id.clone(), h.iw, h.ih, h.icon.clone())
        } else {
            (format!("exe:{exe_low}"), friendly_exe_name(&exe_low), String::new(), 0, 0, Vec::new())
        };

        let delta_100ns = prev_cpu.get(&p.pid).map(|&old| p.cpu_100ns.saturating_sub(old)).unwrap_or(0) as f64;
        let cpu_pct = if elapsed_100ns > 1.0 { (delta_100ns / elapsed_100ns) * 100.0 } else { 0.0 };

        let entry = groups.entry(key).or_insert_with(|| AppUso {
            name,
            pids: 0,
            mem_bytes: 0,
            cpu_pct: 0.0,
            app_id,
            iw,
            ih,
            icon,
        });
        entry.pids += 1;
        entry.mem_bytes = entry.mem_bytes.saturating_add(p.mem_bytes);
        entry.cpu_pct += cpu_pct;
    }

    let mut out: Vec<AppUso> = groups.into_values().filter(|g| g.mem_bytes > 0 || g.cpu_pct > 0.01).collect();
    match modo {
        UsoModo::Mem => out.sort_by(|a, b| b.mem_bytes.cmp(&a.mem_bytes).then_with(|| a.name.cmp(&b.name))),
        UsoModo::Cpu => out.sort_by(|a, b| b.cpu_pct.partial_cmp(&a.cpu_pct).unwrap_or(std::cmp::Ordering::Equal).then_with(|| b.mem_bytes.cmp(&a.mem_bytes))),
    }
    out.truncate(MAX_ROWS);
    out
}

fn read_processes() -> Vec<ProcSample> {
    let mut out = Vec::new();
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return out };
        let mut pe = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut ok = Process32FirstW(snap, &mut pe).is_ok();
        let mut buf = [0u16; 520];
        while ok {
            let pid = pe.th32ProcessID;
            let n = pe.szExeFile.iter().position(|&c| c == 0).unwrap_or(pe.szExeFile.len());
            let exe = String::from_utf16_lossy(&pe.szExeFile[..n]);
            if pid != 0 && !exe.is_empty() {
                if let Ok(hp) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) {
                    let (mut c, mut e, mut k, mut u) = (FILETIME::default(), FILETIME::default(), FILETIME::default(), FILETIME::default());
                    let cpu_100ns = if GetProcessTimes(hp, &mut c, &mut e, &mut k, &mut u).is_ok() {
                        let q = |f: FILETIME| ((f.dwHighDateTime as u64) << 32) | f.dwLowDateTime as u64;
                        q(k).saturating_add(q(u))
                    } else {
                        0
                    };
                    let mut pmc = PROCESS_MEMORY_COUNTERS_EX::default();
                    pmc.cb = std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
                    let mem_bytes = if GetProcessMemoryInfo(hp, &mut pmc as *mut _ as *mut _, pmc.cb).is_ok() {
                        if pmc.PrivateUsage > 0 { pmc.PrivateUsage as u64 } else { pmc.WorkingSetSize as u64 }
                    } else {
                        0
                    };
                    let mut len = buf.len() as u32;
                    let full_path = if QueryFullProcessImageNameW(hp, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len).is_ok() {
                        String::from_utf16_lossy(&buf[..len as usize])
                    } else {
                        String::new()
                    };
                    let _ = CloseHandle(hp);
                    out.push(ProcSample { pid, exe, full_path, cpu_100ns, mem_bytes });
                }
            }
            ok = Process32NextW(snap, &mut pe).is_ok();
        }
        let _ = CloseHandle(snap);
    }
    out
}

fn app_hints() -> Vec<AppHint> {
    if apps::list().is_empty() {
        let _ = apps::refresh();
    }
    apps::list()
        .iter_mut()
        .filter(|a| !a.wins.is_empty() || !a.exe.is_empty())
        .map(|a| {
            apps::ensure_icon(a, 32);
            let mut pids = Vec::with_capacity(a.wins.len());
            for w in &a.wins {
                let mut pid = 0u32;
                unsafe { GetWindowThreadProcessId(w.hwnd, Some(&mut pid)); }
                if pid != 0 {
                    pids.push(pid);
                }
            }
            let exe_base = a.exe.rsplit(['\\', '/']).next().unwrap_or("").to_lowercase();
            let folder = folder_prefix_for_app(&a.exe);
            AppHint {
                id: a.id.clone(),
                name: a.name.clone(),
                exe_base,
                folder,
                pids,
                iw: a.iw,
                ih: a.ih,
                icon: a.icon.clone(),
            }
        })
        .collect()
}

fn sample_now() {
    let st = s();
    let Some(modo) = st.modo else { return };
    let now_ms = anim::now();
    let procs = read_processes();
    let hints = app_hints();

    let mut ms = MEMORYSTATUSEX { dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    if unsafe { GlobalMemoryStatusEx(&mut ms).is_ok() } {
        st.total_mem_pct = ms.dwMemoryLoad;
    }

    let dt_ms = if st.prev_at > 0.0 { (now_ms - st.prev_at).max(1.0) } else { 0.0 };
    let elapsed_100ns = if dt_ms > 20.0 { dt_ms * 10_000.0 * logical_cpus() } else { 0.0 };
    let rows = group_processes(&procs, &st.prev_cpu, elapsed_100ns, &hints, modo);
    st.total_cpu_pct = if elapsed_100ns > 1.0 {
        rows.iter().map(|r| r.cpu_pct).sum::<f64>().clamp(0.0, 100.0)
    } else {
        0.0
    };
    st.rows = rows;
    st.prev_cpu.clear();
    for p in procs {
        st.prev_cpu.insert(p.pid, p.cpu_100ns);
    }
    st.prev_at = now_ms;
}

fn fmt_bytes(b: u64) -> String {
    let mb = b as f64 / (1024.0 * 1024.0);
    if mb >= 1024.0 {
        format!("{:.2} GB", mb / 1024.0)
    } else {
        format!("{:.0} MB", mb.round())
    }
}

unsafe fn row_icon(rt: &ID2D1RenderTarget, app: &AppUso) -> Option<ID2D1Bitmap> {
    if app.icon.is_empty() || app.iw == 0 || app.ih == 0 {
        return None;
    }
    let st = s();
    let k = rt.as_raw() as usize;
    if st.icons_rt != k {
        st.icons.clear();
        st.icons_rt = k;
    }
    let key = if app.app_id.is_empty() { app.name.clone() } else { app.app_id.clone() };
    if let Some(b) = st.icons.get(&key) {
        return b.clone();
    }
    let b = ui::bitmap(rt, app.iw, app.ih, &app.icon);
    st.icons.insert(key, b.clone());
    b
}

unsafe fn text(dc: &ID2D1DeviceContext, br: &ID2D1SolidColorBrush, t: &str, r: RectF, tf: &IDWriteTextFormat, c: Cor) {
    br.SetColor(&c);
    dc.DrawText(&w(t), tf, &r, br, D2D1_DRAW_TEXT_OPTIONS_CLIP, DWRITE_MEASURING_MODE_NATURAL);
}

fn layer(dc: &ID2D1DeviceContext, op: f32) {
    let lp = D2D1_LAYER_PARAMETERS1 {
        contentBounds: rf(-1e7, -1e7, 1e7, 1e7),
        geometricMask: std::mem::ManuallyDrop::new(None),
        maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
        maskTransform: mat::ident(),
        opacity: op,
        opacityBrush: std::mem::ManuallyDrop::new(None),
        layerOptions: D2D1_LAYER_OPTIONS1_NONE,
    };
    unsafe { dc.PushLayer(&lp, None) };
}

unsafe fn paint_on(dc: &ID2D1DeviceContext, fade: f32) {
    let st = s();
    let Some(modo) = st.modo else { return };
    let Ok(br) = dc.CreateSolidColorBrush(&col(0.0, 0.0, 0.0, 1.0), None) else { return };
    let pal = colors();
    let h = altura();
    let r = raio();
    let all = rf(0.0, 0.0, LARG, h);
    let rt: ID2D1RenderTarget = dc.cast().unwrap();
    let dark = ui::dark();
    layer(dc, fade);
    if !st.glass {
        br.SetColor(&if dark { col(0.17, 0.17, 0.18, 0.88) } else { col(0.965, 0.965, 0.965, 0.88) });
        dc.FillRoundedRectangle(&comum::rr(all, r, r), &br);
    }
    if liquid::on() {
        liquid::rim0(&rt, all, r, dark);
    } else {
        br.SetColor(&if dark { col(0.0, 0.0, 0.0, 0.45) } else { col(0.0, 0.0, 0.0, 0.12) });
        dc.DrawRoundedRectangle(&comum::rr(rf(0.5, 0.5, LARG - 0.5, h - 0.5), r, r), &br, 1.0, None);
        br.SetColor(&pal.sep);
        dc.DrawRoundedRectangle(&comum::rr(rf(1.5, 1.5, LARG - 1.5, h - 1.5), r - 1.0, r - 1.0), &br, 1.0, None);
    }

    st.hits.clear();
    let tf_tit = ui::format(12.5, DWRITE_FONT_WEIGHT_SEMI_BOLD, false, DWRITE_TEXT_ALIGNMENT_LEADING);
    let tf_tab = ui::format(10.5, DWRITE_FONT_WEIGHT_SEMI_BOLD, false, DWRITE_TEXT_ALIGNMENT_CENTER);
    let tf_row = ui::format(11.5, DWRITE_FONT_WEIGHT_NORMAL, false, DWRITE_TEXT_ALIGNMENT_LEADING);
    let tf_val = ui::format(11.0, DWRITE_FONT_WEIGHT_SEMI_BOLD, false, DWRITE_TEXT_ALIGNMENT_TRAILING);
    let tf_foot = ui::format(11.5, DWRITE_FONT_WEIGHT_NORMAL, false, DWRITE_TEXT_ALIGNMENT_CENTER);
    for tf in [&tf_tit, &tf_tab, &tf_row, &tf_val, &tf_foot] {
        let _ = tf.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
        let _ = comum::cjk::quebrar(tf, DWRITE_WORD_WRAPPING_NO_WRAP);
    }
    if let Ok(dots) = ui::dw().CreateEllipsisTrimmingSign(&tf_row) {
        let tr = DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, delimiter: 0, delimiterCount: 0 };
        let _ = tf_row.SetTrimming(&tr, Some(&dots));
    }

    // Cabeçalho: Título + abas CPU / Memory
    let header_title = match modo {
        UsoModo::Cpu => tr_pick("Uso da CPU por App", "CPU Usage by App"),
        UsoModo::Mem => tr_pick("Uso de Memória por App", "Memory Usage by App"),
    };
    text(dc, &br, &header_title, rf(PAD, 4.0, LARG - 104.0, TOPO_H - 4.0), &tf_tit, pal.text);

    let r_cpu = rf(LARG - 102.0, 9.0, LARG - 58.0, TOPO_H - 9.0);
    let r_mem = rf(LARG - 55.0, 9.0, LARG - PAD, TOPO_H - 9.0);
    for (alvo, r_, label, active) in [
        (Alvo::TabCpu, r_cpu, "CPU", modo == UsoModo::Cpu),
        (Alvo::TabMem, r_mem, "MEM", modo == UsoModo::Mem),
    ] {
        if active {
            br.SetColor(&pal.accent);
            dc.FillRoundedRectangle(&comum::rr(r_, 6.0, 6.0), &br);
            text(dc, &br, label, r_, &tf_tab, col(1.0, 1.0, 1.0, 0.98));
        } else {
            br.SetColor(&if st.hover == Some(alvo) { pal.hover } else { pal.bar_bg });
            dc.FillRoundedRectangle(&comum::rr(r_, 6.0, 6.0), &br);
            text(dc, &br, label, r_, &tf_tab, pal.text2);
        }
        st.hits.push((alvo, r_));
    }

    br.SetColor(&pal.sep);
    dc.DrawLine(pt(PAD, TOPO_H), pt(LARG - PAD, TOPO_H), &br, 1.0, None);

    // Linhas dos apps ordenados (maior para menor)
    let max_val = match modo {
        UsoModo::Mem => st.rows.first().map(|r| r.mem_bytes.max(1) as f64).unwrap_or(1.0),
        UsoModo::Cpu => st.rows.first().map(|r| r.cpu_pct.max(1.0)).unwrap_or(1.0),
    };
    for (i, row) in st.rows.iter().enumerate() {
        let ry0 = TOPO_H + 4.0 + i as f32 * ROW_H;
        let rr = rf(6.0, ry0, LARG - 6.0, ry0 + ROW_H);
        let alvo = Alvo::Row(i);
        if st.hover == Some(alvo) {
            br.SetColor(&pal.hover);
            dc.FillRoundedRectangle(&comum::rr(rr, 7.0, 7.0), &br);
        }
        if !row.app_id.is_empty() {
            st.hits.push((alvo, rr));
        }

        // Ícone do app (18x18)
        let ic_r = rf(PAD, ry0 + (ROW_H - 18.0) / 2.0, PAD + 18.0, ry0 + (ROW_H + 18.0) / 2.0);
        if let Some(bmp) = row_icon(&rt, row) {
            dc.DrawBitmap(&bmp, Some(&ic_r), 1.0, D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, None, None);
        } else {
            br.SetColor(&pal.bar_bg);
            dc.FillRoundedRectangle(&comum::rr(ic_r, 4.0, 4.0), &br);
            let sym_name = if modo == UsoModo::Cpu { "cpu" } else { "memorychip" };
            br.SetColor(&pal.text2);
            let _ = simbolo::draw(&rt, sym_name, rf(ic_r.left + 3.0, ic_r.top + 3.0, ic_r.right - 3.0, ic_r.bottom - 3.0), &br.cast().unwrap());
        }

        // Nome do app (+ contador quando há múltiplos processos agrupados)
        let label = if row.pids > 1 { format!("{} ({})", row.name, row.pids) } else { row.name.clone() };
        let val_w = 58.0;
        let bar_w = 46.0;
        let val_l = LARG - PAD - val_w;
        let bar_l = val_l - bar_w - 6.0;
        text(dc, &br, &label, rf(ic_r.right + 8.0, ry0, bar_l - 6.0, ry0 + ROW_H), &tf_row, pal.text);

        // Barra proporcional
        let cy = ry0 + ROW_H / 2.0;
        let frac = match modo {
            UsoModo::Mem => (row.mem_bytes as f64 / max_val).clamp(0.04, 1.0) as f32,
            UsoModo::Cpu => (row.cpu_pct / max_val).clamp(0.04, 1.0) as f32,
        };
        let bar_tr = rf(bar_l, cy - 2.5, bar_l + bar_w, cy + 2.5);
        br.SetColor(&pal.bar_bg);
        dc.FillRoundedRectangle(&comum::rr(bar_tr, 2.5, 2.5), &br);
        br.SetColor(&pal.accent);
        dc.FillRoundedRectangle(&comum::rr(rf(bar_l, cy - 2.5, bar_l + (bar_w * frac).max(5.0), cy + 2.5), 2.5, 2.5), &br);

        let val_txt = match modo {
            UsoModo::Mem => fmt_bytes(row.mem_bytes),
            UsoModo::Cpu => format!("{:.1}%", row.cpu_pct.min(100.0)),
        };
        text(dc, &br, &val_txt, rf(val_l, ry0, LARG - PAD, ry0 + ROW_H), &tf_val, pal.text);
    }

    // Rodapé: "Abrir Monitor de Atividade"
    let fy = h - FOOTER_H;
    br.SetColor(&pal.sep);
    dc.DrawLine(pt(PAD, fy), pt(LARG - PAD, fy), &br, 1.0, None);
    let fr = rf(6.0, fy + 2.0, LARG - 6.0, h - 2.0);
    if st.hover == Some(Alvo::Monitor) {
        br.SetColor(&pal.hover);
        dc.FillRoundedRectangle(&comum::rr(fr, 7.0, 7.0), &br);
    }
    text(dc, &br, &tr_pick("Abrir Monitor de Atividade…", "Open Activity Monitor…"), fr, &tf_foot, pal.text2);
    st.hits.push((Alvo::Monitor, fr));
    dc.PopLayer();
}

fn paint() {
    let st = s();
    if !st.open || st.wnd.0.is_null() {
        return;
    }
    let k = ui::scale(st.wnd);
    let (wpx, hpx) = ((LARG * k).round() as i32, (altura() * k).round() as i32);
    let mo = anim::painel_barra(anim::now() - st.open_at);
    let Some(dc) = ui::gpu_begin(&mut st.s, wpx, hpx, k) else { return };
    unsafe { paint_on(&dc, mo.fade) };
    ui::gpu_end(&mut st.s);
    ui::gpu_scale(&st.s, mo.scale, wpx as f32 / 2.0, 0.0);
    if st.glass {
        let tint = colors().tint;
        if liquid::on() && backdrop::real() {
            backdrop::set_pieces(st.back, wpx as f32, hpx as f32, &[backdrop::Piece { r: rf(0.0, 0.0, wpx as f32, hpx as f32), radius: raio() * k, ..Default::default() }], tint, 16.0);
        } else {
            backdrop::set(st.back, wpx as f32, hpx as f32, raio() * k, tint);
        }
        backdrop::fade(st.back, mo.fade, mo.scale, wpx as f32 / 2.0, 0.0);
    }
}

fn fechar() {
    let st = s();
    if !st.open {
        return;
    }
    st.open = false;
    st.by_hover = false;
    st.modo = None;
    st.closed_at = unsafe { GetTickCount() };
    st.hover = None;
    ui::frame_clock(st.wnd, WM_UB_FRAME, false);
    unsafe {
        let _ = KillTimer(st.wnd, TM_REFRESH);
        let _ = KillTimer(st.wnd, TM_HOVER_OUT);
        let _ = KillTimer(st.wnd, TM_FIRST_CPU);
        let _ = ShowWindow(st.wnd, SW_HIDE);
        let _ = ShowWindow(st.back, SW_HIDE);
    }
    ui::gpu_limpa(&mut st.s);
    backdrop::fade(st.back, 0.0, 1.0, 0.0, 0.0);
    menubar::sound_changed(false);
}

fn alvo_em(x: f32, y: f32) -> Option<Alvo> {
    s().hits.iter().rev().find(|(_, r)| x >= r.left && x <= r.right && y >= r.top && y <= r.bottom).map(|h| h.0)
}

fn position_and_show(item: RECT, focus: bool) {
    let st = s();
    let mon = unsafe { MonitorFromPoint(POINT { x: item.left, y: item.bottom }, MONITOR_DEFAULTTONEAREST) };
    let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
    unsafe {
        let _ = GetMonitorInfoW(mon, &mut mi);
    }
    let k = ui::scale_mon(mon);
    let (w_, h) = ((LARG * k).round() as i32, (altura() * k).round() as i32);
    let x = item.left.min(mi.rcMonitor.right - w_ - (5.0 * k) as i32).max(mi.rcMonitor.left + (5.0 * k) as i32);
    let mut y = item.bottom + ((if liquid::on() { 3.0 } else { 1.0 }) * k).round() as i32;
    if menubar::embaixo() {
        y = mi.rcMonitor.top.max(item.top - h - (6.0 * k).round() as i32);
    }
    unsafe {
        let _ = SetWindowPos(st.back, HWND_TOPMOST, x, y, w_, h, SWP_NOACTIVATE);
        let _ = SetWindowPos(st.wnd, HWND_TOPMOST, x, y, w_, h, SWP_NOACTIVATE);
    }
    paint();
    unsafe {
        let _ = SetWindowPos(st.back, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW);
        let flags = if focus { SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW } else { SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW };
        let _ = SetWindowPos(st.wnd, HWND_TOPMOST, 0, 0, 0, 0, flags);
        if focus {
            let _ = SetForegroundWindow(st.wnd);
            let _ = SetFocus(st.wnd);
        }
        SetTimer(st.wnd, TM_REFRESH, 1000, None);
        if st.by_hover {
            SetTimer(st.wnd, TM_HOVER_OUT, 220, None);
        } else {
            let _ = KillTimer(st.wnd, TM_HOVER_OUT);
        }
        if st.prev_at == 0.0 || anim::now() - st.prev_at > 5000.0 {
            SetTimer(st.wnd, TM_FIRST_CPU, 250, None);
        }
    }
    ui::frame_clock(st.wnd, WM_UB_FRAME, true);
    menubar::sound_changed(false);
}

unsafe extern "system" fn proc_(h: HWND, m: u32, w_: WPARAM, l: LPARAM) -> LRESULT {
    let st = s();
    let k = ui::scale(h);
    let (px, py) = (get_x_lparam(l) as f32 / k, get_y_lparam(l) as f32 / k);
    match m {
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            BeginPaint(h, &mut ps);
            let _ = EndPaint(h, &ps);
            paint();
            LRESULT(0)
        }
        WM_UB_FRAME => {
            ui::frame_ack(h, WM_UB_FRAME);
            paint();
            if anim::painel_barra(anim::now() - st.open_at).done {
                ui::frame_clock(h, WM_UB_FRAME, false);
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            st.by_hover = false;
            match alvo_em(px, py) {
                Some(Alvo::TabCpu) => {
                    st.modo = Some(UsoModo::Cpu);
                    sample_now();
                    position_and_show(st.anchor, true);
                }
                Some(Alvo::TabMem) => {
                    st.modo = Some(UsoModo::Mem);
                    sample_now();
                    position_and_show(st.anchor, true);
                }
                Some(Alvo::Row(i)) => {
                    if let Some(app_id) = st.rows.get(i).map(|r| r.app_id.clone()).filter(|s| !s.is_empty()) {
                        fechar();
                        if let Some(a) = apps::find_by_id(&app_id) {
                            apps::activate(a);
                        }
                    }
                }
                Some(Alvo::Monitor) => {
                    fechar();
                    shell::open_monitor();
                }
                None => {}
            }
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let mut t = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 };
            let _ = TrackMouseEvent(&mut t);
            let hv = alvo_em(px, py);
            if hv != st.hover {
                st.hover = hv;
                paint();
            }
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            if st.hover.is_some() {
                st.hover = None;
                paint();
            }
            LRESULT(0)
        }
        WM_TIMER => {
            if w_.0 == TM_FIRST_CPU {
                let _ = KillTimer(h, TM_FIRST_CPU);
                if st.open {
                    sample_now();
                    paint();
                }
                return LRESULT(0);
            }
            if w_.0 == TM_REFRESH {
                if st.open {
                    sample_now();
                    paint();
                }
                return LRESULT(0);
            }
            if w_.0 == TM_HOVER_OUT {
                if st.open && st.by_hover {
                    let mut c = POINT::default();
                    let mut wr = RECT::default();
                    let _ = GetCursorPos(&mut c);
                    let _ = GetWindowRect(h, &mut wr);
                    let inside_win = c.x >= wr.left && c.x < wr.right && c.y >= wr.top && c.y < wr.bottom;
                    let inside_item = c.x >= st.anchor.left - 4 && c.x <= st.anchor.right + 4 && c.y >= st.anchor.top && c.y <= st.anchor.bottom + 8;
                    if !inside_win && !inside_item {
                        fechar();
                    }
                }
                return LRESULT(0);
            }
            let _ = crate::win_painel::timer(h, w_.0);
            LRESULT(0)
        }
        WM_SYSKEYDOWN if crate::win_painel::tecla(h, w_.0 as u16, fechar) => LRESULT(0),
        WM_KEYDOWN => {
            let vk = VIRTUAL_KEY(w_.0 as u16);
            if crate::win_painel::tecla(h, vk.0, fechar) {
            } else if vk == VK_ESCAPE {
                fechar();
            }
            LRESULT(0)
        }
        WM_ACTIVATE => {
            if loword(w_.0) == WA_INACTIVE && !st.by_hover && !crate::win_painel::segurando() {
                fechar();
            }
            LRESULT(0)
        }
        _ => DefWindowProcW(h, m, w_, l),
    }
}

unsafe extern "system" fn back_proc(h: HWND, m: u32, w_: WPARAM, l: LPARAM) -> LRESULT {
    if m == WM_MOUSEACTIVATE {
        return LRESULT(MA_NOACTIVATE as isize);
    }
    DefWindowProcW(h, m, w_, l)
}

pub fn create(hi: HINSTANCE) -> bool {
    let st = s();
    unsafe {
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(proc_), hInstance: hi, lpszClassName: w!("ShellUsoPainel"), hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(), ..Default::default() });
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(back_proc), hInstance: hi, lpszClassName: w!("ShellUsoFundo"), ..Default::default() });
        st.wnd = CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOREDIRECTIONBITMAP, w!("ShellUsoPainel"), w!("Uso do Sistema"), WS_POPUP, 0, 0, 10, 10, None, None, hi, None).unwrap_or_default();
        st.back = CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT | WS_EX_NOREDIRECTIONBITMAP, w!("ShellUsoFundo"), w!(""), WS_POPUP, 0, 0, 10, 10, None, None, hi, None).unwrap_or_default();
        if st.wnd.0.is_null() || st.back.0.is_null() {
            return false;
        }
        st.glass = backdrop::attach(st.back);
        let mut corner: u32 = 1;
        if !st.glass {
            let _ = DestroyWindow(st.back);
            st.back = CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT, w!("ShellUsoFundo"), w!(""), WS_POPUP, 0, 0, 10, 10, None, None, hi, None).unwrap_or_default();
            corner = 2;
            ui::acrylic(st.back, if ui::dark() { 0x6020_1E1E } else { 0x70F4_F4F4 });
        }
        let c1: u32 = 1;
        let none: u32 = 0xFFFF_FFFE;
        let _ = DwmSetWindowAttribute(st.back, DWMWINDOWATTRIBUTE(33), &corner as *const _ as *const _, 4);
        let _ = DwmSetWindowAttribute(st.wnd, DWMWINDOWATTRIBUTE(33), &c1 as *const _ as *const _, 4);
        let _ = DwmSetWindowAttribute(st.back, DWMWINDOWATTRIBUTE(34), &none as *const _ as *const _, 4);
        let _ = DwmSetWindowAttribute(st.wnd, DWMWINDOWATTRIBUTE(34), &none as *const _ as *const _, 4);
    }
    st.s.hwnd = st.wnd;
    apps::ours().push(st.wnd);
    apps::ours().push(st.back);
    true
}

pub fn is_open() -> bool {
    s().open
}

pub fn active_kind_index() -> Option<i32> {
    if !s().open {
        return None;
    }
    match s().modo {
        Some(UsoModo::Cpu) => Some(0),
        Some(UsoModo::Mem) => Some(2),
        None => None,
    }
}

pub fn close_if_open() {
    if s().open {
        fechar();
    }
}

pub fn toggle(item: RECT, kind_idx: i32) {
    let want = if kind_idx == 0 { UsoModo::Cpu } else { UsoModo::Mem };
    let st = s();
    if st.open {
        if st.modo == Some(want) && !st.by_hover {
            fechar();
            return;
        }
        st.by_hover = false;
        st.modo = Some(want);
        st.anchor = item;
        sample_now();
        position_and_show(item, true);
        return;
    }
    if unsafe { GetTickCount() }.wrapping_sub(st.closed_at) < 300 {
        return;
    }
    if st.wnd.0.is_null() {
        shell::open_monitor();
        return;
    }
    st.open = true;
    st.by_hover = false;
    st.open_at = anim::now();
    st.modo = Some(want);
    st.anchor = item;
    st.hover = None;
    sample_now();
    position_and_show(item, true);
}

pub fn show_hover(item: RECT, kind_idx: i32) {
    let want = if kind_idx == 0 { UsoModo::Cpu } else { UsoModo::Mem };
    let st = s();
    if st.wnd.0.is_null() {
        return;
    }
    if st.open {
        if st.modo != Some(want) {
            st.modo = Some(want);
            st.anchor = item;
            sample_now();
            position_and_show(item, false);
        }
        return;
    }
    st.open = true;
    st.by_hover = true;
    st.open_at = anim::now();
    st.modo = Some(want);
    st.anchor = item;
    st.hover = None;
    sample_now();
    position_and_show(item, false);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn proc_sample(pid: u32, exe: &str, path: &str, cpu_100ns: u64, mem_bytes: u64) -> ProcSample {
        ProcSample { pid, exe: exe.to_string(), full_path: path.to_string(), cpu_100ns, mem_bytes }
    }

    #[test]
    fn groups_subprocesses_by_app_and_sorts_descending() {
        let hints = vec![AppHint {
            id: "antigravity".into(),
            name: "Antigravity".into(),
            exe_base: "antigravity.exe".into(),
            folder: r"c:\users\dev\appdata\local\programs\antigravity".into(),
            pids: vec![101],
            iw: 0,
            ih: 0,
            icon: Vec::new(),
        }];
        let procs = vec![
            proc_sample(101, "Antigravity.exe", r"C:\Users\dev\AppData\Local\Programs\Antigravity\Antigravity.exe", 500_000, 300 * 1024 * 1024),
            proc_sample(102, "Antigravity.exe", r"C:\Users\dev\AppData\Local\Programs\Antigravity\Antigravity.exe", 300_000, 450 * 1024 * 1024),
            proc_sample(103, "language_server.exe", r"C:\Users\dev\AppData\Local\Programs\Antigravity\resources\language_server.exe", 900_000, 250 * 1024 * 1024),
            proc_sample(201, "chrome.exe", r"C:\Program Files\Google\Chrome\Application\chrome.exe", 100_000, 200 * 1024 * 1024),
        ];
        let mut prev = HashMap::new();
        prev.insert(101, 100_000);
        prev.insert(102, 100_000);
        prev.insert(103, 100_000);
        prev.insert(201, 50_000);

        let by_mem = group_processes(&procs, &prev, 10_000_000.0, &hints, UsoModo::Mem);
        assert_eq!(by_mem.len(), 2);
        assert_eq!(by_mem[0].name, "Antigravity");
        assert_eq!(by_mem[0].pids, 3);
        assert_eq!(by_mem[0].mem_bytes, 1000 * 1024 * 1024);
        assert_eq!(by_mem[1].name, "Google Chrome");

        let by_cpu = group_processes(&procs, &prev, 10_000_000.0, &hints, UsoModo::Cpu);
        assert_eq!(by_cpu[0].name, "Antigravity");
        assert!(by_cpu[0].cpu_pct > by_cpu[1].cpu_pct);
    }
}
