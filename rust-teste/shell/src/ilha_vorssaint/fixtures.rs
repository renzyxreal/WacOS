//! Fixtures sintéticas determinísticas e modo `--foto` para verificação visual automatizada:
//!   --painel=ilha:vorssaint[-notch][+vidro][+contorno]:<modo>
//! Modos suportados:
//!   - `secoes`, `secoes-busca`, `seletor`, `volume`, `notificacao`, `musica`, `timer-strip`, `cafe`, `vigia-strip`, `agentes-strip`
//!   - qualquer um dos 16 módulos: `controls`, `mixer`, `music`, `clipboard`, `captures`, `files`, `system`, `tools`,
//!     `calendar`, `notifications`, `timer`, `timer-run`, `camera`, `downloads`, `scratchpad`, `agents`, `watch`
//!   - `folha`: contact sheet com múltiplos estados fechados/notificações empilhados
//!   - `folha-paginas`: grade 4x4 com todas as 16 páginas renderizadas lado a lado em um único PNG!
use std::sync::Arc;

use comum::windows::core::Interface;
use comum::windows::Win32::Graphics::DirectWrite::*;
use comum::{col, mat, rf, tr};

use crate::{audio_sessoes, camera_previa, ia_uso, manter_acordado, menubar, notificacoes, ui, vigia_tela};
use super::components::*;
use super::config::{Repouso, Silhueta, TamanhoAberto};
use super::layout::open_target_size;
use super::model::*;

/// Gera uma capa de álbum sintética bonita (gradiente rosa/roxo/laranja) sem depender de arquivos externos.
fn synthetic_art(w: u32, h: u32) -> Vec<u8> {
    let mut px = vec![0u8; (w * h * 4) as usize];
    for y in 0..h {
        let fy = y as f32 / h as f32;
        for x in 0..w {
            let fx = x as f32 / w as f32;
            let r = (255.0 * (0.95 - 0.55 * fy + 0.15 * fx)).clamp(0.0, 255.0) as u8;
            let g = (255.0 * (0.28 + 0.35 * fx * (1.0 - fy))).clamp(0.0, 255.0) as u8;
            let b = (255.0 * (0.45 + 0.50 * fy)).clamp(0.0, 255.0) as u8;
            let i = ((y * w + x) * 4) as usize;
            px[i] = b;
            px[i + 1] = g;
            px[i + 2] = r;
            px[i + 3] = 255;
        }
    }
    px
}

/// Gera uma miniatura sintética para o Vigia de Tela / Câmera no modo foto.
fn synthetic_preview(w: u32, h: u32) -> Vec<u8> {
    let mut px = vec![0u8; (w * h * 4) as usize];
    for y in 0..h {
        let fy = y as f32 / h as f32;
        for x in 0..w {
            let fx = x as f32 / w as f32;
            let grid = if x % 24 == 0 || y % 24 == 0 { 16.0 } else { 0.0 };
            let r = (28.0 + 36.0 * fx + grid).clamp(0.0, 255.0) as u8;
            let g = (34.0 + 48.0 * fy + grid).clamp(0.0, 255.0) as u8;
            let b = (62.0 + 92.0 * (1.0 - fy) + grid).clamp(0.0, 255.0) as u8;
            let i = ((y * w + x) * 4) as usize;
            px[i] = b;
            px[i + 1] = g;
            px[i + 2] = r;
            px[i + 3] = 255;
        }
    }
    px
}

