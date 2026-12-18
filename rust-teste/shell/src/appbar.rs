//! Compatibilidade de área de trabalho com o MyDockFinder (MDF).
//!
//! O Windows reserva a área de trabalho somando as bordas dos AppBars registrados. O MDF registra
//! a borda de baixo; a barra de menus do WacOS precisa aparecer como AppBar do topo para que o
//! Explorer some as duas faixas de uma vez, sem um segundo gestor de área. Sem MDF, nada muda.
//!
//! Este módulo só registra a barra como AppBar: a área de trabalho continua sendo gerida por
//! principal::apply_work_area (a lógica 696a5b6e). Aqui não há SPI_SETWORKAREA nem reenvio de
//! WM_SETTINGCHANGE — o Explorer é o dono da negociação da faixa enquanto o AppBar está ativo.

use std::sync::atomic::{AtomicBool, AtomicI32, AtomicIsize, AtomicU32, Ordering};

use comum::windows::core::*;
use comum::windows::Win32::Foundation::*;
use comum::windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromWindow, HMONITOR, MONITORINFO, MONITOR_DEFAULTTOPRIMARY};
use comum::windows::Win32::UI::Shell::*;
use comum::windows::Win32::UI::WindowsAndMessaging::*;

use crate::{log, menubar, mydockfinder, shell};

/// registrado agora (topo reservado pelo Explorer)
static REGISTRADO: AtomicBool = AtomicBool::new(false);
/// mensagem privada com que o Explorer avisa ABN_POSCHANGED
static CALLBACK: AtomicU32 = AtomicU32::new(0);
/// janela usada como AppBar (a barra principal)
static APPBAR_HWND: AtomicIsize = AtomicIsize::new(0);
/// último estado confirmado por setpos: (monitor, topo). Evita renegociar a faixa quando nada
/// mudou. ABN_POSCHANGED (on_message) chama setpos SEMPRE — não é limitado por este cache.
static LAST_MON: AtomicIsize = AtomicIsize::new(0);
static LAST_TOP: AtomicI32 = AtomicI32::new(-1);

fn callback_msg() -> u32 {
    let v = CALLBACK.load(Ordering::Relaxed);
    if v != 0 {
        return v;
    }
    let m = unsafe { RegisterWindowMessageW(w!("WacOSMenuBarAppBar")) };
    let m = if m == 0 { WM_USER + 0x51 } else { m };
    CALLBACK.store(m, Ordering::Relaxed);
    m
}

pub fn is_active() -> bool {
    REGISTRADO.load(Ordering::Relaxed)
}

/// chamada do WndProc da barra: o Explorer pede para o AppBar confirmar a faixa depois de recalcular.
/// Deve responder a TODOS os ABN_POSCHANGED (issues #1/#62): não limitar ao primeiro.
pub fn on_message(h: HWND, m: u32, w_: WPARAM) -> bool {
    if !REGISTRADO.load(Ordering::Relaxed) || m != callback_msg() {
        return false;
    }
    if w_.0 as u32 == ABN_POSCHANGED {
        unsafe { setpos(h); }
        return true;
    }
    false
}

unsafe fn setpos(h: HWND) -> bool {
    let hm = MonitorFromWindow(h, MONITOR_DEFAULTTOPRIMARY);
    let topo = menubar::reserved_on(hm);
    if topo <= 0 {
        return false;
    }
    let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
    if !GetMonitorInfoW(hm, &mut mi).as_bool() {
        return false;
    }
    let mut d = APPBARDATA {
        cbSize: std::mem::size_of::<APPBARDATA>() as u32,
        hWnd: h,
        uCallbackMessage: callback_msg(),
        uEdge: ABE_TOP,
        rc: RECT { left: mi.rcMonitor.left, top: mi.rcMonitor.top, right: mi.rcMonitor.right, bottom: mi.rcMonitor.top + topo },
        lParam: LPARAM(0),
    };
    SHAppBarMessage(ABM_QUERYPOS, &mut d);
    SHAppBarMessage(ABM_SETPOS, &mut d);
    LAST_MON.store(hm.0 as isize, Ordering::Relaxed);
    LAST_TOP.store(topo, Ordering::Relaxed);
    true
}

unsafe fn register(h: HWND) {
    let mut d = APPBARDATA {
        cbSize: std::mem::size_of::<APPBARDATA>() as u32,
        hWnd: h,
        uCallbackMessage: callback_msg(),
        uEdge: ABE_TOP,
        rc: RECT::default(),
        lParam: LPARAM(0),
    };
    if SHAppBarMessage(ABM_NEW, &mut d) == 0 {
        return;
    }
    APPBAR_HWND.store(h.0 as isize, Ordering::Relaxed);
    REGISTRADO.store(true, Ordering::Relaxed);
    setpos(h);
    log!("appbar: barra de menus registrada no topo (compatibilidade MyDockFinder)");
}

unsafe fn unregister() {
    let k = APPBAR_HWND.swap(0, Ordering::Relaxed);
    if k != 0 {
        let mut d = APPBARDATA {
            cbSize: std::mem::size_of::<APPBARDATA>() as u32,
            hWnd: HWND(k as *mut _),
            uCallbackMessage: callback_msg(),
            uEdge: ABE_TOP,
            rc: RECT::default(),
            lParam: LPARAM(0),
        };
        SHAppBarMessage(ABM_REMOVE, &mut d);
    }
    REGISTRADO.store(false, Ordering::Relaxed);
    LAST_MON.store(0, Ordering::Relaxed);
    LAST_TOP.store(-1, Ordering::Relaxed);
    log!("appbar: barra de menus saiu do AppBar (MyDockFinder não ativo)");
}

/// Chamada periodicamente (timer de 1 s). Só atua quando o MDF está ativo e a barra reserva
/// espaço no topo; nesse caso registra/atualiza/remove o AppBar.
pub fn sync() {
    if shell::foto() {
        return;
    }
    let mdf = mydockfinder::running();
    let h = menubar::hwnd();
    let hm = if h.0.is_null() { HMONITOR::default() } else { unsafe { MonitorFromWindow(h, MONITOR_DEFAULTTOPRIMARY) } };
    let topo = if hm.0.is_null() { 0 } else { menubar::reserved_on(hm) };
    let want = mdf && topo > 0;
    unsafe {
        if !want {
            if REGISTRADO.load(Ordering::Relaxed) {
                unregister();
            }
            return;
        }
        if !REGISTRADO.load(Ordering::Relaxed) {
            register(h);
            return;
        }
        // Regime estável: só renegocia se o monitor ou a altura mudou. ABN_POSCHANGED (on_message)
        // continua chamando setpos em TODOS os eventos — esse cache não limita o Explorer.
        let changed = LAST_MON.load(Ordering::Relaxed) != hm.0 as isize || LAST_TOP.load(Ordering::Relaxed) != topo;
        if changed {
            setpos(h);
        }
    }
}
