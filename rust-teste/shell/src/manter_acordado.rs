//! Manter Acordado (Keep Awake) para a Ilha Dinâmica: impede suspensão do PC (e opcionalmente da tela)
//! usando `SetThreadExecutionState` numa thread própria adormecida — zero polling e limpeza garantida
//! na mesma thread ao desligar ou vencer o prazo.
#![allow(dead_code)]

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};

use comum::windows::Win32::System::Power::{
    SetThreadExecutionState, ES_CONTINUOUS, ES_DISPLAY_REQUIRED, ES_SYSTEM_REQUIRED,
};

#[derive(Clone, Debug, Default)]
pub struct Estado {
    pub ativo: bool,
    pub manter_tela: bool,
    /// Segundos restantes; `None` = indefinido (∞)
    pub restante_seg: Option<u64>,
    /// Duração total escolhida em minutos (0 = indefinido)
    pub duracao_min: u32,
}

struct Interno {
    ativo: bool,
    manter_tela: bool,
    fim: Option<Instant>,
    duracao_min: u32,
    geracao: u64,
}

static DADOS: Mutex<Interno> = Mutex::new(Interno {
    ativo: false,
    manter_tela: true,
    fim: None,
    duracao_min: 0,
    geracao: 0,
});
static CV: Condvar = Condvar::new();
static THREAD_VIVA: AtomicBool = AtomicBool::new(false);
static AO_MUDAR: Mutex<Option<fn()>> = Mutex::new(None);

pub fn registrar_aviso(f: fn()) {
    if let Ok(mut g) = AO_MUDAR.lock() {
        *g = Some(f);
    }
}

fn notificar() {
    let cb = AO_MUDAR.lock().ok().and_then(|g| *g);
    if let Some(f) = cb {
        f();
    }
}

fn garantir_thread() {
    if THREAD_VIVA.swap(true, Ordering::SeqCst) {
        return;
    }
    std::thread::spawn(|| {
        let mut aplicado = false;
        loop {
            let (ativo, manter_tela, espera, gen_antes) = {
                let mut g = DADOS.lock().unwrap();
                loop {
                    if let Some(fim) = g.fim {
                        let agora = Instant::now();
                        if agora >= fim {
                            g.ativo = false;
                            g.fim = None;
                            g.duracao_min = 0;
                            g.geracao = g.geracao.wrapping_add(1);
                            drop(g);
                            if aplicado {
                                unsafe {
                                    let _ = SetThreadExecutionState(ES_CONTINUOUS);
                                }
                                aplicado = false;
                            }
                            notificar();
                            g = DADOS.lock().unwrap();
                            continue;
                        }
                        break (g.ativo, g.manter_tela, Some(fim.saturating_duration_since(agora)), g.geracao);
                    } else if g.ativo {
                        break (true, g.manter_tela, None, g.geracao);
                    } else {
                        if aplicado {
                            unsafe {
                                let _ = SetThreadExecutionState(ES_CONTINUOUS);
                            }
                            aplicado = false;
                        }
                        g = CV.wait(g).unwrap();
                    }
                }
            };

            if ativo {
                let mut flags = ES_CONTINUOUS | ES_SYSTEM_REQUIRED;
                if manter_tela {
                    flags |= ES_DISPLAY_REQUIRED;
                }
                unsafe {
                    let _ = SetThreadExecutionState(flags);
                }
                aplicado = true;
            }

            let mut g = DADOS.lock().unwrap();
            if g.geracao != gen_antes {
                continue;
            }
            match espera {
                Some(dur) => {
                    // Acorda no vencimento ou a cada 30s para refrescar a contagem na ilha se necessário
                    let fatia = dur.min(Duration::from_secs(30));
                    let (g2, _) = CV.wait_timeout(g, fatia).unwrap();
                    drop(g2);
                }
                None => {
                    while g.geracao == gen_antes && g.ativo && g.fim.is_none() {
                        g = CV.wait(g).unwrap();
                    }
                }
            }
        }
    });
}

/// Liga Keep Awake (`minutos = None` -> indefinido ∞; `Some(m)` -> `m` minutos).
pub fn ligar(minutos: Option<u32>, manter_tela: bool) {
    garantir_thread();
    {
        let mut g = DADOS.lock().unwrap();
        g.ativo = true;
        g.manter_tela = manter_tela;
        g.duracao_min = minutos.unwrap_or(0);
        g.fim = minutos.filter(|&m| m > 0).map(|m| Instant::now() + Duration::from_secs(m as u64 * 60));
        g.geracao = g.geracao.wrapping_add(1);
    }
    CV.notify_all();
    notificar();
}

pub fn desligar() {
    {
        let mut g = DADOS.lock().unwrap();
        if !g.ativo {
            return;
        }
        g.ativo = false;
        g.fim = None;
        g.duracao_min = 0;
        g.geracao = g.geracao.wrapping_add(1);
    }
    CV.notify_all();
    notificar();
}

pub fn alternar() {
    if ativo() {
        desligar();
    } else {
        ligar(None, true);
    }
}

pub fn alternar_tela() {
    let mut mudou = false;
    {
        let mut g = DADOS.lock().unwrap();
        g.manter_tela = !g.manter_tela;
        if g.ativo {
            g.geracao = g.geracao.wrapping_add(1);
            mudou = true;
        }
    }
    if mudou {
        CV.notify_all();
        notificar();
    }
}

pub fn ativo() -> bool {
    let mut g = DADOS.lock().unwrap();
    if let Some(fim) = g.fim {
        if Instant::now() >= fim {
            g.ativo = false;
            g.fim = None;
            g.duracao_min = 0;
        }
    }
    g.ativo
}

pub fn estado() -> Estado {
    let mut g = DADOS.lock().unwrap();
    if let Some(fim) = g.fim {
        let agora = Instant::now();
        if agora >= fim {
            g.ativo = false;
            g.fim = None;
            g.duracao_min = 0;
        }
    }
    Estado {
        ativo: g.ativo,
        manter_tela: g.manter_tela,
        restante_seg: g.fim.map(|f| f.saturating_duration_since(Instant::now()).as_secs()),
        duracao_min: g.duracao_min,
    }
}

/// Texto curto para a cápsula/faixa compacta: "∞", "45m", "1h35"
pub fn texto_curto(e: &Estado) -> String {
    match e.restante_seg {
        None => "∞".into(),
        Some(s) => {
            let mins = (s + 59) / 60;
            if mins >= 60 {
                format!("{}h{:02}", mins / 60, mins % 60)
            } else {
                format!("{}m", mins.max(1))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_label_formats_correctly() {
        assert_eq!(texto_curto(&Estado { ativo: true, restante_seg: None, ..Default::default() }), "∞");
        assert_eq!(texto_curto(&Estado { ativo: true, restante_seg: Some(45 * 60), ..Default::default() }), "45m");
        assert_eq!(texto_curto(&Estado { ativo: true, restante_seg: Some(95 * 60), ..Default::default() }), "1h35");
        assert_eq!(texto_curto(&Estado { ativo: true, restante_seg: Some(10), ..Default::default() }), "1m");
    }
}
