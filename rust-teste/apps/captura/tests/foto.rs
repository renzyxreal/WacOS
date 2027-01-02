//! Só as cenas sintéticas da Captura, com preferências isoladas.
use comum::windows::Win32::Storage::FileSystem::{FILE_SHARE_DELETE, FILE_SHARE_READ};
use std::fs;
use std::os::windows::fs::OpenOptionsExt;
use std::process::Command;

#[test]
fn foto_liquida_termina_depois_de_gravar_e_sinaliza_erros() {
    // O erro ocorria ao encerrar o processo, depois de salvar um PNG válido.
    let agora = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap();
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("foto-{}-{}", std::process::id(), agora.as_nanos()));
    fs::create_dir(&dir).unwrap();
    let shell = dir.join("Shell");
    fs::create_dir(&shell).unwrap();
    fs::write(shell.join("ajustes.txt"), "liquid_glass=1\nvidro_animacoes=1\n").unwrap();
    let render = |flag: &str, nome: &str| {
        Command::new(env!("CARGO_BIN_EXE_WacOSScreenshot"))
            .env("APPDATA", &dir)
            .env("LOCALAPPDATA", &dir)
            .arg(flag)
            .arg(dir.join(nome))
            .args(["--estilo", "tahoe"])
            .output()
            .unwrap()
    };
    let out = render("--foto", "barra.png");
    assert!(out.status.success(), "{out:?}");
    let foto = dir.join("barra.png");
    let anterior = fs::read(&foto).unwrap();
    assert!(anterior.starts_with(b"\x89PNG\r\n\x1a\n"));
    for flag in ["--foto", "--foto-sombra"] {
        let err = render(flag, "barra.png/impossivel.png");
        assert_eq!(err.status.code(), Some(1), "{err:?}");
    }
    // Abertura para gravar negada, mas remoção permitida. Uma falha ao
    // abrir a saída não pode apagar uma foto que já existia.
    let leitor = fs::OpenOptions::new()
        .read(true)
        .share_mode((FILE_SHARE_READ | FILE_SHARE_DELETE).0)
        .open(&foto)
        .unwrap();
    let err = render("--foto-sombra", "barra.png");
    assert_eq!(err.status.code(), Some(1), "{err:?}");
    drop(leitor);
    assert!(fs::read(foto).unwrap() == anterior);
    fs::remove_dir_all(dir).unwrap();
}
