//! Floating 215% magnification capsule pill for window traffic-light buttons.
//! Shared by `WacOSWindow.dll` (all external apps) and WacOS's own apps when `semaforos_ampliar=1`.

use std::cell::RefCell;

use windows::core::{w, Interface};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMSBT_NONE, DWMWA_SYSTEMBACKDROP_TYPE};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::SystemInformation::GetTickCount;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT,
    VK_LBUTTON, VK_MENU,
};
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::semaforo::{self, Kind};
use crate::util::{col, draw_strokes, ell, makelparam, pt, rf, rr, Cor, Ponto};

pub const CLASS_NAME: &str = "WacOSSemaforoPilula";
const TIMER_ANIM: usize = 1;
const TIMER_WATCH: usize = 2;
const TIMER_VERDE: usize = 3;
const WM_MOUSELEAVE_: u32 = 0x02A3;
const ANIM_MS: f32 = 130.0;
const SHADOW_PAD_PT: f32 = 10.0;
const PILL_PAD_PT: f32 = 5.5;

#[derive(Clone, Copy, Debug)]
pub struct Pedido {
    pub owner: HWND,
    pub acao_alvo: HWND,
    pub acao_msg: u32,
    /// Screen X of the leftmost and rightmost button centers at rest.
    pub anchor_left: i32,
    pub anchor_right: i32,
    pub anchor_cy: i32,
    pub anchor_rect: RECT,
    pub base_r: f32,
    pub base_pitch: f32,
    pub can: [bool; 3],
    pub direita: bool,
    pub tahoe: bool,
    pub mod_inst: HINSTANCE,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Geometria {
    /// Popup window rect in screen px (includes shadow margin).
    pub wnd: RECT,
    /// Visible capsule body rect in popup-local pt.
    pub pill: D2D_RECT_F,
    /// Centers of buttons in visual left-to-right order, in popup-local pt.
    pub centers: [Ponto; 3],
    /// Logical button indices (`0` close, `1` minimize, `2` zoom) matching `centers`.
    pub order: [usize; 3],
    /// Button circle radius in pt.
    pub r: f32,
    /// Background capsule opacity/expansion factor (0..=1).
    pub k: f32,
}

pub fn ordem_botoes(direita: bool) -> [usize; 3] {
    if direita { [1, 2, 0] } else { [0, 1, 2] }
}

pub fn target_raio(base_r: f32) -> f32 {
    (base_r * 2.15).clamp(13.5, 16.0)
}

pub fn target_pitch(base_r: f32) -> f32 {
    target_raio(base_r) * 2.22
}

pub fn ease_out_cubic(t: f32) -> f32 {
    let k = t.clamp(0.0, 1.0);
    1.0 - (1.0 - k) * (1.0 - k) * (1.0 - k)
}

pub fn step_anim(cur: f32, target: f32, dt_ms: u32) -> f32 {
    let d = (dt_ms.min(64) as f32) / ANIM_MS;
    if target > cur {
        (cur + d).min(target).clamp(0.0, 1.0)
    } else {
        (cur - d).max(target).clamp(0.0, 1.0)
    }
}

pub fn calcular_geometria(
    anchor_left: i32,
    anchor_right: i32,
    anchor_cy: i32,
    base_r: f32,
    base_pitch: f32,
    direita: bool,
    sc: f32,
    mon: RECT,
    t: f32,
) -> Geometria {
    let sc = sc.max(0.5);
    let k = ease_out_cubic(t);
    let br = base_r.clamp(4.0, 10.0);
    let bp = base_pitch.max(br * 2.0 + 2.0);
    let tr = target_raio(br);
    let tp = target_pitch(br);
    let r = br + (tr - br) * k;
    let pitch = bp + (tp - bp) * k;

    let pad_t = PILL_PAD_PT;
    let pill_w_pt = 2.0 * tp + 2.0 * tr + 2.0 * pad_t;
    let pill_h_pt = 2.0 * tr + 2.0 * pad_t;
    let pill_w_px = (pill_w_pt * sc).ceil() as i32;
    let pill_h_px = (pill_h_pt * sc).ceil() as i32;

    // Anchor so the pill pops outward over neighboring titlebar icons without jumping off the window corner.
    let shift = (tr - br) * 0.35 * sc;
    let mut pill_left = if !direita {
        (anchor_left as f32 + shift - (tr + pad_t) * sc).round() as i32
    } else {
        (anchor_right as f32 - shift + (tr + pad_t) * sc).round() as i32 - pill_w_px
    };
    let mut pill_top = anchor_cy - pill_h_px / 2;

    if mon.right - mon.left >= pill_w_px {
        pill_left = pill_left.clamp(mon.left, mon.right - pill_w_px);
    }
    if mon.bottom - mon.top >= pill_h_px {
        pill_top = pill_top.clamp(mon.top, mon.bottom - pill_h_px);
    }

    let sh_px = (SHADOW_PAD_PT * sc).ceil() as i32;
    let wnd = RECT {
        left: pill_left - sh_px,
        top: pill_top - sh_px,
        right: pill_left + pill_w_px + sh_px,
        bottom: pill_top + pill_h_px + sh_px,
    };

    // Animated capsule rect centered inside the popup body.
    let cur_w = 2.0 * pitch + 2.0 * r + 2.0 * (pad_t * k);
    let cur_h = 2.0 * r + 2.0 * (pad_t * k);
    let sh_pt = sh_px as f32 / sc;
    let full_w = pill_w_px as f32 / sc;
    let full_h = pill_h_px as f32 / sc;
    let cy_pt = sh_pt + full_h / 2.0;

    let (body_left, body_right) = if !direita {
        let rest_left = (anchor_left - pill_left) as f32 / sc - br;
        let tgt_left = sh_pt;
        let l = (sh_pt + rest_left) + (tgt_left - (sh_pt + rest_left)) * k;
        (l, l + cur_w)
    } else {
        let rest_right = (anchor_right - pill_left) as f32 / sc + br;
        let tgt_right = sh_pt + full_w;
        let rr_ = (sh_pt + rest_right) + (tgt_right - (sh_pt + rest_right)) * k;
        (rr_ - cur_w, rr_)
    };

    let pill = rf(body_left, cy_pt - cur_h / 2.0, body_right, cy_pt + cur_h / 2.0);
    let first_cx = body_left + pad_t * k + r;
    let centers = [
        pt(first_cx, cy_pt),
        pt(first_cx + pitch, cy_pt),
        pt(first_cx + 2.0 * pitch, cy_pt),
    ];

    Geometria {
        wnd,
        pill,
        centers,
        order: ordem_botoes(direita),
        r,
        k,
    }
}

pub fn hit_test_geo(g: &Geometria, x_pt: f32, y_pt: f32) -> i32 {
    let hit_r = (g.r + 2.0).max(9.0);
    for (idx, c) in g.centers.iter().enumerate() {
        let dx = x_pt - c.x;
        let dy = y_pt - c.y;
        if dx * dx + dy * dy <= hit_r * hit_r {
            return g.order[idx] as i32;
        }
    }
    -1
}

struct State {
    hwnd: HWND,
    owner: HWND,
    owner_rect: RECT,
    pedido: Option<Pedido>,
    t: f32,
    target: f32,
    last_tick: u32,
    hover_k: i32,
    press_k: i32,
    visible: bool,
    verde_timer: bool,
    d2d: Option<ID2D1Factory>,
    rt: Option<ID2D1DCRenderTarget>,
    stroke_round: Option<ID2D1StrokeStyle>,
    last_geo: Option<Geometria>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            hwnd: HWND::default(),
            owner: HWND::default(),
            owner_rect: RECT::default(),
            pedido: None,
            t: 0.0,
            target: 0.0,
            last_tick: 0,
            hover_k: -1,
            press_k: -1,
            visible: false,
            verde_timer: false,
            d2d: None,
            rt: None,
            stroke_round: None,
            last_geo: None,
        }
    }
}

