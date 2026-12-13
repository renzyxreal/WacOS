//! Esquema compartilhado de personalização avançada do modo Vorssaint na Ilha Dinâmica.
//! Única fonte de verdade entre `wacos-shell` e `wacos-ajustes` para:
//! - Ações e visibilidade dos 5 círculos de acesso rápido
//! - Ordem e visibilidade dos 16 módulos da Galeria de Seções
//! - Dimensões e proporções do Notch (largura, altura, raio, ombro, largura fechada) com limites seguros por monitor/DPI
//! - Velocidade de animação e curva de easing (sempre respeitando Reduzir Movimento)
//! - Compatibilidade retroativa com configurações antigas e restauração de padrões.

pub mod keys {
    pub const ESTILO: &str = "ilha_estilo";
    pub const TAMANHO: &str = "ilha_vorssaint_tam";
    pub const CIRCULOS: &str = "ilha_vorssaint_circulos";
    pub const REPOUSO: &str = "ilha_vorssaint_repouso";
    pub const PASSAR: &str = "ilha_passar";
    pub const DESVIO_Y: &str = "ilha_desvio_y";
    pub const ESCALA: &str = "ilha_escala";
    pub const CONTORNO: &str = "ilha_contorno";
    pub const VIDRO: &str = "ilha_vidro";
    pub const CIRCULO_ACOES: &str = "ilha_vorssaint_circulo_acoes";
    pub const CIRCULO_VIS: &str = "ilha_vorssaint_circulo_vis";
    pub const MODULOS_ORDEM: &str = "ilha_vorssaint_modulos_ordem";
    pub const MODULOS_OCULTOS: &str = "ilha_vorssaint_modulos_ocultos";
    pub const LARGURA_PCT: &str = "ilha_vorssaint_largura_pct";
    pub const ALTURA_PCT: &str = "ilha_vorssaint_altura_pct";
    pub const RAIO: &str = "ilha_vorssaint_raio";
    pub const OMBRO: &str = "ilha_vorssaint_ombro";
    pub const LARGURA_FECHADA: &str = "ilha_vorssaint_largura_fechada";
    pub const ANIM_VEL: &str = "ilha_vorssaint_anim_vel";
    pub const EASING: &str = "ilha_vorssaint_easing";
}

// Limites seguros de proporções e animação
pub const MIN_WIDTH_PCT: i32 = 80;
pub const MAX_WIDTH_PCT: i32 = 125;
pub const DEF_WIDTH_PCT: i32 = 100;

pub const MIN_HEIGHT_PCT: i32 = 85;
pub const MAX_HEIGHT_PCT: i32 = 120;
pub const DEF_HEIGHT_PCT: i32 = 100;

pub const MIN_CORNER_RADIUS: f32 = 12.0;
pub const MAX_CORNER_RADIUS: f32 = 36.0;
pub const DEF_CORNER_RADIUS: f32 = 28.0;

pub const MIN_SHOULDER_WIDTH: f32 = 6.0;
pub const MAX_SHOULDER_WIDTH: f32 = 22.0;
pub const DEF_SHOULDER_WIDTH: f32 = 14.0;

pub const MIN_CLOSED_DELTA: f32 = -24.0;
pub const MAX_CLOSED_DELTA: f32 = 64.0;
pub const DEF_CLOSED_DELTA: f32 = 0.0;

pub const MIN_ANIM_SPEED_PCT: i32 = 50;
pub const MAX_ANIM_SPEED_PCT: i32 = 200;
pub const DEF_ANIM_SPEED_PCT: i32 = 100;

pub const MODULE_COUNT: usize = 16;
pub const CIRCLE_SLOTS: usize = 5;

#[derive(Clone, Copy, Debug)]
pub struct ModuleMeta {
    pub index: usize,
    pub id: &'static str,
    pub title_pt: &'static str,
    pub key: char,
    pub symbol: &'static str,
    pub glyph: u16,
    pub accent_rgb: u32,
}

