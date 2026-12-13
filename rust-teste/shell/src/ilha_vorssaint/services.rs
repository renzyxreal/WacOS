//! Serviços locais e ações de sistema do modo Vorssaint:
//! - Calendário (`%APPDATA%\Shell\calendario.txt` e `lembretes.txt`)
//! - Scanner de Downloads (parciais ativos `.crdownload`/`.part`/`.partial`/`.tmp` + concluídos)
//! - Scanner de Capturas (`Pictures\Screenshots` e capturas do WacOS)
//! - Sanitizador de URL (remove `utm_*`, `fbclid`, `gclid`, `si`, `ref`, etc.)
//! - Conta-gotas de pixel (GDI `GetPixel`), ações rápidas do Windows e utilitários.
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use comum::app2d::{read_lines, split, unesc};
use comum::windows::Win32::Foundation::{HWND, LPARAM, POINT, WPARAM};
use comum::windows::Win32::Graphics::Gdi::{GetDC, GetPixel, ReleaseDC};
use comum::windows::Win32::UI::Shell::{
    FOLDERID_Downloads, FOLDERID_Pictures, SHEmptyRecycleBinW, SHERB_NOCONFIRMATION,
    SHERB_NOPROGRESSUI, SHERB_NOSOUND,
};
use comum::windows::Win32::UI::WindowsAndMessaging::{
    GetCursorPos, PostMessageW, HWND_BROADCAST, SC_MONITORPOWER, SW_SHOWNORMAL, WM_SYSCOMMAND,
};
use comum::{data_path, nomes, tr};

use crate::{bloqueio, central, manter_acordado, menubar, mesa, principal, shell, spotlight};
use super::model::{CalEvent, CaptureItem, DownloadItem, VorsState};

// ================= Calendário (lê %APPDATA%\Shell\calendario.txt)
pub fn refresh_calendar(vs: &mut VorsState, now_ms: f64) {
    if vs.foto_mode.is_some() || now_ms - vs.cal_read_at < 5000.0 {
        return;
    }
    vs.cal_read_at = now_ms;
    vs.cal_events.clear();
    let path = data_path("calendario.txt");
    let mut visible_cals: std::collections::HashMap<i32, bool> = std::collections::HashMap::new();
    let mut raw_events = Vec::new();
    for line in read_lines(&path) {
        let f = split(&line);
        let ni = |i: usize| f.get(i).and_then(|s| s.parse::<i32>().ok()).unwrap_or(0);
        let nl = |i: usize| f.get(i).and_then(|s| s.parse::<i64>().ok()).unwrap_or(0);
        if f.len() >= 5 && f[0] == "C" {
            visible_cals.insert(ni(1), f[4] == "1");
        } else if f.len() >= 7 && f[0] == "E" {
            let cal_id = if f.len() > 8 { ni(8) } else { 1 };
            let notes = if f.len() > 7 { unesc(&f[7]) } else { String::new() };
            let meeting_url = extract_meeting_url(&notes);
            raw_events.push((
                cal_id,
                CalEvent {
                    id: ni(1),
                    start_min: nl(2),
                    end_min: nl(3),
                    all_day: f[4] == "1",
                    title: unesc(&f[5]),
                    color: ni(6),
                    notes,
                    meeting_url,
                },
            ));
        }
    }
    for (cal_id, ev) in raw_events {
        if *visible_cals.get(&cal_id).unwrap_or(&true) {
            vs.cal_events.push(ev);
        }
    }
    vs.cal_events.sort_by_key(|e| e.start_min);
}

pub fn extract_meeting_url(text: &str) -> Option<String> {
    for tok in text.split_whitespace() {
        let low = tok.to_lowercase();
        if (low.starts_with("https://") || low.starts_with("http://"))
            && (low.contains("meet.google.")
                || low.contains("zoom.us")
                || low.contains("teams.microsoft.")
                || low.contains("discord.gg")
                || low.contains("whereby.com")
                || low.contains("webex.com"))
        {
            return Some(tok.trim_end_matches(&['.', ',', ')', ']'][..]).to_string());
        }
    }
    None
}

// ================= Downloads (ativos parciais + concluídos recentes)
pub fn downloads_dir() -> PathBuf {
    let custom = shell::setting("ilha_vorssaint_downloads", "");
    if !custom.is_empty() && Path::new(&custom).is_dir() {
        return PathBuf::from(custom);
    }
    let k = menubar::known_folder(&FOLDERID_Downloads);
    if !k.is_empty() {
        PathBuf::from(k)
    } else {
        std::env::var_os("USERPROFILE").map(PathBuf::from).unwrap_or_default().join("Downloads")
    }
}