thread_local! {
    static TL: RefCell<State> = RefCell::new(State::default());
}

fn ensure_d2d(st: &mut State) -> bool {
    if st.rt.is_some() {
        return true;
    }
    unsafe {
        if st.d2d.is_none() {
            let Ok(f) = D2D1CreateFactory::<ID2D1Factory>(
                D2D1_FACTORY_TYPE_SINGLE_THREADED,
                Some(&D2D1_FACTORY_OPTIONS::default()),
            ) else {
                return false;
            };
            st.stroke_round = f
                .CreateStrokeStyle(
                    &D2D1_STROKE_STYLE_PROPERTIES {
                        startCap: D2D1_CAP_STYLE_ROUND,
                        endCap: D2D1_CAP_STYLE_ROUND,
                        dashCap: D2D1_CAP_STYLE_ROUND,
                        lineJoin: D2D1_LINE_JOIN_ROUND,
                        ..Default::default()
                    },
                    None,
                )
                .ok();
            st.d2d = Some(f);
        }
        let Some(f) = st.d2d.as_ref() else { return false };
        let props = D2D1_RENDER_TARGET_PROPERTIES {
            r#type: D2D1_RENDER_TARGET_TYPE_DEFAULT,
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: 96.0,
            dpiY: 96.0,
            usage: D2D1_RENDER_TARGET_USAGE_NONE,
            minLevel: D2D1_FEATURE_LEVEL_DEFAULT,
        };
        st.rt = f.CreateDCRenderTarget(&props).ok();
        st.rt.is_some()
    }
}

