//! Uso de IA na barra de menus (ajuste `barra_ia`, desligado por padrão): quanto o Claude Code, o Codex e o
//! Antigravity estão gastando, lido dos logs deles no próprio PC.
//!
//! - Claude Code: `%USERPROFILE%\.claude\projects\**\*.jsonl`, uma linha por mensagem da API com `message.usage`. A
//!   mesma mensagem em vários blocos repete o uso: conta uma vez por `message.id` + `requestId`. Tokens = entrada +
//!   escrita no cache + saída (a leitura do cache é barata e encobriria o resto). O Claude Code não grava o limite, e
//!   nada aqui pergunta a ninguém: o Claude fica sem porcentagem, só com os tokens. Os blocos de 5 h seguem o ccusage:
//!   começam na hora da primeira mensagem e duram 5 h.
//! - Codex: `%USERPROFILE%\.codex\sessions\**\*.jsonl`, linhas `token_count` com o uso da vez e os limites do próprio
//!   servidor (`rate_limits`: porcentagem usada, janela, quando zera). Tokens = entrada fora do cache + saída.
//! - Antigravity: `%USERPROFILE%\.gemini\antigravity\brain\<id>\.system_generated\logs\transcript.jsonl`, linhas com
//!   `input_tokens` / `output_tokens` e `created_at`. Assim como o Claude Code, não grava limites nos logs locais e
//!   fica só com os tokens (sem consultar daemon nem credenciais).
//!
//! Uma thread relê a cada 10 s (30 s na bateria), só o que foi acrescentado desde a última vez (posição por arquivo), e só
//! com o ajuste ligado (desligado, a thread termina); guarda 7 dias de eventos e publica um `Resumo` que a barra e o
//! painel leem. Só arquivos locais são lidos: nada vai para a rede.
#![allow(dead_code)]

use std::collections::{HashMap, HashSet};
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use comum::tr;
use serde_json::Value;

use crate::shell;

const GUARDA_S: i64 = 7 * 86400;
const BLOCO_S: i64 = 5 * 3600;
/// passadas entre duas varreduras completas das pastas de logs (entre elas só os logs recentes são relidos)
const VARRER_A_CADA: u32 = 6;

#[derive(Clone, Default, Debug)]
pub struct Limite {
    /// o nome em português ("Limite de 5 horas", "Limite semanal"…), traduzido ao desenhar; %1 vira `n`
    pub rotulo: &'static str,
    pub n: i64,
    pub usado: f64,
    /// segundos desde 1970; 0 = sem data
    pub zera_em: i64,
    /// duração da janela em minutos (ex.: 300 = 5h, 10080 = 7d), usada para calcular o ritmo (pacing)
    pub janela_min: i64,
    /// descrição textual opcional de reset vinda do CodexBar (`resetDescription`)
    pub reset_texto: Option<String>,
    /// pontos percentuais gastos nos últimos 5 / 30 minutos
    pub d5: f64,
    pub d30: f64,
}
impl Limite {
    pub fn nome(&self) -> String {
        tr(self.rotulo).replace("%1", &self.n.to_string())
    }
    /// Ritmo relativo de consumo na janela (`usado / esperado`): ~1.0 = no ritmo, >1.15 = acelerado, <0.85 = folgado.
    pub fn ritmo(&self, agora: i64) -> Option<f64> {
        if self.janela_min <= 0 || self.zera_em <= agora {
            return None;
        }
        let jan_s = (self.janela_min * 60) as f64;
        let rest_s = (self.zera_em - agora) as f64;
        let dec_s = (jan_s - rest_s).clamp(0.0, jan_s);
        let esperado = (dec_s / jan_s) * 100.0;
        if esperado < 4.0 {
            return None;
        }
        Some(self.usado / esperado)
    }
}

/// Histórico diário de 91 dias (13 semanas) com `Default` em pilha (sem alocação).
#[derive(Clone, Copy, Debug)]
pub struct Diario91(pub [u64; 91]);
impl Default for Diario91 {
    fn default() -> Self {
        Self([0; 91])
    }
}
impl std::ops::Deref for Diario91 {
    type Target = [u64; 91];
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}
impl std::ops::DerefMut for Diario91 {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.0
    }
}

#[derive(Clone, Default, Debug)]
pub struct Provedor {
    pub nome: &'static str,
    /// Nome dinâmico para provedores extras vindos do CodexBar (Gemini, Grok, OpenRouter, Kiro…)
    pub rotulo_dinamico: Option<String>,
    /// segundos desde 1970 do evento mais novo
    pub ultimo: i64,
    /// tokens nos últimos 5 / 30 minutos
    pub tok5: u64,
    pub tok30: u64,
    pub hoje: u64,
    /// Claude: o bloco de 5 h atual (início, tokens)
    pub bloco: Option<(i64, u64)>,
    pub limites: Vec<Limite>,
    pub plano: Option<String>,
    /// tokens por hora, do mais antigo ao mais novo; o último é a hora atual
    pub por_hora: [u64; 24],
    /// Gasto real calculado por modelo (USD) vindo do T3 Code ou CodexBar (0.0 quando indisponível)
    pub custo_hoje_usd: f64,
    pub custo_semana_usd: f64,
    pub custo_mes_usd: f64,
    pub economia_cache_usd: f64,
    /// Origem dos dados ("T3 Code", "CodexBar · WSL", "CodexBar · HTTP", "Local")
    pub fonte: String,
    /// Estado de disponibilidade do provedor vindo do CodexBar (`Some(true)` = operacional, `Some(false)` = incidente)
    pub status_ok: Option<bool>,
    /// Histórico diário de 91 dias (13 semanas) para o heatmap real; índice 90 = hoje
    pub diario_91: Diario91,
}
impl Provedor {
    pub fn titulo(&self) -> &str {
        self.rotulo_dinamico.as_deref().unwrap_or(self.nome)
    }
    pub fn taxa5(&self) -> f64 {
        self.tok5 as f64 / 300.0
    }
    pub fn taxa30(&self) -> f64 {
        self.tok30 as f64 / 1800.0
    }
    /// o limite mais perto de acabar
    pub fn pior(&self) -> Option<&Limite> {
        self.limites.iter().max_by(|a, b| a.usado.total_cmp(&b.usado))
    }
}

/// Estado local do aplicativo T3 Code (`~/.t3/userdata`).
#[derive(Clone, Default, Debug)]
pub struct T3CodeEstado {
    pub instalado: bool,
    pub rodando: bool,
    pub versao: String,
    pub porta: u16,
    pub sessoes_t3: usize,
    pub custo_hoje_usd: f64,
    pub custo_semana_usd: f64,
    pub custo_mes_usd: f64,
    pub economia_cache_usd: f64,
    pub tokens_hoje: u64,
    pub tokens_semana: u64,
    pub tokens_mes: u64,
    pub diario_91: Diario91,
}

/// uma sessão de um agente (uma conversa do Claude Code com os subagentes dela, ou uma conversa do Codex)
#[derive(Clone, Default)]
pub struct Sessao {
    pub provedor: &'static str,
    /// o título dado pelo próprio agente, senão a pasta do projeto
    pub titulo: String,
    pub projeto: String,
    pub modelo: Option<String>,
    pub ramo: Option<String>,
    pub ultimo: i64,
    pub tok5: u64,
    pub tok30: u64,
    /// tokens dos últimos 7 dias
    pub total: u64,
}
impl Sessao {
    pub fn taxa5(&self) -> f64 {
        self.tok5 as f64 / 300.0
    }
}

#[derive(Clone, Default)]
pub struct Resumo {
    pub agora: i64,
    pub claude: Option<Provedor>,
    pub codex: Option<Provedor>,
    pub antigravity: Option<Provedor>,
    pub cursor: Option<Provedor>,
    pub copilot: Option<Provedor>,
    pub opencode: Option<Provedor>,
    /// Provedores adicionais trazidos pelo complemento CodexBar (Gemini, Grok, OpenRouter, Kiro, Ollama…)
    pub extras: Vec<Provedor>,
    /// Estado e métricas agregadas do aplicativo T3 Code (`~/.t3/userdata`)
    pub t3_code: T3CodeEstado,
    /// Origem ativa do complemento CodexBar ("CodexBar · WSL", "CodexBar · HTTP", "CodexBar · CLI")
    pub codexbar_origem: Option<String>,
    pub codexbar_atualizado_em: i64,
    /// sessões com tokens nos últimos 30 minutos, a mais nova primeiro
    pub sessoes: Vec<Sessao>,
}
impl Resumo {
    pub fn provedores(&self) -> impl Iterator<Item = &Provedor> {
        self.claude
            .iter()
            .chain(self.codex.iter())
            .chain(self.antigravity.iter())
            .chain(self.cursor.iter())
            .chain(self.copilot.iter())
            .chain(self.opencode.iter())
            .chain(self.extras.iter())
    }
    pub fn taxa5(&self) -> f64 {
        self.provedores().map(|p| p.taxa5()).sum()
    }
    pub fn taxa30(&self) -> f64 {
        self.provedores().map(|p| p.taxa30()).sum()
    }
    /// a maior porcentagem usada entre todos os limites conhecidos
    pub fn pior_pct(&self) -> Option<f64> {
        self.provedores().filter_map(|p| p.pior().map(|l| l.usado)).reduce(f64::max)
    }
    /// o maior uso entre os limites com este nome (de qualquer provedor)
    pub fn cota(&self, rotulo: &str) -> Option<f64> {
        self.provedores().flat_map(|p| p.limites.iter()).filter(|l| l.rotulo == rotulo).map(|l| l.usado).reduce(f64::max)
    }
    /// o que a barra mostra só muda com isto
    fn chave(&self) -> (u64, u64, u64, i64, usize, usize, bool) {
        let pct = self.pior_pct().map(|p| (p * 10.0) as u64).unwrap_or(u64::MAX);
        let hoje: u64 = self.provedores().map(|p| p.hoje).sum();
        (self.taxa5().round() as u64, pct, hoje, self.agora / 60, self.sessoes.len(), self.extras.len(), self.provedores().next().is_some())
    }
}

