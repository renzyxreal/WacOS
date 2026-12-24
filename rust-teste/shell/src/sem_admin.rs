//! Shell com direitos de administrador (executar_admin=1, ou a tarefa antiga de nível mais alto): o que ele abre herdaria
//! a ficha elevada, e um navegador aberto pelo Dock rodaria como administrador. Aqui o programa é aberto pelo Explorador
//! da sessão, que roda como o usuário comum (IShellDispatch2::ShellExecute da mesa dele). Sem o Shell elevado nada muda.
//! Os programas do próprio pacote ficam de fora: eles conversam com o Shell por mensagens de janela, que o Windows
//! bloqueia de um processo comum para um elevado (UIPI).

use comum::windows::core::*;
use comum::windows::Win32::Foundation::*;
use comum::windows::Win32::Security::{GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY};
use comum::windows::Win32::System::Com::*;
use comum::windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
use comum::windows::Win32::UI::Shell::*;
use comum::windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use comum::*;

use crate::{log, shell};

/// o processo roda com direitos de administrador (ficha elevada)?
pub fn elevado() -> bool {
    static E: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *E.get_or_init(|| unsafe {
        let mut tok = HANDLE::default();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut tok).is_err() {
            return false;
        }
        let mut e = TOKEN_ELEVATION::default();
        let mut n = 0u32;
        let ok = GetTokenInformation(tok, TokenElevation, Some(&mut e as *mut _ as *mut std::ffi::c_void), std::mem::size_of::<TOKEN_ELEVATION>() as u32, &mut n).is_ok();
        let _ = CloseHandle(tok);
        ok && e.TokenIsElevated != 0
    })
}
/// `arquivo` está na pasta `dir` (ou numa dentro dela)?
fn dentro_de(arquivo: &str, dir: &str) -> bool {
    let (a, d) = (arquivo.to_lowercase().replace('/', "\\"), dir.to_lowercase().replace('/', "\\"));
    let d = d.trim_end_matches('\\');
    !d.is_empty() && !a.contains("\\..\\") && a.strip_prefix(d).is_some_and(|r| r.starts_with('\\'))
}
/// abre como o usuário comum, numa thread. false: o Shell não está elevado (ou é um programa nosso), quem chamou abre do
/// jeito de sempre
pub fn abrir(arquivo: &str, args: &str, pasta: &str) -> bool {
    if !elevado() || dentro_de(arquivo, &shell::dir()) {
        return false;
    }
    let (f, a, d) = (arquivo.to_string(), args.to_string(), pasta.to_string());
    std::thread::spawn(move || unsafe {
        let ci = CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE);
        if let Err(e) = pelo_explorador(&f, &a, &d) {
            // sem o Explorador na sessão não há outro caminho: melhor abrir elevado do que não abrir
            log!("abrir sem administrador: {f} não abriu pelo Explorador ({e:?}); abrindo com os direitos do Shell");
            let (fw, aw, dw) = (wz(&f), wz(&a), wz(&d));
            let r = ShellExecuteW(None, w!("open"), pc(&fw), if a.is_empty() { PCWSTR::null() } else { pc(&aw) }, if d.is_empty() { PCWSTR::null() } else { pc(&dw) }, SW_SHOWNORMAL);
            if r.0 as isize <= 32 {
                log!("abrir: não abriu {f} ({})", r.0 as isize);
            }
        }
        if ci.is_ok() {
            CoUninitialize();
        }
    });
    true
}
unsafe fn pelo_explorador(arquivo: &str, args: &str, pasta: &str) -> Result<()> {
    let janelas: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_LOCAL_SERVER)?;
    let (vazio, mut h) = (VARIANT::default(), 0i32);
    let mesa = janelas.FindWindowSW(&vazio, &vazio, SWC_DESKTOP, &mut h, SWFO_NEEDDISPATCH)?;
    let nav: IShellBrowser = mesa.cast::<IServiceProvider>()?.QueryService(&SID_STopLevelBrowser)?;
    let fundo: IDispatch = nav.QueryActiveShellView()?.GetItemObject(SVGIO_BACKGROUND)?;
    let app: IShellDispatch2 = fundo.cast::<IShellFolderViewDual>()?.Application()?.cast()?;
    let v = |s: &str| if s.is_empty() { VARIANT::default() } else { VARIANT::from(s) };
    app.ShellExecute(&BSTR::from(arquivo), &v(args), &v(pasta), &v("open"), &VARIANT::from(SW_SHOWNORMAL.0))
}

#[test]
fn programas_do_pacote_ficam_de_fora() {
    assert!(dentro_de(r"C:\WacOS\bin\WacOSFinder.exe", r"c:\wacos\bin"));
    assert!(dentro_de("C:/WacOS/bin/WacOSFinder.exe", "C:\\WacOS\\bin\\"));
    assert!(!dentro_de(r"C:\WacOS\bin2\x.exe", r"C:\WacOS\bin"));
    assert!(!dentro_de(r"C:\WacOS\bin\..\x.exe", r"C:\WacOS\bin"));
    assert!(!dentro_de("https://exemplo.com", r"C:\WacOS\bin"));
    assert!(!dentro_de("x.exe", ""));
}