fn scale_of(h: HWND) -> f32 {
    let d = unsafe { GetDpiForWindow(h) };
    (if d == 0 { 96 } else { d } as f32 / 96.0).max(0.5)
}

fn monitor_of(pt_: POINT) -> RECT {
    unsafe {
        let m = MonitorFromPoint(pt_, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if GetMonitorInfoW(m, &mut mi).as_bool() {
            mi.rcMonitor
        } else {
            RECT {
                left: 0,
                top: 0,
                right: GetSystemMetrics(SM_CXSCREEN),
                bottom: GetSystemMetrics(SM_CYSCREEN),
            }
        }
    }
}

fn clear_verde(st: &mut State) {
    if st.verde_timer && !st.hwnd.0.is_null() {
        unsafe {
            let _ = KillTimer(st.hwnd, TIMER_VERDE);
        }
        st.verde_timer = false;
    }
}

fn hide_now(st: &mut State) {
    clear_verde(st);
    st.target = 0.0;
    st.t = 0.0;
    st.hover_k = -1;
    st.press_k = -1;
    st.visible = false;
    if !st.hwnd.0.is_null() {
        unsafe {
            let _ = KillTimer(st.hwnd, TIMER_ANIM);
            let _ = KillTimer(st.hwnd, TIMER_WATCH);
            let _ = ShowWindow(st.hwnd, SW_HIDE);
        }
    }
}

fn destroy_wnd(st: &mut State) {
    hide_now(st);
    if !st.hwnd.0.is_null() {
        unsafe {
            let _ = DestroyWindow(st.hwnd);
        }
        st.hwnd = HWND::default();
    }
    st.owner = HWND::default();
    st.pedido = None;
    st.last_geo = None;
}

fn ensure_window(st: &mut State, owner: HWND, mod_inst: HINSTANCE) -> bool {
    if !st.hwnd.0.is_null() {
        if unsafe { IsWindow(st.hwnd).as_bool() } && st.owner == owner {
            return true;
        }
        destroy_wnd(st);
    }
    unsafe {
        let inst = if !mod_inst.0.is_null() {
            mod_inst
        } else {
            GetModuleHandleW(None).map(|m| HINSTANCE(m.0)).unwrap_or_default()
        };
        let mut wc = WNDCLASSW::default();
        if GetClassInfoW(inst, w!("WacOSSemaforoPilula"), &mut wc).is_err() {
            let _ = RegisterClassW(&WNDCLASSW {
                lpfnWndProc: Some(wnd_proc),
                hInstance: inst,
                lpszClassName: w!("WacOSSemaforoPilula"),
                hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                ..Default::default()
            });
        }
        let ex = WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
        let hwnd = CreateWindowExW(
            ex,
            w!("WacOSSemaforoPilula"),
            w!(""),
            WS_POPUP,
            0,
            0,
            1,
            1,
            owner,
            None,
            inst,
            None,
        )
        .unwrap_or_default();
        if hwnd.0.is_null() {
            return false;
        }
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_SYSTEMBACKDROP_TYPE,
            &DWMSBT_NONE as *const _ as *const _,
            std::mem::size_of_val(&DWMSBT_NONE) as u32,
        );
        st.hwnd = hwnd;
        st.owner = owner;
        true
    }
}

