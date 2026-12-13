//! Modelo de estado do modo Vorssaint: os 16 módulos, prioridades de atividades compactas,
//! arbitragem de avisos/HUDs, cronômetro/Pomodoro, bloco de notas com até 12 abas cifradas com DPAPI
//! e estado de navegação/busca/interação.
use std::collections::{HashMap, HashSet};

use comum::windows::Win32::Graphics::Direct2D::ID2D1Bitmap;
use comum::windows::Win32::Security::Cryptography::{
    CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
};
use comum::windows::Win32::Foundation::LocalFree;
use comum::{col, tr, Cor, RectF};

use crate::{audio_sessoes, camera_previa, ia_uso, manter_acordado, notificacoes, shell, vigia_tela};
use super::config::VorsConfig;
use super::layout::VorsSpring;

// ================= Os 16 módulos
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
#[repr(usize)]
pub enum VorsModule {
    Controls = 0,
    Mixer = 1,
    Music = 2,
    Clipboard = 3,
    Captures = 4,
    Files = 5,
    System = 6,
    Tools = 7,
    Calendar = 8,
    Notifications = 9,
    Timer = 10,
    Camera = 11,
    Downloads = 12,
    Scratchpad = 13,
    Agents = 14,
    Watch = 15,
}

impl VorsModule {
    pub const ALL: [VorsModule; 16] = [
        Self::Controls,
        Self::Mixer,
        Self::Music,
        Self::Clipboard,
        Self::Captures,
        Self::Files,
        Self::System,
        Self::Tools,
        Self::Calendar,
        Self::Notifications,
        Self::Timer,
        Self::Camera,
        Self::Downloads,
        Self::Scratchpad,
        Self::Agents,
        Self::Watch,
    ];

    pub fn from_index(i: usize) -> Option<Self> {
        Self::ALL.get(i).copied()
    }

    pub fn id_str(self) -> &'static str {
        match self {
            Self::Controls => "controls",
            Self::Mixer => "mixer",
            Self::Music => "music",
            Self::Clipboard => "clipboard",
            Self::Captures => "captures",
            Self::Files => "files",
            Self::System => "system",
            Self::Tools => "tools",
            Self::Calendar => "calendar",
            Self::Notifications => "notifications",
            Self::Timer => "timer",
            Self::Camera => "camera",
            Self::Downloads => "downloads",
            Self::Scratchpad => "scratchpad",
            Self::Agents => "agents",
            Self::Watch => "watch",
        }
    }

    pub fn from_key(ch: char) -> Option<Self> {
        match ch.to_ascii_lowercase() {
            'c' => Some(Self::Controls),
            'v' => Some(Self::Mixer),
            'm' => Some(Self::Music),
            'b' => Some(Self::Clipboard),
            's' => Some(Self::Captures),
            'f' => Some(Self::Files),
            'i' => Some(Self::System),
            't' => Some(Self::Tools),
            'a' => Some(Self::Calendar),
            'n' => Some(Self::Notifications),
            'r' => Some(Self::Timer),
            'w' => Some(Self::Camera),
            'd' => Some(Self::Downloads),
            'p' => Some(Self::Scratchpad),
            'g' => Some(Self::Agents),
            'o' => Some(Self::Watch),
            _ => None,
        }
    }

    pub fn shortcut_letter(self) -> &'static str {
        match self {
            Self::Controls => "C",
            Self::Mixer => "V",
            Self::Music => "M",
            Self::Clipboard => "B",
            Self::Captures => "S",
            Self::Files => "F",
            Self::System => "I",
            Self::Tools => "T",
            Self::Calendar => "A",
            Self::Notifications => "N",
            Self::Timer => "R",
            Self::Camera => "W",
            Self::Downloads => "D",
            Self::Scratchpad => "P",
            Self::Agents => "G",
            Self::Watch => "O",
        }
    }

    pub fn symbol(self) -> &'static str {
        match self {
            Self::Controls => "slider.horizontal.3",
            Self::Mixer => "speaker.wave.2",
            Self::Music => "music.note",
            Self::Clipboard => "doc.on.clipboard",
            Self::Captures => "camera.viewfinder",
            Self::Files => "tray.full",
            Self::System => "gauge.with.dots.needle.50percent",
            Self::Tools => "wand.and.rays",
            Self::Calendar => "calendar",
            Self::Notifications => "bell",
            Self::Timer => "timer",
            Self::Camera => "web.camera",
            Self::Downloads => "arrow.down.circle",
            Self::Scratchpad => "note.text",
            Self::Agents => "sparkles",
            Self::Watch => "eye",
        }
    }

    pub fn title(self) -> String {
        tr(match self {
            Self::Controls => "Controles",
            Self::Mixer => "Mixer",
            Self::Music => "Música",
            Self::Clipboard => "Transferência",
            Self::Captures => "Capturas",
            Self::Files => "Arquivos",
            Self::System => "Sistema",
            Self::Tools => "Ferramentas",
            Self::Calendar => "Calendário",
            Self::Notifications => "Notificações",
            Self::Timer => "Timer",
            Self::Camera => "Câmera",
            Self::Downloads => "Downloads",
            Self::Scratchpad => "Bloco Rápido",
            Self::Agents => "Agentes",
            Self::Watch => "Vigia",
        })
    }

    pub fn tile_tint(self) -> Cor {
        match self {
            Self::Music => col(1.0, 0.216, 0.373, 1.0),       // systemPink #FF375F
            Self::Calendar => col(1.0, 0.271, 0.227, 1.0),    // systemRed #FF453A
            Self::Timer => col(1.0, 0.624, 0.039, 1.0),       // systemOrange #FF9F0A
            _ => col(1.0, 1.0, 1.0, 0.85),
        }
    }

    pub fn has_top_band(self) -> bool {
        !matches!(self, Self::Music | Self::System)
    }

    pub fn next(self) -> Self {
        Self::ALL[(self as usize + 1) % Self::ALL.len()]
    }

    pub fn prev(self) -> Self {
        Self::ALL[(self as usize + Self::ALL.len() - 1) % Self::ALL.len()]
    }
}

