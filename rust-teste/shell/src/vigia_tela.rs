//! Vigia de Tela (Screen Watch) para a Ilha Dinâmica: observa uma janela ou área da tela,
//! atualiza uma miniatura ao vivo e dispara aviso quando a condição escolhida ocorre:
//! - `Mudanca`: mudança visual sustentada por ~3 segundos;
//! - `Estabiliza`: após mudar, fica ~30 segundos estável;
//! - `Brilho`: luminância média cruza o limiar (clareia ou escurece);
//! - `Fechou`: a janela observada foi fechada.
//! Só existe worker enquanto um vigia estiver ativo.
#![allow(dead_code)]

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use comum::windows::Win32::Foundation::{HWND, RECT};
use comum::windows::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GdiFlush,
    GetDC, ReleaseDC, SelectObject, SetStretchBltMode, StretchBlt, BITMAPINFO, BITMAPINFOHEADER,
    DIB_RGB_COLORS, HALFTONE, SRCCOPY,
};
use comum::windows::Win32::UI::WindowsAndMessaging::{
    GetForegroundWindow, GetWindowRect, GetWindowTextW, IsIconic, IsWindow, IsWindowVisible,
};

use crate::shell;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Regra {
    #[default]
    Mudanca,
    Estabiliza,
    Brilho,
    Fechou,
}