/// Metadados canônicos dos 16 módulos da Galeria de Seções (na ordem padrão original).
pub const MODULES: [ModuleMeta; MODULE_COUNT] = [
    ModuleMeta { index: 0, id: "controls", title_pt: "Controles", key: 'C', symbol: "slider.horizontal.3", glyph: 0xE9E9, accent_rgb: 0xFFFFFF },
    ModuleMeta { index: 1, id: "mixer", title_pt: "Mixer", key: 'V', symbol: "speaker.wave.2", glyph: 0xE767, accent_rgb: 0xFFFFFF },
    ModuleMeta { index: 2, id: "music", title_pt: "Música", key: 'M', symbol: "music.note", glyph: 0xE8D6, accent_rgb: 0xFF2D55 },
    ModuleMeta { index: 3, id: "clipboard", title_pt: "Transferência", key: 'B', symbol: "doc.on.clipboard", glyph: 0xE77F, accent_rgb: 0xFFFFFF },
    ModuleMeta { index: 4, id: "captures", title_pt: "Capturas", key: 'S', symbol: "camera.viewfinder", glyph: 0xE722, accent_rgb: 0xFFFFFF },
    ModuleMeta { index: 5, id: "files", title_pt: "Arquivos", key: 'F', symbol: "tray.and.arrow.down", glyph: 0xE8B7, accent_rgb: 0xFFFFFF },
    ModuleMeta { index: 6, id: "system", title_pt: "Sistema", key: 'I', symbol: "gauge.medium", glyph: 0xE9D9, accent_rgb: 0xFFFFFF },
    ModuleMeta { index: 7, id: "tools", title_pt: "Ferramentas", key: 'T', symbol: "wand.and.stars", glyph: 0xE90F, accent_rgb: 0xFFFFFF },
    ModuleMeta { index: 8, id: "calendar", title_pt: "Calendário", key: 'A', symbol: "calendar", glyph: 0xE787, accent_rgb: 0xFF3B30 },
    ModuleMeta { index: 9, id: "notifications", title_pt: "Notificações", key: 'N', symbol: "bell", glyph: 0xEA8F, accent_rgb: 0xFFFFFF },
    ModuleMeta { index: 10, id: "timer", title_pt: "Timer", key: 'R', symbol: "timer", glyph: 0xE916, accent_rgb: 0xFF9500 },
    ModuleMeta { index: 11, id: "camera", title_pt: "Câmera", key: 'W', symbol: "web.camera", glyph: 0xE714, accent_rgb: 0xFFFFFF },
    ModuleMeta { index: 12, id: "downloads", title_pt: "Downloads", key: 'D', symbol: "arrow.down.circle", glyph: 0xE896, accent_rgb: 0xFFFFFF },
    ModuleMeta { index: 13, id: "scratchpad", title_pt: "Bloco Rápido", key: 'P', symbol: "note.text", glyph: 0xE70B, accent_rgb: 0xFFFFFF },
    ModuleMeta { index: 14, id: "agents", title_pt: "Agentes", key: 'G', symbol: "sparkles", glyph: 0xE945, accent_rgb: 0xA882FF },
    ModuleMeta { index: 15, id: "watch", title_pt: "Vigia", key: 'O', symbol: "eye", glyph: 0xE890, accent_rgb: 0xAF52DE },
];

pub fn module_index_by_id(id: &str) -> Option<usize> {
    let k = id.trim().to_ascii_lowercase();
    MODULES.iter().position(|m| m.id == k)
}

/// Rótulos (chaves pt-BR traduzidas via `tr`) dos 5 slots dos círculos rápidos.
pub const SLOT_LABELS_PT: [&str; CIRCLE_SLOTS] = [
    "Esquerda superior",
    "Esquerda inferior",
    "Direita superior",
    "Direita inferior",
    "Base central",
];

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum CircleAction {
    Sections,
    Timer,
    Settings,
    Mixer,
    Music,
    Controls,
    Clipboard,
    Captures,
    Files,
    System,
    Tools,
    Calendar,
    Notifications,
    Camera,
    Downloads,
    Scratchpad,
    Agents,
    Watch,
    Pin,
    KeepAwake,
    MicMute,
    ScreenshotArea,
}

impl CircleAction {
    pub const ALL: [Self; 22] = [
        Self::Sections,
        Self::Timer,
        Self::Settings,
        Self::Mixer,
        Self::Music,
        Self::Controls,
        Self::Clipboard,
        Self::Captures,
        Self::Files,
        Self::System,
        Self::Tools,
        Self::Calendar,
        Self::Notifications,
        Self::Camera,
        Self::Downloads,
        Self::Scratchpad,
        Self::Agents,
        Self::Watch,
        Self::Pin,
        Self::KeepAwake,
        Self::MicMute,
        Self::ScreenshotArea,
    ];

