//! Complemento opcional do CodexBar (`steipete/CodexBar`) para o WacOS:
//! instala sob demanda o binário oficial do CodexBarCLI a partir das releases do GitHub
//! (`https://github.com/steipete/CodexBar/releases`), conferindo o SHA-256 publicado antes
//! de aceitar, exatamente como `comum::whisper` faz para o whisper.cpp.
//!
//! No Windows, o complemento funciona por três caminhos automáticos (do mais direto ao mais universal):
//!   1. Servidor HTTP `codexbar serve` (local, WSL2, Mac na rede ou VPS), se `codexbar_url` estiver configurado.
//!   2. Executável nativo `codexbar.exe` (em `%LOCALAPPDATA%\WacOS\codexbar\` ou no `PATH`).
//!   3. Binário Linux estático (`musl`) instalado em `%LOCALAPPDATA%\WacOS\codexbar\` rodado via WSL2 (`wsl.exe`).
//!
//! Sem instalar nada, o WacOS continua lendo logs locais e o cache do T3 Code sem custo em segundo plano.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicU8, Ordering};
use std::sync::Mutex;

pub const REL: &str = "v0.87.0";
pub const RELEASES_URL: &str = "https://github.com/steipete/CodexBar/releases";

pub struct PacoteCli {
    pub id: &'static str,
    pub arquivo: &'static str,
    pub bytes: u64,
    pub sha256: &'static str,
}

pub const CLI_LINUX_X64: PacoteCli = PacoteCli {
    id: "linux-musl-x86_64",
    arquivo: "CodexBarCLI-v0.87.0-linux-musl-x86_64.tar.gz",
    bytes: 96_599_366,
    sha256: "4319da58d113f81748fb16a36f29a841d1f847106d47780367273217424428c1",
};

pub const CLI_LINUX_ARM64: PacoteCli = PacoteCli {
    id: "linux-musl-aarch64",
    arquivo: "CodexBarCLI-v0.87.0-linux-musl-aarch64.tar.gz",
    bytes: 94_526_003,
    sha256: "a2236ada3e92848e44e58e4d174ec9084eb8752b7b7845bf2d241dd5f3a76b5c",
};

pub fn pacote_atual() -> &'static PacoteCli {
    if cfg!(target_arch = "aarch64") {
        &CLI_LINUX_ARM64
    } else {
        &CLI_LINUX_X64
    }
}

pub fn pasta() -> PathBuf {
    PathBuf::from(std::env::var("LOCALAPPDATA").unwrap_or_default())
        .join("WacOS")
        .join("codexbar")
}

fn sistema(exe: &str) -> String {
    format!("{}\\System32\\{exe}", std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".into()))
}

/// Verifica se o Windows tem WSL instalado (`System32\wsl.exe`).
pub fn tem_wsl() -> bool {
    Path::new(&sistema("wsl.exe")).is_file()
}

/// Procura um `codexbar.exe` nativo na pasta do complemento ou no `PATH`.
pub fn exe_nativo() -> Option<PathBuf> {
    let local = pasta().join("codexbar.exe");
    if local.is_file() {
        return Some(local);
    }
    let path_env = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_env) {
        let c = dir.join("codexbar.exe");
        if c.is_file() {
            return Some(c);
        }
    }
    None
}

/// Procura o binário Linux extraído (`codexbar` ou `CodexBarCLI`) dentro de `%LOCALAPPDATA%\WacOS\codexbar\cli`.
pub fn bin_wsl() -> Option<PathBuf> {
    let raiz = pasta().join("cli");
    if !raiz.is_dir() {
        return None;
    }
    acha_binario(&raiz, 3)
}

fn acha_binario(dir: &Path, prof: u8) -> Option<PathBuf> {
    let rd = std::fs::read_dir(dir).ok()?;
    for e in rd.flatten() {
        let p = e.path();
        let Ok(ft) = e.file_type() else { continue };
        if ft.is_file() {
            let n = e.file_name().to_string_lossy().to_ascii_lowercase();
            if n == "codexbar" || n == "codexbar-cli" || n == "codexbarcli" {
                return Some(p);
            }
        } else if ft.is_dir() && prof > 0 {
            if let Some(hit) = acha_binario(&p, prof - 1) {
                return Some(hit);
            }
        }
    }
    None
}