pub fn is_partial_download(name: &str) -> bool {
    let low = name.to_lowercase();
    low.ends_with(".crdownload")
        || low.ends_with(".part")
        || low.ends_with(".partial")
        || low.ends_with(".download")
        || low.ends_with(".opdownload")
        || low.ends_with(".tmp")
}

pub fn refresh_downloads(vs: &mut VorsState, now_ms: f64) {
    if vs.foto_mode.is_some() || now_ms - vs.downloads_read_at < 2500.0 {
        return;
    }
    vs.downloads_read_at = now_ms;
    let dir = downloads_dir();
    let Ok(rd) = std::fs::read_dir(&dir) else { return };
    let mut items = Vec::new();
    for entry in rd.flatten() {
        let Ok(meta) = entry.metadata() else { continue };
        if !meta.is_file() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().to_string();
        if name.starts_with('.') || name.eq_ignore_ascii_case("desktop.ini") {
            continue;
        }
        let modified_unix = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        items.push(DownloadItem {
            path: entry.path().to_string_lossy().to_string(),
            active: is_partial_download(&name),
            name,
            size_bytes: meta.len(),
            modified_unix,
        });
    }
    items.sort_by(|a, b| b.active.cmp(&a.active).then_with(|| b.modified_unix.cmp(&a.modified_unix)));
    items.truncate(24);
    vs.downloads = items;
}

// ================= Capturas recentes (Pictures\Screenshots + Desktop screenshots)
pub fn refresh_captures(vs: &mut VorsState, now_ms: f64) {
    if vs.foto_mode.is_some() || now_ms - vs.captures_read_at < 4000.0 {
        return;
    }
    vs.captures_read_at = now_ms;
    let mut dirs = Vec::new();
    let pics = menubar::known_folder(&FOLDERID_Pictures);
    if !pics.is_empty() {
        dirs.push(PathBuf::from(&pics).join("Screenshots"));
        dirs.push(PathBuf::from(&pics).join("Capturas de tela"));
    }
    if let Some(home) = std::env::var_os("USERPROFILE") {
        let h = PathBuf::from(home);
        dirs.push(h.join("Pictures").join("Screenshots"));
        dirs.push(h.join("Desktop"));
    }
    let mut seen = std::collections::HashSet::new();
    let mut items = Vec::new();
    for dir in dirs {
        if !dir.is_dir() {
            continue;
        }
        let is_desktop = dir.file_name().and_then(|s| s.to_str()).is_some_and(|n| n.eq_ignore_ascii_case("Desktop"));
        let Ok(rd) = std::fs::read_dir(&dir) else { continue };
        for entry in rd.flatten() {
            let Ok(meta) = entry.metadata() else { continue };
            if !meta.is_file() {
                continue;
            }
            let name = entry.file_name().to_string_lossy().to_string();
            let low = name.to_lowercase();
            let is_img = low.ends_with(".png") || low.ends_with(".jpg") || low.ends_with(".jpeg") || low.ends_with(".webp");
            let is_vid = low.ends_with(".mp4") || low.ends_with(".gif") || low.ends_with(".mkv");
            if !is_img && !is_vid {
                continue;
            }
            if is_desktop && !(low.contains("captura") || low.contains("screenshot") || low.contains("screen ")) {
                continue;
            }
            let full = entry.path().to_string_lossy().to_string();
            if !seen.insert(full.to_lowercase()) {
                continue;
            }
            let modified_unix = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_secs() as i64)
                .unwrap_or(0);
            items.push(CaptureItem {
                path: full,
                name,
                kind: if is_vid { tr("Gravação") } else { tr("Captura") },
                modified_unix,
            });
        }
    }
    items.sort_by(|a, b| b.modified_unix.cmp(&a.modified_unix));
    items.truncate(20);
    vs.captures = items;
}

// ================= Conta-gotas de cor (GDI pixel sob o ponteiro)
pub fn sample_cursor_rgb() -> Option<(u8, u8, u8)> {
    unsafe {
        let mut p = POINT::default();
        if GetCursorPos(&mut p).is_err() {
            return None;
        }
        let dc = GetDC(None);
        let px = GetPixel(dc, p.x, p.y);
        ReleaseDC(None, dc);
        if px.0 == 0xFFFF_FFFF {
            return None;
        }
        Some(((px.0 & 0xFF) as u8, ((px.0 >> 8) & 0xFF) as u8, ((px.0 >> 16) & 0xFF) as u8))
    }
}

pub fn format_hex(rgb: (u8, u8, u8)) -> String {
    format!("#{:02X}{:02X}{:02X}", rgb.0, rgb.1, rgb.2)
}

// ================= Limpador de URL (remove parâmetros de rastreamento)
const TRACKING_PARAMS: &[&str] = &[
    "utm_source", "utm_medium", "utm_campaign", "utm_term", "utm_content", "utm_id",
    "fbclid", "gclid", "dclid", "msclkid", "mc_cid", "mc_eid", "igshid", "igsh",
    "si", "s", "ref", "ref_src", "ref_url", "spm", "yclid", "_hsenc", "_hsmi", "trk",
];