fn render(st: &mut State) {
    let Some(p) = st.pedido else { return };
    if st.hwnd.0.is_null() || !ensure_d2d(st) {
        return;
    }
    let sc = scale_of(p.owner);
    let mon = monitor_of(POINT {
        x: (p.anchor_left + p.anchor_right) / 2,
        y: p.anchor_cy,
    });
    let g = calcular_geometria(
        p.anchor_left,
        p.anchor_right,
        p.anchor_cy,
        p.base_r,
        p.base_pitch,
        p.direita,
        sc,
        mon,
        st.t,
    );
    st.last_geo = Some(g);

    let ww = (g.wnd.right - g.wnd.left).max(1);
    let hh = (g.wnd.bottom - g.wnd.top).max(1);
    let dpi = sc * 96.0;

    unsafe {
        let mem = CreateCompatibleDC(None);
        let bi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: ww,
                biHeight: -hh,
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
        let Ok(bmp) = CreateDIBSection(mem, &bi, DIB_RGB_COLORS, &mut bits, None, 0) else {
            let _ = DeleteDC(mem);
            return;
        };
        let old = SelectObject(mem, bmp);

        if let Some(rt) = st.rt.clone() {
            let rc = RECT { left: 0, top: 0, right: ww, bottom: hh };
            if rt.BindDC(mem, &rc).is_ok() {
                rt.SetDpi(dpi, dpi);
                rt.BeginDraw();
                rt.Clear(Some(&col(0.0, 0.0, 0.0, 0.0)));
                let rt_base: ID2D1RenderTarget = rt.cast().unwrap();
                if let Ok(br) = rt_base.CreateSolidColorBrush(&col(1.0, 1.0, 1.0, 1.0), None) {
                    let br_base: ID2D1Brush = br.cast().unwrap();
                    draw_pill(&rt_base, &br, &br_base, st.stroke_round.as_ref(), &p, &g, st.hover_k, st.press_k);
                }
                let _ = rt.EndDraw(None, None);
            }
        }

        let pos = POINT { x: g.wnd.left, y: g.wnd.top };
        let size = SIZE { cx: ww, cy: hh };
        let zero = POINT { x: 0, y: 0 };
        let bf = BLENDFUNCTION {
            BlendOp: 0,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: 1,
        };
        let _ = UpdateLayeredWindow(
            st.hwnd,
            None,
            Some(&pos),
            Some(&size),
            mem,
            Some(&zero),
            COLORREF(0),
            Some(&bf),
            ULW_ALPHA,
        );
        if !st.visible {
            let _ = ShowWindow(st.hwnd, SW_SHOWNOACTIVATE);
            st.visible = true;
        }
        SelectObject(mem, old);
        let _ = DeleteObject(bmp);
        let _ = DeleteDC(mem);
    }
}