    pub const fn id(self) -> &'static str {
        match self {
            Self::Sections => "secoes",
            Self::Timer => "timer",
            Self::Settings => "ajustes",
            Self::Mixer => "mixer",
            Self::Music => "musica",
            Self::Controls => "controls",
            Self::Clipboard => "clipboard",
            Self::Captures => "captures",
            Self::Files => "files",
            Self::System => "system",
            Self::Tools => "tools",
            Self::Calendar => "calendar",
            Self::Notifications => "notifications",
            Self::Camera => "camera",
            Self::Downloads => "downloads",
            Self::Scratchpad => "scratchpad",
            Self::Agents => "agents",
            Self::Watch => "watch",
            Self::Pin => "fixar",
            Self::KeepAwake => "acordado",
            Self::MicMute => "mudo_mic",
            Self::ScreenshotArea => "captura_area",
        }
    }

    pub fn from_id(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "secoes" | "sections" | "gallery" | "explorar" => Some(Self::Sections),
            "timer" => Some(Self::Timer),
            "ajustes" | "settings" => Some(Self::Settings),
            "mixer" => Some(Self::Mixer),
            "musica" | "music" => Some(Self::Music),
            "controls" | "controles" => Some(Self::Controls),
            "clipboard" | "transferencia" => Some(Self::Clipboard),
            "captures" | "capturas" => Some(Self::Captures),
            "files" | "arquivos" => Some(Self::Files),
            "system" | "sistema" => Some(Self::System),
            "tools" | "ferramentas" => Some(Self::Tools),
            "calendar" | "calendario" => Some(Self::Calendar),
            "notifications" | "notificacoes" => Some(Self::Notifications),
            "camera" => Some(Self::Camera),
            "downloads" => Some(Self::Downloads),
            "scratchpad" | "notas" => Some(Self::Scratchpad),
            "agents" | "agentes" => Some(Self::Agents),
            "watch" | "vigia" => Some(Self::Watch),
            "fixar" | "pin" => Some(Self::Pin),
            "acordado" | "keep_awake" | "keepawake" => Some(Self::KeepAwake),
            "mudo_mic" | "mic_mute" | "mic" => Some(Self::MicMute),
            "captura_area" | "screenshot" | "snip" => Some(Self::ScreenshotArea),
            _ => None,
        }
    }

    pub const fn label_pt(self) -> &'static str {
        match self {
            Self::Sections => "Seções",
            Self::Timer => "Timer",
            Self::Settings => "Ajustes da Ilha",
            Self::Mixer => "Mixer",
            Self::Music => "Música",
            Self::Controls => "Controles",
            Self::Clipboard => "Transferência",
            Self::Captures => "Capturas",
            Self::Files => "Arquivos",
            Self::System => "Sistema",
            Self::Tools => "Ferramentas",
            Self::Calendar => "Calendário",
            Self::Notifications => "Notificações",
            Self::Camera => "Câmera",
            Self::Downloads => "Downloads",
            Self::Scratchpad => "Bloco Rápido",
            Self::Agents => "Agentes",
            Self::Watch => "Vigia",
            Self::Pin => "Fixar / Desafixar",
            Self::KeepAwake => "Manter Acordado",
            Self::MicMute => "Silenciar Microfone",
            Self::ScreenshotArea => "Capturar Área",
        }
    }

    pub const fn symbol(self, showing_sections: bool) -> &'static str {
        match self {
            Self::Sections => if showing_sections { "arrow.uturn.backward" } else { "square.grid.2x2" },
            Self::Timer => "timer",
            Self::Settings => "gearshape",
            Self::Mixer => "speaker.wave.2",
            Self::Music => "music.note",
            Self::Controls => "slider.horizontal.3",
            Self::Clipboard => "doc.on.clipboard",
            Self::Captures => "camera.viewfinder",
            Self::Files => "tray.and.arrow.down",
            Self::System => "gauge.medium",
            Self::Tools => "wand.and.stars",
            Self::Calendar => "calendar",
            Self::Notifications => "bell",
            Self::Camera => "web.camera",
            Self::Downloads => "arrow.down.circle",
            Self::Scratchpad => "note.text",
            Self::Agents => "sparkles",
            Self::Watch => "eye",
            Self::Pin => "pin",
            Self::KeepAwake => "cup.and.saucer.fill",
            Self::MicMute => "mic.fill",
            Self::ScreenshotArea => "camera.viewfinder",
        }
    }

    pub const fn glyph(self) -> u16 {
        match self {
            Self::Sections => 0xF0E2,
            Self::Timer => 0xE916,
            Self::Settings => 0xE713,
            Self::Mixer => 0xE767,
            Self::Music => 0xE8D6,
            Self::Controls => 0xE9E9,
            Self::Clipboard => 0xE77F,
            Self::Captures => 0xE722,
            Self::Files => 0xE8B7,
            Self::System => 0xE9D9,
            Self::Tools => 0xE90F,
            Self::Calendar => 0xE787,
            Self::Notifications => 0xEA8F,
            Self::Camera => 0xE714,
            Self::Downloads => 0xE896,
            Self::Scratchpad => 0xE70B,
            Self::Agents => 0xE945,
            Self::Watch => 0xE890,
            Self::Pin => 0xE718,
            Self::KeepAwake => 0xE706,
            Self::MicMute => 0xE720,
            Self::ScreenshotArea => 0xE722,
        }
    }

    pub const fn accent_rgb(self) -> u32 {
        match self {
            Self::Timer => 0xFF9500,
            Self::Music => 0xFF2D55,
            Self::Calendar => 0xFF3B30,
            Self::Agents => 0xA882FF,
            Self::Watch => 0xAF52DE,
            Self::KeepAwake => 0xFFCC00,
            Self::MicMute => 0xFF453A,
            _ => 0xFFFFFF,
        }
    }

    /// Índice de módulo correspondente em `MODULES` (0..16), se a ação abrir um módulo.
    pub const fn module_index(self) -> Option<usize> {
        match self {
            Self::Controls => Some(0),
            Self::Mixer => Some(1),
            Self::Music => Some(2),
            Self::Clipboard => Some(3),
            Self::Captures => Some(4),
            Self::Files => Some(5),
            Self::System => Some(6),
            Self::Tools => Some(7),
            Self::Calendar => Some(8),
            Self::Notifications => Some(9),
            Self::Timer => Some(10),
            Self::Camera => Some(11),
            Self::Downloads => Some(12),
            Self::Scratchpad => Some(13),
            Self::Agents => Some(14),
            Self::Watch => Some(15),
            _ => None,
        }
    }
}

