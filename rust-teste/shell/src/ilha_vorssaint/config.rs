//! Configuração do modo Vorssaint na Ilha Dinâmica (`ilha_modo = "vorssaint"`, desligado por padrão).
use comum::windows::Win32::UI::Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW};
use comum::windows::Win32::UI::WindowsAndMessaging::{SystemParametersInfoW, SPI_GETHIGHCONTRAST};

use crate::shell;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Silhueta {
    #[default]
    Notch,
    Capsula,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum TamanhoAberto {
    Compacto,
    #[default]
    Espacoso,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Repouso {
    #[default]
    Musica,
    Bateria,
    Agentes,
    Nada,
}

#[derive(Clone, PartialEq, Debug)]
pub struct VorsConfig {
    pub ativo: bool,
    pub silhueta: Silhueta,
    pub esconder_ociosa: bool,
    pub tamanho: TamanhoAberto,
    pub circulos: bool,
    pub repouso: Repouso,
    pub abrir_passar: bool,
    pub contorno: bool,
    pub vidro: bool,
    pub alto_contraste: bool,
    pub mostrar_notificacoes: bool,
    pub mostrar_volume: bool,
    pub mostrar_copiado: bool,
    pub sons: bool,
    pub custom: comum::vorssaint::CustomSpec,
}

impl Default for VorsConfig {
    fn default() -> Self {
        Self {
            ativo: false,
            silhueta: Silhueta::Notch,
            esconder_ociosa: false,
            tamanho: TamanhoAberto::Espacoso,
            circulos: true,
            repouso: Repouso::Musica,
            abrir_passar: false,
            contorno: false,
            vidro: false,
            alto_contraste: false,
            mostrar_notificacoes: true,
            mostrar_volume: true,
            mostrar_copiado: true,
            sons: true,
            custom: comum::vorssaint::CustomSpec::default(),
        }
    }
}

pub fn modo_ativo() -> bool {
    matches!(shell::setting("ilha_modo", "wacos").as_str(), "vorssaint" | "vors" | "modular")
}

pub fn alto_contraste_windows() -> bool {
    unsafe {
        let mut hc = HIGHCONTRASTW {
            cbSize: std::mem::size_of::<HIGHCONTRASTW>() as u32,
            ..Default::default()
        };
        SystemParametersInfoW(SPI_GETHIGHCONTRAST, hc.cbSize, Some(&mut hc as *mut _ as *mut _), Default::default()).is_ok()
            && (hc.dwFlags & HCF_HIGHCONTRASTON) != Default::default()
    }
}

pub fn ler() -> VorsConfig {
    let ativo = modo_ativo();
    let estilo = shell::setting("ilha_estilo", "notch");
    let silhueta = match estilo.as_str() {
        "ilha" | "capsula" => Silhueta::Capsula,
        _ => Silhueta::Notch,
    };
    let esconder_ociosa = estilo == "notificacao";
    let tamanho = match shell::setting("ilha_vorssaint_tam", "espacoso").as_str() {
        "compacto" => TamanhoAberto::Compacto,
        _ => TamanhoAberto::Espacoso,
    };
    let repouso = match shell::setting("ilha_vorssaint_repouso", "musica").as_str() {
        "bateria" => Repouso::Bateria,
        "agentes" => Repouso::Agentes,
        "nada" => Repouso::Nada,
        _ => Repouso::Musica,
    };
    VorsConfig {
        ativo,
        silhueta,
        esconder_ociosa,
        tamanho,
        circulos: shell::setting("ilha_vorssaint_circulos", "1") != "0",
        repouso,
        abrir_passar: shell::setting("ilha_passar", "0") == "1",
        contorno: shell::setting("ilha_contorno", "0") == "1",
        vidro: shell::setting("ilha_vidro", "0") == "1",
        alto_contraste: alto_contraste_windows(),
        mostrar_notificacoes: shell::setting("ilha_notificacoes", "1") != "0",
        mostrar_volume: shell::setting("ilha_volume", "1") != "0",
        mostrar_copiado: shell::setting("ilha_copiado", "1") != "0",
        sons: shell::setting("ilha_sons", "1") != "0",
        custom: comum::vorssaint::CustomSpec::from_getter(shell::setting),
    }
}
