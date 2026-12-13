//! Detecção e resolução do Raycast para Windows (opt-in para substituir o Launchpad e/ou o Spotlight).
//!
//! As duas opções começam desligadas por padrão (`launchpad_raycast=0`, `spotlight_raycast=0`).
//! `raycast_caminho` (vazio por padrão = detecção automática) aceita:
//! - caminho para `Raycast.exe` (com `%VARIÁVEIS%` e `~`);
//! - `shell:AppsFolder\<AUMID>` ou `<PackageFamilyName>!<AppId>`;
//! - URI de protocolo personalizado (ex.: `raycast://` ou `raycast://extensions/...`).

use std::ffi::c_void;
use std::path::{Path, PathBuf};

use windows::core::{PCWSTR, PWSTR};
use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::Win32::Storage::FileSystem::{
    GetFileAttributesW, FILE_ATTRIBUTE_DIRECTORY, INVALID_FILE_ATTRIBUTES,
};
use windows::Win32::Storage::Packaging::Appx::{
    GetPackagePathByFullName, GetPackagesByPackageFamily,
};
use windows::Win32::System::Environment::ExpandEnvironmentStringsW;
use windows::Win32::System::Registry::{
    RegCloseKey, RegEnumKeyExW, RegGetValueW, RegOpenKeyExW, HKEY, HKEY_CLASSES_ROOT,
    HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, RRF_RT_REG_SZ,
};

use crate::{from_w, pc, wz};

/// Chave do ajustes.txt: substituir o Launchpad pelo Raycast (`0` por padrão).
pub const KEY_LAUNCHPAD: &str = "launchpad_raycast";
/// Chave do ajustes.txt: substituir o Spotlight pelo Raycast (`0` por padrão).
pub const KEY_SPOTLIGHT: &str = "spotlight_raycast";
/// Chave do ajustes.txt: caminho opcional (`Raycast.exe`, `shell:AppsFolder\<AUMID>` ou `raycast://...`).
pub const KEY_CAMINHO: &str = "raycast_caminho";
/// Protocolo padrão usado como último recurso quando registrado no Windows.
pub const DEFAULT_PROTOCOL: &str = "raycast://";

/// Pacotes MSIX/Microsoft Store conhecidos do Raycast para Windows (complemento à busca dinâmica no AppModel).
const KNOWN_PFNS: &[&str] = &[
    "Raycast.Raycast_qypenmj9wpt2a",
    "Raycast.Raycast_c51bb2at7v21w",
];

const APPMODEL_PACKAGES_KEY: &str =
    "Software\\Classes\\Local Settings\\Software\\Microsoft\\Windows\\CurrentVersion\\AppModel\\Repository\\Packages";

/// Alvo concreto pronto para ser ativado pelo Shell.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    /// Caminho local para `Raycast.exe` (instalador, App Paths ou alias em `WindowsApps`).
    Executable(PathBuf),
    /// AUMID de um pacote AppX / Microsoft Store (`<PackageFamilyName>!<AppId>`).
    AppX(String),
    /// URI de protocolo registrado (ex.: `raycast://` ou `raycast://extensions/...`).
    Protocol(String),
}

impl Target {
    /// Texto amigável para logs e para o detalhe nas Configurações.
    pub fn display(&self) -> String {
        match self {
            Self::Executable(p) => p.to_string_lossy().into_owned(),
            Self::AppX(aumid) => format!("shell:AppsFolder\\{aumid}"),
            Self::Protocol(uri) => uri.clone(),
        }
    }
}

/// Origem do alvo resolvido.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Custom,
    AutoAppX,
    AutoExecutable,
    AutoProtocol,
}

/// Alvo encontrado e como ele foi descoberto.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Resolved {
    pub target: Target,
    pub source: Source,
}

/// Problema ao validar o valor personalizado de `raycast_caminho`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CustomError {
    FileNotFound(PathBuf),
    PackageNotInstalled(String),
    ProtocolNotRegistered(String),
    Invalid,
}

/// Diagnóstico completo para exibir o estado nas Configurações.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Inspection {
    pub custom_raw: String,
    pub custom: Option<Result<Target, CustomError>>,
    pub auto: Option<Resolved>,
}

