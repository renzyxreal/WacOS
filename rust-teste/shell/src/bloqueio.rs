//! Bloquear é sempre o bloqueio do Windows (lock). O resto do arquivo é só a PRÉVIA do visual (--previa-bloqueio e o modo
//! foto): ela não confere senha nenhuma e não mexe na sessão.
#![allow(dead_code)]

use std::sync::atomic::{AtomicI32, Ordering};

use comum::windows::core::*;
use comum::windows::Win32::Foundation::*;
use comum::windows::Win32::Graphics::Direct2D::Common::*;
use comum::windows::Win32::Graphics::Direct2D::*;
use comum::windows::Win32::Graphics::DirectWrite::*;
use comum::windows::Win32::Graphics::Dxgi::Common::*;
use comum::windows::Win32::Graphics::Gdi::*;
use comum::windows::Win32::NetworkManagement::NetManagement::*;
use comum::windows::Win32::Security::Authorization::ConvertSidToStringSidW;
use comum::windows::Win32::Security::*;
use comum::windows::Win32::System::Power::*;
use comum::windows::Win32::System::Registry::*;
use comum::windows::Win32::System::RemoteDesktop::*;
use comum::windows::Win32::System::Shutdown::*;
use comum::windows::Win32::System::SystemInformation::GetLocalTime;
use comum::windows::Win32::System::Threading::*;
use comum::windows::Win32::System::WindowsProgramming::GetUserNameW;
use comum::windows::Win32::UI::Input::KeyboardAndMouse::*;
use comum::windows::Win32::UI::WindowsAndMessaging::*;
use comum::*;

use crate::{anim, apps, liquid, log, shell, ui};

const WM_BQ_FRAME: u32 = WM_APP + 50;
const IN_MS: f64 = 520.0;
const OUT_MS: f64 = 480.0;
const SHAKE_MS: f64 = 520.0;
const HIDDEN: i32 = 0;
const LOCKING: i32 = 1;
const LOCKED: i32 = 2;
const UNLOCKING: i32 = 3;
const FIELD_W: f32 = 120.0;
const FIELD_H: f32 = 20.5;
const AVATAR: f32 = 53.0;

static PHASE: AtomicI32 = AtomicI32::new(HIDDEN);

