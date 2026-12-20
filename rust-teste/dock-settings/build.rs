include!("../recursos/recursos.rs");

fn main() {
    recursos();
    println!("cargo:rerun-if-changed=assets/dock-settings.ico");
    println!("cargo:rerun-if-changed=dock-settings.rc");
    if std::env::var_os("WACOS_RES").is_some_and(|root| {
        std::path::Path::new(&root)
            .join("WacOSDockSettings.res")
            .is_file()
    }) {
        return;
    }
    let out = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap()).join("dock-settings.res");
    let sdk = std::env::var_os("ProgramFiles(x86)")
        .map(std::path::PathBuf::from)
        .and_then(|root| std::fs::read_dir(root.join("Windows Kits/10/bin")).ok())
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .map(|dir| dir.path().join("x64/rc.exe"))
        .filter(|rc| rc.is_file())
        .max();
    let rc = sdk.unwrap_or_else(|| "rc.exe".into());
    let ok = std::process::Command::new(rc)
        .args(["/nologo", "/fo"])
        .arg(&out)
        .arg("dock-settings.rc")
        .status()
        .is_ok_and(|s| s.success());
    if !ok {
        println!("cargo:warning=rc.exe unavailable: Dock Settings built without an exe icon");
        return;
    }
    println!("cargo:rustc-link-arg-bin=WacOSDockSettings={}", out.display());
}