pub const ROT_5H: &str = "Limite de 5 horas";
pub const ROT_SEMANA: &str = "Limite semanal";

static RESUMO: Mutex<Option<Arc<Resumo>>> = Mutex::new(None);
static GERACAO: AtomicU64 = AtomicU64::new(0);
static VIVA: AtomicBool = AtomicBool::new(false);
static ILHA_SUBS: AtomicBool = AtomicBool::new(false);
static FORCAR_CB: AtomicBool = AtomicBool::new(false);
static WAKE_LOCK: Mutex<()> = Mutex::new(());
static WAKE_CV: std::sync::Condvar = std::sync::Condvar::new();

pub fn ligado() -> bool {
    shell::setting("barra_ia", "0") == "1"
}
pub fn codexbar_ativo() -> bool {
    shell::setting("codexbar_ativo", "0") == "1"
}
pub fn codexbar_url() -> String {
    shell::setting("codexbar_url", "")
}
/// Pede uma releitura imediata do CodexBar (respeitando o opt-in `codexbar_ativo`) e acorda a thread coletora.
pub fn forcar_codexbar() {
    if !codexbar_ativo() {
        return;
    }
    FORCAR_CB.store(true, Ordering::SeqCst);
    start();
    let _g = WAKE_LOCK.lock().unwrap();
    WAKE_CV.notify_all();
}
fn algum_assinante() -> bool {
    ligado() || ILHA_SUBS.load(Ordering::Relaxed) || codexbar_ativo()
}
/// Permite que a Ilha Dinâmica (modo Vorssaint) leia o resumo sem ligar o ícone da barra de menus.
pub fn ilha_subscreve(on: bool) {
    ILHA_SUBS.store(on, Ordering::SeqCst);
    if on {
        start();
        let _g = WAKE_LOCK.lock().unwrap();
        WAKE_CV.notify_all();
    }
}
/// o último resumo para a Ilha Dinâmica (independe de `barra_ia`)
pub fn resumo_ilha() -> Option<Arc<Resumo>> {
    if !algum_assinante() {
        return None;
    }
    start();
    RESUMO.lock().unwrap().clone()
}
/// o último resumo (None antes da primeira leitura ou com o ajuste desligado)
pub fn resumo() -> Option<Arc<Resumo>> {
    if !ligado() {
        return None;
    }
    start();
    RESUMO.lock().unwrap().clone()
}
/// sobe a cada resumo publicado
pub fn geracao() -> u64 {
    GERACAO.load(Ordering::Relaxed)
}
/// sobe a thread (uma vez, na primeira vez que a barra pede o resumo com o ajuste ligado)
pub fn start() {
    if VIVA.swap(true, Ordering::SeqCst) {
        return;
    }
    std::thread::spawn(|| {
        let mut e: Option<Estado> = None;
        let mut ultima = None;
        loop {
            if !algum_assinante() {
                // desligado: nada é lido, a memória dos eventos é solta e a thread termina (a barra a sobe de novo
                // quando o ajuste voltar a ser ligado)
                *RESUMO.lock().unwrap() = None;
                VIVA.store(false, Ordering::SeqCst);
                return;
            } else if !crate::jogo::vidro_pausado() {
                let r = e.get_or_insert_with(Estado::novo).passada();
                let k = r.chave();
                *RESUMO.lock().unwrap() = Some(Arc::new(r));
                GERACAO.fetch_add(1, Ordering::Relaxed);
                if Some(k) != ultima {
                    ultima = Some(k);
                    if ligado() {
                        crate::menubar::update_async();
                    }
                    if ILHA_SUBS.load(Ordering::Relaxed) {
                        crate::ilha::vorssaint::notify_host();
                    }
                }
            }
            // na bateria, lê menos vezes; acorda na hora se `forcar_codexbar()` ou nova subscrição chegar
            let espera = Duration::from_secs(if na_bateria() { 30 } else { 10 });
            if let Ok(g) = WAKE_LOCK.lock() {
                let _ = WAKE_CV.wait_timeout(g, espera);
            }
        }
    });
}
fn na_bateria() -> bool {
    use comum::windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
    let mut ps = SYSTEM_POWER_STATUS::default();
    unsafe { GetSystemPowerStatus(&mut ps).is_ok() && ps.ACLineStatus == 0 }
}