pub const DEFAULT_CIRCLE_ACTIONS: [CircleAction; CIRCLE_SLOTS] = [
    CircleAction::Sections,
    CircleAction::Timer,
    CircleAction::Settings,
    CircleAction::Mixer,
    CircleAction::Music,
];

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum EasingPreset {
    #[default]
    Elastico,
    Suave,
    Rapido,
    Minimal,
}

impl EasingPreset {
    pub const ALL: [Self; 4] = [Self::Elastico, Self::Suave, Self::Rapido, Self::Minimal];

    pub const fn id(self) -> &'static str {
        match self {
            Self::Elastico => "elastico",
            Self::Suave => "suave",
            Self::Rapido => "rapido",
            Self::Minimal => "minimal",
        }
    }

    pub fn from_id(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "suave" | "smooth" => Self::Suave,
            "rapido" | "snappy" | "fast" => Self::Rapido,
            "minimal" | "linear" | "crisp" => Self::Minimal,
            _ => Self::Elastico,
        }
    }

    pub const fn label_pt(self) -> &'static str {
        match self {
            Self::Elastico => "Elástico (Vorssaint)",
            Self::Suave => "Suave (sem rebote)",
            Self::Rapido => "Rápido (ágil)",
            Self::Minimal => "Minimal (direto)",
        }
    }

    pub const fn index(self) -> i32 {
        match self {
            Self::Elastico => 0,
            Self::Suave => 1,
            Self::Rapido => 2,
            Self::Minimal => 3,
        }
    }

    pub const fn from_index(i: i32) -> Self {
        match i {
            1 => Self::Suave,
            2 => Self::Rapido,
            3 => Self::Minimal,
            _ => Self::Elastico,
        }
    }

    /// Parâmetros `(duração_seg, rebote)` ajustados por velocidade (`50..200`) e `reduce_motion`.
    pub fn spring_w(self, opening: bool, speed_pct: i32, reduce_motion: bool) -> (f32, f32) {
        if reduce_motion {
            return (0.14, 0.0);
        }
        let sp = (speed_pct.clamp(MIN_ANIM_SPEED_PCT, MAX_ANIM_SPEED_PCT) as f32) / 100.0;
        let (base_d, b) = match (self, opening) {
            (Self::Elastico, true) => (0.42, 0.20),
            (Self::Elastico, false) => (0.28, 0.04),
            (Self::Suave, true) => (0.40, 0.0),
            (Self::Suave, false) => (0.28, 0.0),
            (Self::Rapido, true) => (0.28, 0.14),
            (Self::Rapido, false) => (0.20, 0.0),
            (Self::Minimal, true) => (0.22, 0.0),
            (Self::Minimal, false) => (0.17, 0.0),
        };
        ((base_d / sp).clamp(0.11, 0.85), b)
    }

    pub fn spring_h(self, opening: bool, speed_pct: i32, reduce_motion: bool) -> (f32, f32) {
        if reduce_motion {
            return (0.14, 0.0);
        }
        let sp = (speed_pct.clamp(MIN_ANIM_SPEED_PCT, MAX_ANIM_SPEED_PCT) as f32) / 100.0;
        let (base_d, b) = match (self, opening) {
            (Self::Elastico, true) => (0.38, 0.18),
            (Self::Elastico, false) => (0.26, 0.03),
            (Self::Suave, true) => (0.36, 0.0),
            (Self::Suave, false) => (0.26, 0.0),
            (Self::Rapido, true) => (0.25, 0.12),
            (Self::Rapido, false) => (0.18, 0.0),
            (Self::Minimal, true) => (0.20, 0.0),
            (Self::Minimal, false) => (0.16, 0.0),
        };
        ((base_d / sp).clamp(0.10, 0.80), b)
    }

    pub fn spring_circles(self, opening: bool, speed_pct: i32, reduce_motion: bool) -> (f32, f32) {
        if reduce_motion {
            return (0.12, 0.0);
        }
        let sp = (speed_pct.clamp(MIN_ANIM_SPEED_PCT, MAX_ANIM_SPEED_PCT) as f32) / 100.0;
        let (base_d, b) = match (self, opening) {
            (Self::Elastico, true) => (0.36, 0.16),
            (Self::Elastico, false) => (0.18, 0.0),
            (Self::Suave, true) => (0.34, 0.0),
            (Self::Suave, false) => (0.18, 0.0),
            (Self::Rapido, true) => (0.24, 0.10),
            (Self::Rapido, false) => (0.14, 0.0),
            (Self::Minimal, true) => (0.18, 0.0),
            (Self::Minimal, false) => (0.13, 0.0),
        };
        ((base_d / sp).clamp(0.09, 0.72), b)
    }

    pub fn open_reveal_ms(self, speed_pct: i32, reduce_motion: bool) -> f64 {
        if reduce_motion {
            return 0.0;
        }
        let sp = (speed_pct.clamp(MIN_ANIM_SPEED_PCT, MAX_ANIM_SPEED_PCT) as f64) / 100.0;
        let base = match self {
            Self::Elastico => 420.0,
            Self::Suave => 380.0,
            Self::Rapido => 280.0,
            Self::Minimal => 200.0,
        };
        (base / sp).clamp(90.0, 840.0)
    }

    pub fn page_glide_ms(self, speed_pct: i32, reduce_motion: bool) -> f64 {
        if reduce_motion {
            return 0.0;
        }
        let sp = (speed_pct.clamp(MIN_ANIM_SPEED_PCT, MAX_ANIM_SPEED_PCT) as f64) / 100.0;
        let base = match self {
            Self::Elastico => 220.0,
            Self::Suave => 210.0,
            Self::Rapido => 160.0,
            Self::Minimal => 120.0,
        };
        (base / sp).clamp(60.0, 440.0)
    }

    pub fn hover_tau(self, speed_pct: i32) -> f32 {
        let sp = (speed_pct.clamp(MIN_ANIM_SPEED_PCT, MAX_ANIM_SPEED_PCT) as f32) / 100.0;
        let base = match self {
            Self::Elastico => 0.065,
            Self::Suave => 0.075,
            Self::Rapido => 0.045,
            Self::Minimal => 0.035,
        };
        (base / sp).clamp(0.02, 0.16)
    }

    /// Curva de easing 0..1 para transições de conteúdo/hover.
    pub fn curve(self, t: f32) -> f32 {
        let x = t.clamp(0.0, 1.0);
        let u = 1.0 - x;
        match self {
            Self::Elastico => 1.0 - u * u * u * u,
            Self::Suave => 1.0 - u * u * u,
            Self::Rapido => 1.0 - u.powi(5),
            Self::Minimal => 1.0 - u * u,
        }
    }
}

