//! Reserve the menu-bar edge through Explorer while MyDockFinder owns another
//! AppBar. SPI_SETWORKAREA alone is lost each time Explorer negotiates its Dock.
use std::sync::atomic::{AtomicBool, Ordering};

use comum::windows::core::*;
use comum::windows::Win32::Foundation::*;
use comum::windows::Win32::Graphics::Gdi::*;
use comum::windows::Win32::UI::Shell::*;
use comum::windows::Win32::UI::WindowsAndMessaging::*;
use comum::*;

const CLASS: PCWSTR = w!("WacOSMenuReservation");
const CALLBACK: u32 = WM_APP + 0x176;
static BUSY: AtomicBool = AtomicBool::new(false);
static DIRTY: AtomicBool = AtomicBool::new(true);
static BARS: Global<Vec<Reservation>> = Global::new(Vec::new());

struct Reservation {
    monitor: HMONITOR,
    hwnd: HWND,
    monitor_rect: RECT,
    height: i32,
    negotiated: RECT,
}

unsafe extern "system" fn reservation_proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if m == CALLBACK && w.0 == ABN_POSCHANGED as usize {
        DIRTY.store(true, Ordering::Relaxed);
        // Let Explorer finish all AppBar negotiations before querying again.
        SetTimer(h, 1, 150, None);
        return LRESULT(0);
    }
    if m == WM_TIMER && w.0 == 1 {
        let _ = KillTimer(h, 1);
        crate::principal::apply_work_area();
        return LRESULT(0);
    }
    if m == WM_MOUSEACTIVATE {
        return LRESULT(MA_NOACTIVATE as isize);
    }
    if m == WM_WINDOWPOSCHANGED && !BUSY.load(Ordering::Acquire) {
        let mut data = APPBARDATA { cbSize: std::mem::size_of::<APPBARDATA>() as u32, hWnd: h, ..Default::default() };
        SHAppBarMessage(ABM_WINDOWPOSCHANGED, &mut data);
    }
    DefWindowProcW(h, m, w, l)
}

fn top_strip(mut queried: RECT, height: i32) -> RECT {
    queried.bottom = queried.top + height;
    queried
}

unsafe fn remove(bar: Reservation) {
    let _ = KillTimer(bar.hwnd, 1);
    let mut data = APPBARDATA { cbSize: std::mem::size_of::<APPBARDATA>() as u32, hWnd: bar.hwnd, ..Default::default() };
    SHAppBarMessage(ABM_REMOVE, &mut data);
    let _ = DestroyWindow(bar.hwnd);
}

/// Runs on the Shell UI thread. Hidden windows reserve space without adding
/// another visible surface or stealing focus from desktop keyboard operations.
pub fn sync() {
    if BUSY.swap(true, Ordering::AcqRel) {
        return;
    }
    struct Unlock;
    impl Drop for Unlock {
        fn drop(&mut self) { BUSY.store(false, Ordering::Release); }
    }
    let _unlock = Unlock;
    unsafe {
        let mut desired = Vec::<(HMONITOR, RECT, i32)>::new();
        unsafe extern "system" fn monitor(hm: HMONITOR, _: HDC, _: *mut RECT, l: LPARAM) -> BOOL {
            let height = crate::menubar::reserved_on(hm);
            let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
            if height > 0 && GetMonitorInfoW(hm, &mut mi).as_bool() {
                (*(l.0 as *mut Vec<(HMONITOR, RECT, i32)>)).push((hm, mi.rcMonitor, height));
            }
            TRUE
        }
        if crate::mydockfinder::running() && !GetShellWindow().0.is_null() {
            let _ = EnumDisplayMonitors(None, None, Some(monitor), LPARAM(&mut desired as *mut _ as isize));
        }
        // Do not keep a mutable reference into BARS across synchronous Shell calls.
        let mut bars = std::mem::take(BARS.get());
        let mut retained = Vec::new();
        for bar in bars.drain(..) {
            if desired.iter().any(|(hm, _, _)| *hm == bar.monitor) && IsWindow(bar.hwnd).as_bool() {
                retained.push(bar);
            } else {
                remove(bar);
            }
        }
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(reservation_proc), lpszClassName: CLASS, ..Default::default() });
        let dirty = DIRTY.swap(false, Ordering::Relaxed);
        for (hm, rect, height) in desired {
            if !retained.iter().any(|bar| bar.monitor == hm) {
                let Ok(hwnd) = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, CLASS, w!(""), WS_POPUP, rect.left, rect.top, 1, 1, None, None, None, None) else { continue };
                let mut data = APPBARDATA { cbSize: std::mem::size_of::<APPBARDATA>() as u32, hWnd: hwnd, uCallbackMessage: CALLBACK, ..Default::default() };
                if SHAppBarMessage(ABM_NEW, &mut data) == 0 {
                    let _ = DestroyWindow(hwnd);
                    continue;
                }
                retained.push(Reservation { monitor: hm, hwnd, monitor_rect: RECT::default(), height: 0, negotiated: RECT::default() });
            }
            let bar = retained.iter_mut().find(|bar| bar.monitor == hm).unwrap();
            if !dirty && bar.monitor_rect == rect && bar.height == height {
                continue;
            }
            let mut data = APPBARDATA { cbSize: std::mem::size_of::<APPBARDATA>() as u32, hWnd: bar.hwnd, uEdge: ABE_TOP, rc: rect, ..Default::default() };
            SHAppBarMessage(ABM_QUERYPOS, &mut data);
            data.rc = top_strip(data.rc, height);
            if bar.negotiated != data.rc || bar.height != height {
                SHAppBarMessage(ABM_SETPOS, &mut data);
                bar.negotiated = data.rc;
                let _ = SetWindowPos(bar.hwnd, None, data.rc.left, data.rc.top,
                    data.rc.right - data.rc.left, data.rc.bottom - data.rc.top,
                    SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER);
                crate::log!("menu AppBar: reserva {},{}-{},{}", data.rc.left, data.rc.top, data.rc.right, data.rc.bottom);
            }
            bar.monitor_rect = rect;
            bar.height = height;
        }
        *BARS.get() = retained;
    }
}

pub fn stop() {
    let bars = std::mem::take(BARS.get());
    for bar in bars {
        unsafe { remove(bar); }
    }
    DIRTY.store(true, Ordering::Relaxed);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn top_reservation_uses_height_after_query_without_consuming_dock_space() {
        let queried = RECT { left: -1920, top: 0, right: 0, bottom: 1000 };
        assert_eq!(top_strip(queried, 45), RECT { bottom: 45, ..queried });
        let other_top_bar = RECT { top: 30, ..queried };
        assert_eq!(top_strip(other_top_bar, 45).bottom, 75);
    }
}
