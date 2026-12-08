//! O Não Perturbe do Windows (o Foco do WacOS). Antes o Foco gravava ToastEnabled=0, que é a chave geral "Permitir
//! notificações": não ligava o Não Perturbe, e os banners do WacOS nem olhavam para ela. Aqui é o perfil que a pessoa
//! escolheu no Windows (o mesmo do sino da Central de Notificações dele), por uma interface sem documentação do Windows 10
//! e 11. Se ela faltar, volta a chave antiga.
//! O perfil *ativo* não serve: as regras automáticas do Windows ("tela cheia") o ligam sozinhas com uma janela ampliada.
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::SeqCst};
use std::sync::{mpsc, Mutex, OnceLock};
use std::time::Duration;

use windows::core::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Registry::*;
use windows::Win32::System::SystemInformation::GetTickCount;

#[interface("6bff4732-81ec-4ffb-ae67-b6c1bc29631f")]
unsafe trait IQuietHoursSettings: IUnknown {
    fn le_perfil(&self, id: *mut PWSTR) -> HRESULT;
    fn grava_perfil(&self, id: PCWSTR) -> HRESULT;
}
const CLSID_QUIET_HOURS: GUID = GUID::from_u128(0xf53321fa_34f8_4b7f_b9a3_361877cb94cf);
const LIVRE: PCWSTR = w!("Microsoft.QuietHoursProfile.Unrestricted");
const PRIORIDADE: PCWSTR = w!("Microsoft.QuietHoursProfile.PriorityOnly");
const PUSH: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\PushNotifications");

static ATIVO: AtomicBool = AtomicBool::new(false);
static CALADO: AtomicBool = AtomicBool::new(false);
static DO_WINDOWS: AtomicBool = AtomicBool::new(false);
/// gravações pedidas e ainda não feitas, e a conta de todas: uma leitura que cruzou com uma gravação não vale
static PENDENTES: AtomicU32 = AtomicU32::new(0);
static PEDIDOS: AtomicU32 = AtomicU32::new(0);
static GRAVA: Mutex<()> = Mutex::new(());
static AO_MUDAR: OnceLock<fn()> = OnceLock::new();