/// Resultado da interpretação sintática de `raycast_caminho` (antes de consultar disco/registro).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ParsedCustom {
    Executable(String),
    AppX(String),
    Protocol { scheme: String, uri: String },
}

/// Interpreta o texto digitado em `raycast_caminho` sem acessar disco ou registro.
pub fn parse_custom_raw(raw: &str) -> Option<ParsedCustom> {
    let mut s = raw.trim();
    if s.is_empty() {
        return None;
    }
    if s.len() >= 2 && s.starts_with('"') && s.ends_with('"') {
        s = s[1..s.len() - 1].trim();
        if s.is_empty() {
            return None;
        }
    }
    if s.chars().any(|c| c.is_control()) {
        return None;
    }

    // 1. `shell:AppsFolder\<AUMID>` (insensível a maiúsculas)
    let low = s.to_ascii_lowercase();
    if low.starts_with("shell:appsfolder\\") || low.starts_with("shell:appsfolder/") {
        let aumid = s["shell:appsfolder\\".len()..].trim();
        if is_valid_aumid(aumid) {
            return Some(ParsedCustom::AppX(aumid.to_string()));
        }
        return None;
    }

    // 2. URI de protocolo personalizado (ex.: `raycast://...` ou `raycast:`)
    if let Some(colon) = s.find(':') {
        if colon >= 2 && is_valid_scheme(&s[..colon]) {
            let scheme = s[..colon].to_ascii_lowercase();
            let rest = &s[colon + 1..];
            if scheme != "shell" && (rest.starts_with("//") || scheme == "raycast") {
                let uri = if scheme == "raycast" && rest.is_empty() {
                    DEFAULT_PROTOCOL.to_string()
                } else {
                    s.to_string()
                };
                return Some(ParsedCustom::Protocol { scheme, uri });
            }
        }
    }

    // 3. AUMID direto (`Raycast.Raycast_qypenmj9wpt2a!App`)
    if is_valid_aumid(s) && !s.contains('\\') && !s.contains('/') {
        return Some(ParsedCustom::AppX(s.to_string()));
    }

    // 4. Caminho local (com expansão de ~ e %VARIÁVEIS%)
    let expanded = expand_path(s);
    if expanded.is_empty() {
        return None;
    }
    Some(ParsedCustom::Executable(expanded))
}

fn is_valid_scheme(s: &str) -> bool {
    let mut bytes = s.bytes();
    let Some(first) = bytes.next() else {
        return false;
    };
    first.is_ascii_alphabetic()
        && bytes.all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'-' | b'.'))
}

fn is_valid_aumid(s: &str) -> bool {
    if s.is_empty() || s.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return false;
    }
    let Some((pfn, app_id)) = s.split_once('!') else {
        return false;
    };
    !pfn.is_empty() && pfn.contains('_') && !app_id.is_empty() && !app_id.contains('!')
}

/// Expande `~` no começo, `%VARIÁVEIS%` do Windows e normaliza `/` para `\`.
pub fn expand_path(raw: &str) -> String {
    let mut t = raw.trim().to_string();
    if let Some(rest) = t.strip_prefix('~') {
        if rest.is_empty() || rest.starts_with(['\\', '/']) {
            if let Ok(home) = std::env::var("USERPROFILE") {
                t = format!("{home}{rest}");
            }
        }
    }
    t = t.replace('/', "\\");
    if !t.contains('%') {
        return t;
    }
    let src = wz(&t);
    let mut buf = vec![0u16; 4096];
    let n = unsafe { ExpandEnvironmentStringsW(pc(&src), Some(&mut buf)) };
    if n > 0 && (n as usize) <= buf.len() {
        from_w(&buf)
    } else {
        t
    }
}

/// Verifica se o arquivo existe, inclusive App Execution Aliases (`WindowsApps\Raycast.exe`),
/// onde `Path::is_file()` falha em reparse points `IO_REPARSE_TAG_APPEXECLINK`.
pub fn file_exists(path: &Path) -> bool {
    if path.as_os_str().is_empty() {
        return false;
    }
    if path.is_file() {
        return true;
    }
    let w = wz(&path.to_string_lossy());
    let attrs = unsafe { GetFileAttributesW(pc(&w)) };
    attrs != INVALID_FILE_ATTRIBUTES && (attrs & FILE_ATTRIBUTE_DIRECTORY.0) == 0
}

