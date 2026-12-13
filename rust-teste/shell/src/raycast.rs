//! Integração opcional (opt-in) com o Raycast para Windows no lugar do Launchpad e/ou do Spotlight.
//!
//! As chaves (`launchpad_raycast`, `spotlight_raycast`) ficam desligadas por padrão. Quando ligadas,
//! o Shell resolve o Raycast instalado (AppX / Microsoft Store, executável local ou `raycast://`,
//! ou o alvo personalizado em `raycast_caminho`) e o ativa em uma thread à parte sem travar a UI.
//! Se o Raycast não estiver instalado ou se todas as tentativas falharem, o Shell volta ao
//! Launchpad ou Spotlight nativo do WacOS.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;

use comum::raycast::{self, Resolved, Target};
use comum::windows::core::PCWSTR;
use comum::windows::Win32::Foundation::GetLastError;
use comum::windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_LOCAL_SERVER,
    COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE,
};
use comum::windows::Win32::System::SystemInformation::GetTickCount64;
use comum::windows::Win32::UI::Shell::{
    ApplicationActivationManager, IApplicationActivationManager, ShellExecuteExW, AO_NONE,
    SEE_MASK_FLAG_NO_UI, SEE_MASK_NOASYNC, SHELLEXECUTEINFOW,
};
use comum::windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, ASFW_ANY, SW_SHOWNORMAL,
};
use comum::{pc, wz};

use crate::{log, shell};

const CACHE_TTL_MS: u64 = 15_000;
const NEGATIVE_CACHE_TTL_MS: u64 = 3_000;
const DEBOUNCE_MS: u64 = 150;

struct Cache {
    geracao: u64,
    at_ms: u64,
    candidates: Vec<Resolved>,
}

static CACHE: Mutex<Option<Cache>> = Mutex::new(None);
static LAST_LAUNCH_MS: AtomicU64 = AtomicU64::new(0);

pub fn launchpad_ativo() -> bool {
    !shell::foto() && shell::setting(raycast::KEY_LAUNCHPAD, "0") == "1"
}

pub fn spotlight_ativo() -> bool {
    !shell::foto() && shell::setting(raycast::KEY_SPOTLIGHT, "0") == "1"
}

pub fn invalidar_cache() {
    if let Ok(mut g) = CACHE.lock() {
        *g = None;
    }
}

fn candidates_now() -> Vec<Resolved> {
    let geracao = shell::geracao();
    let now = unsafe { GetTickCount64() };
    if let Ok(g) = CACHE.lock() {
        if let Some(c) = g.as_ref() {
            let ttl = if c.candidates.is_empty() {
                NEGATIVE_CACHE_TTL_MS
            } else {
                CACHE_TTL_MS
            };
            if c.geracao == geracao && now.saturating_sub(c.at_ms) < ttl {
                if c.candidates
                    .first()
                    .is_none_or(|first| raycast::target_still_available(&first.target))
                {
                    return c.candidates.clone();
                }
            }
        }
    }
    let custom = shell::setting(raycast::KEY_CAMINHO, "");
    let candidates = raycast::resolve_candidates(&custom);
    if let Ok(mut g) = CACHE.lock() {
        *g = Some(Cache {
            geracao,
            at_ms: now,
            candidates: candidates.clone(),
        });
    }
    candidates
}

fn shell_execute_open(file: &str, dir: &str) -> Result<(), u32> {
    let fw = wz(file);
    let dw = wz(dir);
    let vw = wz("open");
    let mut se = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
        lpVerb: pc(&vw),
        lpFile: pc(&fw),
        lpParameters: PCWSTR::null(),
        lpDirectory: if dir.is_empty() {
            PCWSTR::null()
        } else {
            pc(&dw)
        },
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    unsafe {
        if ShellExecuteExW(&mut se).is_ok() {
            Ok(())
        } else {
            Err(GetLastError().0)
        }
    }
}

fn activate_appx(aumid: &str) -> Result<u32, u32> {
    unsafe {
        let am: IApplicationActivationManager =
            CoCreateInstance(&ApplicationActivationManager, None, CLSCTX_LOCAL_SERVER)
                .map_err(|e| e.code().0 as u32)?;
        let iw = wz(aumid);
        am.ActivateApplication(pc(&iw), PCWSTR::null(), AO_NONE)
            .map_err(|e| e.code().0 as u32)
    }
}