pub fn populate_fixtures(vs: &mut VorsState) {
    let st = super::super::s();
    st.m = super::super::Media {
        has: true,
        playing: true,
        shuffle: true,
        can_shuffle: true,
        title: "Midnight City".into(),
        artist: "M83 · Hurry Up, We're Dreaming".into(),
        art: synthetic_art(96, 96),
        aw: 96,
        ah: 96,
        art_gen: 777,
        tint: C_PINK,
        pos: 84.0,
        len: 243.0,
        ..Default::default()
    };
    st.clips.clear();
    st.clips.push_back("https://github.com/renzyxreal/WacOS?utm_source=demo&fbclid=123".into());
    st.clips.push_back("cargo test --manifest-path rust-teste/Cargo.toml -p wacos-shell".into());
    st.clips.push_back("Design notes: cubic kappa 0.55228475 shoulders + 44pt floating circles".into());
    st.clips.push_back("hello@wacos.local — Release checklist build-70".into());
    vs.clip_pinned.insert("cargo test --manifest-path rust-teste/Cargo.toml -p wacos-shell".into());

    st.shelf = vec![
        "C:\\Users\\user\\Desktop\\WacOS-Concept.fig".into(),
        "C:\\Users\\user\\Documents\\ReleaseNotes.md".into(),
        "C:\\Users\\user\\Pictures\\Wallpaper-Dark.png".into(),
        "C:\\Users\\user\\Downloads\\vorssaint-demo.mp4".into(),
    ];
    vs.selected_files.clear();
    vs.selected_files.insert(0);

    st.st.cpu.clear();
    st.st.mem.clear();
    st.st.net.clear();
    for i in 0..32 {
        let x = i as f32 * 0.25;
        st.st.cpu.push_back(0.28 + 0.18 * x.sin());
        st.st.mem.push_back(0.58 + 0.04 * (x * 0.5).cos());
        st.st.net.push_back(420_000.0 * (1.0 + 0.6 * (x * 0.9).sin()));
    }
    st.st.cpu_now = 0.34;
    st.st.mem_now = 0.61;
    st.st.down = 1_840_000.0;
    st.st.up = 310_000.0;

    vs.audio = audio_sessoes::SnapshotAudio {
        ok: true,
        vol_saida: 0.72,
        mudo_saida: false,
        nome_saida: "AirPods Pro".into(),
        tem_mic: true,
        vol_mic: 0.85,
        mudo_mic: false,
        nome_mic: "USB Condenser Mic".into(),
        saidas: vec![
            audio_sessoes::SaidaAudio { id: "1".into(), nome: "AirPods Pro".into(), padrao: true },
            audio_sessoes::SaidaAudio { id: "2".into(), nome: "Studio Display Speakers".into(), padrao: false },
        ],
        apps: vec![
            audio_sessoes::AppSessao { exe: "Spotify.exe".into(), nome: "Spotify".into(), volume: 0.82, mudo: false, tocando: true },
            audio_sessoes::AppSessao { exe: "Discord.exe".into(), nome: "Discord".into(), volume: 0.64, mudo: false, tocando: true },
            audio_sessoes::AppSessao { exe: "chrome.exe".into(), nome: "Chrome".into(), volume: 0.45, mudo: false, tocando: false },
            audio_sessoes::AppSessao { exe: "Code.exe".into(), nome: "VS Code".into(), volume: 0.30, mudo: true, tocando: false },
        ],
    };
    vs.brightness_val = 0.80;

    vs.captures = vec![
        CaptureItem { path: "C:\\Users\\user\\Pictures\\Screenshots\\island-gallery.png".into(), name: "island-gallery.png".into(), kind: tr("Captura"), modified_unix: 100 },
        CaptureItem { path: "C:\\Users\\user\\Pictures\\Screenshots\\mixer-preview.png".into(), name: "mixer-preview.png".into(), kind: tr("Captura"), modified_unix: 90 },
        CaptureItem { path: "C:\\Users\\user\\Pictures\\Screenshots\\demo-clip.mp4".into(), name: "demo-clip.mp4".into(), kind: tr("Gravação"), modified_unix: 80 },
        CaptureItem { path: "C:\\Users\\user\\Pictures\\Screenshots\\system-cards.png".into(), name: "system-cards.png".into(), kind: tr("Captura"), modified_unix: 70 },
    ];

    vs.downloads = vec![
        DownloadItem { path: "C:\\Users\\user\\Downloads\\rust-1.88-x86_64.msi.crdownload".into(), name: "rust-1.88-x86_64.msi.crdownload".into(), size_bytes: 94_200_000, active: true, modified_unix: 200 },
        DownloadItem { path: "C:\\Users\\user\\Downloads\\WacOS-build-70.zip".into(), name: "WacOS-build-70.zip".into(), size_bytes: 42_600_000, active: false, modified_unix: 150 },
        DownloadItem { path: "C:\\Users\\user\\Downloads\\Inter-4.1.zip".into(), name: "Inter-4.1.zip".into(), size_bytes: 18_400_000, active: false, modified_unix: 100 },
    ];

    let today = local_today_days();
    vs.cal_selected_day = today;
    let (y, m, _) = days_to_ymd(today);
    vs.cal_year = y;
    vs.cal_month = m;
    let d0 = today * 1440;
    vs.cal_events = vec![
        CalEvent { id: 1, start_min: d0 + 10 * 60, end_min: d0 + 11 * 60, all_day: false, title: "Design Council Sync".into(), color: 0, notes: "https://meet.google.com/abc-defg-hij".into(), meeting_url: Some("https://meet.google.com/abc-defg-hij".into()) },
        CalEvent { id: 2, start_min: d0 + 14 * 60 + 30, end_min: d0 + 15 * 60 + 15, all_day: false, title: "WacOS Shell Review".into(), color: 2, notes: String::new(), meeting_url: None },
        CalEvent { id: 3, start_min: d0 + 17 * 60, end_min: d0 + 18 * 60, all_day: false, title: "Release Prep".into(), color: 3, notes: String::new(), meeting_url: None },
    ];

    vs.notifs_access = 1;
    vs.notifs = vec![
        notificacoes::Note { id: 1, aumid: "discord".into(), app: "Discord".into(), title: "renzyxreal".into(), body: "That Vorssaint Dynamic Island port looks awesome!".into(), time: 0 },
        notificacoes::Note { id: 2, aumid: "github".into(), app: "GitHub".into(), title: "PR #401 Ready".into(), body: "All Rust checks passed on Windows x64.".into(), time: 0 },
        notificacoes::Note { id: 3, aumid: "mail".into(), app: "Mail".into(), title: "Weekly Digest".into(), body: "4 new commits on WacOS main.".into(), time: 0 },
        notificacoes::Note { id: 4, aumid: "cal".into(), app: "Calendar".into(), title: "Design Council Sync".into(), body: "Starts in 15 minutes.".into(), time: 0 },
    ];

    vs.pad.loaded = true;
    vs.pad.tabs = vec![
        PadTab { id: 1, title: "Roadmap".into(), body: "# WacOS Vorssaint Mode\n- [x] Cubic kappa notch + capsule\n- [x] 5 floating quick circles\n- [x] All 16 interactive modules\n- [ ] Ship love-letter PR".into() },
        PadTab { id: 2, title: "Notes".into(), body: "AltGr safety check passed for CZ/DE/PL keyboards.".into() },
    ];
    vs.pad.current = 0;
    vs.pad.preview = true;

    let agora_fx = 1_797_170_400i64;
    let mut claude = ia_uso::Provedor {
        nome: "Claude Code",
        ultimo: agora_fx,
        tok5: 42_000,
        tok30: 185_000,
        hoje: 640_000,
        plano: Some("Max".into()),
        custo_hoje_usd: 6.40,
        custo_semana_usd: 38.20,
        custo_mes_usd: 142.50,
        economia_cache_usd: 19.80,
        fonte: "T3 + CodexBar".into(),
        status_ok: Some(true),
        ..Default::default()
    };
    claude.limites.push(ia_uso::Limite { rotulo: ia_uso::ROT_5H, usado: 48.0, zera_em: agora_fx + 2 * 3600 + 18 * 60, janela_min: 300, ..Default::default() });
    claude.limites.push(ia_uso::Limite { rotulo: ia_uso::ROT_SEMANA, usado: 62.0, zera_em: agora_fx + 3 * 86400 + 6 * 3600, janela_min: 10080, ..Default::default() });

    let mut codex = ia_uso::Provedor {
        nome: "Codex",
        ultimo: agora_fx,
        tok5: 28_000,
        tok30: 120_000,
        hoje: 410_000,
        plano: Some("Pro".into()),
        custo_hoje_usd: 3.52,
        custo_semana_usd: 21.40,
        custo_mes_usd: 74.10,
        economia_cache_usd: 9.60,
        fonte: "CodexBar · WSL".into(),
        status_ok: Some(true),
        ..Default::default()
    };
    codex.limites.push(ia_uso::Limite { rotulo: ia_uso::ROT_5H, usado: 32.0, zera_em: agora_fx + 3 * 3600 + 40 * 60, janela_min: 300, ..Default::default() });
    codex.limites.push(ia_uso::Limite { rotulo: ia_uso::ROT_SEMANA, usado: 74.0, zera_em: agora_fx + 2 * 86400 + 11 * 3600, janela_min: 10080, ..Default::default() });

    let mut antigravity = ia_uso::Provedor {
        nome: "Antigravity",
        ultimo: agora_fx,
        tok5: 19_000,
        tok30: 94_000,
        hoje: 310_000,
        plano: Some("T3 Code".into()),
        custo_hoje_usd: 2.18,
        custo_semana_usd: 14.90,
        custo_mes_usd: 49.00,
        economia_cache_usd: 4.10,
        fonte: "T3 Code".into(),
        status_ok: Some(true),
        ..Default::default()
    };
    antigravity.limites.push(ia_uso::Limite { rotulo: ia_uso::ROT_5H, usado: 24.0, zera_em: agora_fx + 4 * 3600 + 5 * 60, janela_min: 300, ..Default::default() });

    let mut gemini = ia_uso::Provedor {
        nome: "CodexBar",
        rotulo_dinamico: Some("Gemini".into()),
        ultimo: agora_fx,
        plano: Some("AI Ultra".into()),
        custo_hoje_usd: 1.40,
        custo_mes_usd: 22.80,
        fonte: "CodexBar · WSL".into(),
        status_ok: Some(true),
        ..Default::default()
    };
    gemini.limites.push(ia_uso::Limite { rotulo: ia_uso::ROT_5H, usado: 18.0, zera_em: agora_fx + 3 * 3600 + 12 * 60, janela_min: 300, ..Default::default() });

    let mut diario_91 = ia_uso::Diario91::default();
    for d in 0..91 {
        let wave = ((d * 19 + 7) % 11) as u64;
        diario_91[d] = if d % 7 == 6 { wave * 12_000 } else { (wave + 2) * 48_000 };
    }
    for h in 0..24 {
        claude.por_hora[h] = ((h as u64 * 17 + 7) % 10) * 12_000;
        codex.por_hora[h] = ((h as u64 * 13 + 3) % 8) * 9_000;
        antigravity.por_hora[h] = ((h as u64 * 7 + 5) % 6) * 5_000;
    }
    vs.agents_summary = Some(Arc::new(ia_uso::Resumo {
        agora: agora_fx,
        claude: Some(claude),
        codex: Some(codex),
        antigravity: Some(antigravity),
        extras: vec![gemini],
        t3_code: ia_uso::T3CodeEstado {
            instalado: true,
            rodando: true,
            versao: "0.9.4".into(),
            porta: 4123,
            sessoes_t3: 3,
            custo_hoje_usd: 12.10,
            custo_semana_usd: 74.50,
            custo_mes_usd: 265.60,
            economia_cache_usd: 33.50,
            tokens_hoje: 1_360_000,
            tokens_semana: 8_400_000,
            tokens_mes: 31_200_000,
            diario_91,
        },
        codexbar_origem: Some("CodexBar · WSL".into()),
        codexbar_atualizado_em: agora_fx,
        sessoes: vec![
            ia_uso::Sessao { provedor: "Claude Code", titulo: "Vorssaint Direct2D UX".into(), projeto: "wacOS".into(), tok5: 42_000, tok30: 185_000, ..Default::default() },
            ia_uso::Sessao { provedor: "Codex", titulo: "Core Audio Session Mixer".into(), projeto: "wacOS".into(), tok5: 28_000, tok30: 120_000, ..Default::default() },
            ia_uso::Sessao { provedor: "Antigravity", titulo: "T3 Code + CodexBar Bridge".into(), projeto: "wacOS".into(), tok5: 19_000, tok30: 94_000, ..Default::default() },
        ],
        ..Default::default()
    }));

    vs.foto_keep_awake = Some(manter_acordado::Estado { ativo: true, manter_tela: true, restante_seg: Some(45 * 60), duracao_min: 45 });
    vs.foto_watch = Some(vigia_tela::EstadoVigia {
        situacao: vigia_tela::Situacao::Observando,
        regra: vigia_tela::Regra::Mudanca,
        titulo: "cargo build — Terminal".into(),
        resumo: "Δ 0.4% · 28%".into(),
        delta_pct: 0.4,
        brilho_pct: 28.0,
        limiar_pct: 50.0,
        inicio_unix: 0,
        miniatura: Some(vigia_tela::MiniaturaVigia { w: 380, h: 140, px: Arc::new(synthetic_preview(380, 140)), geracao: 1 }),
    });
    vs.foto_cam_state = Some(camera_previa::EstadoCamera {
        rodando: false,
        erro: None,
        dispositivo_atual: "cam0".into(),
        dispositivos: vec![camera_previa::DispositivoCamera { link: "cam0".into(), nome: "Studio HD Webcam".into() }],
        quadro: None,
    });
}