/// Confirma se um pacote MSIX/AppX corresponde ao Raycast (estável, beta, etc.).
pub fn is_raycast_package_name(full_name: &str) -> bool {
    let pkg = full_name
        .split('_')
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    pkg == "raycast" || pkg.starts_with("raycast.")
}

/// Prioridade entre variantes do Raycast caso mais de uma esteja instalada (estável vence beta).
pub fn package_priority(full_name: &str) -> u8 {
    let pkg = full_name
        .split('_')
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    if pkg == "raycast.raycast" {
        3
    } else if pkg == "raycast" {
        2
    } else if pkg.starts_with("raycast.") {
        1
    } else {
        0
    }
}

/// Extrai `<Nome>_<Editor>` de um PackageFullName (`<Nome>_<Versão>_<Arq>_<Rec>_<Editor>`).
pub fn package_family_name(full_name: &str) -> Option<String> {
    let first_us = full_name.find('_')?;
    let last_du = full_name.rfind("__")?;
    if first_us == 0 || last_du <= first_us {
        return None;
    }
    let publisher = &full_name[last_du + 2..];
    if publisher.is_empty() {
        return None;
    }
    Some(format!("{}_{}", &full_name[..first_us], publisher))
}

/// Extrai o atributo `Id` do `<Application ...>` principal em `AppxManifest.xml`.
pub fn extract_manifest_app_id(xml: &str) -> Option<String> {
    let mut best: Option<(u8, String)> = None;
    let mut rest = xml;
    while let Some(idx) = rest.find("<Application") {
        rest = &rest[idx + "<Application".len()..];
        let Some(first) = rest.chars().next() else {
            break;
        };
        if !first.is_whitespace() {
            continue;
        }
        let Some(end) = rest.find('>') else {
            break;
        };
        let tag = &rest[..end];
        rest = &rest[end + 1..];

        let Some(id) = xml_attr(tag, "Id") else {
            continue;
        };
        if id.is_empty() {
            continue;
        }
        let exe = xml_attr(tag, "Executable").unwrap_or_default().to_ascii_lowercase();
        let score = if exe.contains("raycast") {
            3
        } else if id.eq_ignore_ascii_case("App") || id.eq_ignore_ascii_case("Raycast") {
            2
        } else {
            1
        };
        if best.as_ref().is_none_or(|(s, _)| score > *s) {
            best = Some((score, id));
        }
    }
    best.map(|(_, id)| id)
}

fn xml_attr(tag: &str, name: &str) -> Option<String> {
    let needle = format!("{name}=\"");
    let mut search = tag;
    while let Some(pos) = search.find(&needle) {
        let ok_boundary = pos == 0
            || search[..pos]
                .chars()
                .next_back()
                .is_some_and(|c| c.is_whitespace());
        let after = &search[pos + needle.len()..];
        if ok_boundary {
            let end = after.find('"')?;
            return Some(after[..end].to_string());
        }
        search = after;
    }
    None
}

/// Lista pura de caminhos locais candidatos para `Raycast.exe` (sem tocar no disco).
pub fn candidate_exe_paths(
    local_appdata: &str,
    program_files: &str,
    program_w6432: &str,
    program_files_x86: &str,
    user_profile: &str,
) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = Vec::new();
    let mut push = |p: String| {
        if !out
            .iter()
            .any(|existing| existing.to_string_lossy().eq_ignore_ascii_case(&p))
        {
            out.push(PathBuf::from(p));
        }
    };
    if !local_appdata.is_empty() {
        push(format!("{local_appdata}\\Raycast\\Raycast.exe"));
        push(format!("{local_appdata}\\Raycast\\current\\Raycast.exe"));
        push(format!("{local_appdata}\\Programs\\Raycast\\Raycast.exe"));
    }
    for root in [program_files, program_w6432, program_files_x86] {
        if !root.is_empty() {
            push(format!("{root}\\Raycast\\Raycast.exe"));
        }
    }
    if !user_profile.is_empty() {
        push(format!(
            "{user_profile}\\scoop\\apps\\raycast\\current\\Raycast.exe"
        ));
    }
    out
}