fn try_activate_target(origem: &str, target: &Target) -> bool {
    match target {
        Target::AppX(aumid) => match activate_appx(aumid) {
            Ok(pid) => {
                log!("raycast: aberto para {origem} via AppX ({aumid}, pid {pid})");
                true
            }
            Err(hr) => {
                log!("raycast: ativador AppX falhou para {aumid} (0x{hr:08X})");
                if let Some(pkg_exe) = raycast::package_exe_for_aumid(aumid) {
                    let s = pkg_exe.to_string_lossy().into_owned();
                    let dir = pkg_exe
                        .parent()
                        .map(|d| d.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    if shell_execute_open(&s, &dir).is_ok() {
                        log!("raycast: aberto para {origem} via executável do pacote ({s})");
                        return true;
                    }
                }
                false
            }
        },
        Target::Executable(path) => {
            if !raycast::file_exists(path) {
                log!("raycast: executável ausente: {}", path.display());
                return false;
            }
            let s = path.to_string_lossy().into_owned();
            let is_alias = s.to_ascii_lowercase().contains("\\microsoft\\windowsapps\\");
            let dir = if is_alias {
                String::new()
            } else {
                path.parent()
                    .map(|d| d.to_string_lossy().into_owned())
                    .unwrap_or_default()
            };
            match shell_execute_open(&s, &dir) {
                Ok(()) => {
                    log!("raycast: aberto para {origem} via executável ({s})");
                    true
                }
                Err(err) => {
                    log!("raycast: não abriu executável {s} (erro {err})");
                    false
                }
            }
        }
        Target::Protocol(uri) => {
            if !raycast::target_still_available(target) {
                log!("raycast: protocolo não registrado: {uri}");
                return false;
            }
            match shell_execute_open(uri, "") {
                Ok(()) => {
                    log!("raycast: aberto para {origem} via protocolo ({uri})");
                    true
                }
                Err(err) => {
                    log!("raycast: não abriu protocolo {uri} (erro {err})");
                    false
                }
            }
        }
    }
}

fn abrir_com_fallback(origem: &'static str, fallback: impl FnOnce() + Send + 'static) -> bool {
    let candidates = candidates_now();
    if candidates.is_empty() {
        log!("raycast: não encontrado para {origem}; usando o painel do WacOS");
        return false;
    }

    let now = unsafe { GetTickCount64() };
    let prev = LAST_LAUNCH_MS.load(Ordering::Relaxed);
    if prev != 0 && now.saturating_sub(prev) < DEBOUNCE_MS {
        return true;
    }
    LAST_LAUNCH_MS.store(now, Ordering::Relaxed);

    unsafe {
        let _ = AllowSetForegroundWindow(ASFW_ANY);
    }

    std::thread::spawn(move || {
        let ci = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) };
        let mut opened = false;
        for item in &candidates {
            if try_activate_target(origem, &item.target) {
                opened = true;
                break;
            }
        }
        if ci.is_ok() {
            unsafe { CoUninitialize() };
        }
        if !opened {
            invalidar_cache();
            log!("raycast: nenhuma tentativa abriu para {origem}; voltando ao painel do WacOS");
            shell::na_interface(Box::new(fallback));
        }
    });
    true
}

/// Se `launchpad_raycast=1`, tenta abrir o Raycast; devolve `false` se desligado ou não encontrado.
pub fn abrir_para_launchpad(fallback: impl FnOnce() + Send + 'static) -> bool {
    if !launchpad_ativo() {
        return false;
    }
    abrir_com_fallback("Launchpad", fallback)
}

/// Se `spotlight_raycast=1`, tenta abrir o Raycast; devolve `false` se desligado ou não encontrado.
pub fn abrir_para_spotlight(fallback: impl FnOnce() + Send + 'static) -> bool {
    if !spotlight_ativo() {
        return false;
    }
    abrir_com_fallback("Spotlight", fallback)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn raycast_replacements_are_off_by_default() {
        assert!(!launchpad_ativo());
        assert!(!spotlight_ativo());
        assert!(!abrir_para_launchpad(|| {}));
        assert!(!abrir_para_spotlight(|| {}));
    }
}