// ================= hora
pub fn agora() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}
/// "2026-12-06T10:20:30.123Z" (ou com +03:00) em segundos desde 1970
fn iso(s: &str) -> Option<i64> {
    if s.len() < 19 {
        return None;
    }
    let n = |r: std::ops::Range<usize>| s.get(r)?.parse::<i64>().ok();
    let (y, mo, d, h, mi, se) = (n(0..4)?, n(5..7)?, n(8..10)?, n(11..13)?, n(14..16)?, n(17..19)?);
    let y2 = if mo <= 2 { y - 1 } else { y };
    let era = y2.div_euclid(400);
    let yoe = y2 - era * 400;
    let doy = (153 * (mo + if mo > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let mut t = (era * 146097 + doe - 719468) * 86400 + h * 3600 + mi * 60 + se;
    if let Some(tz) = s.get(19..).map(|r| r.trim_start_matches(|c: char| c == '.' || c.is_ascii_digit())) {
        if let (Some(sinal), Some(hh), Some(mm)) = (tz.chars().next(), tz.get(1..3), tz.get(4..6)) {
            if sinal == '+' || sinal == '-' {
                let off = hh.parse::<i64>().ok()? * 3600 + mm.parse::<i64>().ok()? * 60;
                t -= if sinal == '+' { off } else { -off };
            }
        }
    }
    Some(t)
}
/// segundos que o fuso local está à frente do UTC
fn fuso() -> i64 {
    use comum::windows::Win32::System::Time::{GetTimeZoneInformation, TIME_ZONE_INFORMATION};
    let mut tz = TIME_ZONE_INFORMATION::default();
    let r = unsafe { GetTimeZoneInformation(&mut tz) };
    let bias = tz.Bias + if r == 2 { tz.DaylightBias } else { tz.StandardBias };
    -(bias as i64) * 60
}

// ================= leitura
/// um relato de limite (do próprio Codex)
#[derive(Clone, Copy)]
struct Amostra {
    ts: i64,
    /// qual janela daquele provedor (0 = a principal, de 5 horas; 1 = a semanal…)
    vaga: u8,
    /// nome fixo; vazio = o nome sai da janela
    rotulo: &'static str,
    usado: f64,
    janela_min: i64,
    zera_em: i64,
}

#[derive(Default)]
struct EstSessao {
    titulo: Option<String>,
    /// renomeada pela pessoa (o título dela vale mais que o do agente)
    proprio: bool,
    cwd: Option<String>,
    modelo: Option<String>,
    ramo: Option<String>,
    /// (ts, tokens) dos últimos 30 minutos
    recentes: Vec<(i64, u64)>,
    /// (ts, tokens) para o total de 7 dias
    total: Vec<(i64, u64)>,
    ultimo: i64,
}
impl EstSessao {
    fn soma(&mut self, ts: i64, tok: u64) {
        self.recentes.push((ts, tok));
        self.total.push((ts, tok));
        self.ultimo = self.ultimo.max(ts);
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Fonte {
    Claude,
    Codex,
    Antigravity,
    Cursor,
    Copilot,
}

struct Estado {
    casa: PathBuf,
    /// chave "c:<sessionId>" (Claude) / "x:<id>" (Codex) / "a:<id>" (Antigravity) / "u:<id>" (Cursor) / "p:<id>" (Copilot)
    sessoes: HashMap<String, EstSessao>,
    /// arquivo do Codex -> o id da conversa (da linha session_meta)
    codex_ids: HashMap<PathBuf, String>,
    codex_titulos: HashMap<String, String>,
    pos: HashMap<PathBuf, u64>,
    claude: Vec<(i64, u64)>,
    claude_ids: HashSet<String>,
    codex: Vec<(i64, u64)>,
    /// o último total de cada arquivo do Codex, para não contar a mesma linha repetida
    codex_total: HashMap<PathBuf, u64>,
    antigravity: Vec<(i64, u64)>,
    cursor: Vec<(i64, u64)>,
    copilot: Vec<(i64, u64)>,
    rl: Vec<Amostra>,
    codex_plano: Option<String>,
    /// passadas desde a última varredura completa
    desde_varrer: u32,
    /// logs escritos na hora antes da última varredura, relidos a cada passada até a próxima
    quentes: Vec<(PathBuf, Fonte)>,
    /// Cache incremental do `~/.t3/userdata/usage-summary-cache-v1.json` ((tam, mtime_s, dia_local), resumo por provedor)
    t3_cache_sig: (u64, u64, i64),
    t3_por_prov: HashMap<String, T3ProvStats>,
    t3_totais: T3CodeEstado,
    /// Cache do complemento CodexBar (última tentativa Unix, último sucesso Unix, URL usada, origem, lista parseada)
    cb_tentado_em: i64,
    cb_lido_em: i64,
    cb_ultima_url: String,
    cb_origem: Option<String>,
    cb_itens: Vec<CodexBarItem>,
}
#[derive(Clone, Default)]
struct T3ProvStats {
    custo_hoje: f64,
    custo_semana: f64,
    custo_mes: f64,
    economia_cache: f64,
    tokens_hoje: u64,
    diario_91: Diario91,
}
#[derive(Clone, Default, Debug)]
pub struct CodexBarItem {
    pub provider_id: String,
    pub display_name: String,
    pub plano: Option<String>,
    pub limites: Vec<Limite>,
    pub custo_hoje_usd: f64,
    pub custo_mes_usd: f64,
    pub status_ok: Option<bool>,
}
impl Estado {
    fn novo() -> Estado {
        Estado {
            casa: std::env::var_os("USERPROFILE").map(PathBuf::from).unwrap_or_default(),
            sessoes: HashMap::new(),
            codex_ids: HashMap::new(),
            codex_titulos: HashMap::new(),
            pos: HashMap::new(),
            claude: Vec::new(),
            claude_ids: HashSet::new(),
            codex: Vec::new(),
            codex_total: HashMap::new(),
            antigravity: Vec::new(),
            cursor: Vec::new(),
            copilot: Vec::new(),
            rl: Vec::new(),
            codex_plano: None,
            desde_varrer: u32::MAX,
            quentes: Vec::new(),
            t3_cache_sig: (0, 0, 0),
            t3_por_prov: HashMap::new(),
            t3_totais: T3CodeEstado::default(),
            cb_tentado_em: 0,
            cb_lido_em: 0,
            cb_ultima_url: String::new(),
            cb_origem: None,
            cb_itens: Vec::new(),
        }
    }
    fn passada(&mut self) -> Resumo {
        let agora = agora();
        let desde = SystemTime::now() - Duration::from_secs(GUARDA_S as u64);
        let dir_claude = std::env::var_os("CLAUDE_CONFIG_DIR").map(PathBuf::from).unwrap_or_else(|| self.casa.join(".claude")).join("projects");
        let dir_codex = std::env::var_os("CODEX_HOME").map(PathBuf::from).unwrap_or_else(|| self.casa.join(".codex")).join("sessions");
        let dir_agy = self.casa.join(".gemini").join("antigravity").join("brain");
        let dir_cursor = self.casa.join(".cursor").join("projects");
        let dir_copilot = self.casa.join(".copilot").join("session-state");
        let dir_t3 = t3_data_dir(&self.casa);
        let dir_t3_prov = dir_t3.join("providers");
        let (tem_claude, tem_codex, _tem_agy, tem_cursor, tem_copilot) = (
            dir_claude.is_dir(),
            dir_codex.is_dir(),
            dir_agy.is_dir() || dir_t3_prov.join("antigravity").is_dir(),
            dir_cursor.is_dir(),
            dir_copilot.is_dir(),
        );
        // varrer as pastas (centenas de projetos, quase todos só com memory/) custa caro: a varredura completa, que
        // acha os logs novos, roda a cada VARRER_A_CADA passadas; entre elas só os logs escritos há pouco são relidos
        self.desde_varrer = self.desde_varrer.saturating_add(1);
        let indice = dir_codex.with_file_name("session_index.jsonl");
        if self.desde_varrer >= VARRER_A_CADA {
            self.desde_varrer = 0;
            self.quentes.clear();
            let recente = SystemTime::now() - Duration::from_secs(3600);
            let mut vivos: HashSet<PathBuf> = HashSet::new();
            for (dir, fonte) in [
                (&dir_claude, Fonte::Claude),
                (&dir_codex, Fonte::Codex),
                (&dir_cursor, Fonte::Cursor),
                (&dir_copilot, Fonte::Copilot),
            ] {
                if !dir.is_dir() {
                    continue;
                }
                let mut v = Vec::new();
                andar(dir, desde, &mut v);
                for (p, t) in v {
                    self.ler(&p, fonte);
                    if t >= recente {
                        self.quentes.push((p.clone(), fonte));
                    }
                    vivos.insert(p);
                }
            }
            if dir_agy.is_dir() {
                let mut v = Vec::new();
                andar_antigravity(&dir_agy, desde, &mut v);
                for (p, t) in v {
                    self.ler(&p, Fonte::Antigravity);
                    if t >= recente {
                        self.quentes.push((p.clone(), Fonte::Antigravity));
                    }
                    vivos.insert(p);
                }
            }
            // Suporte completo ao T3 Code (`~/.t3/userdata/providers/...`): Antigravity ACP e outros provedores internos
            if dir_t3_prov.is_dir() {
                let mut v_t3 = Vec::new();
                andar_t3_providers(&dir_t3_prov, desde, &mut v_t3);
                for (p, t, fonte) in v_t3 {
                    self.ler(&p, fonte);
                    if t >= recente {
                        self.quentes.push((p.clone(), fonte));
                    }
                    vivos.insert(p);
                }
            }
            // logs parados antes da janela guardada não têm mais nada contado: esquecê-los (se voltarem a ser
            // escritos, são lidos do começo e as linhas velhas ficam fora da janela)
            self.pos.retain(|p, _| vivos.contains(p) || *p == indice);
            self.codex_total.retain(|p, _| vivos.contains(p));
            self.codex_ids.retain(|p, _| vivos.contains(p));
        } else {
            for (p, fonte) in std::mem::take(&mut self.quentes) {
                self.ler(&p, fonte);
                self.quentes.push((p, fonte));
            }
        }
        self.ler_titulos_codex(&indice);
        self.atualizar_t3_code(&dir_t3, agora);
        self.atualizar_codexbar(agora);

        let corte = agora - GUARDA_S;
        self.claude.retain(|e| e.0 >= corte);
        self.codex.retain(|e| e.0 >= corte);
        self.antigravity.retain(|e| e.0 >= corte);
        self.cursor.retain(|e| e.0 >= corte);
        self.copilot.retain(|e| e.0 >= corte);
        self.rl.retain(|e| e.ts >= corte);
        if self.claude_ids.len() > 200_000 {
            self.claude_ids.clear(); // os ids velhos só serviriam para linhas relidas, e as posições já evitam isso
        }
        self.claude.sort_unstable_by_key(|e| e.0);
        self.codex.sort_unstable_by_key(|e| e.0);
        self.antigravity.sort_unstable_by_key(|e| e.0);
        self.cursor.sort_unstable_by_key(|e| e.0);
        self.copilot.sort_unstable_by_key(|e| e.0);
        self.rl.sort_unstable_by_key(|e| e.ts);

        let off = fuso();
        let mut r = Resumo { agora, ..Default::default() };
        self.sessoes.retain(|_, st| st.ultimo >= corte || st.ultimo == 0);
        for (chave, st) in self.sessoes.iter_mut() {
            st.recentes.retain(|e| e.0 >= agora - 1800);
            st.total.retain(|e| e.0 >= corte);
            if st.recentes.is_empty() {
                continue;
            }
            let (provedor_nome, titulo) = if let Some(id) = chave.strip_prefix("x:") {
                ("Codex", self.codex_titulos.get(id).cloned())
            } else if chave.starts_with("a:") {
                ("Antigravity", st.titulo.clone())
            } else if chave.starts_with("u:") {
                ("Cursor", st.titulo.clone())
            } else if chave.starts_with("p:") {
                ("Copilot", st.titulo.clone())
            } else {
                ("Claude Code", st.titulo.clone())
            };
            let projeto = st.cwd.as_deref().map(nome_da_pasta).unwrap_or_default();
            r.sessoes.push(Sessao {
                provedor: provedor_nome,
                titulo: titulo.filter(|t| !t.trim().is_empty()).unwrap_or_else(|| if projeto.is_empty() { tr("Sessão") } else { projeto.clone() }),
                projeto,
                modelo: st.modelo.clone(),
                ramo: st.ramo.clone(),
                ultimo: st.ultimo,
                tok5: st.recentes.iter().filter(|e| e.0 >= agora - 300).map(|e| e.1).sum(),
                tok30: st.recentes.iter().map(|e| e.1).sum(),
                total: st.total.iter().map(|e| e.1).sum(),
            });
        }
        r.sessoes.sort_by(|a, b| b.ultimo.cmp(&a.ultimo));
        // Cria provedores sempre que houver eventos (seja da pasta padrão ou aninhados no T3 Code)
        if !self.claude.is_empty() {
            let mut p = provedor("Claude Code", &self.claude, agora, off);
            p.bloco = bloco_atual(&self.claude, agora);
            p.fonte = if tem_claude { "Local".into() } else { "T3 Code".into() };
            r.claude = Some(p);
        }
        if !self.codex.is_empty() || !self.rl.is_empty() {
            let mut p = provedor("Codex", &self.codex, agora, off);
            p.limites = limites(&self.rl, agora);
            p.plano = self.codex_plano.clone();
            p.fonte = if tem_codex { "Local".into() } else { "T3 Code".into() };
            r.codex = Some(p);
        }
        if !self.antigravity.is_empty() {
            let mut p = provedor("Antigravity", &self.antigravity, agora, off);
            p.bloco = bloco_atual(&self.antigravity, agora);
            p.fonte = if self.t3_totais.instalado { "T3 Code".into() } else { "Local".into() };
            r.antigravity = Some(p);
        }
        if !self.cursor.is_empty() {
            let mut p = provedor("Cursor", &self.cursor, agora, off);
            p.bloco = bloco_atual(&self.cursor, agora);
            p.fonte = if tem_cursor { "Local".into() } else { "T3 Code".into() };
            r.cursor = Some(p);
        }
        if !self.copilot.is_empty() {
            let mut p = provedor("Copilot", &self.copilot, agora, off);
            p.bloco = bloco_atual(&self.copilot, agora);
            p.fonte = if tem_copilot { "Local".into() } else { "T3 Code".into() };
            r.copilot = Some(p);
        }

        // Mescla custos reais por modelo, economia de cache e heatmap de 91 dias vindos do T3 Code
        r.t3_code = self.t3_totais.clone();
        r.t3_code.sessoes_t3 = r.sessoes.len();
        mesclar_t3(&mut r, &self.t3_por_prov, agora);

        // Mescla cotas, planos, resets e provedores extras vindos do complemento CodexBar
        if !self.cb_itens.is_empty() {
            r.codexbar_origem = self.cb_origem.clone();
            r.codexbar_atualizado_em = self.cb_lido_em;
            let origem = self.cb_origem.as_deref().unwrap_or("CodexBar");
            mesclar_codexbar(&mut r, &self.cb_itens, origem, agora);
        }
        r
    }
    /// Lê `server-runtime.json` e `usage-summary-cache-v1.json` do T3 Code (`~/.t3/userdata`) de forma incremental.
    fn atualizar_t3_code(&mut self, dir_t3: &Path, agora: i64) {
        let mut st = T3CodeEstado {
            instalado: dir_t3.is_dir(),
            ..Default::default()
        };
        if !st.instalado {
            self.t3_totais = st;
            self.t3_por_prov.clear();
            return;
        }
        // Detecta processo ativo do T3 Code via `server-runtime.json`
        if let Ok(raw) = std::fs::read_to_string(dir_t3.join("server-runtime.json")) {
            if let Ok(v) = serde_json::from_str::<Value>(&raw) {
                let pid = v["pid"].as_u64().unwrap_or(0) as u32;
                st.porta = v["port"].as_u64().unwrap_or(0) as u16;
                st.versao = v["serverVersion"].as_str().unwrap_or("").to_string();
                st.rodando = pid > 0 && processo_vivo(pid);
            }
        }
        // Cache incremental de `usage-summary-cache-v1.json` (inclui dia local para virar na meia-noite)
        let cache_p = dir_t3.join("usage-summary-cache-v1.json");
        let off = fuso();
        let hoje_dias = (agora + off).div_euclid(86400);
        if let Ok(meta) = std::fs::metadata(&cache_p) {
            let mtime_s = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_secs())
                .unwrap_or(0);
            let sig = (meta.len(), mtime_s, hoje_dias);
            if sig != self.t3_cache_sig {
                if let Ok(raw) = std::fs::read_to_string(&cache_p) {
                    if let Some((por_prov, tot)) = parse_t3_summary_json(&raw, agora, off) {
                        self.t3_por_prov = por_prov;
                        self.t3_cache_sig = sig;
                        st.custo_hoje_usd = tot.custo_hoje_usd;
                        st.custo_semana_usd = tot.custo_semana_usd;
                        st.custo_mes_usd = tot.custo_mes_usd;
                        st.economia_cache_usd = tot.economia_cache_usd;
                        st.tokens_hoje = tot.tokens_hoje;
                        st.tokens_semana = tot.tokens_semana;
                        st.tokens_mes = tot.tokens_mes;
                        st.diario_91 = tot.diario_91;
                    } else {
                        // Arquivo em escrita parcial: mantém o último snapshot válido sem zerar
                        st.custo_hoje_usd = self.t3_totais.custo_hoje_usd;
                        st.custo_semana_usd = self.t3_totais.custo_semana_usd;
                        st.custo_mes_usd = self.t3_totais.custo_mes_usd;
                        st.economia_cache_usd = self.t3_totais.economia_cache_usd;
                        st.tokens_hoje = self.t3_totais.tokens_hoje;
                        st.tokens_semana = self.t3_totais.tokens_semana;
                        st.tokens_mes = self.t3_totais.tokens_mes;
                        st.diario_91 = self.t3_totais.diario_91;
                    }
                }
            } else {
                st.custo_hoje_usd = self.t3_totais.custo_hoje_usd;
                st.custo_semana_usd = self.t3_totais.custo_semana_usd;
                st.custo_mes_usd = self.t3_totais.custo_mes_usd;
                st.economia_cache_usd = self.t3_totais.economia_cache_usd;
                st.tokens_hoje = self.t3_totais.tokens_hoje;
                st.tokens_semana = self.t3_totais.tokens_semana;
                st.tokens_mes = self.t3_totais.tokens_mes;
                st.diario_91 = self.t3_totais.diario_91;
            }
        } else {
            self.t3_cache_sig = (0, 0, 0);
            self.t3_por_prov.clear();
        }
        self.t3_totais = st;
    }
    /// Consulta o complemento CodexBar em cadência leve (60 s na tomada, 180 s na bateria) ou sob demanda.
    fn atualizar_codexbar(&mut self, agora: i64) {
        let forcado = FORCAR_CB.swap(false, Ordering::SeqCst);
        if !codexbar_ativo() {
            self.cb_itens.clear();
            self.cb_origem = None;
            self.cb_lido_em = 0;
            self.cb_tentado_em = 0;
            return;
        }
        let url = codexbar_url();
        let url_mudou = url != self.cb_ultima_url;
        if url_mudou {
            self.cb_ultima_url = url.clone();
            self.cb_itens.clear();
            self.cb_origem = None;
            self.cb_lido_em = 0;
        }
        let intervalo = if na_bateria() { 180 } else { 60 };
        if !forcado && !url_mudou && agora - self.cb_tentado_em < intervalo {
            // Expira dados antigos (> 15 min sem leitura bem-sucedida)
            if self.cb_lido_em > 0 && agora - self.cb_lido_em > 900 {
                self.cb_itens.clear();
                self.cb_origem = None;
            }
            return;
        }
        self.cb_tentado_em = agora;
        if let Some((json, origem)) = comum::codexbar::consultar_uso_json(&url) {
            let parsed = parse_codexbar_json(&json, agora);
            if !parsed.is_empty() {
                self.cb_itens = parsed;
                self.cb_origem = Some(origem.to_string());
                self.cb_lido_em = agora;
            }
        } else if self.cb_lido_em > 0 && agora - self.cb_lido_em > 900 {
            self.cb_itens.clear();
            self.cb_origem = None;
        }
    }
    fn ler(&mut self, p: &Path, fonte: Fonte) {
        let Ok(mut f) = std::fs::File::open(p) else { return };
        let tam = f.metadata().map(|m| m.len()).unwrap_or(0);
        let mut ini = *self.pos.get(p).unwrap_or(&0);
        if tam < ini {
            ini = 0; // reescrito
        }
        if tam == ini || f.seek(SeekFrom::Start(ini)).is_err() {
            return;
        }
        let mut r = BufReader::with_capacity(1 << 16, (&mut f).take(tam - ini));
        let (mut linha, mut lido) = (Vec::new(), 0u64);
        loop {
            linha.clear();
            match r.read_until(b'\n', &mut linha) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    if linha.last() != Some(&b'\n') {
                        break; // pela metade: na próxima passada
                    }
                    lido += n as u64;
                    if let Ok(s) = std::str::from_utf8(&linha) {
                        match fonte {
                            Fonte::Claude => self.linha_claude(s),
                            Fonte::Codex => self.linha_codex(s, p),
                            Fonte::Antigravity => self.linha_antigravity(s, p),
                            Fonte::Cursor => self.linha_cursor(s, p),
                            Fonte::Copilot => self.linha_copilot(s, p),
                        }
                    }
                }
            }
        }
        self.pos.insert(p.to_path_buf(), ini + lido);
    }
    fn linha_claude(&mut self, s: &str) {
        if s.contains("\"type\":\"ai-title\"") || s.contains("\"type\":\"custom-title\"") {
            if let Ok(v) = serde_json::from_str::<Value>(s) {
                let proprio = v["type"] == "custom-title";
                let t = if proprio { v["customTitle"].as_str() } else { v["aiTitle"].as_str() };
                if let (Some(id), Some(t)) = (v["sessionId"].as_str(), t) {
                    let st = self.sessoes.entry(format!("c:{id}")).or_default();
                    if proprio || !st.proprio {
                        st.titulo = Some(t.to_string());
                        st.proprio |= proprio;
                    }
                }
            }
            return;
        }
        if !s.contains("\"type\":\"assistant\"") || !s.contains("\"usage\"") {
            return;
        }
        let Ok(v) = serde_json::from_str::<Value>(s) else { return };
        let m = &v["message"];
        let u = &m["usage"];
        if v["type"] != "assistant" || !u.is_object() {
            return;
        }
        let Some(ts) = v["timestamp"].as_str().and_then(iso) else { return };
        if let Some(id) = m["id"].as_str() {
            if !self.claude_ids.insert(format!("{id}:{}", v["requestId"].as_str().unwrap_or(""))) {
                return;
            }
        }
        let g = |k: &str| u[k].as_u64().unwrap_or(0);
        let tok = g("input_tokens") + g("cache_creation_input_tokens") + g("output_tokens");
        if tok == 0 {
            return;
        }
        self.claude.push((ts, tok));
        if let Some(id) = v["sessionId"].as_str() {
            let st = self.sessoes.entry(format!("c:{id}")).or_default();
            st.soma(ts, tok);
            // as linhas dos subagentes trazem o id da sessão principal: fica a pasta e o modelo da conversa principal
            if v["isSidechain"] != true || st.cwd.is_none() {
                if let Some(c) = v["cwd"].as_str() {
                    st.cwd = Some(c.to_string());
                }
                if let Some(md) = m["model"].as_str().filter(|md| !md.starts_with('<')) {
                    st.modelo = Some(md.to_string());
                }
                st.ramo = v["gitBranch"].as_str().filter(|b| !b.is_empty() && *b != "HEAD").map(String::from);
            }
        }
    }
    fn linha_codex(&mut self, s: &str, p: &Path) {
        if s.contains("\"type\":\"session_meta\"") || s.contains("\"type\":\"turn_context\"") {
            if let Ok(v) = serde_json::from_str::<Value>(s) {
                let pl = &v["payload"];
                if v["type"] == "session_meta" {
                    if let Some(id) = pl["id"].as_str() {
                        self.codex_ids.insert(p.to_path_buf(), id.to_string());
                        let st = self.sessoes.entry(format!("x:{id}")).or_default();
                        st.cwd = pl["cwd"].as_str().map(String::from);
                        st.ramo = pl["git"]["branch"].as_str().map(String::from);
                    }
                } else if let Some(id) = self.codex_ids.get(p) {
                    let st = self.sessoes.entry(format!("x:{id}")).or_default();
                    if let Some(md) = pl["model"].as_str() {
                        st.modelo = Some(md.to_string());
                    }
                    if let Some(c) = pl["cwd"].as_str() {
                        st.cwd = Some(c.to_string());
                    }
                }
            }
            return;
        }
        if !s.contains("\"token_count\"") {
            return;
        }
        let Ok(v) = serde_json::from_str::<Value>(s) else { return };
        let pl = &v["payload"];
        if pl["type"] != "token_count" {
            return;
        }
        let Some(ts) = v["timestamp"].as_str().and_then(iso) else { return };
        let info = &pl["info"];
        if let Some(total) = info["total_token_usage"]["total_tokens"].as_u64() {
            // a mesma linha repetida (o total não mudou) não conta de novo
            if self.codex_total.insert(p.to_path_buf(), total) != Some(total) {
                let u = &info["last_token_usage"];
                let g = |k: &str| u[k].as_u64().unwrap_or(0);
                let tok = g("input_tokens").saturating_sub(g("cached_input_tokens")) + g("output_tokens");
                if tok > 0 {
                    self.codex.push((ts, tok));
                    if let Some(id) = self.codex_ids.get(p) {
                        self.sessoes.entry(format!("x:{id}")).or_default().soma(ts, tok);
                    }
                }
            }
        }
        let rl = &pl["rate_limits"];
        if let Some(plano) = rl["plan_type"].as_str() {
            self.codex_plano = Some(plano.to_string());
        }
        for (chave, vaga) in [("primary", 0u8), ("secondary", 1)] {
            let w = &rl[chave];
            if let Some(usado) = w["used_percent"].as_f64() {
                self.rl.push(Amostra { ts, vaga, rotulo: "", usado, janela_min: w["window_minutes"].as_i64().unwrap_or(0), zera_em: w["resets_at"].as_i64().unwrap_or(0) });
            }
        }
    }
    /// ~/.gemini/antigravity/brain/<id>/.system_generated/logs/transcript.jsonl
    fn linha_antigravity(&mut self, s: &str, p: &Path) {
        let conv_id = p
            .parent()
            .and_then(|d| d.parent())
            .and_then(|d| d.parent())
            .and_then(|d| d.file_name())
            .and_then(|n| n.to_str())
            .unwrap_or("");
        if s.contains("\"USER_INPUT\"") {
            if !conv_id.is_empty() {
                let chave = format!("a:{conv_id}");
                if self.sessoes.get(&chave).and_then(|st| st.titulo.as_ref()).is_none() {
                    if let Ok(v) = serde_json::from_str::<Value>(s) {
                        if let Some(c) = v["content"].as_str() {
                            if let Some(t) = titulo_antigravity(c) {
                                self.sessoes.entry(chave).or_default().titulo = Some(t);
                            }
                        }
                    }
                }
            }
            return;
        }
        if !s.contains("\"input_tokens\"") && !s.contains("\"output_tokens\"") {
            return;
        }
        let Ok(v) = serde_json::from_str::<Value>(s) else { return };
        let Some(ts) = v["created_at"].as_str().and_then(iso) else { return };
        let tok = v["input_tokens"].as_u64().unwrap_or(0) + v["output_tokens"].as_u64().unwrap_or(0);
        if tok == 0 {
            return;
        }
        self.antigravity.push((ts, tok));
        if !conv_id.is_empty() {
            let st = self.sessoes.entry(format!("a:{conv_id}")).or_default();
            st.soma(ts, tok);
            if let Some(md) = v["model"].as_str().filter(|m| !m.is_empty()) {
                st.modelo = Some(md.to_string());
            }
        }
    }
    /// ~/.cursor/projects/*/agent-transcripts/**/*.jsonl
    fn linha_cursor(&mut self, s: &str, p: &Path) {
        if !s.contains("tokens") && !s.contains("usage") {
            return;
        }
        let Ok(v) = serde_json::from_str::<Value>(s) else { return };
        let ts = v["timestamp"].as_str().and_then(iso)
            .or_else(|| v["createdAt"].as_str().and_then(iso))
            .unwrap_or_else(agora);
        let u = if v["usage"].is_object() { &v["usage"] } else { &v };
        let g = |k: &str| u[k].as_u64().unwrap_or(0);
        let tok = g("input_tokens") + g("output_tokens") + g("prompt_tokens") + g("completion_tokens");
        if tok == 0 {
            return;
        }
        self.cursor.push((ts, tok));
        let sid = p.file_stem().and_then(|x| x.to_str()).unwrap_or("cursor");
        let st = self.sessoes.entry(format!("u:{sid}")).or_default();
        st.soma(ts, tok);
        if let Some(m) = v["model"].as_str().filter(|m| !m.is_empty()) {
            st.modelo = Some(m.to_string());
        }
    }
    /// ~/.copilot/session-state/*/events.jsonl
    fn linha_copilot(&mut self, s: &str, p: &Path) {
        if !s.contains("tokens") && !s.contains("usage") {
            return;
        }
        let Ok(v) = serde_json::from_str::<Value>(s) else { return };
        let ts = v["timestamp"].as_str().and_then(iso)
            .or_else(|| v["created_at"].as_str().and_then(iso))
            .unwrap_or_else(agora);
        let u = if v["usage"].is_object() {
            &v["usage"]
        } else if v["data"]["usage"].is_object() {
            &v["data"]["usage"]
        } else {
            &v
        };
        let g = |k: &str| u[k].as_u64().unwrap_or(0);
        let tok = g("input_tokens") + g("output_tokens") + g("promptTokens") + g("completionTokens");
        if tok == 0 {
            return;
        }
        self.copilot.push((ts, tok));
        let sid = p.parent().and_then(|d| d.file_name()).and_then(|x| x.to_str()).unwrap_or("copilot");
        let st = self.sessoes.entry(format!("p:{sid}")).or_default();
        st.soma(ts, tok);
        if let Some(m) = v["model"].as_str().or_else(|| v["data"]["model"].as_str()).filter(|m| !m.is_empty()) {
            st.modelo = Some(m.to_string());
        }
    }
    /// ~/.codex/session_index.jsonl: {"id", "thread_name", "updated_at"} por linha, acrescentada a cada nome novo
    fn ler_titulos_codex(&mut self, p: &Path) {
        let Ok(mut f) = std::fs::File::open(p) else { return };
        let tam = f.metadata().map(|m| m.len()).unwrap_or(0);
        let mut ini = *self.pos.get(p).unwrap_or(&0);
        if tam < ini {
            ini = 0;
        }
        if tam == ini || f.seek(SeekFrom::Start(ini)).is_err() {
            return;
        }
        let mut buf = String::new();
        if (&mut f).take(tam - ini).read_to_string(&mut buf).is_err() {
            return;
        }
        let feito = buf.rfind('\n').map(|i| i + 1).unwrap_or(0);
        self.pos.insert(p.to_path_buf(), ini + feito as u64);
        for linha in buf[..feito].lines() {
            if let Ok(v) = serde_json::from_str::<Value>(linha) {
                if let (Some(id), Some(t)) = (v["id"].as_str(), v["thread_name"].as_str()) {
                    self.codex_titulos.insert(id.to_string(), t.to_string());
                }
            }
        }
    }
}
/// o último pedaço de um caminho ("D:\\Projetos\\WacOS" -> "WacOS")
fn nome_da_pasta(p: &str) -> String {
    let t = p.trim_end_matches(['\\', '/']);
    t.rsplit(['\\', '/']).next().unwrap_or(t).to_string()
}
/// "claude-opus-5-5" -> "Opus 5.5", "claude-sonnet-4-5-20250929" -> "Sonnet 4.5"; os outros ficam como estão
pub fn nome_do_modelo(m: &str) -> String {
    let Some(resto) = m.strip_prefix("claude-") else { return m.to_string() };
    let partes: Vec<&str> = resto.split('-').filter(|p| !(p.len() == 8 && p.bytes().all(|b| b.is_ascii_digit()))).collect();
    let Some((nome, versao)) = partes.split_first() else { return m.to_string() };
    let mut n = nome.to_string();
    if let Some(c) = n.get_mut(0..1) {
        c.make_ascii_uppercase();
    }
    if versao.is_empty() {
        n
    } else {
        format!("{n} {}", versao.join("."))
    }
}
/// extrai a primeira linha útil dentro de `<USER_REQUEST>...</USER_REQUEST>` para usar como título da sessão
fn titulo_antigravity(content: &str) -> Option<String> {
    let body = content
        .split_once("<USER_REQUEST>")
        .map(|(_, rest)| rest.split("</USER_REQUEST>").next().unwrap_or(rest))
        .unwrap_or(content);
    let line = body.lines().map(str::trim).find(|l| !l.is_empty())?;
    let mut out = String::new();
    for ch in line.chars().take(60) {
        out.push(ch);
    }
    if out.is_empty() { None } else { Some(out) }
}
/// cada pasta em `~/.gemini/antigravity/brain/<id>` tem `.system_generated/logs/transcript.jsonl`
fn andar_antigravity(dir: &Path, desde: SystemTime, out: &mut Vec<(PathBuf, SystemTime)>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        if !e.file_type().map(|ft| ft.is_dir()).unwrap_or(false) {
            continue;
        }
        let p = e.path().join(".system_generated").join("logs").join("transcript.jsonl");
        if let Some(t) = std::fs::metadata(&p).and_then(|m| m.modified()).ok().filter(|t| *t >= desde) {
            out.push((p, t));
        }
    }
}
/// os *.jsonl dentro de `dir` mudados desde `desde`, com a hora da mudança
fn andar(dir: &Path, desde: SystemTime, out: &mut Vec<(PathBuf, SystemTime)>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let Ok(ft) = e.file_type() else { continue };
        if ft.is_dir() {
            // sem logs nessas (memória, saídas de ferramentas guardadas): pular corta a varredura pela metade
            let n = e.file_name();
            if n != "memory" && n != "tool-results" {
                andar(&e.path(), desde, out);
            }
            continue;
        }
        let p = e.path();
        if p.extension().is_some_and(|x| x == "jsonl") {
            if let Some(t) = e.metadata().and_then(|m| m.modified()).ok().filter(|t| *t >= desde) {
                out.push((p, t));
            }
        }
    }
}
fn provedor(nome: &'static str, ev: &[(i64, u64)], agora: i64, off: i64) -> Provedor {
    let dia = (agora + off).div_euclid(86400) * 86400 - off;
    let hora = agora.div_euclid(3600) * 3600;
    let mut p = Provedor { nome, ultimo: ev.last().map(|e| e.0).unwrap_or(0), ..Default::default() };
    for &(ts, tok) in ev {
        if ts >= agora - 300 {
            p.tok5 += tok;
        }
        if ts >= agora - 1800 {
            p.tok30 += tok;
        }
        if ts >= dia {
            p.hoje += tok;
        }
        let h = (hora - ts.div_euclid(3600) * 3600) / 3600;
        if (0..24).contains(&h) {
            p.por_hora[23 - h as usize] += tok;
        }
    }
    p
}
/// blocos de 5 h como o ccusage: um começa na hora da primeira mensagem depois do fim do anterior
fn bloco_atual(ev: &[(i64, u64)], agora: i64) -> Option<(i64, u64)> {
    let mut cur: Option<(i64, u64)> = None;
    for &(ts, tok) in ev {
        match cur {
            Some((ini, ref mut t)) if ts < ini + BLOCO_S => *t += tok,
            _ => cur = Some((ts.div_euclid(3600) * 3600, tok)),
        }
    }
    cur.filter(|(ini, _)| agora < ini + BLOCO_S)
}
/// o nome de uma janela pelos minutos dela
fn rotulo_da_janela(min: i64) -> (&'static str, i64) {
    match min {
        300 => (ROT_5H, 0),
        10080 => (ROT_SEMANA, 0),
        43200 => ("Limite de 30 dias", 0),
        m if m > 0 && m % 1440 == 0 => ("Limite de %1 dias", m / 1440),
        m if m > 0 && m % 60 == 0 => ("Limite de %1 horas", m / 60),
        m if m > 0 => ("Limite de %1 min", m),
        _ => ("Limite", 0),
    }
}
/// o último relato de cada janela, mais quantos pontos ela andou nos últimos 5 / 30 minutos
fn limites(rl: &[Amostra], agora: i64) -> Vec<Limite> {
    // a mesma janela pode trazer horas de zerar com alguns segundos de diferença entre um relato e outro
    let mesma = |a: i64, b: i64| a == 0 || b == 0 || (a - b).abs() < 120;
    let mut out = Vec::new();
    for vaga in 0..8u8 {
        let s: Vec<&Amostra> = rl.iter().filter(|r| r.vaga == vaga).collect();
        let Some(ult) = s.last() else { continue };
        let (rotulo, n) = if ult.rotulo.is_empty() { rotulo_da_janela(ult.janela_min) } else { (ult.rotulo, 0) };
        if ult.zera_em > 0 && ult.zera_em <= agora {
            // a janela virou desde o último relato: recomeça do zero
            out.push(Limite { rotulo, n, ..Default::default() });
            continue;
        }
        // o valor no instante t: o relato mais novo até t na mesma janela (uma virada no meio conta do zero)
        let em = |t: i64| -> f64 {
            match s.iter().rev().find(|r| r.ts <= t) {
                Some(r) if mesma(r.zera_em, ult.zera_em) => r.usado,
                Some(_) => 0.0,
                None => s.first().filter(|r| mesma(r.zera_em, ult.zera_em)).map(|r| r.usado).unwrap_or(0.0),
            }
        };
        let d = |seg: i64| (ult.usado - em(agora - seg)).max(0.0);
        out.push(Limite {
            rotulo,
            n,
            usado: ult.usado,
            zera_em: ult.zera_em,
            janela_min: ult.janela_min,
            reset_texto: None,
            d5: d(300),
            d30: d(1800),
        });
    }
    out
}

