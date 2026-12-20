//! Dynamic Island — compact black pill at the top of the screen.
//! Collapsed: live clock. Hover: expands with date and large clock. Click: toggles.
#![allow(dead_code)]

use comum::windows::core::*;
use comum::windows::Win32::Foundation::*;
use comum::windows::Win32::Graphics::Direct2D::*;
use comum::windows::Win32::Graphics::DirectWrite::*;
use comum::windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTONEAREST};
use comum::windows::Win32::System::SystemInformation::GetLocalTime;
use comum::windows::Win32::UI::Controls::WM_MOUSELEAVE;
use comum::windows::Win32::UI::HiDpi::GetDpiForWindow;
use comum::windows::Win32::UI::Input::KeyboardAndMouse::{TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT};
use comum::windows::Win32::UI::WindowsAndMessaging::*;
use comum::*;

use crate::ui;

const CLASS: PCWSTR = w!("WacOSDynamicIsland");
const COLLAPSED_W: f32 = 148.0;
const COLLAPSED_H: f32 = 30.0;
const EXPANDED_W: f32 = 340.0;
const EXPANDED_H: f32 = 112.0;

struct State {
    hwnd: HWND,
    surface: ui::Surface,
    expanded: bool,
    hovering: bool,
    scale: f32,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
}

static ST: Global<Option<State>> = Global::new(None);

fn ativa() -> bool {
    crate::shell::setting("ilha_ativa", "1") != "0"
}

fn metrics(st: &State) -> (i32, i32, f32) {
    let k = st.scale;
    let (wd, hd) = if st.expanded { (EXPANDED_W, EXPANDED_H) } else { (COLLAPSED_W, COLLAPSED_H) };
    ((wd * k).round() as i32, (hd * k).round() as i32, k)
}

fn layout(st: &mut State) {
    let (w, h, k) = metrics(st);
    let mon = unsafe { MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTONEAREST) };
    let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
    unsafe {
        let _ = GetMonitorInfoW(mon, &mut mi);
    }
    st.w = w;
    st.h = h;
    st.x = mi.rcMonitor.left + (mi.rcMonitor.right - mi.rcMonitor.left - w) / 2;
    st.y = mi.rcMonitor.top + (4.0 * k).round() as i32;
}

unsafe fn draw_text(rt: &ID2D1RenderTarget, text: &str, size: f32, weight: DWRITE_FONT_WEIGHT, alpha: f32, r: RectF, align: DWRITE_TEXT_ALIGNMENT) {
    let Ok(br) = rt.CreateSolidColorBrush(&col(1.0, 1.0, 1.0, alpha), None) else { return };
    let tf = ui::format(size, weight, false, align);
    let t = w(text);
    rt.DrawText(&t, &tf, &r, &br, D2D1_DRAW_TEXT_OPTIONS_NONE, DWRITE_MEASURING_MODE_NATURAL);
}