#[derive(Clone, PartialEq, Debug)]
pub struct CustomSpec {
    pub circle_actions: [CircleAction; CIRCLE_SLOTS],
    pub circle_visible: [bool; CIRCLE_SLOTS],
    pub module_order: [usize; MODULE_COUNT],
    pub module_hidden: [bool; MODULE_COUNT],
    pub open_width_pct: i32,
    pub open_height_pct: i32,
    pub corner_radius: f32,
    pub shoulder_width: f32,
    pub closed_width_delta: f32,
    pub anim_speed_pct: i32,
    pub easing: EasingPreset,
}

impl Default for CustomSpec {
    fn default() -> Self {
        Self {
            circle_actions: DEFAULT_CIRCLE_ACTIONS,
            circle_visible: [true; CIRCLE_SLOTS],
            module_order: [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15],
            module_hidden: [false; MODULE_COUNT],
            open_width_pct: DEF_WIDTH_PCT,
            open_height_pct: DEF_HEIGHT_PCT,
            corner_radius: DEF_CORNER_RADIUS,
            shoulder_width: DEF_SHOULDER_WIDTH,
            closed_width_delta: DEF_CLOSED_DELTA,
            anim_speed_pct: DEF_ANIM_SPEED_PCT,
            easing: EasingPreset::Elastico,
        }
    }
}