// ================= formatação
/// 950 → "950", 12 300 → "12k", 4 500 000 → "4.5M"
pub fn compacto(n: f64) -> String {
    let a = n.abs();
    if a >= 1e9 {
        format!("{:.1}B", n / 1e9)
    } else if a >= 1e6 {
        format!("{:.1}M", n / 1e6)
    } else if a >= 1e4 {
        format!("{:.0}k", n / 1e3)
    } else if a >= 1e3 {
        format!("{:.1}k", n / 1e3)
    } else {
        format!("{n:.0}")
    }
}
/// segundos → "2 h 05 min", "5 min", "3 d 4 h"
pub fn tempo(seg: i64) -> String {
    let s = seg.max(0);
    let (d, h, m) = (s / 86400, s % 86400 / 3600, s % 3600 / 60);
    if d > 0 {
        tr("%1 d %2 h").replace("%1", &d.to_string()).replace("%2", &h.to_string())
    } else if h > 0 {
        tr("%1 h %2 min").replace("%1", &h.to_string()).replace("%2", &format!("{m:02}"))
    } else {
        let m = m.max(if s > 0 { 1 } else { 0 });
        tr("%1 min").replace("%1", &m.to_string())
    }
}
/// uma porcentagem como se lê no idioma (no turco o sinal vem antes: %34)
pub fn pct(v: f64) -> String {
    if comum::idioma::code() == "tr" {
        format!("%{v:.0}")
    } else {
        format!("{v:.0}%")
    }
}