/// Caminho do App Execution Alias de pacotes MSIX (`%LOCALAPPDATA%\Microsoft\WindowsApps\Raycast.exe`).
pub fn windows_apps_alias_path(local_appdata: &str) -> Option<PathBuf> {
    if local_appdata.is_empty() {
        return None;
    }
    Some(PathBuf::from(format!(
        "{local_appdata}\\Microsoft\\WindowsApps\\Raycast.exe"
    )))
}

/// Verifica se o protocolo URI (`raycast`, etc.) está registrado no Registro do Windows.
pub fn protocol_registered(scheme: &str) -> bool {
    let scheme = scheme.trim().to_ascii_lowercase();
    if scheme.len() < 2 || !is_valid_scheme(&scheme) {
        return false;
    }
    unsafe {
        // 1. Marcador padrão de protocolo plugável (também criado para <uap:Protocol> de MSIX)
        let kw = wz(&scheme);
        let vw = wz("URL Protocol");
        let mut cb = 0u32;
        if RegGetValueW(
            HKEY_CLASSES_ROOT,
            pc(&kw),
            pc(&vw),
            RRF_RT_REG_SZ,
            None,
            None,
            Some(&mut cb),
        ) == ERROR_SUCCESS
        {
            return true;
        }
        // 2. Comando direto `<scheme>\shell\open\command`
        let cmd_k = wz(&format!("{scheme}\\shell\\open\\command"));
        let mut h = HKEY::default();
        if RegOpenKeyExW(HKEY_CLASSES_ROOT, pc(&cmd_k), 0, KEY_READ, &mut h) == ERROR_SUCCESS {
            let _ = RegCloseKey(h);
            return true;
        }
        // 3. Associação escolhida pelo usuário (Windows 10/11)
        let uc = wz(&format!(
            "Software\\Microsoft\\Windows\\Shell\\Associations\\UrlAssociations\\{scheme}\\UserChoice"
        ));
        let pid = wz("ProgId");
        let mut buf = [0u16; 256];
        let mut cb = (buf.len() * 2) as u32;
        if RegGetValueW(
            HKEY_CURRENT_USER,
            pc(&uc),
            pc(&pid),
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr() as *mut c_void),
            Some(&mut cb),
        ) == ERROR_SUCCESS
            && !from_w(&buf).trim().is_empty()
        {
            return true;
        }
    }
    false
}

/// Confirma se o pacote da família de um AUMID (`<PFN>!<AppId>`) está instalado para o usuário atual.
pub fn package_installed_for_aumid(aumid: &str) -> bool {
    let Some((pfn, _)) = aumid.split_once('!') else {
        return false;
    };
    package_path_by_family(pfn).is_some()
}

fn package_path_by_family(pfn: &str) -> Option<String> {
    unsafe {
        let fam = wz(pfn);
        let (mut n, mut buf) = (0u32, 0u32);
        let _ = GetPackagesByPackageFamily(pc(&fam), &mut n, None, &mut buf, PWSTR::null());
        if n == 0 || buf == 0 {
            return None;
        }
        let mut names = vec![PWSTR::null(); n as usize];
        let mut b = vec![0u16; buf as usize];
        if GetPackagesByPackageFamily(
            pc(&fam),
            &mut n,
            Some(names.as_mut_ptr()),
            &mut buf,
            PWSTR(b.as_mut_ptr()),
        )
        .is_err()
            || n == 0
        {
            return None;
        }
        let mut len = 0u32;
        let _ = GetPackagePathByFullName(PCWSTR(names[0].0), &mut len, PWSTR::null());
        if len == 0 {
            return None;
        }
        let mut p = vec![0u16; len as usize];
        if GetPackagePathByFullName(PCWSTR(names[0].0), &mut len, PWSTR(p.as_mut_ptr())).is_err() {
            return None;
        }
        let dir = from_w(&p);
        (!dir.is_empty()).then_some(dir)
    }
}

