//! Minimal message loop for the Dock-only WacOS build.
#![allow(dead_code)]

use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::Mutex;

use comum::windows::core::*;
use comum::windows::Win32::Foundation::*;
use comum::windows::Win32::Graphics::Gdi::{EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFO};
use comum::windows::Win32::System::LibraryLoader::GetModuleHandleW;
use comum::windows::Win32::System::Ole::OleInitialize;
use comum::windows::Win32::System::Threading::GetCurrentProcessId;
use comum::windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use comum::windows::Win32::UI::HiDpi::{SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
use comum::windows::Win32::UI::Input::KeyboardAndMouse::{RegisterHotKey, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, VK_F12};
use comum::windows::Win32::UI::WindowsAndMessaging::*;
use comum::*;

use crate::{apps, dock, liquid, log, shell, ui};

static MSG_WND: AtomicIsize = AtomicIsize::new(0);
static QUITTING: AtomicBool = AtomicBool::new(false);
static HIDDEN_BARS: Mutex<Vec<isize>> = Mutex::new(Vec::new());
static ORIG_WORK: Mutex<RECT> = Mutex::new(RECT { left: 0, top: 0, right: 0, bottom: 0 });
static BAR_HOOK: Mutex<isize> = Mutex::new(0);

pub fn barra_secundaria() -> bool {
    false
}

fn is_win_bar(h: HWND) -> bool {
    let c = shell::class_name(h);
    (c == "Shell_TrayWnd" || c == "Shell_SecondaryTrayWnd") && !apps::is_shell_window(h)
}

fn hide_taskbars() {
    unsafe extern "system" fn cb(h: HWND, _: LPARAM) -> BOOL {
        if is_win_bar(h) {
            if IsWindowVisible(h).as_bool() {
                let _ = ShowWindowAsync(h, SW_HIDE);
            }
            let mut v = HIDDEN_BARS.lock().unwrap();
            if !v.contains(&(h.0 as isize)) {
                v.push(h.0 as isize);
            }
        }
        TRUE
    }
    unsafe {
        let _ = EnumWindows(Some(cb), LPARAM(0));
    }
}

fn show_taskbars() {
    unsafe {
        for h in HIDDEN_BARS.lock().unwrap().drain(..) {
            let h = HWND(h as *mut _);
            if IsWindow(h).as_bool() {
                let _ = ShowWindowAsync(h, SW_SHOWNOACTIVATE);
            }
        }
        unsafe extern "system" fn cb(h: HWND, _: LPARAM) -> BOOL {
            let mut pid = 0;
            GetWindowThreadProcessId(h, Some(&mut pid));
            if is_win_bar(h) && !IsWindowVisible(h).as_bool() && pid != GetCurrentProcessId() {
                let _ = ShowWindowAsync(h, SW_SHOWNOACTIVATE);
            }
            TRUE
        }
        let _ = EnumWindows(Some(cb), LPARAM(0));
    }
}

unsafe extern "system" fn on_barra_windows(_: HWINEVENTHOOK, _: u32, h: HWND, obj: i32, child: i32, _: u32, _: u32) {
    if obj != OBJID_WINDOW.0 || child != CHILDID_SELF as i32 || QUITTING.load(Ordering::Relaxed) || h.0.is_null() {
        return;
    }
    if !is_win_bar(h) {
        return;
    }
    let mut pid = 0;
    GetWindowThreadProcessId(h, Some(&mut pid));
    if pid == GetCurrentProcessId() {
        return;
    }
    let _ = ShowWindowAsync(h, SW_HIDE);
    let mut v = HIDDEN_BARS.lock().unwrap();
    if !v.contains(&(h.0 as isize)) {
        v.push(h.0 as isize);
    }
}

fn work_area_for(hm: HMONITOR) -> RECT {
    unsafe {
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        if !GetMonitorInfoW(hm, &mut mi).as_bool() {
            return RECT::default();
        }
        let mut want = mi.rcMonitor;
        if dock::on_monitor(hm) {
            let r = dock::reserved_on(hm);
            match dock::posicao() {
                1 => want.left += r,
                2 => want.right -= r,
                _ => want.bottom -= r,
            }
        }
        want
    }
}

pub fn apply_work_area() {
    if QUITTING.load(Ordering::Relaxed) || shell::foto() {
        return;
    }
    let mut changed = false;
    unsafe extern "system" fn cb(hm: HMONITOR, _: HDC, _: *mut RECT, l: LPARAM) -> BOOL {
        let mut want = work_area_for(hm);
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        if !GetMonitorInfoW(hm, &mut mi).as_bool() || want == mi.rcWork {
            return TRUE;
        }
        let ok = SystemParametersInfoW(SPI_SETWORKAREA, 0, Some(&mut want as *mut _ as *mut _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0));
        if ok.is_ok() {
            *(l.0 as *mut bool) = true;
        }
        TRUE
    }
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(cb), LPARAM(&mut changed as *mut _ as isize));
    }
    if !changed {
        return;
    }
    unsafe extern "system" fn cb2(h: HWND, _: LPARAM) -> BOOL {
        if !IsWindowVisible(h).as_bool() || apps::is_shell_window(h) {
            return TRUE;
        }
        let c = shell::class_name(h);
        if c == "Shell_TrayWnd" || c == "Shell_SecondaryTrayWnd" || crate::mesa::is_desk_class(&c) {
            return TRUE;
        }
        if IsZoomed(h).as_bool() {
            let _ = PostMessageW(h, WM_SETTINGCHANGE, WPARAM(SPI_SETWORKAREA.0 as usize), LPARAM(0));
        }
        TRUE
    }
    unsafe {
        let _ = EnumWindows(Some(cb2), LPARAM(0));
    }
}