impl CustomSpec {
    /// Lê toda a personalização avançada com fallback retrocompatível e validação segura.
    pub fn from_getter<F>(mut get: F) -> Self
    where
        F: FnMut(&str, &str) -> String,
    {
        let mut s = Self::default();

        // 1. Ações dos 5 círculos rápidos
        let raw_actions = get(keys::CIRCULO_ACOES, "");
        if !raw_actions.trim().is_empty() {
            for (i, part) in raw_actions.split(',').take(CIRCLE_SLOTS).enumerate() {
                if let Some(act) = CircleAction::from_id(part) {
                    s.circle_actions[i] = act;
                }
            }
        }

        // 2. Visibilidade individual dos 5 círculos rápidos
        let raw_vis = get(keys::CIRCULO_VIS, "");
        if !raw_vis.trim().is_empty() {
            for (i, part) in raw_vis.split(',').take(CIRCLE_SLOTS).enumerate() {
                let t = part.trim();
                if t == "0" || t.eq_ignore_ascii_case("false") || t.eq_ignore_ascii_case("off") {
                    s.circle_visible[i] = false;
                } else if t == "1" || t.eq_ignore_ascii_case("true") || t.eq_ignore_ascii_case("on") {
                    s.circle_visible[i] = true;
                }
            }
        }

        // 3. Ordem dos 16 módulos (deduplica e completa automaticamente qualquer módulo ausente/novo)
        let raw_ord = get(keys::MODULOS_ORDEM, "");
        s.module_order = parse_module_order(&raw_ord);

        // 4. Módulos ocultos (garante que ao menos 1 módulo fique visível)
        let raw_hid = get(keys::MODULOS_OCULTOS, "");
        s.module_hidden = parse_module_hidden(&raw_hid);

        // 5. Dimensões, proporções do Notch e animação (todos em faixas seguras)
        s.open_width_pct = get(keys::LARGURA_PCT, "100")
            .trim()
            .parse::<i32>()
            .unwrap_or(DEF_WIDTH_PCT)
            .clamp(MIN_WIDTH_PCT, MAX_WIDTH_PCT);
        s.open_height_pct = get(keys::ALTURA_PCT, "100")
            .trim()
            .parse::<i32>()
            .unwrap_or(DEF_HEIGHT_PCT)
            .clamp(MIN_HEIGHT_PCT, MAX_HEIGHT_PCT);
        s.corner_radius = get(keys::RAIO, "28")
            .trim()
            .parse::<f32>()
            .ok()
            .filter(|v| v.is_finite())
            .unwrap_or(DEF_CORNER_RADIUS)
            .clamp(MIN_CORNER_RADIUS, MAX_CORNER_RADIUS);
        s.shoulder_width = get(keys::OMBRO, "14")
            .trim()
            .parse::<f32>()
            .ok()
            .filter(|v| v.is_finite())
            .unwrap_or(DEF_SHOULDER_WIDTH)
            .clamp(MIN_SHOULDER_WIDTH, MAX_SHOULDER_WIDTH);
        s.closed_width_delta = get(keys::LARGURA_FECHADA, "0")
            .trim()
            .parse::<f32>()
            .ok()
            .filter(|v| v.is_finite())
            .unwrap_or(DEF_CLOSED_DELTA)
            .clamp(MIN_CLOSED_DELTA, MAX_CLOSED_DELTA);
        s.anim_speed_pct = get(keys::ANIM_VEL, "100")
            .trim()
            .parse::<i32>()
            .unwrap_or(DEF_ANIM_SPEED_PCT)
            .clamp(MIN_ANIM_SPEED_PCT, MAX_ANIM_SPEED_PCT);
        s.easing = EasingPreset::from_id(&get(keys::EASING, "elastico"));

        s
    }

    pub fn visible_modules(&self) -> Vec<usize> {
        let mut out: Vec<usize> = self
            .module_order
            .iter()
            .copied()
            .filter(|&idx| idx < MODULE_COUNT && !self.module_hidden[idx])
            .collect();
        if out.is_empty() {
            out.push(self.module_order[0]);
        }
        out
    }

    pub fn visible_count(&self) -> usize {
        self.module_hidden.iter().filter(|&&h| !h).count()
    }

    pub fn is_module_visible(&self, idx: usize) -> bool {
        idx < MODULE_COUNT && !self.module_hidden[idx]
    }

    pub fn has_left_circles(&self, master_on: bool) -> bool {
        master_on && (self.circle_visible[0] || self.circle_visible[1])
    }

    pub fn has_right_circles(&self, master_on: bool) -> bool {
        master_on && (self.circle_visible[2] || self.circle_visible[3])
    }

    pub fn has_bottom_circle(&self, master_on: bool) -> bool {
        master_on && self.circle_visible[4]
    }

    pub fn any_circle_visible(&self, master_on: bool) -> bool {
        master_on && self.circle_visible.iter().any(|&v| v)
    }

    pub fn has_sections_circle(&self, master_on: bool) -> bool {
        master_on
            && (0..CIRCLE_SLOTS).any(|i| self.circle_visible[i] && self.circle_actions[i] == CircleAction::Sections)
    }

    /// Aplica escala de largura/altura com limites seguros em relação às dimensões lógicas do monitor (já divididas por DPI).
    pub fn clamp_open_size(
        &self,
        base_body_w: f32,
        base_h: f32,
        notch_extra_w: f32,
        mon_w_pt: f32,
        mon_h_pt: f32,
        has_side_circles: bool,
        has_bottom_circle: bool,
    ) -> (f32, f32) {
        let wf = self.open_width_pct as f32 / 100.0;
        let hf = self.open_height_pct as f32 / 100.0;
        let side_reserve = if has_side_circles { 2.0 * 72.0 } else { 24.0 };
        let bottom_reserve = if has_bottom_circle { 78.0 } else { 24.0 };
        let max_surf_w = (mon_w_pt - side_reserve - 24.0).max(340.0);
        let max_surf_h = ((mon_h_pt * 0.78) - bottom_reserve).max(200.0);

        let scaled_body_w = (base_body_w * wf).clamp(320.0, (max_surf_w - notch_extra_w).max(320.0));
        let final_w = (scaled_body_w + notch_extra_w).min(max_surf_w);
        let final_h = (base_h * hf).clamp(136.0, max_surf_h);
        (final_w, final_h)
    }

    /// Aplica ajuste de largura no estado fechado respeitando largura mínima e monitor atual.
    pub fn clamp_closed_width(&self, base_w: f32, mon_w_pt: f32) -> f32 {
        let max_w = (mon_w_pt - 48.0).max(220.0);
        (base_w + self.closed_width_delta).clamp(108.0, max_w)
    }

