//! O que muda no Windows 10 (1903 a 22H2, build 18362 a 19045), num lugar só. No Windows 11 nada daqui muda o caminho de
//! sempre.
//! - `fundo_da_janela`: o HostBackdropBrush da Composição precisa ser liberado por janela. No 11 é o atributo 17 do DWM
//!   (DWMWA_USE_HOSTBACKDROPBRUSH, build 22000+); no 10 é o ACCENT_ENABLE_HOSTBACKDROP do SetWindowCompositionAttribute.
//!   Sem isso o vidro do Dock, da barra, da Central e dos menus fica sem o fundo desfocado
//! - `captura_sem_borda`: o GraphicsCaptureSession.IsBorderRequired só existe do build 20348 em diante; no 10 cada janela
//!   capturada ganha uma borda amarela que o programa não pode tirar
//! - `mesa_atual`: o Windows 10 guarda a Mesa atual por sessão (Explorer\SessionInfo\<n>\VirtualDesktops)
use std::ffi::c_void;

use windows::core::{s, w, HSTRING, PCWSTR};
use windows::Win32::Foundation::{BOOL, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWINDOWATTRIBUTE};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_BINARY};
use windows::Win32::System::RemoteDesktop::ProcessIdToSessionId;
use windows::Win32::System::Threading::GetCurrentProcessId;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::{IsIconic, IsZoomed, WM_ACTIVATE, WM_NCACTIVATE, WM_NCDESTROY, WM_NCPAINT, WM_WINDOWPOSCHANGED};

use crate::squircle::win11;

/// libera (ou solta) o HostBackdropBrush nesta janela
pub fn fundo_da_janela(h: HWND, ligado: bool) {
    unsafe {
        if win11() {
            let on = BOOL(ligado as i32);
            let _ = DwmSetWindowAttribute(h, DWMWINDOWATTRIBUTE(17), &on as *const _ as *const c_void, 4); // DWMWA_USE_HOSTBACKDROPBRUSH
            return;
        }
        #[repr(C)]
        struct AccentPolicy {
            state: i32,
            flags: i32,
            gradient: u32,
            anim: i32,
        }
        #[repr(C)]
        struct WcaData {
            attr: i32,
            data: *mut c_void,
            size: usize,
        }
        let Ok(u) = GetModuleHandleW(w!("user32.dll")) else { return };
        let Some(f) = GetProcAddress(u, s!("SetWindowCompositionAttribute")) else { return };
        let f: unsafe extern "system" fn(HWND, *mut WcaData) -> BOOL = std::mem::transmute(f);
        // 5 = ACCENT_ENABLE_HOSTBACKDROP (1809+), 0 = ACCENT_DISABLED; 19 = WCA_ACCENT_POLICY
        let mut ap = AccentPolicy { state: if ligado { 5 } else { 0 }, flags: 0, gradient: 0, anim: 0 };
        let mut d = WcaData { attr: 19, data: &mut ap as *mut _ as *mut c_void, size: std::mem::size_of::<AccentPolicy>() };
        let _ = f(h, &mut d);
    }
}

/// a captura contínua de janelas pode ficar sem a borda amarela neste Windows?
pub fn captura_sem_borda() -> bool {
    win11()
}

const MESAS: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\VirtualDesktops";

/// a chave (HKCU) em que este Windows grava a Mesa atual
pub fn chave_mesa_atual() -> String {
    if win11() {
        return MESAS.into();
    }
    let mut sessao = 0u32;
    unsafe {
        let _ = ProcessIdToSessionId(GetCurrentProcessId(), &mut sessao);
    }
    chave_da_sessao(sessao)
}
fn chave_da_sessao(sessao: u32) -> String {
    format!("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\SessionInfo\\{sessao}\\VirtualDesktops")
}
fn ler_mesa(chave: &str) -> Option<[u8; 16]> {
    let mut id = [0u8; 16];
    let mut n = 16u32;
    let k = HSTRING::from(chave);
    let ok = unsafe { RegGetValueW(HKEY_CURRENT_USER, PCWSTR(k.as_ptr()), w!("CurrentVirtualDesktop"), RRF_RT_REG_BINARY, None, Some(id.as_mut_ptr() as *mut _), Some(&mut n)).is_ok() };
    (ok && n == 16 && id != [0; 16]).then_some(id)
}
/// o ID da Mesa (área de trabalho virtual) atual, como está no registro
pub fn mesa_atual() -> Option<[u8; 16]> {
    ler_mesa(&chave_mesa_atual()).or_else(|| if win11() { None } else { ler_mesa(MESAS) })
}