fn restore() {
    if QUITTING.swap(true, Ordering::Relaxed) {
        return;
    }
    let hook = { BAR_HOOK.lock().unwrap().clone() };
    if hook != 0 {
        unsafe {
            let _ = UnhookWinEvent(HWINEVENTHOOK(hook as *mut _));
        }
        *BAR_HOOK.lock().unwrap() = 0;
    }
    show_taskbars();
    let orig = *ORIG_WORK.lock().unwrap();
    unsafe {
        let mut r = orig;
        if r.right > r.left && r.bottom > r.top {
            let _ = SystemParametersInfoW(SPI_SETWORKAREA, 0, Some(&mut r as *mut _ as *mut _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0));
            let _ = SystemParametersInfoW(SPI_SETWORKAREA, 0, Some(&mut r as *mut _ as *mut _), SPIF_SENDCHANGE);
        }
    }
    log!("Dock saindo: barra de tarefas e area de trabalho devolvidas");
}

pub fn quit(motivo: &str) {
    log!("pedido para sair: {motivo}");
    if shell::foto() {
        return;
    }
    restore();
    unsafe { PostQuitMessage(0) };
}

fn reg_msg(name: &str) -> u32 {
    let w: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
    unsafe { RegisterWindowMessageW(PCWSTR(w.as_ptr())) }
}

unsafe extern "system" fn msg_proc(h: HWND, m: u32, w_: WPARAM, l: LPARAM) -> LRESULT {
    if m == shell::WM_NA_INTERFACE {
        shell::roda_na_interface(l);
        return LRESULT(0);
    }
    if m == WM_HOTKEY && w_.0 == 1 {
        quit("atalho Ctrl+Alt+Shift+F12");
        return LRESULT(0);
    }
    if m == WM_TIMER && w_.0 == 1 {
        hide_taskbars();
        crate::ilha::tick();
        return LRESULT(0);
    }
    if m == WM_TIMER && w_.0 == 2 {
        if apps::refresh() {
            dock::update();
        }
        return LRESULT(0);
    }
    if m == reg_msg("ShellAjustesMudaram") {
        shell::load_settings();
        crate::backdrop::reload();
        dock::reload_settings();
        dock::apply_theme();
        crate::ilha::reload();
        apply_work_area();
        return LRESULT(0);
    }
    if m == reg_msg("ShellReiniciar") {
        quit("reiniciar");
        return LRESULT(0);
    }
    if m == WM_SETTINGCHANGE && w_.0 == SPI_SETWORKAREA.0 as usize && !QUITTING.load(Ordering::Relaxed) {
        apply_work_area();
        return LRESULT(0);
    }
    if m == WM_DISPLAYCHANGE {
        dock::reload_settings();
        crate::ilha::reposition();
        apply_work_area();
        return LRESULT(0);
    }
    if m == WM_QUERYENDSESSION {
        return LRESULT(1);
    }
    if m == WM_ENDSESSION {
        if w_.0 != 0 {
            restore();
        }
        return LRESULT(0);
    }
    if m == WM_DESTROY {
        PostQuitMessage(0);
        return LRESULT(0);
    }
    DefWindowProcW(h, m, w_, l)
}