// ================= T3 Code (`~/.t3/userdata`) + CodexBar JSON bridge

pub fn t3_data_dir(casa: &Path) -> PathBuf {
    std::env::var_os("T3_DATA_DIR")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| casa.join(".t3").join("userdata"))
}

fn processo_vivo(pid: u32) -> bool {
    use comum::windows::Win32::Foundation::{CloseHandle, STILL_ACTIVE};
    use comum::windows::Win32::System::Threading::{GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
    unsafe {
        let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            return false;
        };
        let mut code = 0u32;
        let ok = GetExitCodeProcess(h, &mut code).is_ok() && code == STILL_ACTIVE.0 as u32;
        let _ = CloseHandle(h);
        ok
    }
}

/// Foca uma janela existente do T3 Code ou abre o aplicativo instalado no Windows.
pub fn abrir_t3_code() -> bool {
    use comum::windows::Win32::Foundation::{BOOL, HWND, LPARAM};
    use comum::windows::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetWindowTextW, IsIconic, IsWindowVisible, SetForegroundWindow, ShowWindow, SW_RESTORE,
    };

    unsafe extern "system" fn proc_enum(hwnd: HWND, lp: LPARAM) -> BOOL {
        if !IsWindowVisible(hwnd).as_bool() {
            return BOOL(1);
        }
        let mut buf = [0u16; 128];
        let n = GetWindowTextW(hwnd, &mut buf);
        if n > 0 {
            let t = String::from_utf16_lossy(&buf[..n as usize]).to_ascii_lowercase();
            if t.contains("t3 code") {
                *(lp.0 as *mut isize) = hwnd.0 as isize;
                return BOOL(0);
            }
        }
        BOOL(1)
    }

    let mut found: isize = 0;
    unsafe {
        let _ = EnumWindows(Some(proc_enum), LPARAM(&mut found as *mut isize as isize));
        if found != 0 {
            let hw = HWND(found as *mut _);
            if IsIconic(hw).as_bool() {
                let _ = ShowWindow(hw, SW_RESTORE);
            }
            let _ = SetForegroundWindow(hw);
            return true;
        }
    }

    // Tenta executáveis comuns do T3 Code no Windows
    if let Some(la) = std::env::var_os("LOCALAPPDATA") {
        let base = PathBuf::from(la).join("Programs");
        for cand in [
            base.join("t3-code").join("T3 Code.exe"),
            base.join("T3 Code").join("T3 Code.exe"),
            base.join("t3code").join("T3 Code.exe"),
        ] {
            if cand.is_file() {
                return comum::shell_open(&cand.to_string_lossy(), None);
            }
        }
    }
    comum::shell_open("t3", None)
}