unsafe fn draw_pill(
    rt: &ID2D1RenderTarget,
    br: &ID2D1SolidColorBrush,
    br_base: &ID2D1Brush,
    stroke: Option<&ID2D1StrokeStyle>,
    p: &Pedido,
    g: &Geometria,
    hover_k: i32,
    press_k: i32,
) {
    let rad = (g.pill.bottom - g.pill.top) / 2.0;
    let a = g.k.clamp(0.0, 1.0);

    // Soft layered drop shadow beneath the bright capsule.
    if a > 0.02 {
        for &(dy, spread, sa) in &[(4.5f32, 3.0f32, 0.07f32), (2.5, 1.5, 0.11), (1.0, 0.5, 0.14)] {
            let sr = rf(
                g.pill.left - spread,
                g.pill.top - spread * 0.5 + dy,
                g.pill.right + spread,
                g.pill.bottom + spread * 0.5 + dy,
            );
            br.SetColor(&col(0.0, 0.0, 0.0, sa * a));
            rt.FillRoundedRectangle(&rr(sr, rad + spread * 0.6, rad + spread * 0.6), br);
        }
        br.SetColor(&col(1.0, 1.0, 1.0, 0.98 * a));
        rt.FillRoundedRectangle(&rr(g.pill, rad, rad), br);
        br.SetColor(&col(0.0, 0.0, 0.0, 0.14 * a));
        rt.DrawRoundedRectangle(
            &rr(rf(g.pill.left + 0.4, g.pill.top + 0.4, g.pill.right - 0.4, g.pill.bottom - 0.4), rad - 0.4, rad - 0.4),
            br,
            0.8,
            None,
        );
    }

    let on = semaforo::pick(
        [
            col(1.0, 0.373, 0.341, 1.0),
            col(0.996, 0.737, 0.18, 1.0),
            col(0.157, 0.784, 0.251, 1.0),
        ],
        Kind::Fill,
    );
    let gg = semaforo::aqua() && !semaforo::leopard();
    let alt_held = GetAsyncKeyState(VK_MENU.0 as i32) < 0;

    for (idx, &k) in g.order.iter().enumerate() {
        let c = g.centers[idx];
        let enabled = p.can[k];
        let fill_col: Cor = if enabled {
            on[k]
        } else {
            col(0.76, 0.76, 0.78, 1.0)
        };
        br.SetColor(&fill_col);
        if !gg {
            rt.FillEllipse(&ell(c, g.r, g.r), br);
        }
        semaforo::gloss(rt, c, g.r, br);
        if !gg {
            br.SetColor(&col(0.0, 0.0, 0.0, 0.12));
            rt.DrawEllipse(&ell(c, g.r - 0.25, g.r - 0.25), br, 0.5, None);
        }

        if enabled && (press_k == k as i32 || hover_k == k as i32) {
            let darken = if press_k == k as i32 { 0.22 } else { 0.08 };
            br.SetColor(&col(0.0, 0.0, 0.0, darken));
            rt.FillEllipse(&ell(c, g.r, g.r), br);
        }

        if !enabled {
            continue;
        }
        let ga = (0.88 * a.max(0.35)).min(0.92);
        br.SetColor(&col(0.08, 0.08, 0.08, ga));
        let gs = (g.r / 7.0).max(1.0);
        let sw = (1.35 * (0.75 + 0.35 * gs)).clamp(1.2, 2.4);
        match k {
            0 => {
                let d = 2.75 * gs;
                draw_strokes(
                    rt,
                    br_base,
                    &[
                        (pt(c.x - d, c.y - d), pt(c.x + d, c.y + d)),
                        (pt(c.x - d, c.y + d), pt(c.x + d, c.y - d)),
                    ],
                    sw,
                    stroke,
                );
            }
            1 => {
                let d = 3.2 * gs;
                draw_strokes(rt, br_base, &[(pt(c.x - d, c.y), pt(c.x + d, c.y))], sw + 0.15, stroke);
            }
            _ if p.tahoe && !alt_held => {
                let s = 3.35 * gs;
                let o = 0.65 * gs;
                if let Ok(f) = rt.GetFactory() {
                    if let Ok(pg) = f.CreatePathGeometry() {
                        if let Ok(sk) = pg.Open() {
                            sk.BeginFigure(pt(c.x - s, c.y - s), D2D1_FIGURE_BEGIN_FILLED);
                            sk.AddLine(pt(c.x + s - o * 2.0, c.y - s));
                            sk.AddLine(pt(c.x - s, c.y + s - o * 2.0));
                            sk.EndFigure(D2D1_FIGURE_END_CLOSED);
                            sk.BeginFigure(pt(c.x + s, c.y + s), D2D1_FIGURE_BEGIN_FILLED);
                            sk.AddLine(pt(c.x - s + o * 2.0, c.y + s));
                            sk.AddLine(pt(c.x + s, c.y - s + o * 2.0));
                            sk.EndFigure(D2D1_FIGURE_END_CLOSED);
                            let _ = sk.Close();
                            rt.FillGeometry(&pg, br, None);
                        }
                    }
                }
            }
            _ => {
                let d = 3.25 * gs;
                draw_strokes(
                    rt,
                    br_base,
                    &[
                        (pt(c.x - d, c.y), pt(c.x + d, c.y)),
                        (pt(c.x, c.y - d), pt(c.x, c.y + d)),
                    ],
                    sw,
                    stroke,
                );
            }
        }
    }
}

fn executar_acao(p: Pedido, k: i32) {
    unsafe {
        if k < 0 || k > 2 || !p.can[k as usize] {
            return;
        }
        if p.acao_msg != 0 && !p.acao_alvo.0.is_null() && IsWindow(p.acao_alvo).as_bool() {
            let _ = PostMessageW(p.acao_alvo, p.acao_msg, WPARAM(k as usize), LPARAM(0));
            return;
        }
        if !IsWindow(p.owner).as_bool() {
            return;
        }
        match k {
            0 => {
                let _ = PostMessageW(p.owner, WM_SYSCOMMAND, WPARAM(SC_CLOSE as usize), LPARAM(0));
            }
            1 => {
                let _ = ShowWindow(p.owner, SW_MINIMIZE);
            }
            2 => {
                if !crate::ampliacao::alternar_cantos(p.owner, false) {
                    let _ = ShowWindow(p.owner, if IsZoomed(p.owner).as_bool() { SW_RESTORE } else { SW_MAXIMIZE });
                }
            }
            _ => {}
        }
    }
}