/// Converte caminho do Windows (`C:\Users\...`) para caminho WSL (`/mnt/c/Users/...`).
pub fn caminho_wsl(p: &Path) -> Option<String> {
    let s = p.to_string_lossy();
    let mut chars = s.chars();
    let drive = chars.next()?;
    if !drive.is_ascii_alphabetic() || chars.next() != Some(':') {
        return None;
    }
    let resto = chars.as_str().replace('\\', "/");
    let resto = resto.trim_start_matches('/');
    Some(format!("/mnt/{}/{}", drive.to_ascii_lowercase(), resto))
}

/// Valida e normaliza uma URL de `codexbar serve` (aceita apenas `http://` ou `https://` sem espaços).
pub fn normalizar_url(raw: &str) -> Option<String> {
    let s = raw.trim().trim_end_matches('/');
    if s.is_empty() || s.len() > 240 || s.chars().any(char::is_whitespace) {
        return None;
    }
    if !(s.starts_with("http://") || s.starts_with("https://")) {
        return None;
    }
    Some(s.to_string())
}

/// Versão monotonically increasing para invalidar caches leves após instalação/remoção.
static CACHE_GEN: AtomicU64 = AtomicU64::new(1);
static INST_CACHE: Mutex<(u64, bool, bool)> = Mutex::new((0, false, false));

/// Retorna `true` se o binário oficial foi instalado ou há um `codexbar.exe` no sistema (com cache leve para UI).
pub fn instalado() -> bool {
    let g = CACHE_GEN.load(Ordering::Relaxed);
    if let Ok(c) = INST_CACHE.lock() {
        if c.0 == g {
            return c.1;
        }
    }
    let inst = exe_nativo().is_some() || bin_wsl().is_some();
    let wsl = tem_wsl();
    if let Ok(mut c) = INST_CACHE.lock() {
        *c = (g, inst, wsl);
    }
    inst
}

/// Descrição curta do transporte ativo (para Ajustes e Ilha).
pub fn resumo_transporte(url_cfg: &str) -> &'static str {
    if normalizar_url(url_cfg).is_some() {
        "CodexBar · HTTP"
    } else if exe_nativo().is_some() {
        "CodexBar · CLI"
    } else if bin_wsl().is_some() && tem_wsl() {
        "CodexBar · WSL"
    } else if bin_wsl().is_some() {
        "CodexBar (WSL)"
    } else {
        "Local + T3 Code"
    }
}

/// Executa um processo filho com limite de tempo (`timeout_ms`), encerrando-o se travar.
fn run_with_timeout(mut cmd: std::process::Command, timeout_ms: u64) -> Option<String> {
    use std::io::Read;
    use std::process::Stdio;
    cmd.stdout(Stdio::piped()).stderr(Stdio::null());
    let mut ch = cmd.spawn().ok()?;
    let mut out_pipe = ch.stdout.take()?;
    let reader = std::thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = out_pipe.read_to_end(&mut buf);
        buf
    });
    let inicio = std::time::Instant::now();
    let lim = std::time::Duration::from_millis(timeout_ms);
    loop {
        match ch.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) => {
                if inicio.elapsed() >= lim {
                    let _ = ch.kill();
                    let _ = ch.wait();
                    return None;
                }
                std::thread::sleep(std::time::Duration::from_millis(40));
            }
            Err(_) => {
                let _ = ch.kill();
                let _ = ch.wait();
                return None;
            }
        }
    }
    let bytes = reader.join().ok()?;
    let s = String::from_utf8(bytes).ok()?;
    let trim = s.trim();
    // Upstream v0.87.0 mescla provedores com sucesso em JSON válido mesmo quando um provedor falha (exit != 0).
    if trim.starts_with('[') || trim.starts_with('{') {
        Some(s)
    } else {
        None
    }
}