fn aumid_from_package_dir(pfn: &str, dir: &str) -> String {
    let app_id = std::fs::read_to_string(format!("{dir}\\AppxManifest.xml"))
        .ok()
        .and_then(|xml| extract_manifest_app_id(&xml))
        .unwrap_or_else(|| "App".to_string());
    format!("{pfn}!{app_id}")
}

/// Procura o pacote AppX / Microsoft Store do Raycast no repositório AppModel do usuário.
pub fn detect_appx() -> Option<String> {
    let mut best: Option<(u8, String, String)> = None;
    unsafe {
        let mut h = HKEY::default();
        let base = wz(APPMODEL_PACKAGES_KEY);
        if RegOpenKeyExW(HKEY_CURRENT_USER, pc(&base), 0, KEY_READ, &mut h) == ERROR_SUCCESS {
            for i in 0..4096u32 {
                let mut nome = [0u16; 512];
                let mut n = nome.len() as u32;
                if RegEnumKeyExW(
                    h,
                    i,
                    PWSTR(nome.as_mut_ptr()),
                    &mut n,
                    None,
                    PWSTR::null(),
                    None,
                    None,
                ) != ERROR_SUCCESS
                {
                    break;
                }
                let full_name = String::from_utf16_lossy(&nome[..n as usize]);
                if !is_raycast_package_name(&full_name) {
                    continue;
                }
                let Some(pfn) = package_family_name(&full_name) else {
                    continue;
                };
                let mut buf = [0u16; 1024];
                let mut cb = (buf.len() * 2) as u32;
                let (k, v) = (wz(&full_name), wz("PackageRootFolder"));
                let root = if RegGetValueW(
                    h,
                    pc(&k),
                    pc(&v),
                    RRF_RT_REG_SZ,
                    None,
                    Some(buf.as_mut_ptr() as *mut c_void),
                    Some(&mut cb),
                ) == ERROR_SUCCESS
                {
                    from_w(&buf)
                } else {
                    String::new()
                };
                let dir = if !root.is_empty() && Path::new(&root).is_dir() {
                    root
                } else if let Some(d) = package_path_by_family(&pfn) {
                    d
                } else {
                    continue;
                };
                let prio = package_priority(&full_name);
                let aumid = aumid_from_package_dir(&pfn, &dir);
                if best
                    .as_ref()
                    .is_none_or(|(p, prev_full, _)| prio > *p || (prio == *p && full_name > *prev_full))
                {
                    best = Some((prio, full_name, aumid));
                }
            }
            let _ = RegCloseKey(h);
        }
    }
    if let Some((_, _, aumid)) = best {
        return Some(aumid);
    }

    // Fallback pelas famílias conhecidas (caso a chave do AppModel não liste o pacote).
    for pfn in KNOWN_PFNS {
        if let Some(dir) = package_path_by_family(pfn) {
            return Some(aumid_from_package_dir(pfn, &dir));
        }
    }
    None
}

fn detect_app_paths_exe() -> Option<PathBuf> {
    for root in [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE] {
        let mut buf = [0u16; 1024];
        let mut cb = (buf.len() * 2) as u32;
        let k = wz("Software\\Microsoft\\Windows\\CurrentVersion\\App Paths\\Raycast.exe");
        let empty = wz("");
        if unsafe {
            RegGetValueW(
                root,
                pc(&k),
                pc(&empty),
                RRF_RT_REG_SZ,
                None,
                Some(buf.as_mut_ptr() as *mut c_void),
                Some(&mut cb),
            )
        } == ERROR_SUCCESS
        {
            let p = PathBuf::from(from_w(&buf).trim().trim_matches('"'));
            if file_exists(&p) {
                return Some(p);
            }
        }
    }
    None
}

fn detect_path_env_exe() -> Option<PathBuf> {
    let path_var = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_var) {
        let s = dir.to_string_lossy();
        if s.is_empty() || s.starts_with("\\\\") {
            continue;
        }
        let cand = dir.join("Raycast.exe");
        if file_exists(&cand) {
            return Some(cand);
        }
    }
    None
}

