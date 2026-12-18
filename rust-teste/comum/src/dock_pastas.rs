//! Pastas do Dock. O arrasto de uma referência da barra lateral não oferece
//! CF_HDROP: nem a Lixeira, nem outra pasta podem mover o diretório de origem.
use crate::{ajustes, from_w, pc, wz};
use std::io;
use std::path::{Path, PathBuf};
use windows::core::w;
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::DataExchange::RegisterClipboardFormatW;
use windows::Win32::System::Environment::ExpandEnvironmentStringsW;
use windows::Win32::System::Memory::*;
use windows::Win32::System::Ole::ReleaseStgMedium;
use windows::Win32::UI::Shell::SHCreateDataObject;
use windows::Win32::UI::WindowsAndMessaging::*;

fn formato() -> FORMATETC {
    let cf = unsafe { RegisterClipboardFormatW(w!("WacOS.DockFolder.v1")) };
    FORMATETC { cfFormat: cf as u16, dwAspect: DVASPECT_CONTENT.0, lindex: -1, tymed: TYMED_HGLOBAL.0 as u32, ..Default::default() }
}

pub fn objeto(path: &str) -> Option<IDataObject> {
    if !valido(path) { return None; }
    let fe = formato();
    let data = wz(path);
    if fe.cfFormat == 0 || data.len() > 32768 {
        return None;
    }
    unsafe {
        let obj: IDataObject = SHCreateDataObject(None, None, None).ok()?;
        let h = GlobalAlloc(GMEM_MOVEABLE, data.len() * 2).ok()?;
        let p = GlobalLock(h) as *mut u16;
        if p.is_null() {
            let _ = GlobalFree(h);
            return None;
        }
        std::ptr::copy_nonoverlapping(data.as_ptr(), p, data.len());
        let _ = GlobalUnlock(h);
        let mut sm = STGMEDIUM { tymed: fe.tymed, u: STGMEDIUM_0 { hGlobal: h }, pUnkForRelease: std::mem::ManuallyDrop::new(None) };
        if obj.SetData(&fe, &mut sm, true).is_err() {
            ReleaseStgMedium(&mut sm);
            return None;
        }
        Some(obj)
    }
}

pub fn referencia(obj: &IDataObject) -> bool {
    let fe = formato();
    fe.cfFormat != 0 && unsafe { obj.QueryGetData(&fe) == S_OK }
}

pub fn caminho(obj: &IDataObject) -> Option<String> {
    let fe = formato();
    unsafe {
        if fe.cfFormat == 0 {
            return None;
        }
        let mut sm = obj.GetData(&fe).ok()?;
        let mut path = None;
        if sm.tymed == fe.tymed {
            let h = sm.u.hGlobal;
            let n = GlobalSize(h) / 2;
            if (2..=32768).contains(&n) {
                let p = GlobalLock(h) as *const u16;
                if !p.is_null() {
                    let text = std::slice::from_raw_parts(p, n);
                    if let Some(end) = text.iter().position(|&x| x == 0) {
                        path = String::from_utf16(&text[..end]).ok();
                    }
                    let _ = GlobalUnlock(h);
                }
            }
        }
        ReleaseStgMedium(&mut sm);
        path.filter(|p| valido(p))
    }
}

fn valido(p: &str) -> bool {
    Path::new(p).is_absolute() && !p.contains(['\r', '\n', '\0'])
}

pub fn chave(p: &str) -> String {
    p.trim().trim_end_matches(['\\', '/']).replace('/', "\\").to_lowercase()
}

fn expandir(linha: &str) -> String {
    if !linha.contains('%') { return linha.trim().to_owned(); }
    let mut buf = [0u16; 520];
    let n = unsafe { ExpandEnvironmentStringsW(pc(&wz(linha.trim())), Some(&mut buf)) } as usize;
    if n > 0 && n <= buf.len() { from_w(&buf[..n - 1]) } else { linha.trim().to_owned() }
}

fn arquivo() -> io::Result<PathBuf> {
    let appdata = std::env::var_os("APPDATA").ok_or(io::ErrorKind::NotFound)?;
    Ok(PathBuf::from(appdata).join("Shell").join("dock-pastas.txt"))
}