/// Executa o CodexBar (`serve` HTTP, `codexbar.exe` nativo ou CLI em WSL2) com timeout de 8 s e devolve `(json, origem)`.
pub fn consultar_uso_json(url_cfg: &str) -> Option<(String, &'static str)> {
    use std::os::windows::process::CommandExt;

    // 1. Endpoint HTTP `codexbar serve` configurado pelo usuário
    if let Some(base) = normalizar_url(url_cfg) {
        let ep = if base.contains("/usage") {
            base
        } else {
            format!("{base}/usage?provider=all")
        };
        let mut cmd = std::process::Command::new(sistema("curl.exe"));
        cmd.args(["-fsS", "--max-time", "4", &ep]).creation_flags(0x0800_0000);
        if let Some(s) = run_with_timeout(cmd, 6_000) {
            return Some((s, "CodexBar · HTTP"));
        }
    }

    // 2. Executável nativo `codexbar.exe` (pasta do WacOS ou PATH)
    if let Some(exe) = exe_nativo() {
        let mut cmd = std::process::Command::new(exe);
        cmd.args(["usage", "--provider", "all", "--format", "json"]).creation_flags(0x0800_0000);
        if let Some(s) = run_with_timeout(cmd, 8_000) {
            return Some((s, "CodexBar · CLI"));
        }
    }

    // 3. Binário oficial `CodexBarCLI` Linux estático via WSL2
    if tem_wsl() {
        if let Some(bin) = bin_wsl() {
            if let Some(wpath) = caminho_wsl(&bin) {
                let mut cmd = std::process::Command::new(sistema("wsl.exe"));
                cmd.args(["--exec", &wpath, "usage", "--provider", "all", "--format", "json"]).creation_flags(0x0800_0000);
                if let Some(s) = run_with_timeout(cmd, 8_000) {
                    return Some((s, "CodexBar · WSL"));
                }
            }
        }
    }

    None
}

// ================= Instalador sob demanda (mesmo protocolo do comum::whisper)
/// 0 parado, 1 baixando, 2 conferindo SHA-256, 3 erro
pub static FASE: AtomicU8 = AtomicU8::new(0);
pub static FEITO: AtomicU64 = AtomicU64::new(0);
pub static TOTAL: AtomicU64 = AtomicU64::new(0);
pub static CANCELA: AtomicBool = AtomicBool::new(false);
pub static ERRO: Mutex<String> = Mutex::new(String::new());

fn sha256(p: &Path) -> String {
    use std::os::windows::process::CommandExt;
    let Ok(o) = std::process::Command::new(sistema("certutil.exe"))
        .args(["-hashfile", &p.to_string_lossy(), "SHA256"])
        .creation_flags(0x0800_0000)
        .output()
    else {
        return String::new();
    };
    String::from_utf8_lossy(&o.stdout)
        .lines()
        .nth(1)
        .unwrap_or("")
        .chars()
        .filter(|c| c.is_ascii_hexdigit())
        .collect::<String>()
        .to_lowercase()
}

fn curl_download(url: &str, dest: &Path, bytes: u64) -> bool {
    use std::os::windows::process::CommandExt;
    let Ok(mut ch) = std::process::Command::new(sistema("curl.exe"))
        .args(["-L", "-f", "-s", "--retry", "3", "-C", "-", "-o", &dest.to_string_lossy(), url])
        .creation_flags(0x0800_0000)
        .spawn()
    else {
        return false;
    };
    loop {
        let n = std::fs::metadata(dest).map(|m| m.len()).unwrap_or(0);
        FEITO.store(n.min(bytes), Ordering::Relaxed);
        if CANCELA.load(Ordering::SeqCst) {
            let _ = ch.kill();
            let _ = ch.wait();
            return false;
        }
        match ch.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) => std::thread::sleep(std::time::Duration::from_millis(200)),
            Err(_) => return false,
        }
    }
    std::fs::metadata(dest).map(|m| m.len()).unwrap_or(0) == bytes
}

fn falha(e: &str) {
    *ERRO.lock().unwrap() = e.to_string();
    FASE.store(if CANCELA.load(Ordering::SeqCst) { 0 } else { 3 }, Ordering::SeqCst);
}