fn cursor_inside_any(st: &State) -> bool {
    let Some(p) = st.pedido else { return false };
    let mut c = POINT::default();
    if unsafe { GetCursorPos(&mut c) }.is_err() {
        return false;
    }
    let in_rect_pad = |r: RECT, pad: i32| {
        c.x >= r.left - pad && c.x < r.right + pad && c.y >= r.top - pad && c.y < r.bottom + pad
    };
    if in_rect_pad(p.anchor_rect, 2) {
        return true;
    }
    if let Some(g) = st.last_geo {
        let sc = scale_of(p.owner);
        let pr = RECT {
            left: g.wnd.left + (g.pill.left * sc).floor() as i32,
            top: g.wnd.top + (g.pill.top * sc).floor() as i32,
            right: g.wnd.left + (g.pill.right * sc).ceil() as i32,
            bottom: g.wnd.top + (g.pill.bottom * sc).ceil() as i32,
        };
        if in_rect_pad(pr, 4) {
            return true;
        }
    }
    false
}

unsafe extern "system" fn wnd_proc(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    std::panic::catch_unwind(|| {
        match m {
            WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
            WM_TIMER if wp.0 == TIMER_ANIM => {
                TL.with(|cell| {
                    let mut st = cell.borrow_mut();
                    let now = GetTickCount();
                    let dt = now.wrapping_sub(st.last_tick).max(1);
                    st.last_tick = now;
                    st.t = step_anim(st.t, st.target, dt);
                    if st.target <= 0.0 && st.t <= 0.001 {
                        hide_now(&mut st);
                        return;
                    }
                    render(&mut st);
                    if (st.t - st.target).abs() < 0.001 {
                        st.t = st.target;
                        let _ = KillTimer(h, TIMER_ANIM);
                    }
                });
                return LRESULT(0);
            }
            WM_TIMER if wp.0 == TIMER_WATCH => {
                TL.with(|cell| {
                    let mut st = cell.borrow_mut();
                    let Some(p) = st.pedido else {
                        hide_now(&mut st);
                        return;
                    };
                    if !IsWindow(p.owner).as_bool() || !IsWindowVisible(p.owner).as_bool() || IsIconic(p.owner).as_bool() {
                        hide_now(&mut st);
                        return;
                    }
                    let mut wr = RECT::default();
                    if GetWindowRect(p.owner, &mut wr).is_err() || wr != st.owner_rect {
                        hide_now(&mut st);
                        return;
                    }
                    if st.press_k < 0 && !cursor_inside_any(&st) && st.target > 0.0 {
                        clear_verde(&mut st);
                        st.hover_k = -1;
                        st.target = 0.0;
                        st.last_tick = GetTickCount();
                        let _ = SetTimer(h, TIMER_ANIM, 16, None);
                    }
                });
                return LRESULT(0);
            }
            WM_TIMER if wp.0 == TIMER_VERDE => {
                TL.with(|cell| {
                    let mut st = cell.borrow_mut();
                    clear_verde(&mut st);
                    let Some(p) = st.pedido else { return };
                    if st.hover_k == 2 && p.can[2] && GetAsyncKeyState(VK_LBUTTON.0 as i32) >= 0 {
                        if let Ok(sh) = FindWindowW(w!("ShellMensagens"), None) {
                            let mut c = POINT::default();
                            let _ = GetCursorPos(&mut c);
                            let msg = RegisterWindowMessageW(w!("ShellMenuVerde"));
                            let _ = PostMessageW(sh, msg, WPARAM(p.owner.0 as usize), makelparam(c.x, c.y + 18));
                        }
                    }
                });
                return LRESULT(0);
            }
            WM_MOUSEMOVE => {
                let mut tme = TRACKMOUSEEVENT {
                    cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: h,
                    dwHoverTime: 0,
                };
                let _ = TrackMouseEvent(&mut tme);
                TL.with(|cell| {
                    let mut st = cell.borrow_mut();
                    let (Some(p), Some(g)) = (st.pedido, st.last_geo) else { return };
                    let sc = scale_of(p.owner);
                    let x = (lp.0 & 0xFFFF) as i16 as f32 / sc;
                    let y = ((lp.0 >> 16) & 0xFFFF) as i16 as f32 / sc;
                    let hk = hit_test_geo(&g, x, y);
                    if hk != st.hover_k {
                        st.hover_k = hk;
                        render(&mut st);
                        if hk == 2 && p.can[2] {
                            st.verde_timer = true;
                            let _ = SetTimer(h, TIMER_VERDE, 650, None);
                        } else {
                            clear_verde(&mut st);
                        }
                    }
                });
                return LRESULT(0);
            }
            WM_MOUSELEAVE_ => {
                TL.with(|cell| {
                    let mut st = cell.borrow_mut();
                    clear_verde(&mut st);
                    if st.hover_k != -1 {
                        st.hover_k = -1;
                        if st.visible {
                            render(&mut st);
                        }
                    }
                    if st.press_k < 0 && !cursor_inside_any(&st) && st.target > 0.0 {
                        st.target = 0.0;
                        st.last_tick = GetTickCount();
                        let _ = SetTimer(h, TIMER_ANIM, 16, None);
                    }
                });
                return LRESULT(0);
            }
            WM_LBUTTONDOWN => {
                TL.with(|cell| {
                    let mut st = cell.borrow_mut();
                    clear_verde(&mut st);
                    let (Some(p), Some(g)) = (st.pedido, st.last_geo) else { return };
                    let sc = scale_of(p.owner);
                    let x = (lp.0 & 0xFFFF) as i16 as f32 / sc;
                    let y = ((lp.0 >> 16) & 0xFFFF) as i16 as f32 / sc;
                    let hk = hit_test_geo(&g, x, y);
                    if hk >= 0 && p.can[hk as usize] {
                        st.press_k = hk;
                        st.hover_k = hk;
                        SetCapture(h);
                        render(&mut st);
                    }
                });
                return LRESULT(0);
            }
            WM_LBUTTONUP => {
                let _ = ReleaseCapture();
                let mut acao: Option<(Pedido, i32)> = None;
                TL.with(|cell| {
                    let mut st = cell.borrow_mut();
                    let pk = st.press_k;
                    st.press_k = -1;
                    if let (Some(p), Some(g)) = (st.pedido, st.last_geo) {
                        let sc = scale_of(p.owner);
                        let x = (lp.0 & 0xFFFF) as i16 as f32 / sc;
                        let y = ((lp.0 >> 16) & 0xFFFF) as i16 as f32 / sc;
                        let hk = hit_test_geo(&g, x, y);
                        if pk >= 0 && hk == pk {
                            acao = Some((p, pk));
                            hide_now(&mut st);
                        } else if st.visible {
                            render(&mut st);
                        }
                    }
                });
                if let Some((p, k)) = acao {
                    executar_acao(p, k);
                }
                return LRESULT(0);
            }
            _ => {}
        }
        DefWindowProcW(h, m, wp, lp)
    })
    .unwrap_or_else(|_| unsafe { DefWindowProcW(h, m, wp, lp) })
}