// ================= Atividades compactas (prioridade exata do Vorssaint)
/// Ordem de prioridade automática: Timer -> Watch -> Downloads -> Agents -> Calendar -> Music -> KeepAwake
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum CompactActivity {
    Timer = 0,
    Watch = 1,
    Downloads = 2,
    Agents = 3,
    Calendar = 4,
    Music = 5,
    KeepAwake = 6,
}

impl CompactActivity {
    pub const PRIORITY: [Self; 7] = [
        Self::Timer,
        Self::Watch,
        Self::Downloads,
        Self::Agents,
        Self::Calendar,
        Self::Music,
        Self::KeepAwake,
    ];

    pub fn target_module(self) -> VorsModule {
        match self {
            Self::Timer => VorsModule::Timer,
            Self::Watch => VorsModule::Watch,
            Self::Downloads => VorsModule::Downloads,
            Self::Agents => VorsModule::Agents,
            Self::Calendar => VorsModule::Calendar,
            Self::Music => VorsModule::Music,
            Self::KeepAwake => VorsModule::Controls,
        }
    }

    pub fn label(self) -> String {
        tr(match self {
            Self::Timer => "Timer",
            Self::Watch => "Vigia",
            Self::Downloads => "Downloads",
            Self::Agents => "Agentes",
            Self::Calendar => "Calendário",
            Self::Music => "Música",
            Self::KeepAwake => "Acordado",
        })
    }

    pub fn symbol(self) -> &'static str {
        match self {
            Self::Timer => "timer",
            Self::Watch => "eye",
            Self::Downloads => "arrow.down.circle.fill",
            Self::Agents => "sparkles",
            Self::Calendar => "calendar",
            Self::Music => "music.note",
            Self::KeepAwake => "cup.and.saucer.fill",
        }
    }

    /// Combinações válidas entre atividade principal e acompanhante.
    pub fn can_pair_with(self, companion: Self) -> bool {
        if self == companion {
            return false;
        }
        matches!(
            (self, companion),
            (Self::Timer, Self::Downloads)
                | (Self::Timer, Self::Agents)
                | (Self::Timer, Self::Calendar)
                | (Self::Timer, Self::Music)
                | (Self::Calendar, Self::Downloads)
                | (Self::Calendar, Self::Agents)
                | (Self::Calendar, Self::Music)
        )
    }
}

// ================= Avisos / HUDs com arbitragem de prioridade
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum NoticeKind {
    Volume,
    Brightness,
    Mic,
    CapsLock,
    Capture,
    TimerDone,
    WatchAlert,
    Notification,
    Battery,
    AgentEvent,
    Copied,
    TrackChange,
    DownloadDone,
    Info,
}

impl NoticeKind {
    pub fn priority(self) -> u8 {
        match self {
            Self::Volume | Self::Brightness | Self::Mic | Self::CapsLock => 3,
            Self::Capture | Self::TimerDone | Self::WatchAlert => 2,
            Self::Notification | Self::Battery | Self::AgentEvent => 1,
            Self::Copied | Self::TrackChange | Self::DownloadDone | Self::Info => 0,
        }
    }
    pub fn default_duration_ms(self) -> f64 {
        match self {
            Self::Volume | Self::Brightness | Self::Mic | Self::CapsLock => 1600.0,
            Self::Capture => 6000.0,
            Self::TimerDone | Self::WatchAlert | Self::DownloadDone => 6000.0,
            Self::Notification | Self::TrackChange => 3200.0,
            Self::Battery => 4000.0,
            Self::AgentEvent => 5000.0,
            Self::Copied | Self::Info => 2500.0,
        }
    }
    pub fn is_level(self) -> bool {
        matches!(self, Self::Volume | Self::Brightness)
    }
}

#[derive(Clone)]
pub struct VorsNotice {
    pub kind: NoticeKind,
    pub title: String,
    pub detail: String,
    pub level: Option<f32>,
    pub muted: bool,
    pub tint: Cor,
    pub symbol: &'static str,
    pub shown_at: f64,
    pub expires_at: f64,
    pub expanded: bool,
    pub target_module: Option<VorsModule>,
}