fn paint() {
    let Some(st) = ST.get().as_mut() else { return };
    if st.hwnd.0.is_null() {
        return;
    }
    let (w, h, k) = metrics(st);
    let (wd, hd) = (w as f32 / k, h as f32 / k);
    let expanded = st.expanded;
    let hwnd = st.hwnd;
    let x = st.x;
    let y = st.y;
    let surface = &mut st.surface;
    let Some(rt) = ui::begin(surface, w, h, k) else { return };
    unsafe {
        let bg = col(0.025, 0.025, 0.03, 0.97);
        let Ok(brush) = rt.CreateSolidColorBrush(&bg, None) else { return };
        let rad = if expanded { 22.0 } else { hd / 2.0 };
        let rect = RectF { left: 0.0, top: 0.0, right: wd, bottom: hd };
        rt.FillRoundedRectangle(&comum::rr(rect, rad, rad), &brush);
        let Ok(border) = rt.CreateSolidColorBrush(&col(1.0, 1.0, 1.0, 0.12), None) else { return };
        rt.DrawRoundedRectangle(&comum::rr(rect, rad, rad), &border, 1.0, None);

        let t = GetLocalTime();
        if expanded {
            // green live dot + label
            let Ok(dot) = rt.CreateSolidColorBrush(&col(0.30, 0.82, 0.44, 1.0), None) else { return };
            rt.FillEllipse(&D2D1_ELLIPSE { point: pt(26.0, 25.0), radiusX: 4.0, radiusY: 4.0 }, &dot);
            draw_text(&rt, "DYNAMIC ISLAND", 9.0, DWRITE_FONT_WEIGHT_SEMI_BOLD, 0.55, rf(38.0, 16.0, wd - 20.0, 36.0), DWRITE_TEXT_ALIGNMENT_LEADING);
            let clock = format!("{:02}:{:02}:{:02}", t.wHour, t.wMinute, t.wSecond);
            draw_text(&rt, &clock, 34.0, DWRITE_FONT_WEIGHT_SEMI_BOLD, 0.96, rf(20.0, 36.0, wd - 20.0, 82.0), DWRITE_TEXT_ALIGNMENT_LEADING);
            let date = format!("{} {} {}, {}", WEEKDAYS[t.wDayOfWeek as usize % 7], MONTHS[(t.wMonth as usize).saturating_sub(1) % 12], t.wDay, t.wYear);
            draw_text(&rt, &date, 12.0, DWRITE_FONT_WEIGHT_NORMAL, 0.62, rf(20.0, 82.0, wd - 20.0, 106.0), DWRITE_TEXT_ALIGNMENT_LEADING);
        } else {
            let clock = format!("{:02}:{:02}", t.wHour, t.wMinute);
            draw_text(&rt, &clock, 12.5, DWRITE_FONT_WEIGHT_SEMI_BOLD, 0.94, rf(0.0, 6.0, wd, hd - 5.0), DWRITE_TEXT_ALIGNMENT_CENTER);
        }
    }
    ui::end(surface, true, POINT { x, y });
}

const WEEKDAYS: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];

unsafe extern "system" fn wnd_proc(hwnd: HWND, msg: u32, w_: WPARAM, l: LPARAM) -> LRESULT {
    match msg {
        WM_MOUSEMOVE => {
            if let Some(st) = ST.get().as_mut() {
                if !st.hovering {
                    st.hovering = true;
                    let mut t = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
                    let _ = TrackMouseEvent(&mut t);
                    if !st.expanded {
                        st.expanded = true;
                        layout(st);
                        paint();
                    }
                }
            }
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            if let Some(st) = ST.get().as_mut() {
                st.hovering = false;
                if st.expanded {
                    st.expanded = false;
                    layout(st);
                    paint();
                }
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            if let Some(st) = ST.get().as_mut() {
                st.expanded = !st.expanded;
                layout(st);
                paint();
            }
            LRESULT(0)
        }
        WM_ERASEBKGND => LRESULT(1),
        _ => DefWindowProcW(hwnd, msg, w_, l),
    }
}

pub fn create(hi: HINSTANCE) -> bool {
    unsafe {
        let _ = RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(wnd_proc),
            hInstance: hi,
            lpszClassName: CLASS,
            ..Default::default()
        });
        let ex = WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_LAYERED;
        let hwnd = match CreateWindowExW(ex, CLASS, w!("Dynamic Island"), WS_POPUP, 0, 0, 10, 10, None, None, hi, None) {
            Ok(h) => h,
            Err(e) => {
                crate::log!("ilha: CreateWindowExW falhou: {e}");
                return false;
            }
        };
        let dpi = GetDpiForWindow(hwnd);
        let scale = if dpi > 0 { dpi as f32 / 96.0 } else { 1.0 };
        let mut st = State {
            hwnd,
            surface: ui::Surface { hwnd, ..Default::default() },
            expanded: false,
            hovering: false,
            scale,
            x: 0,
            y: 0,
            w: 0,
            h: 0,
        };
        layout(&mut st);
        *ST.get() = Some(st);
        if !ativa() {
            return true;
        }
        paint();
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        true
    }
}

pub fn tick() {
    if let Some(st) = ST.get().as_ref() {
        if ativa() && !st.hwnd.0.is_null() {
            paint();
        }
    }
}

pub fn reload() {
    let Some(st) = ST.get().as_mut() else { return };
    if st.hwnd.0.is_null() {
        return;
    }
    unsafe {
        if ativa() {
            paint();
            let _ = ShowWindow(st.hwnd, SW_SHOWNOACTIVATE);
        } else {
            let _ = ShowWindow(st.hwnd, SW_HIDE);
        }
    }
}

pub fn reposition() {
    let Some(st) = ST.get().as_mut() else { return };
    if st.hwnd.0.is_null() {
        return;
    }
    layout(st);
    if ativa() {
        paint();
    }
}