/// Ponto de entrada do modo `--foto` para `estilo = "vorssaint..."` ou `"vors..."`.
pub fn foto(tela_w: f32, estilo: &str, modo: &str) {
    let st = super::super::s();
    let vs = super::state();
    *vs = VorsState::default();
    vs.foto_mode = Some(modo.to_string());
    vs.cfg.ativo = true;
    vs.cfg.silhueta = if estilo.contains("capsula") || estilo.contains("ilha") { Silhueta::Capsula } else { Silhueta::Notch };
    vs.cfg.vidro = estilo.contains("+vidro");
    vs.cfg.contorno = estilo.contains("+contorno");
    vs.cfg.tamanho = if modo.contains("@compacto") { TamanhoAberto::Compacto } else { TamanhoAberto::Espacoso };
    vs.cfg.circulos = !modo.contains("-semcirc");
    vs.cfg.repouso = Repouso::Musica;

    let clean_mode = modo.split('@').next().unwrap_or(modo);
    st.theme = super::super::theme_now();
    super::super::make_fonts();
    st.on = true;
    st.bar_pt = menubar::bar_pt();
    populate_fixtures(vs);

    // Contact sheets especiais desenhados diretamente no canvas principal de foto
    if clean_mode == "folha-paginas" {
        render_pages_contact_sheet(tela_w);
        return;
    }
    if clean_mode == "folha" {
        render_closed_contact_sheet(tela_w);
        return;
    }

    match clean_mode {
        "secoes" | "gallery" => {
            vs.open = true;
            vs.showing_sections = true;
            vs.keyboard_focus = true;
            vs.highlighted_section = VorsModule::Music;
        }
        "secoes-hover" => {
            vs.open = true;
            vs.showing_sections = true;
            vs.keyboard_focus = true;
            vs.highlighted_section = VorsModule::Music;
            vs.hover_hit = VorsHitId::QuickCircle;
            vs.hover_arg = 2;
        }
        "secoes-custom" => {
            use comum::vorssaint::CircleAction;
            vs.open = true;
            vs.showing_sections = true;
            vs.keyboard_focus = true;
            vs.cfg.custom.open_width_pct = 112;
            vs.cfg.custom.corner_radius = 34.0;
            vs.cfg.custom.shoulder_width = 20.0;
            vs.cfg.custom.circle_actions = [
                CircleAction::Agents,
                CircleAction::Timer,
                CircleAction::KeepAwake,
                CircleAction::Tools,
                CircleAction::Music,
            ];
            vs.cfg.custom.circle_visible = [true, false, true, true, true];
            // Reordena colocando Agentes, Ferramentas, Música, Mixer no topo e oculta 4 módulos
            vs.cfg.custom.module_order = [14, 7, 2, 1, 0, 3, 4, 5, 6, 8, 9, 10, 11, 12, 13, 15];
            vs.cfg.custom.module_hidden[11] = true; // Camera
            vs.cfg.custom.module_hidden[12] = true; // Downloads
            vs.cfg.custom.module_hidden[13] = true; // Scratchpad
            vs.cfg.custom.module_hidden[15] = true; // Watch
            vs.highlighted_section = VorsModule::Agents;
            vs.hover_hit = VorsHitId::QuickCircle;
            vs.hover_arg = 2;
        }
        "secoes-busca" => {
            vs.open = true;
            vs.showing_sections = true;
            vs.section_search_focused = true;
            vs.section_query = "ca".into();
        }
        "seletor" => {
            vs.open = false;
            vs.hover_in = true;
            vs.show_activity_picker = true;
            vs.timer.running = true;
            vs.timer.remaining_ms = 14.0 * 60_000.0;
            vs.foto_active_activities = vec![CompactActivity::Timer, CompactActivity::Music, CompactActivity::Agents, CompactActivity::KeepAwake];
            vs.selected_activity = Some(CompactActivity::Timer);
            vs.companion_activity = Some(CompactActivity::Music);
        }
        "volume" => {
            vs.open = false;
            vs.notice = Some(VorsNotice {
                kind: NoticeKind::Volume,
                title: tr("Volume"),
                detail: String::new(),
                level: Some(0.68),
                muted: false,
                tint: C_WHITE,
                symbol: "speaker.wave.2.fill",
                shown_at: 0.0,
                expires_at: 1e12,
                expanded: false,
                target_module: Some(VorsModule::Mixer),
            });
        }
        "notificacao" => {
            vs.open = false;
            vs.notice = Some(VorsNotice {
                kind: NoticeKind::Notification,
                title: "Discord · renzyxreal".into(),
                detail: "That Vorssaint Dynamic Island port looks awesome on Windows!".into(),
                level: None,
                muted: false,
                tint: C_WHITE,
                symbol: "bell",
                shown_at: 0.0,
                expires_at: 1e12,
                expanded: true,
                target_module: Some(VorsModule::Notifications),
            });
        }
        "musica" => {
            vs.open = false;
            vs.foto_active_activities = vec![CompactActivity::Music];
        }
        "timer-run" => {
            vs.open = true;
            vs.active_module = VorsModule::Timer;
            vs.timer.mode = TimerMode::Pomodoro;
            vs.timer.running = true;
            vs.timer.remaining_ms = 18.0 * 60_000.0 + 42_000.0;
        }
        "agents-codexbar" => {
            vs.open = true;
            vs.active_module = VorsModule::Agents;
            vs.agent_view_codexbar = true;
        }
        "agents-install" => {
            vs.open = true;
            vs.active_module = VorsModule::Agents;
            vs.agent_view_codexbar = true;
            if let Some(arc) = vs.agents_summary.as_mut() {
                let mut cloned = (**arc).clone();
                cloned.codexbar_origem = None;
                cloned.extras.clear();
                *arc = Arc::new(cloned);
            }
        }
        other => {
            vs.open = true;
            vs.active_module = VorsModule::ALL
                .iter()
                .copied()
                .find(|m| m.id_str() == other)
                .unwrap_or(VorsModule::Controls);
            if other == "calendar-month" {
                vs.active_module = VorsModule::Calendar;
                vs.cal_show_month_grid = true;
            }
        }
    }

    let k = ui::foto_scale();
    st.foto = Some((((tela_w - super::wmax()) * 0.5) * k, 0.0));
    super::sync_targets(true);
    st.shown = true;
    super::super::paint();
}