    pub fn serialize_circle_actions(&self) -> String {
        self.circle_actions.iter().map(|a| a.id()).collect::<Vec<_>>().join(",")
    }

    pub fn serialize_circle_vis(&self) -> String {
        self.circle_visible
            .iter()
            .map(|&v| if v { "1" } else { "0" })
            .collect::<Vec<_>>()
            .join(",")
    }

    pub fn serialize_module_order(&self) -> String {
        self.module_order
            .iter()
            .filter_map(|&idx| MODULES.get(idx).map(|m| m.id))
            .collect::<Vec<_>>()
            .join(",")
    }

    pub fn serialize_module_hidden(&self) -> String {
        MODULES
            .iter()
            .filter(|m| self.module_hidden[m.index])
            .map(|m| m.id)
            .collect::<Vec<_>>()
            .join(",")
    }
}

pub fn parse_module_order(raw: &str) -> [usize; MODULE_COUNT] {
    let mut out = [0usize; MODULE_COUNT];
    let mut seen = [false; MODULE_COUNT];
    let mut n = 0usize;
    for part in raw.split(',') {
        if let Some(idx) = module_index_by_id(part) {
            if !seen[idx] {
                seen[idx] = true;
                out[n] = idx;
                n += 1;
            }
        }
    }
    for idx in 0..MODULE_COUNT {
        if !seen[idx] {
            out[n] = idx;
            n += 1;
        }
    }
    out
}

pub fn parse_module_hidden(raw: &str) -> [bool; MODULE_COUNT] {
    let mut hid = [false; MODULE_COUNT];
    for part in raw.split(',') {
        if let Some(idx) = module_index_by_id(part) {
            hid[idx] = true;
        }
    }
    // Segurança: nunca permite ocultar todos os 16 módulos
    if hid.iter().all(|&h| h) {
        hid[0] = false;
    }
    hid
}

/// Move a posição `pos` na ordem dos módulos um passo para cima (`-1`) ou baixo (`+1`).
pub fn move_module_order(order: &mut [usize; MODULE_COUNT], pos: usize, delta: i32) -> bool {
    let target = pos as i32 + delta;
    if pos >= MODULE_COUNT || target < 0 || target as usize >= MODULE_COUNT {
        return false;
    }
    order.swap(pos, target as usize);
    true
}