// ================= Timer (Countdown / Stopwatch / Pomodoro)
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum TimerMode {
    #[default]
    Countdown,
    Stopwatch,
    Pomodoro,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum PomodoroPhase {
    #[default]
    Focus,
    ShortBreak,
    LongBreak,
}

fn unix_ms_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

#[derive(Clone)]
pub struct VorsTimer {
    pub mode: TimerMode,
    pub selected_minutes: i32,
    pub running: bool,
    pub paused: bool,
    pub finished: bool,
    pub total_ms: f64,
    pub remaining_ms: f64,
    pub elapsed_ms: f64,
    pub last_tick_at: f64,
    /// Deadline absoluto em ms Unix (Countdown/Pomodoro) ou início absoluto (Stopwatch) — sobrevive à suspensão
    pub deadline_unix_ms: i64,
    // Pomodoro
    pub pomo_focus_min: i32,
    pub pomo_short_min: i32,
    pub pomo_long_min: i32,
    pub pomo_cycles: i32,
    pub pomo_current_cycle: i32,
    pub pomo_phase: PomodoroPhase,
    // Régua
    pub ruler_scroll: f32,
    pub dragging_ruler: bool,
    pub drag_start_x: f32,
    pub drag_start_min: f32,
}

impl Default for VorsTimer {
    fn default() -> Self {
        Self {
            mode: TimerMode::Countdown,
            selected_minutes: 15,
            running: false,
            paused: false,
            finished: false,
            total_ms: 15.0 * 60_000.0,
            remaining_ms: 15.0 * 60_000.0,
            elapsed_ms: 0.0,
            last_tick_at: 0.0,
            deadline_unix_ms: 0,
            pomo_focus_min: 25,
            pomo_short_min: 5,
            pomo_long_min: 15,
            pomo_cycles: 4,
            pomo_current_cycle: 1,
            pomo_phase: PomodoroPhase::Focus,
            ruler_scroll: 15.0,
            dragging_ruler: false,
            drag_start_x: 0.0,
            drag_start_min: 15.0,
        }
    }
}

impl VorsTimer {
    pub fn active(&self) -> bool {
        self.running || self.finished
    }

    pub fn start(&mut self, now: f64) {
        self.finished = false;
        self.running = true;
        self.paused = false;
        self.last_tick_at = now;
        let wall = unix_ms_now();
        match self.mode {
            TimerMode::Countdown => {
                let m = self.selected_minutes.clamp(1, 180) as f64;
                self.total_ms = m * 60_000.0;
                self.remaining_ms = self.total_ms;
                self.elapsed_ms = 0.0;
                self.deadline_unix_ms = wall + self.total_ms as i64;
            }
            TimerMode::Stopwatch => {
                self.elapsed_ms = 0.0;
                self.total_ms = 0.0;
                self.remaining_ms = 0.0;
                self.deadline_unix_ms = wall;
            }
            TimerMode::Pomodoro => {
                self.pomo_phase = PomodoroPhase::Focus;
                self.pomo_current_cycle = 1;
                self.total_ms = self.pomo_focus_min as f64 * 60_000.0;
                self.remaining_ms = self.total_ms;
                self.elapsed_ms = 0.0;
                self.deadline_unix_ms = wall + self.total_ms as i64;
            }
        }
    }

    pub fn toggle_pause(&mut self, now: f64) {
        if !self.running {
            return;
        }
        let wall = unix_ms_now();
        if self.paused {
            self.paused = false;
            self.last_tick_at = now;
            self.deadline_unix_ms = match self.mode {
                TimerMode::Stopwatch => wall - self.elapsed_ms as i64,
                TimerMode::Countdown | TimerMode::Pomodoro => wall + self.remaining_ms as i64,
            };
        } else {
            let done = self.tick(now);
            if !done {
                self.paused = true;
            }
        }
    }

    pub fn stop(&mut self) {
        self.running = false;
        self.paused = false;
        self.finished = false;
        self.elapsed_ms = 0.0;
        self.deadline_unix_ms = 0;
        self.remaining_ms = self.selected_minutes as f64 * 60_000.0;
    }

    pub fn next_pomodoro_phase(&mut self, now: f64) {
        if self.mode != TimerMode::Pomodoro {
            return;
        }
        match self.pomo_phase {
            PomodoroPhase::Focus => {
                if self.pomo_current_cycle >= self.pomo_cycles {
                    self.pomo_phase = PomodoroPhase::LongBreak;
                    self.total_ms = self.pomo_long_min as f64 * 60_000.0;
                } else {
                    self.pomo_phase = PomodoroPhase::ShortBreak;
                    self.total_ms = self.pomo_short_min as f64 * 60_000.0;
                }
            }
            PomodoroPhase::ShortBreak => {
                self.pomo_current_cycle = (self.pomo_current_cycle + 1).min(self.pomo_cycles);
                self.pomo_phase = PomodoroPhase::Focus;
                self.total_ms = self.pomo_focus_min as f64 * 60_000.0;
            }
            PomodoroPhase::LongBreak => {
                self.pomo_current_cycle = 1;
                self.pomo_phase = PomodoroPhase::Focus;
                self.total_ms = self.pomo_focus_min as f64 * 60_000.0;
            }
        }
        self.remaining_ms = self.total_ms;
        self.last_tick_at = now;
        self.deadline_unix_ms = unix_ms_now() + self.total_ms as i64;
        self.finished = false;
        self.running = true;
        self.paused = false;
    }

    /// Avança o relógio usando deadline absoluto (sobrevive à suspensão); devolve `true` ao concluir.
    pub fn tick(&mut self, now: f64) -> bool {
        if !self.running || self.paused {
            return false;
        }
        self.last_tick_at = now;
        let wall = unix_ms_now();
        match self.mode {
            TimerMode::Stopwatch => {
                if self.deadline_unix_ms > 0 {
                    self.elapsed_ms = (wall - self.deadline_unix_ms).max(0) as f64;
                }
                false
            }
            TimerMode::Countdown | TimerMode::Pomodoro => {
                if self.deadline_unix_ms > 0 {
                    self.remaining_ms = (self.deadline_unix_ms - wall).max(0) as f64;
                }
                if self.remaining_ms <= 0.0 {
                    self.running = false;
                    self.paused = false;
                    self.finished = true;
                    return true;
                }
                false
            }
        }
    }

    pub fn display_clock(&self) -> String {
        let secs = match self.mode {
            TimerMode::Stopwatch => (self.elapsed_ms / 1000.0).floor() as i64,
            _ => {
                if self.running || self.finished {
                    (self.remaining_ms / 1000.0).ceil() as i64
                } else if self.mode == TimerMode::Pomodoro {
                    self.pomo_focus_min as i64 * 60
                } else {
                    self.selected_minutes as i64 * 60
                }
            }
        }
        .max(0);
        if secs >= 3600 {
            format!("{}:{:02}:{:02}", secs / 3600, (secs / 60) % 60, secs % 60)
        } else {
            format!("{:02}:{:02}", secs / 60, secs % 60)
        }
    }

    pub fn compact_reading(&self) -> String {
        if self.finished {
            return tr("Fim");
        }
        match self.mode {
            TimerMode::Stopwatch => self.display_clock(),
            _ => {
                let secs = (self.remaining_ms / 1000.0).ceil().max(0.0) as i64;
                if secs < 60 {
                    format!("{secs}s")
                } else if secs < 3600 {
                    format!("{}m", (secs + 59) / 60)
                } else {
                    let h = secs / 3600;
                    let m = (secs % 3600) / 60;
                    format!("{h}h{m:02}")
                }
            }
        }
    }
}

// ================= Bloco Rápido (Scratchpad: até 12 abas cifradas com DPAPI)
#[derive(Clone)]
pub struct PadTab {
    pub id: u32,
    pub title: String,
    pub body: String,
}

#[derive(Clone)]
pub struct VorsScratchpad {
    pub tabs: Vec<PadTab>,
    pub current: usize,
    pub cursor: usize,
    pub preview: bool,
    pub editing: bool,
    pub scroll: f32,
    pub loaded: bool,
    pub copied_at: f64,
    pub next_id: u32,
}

impl Default for VorsScratchpad {
    fn default() -> Self {
        Self {
            tabs: vec![PadTab { id: 1, title: tr("Nota 1"), body: String::new() }],
            current: 0,
            cursor: 0,
            preview: false,
            editing: false,
            scroll: 0.0,
            loaded: false,
            copied_at: -1e9,
            next_id: 2,
        }
    }
}

impl VorsScratchpad {
    pub fn ensure_loaded(&mut self) {
        if self.loaded || shell::foto() {
            return;
        }
        self.loaded = true;
        let path = comum::data_path("ilha_notas_vors.dat");
        let Ok(raw) = std::fs::read(&path) else { return };
        let Some(plain) = dpapi_unprotect(&raw) else { return };
        let Ok(txt) = String::from_utf8(plain) else { return };
        let Ok(v) = serde_json::from_str::<serde_json::Value>(&txt) else { return };
        let mut tabs = Vec::new();
        if let Some(arr) = v["tabs"].as_array() {
            for (i, item) in arr.iter().take(12).enumerate() {
                let id = item["id"].as_u64().unwrap_or((i + 1) as u64) as u32;
                let title = item["title"].as_str().unwrap_or("Nota").to_string();
                let body = item["body"].as_str().unwrap_or("").to_string();
                tabs.push(PadTab { id, title, body });
            }
        }
        if !tabs.is_empty() {
            self.next_id = tabs.iter().map(|t| t.id).max().unwrap_or(1) + 1;
            self.tabs = tabs;
            self.current = (v["current"].as_u64().unwrap_or(0) as usize).min(self.tabs.len() - 1);
            self.cursor = self.tabs[self.current].body.len();
        }
    }

    pub fn save(&self) {
        if shell::foto() {
            return;
        }
        let arr: Vec<serde_json::Value> = self
            .tabs
            .iter()
            .map(|t| serde_json::json!({ "id": t.id, "title": t.title, "body": t.body }))
            .collect();
        let doc = serde_json::json!({ "version": 1, "current": self.current, "tabs": arr });
        let bytes = doc.to_string().into_bytes();
        let Some(enc) = dpapi_protect(&bytes) else { return };
        let path = comum::data_path("ilha_notas_vors.dat");
        let tmp = path.with_extension("tmp");
        if std::fs::write(&tmp, &enc).is_ok() {
            let _ = std::fs::rename(&tmp, &path);
        }
    }

    pub fn active_tab(&self) -> &PadTab {
        &self.tabs[self.current.min(self.tabs.len().saturating_sub(1))]
    }

    pub fn active_tab_mut(&mut self) -> &mut PadTab {
        let idx = self.current.min(self.tabs.len().saturating_sub(1));
        &mut self.tabs[idx]
    }

    pub fn add_tab(&mut self) {
        if self.tabs.len() >= 12 {
            return;
        }
        let id = self.next_id;
        self.next_id += 1;
        let title = format!("{} {}", tr("Nota"), self.tabs.len() + 1);
        self.tabs.push(PadTab { id, title, body: String::new() });
        self.current = self.tabs.len() - 1;
        self.cursor = 0;
        self.scroll = 0.0;
        self.save();
    }

    pub fn close_current_tab(&mut self) {
        if self.tabs.len() <= 1 {
            self.tabs[0].body.clear();
            self.cursor = 0;
        } else {
            self.tabs.remove(self.current);
            if self.current >= self.tabs.len() {
                self.current = self.tabs.len() - 1;
            }
            self.cursor = self.tabs[self.current].body.len();
        }
        self.scroll = 0.0;
        self.save();
    }
}

fn dpapi_protect(data: &[u8]) -> Option<Vec<u8>> {
    unsafe {
        let inp = CRYPT_INTEGER_BLOB { cbData: data.len() as u32, pbData: data.as_ptr() as *mut u8 };
        let mut out = CRYPT_INTEGER_BLOB::default();
        if CryptProtectData(&inp, None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut out).is_ok()
            && !out.pbData.is_null()
        {
            let slice = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
            let _ = LocalFree(comum::windows::Win32::Foundation::HLOCAL(out.pbData as *mut _));
            Some(slice)
        } else {
            None
        }
    }
}

fn dpapi_unprotect(data: &[u8]) -> Option<Vec<u8>> {
    unsafe {
        let inp = CRYPT_INTEGER_BLOB { cbData: data.len() as u32, pbData: data.as_ptr() as *mut u8 };
        let mut out = CRYPT_INTEGER_BLOB::default();
        if CryptUnprotectData(&inp, None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut out).is_ok()
            && !out.pbData.is_null()
        {
            let slice = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
            let _ = LocalFree(comum::windows::Win32::Foundation::HLOCAL(out.pbData as *mut _));
            Some(slice)
        } else {
            None
        }
    }
}

// ================= Calendário (leitura de %APPDATA%\Shell\calendario.txt)
#[derive(Clone, Default)]
pub struct CalEvent {
    pub id: i32,
    pub start_min: i64,
    pub end_min: i64,
    pub all_day: bool,
    pub title: String,
    pub color: i32,
    pub notes: String,
    pub meeting_url: Option<String>,
}

// ================= Downloads e Capturas recentes
#[derive(Clone, Default)]
pub struct DownloadItem {
    pub path: String,
    pub name: String,
    pub size_bytes: u64,
    pub active: bool,
    pub modified_unix: i64,
}

#[derive(Clone, Default)]
pub struct CaptureItem {
    pub path: String,
    pub name: String,
    pub kind: String,
    pub modified_unix: i64,
}

// ================= Hit-testing do modo Vorssaint
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum VorsHitId {
    None,
    // Chrome / navegação
    BackOrSections,
    PinButton,
    QuickCircle,
    GalleryTile,
    GalleryDot,
    GallerySearch,
    GallerySearchClear,
    ContextBackdrop,
    // Faixa compacta e seletor de atividades
    CompactStrip,
    CompactMusicPlay,
    ActivityChip,
    ActivityCombine,
    NoticeBody,
    NoticeClose,
    NoticeOpen,
    // Controles
    CtrlVolMute,
    CtrlVolSlider,
    CtrlVolOutput,
    CtrlBriSlider,
    CtrlMusicPrev,
    CtrlMusicPlay,
    CtrlMusicNext,
    CtrlShortcut,
    // Mixer
    MixerOutputMenu,
    MixerMasterSlider,
    MixerMasterMute,
    MixerMicSlider,
    MixerMicMute,
    MixerAppSlider,
    MixerAppMute,
    MixerAppReset,
    MixerAppPin,
    // Música
    MusicShuffle,
    MusicPrev,
    MusicPlay,
    MusicNext,
    MusicOutput,
    MusicSeek,
    MusicLyricsToggle,
    MusicQueueToggle,
    // Transferência (Clipboard)
    ClipSearch,
    ClipPinFilter,
    ClipCompactToggle,
    ClipClear,
    ClipCard,
    ClipCopyBtn,
    ClipPinBtn,
    ClipDelBtn,
    // Capturas
    CapAction,
    CapItemOpen,
    CapItemCopy,
    CapItemShelf,
    CapItemDel,
    CapPickerCancel,
    // Arquivos (Shelf)
    FileTile,
    FileCompress,
    FileClear,
    FileOpenFolder,
    // Sistema
    SysCard,
    SysBack,
    // Ferramentas
    ToolTile,
    ToolConfirmTrash,
    // Calendário
    CalMonthToggle,
    CalPrev,
    CalToday,
    CalNext,
    CalOpenApp,
    CalDay,
    CalJoin,
    // Notificações
    NotifOpen,
    NotifDismiss,
    NotifClearAll,
    // Timer
    TimerTab,
    TimerStart,
    TimerRuler,
    TimerPause,
    TimerStop,
    TimerNextPhase,
    TimerPomoPreset,
    // Câmera
    CamStart,
    CamStop,
    CamSwitchDevice,
    // Downloads
    DownOpenFolder,
    DownOpen,
    DownReveal,
    DownToShelf,
    // Bloco Rápido (Scratchpad)
    PadTab,
    PadAddTab,
    PadCloseTab,
    PadTogglePreview,
    PadCopyAll,
    PadOpenNotes,
    PadEditor,
    // Agentes
    AgentPeriod,
    AgentViewToggle,
    AgentOpenT3,
    AgentCodexBarAction,
    AgentCodexBarRefresh,
    AgentOpenPanel,
    // Vigia
    WatchStart,
    WatchRule,
    WatchStop,
}

#[derive(Clone, Copy)]
pub struct VorsHit {
    pub id: VorsHitId,
    pub r: RectF,
    pub arg: i32,
}

// ================= Estado completo do modo Vorssaint
pub struct VorsState {
    pub cfg: VorsConfig,
    pub active_module: VorsModule,
    pub showing_sections: bool,
    pub pinned: bool,
    pub open: bool,
    pub hover_in: bool,
    pub hover_since: f64,
    pub hover_cover_since: f64,
    pub hover_bars: bool,
    pub open_by_hover: bool,
    pub keyboard_focus: bool,
    pub prev_foreground: isize,

    // Molas independentes X/Y (especificação Vorssaint)
    pub spr_w: VorsSpring,
    pub spr_h: VorsSpring,
    pub spr_a: VorsSpring,
    pub spr_circles: VorsSpring,
    pub circle_hover: [f32; 5],
    pub spr_search: f32,
    pub hover_tile_ease: f32,
    pub open_at: f64,
    pub page_at: f64,

    // Atividades compactas
    pub selected_activity: Option<CompactActivity>,
    pub companion_activity: Option<CompactActivity>,
    pub show_activity_picker: bool,

    // Aviso/HUD atual
    pub notice: Option<VorsNotice>,

    // Galeria de seções
    pub section_row: usize,
    pub gallery_cols: usize,
    pub gallery_visible_rows: usize,
    pub section_query: String,
    pub section_search_focused: bool,
    pub highlighted_section: VorsModule,

    // Módulos — estados específicos
    pub audio: audio_sessoes::SnapshotAudio,
    pub audio_read_at: f64,
    pub pinned_apps: HashSet<String>,
    pub mixer_scroll: f32,
    pub dragging_slider: Option<(VorsHitId, i32, RectF)>,
    pub brightness_val: f32,

    // Música extras
    pub music_show_lyrics: bool,
    pub music_show_queue: bool,

    // Clipboard extras
    pub clip_query: String,
    pub clip_search_open: bool,
    pub clip_pinned_only: bool,
    pub clip_compact: bool,
    pub clip_pinned: HashSet<String>,
    pub clip_scroll: f32,
    pub clip_copied_idx: i32,
    pub clip_copied_at: f64,
    pub clip_highlight: usize,

    // Capturas + conta-gotas
    pub captures: Vec<CaptureItem>,
    pub captures_read_at: f64,
    pub captures_scroll: f32,
    pub color_picker_active: bool,
    pub picked_rgb: (u8, u8, u8),
    pub picked_copied_at: f64,

    // Arquivos (Shelf) seleção múltipla
    pub selected_files: HashSet<usize>,
    pub files_scroll: f32,

    // Sistema
    pub sys_detail: Option<usize>,

    // Ferramentas
    pub tools_confirm_trash: bool,
    pub tools_feedback: String,
    pub tools_feedback_at: f64,

    // Calendário
    pub cal_year: i32,
    pub cal_month: u32,
    pub cal_selected_day: i64,
    pub cal_show_month_grid: bool,
    pub cal_events: Vec<CalEvent>,
    pub cal_read_at: f64,
    pub cal_scroll: f32,

    // Notificações
    pub notifs_access: i32,
    pub notifs: Vec<notificacoes::Note>,
    pub notifs_rev: u64,
    pub notifs_scroll: f32,
    pub notifs_confirm_clear: bool,

    // Timer
    pub timer: VorsTimer,

    // Câmera
    pub cam_bmp: Option<ID2D1Bitmap>,
    pub cam_bmp_gen: u64,

    // Downloads
    pub downloads: Vec<DownloadItem>,
    pub downloads_read_at: f64,
    pub downloads_scroll: f32,

    // Bloco rápido
    pub pad: VorsScratchpad,

    // Agentes
    pub agent_period: u8, // 0 = Hoje, 1 = Semana, 2 = Mês
    pub agent_view_codexbar: bool,
    pub agent_cb_scroll: f32,
    pub agents_summary: Option<std::sync::Arc<ia_uso::Resumo>>,
    pub agents_gen: u64,

    // Vigia
    pub watch_bmp: Option<ID2D1Bitmap>,
    pub watch_bmp_gen: u64,

    // Hit-testing, hover, menu modal, roda e cache de região Win32
    pub hits: Vec<VorsHit>,
    pub hover_hit: VorsHitId,
    pub hover_arg: i32,
    pub press_hit: VorsHitId,
    pub press_arg: i32,
    pub mouse_pt: (f32, f32),
    pub menu_active: bool,
    pub wheel_accum: i32,
    pub last_seek_at: f64,
    pub mon_w_pt: f32,
    pub mon_h_pt: f32,
    pub rgn_cache: Option<(i32, i32, i32, i32, bool, i32)>,

    // Modo foto (fixture sintética)
    pub foto_mode: Option<String>,
    pub foto_active_activities: Vec<CompactActivity>,
    pub foto_keep_awake: Option<manter_acordado::Estado>,
    pub foto_watch: Option<vigia_tela::EstadoVigia>,
    pub foto_cam_state: Option<camera_previa::EstadoCamera>,
    pub hover_molas: HashMap<u64, f32>,
}

impl Default for VorsState {
    fn default() -> Self {
        let today = local_today_days();
        let (y, m, _) = days_to_ymd(today);
        Self {
            cfg: VorsConfig::default(),
            active_module: VorsModule::Controls,
            showing_sections: false,
            pinned: false,
            open: false,
            hover_in: false,
            hover_since: 0.0,
            hover_cover_since: 0.0,
            hover_bars: false,
            open_by_hover: false,
            keyboard_focus: false,
            prev_foreground: 0,
            spr_w: VorsSpring::new(120.0),
            spr_h: VorsSpring::new(26.0),
            spr_a: VorsSpring::new(0.0),
            spr_circles: VorsSpring::new(0.0),
            circle_hover: [0.0; 5],
            spr_search: 0.0,
            hover_tile_ease: 0.0,
            open_at: -1e9,
            page_at: -1e9,
            selected_activity: None,
            companion_activity: None,
            show_activity_picker: false,
            notice: None,
            section_row: 0,
            gallery_cols: 5,
            gallery_visible_rows: 3,
            section_query: String::new(),
            section_search_focused: false,
            highlighted_section: VorsModule::Controls,
            audio: audio_sessoes::SnapshotAudio::default(),
            audio_read_at: -1e9,
            pinned_apps: HashSet::new(),
            mixer_scroll: 0.0,
            dragging_slider: None,
            brightness_val: 0.75,
            music_show_lyrics: false,
            music_show_queue: false,
            clip_query: String::new(),
            clip_search_open: false,
            clip_pinned_only: false,
            clip_compact: false,
            clip_pinned: HashSet::new(),
            clip_scroll: 0.0,
            clip_copied_idx: -1,
            clip_copied_at: -1e9,
            clip_highlight: 0,
            captures: Vec::new(),
            captures_read_at: -1e9,
            captures_scroll: 0.0,
            color_picker_active: false,
            picked_rgb: (76, 141, 255),
            picked_copied_at: -1e9,
            selected_files: HashSet::new(),
            files_scroll: 0.0,
            sys_detail: None,
            tools_confirm_trash: false,
            tools_feedback: String::new(),
            tools_feedback_at: -1e9,
            cal_year: y,
            cal_month: m,
            cal_selected_day: today,
            cal_show_month_grid: false,
            cal_events: Vec::new(),
            cal_read_at: -1e9,
            cal_scroll: 0.0,
            notifs_access: -1,
            notifs: Vec::new(),
            notifs_rev: 0,
            notifs_scroll: 0.0,
            notifs_confirm_clear: false,
            timer: VorsTimer::default(),
            cam_bmp: None,
            cam_bmp_gen: 0,
            downloads: Vec::new(),
            downloads_read_at: -1e9,
            downloads_scroll: 0.0,
            pad: VorsScratchpad::default(),
            agent_period: 0,
            agent_view_codexbar: false,
            agent_cb_scroll: 0.0,
            agents_summary: None,
            agents_gen: 0,
            watch_bmp: None,
            watch_bmp_gen: 0,
            hits: Vec::new(),
            hover_hit: VorsHitId::None,
            hover_arg: -1,
            press_hit: VorsHitId::None,
            press_arg: -1,
            mouse_pt: (0.0, 0.0),
            menu_active: false,
            wheel_accum: 0,
            last_seek_at: 0.0,
            mon_w_pt: 1440.0,
            mon_h_pt: 900.0,
            rgn_cache: None,
            foto_mode: None,
            foto_active_activities: Vec::new(),
            foto_keep_awake: None,
            foto_watch: None,
            foto_cam_state: None,
            hover_molas: HashMap::new(),
        }
    }
}

impl VorsState {
    /// Módulos visíveis na ordem personalizada do usuário (nunca vazio).
    pub fn visible_modules(&self) -> Vec<VorsModule> {
        let mut out: Vec<VorsModule> = self
            .cfg
            .custom
            .visible_modules()
            .into_iter()
            .filter_map(VorsModule::from_index)
            .collect();
        if out.is_empty() {
            out.push(VorsModule::Controls);
        }
        out
    }

    pub fn is_module_visible(&self, m: VorsModule) -> bool {
        self.cfg.custom.is_module_visible(m as usize)
    }

    /// Próximo ou anterior módulo visível respeitando a ordem customizada.
    pub fn cycle_visible_module(&self, cur: VorsModule, prev: bool) -> VorsModule {
        let vis = self.visible_modules();
        if vis.len() <= 1 {
            return vis[0];
        }
        let pos = vis.iter().position(|&m| m == cur).unwrap_or(0);
        if prev {
            vis[(pos + vis.len() - 1) % vis.len()]
        } else {
            vis[(pos + 1) % vis.len()]
        }
    }

    pub fn filtered_sections(&self) -> Vec<VorsModule> {
        let vis = self.visible_modules();
        let q = fold_ascii(&self.section_query);
        let terms: Vec<&str> = q.split_whitespace().collect();
        if terms.is_empty() {
            return vis;
        }
        vis.into_iter()
            .filter(|m| {
                let hay = format!("{} {}", fold_ascii(&m.title()), m.id_str());
                terms.iter().all(|t| hay.contains(t))
            })
            .collect()
    }

    /// Arbitra um novo aviso seguindo a hierarquia de prioridades do Vorssaint.
    pub fn push_notice(&mut self, notice: VorsNotice, now: f64) {
        if let Some(cur) = &self.notice {
            if now < cur.expires_at && notice.kind.priority() < cur.kind.priority() {
                return;
            }
        }
        self.notice = Some(notice);
    }
}

pub fn fold_ascii(s: &str) -> String {
    s.to_lowercase()
        .chars()
        .map(|c| match c {
            'á' | 'à' | 'â' | 'ã' | 'ä' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'í' | 'ì' | 'î' | 'ï' => 'i',
            'ó' | 'ò' | 'ô' | 'õ' | 'ö' => 'o',
            'ú' | 'ù' | 'û' | 'ü' => 'u',
            'ç' => 'c',
            'ñ' => 'n',
            _ => c,
        })
        .collect()
}

pub fn local_today_days() -> i64 {
    use comum::windows::Win32::System::SystemInformation::GetLocalTime;
    let st = unsafe { GetLocalTime() };
    ymd_to_days(st.wYear as i32, st.wMonth as u32, st.wDay as u32)
}

pub fn ymd_to_days(y: i32, m: u32, d: u32) -> i64 {
    let y2 = (y as i64) - if m <= 2 { 1 } else { 0 };
    let era = y2.div_euclid(400);
    let yoe = y2 - era * 400;
    let mp = m as i64 + if m > 2 { -3 } else { 9 };
    let doy = (153 * mp + 2) / 5 + d as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

pub fn days_to_ymd(z: i64) -> (i32, u32, u32) {
    let z = z + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = mp + if mp < 10 { 3 } else { -9 };
    let y = y + if m <= 2 { 1 } else { 0 };
    (y as i32, m as u32, d as u32)
}

pub fn weekday_of_days(days: i64) -> u32 {
    // 1970-01-01 foi quinta-feira (4, com domingo = 0)
    (days + 4).rem_euclid(7) as u32
}

pub fn days_in_month(y: i32, m: u32) -> u32 {
    let (ny, nm) = if m == 12 { (y + 1, 1) } else { (y, m + 1) };
    (ymd_to_days(ny, nm, 1) - ymd_to_days(y, m, 1)) as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_16_modules_have_unique_shortcut_keys() {
        let mut keys = HashSet::new();
        for m in VorsModule::ALL {
            assert!(keys.insert(m.shortcut_letter()), "duplicate shortcut {}", m.shortcut_letter());
            let ch = m.shortcut_letter().chars().next().unwrap();
            assert_eq!(VorsModule::from_key(ch), Some(m));
        }
        assert_eq!(keys.len(), 16);
    }

    #[test]
    fn ymd_roundtrip_is_exact() {
        for (y, m, d) in [(2026, 12, 13), (2024, 2, 29), (2000, 1, 1), (1970, 1, 1)] {
            let days = ymd_to_days(y, m, d);
            assert_eq!(days_to_ymd(days), (y, m, d));
        }
    }

    #[test]
    fn activity_priority_and_pairings_match_spec() {
        assert!(CompactActivity::Timer.can_pair_with(CompactActivity::Music));
        assert!(CompactActivity::Timer.can_pair_with(CompactActivity::Downloads));
        assert!(CompactActivity::Calendar.can_pair_with(CompactActivity::Agents));
        assert!(!CompactActivity::Music.can_pair_with(CompactActivity::Timer));
        assert!(!CompactActivity::KeepAwake.can_pair_with(CompactActivity::KeepAwake));
    }

    #[test]
    fn custom_module_order_visibility_and_cycling_work() {
        let mut vs = VorsState::default();
        vs.cfg.custom.module_order = comum::vorssaint::parse_module_order("agents,music,timer,controls");
        vs.cfg.custom.module_hidden = comum::vorssaint::parse_module_hidden("music,watch,camera");

        let vis = vs.visible_modules();
        assert_eq!(vis.len(), 13);
        assert_eq!(vis[0], VorsModule::Agents);
        assert_eq!(vis[1], VorsModule::Timer);
        assert_eq!(vis[2], VorsModule::Controls);
        assert!(!vs.is_module_visible(VorsModule::Music));
        assert!(!vs.is_module_visible(VorsModule::Watch));
        assert!(vs.is_module_visible(VorsModule::Agents));

        // Cycling forward/backward follows custom visible order and wraps cleanly
        assert_eq!(vs.cycle_visible_module(VorsModule::Agents, false), VorsModule::Timer);
        assert_eq!(vs.cycle_visible_module(VorsModule::Agents, true), *vis.last().unwrap());
        // If current module is hidden, cycling still lands on a valid visible module
        assert!(vs.is_module_visible(vs.cycle_visible_module(VorsModule::Music, false)));

        // Gallery search respects hidden modules and custom order
        vs.section_query = "music".into();
        assert!(vs.filtered_sections().is_empty());
        vs.section_query = "agent".into();
        assert_eq!(vs.filtered_sections(), vec![VorsModule::Agents]);
    }
}