/// Renderiza TODAS as 16 páginas em uma grade 4x4 num único PNG para inspeção visual completa!
fn render_pages_contact_sheet(tela_w: f32) {
    let Some(foto) = ui::foto() else { return };
    let dc = foto.dc.clone();
    let k = ui::foto_scale();
    let st = super::super::s();
    let vs = super::state();
    vs.cfg.tamanho = TamanhoAberto::Compacto;
    vs.cfg.circulos = false;
    vs.open = true;
    vs.showing_sections = false;
    vs.spr_a.set_immediate(1.0);
    vs.spr_circles.set_immediate(0.0);

    // Prepara bitmap da capa
    if st.art.is_none() && !st.m.art.is_empty() {
        st.art = ui::bitmap(&dc.cast().unwrap(), st.m.aw, st.m.ah, &st.m.art);
    }

    let cols = 4usize;
    let cell_w = (tela_w - 48.0) / cols as f32;
    let cell_h = 236.0f32;
    let scale_card = (cell_w / 500.0).min((cell_h - 24.0) / 315.0).min(0.76);

    unsafe {
        let Ok(br) = dc.CreateSolidColorBrush(&C_WHITE, None) else { return };
        for (idx, m) in VorsModule::ALL.iter().copied().enumerate() {
            vs.active_module = m;
            vs.cal_show_month_grid = m == VorsModule::Calendar;
            let (tw, th) = open_target_size(vs);
            vs.spr_w.set_immediate(tw);
            vs.spr_h.set_immediate(th);

            let c = idx % cols;
            let r = idx / cols;
            let ox = 24.0 + c as f32 * cell_w;
            let oy = 40.0 + r as f32 * cell_h;

            // Rótulo do módulo acima do card
            dc.SetTransform(&mat::scale(k, k, 0.0, 0.0));
            draw_text(
                &dc,
                &br,
                &format!("{:02}. {} (Ctrl+Alt+{})", idx + 1, m.title(), m.shortcut_letter()),
                11.0,
                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                DWRITE_TEXT_ALIGNMENT_LEADING,
                rf(ox + 4.0, oy - 16.0, ox + cell_w - 4.0, oy),
                col(1.0, 1.0, 1.0, 0.90),
            );

            let wm = super::wmax();
            let card_x = ox + (cell_w - tw * scale_card) * 0.5 - ((wm - tw) * 0.5) * scale_card;
            let xf = mat::mul(&mat::scale(scale_card * k, scale_card * k, 0.0, 0.0), &mat::trans(card_x * k, oy * k));
            dc.SetTransform(&xf);
            super::paint_on(&dc);
        }
        dc.SetTransform(&mat::ident());
    }
}