/// Procura um `Raycast.exe` instalado localmente (`%LOCALAPPDATA%`, `Program Files`, `App Paths`, `PATH` ou alias `WindowsApps`).
pub fn detect_executable() -> Option<PathBuf> {
    let env = |n: &str| std::env::var(n).unwrap_or_default();
    let local = env("LOCALAPPDATA");
    let paths = candidate_exe_paths(
        &local,
        &env("ProgramFiles"),
        &env("ProgramW6432"),
        &env("ProgramFiles(x86)"),
        &env("USERPROFILE"),
    );
    if let Some(p) = paths.into_iter().find(|p| file_exists(p)) {
        return Some(p);
    }
    if let Some(p) = detect_app_paths_exe() {
        return Some(p);
    }
    if let Some(alias) = windows_apps_alias_path(&local) {
        if file_exists(&alias) {
            return Some(alias);
        }
    }
    if let Some(p) = detect_path_env_exe() {
        return Some(p);
    }
    None
}

/// Procura o executável direto dentro da pasta do pacote AppX (fallback secundário caso o ativador COM falhe).
pub fn package_exe_for_aumid(aumid: &str) -> Option<PathBuf> {
    let (pfn, _) = aumid.split_once('!')?;
    let dir = package_path_by_family(pfn)?;
    let direct = PathBuf::from(format!("{dir}\\Raycast.exe"));
    if file_exists(&direct) {
        return Some(direct);
    }
    let xml = std::fs::read_to_string(format!("{dir}\\AppxManifest.xml")).ok()?;
    let app_id = aumid.split_once('!')?.1;
    let mut rest = xml.as_str();
    while let Some(idx) = rest.find("<Application") {
        rest = &rest[idx + "<Application".len()..];
        let Some(end) = rest.find('>') else { break };
        let tag = &rest[..end];
        rest = &rest[end + 1..];
        if xml_attr(tag, "Id").as_deref() == Some(app_id) {
            if let Some(rel) = xml_attr(tag, "Executable") {
                let p = PathBuf::from(format!("{dir}\\{}", rel.replace('/', "\\")));
                if file_exists(&p) {
                    return Some(p);
                }
            }
        }
    }
    None
}

/// Valida o valor personalizado de `raycast_caminho` contra o sistema atual.
pub fn resolve_custom(raw: &str) -> Option<Result<Target, CustomError>> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    match parse_custom_raw(trimmed) {
        Some(ParsedCustom::Executable(p)) => {
            let path = PathBuf::from(p);
            if file_exists(&path) {
                Some(Ok(Target::Executable(path)))
            } else {
                Some(Err(CustomError::FileNotFound(path)))
            }
        }
        Some(ParsedCustom::AppX(aumid)) => {
            if package_installed_for_aumid(&aumid) {
                Some(Ok(Target::AppX(aumid)))
            } else {
                Some(Err(CustomError::PackageNotInstalled(aumid)))
            }
        }
        Some(ParsedCustom::Protocol { scheme, uri }) => {
            if protocol_registered(&scheme) {
                Some(Ok(Target::Protocol(uri)))
            } else {
                Some(Err(CustomError::ProtocolNotRegistered(scheme)))
            }
        }
        None => Some(Err(CustomError::Invalid)),
    }
}

/// Detecta automaticamente o melhor alvo do Raycast instalado neste PC.
pub fn detect_installed() -> Option<Resolved> {
    if let Some(aumid) = detect_appx() {
        return Some(Resolved {
            target: Target::AppX(aumid),
            source: Source::AutoAppX,
        });
    }
    if let Some(exe) = detect_executable() {
        return Some(Resolved {
            target: Target::Executable(exe),
            source: Source::AutoExecutable,
        });
    }
    if protocol_registered("raycast") {
        return Some(Resolved {
            target: Target::Protocol(DEFAULT_PROTOCOL.to_string()),
            source: Source::AutoProtocol,
        });
    }
    None
}