/// Descobre logs dos provedores gerenciados dentro de `~/.t3/userdata/providers/`:
/// - `antigravity/<hash>/antigravity-acp/brain/<id>/.system_generated/logs/transcript.jsonl`
/// - `claude/...`, `codex/...`, `cursor/...`, `copilot/...`
fn andar_t3_providers(dir: &Path, desde: SystemTime, out: &mut Vec<(PathBuf, SystemTime, Fonte)>) {
    let agy_root = dir.join("antigravity");
    if let Ok(rd) = std::fs::read_dir(&agy_root) {
        for inst in rd.flatten() {
            if !inst.file_type().map(|ft| ft.is_dir()).unwrap_or(false) {
                continue;
            }
            let brain = inst.path().join("antigravity-acp").join("brain");
            if brain.is_dir() {
                let mut v = Vec::new();
                andar_antigravity(&brain, desde, &mut v);
                for (p, t) in v {
                    out.push((p, t, Fonte::Antigravity));
                }
            }
        }
    }
    for (sub, fonte) in [
        ("claude", Fonte::Claude),
        ("codex", Fonte::Codex),
        ("cursor", Fonte::Cursor),
        ("copilot", Fonte::Copilot),
    ] {
        let d = dir.join(sub);
        if d.is_dir() {
            let mut v = Vec::new();
            andar(&d, desde, &mut v);
            for (p, t) in v {
                out.push((p, t, fonte));
            }
        }
    }
}