fn ler(file: &Path) -> io::Result<Vec<String>> {
    match std::fs::read_to_string(file) {
        Ok(t) => Ok(t.trim_start_matches('\u{feff}').lines().map(str::to_owned).collect()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(e),
    }
}

fn item(l: &str) -> bool {
    !l.trim().is_empty() && !l.trim_start().starts_with('#')
}

pub fn pastas() -> Vec<String> {
    let mut seen = std::collections::HashSet::new();
    arquivo().and_then(|f| ler(&f)).unwrap_or_default().into_iter()
        .filter(|l| item(l)).map(|l| expandir(&l))
        .filter(|p| seen.insert(chave(p)) && Path::new(p).is_dir()).collect()
}

// A âncora é um caminho, não o índice da linha: comentários, pastas offline
// e variáveis de ambiente do arquivo original sobrevivem à edição.
fn inserir(lines: &mut Vec<String>, paths: &[String], antes: Option<&str>, mover: bool) -> usize {
    let mut n = 0;
    for p in paths {
        let key = chave(p);
        let matches = |s: &String| item(s) && chave(&expandir(s)) == key;
        let old = lines.iter().position(matches);
        if old.is_some() && (!mover || antes.is_some_and(|a| chave(a) == key)) {
            continue;
        }
        let line = old.map(|i| lines.remove(i)).unwrap_or_else(|| p.clone());
        lines.retain(|l| !matches(l));
        let at = antes.and_then(|a| lines.iter().position(|l| item(l) && chave(&expandir(l)) == chave(a))).unwrap_or(lines.len());
        lines.insert(at, line);
        n += 1;
    }
    n
}

fn editar(file: &Path, f: impl FnOnce(&mut Vec<String>) -> usize) -> io::Result<usize> {
    ajustes::com_trava(|| {
        let mut linhas = ler(file)?;
        let n = f(&mut linhas);
        if n > 0 {
            let texto = format!("\u{feff}{}\n", linhas.join("\n"));
            std::fs::create_dir_all(file.parent().unwrap())?;
            ajustes::gravar_texto_atomico_sem_trava(file, texto.as_bytes())?;
        }
        Ok(n)
    })?
}

pub fn fixar(paths: &[String], antes: Option<&str>, mover: bool) -> io::Result<usize> {
    let dirs: Vec<_> = paths.iter().filter(|p| valido(p) && Path::new(p).is_dir()).cloned().collect();
    if dirs.is_empty() { return Ok(0); }
    editar(&arquivo()?, |l| inserir(l, &dirs, antes, mover))
}

pub fn remover(p: &str) -> io::Result<usize> {
    editar(&arquivo()?, |l| {
        let n = l.len();
        l.retain(|s| !item(s) || chave(&expandir(s)) != chave(p));
        n - l.len()
    })
}

pub fn avisar() {
    unsafe {
        let msg = RegisterWindowMessageW(w!("ShellDockPastas"));
        if let Ok(h) = FindWindowW(w!("ShellMensagens"), None) {
            let _ = PostMessageW(h, msg, WPARAM(0), LPARAM(0));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pin_link_only() {
        unsafe {
            windows::Win32::System::Ole::OleInitialize(None).unwrap();
            let p = r"C:\Проекты и документы\Папка";
            let d = objeto(p).unwrap();
            assert_eq!(caminho(&d).as_deref(), Some(p));
            let fe = FORMATETC { cfFormat: windows::Win32::System::Ole::CF_HDROP.0, ..formato() };
            assert!(d.GetData(&fe).is_err());
            assert!(objeto("C:\\X\nC:\\Y").is_none());
            assert!(objeto("shell:Downloads").is_none());
            assert!(objeto("docs").is_none());
            drop(d);
            windows::Win32::System::Ole::OleUninitialize();
        }
    }
    #[test]
    fn reorder_and_preserve_unavailable_paths() {
        let mut v = vec!["# keep".into(), r"C:\Папка".into(), r"Z:\offline".into(), r"%WINDIR%".into()];
        let path = std::env::var("WINDIR").unwrap();
        assert_eq!(inserir(&mut v, &[r"c:\папка\".into(), path.clone()], None, false), 0);
        inserir(&mut v, &[path], Some(r"C:\Папка"), true);
        assert_eq!(v, ["# keep", r"%WINDIR%", r"C:\Папка", r"Z:\offline"]);
    }
}