/// Todos os pares chave/valor padrão para "Restaurar padrões" do modo Vorssaint.
pub const RESET_DEFAULTS: &[(&str, &str)] = &[
    (keys::ESTILO, "notch"),
    (keys::TAMANHO, "espacoso"),
    (keys::CIRCULOS, "1"),
    (keys::REPOUSO, "musica"),
    (keys::PASSAR, "0"),
    (keys::DESVIO_Y, "0"),
    (keys::ESCALA, "100"),
    (keys::CONTORNO, "0"),
    (keys::VIDRO, "0"),
    (keys::CIRCULO_ACOES, "secoes,timer,ajustes,mixer,musica"),
    (keys::CIRCULO_VIS, "1,1,1,1,1"),
    (
        keys::MODULOS_ORDEM,
        "controls,mixer,music,clipboard,captures,files,system,tools,calendar,notifications,timer,camera,downloads,scratchpad,agents,watch",
    ),
    (keys::MODULOS_OCULTOS, ""),
    (keys::LARGURA_PCT, "100"),
    (keys::ALTURA_PCT, "100"),
    (keys::RAIO, "28"),
    (keys::OMBRO, "14"),
    (keys::LARGURA_FECHADA, "0"),
    (keys::ANIM_VEL, "100"),
    (keys::EASING, "elastico"),
];

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    #[test]
    fn empty_or_legacy_config_preserves_exact_defaults() {
        let spec = CustomSpec::from_getter(|_, def| def.to_string());
        assert_eq!(spec, CustomSpec::default());
        assert_eq!(spec.circle_actions, DEFAULT_CIRCLE_ACTIONS);
        assert_eq!(spec.circle_visible, [true; 5]);
        assert_eq!(spec.visible_modules().len(), 16);
        assert_eq!(spec.open_width_pct, 100);
        assert_eq!(spec.open_height_pct, 100);
        assert!((spec.corner_radius - 28.0).abs() < 0.01);
        assert!((spec.shoulder_width - 14.0).abs() < 0.01);
        assert!((spec.closed_width_delta - 0.0).abs() < 0.01);
        assert_eq!(spec.anim_speed_pct, 100);
        assert_eq!(spec.easing, EasingPreset::Elastico);
    }

    #[test]
    fn corrupt_and_partial_values_clamp_and_deduplicate_safely() {
        let mut m = HashMap::new();
        m.insert(keys::CIRCULO_ACOES, "agents,invalido,fixar,acordado,musica");
        m.insert(keys::CIRCULO_VIS, "1,0,true,off,garbage");
        m.insert(keys::MODULOS_ORDEM, "agents,music,agents,unknown,tools");
        m.insert(
            keys::MODULOS_OCULTOS,
            "controls,mixer,music,clipboard,captures,files,system,tools,calendar,notifications,timer,camera,downloads,scratchpad,agents,watch",
        );
        m.insert(keys::LARGURA_PCT, "999");
        m.insert(keys::ALTURA_PCT, "10");
        m.insert(keys::RAIO, "NaN");
        m.insert(keys::OMBRO, "99");
        m.insert(keys::LARGURA_FECHADA, "-500");
        m.insert(keys::ANIM_VEL, "9999");
        m.insert(keys::EASING, "suave");

        let spec = CustomSpec::from_getter(|k, d| m.get(k).copied().unwrap_or(d).to_string());
        assert_eq!(spec.circle_actions[0], CircleAction::Agents);
        assert_eq!(spec.circle_actions[1], CircleAction::Timer); // fallback para padrão do slot 1
        assert_eq!(spec.circle_actions[2], CircleAction::Pin);
        assert_eq!(spec.circle_actions[3], CircleAction::KeepAwake);
        assert_eq!(spec.circle_visible, [true, false, true, false, true]);

        // Ordem deduplicada e completada com todos os 16 módulos
        assert_eq!(spec.module_order[0], 14); // agents
        assert_eq!(spec.module_order[1], 2); // music
        assert_eq!(spec.module_order[2], 7); // tools
        assert_eq!(spec.module_order.len(), 16);
        let mut sorted = spec.module_order;
        sorted.sort_unstable();
        assert_eq!(sorted, [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15]);

        // Nunca oculta todos os 16 módulos
        assert!(!spec.visible_modules().is_empty());
        assert_eq!(spec.open_width_pct, MAX_WIDTH_PCT);
        assert_eq!(spec.open_height_pct, MIN_HEIGHT_PCT);
        assert!((spec.corner_radius - DEF_CORNER_RADIUS).abs() < 0.01);
        assert!((spec.shoulder_width - MAX_SHOULDER_WIDTH).abs() < 0.01);
        assert!((spec.closed_width_delta - MIN_CLOSED_DELTA).abs() < 0.01);
        assert_eq!(spec.anim_speed_pct, MAX_ANIM_SPEED_PCT);
        assert_eq!(spec.easing, EasingPreset::Suave);
    }

    #[test]
    fn monitor_bounds_clamp_protects_small_high_dpi_displays() {
        let mut spec = CustomSpec::default();
        spec.open_width_pct = 125;
        spec.open_height_pct = 120;
        spec.shoulder_width = 22.0;
        // Ex.: laptop 1366x768 a 150% DPI => ~910x512 pt lógicos
        let (w, h) = spec.clamp_open_size(560.0, 380.0, 44.0, 910.0, 512.0, true, true);
        assert!(w + 2.0 * 72.0 <= 910.0, "width {w} with circles exceeds 910pt monitor");
        assert!(h + 78.0 <= 512.0, "height {h} with bottom circle exceeds 512pt monitor");
        assert!(w >= 320.0 && h >= 136.0);
    }

    #[test]
    fn reduce_motion_eliminates_bounce_and_reveals() {
        for preset in EasingPreset::ALL {
            let (dw, bw) = preset.spring_w(true, 50, true);
            let (dh, bh) = preset.spring_h(true, 200, true);
            let (_, bc) = preset.spring_circles(true, 100, true);
            assert_eq!(bw, 0.0);
            assert_eq!(bh, 0.0);
            assert_eq!(bc, 0.0);
            assert!(dw <= 0.16 && dh <= 0.16);
            assert_eq!(preset.open_reveal_ms(100, true), 0.0);
            assert_eq!(preset.page_glide_ms(100, true), 0.0);
        }
    }

    #[test]
    fn roundtrip_serialization_and_reset_defaults_match_default_spec() {
        let map: HashMap<&str, &str> = RESET_DEFAULTS.iter().copied().collect();
        let spec = CustomSpec::from_getter(|k, d| map.get(k).copied().unwrap_or(d).to_string());
        assert_eq!(spec, CustomSpec::default());

        let mut mod_spec = CustomSpec::default();
        assert!(move_module_order(&mut mod_spec.module_order, 14, -1));
        mod_spec.module_hidden[11] = true;
        mod_spec.circle_actions[0] = CircleAction::Agents;
        mod_spec.circle_visible[4] = false;
        let ord_s = mod_spec.serialize_module_order();
        let hid_s = mod_spec.serialize_module_hidden();
        let act_s = mod_spec.serialize_circle_actions();
        let vis_s = mod_spec.serialize_circle_vis();
        let parsed = CustomSpec::from_getter(|k, d| match k {
            keys::MODULOS_ORDEM => ord_s.clone(),
            keys::MODULOS_OCULTOS => hid_s.clone(),
            keys::CIRCULO_ACOES => act_s.clone(),
            keys::CIRCULO_VIS => vis_s.clone(),
            _ => d.to_string(),
        });
        assert_eq!(parsed, mod_spec);
    }
}