/// Converte `"YYYY-MM-DD"` em dias inteiros desde 1970-01-01.
fn dia_para_dias(s: &str) -> Option<i64> {
    if s.len() < 10 {
        return None;
    }
    let y: i64 = s.get(0..4)?.parse().ok()?;
    let m: i64 = s.get(5..7)?.parse().ok()?;
    let d: i64 = s.get(8..10)?.parse().ok()?;
    let y2 = if m <= 2 { y - 1 } else { y };
    let era = y2.div_euclid(400);
    let yoe = y2 - era * 400;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    Some(era * 146097 + doe - 719468)
}

/// Faz o parse do `usage-summary-cache-v1.json` do T3 Code, agregando custos reais por modelo,
/// economia de cache e o histórico real de 91 dias (13 semanas) por provedor.
fn parse_t3_summary_json(raw: &str, agora: i64, off: i64) -> Option<(HashMap<String, T3ProvStats>, T3CodeEstado)> {
    let mut por_prov: HashMap<String, T3ProvStats> = HashMap::new();
    let mut tot = T3CodeEstado {
        instalado: true,
        ..Default::default()
    };
    let v = serde_json::from_str::<Value>(raw).ok()?;
    let entries = v["entries"].as_array()?;
    let best = entries
        .iter()
        .max_by_key(|e| e["summary"]["buckets"].as_array().map(|b| b.len()).unwrap_or(0))?;
    let buckets = best["summary"]["buckets"].as_array()?;
    let hoje_dias = (agora + off).div_euclid(86400);

    for b in buckets {
        let Some(day_s) = b["day"].as_str() else { continue };
        let Some(b_dias) = dia_para_dias(day_s) else { continue };
        let diff = hoje_dias - b_dias;
        if diff < 0 {
            continue;
        }
        let prov_id = b["provider"].as_str().unwrap_or("other").to_ascii_lowercase();
        let cost = b["costUsd"].as_f64().unwrap_or(0.0);
        let saved = b["cacheSavingsUsd"].as_f64().unwrap_or(0.0);
        let t = &b["totals"];
        let tok = t["uncachedInputTokens"].as_u64().unwrap_or(0)
            + t["cacheCreationTokens"].as_u64().unwrap_or(0)
            + t["outputTokens"].as_u64().unwrap_or(0)
            + t["reasoningTokens"].as_u64().unwrap_or(0);

        let ps = por_prov.entry(prov_id).or_default();
        if diff == 0 {
            ps.custo_hoje += cost;
            ps.tokens_hoje += tok;
            tot.custo_hoje_usd += cost;
            tot.tokens_hoje += tok;
        }
        if diff < 7 {
            ps.custo_semana += cost;
            tot.custo_semana_usd += cost;
            tot.tokens_semana += tok;
        }
        if diff < 30 {
            ps.custo_mes += cost;
            ps.economia_cache += saved;
            tot.custo_mes_usd += cost;
            tot.economia_cache_usd += saved;
            tot.tokens_mes += tok;
        }
        if diff < 91 {
            let idx = (90 - diff) as usize;
            let weight = tok.max((cost * 10_000.0) as u64);
            ps.diario_91[idx] = ps.diario_91[idx].saturating_add(weight);
            tot.diario_91[idx] = tot.diario_91[idx].saturating_add(weight);
        }
    }
    Some((por_prov, tot))
}

fn mesclar_t3(r: &mut Resumo, por_prov: &HashMap<String, T3ProvStats>, agora: i64) {
    let aplica = |slot: &mut Option<Provedor>, nome: &'static str, st: &T3ProvStats| {
        let p = slot.get_or_insert_with(|| Provedor {
            nome,
            ultimo: if st.tokens_hoje > 0 { agora } else { 0 },
            hoje: st.tokens_hoje,
            fonte: "T3 Code".into(),
            ..Default::default()
        });
        if p.hoje == 0 && st.tokens_hoje > 0 {
            p.hoje = st.tokens_hoje;
        }
        p.custo_hoje_usd = st.custo_hoje;
        p.custo_semana_usd = st.custo_semana;
        p.custo_mes_usd = st.custo_mes;
        p.economia_cache_usd = st.economia_cache;
        p.diario_91 = st.diario_91;
        if p.fonte.is_empty() || p.fonte == "Local" {
            p.fonte = "T3 Code".into();
        }
    };
    if let Some(st) = por_prov.get("claude") {
        aplica(&mut r.claude, "Claude Code", st);
    }
    if let Some(st) = por_prov.get("codex") {
        aplica(&mut r.codex, "Codex", st);
    }
    if let Some(st) = por_prov.get("antigravity") {
        aplica(&mut r.antigravity, "Antigravity", st);
    }
    if let Some(st) = por_prov.get("cursor") {
        aplica(&mut r.cursor, "Cursor", st);
    }
    if let Some(st) = por_prov.get("copilot") {
        aplica(&mut r.copilot, "Copilot", st);
    }
    if let Some(st) = por_prov.get("opencode") {
        aplica(&mut r.opencode, "OpenCode", st);
    }
}

fn nome_bonito_codexbar(id: &str) -> String {
    match id.to_ascii_lowercase().as_str() {
        "claude" | "claudeplatform" | "claude-code" => "Claude Code".into(),
        "codex" | "openai" => "Codex".into(),
        "cursor" => "Cursor".into(),
        "copilot" | "github-copilot" => "Copilot".into(),
        "antigravity" => "Antigravity".into(),
        "opencode" => "OpenCode".into(),
        "gemini" | "gemini-cli" => "Gemini".into(),
        "grok" | "xai" => "Grok".into(),
        "openrouter" => "OpenRouter".into(),
        "kiro" => "Kiro".into(),
        "augment" => "Augment".into(),
        "ollama" => "Ollama".into(),
        other => {
            let mut c = other.chars();
            match c.next() {
                Some(f) => format!("{}{}", f.to_uppercase(), c.as_str()),
                None => "AI".into(),
            }
        }
    }
}

fn parse_reset_ts(v: &Value) -> i64 {
    if let Some(n) = v.as_i64() {
        if n > 10_000_000_000 {
            return n / 1000;
        }
        return n;
    }
    if let Some(s) = v.as_str() {
        if let Some(t) = iso(s) {
            return t;
        }
    }
    0
}