/// o botão Foco aceso (também com as notificações do Windows desligadas pela chave geral, como sempre foi)
pub fn ativo() -> bool {
    ATIVO.load(SeqCst)
}
/// os banners, a Ilha e os pulos do WacOS ficam calados. A chave geral sozinha não cala: quem desligou só as
/// notificações do Windows continua recebendo os Lembretes do WacOS
pub fn calado() -> bool {
    CALADO.load(SeqCst)
}
/// o Não Perturbe é o do Windows: o toast que ele deixa aparecer é de um app com prioridade
pub fn do_windows() -> bool {
    DO_WINDOWS.load(SeqCst)
}
/// chamada (em qualquer thread) quando o estado muda
pub fn ao_mudar(f: fn()) {
    let _ = AO_MUDAR.set(f);
}
/// (aceso, calado), pelo perfil do Windows (None: sem a interface) e pela chave geral
fn estado(perfil: Option<bool>, toasts: bool) -> (bool, bool) {
    let calado = perfil.unwrap_or(!toasts);
    (calado || !toasts, calado)
}
fn guarda((ativo, calado): (bool, bool)) {
    let a = ATIVO.swap(ativo, SeqCst) != ativo;
    let c = CALADO.swap(calado, SeqCst) != calado;
    if a || c {
        if let Some(f) = AO_MUDAR.get() {
            f();
        }
    }
}
fn toasts() -> bool {
    let (mut v, mut cb) = (1u32, 4u32);
    unsafe {
        let _ = RegGetValueW(HKEY_CURRENT_USER, PUSH, w!("ToastEnabled"), RRF_RT_REG_DWORD, None, Some(&mut v as *mut u32 as *mut _), Some(&mut cb));
    }
    v != 0
}
fn set_toasts(on: bool) {
    let v = on as u32;
    unsafe {
        let _ = RegSetKeyValueW(HKEY_CURRENT_USER, PUSH, w!("ToastEnabled"), REG_DWORD.0, Some(&v as *const u32 as *const _), 4);
    }
}
fn interface_() -> Result<IQuietHoursSettings> {
    unsafe { CoCreateInstance(&CLSID_QUIET_HOURS, None, CLSCTX_INPROC_SERVER | CLSCTX_LOCAL_SERVER) }
}
fn perfil() -> Result<bool> {
    unsafe {
        let mut p = PWSTR::null();
        interface_()?.le_perfil(&mut p).ok()?;
        if p.is_null() {
            return Err(Error::empty());
        }
        let ligado = p.as_wide() != LIVRE.as_wide();
        CoTaskMemFree(Some(p.0 as *const _));
        Ok(ligado)
    }
}
fn com<T>(f: impl FnOnce() -> T) -> T {
    unsafe {
        let ci = CoInitializeEx(None, COINIT_MULTITHREADED);
        let r = f();
        if ci.is_ok() {
            CoUninitialize();
        }
        r
    }
}
/// pergunta ao Windows (~30 ms, outro processo): nunca na thread da interface
pub fn ler() {
    let antes = PEDIDOS.load(SeqCst);
    if PENDENTES.load(SeqCst) != 0 {
        return;
    }
    let p = com(perfil).ok();
    if PENDENTES.load(SeqCst) == 0 && PEDIDOS.load(SeqCst) == antes {
        DO_WINDOWS.store(p.is_some(), SeqCst);
        guarda(estado(p, toasts()));
    }
}
/// `ler` noutra thread, no máximo uma vez a cada `ms`
pub fn atualizar(ms: u32) {
    static ULT: AtomicU32 = AtomicU32::new(0);
    let agora = unsafe { GetTickCount() }.max(1);
    let u = ULT.load(SeqCst);
    if u != 0 && agora.wrapping_sub(u) < ms {
        return;
    }
    ULT.store(agora, SeqCst);
    std::thread::spawn(ler);
}
/// `ler` noutra thread, esperando até 300 ms (sem bombear mensagens: o WndProc não reentra)
pub fn ler_ja() {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        ler();
        let _ = tx.send(());
    });
    let _ = rx.recv_timeout(Duration::from_millis(300));
}
/// liga ou desliga: vale na hora no WacOS, e o Windows recebe por outra thread
pub fn mudar(on: bool) -> mpsc::Receiver<()> {
    let n = PEDIDOS.fetch_add(1, SeqCst) + 1;
    PENDENTES.fetch_add(1, SeqCst);
    guarda((on, on));
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        {
            let _g = GRAVA.lock().unwrap_or_else(|e| e.into_inner());
            // dois cliques seguidos: só o último vai para o Windows
            if PEDIDOS.load(SeqCst) == n {
                let ok = com(|| interface_().and_then(|i| unsafe { i.grava_perfil(if on { PRIORIDADE } else { LIVRE }).ok() })).is_ok();
                DO_WINDOWS.store(ok, SeqCst);
                if !ok {
                    set_toasts(!on);
                } else if !toasts() {
                    set_toasts(true); // o Foco antigo, que desligava todas as notificações
                }
            }
        }
        PENDENTES.fetch_sub(1, SeqCst);
        let _ = tx.send(());
    });
    rx
}
/// `mudar`, esperando o Windows gravar (os Ajustes avisam o Shell logo depois)
pub fn mudar_ja(on: bool) {
    let _ = mudar(on).recv_timeout(Duration::from_millis(1000));
}
/// o banner de uma notificação do Windows aparece? `toast`: o Windows acabou de mostrar o dele
pub fn passa(calado: bool, do_windows: bool, toast: bool) -> bool {
    !calado || (do_windows && toast)
}

#[cfg(test)]
mod testes {
    use super::*;
    #[test]
    fn chave_geral_acende_mas_nao_cala() {
        assert_eq!(estado(Some(false), true), (false, false));
        assert_eq!(estado(Some(true), true), (true, true));
        assert_eq!(estado(Some(false), false), (true, false));
        // sem a interface do Windows, a chave geral é o Foco
        assert_eq!(estado(None, false), (true, true));
        assert_eq!(estado(None, true), (false, false));
    }
    #[test]
    fn so_a_prioridade_passa() {
        assert!(passa(false, true, false));
        assert!(!passa(true, true, false));
        assert!(passa(true, true, true));
        assert!(!passa(true, false, true)); // sem o Não Perturbe do Windows todo toast aparece: não diz nada
    }
}