#[derive(Default)]
struct Mon {
    h: HWND,
    s: ui::GpuSurface,
    r: RECT,
    primary: bool,
    /// papel de parede no tamanho do monitor (px)
    bg: Option<ID2D1Bitmap1>,
    /// desfocado e clareado: tinta do relógio (só o principal)
    vib: Option<ID2D1Bitmap1>,
}
#[derive(Default)]
struct S {
    hi: HINSTANCE,
    mons: Vec<Mon>,
    phase_at: f64,
    display: String,
    avatar_path: String,
    avatar_img: Option<ui::Img>,
    avatar: Option<ID2D1Bitmap>,
    /// quantas teclas foram digitadas na prévia (só as bolinhas; o texto não é guardado)
    typed: usize,
    menu_open: bool,
    preview: bool,
    menu_hover: i32,
    shake_at: f64,
    caret_at: f64,
    msg: String,
    power_rc: RectF,
    menu_rc: RectF,
}
static SS: Global<Option<S>> = Global::new(None);
fn s() -> &'static mut S {
    SS.get().get_or_insert_with(|| S { menu_hover: -1, shake_at: -1e9, power_rc: rf(0.0, 0.0, 0.0, 0.0), menu_rc: rf(0.0, 0.0, 0.0, 0.0), ..Default::default() })
}
fn phase() -> i32 {
    PHASE.load(Ordering::SeqCst)
}
/// O Windows recusa o LockWorkStation com a política DisableLockWorkstation ligada (versões antigas do WacOS a ligavam).
pub fn policy_blocks_lock() -> bool {
    [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE].into_iter().any(|root| unsafe {
        let mut v = 0u32;
        let mut cb = 4u32;
        RegGetValueW(root, w!("Software\\Microsoft\\Windows\\CurrentVersion\\Policies\\System"), w!("DisableLockWorkstation"), RRF_RT_REG_DWORD, None, Some(&mut v as *mut _ as *mut _), Some(&mut cb)).is_ok() && v != 0
    })
}
/// Bloqueio real pelo Windows; se ele recusar, desconecta a sessão (tela de login). false = nada travou.
fn lock_windows() -> bool {
    unsafe {
        let Err(e) = LockWorkStation() else { return true };
        log!("bloqueio: LockWorkStation falhou ({e}); política DisableLockWorkstation: {}", policy_blocks_lock());
        let Err(e) = WTSDisconnectSession(WTS_CURRENT_SERVER_HANDLE, WTS_CURRENT_SESSION, false) else { return true };
        log!("bloqueio: WTSDisconnectSession também falhou ({e}): a tela NÃO foi bloqueada");
    }
    std::thread::spawn(|| unsafe {
        let text = wz(&comum::idioma::tr_pick("O Windows não deixou bloquear a tela. Este computador continua desbloqueado.", "Windows did not allow the screen to be locked. This computer is still unlocked."));
        let title = wz(&comum::idioma::tr_pick("A tela não foi bloqueada", "The screen was not locked"));
        MessageBoxW(None, pc(&text), pc(&title), MB_OK | MB_ICONWARNING | MB_TOPMOST | MB_SETFOREGROUND);
    });
    false
}
/// Ao abrir o Shell: apaga o resumo da antiga senha própria da tela (nada mais o usa) e registra se a política que
/// impede o bloqueio está ligada.
pub fn startup_check() {
    if let Ok(appdata) = std::env::var("APPDATA") {
        if std::fs::remove_file(format!("{appdata}\\Shell\\bloqueio-senha.txt")).is_ok() {
            log!("bloqueio: senha antiga da tela apagada (não é mais usada)");
        }
    }
    if policy_blocks_lock() {
        log!("bloqueio: ATENÇÃO, a política DisableLockWorkstation está ligada: o Windows recusa bloquear a tela");
    }
}
/// quem é o usuário: nome de exibição e foto da conta (para a prévia)
fn load_user() {
    let st = s();
    unsafe {
        let mut u = [0u16; 256];
        let mut n = u.len() as u32;
        let _ = GetUserNameW(PWSTR(u.as_mut_ptr()), &mut n);
        st.display = from_w(&u);
        let mut p2: *mut u8 = std::ptr::null_mut();
        if NetUserGetInfo(None, PCWSTR(u.as_ptr()), 2, &mut p2) == NERR_Success && !p2.is_null() {
            let ui2 = &*(p2 as *const USER_INFO_2);
            if !ui2.usri2_full_name.is_null() {
                let f = ui2.usri2_full_name.to_string().unwrap_or_default();
                if !f.is_empty() {
                    st.display = f;
                }
            }
            NetApiBufferFree(Some(p2 as *const _));
        }
        // a foto da conta (AccountPicture, pelo SID)
        let mut tok = HANDLE::default();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut tok).is_ok() {
            let mut buf = [0u64; 32]; // alinhado para o TOKEN_USER
            let mut got = 0u32;
            if GetTokenInformation(tok, TokenUser, Some(buf.as_mut_ptr() as *mut _), std::mem::size_of_val(&buf) as u32, &mut got).is_ok() {
                let mut sid = PWSTR::null();
                if ConvertSidToStringSidW((*(buf.as_ptr() as *const TOKEN_USER)).User.Sid, &mut sid).is_ok() {
                    let key = format!("SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\AccountPicture\\Users\\{}", sid.to_string().unwrap_or_default());
                    let _ = LocalFree(HLOCAL(sid.0 as *mut _));
                    for v in ["Image448", "Image424", "Image240", "Image192"] {
                        let mut p = [0u16; 260];
                        let mut cb = (p.len() * 2) as u32;
                        if RegGetValueW(HKEY_LOCAL_MACHINE, pc(&wz(&key)), pc(&wz(v)), RRF_RT_REG_SZ, None, Some(p.as_mut_ptr() as *mut _), Some(&mut cb)).is_ok() {
                            let path = from_w(&p);
                            if std::path::Path::new(&path).exists() {
                                st.avatar_path = path;
                                break;
                            }
                        }
                    }
                }
            }
            let _ = CloseHandle(tok);
        }
    }
    st.avatar_img = if st.avatar_path.is_empty() { None } else { ui::load_png(&st.avatar_path) };
    st.avatar = None;
}
// ---- texto
fn lay(t: &str, fam: &str, size: f32, wt: DWRITE_FONT_WEIGHT, box_w: f32, wrap: bool) -> Option<IDWriteTextLayout> {
    lay_stretch(t, fam, size, wt, DWRITE_FONT_STRETCH_NORMAL, box_w, wrap)
}
fn lay_stretch(t: &str, fam: &str, size: f32, wt: DWRITE_FONT_WEIGHT, stretch: DWRITE_FONT_STRETCH, box_w: f32, wrap: bool) -> Option<IDWriteTextLayout> {
    let tf = unsafe {
        let (wf, wl) = (wz(fam), wz("pt-br"));
        ui::dw().CreateTextFormat(pc(&wf), None, wt, DWRITE_FONT_STYLE_NORMAL, stretch, size, pc(&wl)).ok()
    }.or_else(|| cjk::format(ui::dw(), fam, wt, DWRITE_FONT_STYLE_NORMAL, size, "pt-br"))
     .or_else(|| cjk::format(ui::dw(), &ui::family(), wt, DWRITE_FONT_STYLE_NORMAL, size, "pt-br"))?;
    unsafe {
        let _ = comum::cjk::alinhar(&tf, DWRITE_TEXT_ALIGNMENT_CENTER);
        let _ = comum::cjk::quebrar(&tf, if wrap { DWRITE_WORD_WRAPPING_WRAP } else { DWRITE_WORD_WRAPPING_NO_WRAP });
        ui::dw().CreateTextLayout(&w(t), &tf, box_w, 2000.0).ok()
    }
}
fn width_of(l: &IDWriteTextLayout) -> f32 {
    let mut m = DWRITE_TEXT_METRICS::default();
    unsafe {
        let _ = l.GetMetrics(&mut m);
    }
    m.width
}
/// desenha centrado em cx com a primeira linha de base em `base`
unsafe fn draw_at(dc: &ID2D1DeviceContext, l: &IDWriteTextLayout, cx: f32, base: f32, br: &ID2D1Brush) {
    let mut lm = [DWRITE_LINE_METRICS::default(); 4];
    let mut n = 0u32;
    let _ = l.GetLineMetrics(Some(&mut lm), &mut n);
    let b = if n > 0 { lm[0].baseline } else { 0.0 };
    dc.DrawTextLayout(pt(cx - l.GetMaxWidth() / 2.0, base - b), l, br, D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT);
}
fn tahoe_lock() -> bool {
    liquid::on() || shell::setting("liquid_glass", "0") == "1"
}
fn date_text() -> String {
    let st = unsafe { GetLocalTime() };
    if tahoe_lock() || serif_style() {
        // macOS 26: data abreviada ("Thu Jun 19" / "qua. 11 de nov.")
        return comum::idioma::cap(&comum::idioma::date(&st, comum::idioma::D_WEEKDAY_SHORT));
    }
    comum::idioma::date(&st, comum::idioma::D_WEEKDAY_LONG) // "sexta-feira, 20 de novembro"
}
fn time_text() -> String {
    shell::hora(unsafe { &GetLocalTime() }, false, false) // 12 ou 24 horas (issue #43); sem AM/PM, como no Mac
}
/// fonte de entrada, como o Mac mostra no canto
fn input_name() -> String {
    unsafe {
        let k = GetKeyboardLayout(GetWindowThreadProcessId(GetForegroundWindow(), None));
        match (k.0 as usize & 0xFFFF) as u16 & 0x3FF {
            0x16 => return tr("Brasileiro"),
            0x09 => return tr("EUA"),
            0x0A => return tr("Espanhol"),
            _ => {}
        }
        let mut n = [0u16; 16];
        let _ = comum::windows::Win32::Globalization::GetLocaleInfoW((k.0 as u32) & 0xFFFF, comum::windows::Win32::Globalization::LOCALE_SABBREVLANGNAME, Some(&mut n));
        from_w(&n)
    }
}
// ---- papel de parede nítido (ou desfocado) cobrindo o monitor; e a tinta da vibração
fn make_target(dc: &ID2D1DeviceContext, w_: i32, h: i32, k: f32) -> Option<ID2D1Bitmap1> {
    unsafe {
        let props = D2D1_BITMAP_PROPERTIES1 { pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED }, dpiX: 96.0 * k, dpiY: 96.0 * k, bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET, colorContext: std::mem::ManuallyDrop::new(None) };
        dc.CreateBitmap(D2D_SIZE_U { width: w_ as u32, height: h as u32 }, None, 0, &props).ok()
    }
}
fn set_f32(e: &ID2D1Effect, i: u32, v: f32) {
    unsafe {
        let _ = e.SetValue(i, D2D1_PROPERTY_TYPE_FLOAT, &v.to_le_bytes());
    }
}
fn set_u32(e: &ID2D1Effect, i: u32, t: D2D1_PROPERTY_TYPE, v: u32) {
    unsafe {
        let _ = e.SetValue(i, t, &v.to_le_bytes());
    }
}
unsafe fn paint_bg(dc: &ID2D1DeviceContext, target: &ID2D1Bitmap1, src: Option<&ID2D1Bitmap>, sw: u32, sh: u32, wpx: i32, hpx: i32, blur_px: f32, over: Cor) {
    let old = dc.GetTarget().ok();
    let (mut dx, mut dy) = (96.0f32, 96.0f32);
    dc.GetDpi(&mut dx, &mut dy);
    let mut otr = mat::ident();
    dc.GetTransform(&mut otr);
    let foto = ui::em_foto(); // na foto o contexto já está desenhando (um BeginDraw só)
    dc.SetTarget(target);
    dc.SetDpi(96.0, 96.0);
    dc.SetTransform(&mat::ident());
    if !foto {
        dc.BeginDraw();
    }
    dc.Clear(Some(&col(0.10, 0.12, 0.45, 1.0))); // sem papel de parede: o azul do Sequoia
    if let Some(src) = src {
        let sc_ = (wpx as f32 / sw as f32).max(hpx as f32 / sh as f32);
        dc.SetTransform(&mat::mul(&mat::scale(sc_, sc_, 0.0, 0.0), &mat::trans((wpx as f32 - sw as f32 * sc_) / 2.0, (hpx as f32 - sh as f32 * sc_) / 2.0)));
        if blur_px > 0.0 {
            if let Ok(blur) = dc.CreateEffect(&CLSID_D2D1GaussianBlur) {
                blur.SetInput(0, src, true);
                set_f32(&blur, 0, blur_px / sc_); // STANDARD_DEVIATION
                set_u32(&blur, 2, D2D1_PROPERTY_TYPE_ENUM, 1); // BORDER_MODE: HARD
                if let Ok(img) = blur.GetOutput() {
                    dc.DrawImage(&img, None, None, D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, D2D1_COMPOSITE_MODE_SOURCE_OVER);
                }
            }
        } else {
            dc.DrawBitmap(src, Some(&rf(0.0, 0.0, sw as f32, sh as f32)), 1.0, D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, None, None);
        }
        dc.SetTransform(&mat::ident());
    }
    if over.a > 0.0 {
        if let Ok(br) = dc.CreateSolidColorBrush(&over, None) {
            dc.FillRectangle(&rf(0.0, 0.0, wpx as f32, hpx as f32), &br);
        }
    }
    if !foto {
        let _ = dc.EndDraw(None, None);
    }
    dc.SetTarget(old.as_ref());
    dc.SetDpi(dx, dy);
    dc.SetTransform(&otr);
}
fn build_bitmaps(dc: &ID2D1DeviceContext, m: &mut Mon, k: f32) {
    let (w_, h) = (m.r.right - m.r.left, m.r.bottom - m.r.top);
    let mut path = [0u16; 260];
    unsafe {
        let _ = SystemParametersInfoW(SPI_GETDESKWALLPAPER, path.len() as u32, Some(path.as_mut_ptr() as *mut _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0));
    }
    let mut path = from_w(&path);
    // fundo escolhido no Ajustes do Sistema > Tela Bloqueada
    let own = shell::setting("bloqueio_fundo", "");
    if !own.is_empty() && std::path::Path::new(&own).exists() {
        path = own;
    }
    let img = if path.is_empty() { None } else { ui::load_photo(&path, 4096) };
    let rt: ID2D1RenderTarget = dc.cast().unwrap();
    let src = img.as_ref().and_then(|i| ui::bitmap(&rt, i.w, i.h, &i.px));
    let (sw, sh) = img.as_ref().map(|i| (i.w, i.h)).unwrap_or((1, 1));
    let blur = shell::setting("bloqueio_desfoque", "0") == "1";
    unsafe {
        m.bg = make_target(dc, w_, h, k);
        if let Some(bg) = &m.bg {
            paint_bg(dc, bg, src.as_ref(), sw, sh, w_, h, if blur { 40.0 * k } else { 0.0 }, col(0.0, 0.0, 0.0, if blur { 0.18 } else { 0.04 }));
        }
        if m.primary {
            m.vib = make_target(dc, w_, h, k);
            if let Some(v) = &m.vib {
                paint_bg(dc, v, src.as_ref(), sw, sh, w_, h, 28.0 * k, col(1.0, 1.0, 1.0, 0.66));
            }
        }
    }
}
fn free_mon(m: &mut Mon) {
    ui::gpu_free(&mut m.s);
    if !m.h.0.is_null() {
        unsafe {
            let _ = DestroyWindow(m.h);
        }
    }
    *m = Mon::default();
}
fn clamp01(v: f32) -> f32 {
    v.clamp(0.0, 1.0)
}
unsafe fn glyph(dc: &ID2D1DeviceContext, br: &ID2D1SolidColorBrush, g: u16, size: f32, c: Ponto) {
    // o SF Symbol do macOS quando a SF Pro está no PC (a tela de bloqueio do Mac usa os símbolos)
    if comum::simbolo::segoe(&dc.cast().unwrap(), g, (c.x, c.y), size, &br.cast().unwrap()) {
        return;
    }
    if let Some(l) = lay(&String::from_utf16_lossy(&[g]), &ui::icon_family(), size, DWRITE_FONT_WEIGHT_NORMAL, 60.0, false) {
        let mut tm = DWRITE_TEXT_METRICS::default();
        let _ = l.GetMetrics(&mut tm);
        dc.DrawTextLayout(pt(c.x - 30.0, c.y - tm.height / 2.0), &l, br, D2D1_DRAW_TEXT_OPTIONS_NONE);
    }
}
/// Tahoe: o relógio de vidro: algarismos finos, translúcidos (o papel de parede aparece através deles, clareado), com um
/// fio de luz na borda de cada algarismo e uma sombra suave embaixo
unsafe fn glass_text(dc: &ID2D1DeviceContext, l: &IDWriteTextLayout, cx: f32, base: f32, vib: Option<&ID2D1BitmapBrush1>, a: f32) {
    glass_text_ex(dc, l, cx, base, vib, a, false);
}
unsafe fn glass_text_ex(dc: &ID2D1DeviceContext, l: &IDWriteTextLayout, cx: f32, base: f32, vib: Option<&ID2D1BitmapBrush1>, a: f32, outline_only: bool) {
    let Ok(white) = dc.CreateSolidColorBrush(&col(1.0, 1.0, 1.0, 1.0), None) else { return };
    let mut tr_ = mat::ident();
    dc.GetTransform(&mut tr_);
    // máscara: o texto em branco, nas coordenadas da tela (já com a transformação da animação)
    let mask = dc.CreateCommandList().ok();
    if let Some(mk) = &mask {
        let old = dc.GetTarget().ok();
        dc.SetTarget(mk);
        draw_at(dc, l, cx, base, &white.cast().unwrap());
        dc.SetTarget(old.as_ref());
        let _ = mk.Close();
    }
    dc.SetTransform(&mat::ident());
    if let Some(mk) = &mask {
        if let Ok(shadow) = dc.CreateEffect(&CLSID_D2D1Shadow) {
            // sombra suave embaixo (o vidro "flutua" sobre o papel de parede)
            shadow.SetInput(0, mk, true);
            set_f32(&shadow, 0, 7.0);
            let c4 = [0f32, 0.0, 0.0, 0.16 * a];
            let bytes: Vec<u8> = c4.iter().flat_map(|f| f.to_le_bytes()).collect();
            let _ = shadow.SetValue(1, D2D1_PROPERTY_TYPE_VECTOR4, &bytes);
            if let Ok(img) = shadow.GetOutput() {
                dc.DrawImage(&img, Some(&pt(0.0, 3.0)), None, D2D1_INTERPOLATION_MODE_LINEAR, D2D1_COMPOSITE_MODE_SOURCE_OVER);
            }
        }
    }
    dc.SetTransform(&tr_);
    if !outline_only {
        // corpo: o papel de parede (desfocado e clareado) através do algarismo, mais um véu branco leve
        if let Some(v) = vib {
            v.SetOpacity(0.55 * a);
            draw_at(dc, l, cx, base, &v.cast().unwrap());
        }
        white.SetOpacity(if vib.is_some() { 0.30 } else { 0.62 } * a);
        draw_at(dc, l, cx, base, &white.cast().unwrap());
    }
    dc.SetTransform(&mat::ident());
    if let Some(mk) = &mask {
        // o fio de luz: a máscara menos ela mesma encolhida
        if let (Ok(erode), Ok(ring)) = (dc.CreateEffect(&CLSID_D2D1Morphology), dc.CreateEffect(&CLSID_D2D1Composite)) {
            erode.SetInput(0, mk, true);
            set_u32(&erode, 0, D2D1_PROPERTY_TYPE_ENUM, 0); // ERODE
            set_u32(&erode, 1, D2D1_PROPERTY_TYPE_UINT32, 3);
            set_u32(&erode, 2, D2D1_PROPERTY_TYPE_UINT32, 3);
            ring.SetInput(0, mk, true);
            if let Ok(eo) = erode.GetOutput() {
                ring.SetInput(1, &eo, true);
            }
            set_u32(&ring, 0, D2D1_PROPERTY_TYPE_ENUM, D2D1_COMPOSITE_MODE_DESTINATION_OUT.0 as u32);
            let ring_op = if outline_only { 0.90 * a } else { 0.72 * a };
            let lp = D2D1_LAYER_PARAMETERS1 { contentBounds: rf(-1e7, -1e7, 1e7, 1e7), geometricMask: std::mem::ManuallyDrop::new(None), maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, maskTransform: mat::ident(), opacity: ring_op, opacityBrush: std::mem::ManuallyDrop::new(None), layerOptions: D2D1_LAYER_OPTIONS1_NONE };
            dc.PushLayer(&lp, None);
            if let Ok(img) = ring.GetOutput() {
                dc.DrawImage(&img, None, None, D2D1_INTERPOLATION_MODE_LINEAR, D2D1_COMPOSITE_MODE_SOURCE_OVER);
            }
            dc.PopLayer();
        }
    }
    dc.SetTransform(&tr_);
}
/// estilo "serifa" (padrão): o do macOS 26 com o relógio em serifa (New York; sem ela, Georgia), data em serifa, a
/// foto pequena sem o nome, o campo mais largo com o "?" ao lado e a dica embaixo. bloqueio_estilo=classico volta ao
/// desenho anterior
fn serif_style() -> bool {
    shell::setting("bloqueio_estilo", "serifa") != "classico"
}
fn clock_preset() -> String {
    shell::setting("bloqueio_estilo_relogio", "serif")
}
fn clamp_clock_weight(raw: &str) -> i32 {
    raw.trim().parse::<i32>().unwrap_or(700).clamp(100, 900)
}
fn clamp_clock_scale(raw: &str) -> f32 {
    raw.trim().parse::<f32>().unwrap_or(100.0).clamp(70.0, 140.0) / 100.0
}
fn clock_weight() -> DWRITE_FONT_WEIGHT {
    DWRITE_FONT_WEIGHT(clamp_clock_weight(&shell::setting("bloqueio_peso", "700")))
}
fn clock_scale() -> f32 {
    clamp_clock_scale(&shell::setting("bloqueio_tam", "100"))
}
fn show_clock() -> bool {
    shell::setting("bloqueio_relogio", "1") != "0"
}
fn glass_clock() -> bool {
    shell::setting("bloqueio_vidro", "glass") != "solid"
}
fn show_user_name() -> bool {
    shell::setting("bloqueio_nome", "0") == "1"
}
fn resolve_clock_family(preset: &str, own: &str) -> String {
    if !own.is_empty() && comum::app2d::has_font(own) {
        return own.to_string();
    }
    let pick = |primary: &str, fallback: &str| -> String {
        if comum::app2d::has_font(primary) { primary.into() } else { fallback.into() }
    };
    match preset {
        "rounded" => pick("SF Pro Rounded", "SF Pro Display"),
        "sans" => pick("SF Pro Display", "Segoe UI"),
        "condensed" => pick("Stencil", "Bahnschrift"),
        "slab" => pick("Rockwell", "Cambria"),
        "outline" => pick("SF Pro Display", "Segoe UI"),
        _ => pick("New York", "Georgia"),
    }
}
fn net_icon() -> u16 {
    use comum::windows::Win32::NetworkManagement::IpHelper::*;
    unsafe {
        let mut sz = 16 * 1024u32;
        let mut buf = vec![0u8; sz as usize];
        let mut rc = GetAdaptersInfo(Some(buf.as_mut_ptr() as *mut IP_ADAPTER_INFO), &mut sz);
        if rc == ERROR_BUFFER_OVERFLOW.0 {
            buf.resize(sz as usize, 0);
            rc = GetAdaptersInfo(Some(buf.as_mut_ptr() as *mut IP_ADAPTER_INFO), &mut sz);
        }
        if rc == 0 {
            let mut a = buf.as_ptr() as *const IP_ADAPTER_INFO;
            while !a.is_null() {
                let ad = &*a;
                let gw = std::ffi::CStr::from_ptr(ad.GatewayList.IpAddress.String.as_ptr() as *const i8).to_string_lossy();
                if ad.Type == MIB_IF_TYPE_ETHERNET && !gw.is_empty() && gw != "0.0.0.0" {
                    return 0xE839;
                }
                a = ad.Next;
            }
        }
    }
    0xE701
}
fn serif_family() -> String {
    resolve_clock_family(&clock_preset(), &shell::setting("bloqueio_fonte", ""))
}
fn field_w() -> f32 {
    if serif_style() {
        150.0
    } else {
        FIELD_W
    }
}
fn field_h() -> f32 {
    if serif_style() {
        22.0
    } else {
        FIELD_H
    }
}
fn avatar_d() -> f32 {
    if serif_style() {
        46.0
    } else {
        AVATAR
    }
}
/// geometria do bloco de baixo (DIPs): (cx, centro da foto, linha de base do nome, topo do campo)
fn geo(w_: f32, h: f32) -> (f32, f32, f32, f32) {
    if serif_style() {
        if show_user_name() {
            return (w_ / 2.0, h - 158.0, h - 118.0, h - 99.0);
        }
        return (w_ / 2.0, h - 139.0, h - 139.0, h - 99.0);
    }
    (w_ / 2.0, h - 164.0, h - 115.0, h - 100.5)
}
/// a linha da bateria embaixo do relógio ("⚡ 1h 2m" carregando, "1h 2m" na bateria); vazia sem bateria
fn battery_line() -> String {
    let mut ps = SYSTEM_POWER_STATUS::default();
    if unsafe { GetSystemPowerStatus(&mut ps) }.is_err() || ps.BatteryFlag == 128 || ps.BatteryFlag == 255 || ps.BatteryLifePercent > 100 {
        return String::new();
    }
    let charging = ps.ACLineStatus == 1;
    let secs = if charging { u32::MAX } else { ps.BatteryLifeTime };
    let txt = if secs != u32::MAX {
        let m = secs / 60;
        if m >= 60 {
            comum::tempodetela::horas_min(m / 60, m % 60)
        } else {
            comum::tempodetela::minutos(m)
        }
    } else {
        format!("{}%", ps.BatteryLifePercent)
    };
    if charging {
        format!("\u{26A1}\u{FE0E} {txt}")
    } else {
        txt
    }
}
unsafe fn draw(dc: &ID2D1DeviceContext, m: &Mon, ww: f32, hh: f32, now: f64) {
    let st = s();
    let ph = phase();
    let t = (now - st.phase_at) as f32;
    // fundo: entra suave; sai suave revelando a mesa (o mesmo papel de parede)
    let (mut bg_a, mut top_a, mut top_dy, mut top_sc, mut bot_a, mut bot_dy) = (1.0f32, 1.0f32, 0.0f32, 1.0f32, 1.0f32, 0.0f32);
    if ph == LOCKING {
        bg_a = anim::ease(clamp01(t / 300.0));
        let k = anim::spring(t / 1000.0, 0.5, 0.92);
        top_a = anim::ease(clamp01((t - 60.0) / 380.0));
        top_sc = 1.06 - 0.06 * k;
        top_dy = -10.0 * (1.0 - k);
        bot_a = anim::ease(clamp01((t - 160.0) / 320.0));
        bot_dy = 14.0 * (1.0 - anim::ease(clamp01((t - 160.0) / 360.0)));
    } else if ph == UNLOCKING {
        bot_a = 1.0 - anim::ease(clamp01(t / 180.0));
        top_a = 1.0 - anim::ease_in_out(clamp01((t - 40.0) / 300.0));
        top_dy = -46.0 * anim::ease_in_out(clamp01(t / 380.0));
        bg_a = 1.0 - anim::ease_in_out(clamp01((t - 120.0) / (OUT_MS as f32 - 120.0)));
    }
    let mut base = mat::ident();
    dc.GetTransform(&mut base);
    if let Some(bg) = &m.bg {
        dc.DrawBitmap(bg, Some(&rf(0.0, 0.0, ww, hh)), bg_a, D2D1_INTERPOLATION_MODE_LINEAR, None, None);
    }
    if !m.primary {
        return;
    }
    let Ok(br) = dc.CreateSolidColorBrush(&col(1.0, 1.0, 1.0, 1.0), None) else { return };
    let vib: Option<ID2D1BitmapBrush1> = m.vib.as_ref().and_then(|v| dc.CreateBitmapBrush(v, None, None).ok());
    // data e relógio, com a tinta do papel de parede
    let mm = mat::mul(&mat::scale(top_sc, top_sc, ww / 2.0, 200.0), &mat::trans(0.0, top_dy));
    dc.SetTransform(&mat::mul(&mm, &base));
    let ink: ID2D1Brush = match &vib {
        Some(v) => {
            // a tinta acompanha a tela, não o texto: a transformação inversa
            let mut inv = mm;
            let det = inv.M11 * inv.M22 - inv.M12 * inv.M21;
            if det != 0.0 {
                let (a, b, c, d, e, f) = (mm.M11, mm.M12, mm.M21, mm.M22, mm.M31, mm.M32);
                inv.M11 = d / det;
                inv.M12 = -b / det;
                inv.M21 = -c / det;
                inv.M22 = a / det;
                inv.M31 = (c * f - d * e) / det;
                inv.M32 = (b * e - a * f) / det;
            }
            v.SetTransform(&inv);
            v.cast().unwrap()
        }
        None => br.cast().unwrap(),
    };
    if serif_style() {
        // macOS 26 com relógio personalizável: cadeado no alto, data e hora com estilo/peso/tamanho e vidro ou sólido
        let preset = clock_preset();
        let fam = serif_family();
        let wt = clock_weight();
        let sc = clock_scale();
        br.SetColor(&col(1.0, 1.0, 1.0, 0.85 * top_a));
        dc.SetTransform(&base);
        glyph(dc, &br, 0xE72E, 12.0, pt(ww / 2.0, 14.0));
        dc.SetTransform(&mat::mul(&mm, &base));
        let paint_solid = |l: &IDWriteTextLayout, base_y: f32, body: f32, veil: f32| {
            if vib.is_some() {
                ink.SetOpacity(body * top_a);
                draw_at(dc, l, ww / 2.0, base_y, &ink);
                br.SetColor(&col(1.0, 1.0, 1.0, veil * top_a));
            } else {
                br.SetColor(&col(0.86, 0.91, 1.0, 0.82 * top_a));
            }
            draw_at(dc, l, ww / 2.0, base_y, &br.cast().unwrap());
        };
        if show_clock() {
            let base_clock = match preset.as_str() {
                "condensed" => 130.0,
                "serif" | "slab" => 122.0,
                _ => 124.0,
            };
            let clock_size = base_clock * sc;
            let date_base = 116.0;
            let clock_base = date_base + clock_size * 0.88;
            let bat_base = clock_base + 30.0;
            if let Some(l) = lay(&date_text(), "SF Pro Display", 24.0, DWRITE_FONT_WEIGHT_SEMI_BOLD, ww, false) {
                paint_solid(&l, date_base, 0.95, 0.16);
            }
            let stretch = if preset == "condensed" && fam != "Stencil" { DWRITE_FONT_STRETCH_CONDENSED } else { DWRITE_FONT_STRETCH_NORMAL };
            if let Some(l) = lay_stretch(&time_text(), &fam, clock_size, wt, stretch, ww, false) {
                if preset == "outline" {
                    glass_text_ex(dc, &l, ww / 2.0, clock_base, vib.as_ref(), top_a, true);
                } else if glass_clock() {
                    glass_text_ex(dc, &l, ww / 2.0, clock_base, vib.as_ref(), top_a, false);
                } else {
                    paint_solid(&l, clock_base, 0.95, 0.14);
                }
            }
            let bat = if shell::setting("bloqueio_bateria", "1") == "1" { battery_line() } else { String::new() };
            if !bat.is_empty() {
                if let Some(l) = lay(&bat, "SF Pro Text", 14.0, DWRITE_FONT_WEIGHT_SEMI_BOLD, ww, false) {
                    br.SetColor(&col(1.0, 1.0, 1.0, 0.88 * top_a));
                    draw_at(dc, &l, ww / 2.0, bat_base, &br.cast().unwrap());
                }
            }
        }
    } else if tahoe_lock() {
        // macOS 26: data menor e branca; relógio fino de vidro (medidas do vídeo, 1080p)
        br.SetColor(&col(1.0, 1.0, 1.0, 0.92 * top_a));
        if let Some(l) = lay(&date_text(), "SF Pro Display", 25.0, DWRITE_FONT_WEIGHT_SEMI_BOLD, ww, false) {
            draw_at(dc, &l, ww / 2.0, 122.0, &br.cast().unwrap());
        }
        if let Some(l) = lay(&time_text(), "SF Pro Display", 124.0, DWRITE_FONT_WEIGHT_NORMAL, ww, false) {
            glass_text(dc, &l, ww / 2.0, 238.0, vib.as_ref(), top_a);
        }
    } else {
        if let Some(l) = lay(&date_text(), "SF Pro Display", 28.0, DWRITE_FONT_WEIGHT_SEMI_BOLD, ww, false) {
            ink.SetOpacity(0.92 * top_a);
            if vib.is_none() {
                br.SetColor(&col(1.0, 1.0, 1.0, 0.75 * top_a));
            }
            draw_at(dc, &l, ww / 2.0, 125.0, &ink);
        }
        if let Some(l) = lay(&time_text(), "SF Pro Display", 133.0, DWRITE_FONT_WEIGHT_SEMI_BOLD, ww, false) {
            ink.SetOpacity(0.97 * top_a);
            if vib.is_none() {
                br.SetColor(&col(1.0, 1.0, 1.0, 0.80 * top_a));
            }
            draw_at(dc, &l, ww / 2.0, 248.0, &ink);
        }
    }
    dc.SetTransform(&base);
    br.SetOpacity(1.0);
    // canto de cima: fonte de entrada, rede (Ethernet ou Wi-Fi), bateria (se houver), energia
    {
        let (y, mut x) = (14.0, ww - 20.0);
        br.SetColor(&col(1.0, 1.0, 1.0, if st.menu_open { 1.0 } else { 0.92 } * top_a));
        glyph(dc, &br, 0xE7E8, 13.0, pt(x, y));
        st.power_rc = rf(x - 12.0, 0.0, x + 12.0, 26.0);
        x -= 28.0;
        let mut ps = SYSTEM_POWER_STATUS::default();
        if GetSystemPowerStatus(&mut ps).is_ok() && ps.BatteryFlag != 128 && ps.BatteryFlag != 255 && ps.BatteryLifePercent <= 100 {
            let b = rf(x - 10.0, y - 4.5, x + 8.0, y + 4.5);
            br.SetColor(&col(1.0, 1.0, 1.0, 0.55 * top_a));
            dc.DrawRoundedRectangle(&rr(b, 2.2, 2.2), &br, 1.0, None);
            dc.FillRectangle(&rf(b.right + 1.0, y - 1.6, b.right + 2.2, y + 1.6), &br);
            br.SetColor(&col(1.0, 1.0, 1.0, 0.95 * top_a));
            let f = ps.BatteryLifePercent as f32 / 100.0;
            dc.FillRoundedRectangle(&rr(rf(b.left + 1.5, b.top + 1.5, b.left + 1.5 + (b.right - b.left - 3.0) * f, b.bottom - 1.5), 1.0, 1.0), &br);
            x -= 30.0;
        }
        br.SetColor(&col(1.0, 1.0, 1.0, 0.92 * top_a));
        glyph(dc, &br, net_icon(), 13.0, pt(x, y));
        x -= 26.0;
        glyph(dc, &br, 0xE765, 13.5, pt(x, y));
        if let Some(l) = lay(&input_name(), "SF Pro Text", 11.5, DWRITE_FONT_WEIGHT_SEMI_BOLD, 200.0, false) {
            draw_at(dc, &l, x - 14.0 - width_of(&l) / 2.0, y + 3.5, &br.cast().unwrap());
        }
    }
    // bloco de baixo: foto, nome, campo, dica
    let (cx, avatar_cy, name_base, field_top) = geo(ww, hh);
    dc.SetTransform(&mat::mul(&mat::trans(0.0, bot_dy), &base));
    let (serif, avd, fw, fh) = (serif_style(), avatar_d(), field_w(), field_h());
    let av = ell(pt(cx, avatar_cy), avd / 2.0, avd / 2.0);
    if st.avatar.is_none() {
        if let Some(i) = &st.avatar_img {
            st.avatar = ui::bitmap(&dc.cast().unwrap(), i.w, i.h, &i.px);
        }
    }
    if let (Some(a), Some(i)) = (&st.avatar, &st.avatar_img) {
        let props = D2D1_BITMAP_BRUSH_PROPERTIES1 { extendModeX: D2D1_EXTEND_MODE_CLAMP, extendModeY: D2D1_EXTEND_MODE_CLAMP, interpolationMode: D2D1_INTERPOLATION_MODE_LINEAR };
        if let Ok(ab) = dc.CreateBitmapBrush(a, Some(&props), None) {
            let sc_ = avd / i.w.min(i.h) as f32;
            ab.SetTransform(&mat::mul(&mat::scale(sc_, sc_, 0.0, 0.0), &mat::trans(cx - i.w as f32 * sc_ / 2.0, avatar_cy - i.h as f32 * sc_ / 2.0)));
            ab.SetOpacity(bot_a);
            dc.FillEllipse(&av, &ab);
        }
    } else {
        // sem foto: monograma no cinza do Mac
        br.SetColor(&col(0.56, 0.56, 0.60, bot_a));
        dc.FillEllipse(&av, &br);
        br.SetColor(&col(1.0, 1.0, 1.0, bot_a));
        let mut ini: String = st.display.chars().next().map(|c| c.to_uppercase().collect()).unwrap_or_else(|| "?".into());
        if let Some(sp) = st.display.rfind(' ') {
            if let Some(c) = st.display[sp + 1..].chars().next() {
                ini.extend(c.to_uppercase());
            }
        }
        if let Some(l) = lay(&ini, "SF Pro Rounded", 22.0 * avd / AVATAR, DWRITE_FONT_WEIGHT_MEDIUM, 100.0, false) {
            draw_at(dc, &l, cx, avatar_cy + 8.0 * avd / AVATAR, &br.cast().unwrap());
        }
    }
    br.SetColor(&col(1.0, 1.0, 1.0, bot_a));
    if !serif || show_user_name() {
        if let Some(l) = lay(&st.display, "SF Pro Text", 13.0, DWRITE_FONT_WEIGHT_BOLD, 400.0, false) {
            draw_at(dc, &l, cx, name_base, &br.cast().unwrap());
        }
    }
    // campo da senha (chacoalha quando erra)
    let stt = ((now - st.shake_at) / SHAKE_MS) as f32;
    let sx = if (0.0..1.0).contains(&stt) { 15.0 * (stt * 2.0 * std::f32::consts::PI * 3.5).sin() * (1.0 - stt).powf(1.6) } else { 0.0 };
    let f = rf(cx - fw / 2.0 + sx, field_top, cx + fw / 2.0 + sx, field_top + fh);
    // "Animações líquidas": o campo da senha é vidro do rust-glass sobre o papel de parede (com o chacoalhar)
    let rt_: ID2D1RenderTarget = dc.cast().unwrap();
    let liq = comum::liquido::ligado() && bot_a > 0.99 && comum::kit::vidro_liquido(&rt_, f, fh / 2.0, true, comum::liquido::Material::REGULAR, false);
    if !liq {
        br.SetColor(&col(1.0, 1.0, 1.0, 0.36 * bot_a));
        dc.FillRoundedRectangle(&rr(f, fh / 2.0, fh / 2.0), &br);
    }
    if serif {
        // o "?" num círculo ao lado do campo (dica da senha)
        let q = pt(f.right + 18.0, (f.top + f.bottom) / 2.0);
        br.SetColor(&col(1.0, 1.0, 1.0, 0.30 * bot_a));
        dc.FillEllipse(&ell(q, fh / 2.0, fh / 2.0), &br);
        br.SetColor(&col(1.0, 1.0, 1.0, 0.92 * bot_a));
        if let Some(l) = lay("?", "SF Pro Text", 13.0, DWRITE_FONT_WEIGHT_BOLD, 30.0, false) {
            draw_at(dc, &l, q.x, q.y + 4.6, &br.cast().unwrap());
        }
    }
    let cy = (f.top + f.bottom) / 2.0;
    let caret_on = ((now - st.caret_at) % 1060.0) < 530.0;
    if st.typed > 0 {
        // bolinhas
        br.SetColor(&col(1.0, 1.0, 1.0, 0.95 * bot_a));
        let mut x = f.left + 11.0;
        for _ in 0..st.typed {
            if x >= f.right - 26.0 {
                break;
            }
            dc.FillEllipse(&ell(pt(x, cy), 2.6, 2.6), &br);
            x += 7.2;
        }
        if caret_on {
            dc.FillRectangle(&rf(x - 1.5, cy - 6.0, x - 0.5, cy + 6.0), &br);
        }
    } else if let Some(l) = lay(&tr("Digite a Senha"), "SF Pro Text", 11.0, DWRITE_FONT_WEIGHT_SEMI_BOLD, 300.0, false) {
        br.SetColor(&col(1.0, 1.0, 1.0, 0.55 * bot_a));
        draw_at(dc, &l, f.left + 10.0 + width_of(&l) / 2.0, cy + 4.0, &br.cast().unwrap());
        if caret_on {
            br.SetColor(&col(1.0, 1.0, 1.0, 0.9 * bot_a));
            dc.FillRectangle(&rf(f.left + 9.0, cy - 6.0, f.left + 10.0, cy + 6.0), &br);
        }
    }
    if GetKeyState(VK_CAPITAL.0 as i32) & 1 != 0 {
        // Caps Lock ligado, como no Mac
        br.SetColor(&col(1.0, 1.0, 1.0, 0.8 * bot_a));
        if let Some(l) = lay("⇪", "SF Pro Text", 11.0, DWRITE_FONT_WEIGHT_SEMI_BOLD, 30.0, false) {
            draw_at(dc, &l, f.right - if st.typed == 0 { 11.0 } else { 27.0 }, cy + 4.0, &br.cast().unwrap());
        }
    }
    let c = pt(f.right - 11.0, cy);
    if st.typed > 0 {
        // botão de entrar (seta no círculo)
        br.SetColor(&col(1.0, 1.0, 1.0, 0.38 * bot_a));
        dc.FillEllipse(&ell(c, 7.5, 7.5), &br);
        br.SetColor(&col(1.0, 1.0, 1.0, 0.95 * bot_a));
        draw_strokes(dc, &br, &[(pt(c.x - 3.5, c.y), pt(c.x + 3.5, c.y)), (pt(c.x + 0.5, c.y - 3.0), pt(c.x + 3.6, c.y)), (pt(c.x + 0.5, c.y + 3.0), pt(c.x + 3.6, c.y))], 1.4, None);
    }
    let mut hint = st.msg.clone();
    if hint.is_empty() && serif {
        // como o Mac, sempre embaixo do campo
        hint = tr_pick("Digite a Senha", "Enter Password");
    }
    if !hint.is_empty() {
        if let Some(l) = lay(&hint, "SF Pro Text", if serif { 11.0 } else { 10.0 }, DWRITE_FONT_WEIGHT_SEMI_BOLD, if serif { 260.0 } else { 190.0 }, true) {
            br.SetColor(&col(1.0, 1.0, 1.0, 0.80 * bot_a));
            draw_at(dc, &l, cx, f.bottom + if serif { 22.0 } else { 15.0 }, &br.cast().unwrap());
        }
    }
    if st.preview {
        if let Some(l) = lay(&tr_pick("Prévia da tela de bloqueio · Esc para sair", "Lock screen preview · press Esc to exit"), "SF Pro Text", 11.0, DWRITE_FONT_WEIGHT_SEMI_BOLD, 400.0, false) {
            br.SetColor(&col(1.0, 1.0, 1.0, 0.55 * bot_a));
            draw_at(dc, &l, cx, hh - bot_dy - 16.0, &br.cast().unwrap());
        }
    }
    dc.SetTransform(&base);
    // menu de energia
    if st.menu_open && ph == LOCKED {
        let items = [tr("Suspender"), tr("Reiniciar…"), tr("Desligar…")];
        let (mw, ih) = (150.0, 22.0);
        let (mx, my) = ((ww - mw - 6.0).min(st.power_rc.left), 26.0);
        st.menu_rc = rf(mx, my, mx + mw, my + 10.0 + ih * 3.0);
        br.SetColor(&col(0.14, 0.14, 0.18, 0.82));
        dc.FillRoundedRectangle(&rr(st.menu_rc, 8.0, 8.0), &br);
        br.SetColor(&col(1.0, 1.0, 1.0, 0.16));
        dc.DrawRoundedRectangle(&rr(rf(mx + 0.5, my + 0.5, mx + mw - 0.5, st.menu_rc.bottom - 0.5), 7.5, 7.5), &br, 1.0, None);
        for (i, it) in items.iter().enumerate() {
            let r = rf(mx + 5.0, my + 5.0 + i as f32 * ih, mx + mw - 5.0, my + 5.0 + (i + 1) as f32 * ih);
            if i as i32 == st.menu_hover {
                br.SetColor(&col(0.04, 0.47, 1.0, 1.0));
                dc.FillRoundedRectangle(&rr(r, 4.0, 4.0), &br);
            }
            br.SetColor(&col(1.0, 1.0, 1.0, 0.95));
            if let Some(l) = lay(it, "SF Pro Text", 13.0, DWRITE_FONT_WEIGHT_NORMAL, 300.0, false) {
                draw_at(dc, &l, r.left + 9.0 + width_of(&l) / 2.0, (r.top + r.bottom) / 2.0 + 4.5, &br.cast().unwrap());
            }
        }
    }
}
fn paint_all() {
    let now = anim::now();
    let st = s();
    for i in 0..st.mons.len() {
        let m = &mut st.mons[i];
        if m.h.0.is_null() {
            continue;
        }
        let k = ui::scale(m.h);
        let (w_, h) = (m.r.right - m.r.left, m.r.bottom - m.r.top);
        let Some(dc) = ui::gpu_begin(&mut m.s, w_, h, k) else { continue };
        unsafe { draw(&dc, &st.mons[i], w_ as f32 / k, h as f32 / k, now) };
        ui::gpu_end(&mut st.mons[i].s);
    }
}
fn primary_idx() -> Option<usize> {
    let st = s();
    st.mons.iter().position(|m| m.primary).or(if st.mons.is_empty() { None } else { Some(0) })
}
fn primary_h() -> HWND {
    primary_idx().map(|i| s().mons[i].h).unwrap_or_default()
}
/// a prévia fica por cima de tudo e com o teclado
fn assert_top() {
    unsafe {
        for m in &s().mons {
            if !m.h.0.is_null() {
                let _ = SetWindowPos(m.h, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER);
            }
        }
        let p = primary_h();
        if !p.0.is_null() {
            let _ = SetForegroundWindow(p);
            let _ = SetFocus(p);
        }
    }
}
/// fim da animação de desbloquear
fn finish() {
    let st = s();
    ui::frame_clock(primary_h(), WM_BQ_FRAME, false);
    for m in st.mons.iter_mut() {
        free_mon(m);
    }
    st.mons.clear();
    st.avatar = None;
    PHASE.store(HIDDEN, Ordering::SeqCst);
    log!("bloqueio: prévia fechada");
    if st.preview && !ui::em_foto() {
        unsafe { PostQuitMessage(0) }; // a prévia (--previa-bloqueio) termina aqui
    }
}
fn unlock(why: &str) {
    let st = s();
    if phase() != LOCKED && phase() != LOCKING {
        return;
    }
    log!("bloqueio: fechando a prévia ({why})");
    st.typed = 0;
    st.menu_open = false;
    st.msg.clear();
    PHASE.store(UNLOCKING, Ordering::SeqCst);
    st.phase_at = anim::now();
    ui::frame_clock(primary_h(), WM_BQ_FRAME, true);
}
const MSG_ESQUECEU: &str = "Senha incorreta. Esqueceu? Ctrl\u{2060}+\u{2060}Alt\u{2060}+\u{2060}Del → Bloquear usa o PIN do Windows.";
/// Repouso (menu da Apple, tela de bloqueio, Ilha). GitHub #23: "clico e não acontece nada". O SetSuspendState sem o
/// privilégio de desligar (SeShutdownPrivilege, ligado só no Desligar/Reiniciar) falha calado, e nos notebooks com
/// Modern Standby (sem o S3) ele não faz nada mesmo com o privilégio. Agora liga o privilégio, usa o S3 quando o PC tem,
/// e senão (ou se falhar) desliga a tela, que é como esses PCs entram em espera.
pub fn repousar() {
    unsafe {
        let mut tok = HANDLE::default();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY, &mut tok).is_ok() {
            let mut tp = TOKEN_PRIVILEGES { PrivilegeCount: 1, ..Default::default() };
            let _ = LookupPrivilegeValueW(None, SE_SHUTDOWN_NAME, &mut tp.Privileges[0].Luid);
            tp.Privileges[0].Attributes = SE_PRIVILEGE_ENABLED;
            let _ = AdjustTokenPrivileges(tok, false, Some(&tp), 0, None, None);
            let _ = CloseHandle(tok);
        }
        let mut cap = SYSTEM_POWER_CAPABILITIES::default();
        let tem = GetPwrCapabilities(&mut cap).as_bool();
        let (s3, aoac) = (tem && cap.SystemS3.as_bool(), tem && cap.AoAc.as_bool());
        if s3 && !aoac {
            log!("repouso: S3");
            if SetSuspendState(false, false, false).as_bool() {
                return;
            }
            log!("repouso: SetSuspendState falhou ({:?}); desligando a tela", GetLastError());
        } else {
            log!("repouso: sem S3 (Modern Standby {aoac}); desligando a tela");
        }
        let _ = PostMessageW(HWND_BROADCAST, WM_SYSCOMMAND, WPARAM(SC_MONITORPOWER as usize), LPARAM(2));
    }
}
fn menu_hit(x: f32, y: f32) -> i32 {
    let st = s();
    if !st.menu_open || x < st.menu_rc.left || x > st.menu_rc.right {
        return -1;
    }
    let i = ((y - st.menu_rc.top - 5.0) / 22.0) as i32;
    if y >= st.menu_rc.top + 5.0 && (0..3).contains(&i) {
        i
    } else {
        -1
    }
}
unsafe extern "system" fn proc_(h: HWND, m: u32, w_: WPARAM, l: LPARAM) -> LRESULT {
    let st = s();
    let me = st.mons.iter().position(|x| x.h == h);
    let primary = me.is_some_and(|i| st.mons[i].primary);
    match m {
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            BeginPaint(h, &mut ps);
            let _ = EndPaint(h, &ps);
            paint_all();
            LRESULT(0)
        }
        WM_BQ_FRAME => {
            ui::frame_ack(h, WM_BQ_FRAME);
            let t = anim::now() - st.phase_at;
            if phase() == UNLOCKING && t >= OUT_MS {
                finish();
                return LRESULT(0);
            }
            if phase() == LOCKING && t >= IN_MS + 200.0 {
                PHASE.store(LOCKED, Ordering::SeqCst);
                st.phase_at = anim::now();
                ui::frame_clock(primary_h(), WM_BQ_FRAME, false);
            }
            paint_all();
            LRESULT(0)
        }
        WM_TIMER => {
            if w_.0 == 2 && phase() == LOCKED {
                paint_all();
            }
            LRESULT(0)
        }
        WM_CLOSE | WM_SYSCHAR => LRESULT(0),
        WM_SYSCOMMAND if (w_.0 & 0xFFF0) as u32 == SC_CLOSE || (w_.0 & 0xFFF0) as u32 == SC_KEYMENU => LRESULT(0),
        WM_SETCURSOR => {
            SetCursor(LoadCursorW(None, IDC_ARROW).unwrap_or_default());
            LRESULT(1)
        }
        WM_MOUSEACTIVATE => LRESULT(MA_ACTIVATE as isize),
        WM_MOUSEMOVE => {
            if primary && st.menu_open {
                let k = ui::scale(h);
                let hv = menu_hit(get_x_lparam(l) as f32 / k, get_y_lparam(l) as f32 / k);
                if hv != st.menu_hover {
                    st.menu_hover = hv;
                    paint_all();
                }
            }
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            if !primary {
                let p = primary_h();
                if !p.0.is_null() {
                    let _ = SetForegroundWindow(p);
                }
                return LRESULT(0);
            }
            let k = ui::scale(h);
            let (x, y) = (get_x_lparam(l) as f32 / k, get_y_lparam(l) as f32 / k);
            if st.menu_open {
                st.menu_open = false; // prévia: o menu não suspende nem desliga nada
                paint_all();
                return LRESULT(0);
            }
            if x >= st.power_rc.left && x <= st.power_rc.right && y <= st.power_rc.bottom {
                st.menu_open = true;
                st.menu_hover = -1;
                paint_all();
                return LRESULT(0);
            }
            LRESULT(0)
        }
        WM_KEYDOWN | WM_SYSKEYDOWN => {
            if phase() != LOCKED && phase() != LOCKING {
                return LRESULT(0);
            }
            let vk = VIRTUAL_KEY(w_.0 as u16);
            if st.menu_open && vk == VK_ESCAPE {
                st.menu_open = false;
                paint_all();
                return LRESULT(0);
            }
            if vk == VK_ESCAPE {
                unlock("prévia");
                return LRESULT(0);
            }
            if vk == VK_CAPITAL {
                paint_all();
            }
            LRESULT(0)
        }
        WM_CHAR => {
            if phase() != LOCKED && phase() != LOCKING {
                return LRESULT(0);
            }
            let c = w_.0 as u16;
            if c == 8 {
                st.typed = st.typed.saturating_sub(1);
            } else if c >= 32 && st.typed < 256 {
                st.typed += 1;
            } else {
                return LRESULT(0);
            }
            st.msg.clear();
            st.caret_at = anim::now();
            paint_all();
            LRESULT(0)
        }
        _ => DefWindowProcW(h, m, w_, l),
    }
}
pub fn active() -> bool {
    let p = phase();
    p == LOCKING || p == LOCKED
}
/// registra a classe da janela da prévia
fn create(hi: HINSTANCE) {
    s().hi = hi;
    unsafe {
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(proc_), hInstance: hi, lpszClassName: w!("ShellBloqueio"), hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(), ..Default::default() });
    }
}
unsafe extern "system" fn mon_cb(hm: HMONITOR, _: HDC, _: *mut RECT, _: LPARAM) -> BOOL {
    let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
    let _ = GetMonitorInfoW(hm, &mut mi);
    s().mons.push(Mon { r: mi.rcMonitor, primary: mi.dwFlags & MONITORINFOF_PRIMARY != 0, ..Default::default() });
    TRUE
}
/// Bloquear: o Windows (false = nada travou). Só no processo da prévia abre o desenho do WacOS.
pub fn lock() -> bool {
    if !s().preview {
        return lock_windows();
    }
    shell::load_settings();
    let st = s();
    if st.hi.is_invalid() {
        return false;
    }
    if active() {
        return true;
    }
    if phase() == UNLOCKING {
        finish();
    }
    load_user();
    st.typed = 0;
    st.menu_open = false;
    st.msg.clear();
    st.shake_at = -1e9;
    st.mons.clear();
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(mon_cb), LPARAM(0));
    }
    let Some(dc) = ui::gpu() else {
        log!("bloqueio: prévia sem GPU");
        return false;
    };
    for m in st.mons.iter_mut() {
        unsafe {
            m.h = CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOREDIRECTIONBITMAP, w!("ShellBloqueio"), w!("Tela de Bloqueio"), WS_POPUP, m.r.left, m.r.top, m.r.right - m.r.left, m.r.bottom - m.r.top, None, None, st.hi, None).unwrap_or_default();
        }
        if m.h.0.is_null() {
            continue;
        }
        apps::ours().push(m.h);
        m.s.hwnd = m.h;
        let k = ui::scale(m.h);
        build_bitmaps(&dc, m, k);
    }
    let p = primary_h();
    if p.0.is_null() {
        log!("bloqueio: erro criando a janela da prévia");
        for m in st.mons.iter_mut() {
            free_mon(m);
        }
        st.mons.clear();
        return false;
    }
    PHASE.store(LOCKING, Ordering::SeqCst);
    st.phase_at = anim::now();
    st.caret_at = st.phase_at;
    paint_all();
    unsafe {
        for m in &st.mons {
            if !m.h.0.is_null() {
                let _ = ShowWindow(m.h, if m.primary { SW_SHOW } else { SW_SHOWNOACTIVATE });
            }
        }
        assert_top();
        SetTimer(p, 2, 1000, None);
    }
    ui::frame_clock(p, WM_BQ_FRAME, true);
    log!("bloqueio: prévia aberta ({} monitor(es))", st.mons.len());
    true
}
/// --previa-bloqueio: a tela de bloqueio de verdade, ao vivo, sem bloquear nem sair da sessão. Não confere senha, não
/// mexe no Win+L, no Dock nem na barra, e o menu de energia não faz nada; Esc fecha (e fecha sozinha em 5 minutos)
pub fn previa(hi: HINSTANCE) -> i32 {
    let st = s();
    st.preview = true;
    create(hi);
    if !lock() {
        log!("bloqueio: a prévia não abriu");
        return 1;
    }
    unsafe {
        let t = SetTimer(None, 0, 5 * 60 * 1000, None);
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            if msg.hwnd.0.is_null() && msg.message == WM_TIMER && msg.wParam.0 == t {
                unlock("prévia: 5 minutos");
                continue;
            }
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        let _ = KillTimer(None, t);
    }
    0
}
/// modo foto: a tela de bloqueio no monitor principal (`modo`: "" vazio, "senha" com 8 bolinhas, "erro" chacoalhando)
pub fn foto(tela_w: f32, tela_h: f32, modo: &str) {
    let st = s();
    st.preview = true;
    load_user();
    let k = ui::foto_scale();
    let (w_, h) = ((tela_w * k) as i32, (tela_h * k) as i32);
    let Some(f) = ui::foto() else { return };
    let mut m = Mon { r: RECT { left: 0, top: 0, right: w_, bottom: h }, primary: true, ..Default::default() };
    // os bitmaps no mesmo dispositivo da foto
    build_bitmaps(&f.dc, &mut m, 1.0);
    PHASE.store(LOCKED, Ordering::SeqCst);
    let now = anim::now();
    st.phase_at = now - 2000.0;
    st.caret_at = now;
    if modo == "senha" {
        st.typed = 8;
    } else if modo == "erro" {
        st.shake_at = now - 120.0;
        st.msg = tr(MSG_ESQUECEU);
    }
    m.s.foto_pos = (0.0, 0.0);
    if let Some(dc) = ui::gpu_begin(&mut m.s, w_, h, k) {
        unsafe { draw(&dc, &m, tela_w, tela_h, now) };
        ui::gpu_end(&mut m.s);
    }
    st.typed = 0;
    PHASE.store(HIDDEN, Ordering::SeqCst);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clock_weight_and_scale_clamp() {
        assert_eq!(clamp_clock_weight(""), 700);
        assert_eq!(clamp_clock_weight("50"), 100);
        assert_eq!(clamp_clock_weight("950"), 900);
        assert_eq!(clamp_clock_weight("400"), 400);
        assert!((clamp_clock_scale("") - 1.0).abs() < 1e-4);
        assert!((clamp_clock_scale("40") - 0.7).abs() < 1e-4);
        assert!((clamp_clock_scale("180") - 1.4).abs() < 1e-4);
        assert!((clamp_clock_scale("115") - 1.15).abs() < 1e-4);
    }
}