pub fn mostrar(p: Pedido) {
    if p.owner.0.is_null() || semaforo::system1() {
        return;
    }
    TL.with(|cell| {
        let mut st = cell.borrow_mut();
        // Avoid popping open while the user is dragging something across the titlebar.
        if !st.visible && unsafe { GetAsyncKeyState(VK_LBUTTON.0 as i32) } < 0 {
            return;
        }
        if !ensure_window(&mut st, p.owner, p.mod_inst) {
            return;
        }
        let mut wr = RECT::default();
        let _ = unsafe { GetWindowRect(p.owner, &mut wr) };
        st.owner_rect = wr;
        st.pedido = Some(p);
        st.target = 1.0;
        st.last_tick = unsafe { GetTickCount() };
        render(&mut st);
        unsafe {
            let _ = SetTimer(st.hwnd, TIMER_ANIM, 16, None);
            let _ = SetTimer(st.hwnd, TIMER_WATCH, 30, None);
        }
    });
}

pub fn esconder(owner: HWND) {
    TL.with(|cell| {
        let mut st = cell.borrow_mut();
        if st.owner == owner && (st.visible || st.target > 0.0) {
            clear_verde(&mut st);
            st.hover_k = -1;
            st.target = 0.0;
            st.last_tick = unsafe { GetTickCount() };
            if !st.hwnd.0.is_null() {
                unsafe {
                    let _ = SetTimer(st.hwnd, TIMER_ANIM, 16, None);
                }
            }
        }
    });
}