/// Lista ordenada e sem duplicatas de todos os métodos viáveis para ativar o Raycast neste PC.
///
/// A cadeia tenta o valor personalizado primeiro (se válido), depois AppX / Microsoft Store,
/// depois `Raycast.exe` (`%LOCALAPPDATA%` / `Program Files` / alias `WindowsApps`), e por último `raycast://`.
pub fn resolve_candidates(custom_raw: &str) -> Vec<Resolved> {
    let mut list: Vec<Resolved> = Vec::new();
    let mut push = |r: Resolved| {
        if !list.iter().any(|x| x.target == r.target) {
            list.push(r);
        }
    };

    if let Some(Ok(target)) = resolve_custom(custom_raw) {
        push(Resolved {
            target,
            source: Source::Custom,
        });
    }
    if let Some(aumid) = detect_appx() {
        push(Resolved {
            target: Target::AppX(aumid),
            source: Source::AutoAppX,
        });
    }
    if let Some(exe) = detect_executable() {
        push(Resolved {
            target: Target::Executable(exe),
            source: Source::AutoExecutable,
        });
    }
    if protocol_registered("raycast") {
        push(Resolved {
            target: Target::Protocol(DEFAULT_PROTOCOL.to_string()),
            source: Source::AutoProtocol,
        });
    }
    list
}

/// Verifica rapidamente se um alvo em cache ainda está presente no sistema.
pub fn target_still_available(target: &Target) -> bool {
    match target {
        Target::Executable(p) => file_exists(p),
        Target::AppX(aumid) => package_installed_for_aumid(aumid),
        Target::Protocol(uri) => uri
            .split_once(':')
            .map(|(s, _)| protocol_registered(s))
            .unwrap_or(false),
    }
}