pub fn clean_tracking_url(input: &str) -> Option<String> {
    let trimmed = input.trim();
    if !(trimmed.starts_with("http://") || trimmed.starts_with("https://")) {
        return None;
    }
    let (without_frag, frag) = match trimmed.split_once('#') {
        Some((a, b)) => (a, Some(b)),
        None => (trimmed, None),
    };
    let Some((base, query)) = without_frag.split_once('?') else {
        return Some(trimmed.to_string());
    };
    let kept: Vec<&str> = query
        .split('&')
        .filter(|pair| {
            let key = pair.split('=').next().unwrap_or("").to_lowercase();
            !key.is_empty() && !TRACKING_PARAMS.contains(&key.as_str()) && !key.starts_with("utm_")
        })
        .collect();
    let mut out = base.to_string();
    if !kept.is_empty() {
        out.push('?');
        out.push_str(&kept.join("&"));
    }
    if let Some(f) = frag {
        out.push('#');
        out.push_str(f);
    }
    Some(out)
}

// ================= Ações rápidas do Windows (Ferramentas / Capturas / Arquivos)
pub fn trigger_screenshot(kind: i32) {
    principal::captura_tela(kind, false);
}

pub fn toggle_desktop_icons() {
    let cur = shell::setting("mesa_icones", "1") != "0";
    shell::set_setting("mesa_icones", if cur { "0" } else { "1" });
    mesa::settings_changed();
}

pub fn desktop_icons_shown() -> bool {
    shell::setting("mesa_icones", "1") != "0"
}

pub fn empty_recycle_bin() {
    unsafe {
        let _ = SHEmptyRecycleBinW(HWND::default(), None, SHERB_NOCONFIRMATION | SHERB_NOPROGRESSUI | SHERB_NOSOUND);
    }
}

pub fn display_off() {
    unsafe {
        let _ = PostMessageW(HWND_BROADCAST, WM_SYSCOMMAND, WPARAM(SC_MONITORPOWER as usize), LPARAM(2));
    }
}

pub fn lock_screen() {
    bloqueio::lock();
}

pub fn open_spotlight() {
    spotlight::toggle();
}

pub fn open_force_quit() {
    let exe = format!("{}\\{}", shell::dir(), nomes::EXE_FORCEQUIT);
    shell::abrir(Some("open"), &exe, "", "", SW_SHOWNORMAL);
}

pub fn open_calendar_app() {
    let exe = format!("{}\\{}", shell::dir(), nomes::EXE_CALENDAR);
    shell::abrir(Some("open"), &exe, "", "", SW_SHOWNORMAL);
}

pub fn open_notes_app() {
    let exe = format!("{}\\{}", shell::dir(), nomes::EXE_NOTES);
    shell::abrir(Some("open"), &exe, "--nota-rapida", "", SW_SHOWNORMAL);
}

pub fn compress_files_zip(paths: &[String]) {
    if paths.is_empty() {
        return;
    }
    let exe = format!("{}\\{}", shell::dir(), nomes::EXE_ARCHIVE);
    let mut args = String::from("--compress-quick");
    for p in paths {
        args.push_str(" \"");
        args.push_str(p);
        args.push('"');
    }
    shell::abrir(Some("open"), &exe, &args, "", SW_SHOWNORMAL);
}

pub fn reveal_in_explorer(path: &str) {
    shell::abrir(Some("open"), "explorer.exe", &format!("/select,\"{path}\""), "", SW_SHOWNORMAL);
}

pub fn open_path(path: &str) {
    shell::abrir(Some("open"), path, "", "", SW_SHOWNORMAL);
}

pub fn toggle_dark_mode() {
    central::ilha_escuro();
}

pub fn toggle_keep_awake() {
    manter_acordado::alternar();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clean_url_strips_tracking_and_preserves_meaningful_params() {
        assert_eq!(
            clean_tracking_url("https://example.com/watch?v=abc123&utm_source=x&fbclid=999&t=42#top"),
            Some("https://example.com/watch?v=abc123&t=42#top".to_string())
        );
        assert_eq!(
            clean_tracking_url("https://example.com/post?utm_campaign=launch&si=xyz"),
            Some("https://example.com/post".to_string())
        );
        assert_eq!(clean_tracking_url("not a url"), None);
    }

    #[test]
    fn extracts_meeting_urls_from_notes() {
        assert_eq!(
            extract_meeting_url("Daily standup https://meet.google.com/abc-defg-hij."),
            Some("https://meet.google.com/abc-defg-hij".to_string())
        );
        assert_eq!(extract_meeting_url("Just coffee"), None);
    }
}