pub fn rodar() -> i32 {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--sair") {
        unsafe {
            if let Ok(h) = FindWindowW(w!("ShellMensagens"), None) {
                let _ = PostMessageW(h, WM_HOTKEY, WPARAM(1), LPARAM(0));
                for _ in 0..80 {
                    if FindWindowW(w!("ShellMensagens"), None).is_err() {
                        break;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(250));
                }
            }
        }
        return 0;
    }
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let hi: HINSTANCE = GetModuleHandleW(None).map(|m| HINSTANCE(m.0)).unwrap_or_default();
        shell::set_inst(hi);
        let dir = shell::dir();
        let _ = std::fs::rename(format!("{dir}\\dock.log"), format!("{dir}\\dock-anterior.log"));
        shell::log_abrir(&format!("{dir}\\dock.log"));
        log!("WacOS Dock iniciando");
        let _ = OleInitialize(None);
        if !ui::init() {
            log!("erro: Direct2D/DirectWrite");
            return 1;
        }
        shell::load_settings();
        crate::backdrop::reload();
        crate::anim::REDUCE_MOTION.store(shell::setting("reduzir_movimento", "0") == "1" || liquid::system1_ajuste(), Ordering::Relaxed);
        let mut ow = RECT::default();
        let _ = SystemParametersInfoW(SPI_GETWORKAREA, 0, Some(&mut ow as *mut _ as *mut _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0));
        *ORIG_WORK.lock().unwrap() = ow;
        apps::load(&format!("{dir}\\{}", nomes::EXE_FINDER));
        apps::refresh();
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(msg_proc), hInstance: hi, lpszClassName: w!("ShellMensagens"), ..Default::default() });
        let g_msg = CreateWindowExW(WS_EX_TOOLWINDOW, w!("ShellMensagens"), w!(""), WS_POPUP, 0, 0, 0, 0, None, None, hi, None).unwrap_or_default();
        MSG_WND.store(g_msg.0 as isize, Ordering::Relaxed);
        shell::set_msg_wnd(g_msg);
        apps::ours().push(g_msg);
        if !dock::create(hi) {
            log!("erro criando as janelas do Dock");
            restore();
            return 1;
        }
        crate::ilha::create(hi);
        hide_taskbars();
        let hk = SetWinEventHook(EVENT_OBJECT_SHOW, EVENT_OBJECT_SHOW, None, Some(on_barra_windows), 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS);
        if !hk.0.is_null() {
            *BAR_HOOK.lock().unwrap() = hk.0 as isize;
        }
        apply_work_area();
        let _ = RegisterHotKey(g_msg, 1, MOD_CONTROL | MOD_ALT | MOD_SHIFT | MOD_NOREPEAT, VK_F12.0 as u32);
        SetTimer(g_msg, 1, 1000, None);
        SetTimer(g_msg, 2, 250, None);
        log!("Dock pronto");
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&m);
            DispatchMessageW(&m);
        }
        restore();
    }
    0
}

pub fn esvaziar_lixeira_depois() {
    shell::na_interface(Box::new(|| dock::esvaziar_lixeira()));
}