/// Diagnóstico completo usado pelas Configurações para mostrar o estado atual de detecção.
pub fn inspect(custom_raw: &str) -> Inspection {
    Inspection {
        custom_raw: custom_raw.trim().to_string(),
        custom: resolve_custom(custom_raw),
        auto: detect_installed(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_and_keys_are_stable() {
        assert_eq!(KEY_LAUNCHPAD, "launchpad_raycast");
        assert_eq!(KEY_SPOTLIGHT, "spotlight_raycast");
        assert_eq!(KEY_CAMINHO, "raycast_caminho");
        assert_eq!(DEFAULT_PROTOCOL, "raycast://");
    }

    #[test]
    fn parses_custom_protocol_variants() {
        assert_eq!(
            parse_custom_raw("raycast://"),
            Some(ParsedCustom::Protocol {
                scheme: "raycast".into(),
                uri: "raycast://".into(),
            })
        );
        assert_eq!(
            parse_custom_raw("  RAYCAST://extensions/raycast/raycast/search-apps  "),
            Some(ParsedCustom::Protocol {
                scheme: "raycast".into(),
                uri: "RAYCAST://extensions/raycast/raycast/search-apps".into(),
            })
        );
        assert_eq!(
            parse_custom_raw("raycast:"),
            Some(ParsedCustom::Protocol {
                scheme: "raycast".into(),
                uri: "raycast://".into(),
            })
        );
    }

    #[test]
    fn parses_custom_appx_and_appsfolder() {
        assert_eq!(
            parse_custom_raw("shell:AppsFolder\\Raycast.Raycast_qypenmj9wpt2a!App"),
            Some(ParsedCustom::AppX("Raycast.Raycast_qypenmj9wpt2a!App".into()))
        );
        assert_eq!(
            parse_custom_raw("\"SHELL:AppsFolder/Raycast.Raycast_c51bb2at7v21w!Raycast\""),
            Some(ParsedCustom::AppX("Raycast.Raycast_c51bb2at7v21w!Raycast".into()))
        );
        assert_eq!(
            parse_custom_raw("Raycast.Raycast_qypenmj9wpt2a!App"),
            Some(ParsedCustom::AppX("Raycast.Raycast_qypenmj9wpt2a!App".into()))
        );
        assert_eq!(parse_custom_raw("shell:AppsFolder\\invalid"), None);
    }

    #[test]
    fn parses_custom_executable_paths_and_quotes() {
        assert_eq!(
            parse_custom_raw("\"C:\\Users\\Test\\AppData\\Local\\Raycast\\Raycast.exe\""),
            Some(ParsedCustom::Executable(
                "C:\\Users\\Test\\AppData\\Local\\Raycast\\Raycast.exe".into()
            ))
        );
        assert_eq!(
            parse_custom_raw("C:/Tools/Raycast/Raycast.exe"),
            Some(ParsedCustom::Executable(
                "C:\\Tools\\Raycast\\Raycast.exe".into()
            ))
        );
        assert_eq!(parse_custom_raw("   "), None);
        assert_eq!(parse_custom_raw("raycast://\nfoo"), None);
    }

    #[test]
    fn recognizes_raycast_packages_and_pfns() {
        assert!(is_raycast_package_name(
            "Raycast.Raycast_0.34.0.0_x64__qypenmj9wpt2a"
        ));
        assert!(is_raycast_package_name(
            "Raycast.RaycastBeta_0.35.0.0_x64__c51bb2at7v21w"
        ));
        assert!(!is_raycast_package_name(
            "Microsoft.WindowsTerminal_1.20.0.0_x64__8wekyb3d8bbwe"
        ));
        assert!(!is_raycast_package_name(
            "OtherVendor.RaycastPlugin_1.0.0.0_x64__123456"
        ));
        assert_eq!(
            package_family_name("Raycast.Raycast_0.34.0.0_x64__qypenmj9wpt2a"),
            Some("Raycast.Raycast_qypenmj9wpt2a".into())
        );
        assert!(
            package_priority("Raycast.Raycast_0.34.0.0_x64__qypenmj9wpt2a")
                > package_priority("Raycast.RaycastBeta_0.35.0.0_x64__c51bb2at7v21w")
        );
    }

    #[test]
    fn extracts_app_id_from_appx_manifest() {
        let xml = r#"
        <Package>
          <Applications>
            <Application Id="Helper" Executable="Helper.exe" />
            <Application Id="App" Executable="Raycast\Raycast.exe" EntryPoint="Windows.FullTrustApplication">
            </Application>
          </Applications>
        </Package>
        "#;
        assert_eq!(extract_manifest_app_id(xml), Some("App".into()));

        let xml2 = r#"<Applications><Application Id="Raycast" Executable="bin\launcher.exe"/></Applications>"#;
        assert_eq!(extract_manifest_app_id(xml2), Some("Raycast".into()));
    }

    #[test]
    fn builds_deduplicated_exe_candidates() {
        let paths = candidate_exe_paths(
            "C:\\Users\\Alice\\AppData\\Local",
            "C:\\Program Files",
            "C:\\Program Files",
            "C:\\Program Files (x86)",
            "C:\\Users\\Alice",
        );
        assert_eq!(
            paths[0],
            PathBuf::from("C:\\Users\\Alice\\AppData\\Local\\Raycast\\Raycast.exe")
        );
        assert!(paths.contains(&PathBuf::from(
            "C:\\Users\\Alice\\AppData\\Local\\Programs\\Raycast\\Raycast.exe"
        )));
        assert_eq!(
            paths
                .iter()
                .filter(|p| p
                    .to_string_lossy()
                    .eq_ignore_ascii_case("C:\\Program Files\\Raycast\\Raycast.exe"))
                .count(),
            1
        );
    }

    #[test]
    fn validates_missing_custom_file_cleanly() {
        let fake = "C:\\__wacos_nonexistent_raycast_dir__\\Raycast.exe";
        assert_eq!(
            resolve_custom(fake),
            Some(Err(CustomError::FileNotFound(PathBuf::from(fake))))
        );
        assert_eq!(
            resolve_custom("wacos-nonexistent-proto-xyz://open"),
            Some(Err(CustomError::ProtocolNotRegistered(
                "wacos-nonexistent-proto-xyz".into()
            )))
        );
        assert_eq!(
            resolve_custom("shell:AppsFolder\\WacOS.Nonexistent_1234567890abc!App"),
            Some(Err(CustomError::PackageNotInstalled(
                "WacOS.Nonexistent_1234567890abc!App".into()
            )))
        );
        assert_eq!(resolve_custom(""), None);
    }
}
