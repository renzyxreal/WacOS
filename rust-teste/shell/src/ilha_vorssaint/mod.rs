//! Modo Vorssaint da Ilha Dinâmica (opt-in via `ilha_modo = "vorssaint"`, desligado por padrão).
//! Implementação nativa em Rust + Direct2D + Win32, inspirada no layout e nos 16 módulos
//! do Dynamic Island do Vorssaint, reaproveitando o host de janela, SMTC, DPAPI, notificações
//! e telemetria local do WacOS sem regredir nenhum modo existente.

pub mod config;
pub mod model;
pub mod glifos;
pub mod layout;
pub mod components;
pub mod services;

use comum::Global;
use model::VorsState;

static VS: Global<Option<VorsState>> = Global::new(None);

pub fn state() -> &'static mut VorsState {
    VS.get().get_or_insert_with(VorsState::default)
}

pub fn active() -> bool {
    state().cfg.ativo || state().foto_mode.is_some()
}

pub fn wmax() -> f32 {
    layout::window_wmax(&state().cfg)
}

pub fn hmax() -> f32 {
    layout::window_hmax(&state().cfg)
}

pub fn reload() {
    let vs = state();
    let was = vs.cfg.ativo;
    vs.cfg = config::ler();
    crate::ia_uso::ilha_subscreve(vs.cfg.ativo);
    if was && !vs.cfg.ativo {
        crate::camera_previa::parar();
        crate::vigia_tela::parar();
        vs.open = false;
        vs.showing_sections = false;
        vs.notice = None;
    }
}