impl Regra {
    pub fn proxima(self) -> Self {
        match self {
            Regra::Mudanca => Regra::Estabiliza,
            Regra::Estabiliza => Regra::Brilho,
            Regra::Brilho => Regra::Fechou,
            Regra::Fechou => Regra::Mudanca,
        }
    }
    pub fn rotulo(self) -> &'static str {
        match self {
            Regra::Mudanca => "Quando mudar",
            Regra::Estabiliza => "Quando estabilizar",
            Regra::Brilho => "Quando clarear/escurecer",
            Regra::Fechou => "Quando fechar",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Situacao {
    #[default]
    Inativo,
    Observando,
    Oculta,
    Disparado,
    Fechada,
}

#[derive(Clone)]
pub struct MiniaturaVigia {
    pub w: u32,
    pub h: u32,
    pub px: Arc<Vec<u8>>,
    pub geracao: u64,
}

#[derive(Clone, Default)]
pub struct EstadoVigia {
    pub situacao: Situacao,
    pub regra: Regra,
    pub titulo: String,
    pub resumo: String,
    pub delta_pct: f32,
    pub brilho_pct: f32,
    pub limiar_pct: f32,
    pub inicio_unix: i64,
    pub miniatura: Option<MiniaturaVigia>,
}

static ATIVO: AtomicBool = AtomicBool::new(false);
static SESSAO: AtomicU64 = AtomicU64::new(0);
static MINI_GEN: AtomicU64 = AtomicU64::new(0);
static ESTADO: Mutex<EstadoVigia> = Mutex::new(EstadoVigia {
    situacao: Situacao::Inativo,
    regra: Regra::Mudanca,
    titulo: String::new(),
    resumo: String::new(),
    delta_pct: 0.0,
    brilho_pct: 0.0,
    limiar_pct: 50.0,
    inicio_unix: 0,
    miniatura: None,
});
static AO_EVENTO: Mutex<Option<fn(bool)>> = Mutex::new(None);

/// `fn(disparou: bool)` — chamado ao atualizar miniatura/leitura (`false`) ou ao disparar o alerta (`true`).
pub fn registrar_aviso(f: fn(bool)) {
    if let Ok(mut g) = AO_EVENTO.lock() {
        *g = Some(f);
    }
}

fn notificar(disparou: bool) {
    let cb = AO_EVENTO.lock().ok().and_then(|g| *g);
    if let Some(f) = cb {
        f(disparou);
    }
}

pub fn estado() -> EstadoVigia {
    ESTADO.lock().map(|g| g.clone()).unwrap_or_default()
}

pub fn ativo() -> bool {
    ATIVO.load(Ordering::Relaxed)
}

pub fn alternar_regra() {
    if let Ok(mut g) = ESTADO.lock() {
        g.regra = g.regra.proxima();
    }
    notificar(false);
}

pub fn parar() {
    SESSAO.fetch_add(1, Ordering::SeqCst);
    ATIVO.store(false, Ordering::SeqCst);
    if let Ok(mut g) = ESTADO.lock() {
        g.situacao = Situacao::Inativo;
        g.miniatura = None;
        g.resumo.clear();
    }
    notificar(false);
}

fn titulo_janela(h: HWND) -> String {
    unsafe {
        let mut buf = [0u16; 256];
        let n = GetWindowTextW(h, &mut buf);
        if n > 0 {
            String::from_utf16_lossy(&buf[..n as usize])
        } else {
            shell::class_name(h)
        }
    }
}

/// Captura um retângulo de tela em BGRA reduzido a no máximo `max_w x max_h`.
unsafe fn capturar_ret(r: RECT, max_w: u32, max_h: u32) -> Option<(Vec<u8>, u32, u32)> {
    let sw = (r.right - r.left).max(0) as u32;
    let sh = (r.bottom - r.top).max(0) as u32;
    if sw < 8 || sh < 8 {
        return None;
    }
    let k = (max_w as f32 / sw as f32).min(max_h as f32 / sh as f32).min(1.0);
    let dw = ((sw as f32 * k).round() as u32).max(16);
    let dh = ((sh as f32 * k).round() as u32).max(16);

    let sdc = GetDC(None);
    if sdc.0.is_null() {
        return None;
    }
    let mdc = CreateCompatibleDC(sdc);
    let bi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: dw as i32,
            biHeight: -(dh as i32),
            biPlanes: 1,
            biBitCount: 32,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
    let out = if !mdc.0.is_null() {
        if let Ok(bm) = CreateDIBSection(sdc, &bi, DIB_RGB_COLORS, &mut bits, None, 0) {
            let old = SelectObject(mdc, bm);
            let res = if !old.0.is_null() {
                SetStretchBltMode(mdc, HALFTONE);
                let ok = if dw == sw && dh == sh {
                    BitBlt(mdc, 0, 0, dw as i32, dh as i32, sdc, r.left, r.top, SRCCOPY).is_ok()
                } else {
                    StretchBlt(mdc, 0, 0, dw as i32, dh as i32, sdc, r.left, r.top, sw as i32, sh as i32, SRCCOPY).as_bool()
                };
                let _ = GdiFlush();
                let px_out = if ok && !bits.is_null() {
                    let mut px = std::slice::from_raw_parts(bits as *const u8, (dw * dh * 4) as usize).to_vec();
                    for chunk in px.chunks_exact_mut(4) {
                        chunk[3] = 255;
                    }
                    Some((px, dw, dh))
                } else {
                    None
                };
                SelectObject(mdc, old);
                px_out
            } else {
                None
            };
            let _ = DeleteObject(bm);
            res
        } else {
            None
        }
    } else {
        None
    };
    if !mdc.0.is_null() {
        let _ = DeleteDC(mdc);
    }
    ReleaseDC(None, sdc);
    out
}

/// Calcula uma grade 16x16 de luminância (0..255) e o brilho médio (0..100%).
fn impressao_digital(px: &[u8], w: u32, h: u32) -> ([u8; 256], f32) {
    let mut grid = [0u8; 256];
    let mut soma = 0u64;
    for gy in 0..16u32 {
        let y = (gy * h / 16).min(h - 1);
        for gx in 0..16u32 {
            let x = (gx * w / 16).min(w - 1);
            let i = ((y * w + x) * 4) as usize;
            if i + 2 < px.len() {
                let lum = ((px[i] as u32 * 114 + px[i + 1] as u32 * 587 + px[i + 2] as u32 * 299) / 1000) as u8;
                grid[(gy * 16 + gx) as usize] = lum;
                soma += lum as u64;
            }
        }
    }
    let brilho = (soma as f32 / (256.0 * 255.0)) * 100.0;
    (grid, brilho)
}

fn diferenca_pct(a: &[u8; 256], b: &[u8; 256]) -> f32 {
    let sum: u32 = a.iter().zip(b.iter()).map(|(&x, &y)| x.abs_diff(y) as u32).sum();
    (sum as f32 / (256.0 * 255.0)) * 100.0
}

/// Inicia observação da janela informada (ou da janela em primeiro plano se nula).
pub fn iniciar_janela(alvo_opcional: Option<HWND>) {
    let alvo = alvo_opcional.filter(|h| !h.0.is_null()).unwrap_or_else(|| unsafe { GetForegroundWindow() });
    if alvo.0.is_null() {
        return;
    }
    let titulo = {
        let t = titulo_janela(alvo);
        if t.is_empty() { "Janela".into() } else { t }
    };
    let alvo_raw = alvo.0 as isize;
    let sessao = SESSAO.fetch_add(1, Ordering::SeqCst) + 1;
    ATIVO.store(true, Ordering::SeqCst);
    let agora = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    if let Ok(mut g) = ESTADO.lock() {
        g.situacao = Situacao::Observando;
        g.titulo = titulo;
        g.resumo = "Observando…".into();
        g.delta_pct = 0.0;
        g.inicio_unix = agora;
        g.miniatura = None;
    }
    notificar(false);

    std::thread::spawn(move || {
        let hwnd = HWND(alvo_raw as *mut _);
        let mut base: Option<[u8; 256]> = None;
        let mut ultimo: Option<[u8; 256]> = None;
        let mut brilho_base: Option<f32> = None;
        let mut mudou_desde: Option<Instant> = None;
        let mut ja_mudou = false;
        let mut quieto_desde: Option<Instant> = None;

        while ATIVO.load(Ordering::Relaxed) && SESSAO.load(Ordering::SeqCst) == sessao {
            let regra = ESTADO.lock().map(|g| g.regra).unwrap_or(Regra::Mudanca);
            let viva = unsafe { IsWindow(hwnd).as_bool() };
            if !viva {
                if SESSAO.load(Ordering::SeqCst) == sessao {
                    ATIVO.store(false, Ordering::SeqCst);
                    if let Ok(mut g) = ESTADO.lock() {
                        g.situacao = Situacao::Fechada;
                        g.resumo = comum::tr("Janela fechada");
                    }
                    notificar(true);
                }
                return;
            }
            let visivel = unsafe { IsWindowVisible(hwnd).as_bool() && !IsIconic(hwnd).as_bool() };
            let mut r = RECT::default();
            let ok_r = visivel && unsafe { GetWindowRect(hwnd, &mut r).is_ok() };
            if !ok_r {
                if SESSAO.load(Ordering::SeqCst) == sessao {
                    if let Ok(mut g) = ESTADO.lock() {
                        g.situacao = Situacao::Oculta;
                        g.resumo = comum::tr("Janela oculta");
                    }
                    notificar(false);
                }
                std::thread::sleep(Duration::from_millis(1200));
                continue;
            }

            if let Some((px, w, h)) = unsafe { capturar_ret(r, 320, 180) } {
                let (fp, brilho) = impressao_digital(&px, w, h);
                let b = *base.get_or_insert(fp);
                let bb = *brilho_base.get_or_insert(brilho);
                let d_base = diferenca_pct(&b, &fp);
                let d_prev = ultimo.as_ref().map(|u| diferenca_pct(u, &fp)).unwrap_or(0.0);
                ultimo = Some(fp);

                let agora_inst = Instant::now();
                let mut disparou = false;
                let mut resumo = format!("Δ {:.1}% · {:.0}%", d_base, brilho);

                match regra {
                    Regra::Mudanca => {
                        if d_base >= 2.5 {
                            let ini = *mudou_desde.get_or_insert(agora_inst);
                            let s = agora_inst.saturating_duration_since(ini).as_secs();
                            resumo = format!("{} Δ {:.1}% ({s}s/3s)", comum::tr("Mudança"), d_base);
                            if s >= 3 {
                                disparou = true;
                                resumo = format!("{} (Δ {:.1}%)", comum::tr("Alteração detectada"), d_base);
                            }
                        } else {
                            mudou_desde = None;
                        }
                    }
                    Regra::Estabiliza => {
                        if d_prev >= 1.5 {
                            ja_mudou = true;
                            quieto_desde = None;
                            resumo = format!("{} (Δ {:.1}%)", comum::tr("Em movimento"), d_prev);
                        } else if ja_mudou {
                            let ini = *quieto_desde.get_or_insert(agora_inst);
                            let s = agora_inst.saturating_duration_since(ini).as_secs();
                            resumo = format!("{} ({s}s/30s)", comum::tr("Estabilizando"));
                            if s >= 30 {
                                disparou = true;
                                resumo = comum::tr("Tela estabilizou");
                            }
                        }
                    }
                    Regra::Brilho => {
                        let diff = (brilho - bb).abs();
                        resumo = format!("{} {:.0}% (base {:.0}%)", comum::tr("Brilho"), brilho, bb);
                        if diff >= 12.0 {
                            disparou = true;
                            resumo = format!("{} {:.0}%", comum::tr("Brilho mudou para"), brilho);
                        }
                    }
                    Regra::Fechou => {
                        resumo = comum::tr("Aguardando fechar…");
                    }
                }

                let gen = MINI_GEN.fetch_add(1, Ordering::Relaxed) + 1;
                if let Ok(mut g) = ESTADO.lock() {
                    if SESSAO.load(Ordering::SeqCst) == sessao {
                        g.situacao = if disparou { Situacao::Disparado } else { Situacao::Observando };
                        g.delta_pct = d_base;
                        g.brilho_pct = brilho;
                        g.resumo = resumo;
                        g.miniatura = Some(MiniaturaVigia { w, h, px: Arc::new(px), geracao: gen });
                    }
                }
                if disparou {
                    if SESSAO.load(Ordering::SeqCst) == sessao {
                        ATIVO.store(false, Ordering::SeqCst);
                        notificar(true);
                    }
                    return;
                }
                if SESSAO.load(Ordering::SeqCst) == sessao {
                    notificar(false);
                }
            }
            std::thread::sleep(Duration::from_millis(1200));
        }
    });
}