fn parse_janela_codexbar(w: &Value, padrao_min: i64) -> Option<Limite> {
    if !w.is_object() {
        return None;
    }
    let usado = w["usedPercent"]
        .as_f64()
        .or_else(|| w["used_percent"].as_f64())
        .or_else(|| w["remainingPercent"].as_f64().map(|r| (100.0 - r).clamp(0.0, 100.0)))?;
    let janela_min = w["windowMinutes"]
        .as_i64()
        .or_else(|| w["window_minutes"].as_i64())
        .unwrap_or(padrao_min);
    let (rotulo, n) = rotulo_da_janela(janela_min);
    let zera_em = parse_reset_ts(&w["resetsAt"]).max(parse_reset_ts(&w["resets_at"]));
    let reset_texto = w["resetDescription"]
        .as_str()
        .or_else(|| w["reset_description"].as_str())
        .filter(|s| !s.trim().is_empty())
        .map(String::from);
    Some(Limite {
        rotulo,
        n,
        usado: usado.clamp(0.0, 100.0),
        zera_em,
        janela_min,
        reset_texto,
        d5: 0.0,
        d30: 0.0,
    })
}

/// Faz o parse do JSON retornado por `codexbar usage --provider all --format json` ou `codexbar serve`.
pub fn parse_codexbar_json(raw: &str, _agora: i64) -> Vec<CodexBarItem> {
    let Ok(v) = serde_json::from_str::<Value>(raw) else {
        return Vec::new();
    };
    let arr: Vec<&Value> = if let Some(a) = v.as_array() {
        a.iter().collect()
    } else if let Some(a) = v["providers"].as_array() {
        a.iter().collect()
    } else if v.is_object() && v["provider"].is_string() {
        vec![&v]
    } else {
        return Vec::new();
    };

    let mut out = Vec::new();
    for item in arr {
        let Some(pid) = item["provider"].as_str().filter(|s| !s.is_empty()) else {
            continue;
        };
        let u = if item["usage"].is_object() { &item["usage"] } else { item };
        let mut lims = Vec::new();
        for (chave, def_min) in [("primary", 300), ("secondary", 10080), ("tertiary", 43200)] {
            if let Some(l) = parse_janela_codexbar(&u[chave], def_min) {
                lims.push(l);
            }
        }
        let plano = u["identity"]["loginMethod"]
            .as_str()
            .or_else(|| u["identity"]["accountPlan"].as_str())
            .or_else(|| u["loginMethod"].as_str())
            .or_else(|| item["plan"].as_str())
            .filter(|s| !s.trim().is_empty())
            .map(String::from);
        let cost = &u["cost"];
        let custo_hoje = cost["todayUsd"]
            .as_f64()
            .or_else(|| cost["sessionCostUSD"].as_f64())
            .or_else(|| item["cost"]["todayUsd"].as_f64())
            .unwrap_or(0.0);
        let custo_mes = cost["last30DaysUsd"]
            .as_f64()
            .or_else(|| cost["monthUsd"].as_f64())
            .or_else(|| item["cost"]["last30DaysUsd"].as_f64())
            .unwrap_or(0.0);
        let status_ok = item["status"]["indicator"]
            .as_str()
            .or_else(|| u["status"]["indicator"].as_str())
            .map(|ind| ind.eq_ignore_ascii_case("none") || ind.eq_ignore_ascii_case("operational"));

        if lims.is_empty() && custo_hoje <= 0.0 && custo_mes <= 0.0 && plano.is_none() {
            continue;
        }
        out.push(CodexBarItem {
            provider_id: pid.to_ascii_lowercase(),
            display_name: nome_bonito_codexbar(pid),
            plano,
            limites: lims,
            custo_hoje_usd: custo_hoje,
            custo_mes_usd: custo_mes,
            status_ok,
        });
    }
    out
}

fn mesclar_codexbar(r: &mut Resumo, itens: &[CodexBarItem], origem: &str, agora: i64) {
    let aplica_item = |p: &mut Provedor, it: &CodexBarItem| {
        let validos: Vec<Limite> = it
            .limites
            .iter()
            .filter(|l| l.zera_em == 0 || l.zera_em > agora)
            .cloned()
            .collect();
        if !validos.is_empty() {
            p.limites = validos;
        }
        if it.plano.is_some() {
            p.plano = it.plano.clone();
        }
        if p.custo_hoje_usd <= 0.0 && it.custo_hoje_usd > 0.0 {
            p.custo_hoje_usd = it.custo_hoje_usd;
        }
        if p.custo_mes_usd <= 0.0 && it.custo_mes_usd > 0.0 {
            p.custo_mes_usd = it.custo_mes_usd;
        }
        if it.status_ok.is_some() {
            p.status_ok = it.status_ok;
        }
        p.fonte = origem.to_string();
        if p.ultimo == 0 {
            p.ultimo = agora;
        }
    };

    for it in itens {
        let slot = match it.provider_id.as_str() {
            "claude" | "claudeplatform" | "claude-code" => Some((&mut r.claude, "Claude Code")),
            "codex" | "openai" => Some((&mut r.codex, "Codex")),
            "antigravity" => Some((&mut r.antigravity, "Antigravity")),
            "cursor" => Some((&mut r.cursor, "Cursor")),
            "copilot" | "github-copilot" => Some((&mut r.copilot, "Copilot")),
            "opencode" => Some((&mut r.opencode, "OpenCode")),
            _ => None,
        };
        if let Some((opt, nome)) = slot {
            let p = opt.get_or_insert_with(|| Provedor {
                nome,
                ultimo: agora,
                ..Default::default()
            });
            aplica_item(p, it);
        } else {
            let mut p = Provedor {
                nome: "CodexBar",
                rotulo_dinamico: Some(it.display_name.clone()),
                ultimo: agora,
                ..Default::default()
            };
            aplica_item(&mut p, it);
            r.extras.push(p);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_codexbar_usage_json_with_primary_secondary_and_extra_providers() {
        let sample = r#"[
            {
                "provider": "codex",
                "source": "oauth",
                "status": { "indicator": "none" },
                "usage": {
                    "primary": { "usedPercent": 28, "windowMinutes": 300, "resetsAt": "2026-12-13T18:30:00Z" },
                    "secondary": { "usedPercent": 75, "windowMinutes": 10080, "resetsAt": "2026-12-20T12:00:00Z" },
                    "identity": { "loginMethod": "Pro" },
                    "cost": { "todayUsd": 4.25, "last30DaysUsd": 68.50 }
                }
            },
            {
                "provider": "gemini",
                "usage": {
                    "primary": { "usedPercent": 15, "windowMinutes": 1440, "resetDescription": "Resets at midnight" },
                    "identity": { "loginMethod": "AI Ultra" }
                }
            }
        ]"#;
        let agora = iso("2026-12-13T15:30:00Z").unwrap();
        let items = parse_codexbar_json(sample, agora);
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].display_name, "Codex");
        assert_eq!(items[0].plano.as_deref(), Some("Pro"));
        assert_eq!(items[0].limites.len(), 2);
        assert_eq!(items[0].limites[0].rotulo, ROT_5H);
        assert!((items[0].limites[0].usado - 28.0).abs() < 0.01);
        assert_eq!(items[0].status_ok, Some(true));

        let mut r = Resumo { agora, ..Default::default() };
        mesclar_codexbar(&mut r, &items, "CodexBar · WSL", agora);
        assert!(r.codex.is_some());
        assert_eq!(r.extras.len(), 1);
        assert_eq!(r.extras[0].titulo(), "Gemini");
        assert_eq!(r.extras[0].limites[0].reset_texto.as_deref(), Some("Resets at midnight"));
    }

    #[test]
    fn parses_t3_code_summary_cache_and_populates_91_day_heatmap() {
        let sample = r#"{
            "version": 1,
            "entries": [{
                "summary": {
                    "buckets": [
                        {
                            "day": "2026-12-13",
                            "provider": "codex",
                            "model": "gpt-6.3-astra",
                            "totals": { "uncachedInputTokens": 100000, "cachedInputTokens": 500000, "cacheCreationTokens": 0, "outputTokens": 20000, "reasoningTokens": 5000 },
                            "costUsd": 3.50,
                            "cacheSavingsUsd": 12.25
                        },
                        {
                            "day": "2026-12-10",
                            "provider": "antigravity",
                            "model": "gemini-4-neon",
                            "totals": { "uncachedInputTokens": 80000, "cachedInputTokens": 0, "cacheCreationTokens": 0, "outputTokens": 15000, "reasoningTokens": 0 },
                            "costUsd": 1.80,
                            "cacheSavingsUsd": 2.00
                        }
                    ]
                }
            }]
        }"#;
        let agora = iso("2026-12-13T14:00:00Z").unwrap();
        let (por_prov, tot) = parse_t3_summary_json(sample, agora, 0).unwrap();
        assert!((tot.custo_hoje_usd - 3.50).abs() < 0.01);
        assert!((tot.custo_semana_usd - 5.30).abs() < 0.01);
        assert!((tot.economia_cache_usd - 14.25).abs() < 0.01);
        assert!(tot.diario_91[90] > 0);
        assert!(tot.diario_91[87] > 0);
        assert!(por_prov.contains_key("codex"));
        assert!(por_prov.contains_key("antigravity"));
    }

    #[test]
    fn limit_pacing_computes_ratio_relative_to_window_elapsed() {
        let agora = 1_700_000_000;
        let l = Limite {
            rotulo: ROT_5H,
            n: 0,
            usado: 75.0,
            zera_em: agora + 2 * 3600 + 30 * 60, // metade da janela de 5h decorrida (50% esperado)
            janela_min: 300,
            ..Default::default()
        };
        let r = l.ritmo(agora).unwrap();
        assert!((r - 1.5).abs() < 0.05);
    }
}