/// Contact sheet com os estados fechados mais importantes (Cápsula, Notch, Música, Timer+Música, Seletor, Volume, Notificação).
fn render_closed_contact_sheet(tela_w: f32) {
    let Some(foto) = ui::foto() else { return };
    let dc = foto.dc.clone();
    let k = ui::foto_scale();
    let st = super::super::s();
    let vs = super::state();
    if st.art.is_none() && !st.m.art.is_empty() {
        st.art = ui::bitmap(&dc.cast().unwrap(), st.m.aw, st.m.ah, &st.m.art);
    }
    vs.open = false;
    vs.spr_a.set_immediate(1.0);
    vs.spr_circles.set_immediate(0.0);

    let cases: [(&str, Silhueta); 8] = [
        ("Capsule · Music", Silhueta::Capsula),
        ("Hanging Notch · Music", Silhueta::Notch),
        ("Timer + Music Pair", Silhueta::Capsula),
        ("Keep Awake", Silhueta::Capsula),
        ("AI Agents Active", Silhueta::Notch),
        ("Volume HUD", Silhueta::Notch),
        ("Hanging Notch · Activity Picker", Silhueta::Notch),
        ("Notification Expanded", Silhueta::Notch),
    ];

    unsafe {
        let Ok(br) = dc.CreateSolidColorBrush(&C_WHITE, None) else { return };
        let wm = super::wmax();
        let mut y = 52.0f32;
        for (i, (label, sil)) in cases.iter().enumerate() {
            vs.cfg.silhueta = *sil;
            vs.notice = None;
            vs.hover_in = false;
            vs.show_activity_picker = false;
            vs.companion_activity = None;
            vs.foto_active_activities.clear();
            vs.timer.running = false;

            match i {
                0 | 1 => {
                    vs.foto_active_activities = vec![CompactActivity::Music];
                    vs.selected_activity = Some(CompactActivity::Music);
                }
                2 => {
                    vs.timer.running = true;
                    vs.timer.remaining_ms = 14.0 * 60_000.0;
                    vs.foto_active_activities = vec![CompactActivity::Timer, CompactActivity::Music];
                    vs.selected_activity = Some(CompactActivity::Timer);
                    vs.companion_activity = Some(CompactActivity::Music);
                }
                3 => {
                    vs.foto_active_activities = vec![CompactActivity::KeepAwake];
                    vs.selected_activity = Some(CompactActivity::KeepAwake);
                }
                4 => {
                    vs.foto_active_activities = vec![CompactActivity::Agents];
                    vs.selected_activity = Some(CompactActivity::Agents);
                }
                5 => {
                    vs.notice = Some(VorsNotice {
                        kind: NoticeKind::Volume,
                        title: tr("Volume"),
                        detail: String::new(),
                        level: Some(0.68),
                        muted: false,
                        tint: C_WHITE,
                        symbol: "speaker.wave.2.fill",
                        shown_at: 0.0,
                        expires_at: 1e12,
                        expanded: false,
                        target_module: None,
                    });
                }
                6 => {
                    vs.hover_in = true;
                    vs.show_activity_picker = true;
                    vs.timer.running = true;
                    vs.timer.remaining_ms = 14.0 * 60_000.0;
                    vs.foto_active_activities = vec![CompactActivity::Timer, CompactActivity::Music, CompactActivity::Agents, CompactActivity::KeepAwake];
                    vs.selected_activity = Some(CompactActivity::Timer);
                    vs.companion_activity = Some(CompactActivity::Music);
                }
                _ => {
                    vs.notice = Some(VorsNotice {
                        kind: NoticeKind::Notification,
                        title: "Discord · renzyxreal".into(),
                        detail: "That Vorssaint Dynamic Island port looks awesome on Windows!".into(),
                        level: None,
                        muted: false,
                        tint: C_WHITE,
                        symbol: "bell",
                        shown_at: 0.0,
                        expires_at: 1e12,
                        expanded: true,
                        target_module: Some(VorsModule::Notifications),
                    });
                }
            }

            let (tw, th) = super::activities::closed_target_size(vs, st.bar_pt, true, true, 0, 0.0);
            vs.spr_w.set_immediate(tw);
            vs.spr_h.set_immediate(th);

            let col_i = if i < 6 { 0 } else { 1 };
            let cx = if col_i == 0 { tela_w * 0.28 } else { tela_w * 0.72 };
            let cur_y = if i == 6 { 52.0 } else if i == 7 { 220.0 } else { y };

            dc.SetTransform(&mat::scale(k, k, 0.0, 0.0));
            draw_text(&dc, &br, label, 11.5, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_CENTER, rf(cx - 160.0, cur_y - 18.0, cx + 160.0, cur_y - 2.0), col(1.0, 1.0, 1.0, 0.88));

            let ox = cx - wm * 0.5;
            dc.SetTransform(&mat::mul(&mat::scale(k, k, 0.0, 0.0), &mat::trans(ox * k, cur_y * k)));
            super::paint_on(&dc);

            if i < 6 {
                y += th + 40.0;
            }
        }
        dc.SetTransform(&mat::ident());
    }
}