/// Called on owner `WM_MOUSELEAVE`: collapses only if the cursor also left the floating pill itself.
pub fn sair_origem(owner: HWND) {
    TL.with(|cell| {
        let mut st = cell.borrow_mut();
        if st.owner == owner && (st.visible || st.target > 0.0) && st.press_k < 0 && !cursor_inside_any(&st) {
            clear_verde(&mut st);
            st.hover_k = -1;
            st.target = 0.0;
            st.last_tick = unsafe { GetTickCount() };
            if !st.hwnd.0.is_null() {
                unsafe {
                    let _ = SetTimer(st.hwnd, TIMER_ANIM, 16, None);
                }
            }
        }
    });
}

pub fn destruir(owner: HWND) {
    TL.with(|cell| {
        let mut st = cell.borrow_mut();
        if st.owner == owner || owner.0.is_null() {
            destroy_wnd(&mut st);
        }
    });
}

/// Convenience helper for WacOS own apps: pass client-DIP centers of any two opposite buttons (e.g. close & zoom/min).
pub fn acompanhar_app(
    owner: HWND,
    c0_dip: Ponto,
    c1_dip: Ponto,
    c2_dip: Ponto,
    can: [bool; 3],
    direita: bool,
    tahoe: bool,
    hover: bool,
) {
    if !hover || !semaforo::ampliar_hover() || semaforo::system1() {
        if !semaforo::ampliar_hover() || semaforo::system1() {
            esconder(owner);
        } else {
            sair_origem(owner);
        }
        return;
    }
    if owner.0.is_null() {
        return;
    }
    let sc = scale_of(owner);
    let to_scr = |c: Ponto| {
        let mut p = POINT {
            x: (c.x * sc).round() as i32,
            y: (c.y * sc).round() as i32,
        };
        unsafe {
            let _ = ClientToScreen(owner, &mut p);
        }
        p
    };
    let (p0, p1, p2) = (to_scr(c0_dip), to_scr(c1_dip), to_scr(c2_dip));
    let anchor_left = p0.x.min(p1.x).min(p2.x);
    let anchor_right = p0.x.max(p1.x).max(p2.x);
    let anchor_cy = (p0.y + p1.y + p2.y) / 3;
    let pad_x = (12.0 * sc).round() as i32;
    let pad_y = (12.0 * sc).round() as i32;
    let anchor_rect = RECT {
        left: anchor_left - pad_x,
        top: anchor_cy - pad_y,
        right: anchor_right + pad_x,
        bottom: anchor_cy + pad_y,
    };
    let base_pitch = ((anchor_right - anchor_left) as f32 / sc / 2.0).max(16.0);
    mostrar(Pedido {
        owner,
        acao_alvo: HWND::default(),
        acao_msg: 0,
        anchor_left,
        anchor_right,
        anchor_cy,
        anchor_rect,
        base_r: 7.0,
        base_pitch,
        can,
        direita,
        tahoe,
        mod_inst: HINSTANCE::default(),
    });
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn expanded_buttons_exceed_200_percent_without_overlap() {
        let r = target_raio(7.0);
        assert!(r * 2.0 >= 28.0, "expected >=200% diameter, got {}", r * 2.0);
        assert!(target_pitch(7.0) > r * 2.0 + 2.0);
    }

    #[test]
    fn button_order_mirrors_for_right_side() {
        assert_eq!(ordem_botoes(false), [0, 1, 2]);
        assert_eq!(ordem_botoes(true), [1, 2, 0]);
    }

    #[test]
    fn geometry_clamps_to_monitor_and_hits_buttons() {
        let mon = RECT { left: 0, top: 0, right: 1920, bottom: 1080 };
        let g_left = calcular_geometria(16, 62, 18, 7.0, 23.0, false, 1.0, mon, 1.0);
        let pill_l = g_left.wnd.left + g_left.pill.left as i32;
        assert!(pill_l >= mon.left);
        assert_eq!(hit_test_geo(&g_left, g_left.centers[0].x, g_left.centers[0].y), 0);
        assert_eq!(hit_test_geo(&g_left, g_left.centers[2].x, g_left.centers[2].y), 2);

        let g_right = calcular_geometria(1858, 1904, 18, 7.0, 23.0, true, 1.0, mon, 1.0);
        let pill_r = g_right.wnd.left + g_right.pill.right.ceil() as i32;
        assert!(pill_r <= mon.right);
        assert_eq!(hit_test_geo(&g_right, g_right.centers[0].x, g_right.centers[0].y), 1);
        assert_eq!(hit_test_geo(&g_right, g_right.centers[2].x, g_right.centers[2].y), 0);
    }
}
