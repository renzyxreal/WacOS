//! WacOS Dock — a Dock-only build for Windows.
#![windows_subsystem = "windows"]

mod alertas;
#[path = "../../shell/src/anim.rs"]
mod anim;
mod apps;
mod atalhos;
mod backdrop;
mod configuracoes;
mod desempenho;
mod dock;
mod espacos;
mod foto;
mod genio;
#[path = "../../shell/src/icns.rs"]
mod icns;
mod ilha;
mod iconpicker;
mod jogo;
mod leve;
mod liquid;
mod menubar;
mod mesa;
mod missioncontrol;
mod neve;
mod notificacoes;
mod pilhas;
#[path = "../../shell/src/previa.rs"]
mod previa;
mod principal;
mod progresso;
mod revelar;
mod seletor;
mod shell;
mod spotlight;
mod ui;

/// Sair do Dock e devolver a barra de tarefas do Windows.
pub fn quit(motivo: &str) {
    principal::quit(motivo);
}

/// Reaplica a area de trabalho reservada pelo Dock.
pub fn apply_work_area() {
    principal::apply_work_area();
}

fn instala_panico() {
    std::panic::set_hook(Box::new(|info| {
        let txt = format!("{info}\n\n{}", std::backtrace::Backtrace::force_capture());
        if let Ok(exe) = std::env::current_exe() {
            let _ = std::fs::write(exe.with_file_name("dock-panico.log"), txt);
        }
    }));
}

fn main() {
    instala_panico();
    std::process::exit(principal::rodar());
}