/// Baixa e verifica o pacote oficial do `CodexBarCLI` da release `REL` para `%LOCALAPPDATA%\WacOS\codexbar\cli`.
pub fn baixa(avisa: impl Fn() + Send + 'static) {
    if matches!(FASE.load(Ordering::SeqCst), 1 | 2) {
        return;
    }
    let pkg = pacote_atual();
    CANCELA.store(false, Ordering::SeqCst);
    ERRO.lock().unwrap().clear();
    FEITO.store(0, Ordering::Relaxed);
    TOTAL.store(pkg.bytes, Ordering::Relaxed);
    FASE.store(1, Ordering::SeqCst);

    std::thread::spawn(move || {
        let d = pasta();
        let _ = std::fs::create_dir_all(&d);
        let tmp = d.join(format!("{}.baixando", pkg.arquivo));
        let url = format!("https://github.com/steipete/CodexBar/releases/download/{REL}/{}", pkg.arquivo);
        if !curl_download(&url, &tmp, pkg.bytes) {
            falha("O CodexBarCLI não baixou; tente novamente (continua de onde parou)");
            avisa();
            return;
        }
        FASE.store(2, Ordering::SeqCst);
        if CANCELA.load(Ordering::SeqCst) {
            let _ = std::fs::remove_file(&tmp);
            falha("Cancelado");
            avisa();
            return;
        }
        if sha256(&tmp) != pkg.sha256 {
            let _ = std::fs::remove_file(&tmp);
            falha("O CodexBarCLI não conferiu (SHA-256)");
            avisa();
            return;
        }
        if CANCELA.load(Ordering::SeqCst) {
            let _ = std::fs::remove_file(&tmp);
            falha("Cancelado");
            avisa();
            return;
        }
        let staging = d.join("cli.staging");
        let alvo = d.join("cli");
        let _ = std::fs::remove_dir_all(&staging);
        let _ = std::fs::create_dir_all(&staging);
        let ok = {
            use std::os::windows::process::CommandExt;
            std::process::Command::new(sistema("tar.exe"))
                .args(["-xzf", &tmp.to_string_lossy(), "-C", &staging.to_string_lossy()])
                .creation_flags(0x0800_0000)
                .status()
                .is_ok_and(|s| s.success())
        };
        let _ = std::fs::remove_file(&tmp);
        if !ok || acha_binario(&staging, 3).is_none() {
            let _ = std::fs::remove_dir_all(&staging);
            falha("Não foi possível extrair o CodexBarCLI");
            avisa();
            return;
        }
        let _ = std::fs::remove_dir_all(&alvo);
        if std::fs::rename(&staging, &alvo).is_err() {
            let _ = std::fs::remove_dir_all(&staging);
            falha("Não foi possível instalar o CodexBarCLI");
            avisa();
            return;
        }
        // Garante permissão +x dentro do WSL caso o sistema de arquivos monte sem bit executável
        if tem_wsl() {
            if let Some(wpath) = bin_wsl().and_then(|p| caminho_wsl(&p)) {
                use std::os::windows::process::CommandExt;
                let _ = std::process::Command::new(sistema("wsl.exe"))
                    .args(["--exec", "chmod", "+x", &wpath])
                    .creation_flags(0x0800_0000)
                    .status();
            }
        }
        CACHE_GEN.fetch_add(1, Ordering::SeqCst);
        FASE.store(0, Ordering::SeqCst);
        avisa();
    });
}

/// Remove apenas os arquivos gerenciados do complemento CodexBar em `%LOCALAPPDATA%\WacOS\codexbar\cli`
/// (preservando um eventual `codexbar.exe` instalado manualmente pelo usuário).
pub fn remover() {
    let _ = std::fs::remove_dir_all(pasta().join("cli"));
    let _ = std::fs::remove_dir_all(pasta().join("cli.staging"));
    CACHE_GEN.fetch_add(1, Ordering::SeqCst);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_windows_paths_to_wsl_mnt() {
        assert_eq!(
            caminho_wsl(Path::new(r"C:\Users\user\AppData\Local\WacOS\codexbar\cli\codexbar")).as_deref(),
            Some("/mnt/c/Users/user/AppData/Local/WacOS/codexbar/cli/codexbar")
        );
        assert_eq!(caminho_wsl(Path::new(r"D:\Tools\codexbar")).as_deref(), Some("/mnt/d/Tools/codexbar"));
        assert_eq!(caminho_wsl(Path::new("relative/path")), None);
    }

    #[test]
    fn normalizes_and_rejects_invalid_serve_urls() {
        assert_eq!(normalizar_url("  http://127.0.0.1:8080/  ").as_deref(), Some("http://127.0.0.1:8080"));
        assert_eq!(normalizar_url("https://mac.local:9000").as_deref(), Some("https://mac.local:9000"));
        assert_eq!(normalizar_url("ftp://bad.local"), None);
        assert_eq!(normalizar_url("http://has space/usage"), None);
        assert_eq!(normalizar_url(""), None);
    }
}