/// Windows 10: arredonda uma janela sem moldura do Windows (a que confiava no DWMWCP_ROUND do Windows 11) com o recorte
/// contínuo de `raio` pontos, refeito quando ela muda de tamanho, e põe a sombra do Mac, que o DWM tira de uma janela
/// recortada. Maximizada: cantos retos. No Windows 11 não faz nada. Chamar uma vez, na thread da janela.
pub fn arredondar(h: HWND, raio: f32) {
    if win11() || h.0.is_null() {
        return;
    }
    JANELAS.with(|m| {
        let mut sombra = crate::tahoe::Shadow::create(h);
        sombra.set_radius(raio);
        m.borrow_mut().insert(h.0 as isize, Redonda { raio, corte: (0, 0, 0), sombra });
    });
    unsafe {
        let _ = SetWindowSubclass(h, Some(redonda_proc), 0x5710, 0);
    }
    recorta(h);
}
struct Redonda {
    raio: f32,
    corte: (i32, i32, i32),
    sombra: crate::tahoe::Shadow,
}
thread_local! {
    static JANELAS: std::cell::RefCell<std::collections::HashMap<isize, Redonda>> = Default::default();
}
fn recorta(h: HWND) {
    // fora do mapa enquanto o SetWindowRgn roda: ele manda mensagens que voltam para cá
    let Some((raio, mut corte)) = JANELAS.with(|m| m.try_borrow().ok().and_then(|m| m.get(&(h.0 as isize)).map(|j| (j.raio, j.corte)))) else { return };
    let r = unsafe { if IsZoomed(h).as_bool() || IsIconic(h).as_bool() { 0 } else { (raio * GetDpiForWindow(h) as f32 / 96.0).round() as i32 } };
    let antes = corte;
    crate::squircle::recorte_win10(h, r, &mut corte);
    if corte != antes {
        JANELAS.with(|m| {
            if let Ok(mut m) = m.try_borrow_mut() {
                if let Some(j) = m.get_mut(&(h.0 as isize)) {
                    j.corte = corte;
                }
            }
        });
    }
}
fn sombra(h: HWND, ativa: Option<bool>) {
    let Some(mut j) = JANELAS.with(|m| m.try_borrow_mut().ok().and_then(|mut m| m.remove(&(h.0 as isize)))) else { return };
    if let Some(a) = ativa {
        j.sombra.set_active(a);
    }
    j.sombra.update();
    JANELAS.with(|m| {
        if let Ok(mut m) = m.try_borrow_mut() {
            m.insert(h.0 as isize, j);
        }
    });
}
unsafe extern "system" fn redonda_proc(h: HWND, m: u32, w: WPARAM, l: LPARAM, _: usize, _: usize) -> LRESULT {
    match m {
        // com o recorte não há o quadro do DWM e o tema desenharia a barra clássica por cima (como no Terminal)
        0x00AE | 0x00AF | WM_NCPAINT => return LRESULT(0),
        WM_NCACTIVATE => return DefSubclassProc(h, m, w, LPARAM(-1)),
        WM_WINDOWPOSCHANGED => {
            let r = DefSubclassProc(h, m, w, l);
            recorta(h);
            sombra(h, None);
            return r;
        }
        WM_ACTIVATE => {
            let r = DefSubclassProc(h, m, w, l);
            sombra(h, Some(w.0 & 0xFFFF != 0));
            return r;
        }
        WM_NCDESTROY => {
            let _ = RemoveWindowSubclass(h, Some(redonda_proc), 0x5710);
            let j = JANELAS.with(|m| m.try_borrow_mut().ok().and_then(|mut m| m.remove(&(h.0 as isize))));
            if let Some(j) = j {
                j.sombra.destruir();
            }
        }
        _ => {}
    }
    DefSubclassProc(h, m, w, l)
}
/// Windows 10: recorte de um menu ou painel de tamanho fixo (sem sombra própria); `raio` em px
pub fn recortar_fixo(h: HWND, raio: f32) {
    let mut nada = (0, 0, 0);
    crate::squircle::recorte_win10(h, raio.round() as i32, &mut nada);
}

#[cfg(test)]
mod tests {
    #[test]
    fn chave_por_sessao() {
        assert_eq!(super::chave_da_sessao(2), "Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\SessionInfo\\2\\VirtualDesktops");
    }
}
