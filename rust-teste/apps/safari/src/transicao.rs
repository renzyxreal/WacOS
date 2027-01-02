//! A troca da página à vista sem piscar. Cada aba é uma janela-filha do motor e a moldura do Safari (por cima) deixa um
//! furo transparente onde a página fica. Esconder a página que sai antes de a que entra ter desenhado deixava esse furo
//! vazio por alguns quadros: aparecia o cinza do motor ou o que está atrás da janela do Safari.
//!
//! Aqui a página que sai continua à vista, por cima, até a que entra avisar que desenhou (ou 300 ms); aí ela passa para
//! baixo e só some um instante depois, porque o quadro avisado ainda leva um pouco para chegar à tela. Quando no lugar
//! dela vem algo da moldura (Página Inicial, sugestões, Visão de Abas), ela só some depois do quadro que a cobre.

use comum::app2d;
use comum::windows::Win32::Foundation::*;
use comum::windows::Win32::Graphics::Dwm::DwmFlush;
use comum::windows::Win32::UI::WindowsAndMessaging::*;
use comum::*;
use webview2_com::Microsoft::Web::WebView2::Win32::*;

use crate::{a, web, Aba};

/// o timer que desiste de esperar a página nova
pub const TIMER: usize = 16;

#[derive(Default)]
struct Estado {
    /// o número da espera (o aviso de uma troca antiga não termina a atual) e a aba esperada; None = nada pendente
    seq: u32,
    espera: Option<u32>,
    /// a moldura vai cobrir a página: esconder depois do próximo quadro
    no_quadro: bool,
    /// a aba que está de fato na tela (voltar para ela no meio da espera não tem o que esperar)
    frente: Option<u32>,
    /// a aba que já desenhou, com a anterior ainda por baixo dela
    assentando: Option<u32>,
    /// as janelas do motor que estavam à vista quando a troca começou (ficam por cima)
    por_cima: Vec<isize>,
    /// motores de abas fechadas que ainda estão à vista
    fechar: Vec<ICoreWebView2Controller>,
}
static ESTADO: Global<Option<Estado>> = Global::new(None);
fn estado() -> &'static mut Estado {
    ESTADO.get().get_or_insert_with(Estado::default)
}

/// as janelas do motor (o campo de texto do Windows também é janela-filha)
pub fn janelas_do_motor() -> Vec<HWND> {
    let mut v = Vec::new();
    unsafe {
        let mut f = GetWindow(a().hwnd, GW_CHILD).unwrap_or_default();
        while !f.0.is_null() {
            let mut cls = [0u16; 64];
            let n = GetClassNameW(f, &mut cls);
            if String::from_utf16_lossy(&cls[..n.max(0) as usize]).starts_with("Chrome_WidgetWin") {
                v.push(f);
            }
            f = GetWindow(f, GW_HWNDNEXT).unwrap_or_default();
        }
    }
    v
}

/// há alguém vendo a troca? (minimizada, escondida ou no --foto ela é direta)
fn na_tela() -> bool {
    let h = a().hwnd;
    !app2d::modo_foto() && unsafe { IsWindowVisible(h).as_bool() && !IsIconic(h).as_bool() }
}
/// a janela onde o motor desenha (neta da nossa, do processo da GPU) às vezes nasce fora da página ou com 1 px e fica assim
/// para sempre: a aba aparecia vazia. Conferida depois de cada posicionar (timer 14) e posta sobre a página
pub fn repor_desenho() {
    unsafe {
        let classe = wz("Intermediate D3D Window");
        for f in janelas_do_motor() {
            let Ok(pag) = GetWindow(f, GW_CHILD) else { continue };
            let Ok(d) = FindWindowExW(pag, None, pc(&classe), None) else { continue };
            let (mut p, mut q) = (RECT::default(), RECT::default());
            if GetWindowRect(pag, &mut p).is_err() || GetWindowRect(d, &mut q).is_err() {
                continue;
            }
            // (maior que a página é normal: o motor não encolhe a dele na hora)
            if (q.left, q.top) == (p.left, p.top) && q.right >= p.right && q.bottom >= p.bottom {
                continue;
            }
            crate::log(&format!("motor: o desenho estava fora da página ({},{} {}x{}); reposto", q.left - p.left, q.top - p.top, q.right - q.left, q.bottom - q.top));
            let _ = SetWindowPos(d, None, 0, 0, p.right - p.left, p.bottom - p.top, SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS);
        }
    }
}

fn a_vista() -> Vec<isize> {
    janelas_do_motor().into_iter().filter(|f| unsafe { IsWindowVisible(*f).as_bool() }).map(|f| f.0 as isize).collect()
}
fn empilhar(f: isize, onde: HWND) {
    unsafe {
        let _ = SetWindowPos(HWND(f as *mut _), onde, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
    }
}

fn esconder(t: &mut Aba) {
    t.visivel = false;
    if let Some(c) = &t.ctl {
        unsafe {
            let _ = c.SetIsVisible(false);
        }
    }
}

/// fecha o motor da aba que saiu da lista; se a página está à vista, só quando a próxima estiver no lugar
pub fn fechar_motor(t: &Aba) {
    let Some(c) = &t.ctl else { return };
    if t.visivel && na_tela() {
        estado().fechar.push(c.clone());
    } else {
        web::fechar(c);
    }
}

/// antes de mostrar e esconder (posicionar): `t.quer` já diz quais abas devem ficar à vista. Devolve se as que saem
/// ficam seguradas por enquanto
pub fn comecar() -> bool {
    let e = estado();
    let saindo = !e.fechar.is_empty() || a().abas.iter().any(|t| t.visivel && !t.quer);
    let entrando = a().abas.iter().any(|t| t.quer && !t.visivel);
    if !saindo && !entrando {
        // outra chamada no meio da espera: a página nova já foi mostrada, mas ainda não desenhou
        return e.espera.is_some();
    }
    if !entrando && e.assentando.is_some() && e.assentando == a().abas.get(a().atual).filter(|t| t.quer).map(|t| t.id) {
        return true; // só falta sumir a que ficou por baixo
    }
    if !na_tela() {
        for c in std::mem::take(&mut e.fechar) {
            web::fechar(&c);
        }
        return false;
    }
    let h = a().hwnd;
    let pagina = a().abas.get(a().atual).filter(|t| t.quer).and_then(|t| t.wv.clone().map(|w| (t.id, w)));
    if let (Some((id, _)), Some(x)) = (&pagina, e.espera) {
        if x != *id && e.frente == Some(*id) {
            terminar();
            return false;
        }
    }
    // trocando de novo no meio de outra troca: só a da frente está na tela; as que estão por baixo dela somem já (a pedida,
    // se é uma delas, aparece de novo)
    if e.assentando.take().is_some() || e.espera.is_some_and(|x| pagina.as_ref().is_some_and(|p| p.0 != x)) {
        let atual = a().atual;
        for (i, t) in a().abas.iter_mut().enumerate() {
            if t.visivel && e.frente != Some(t.id) && (!t.quer || i == atual) {
                esconder(t);
            }
        }
    }
    if e.espera.is_none() && !e.no_quadro {
        e.por_cima = a_vista();
    }
    match pagina {
        Some((id, wv)) => {
            e.no_quadro = false;
            for f in e.por_cima.iter().rev() {
                empilhar(*f, HWND_TOP);
            }
            if e.espera != Some(id) {
                // sem uma página por cima para segurar, a moldura cobre a área até a nova desenhar
                if !saindo {
                    crate::furo_da_pagina(false);
                }
                e.espera = Some(id);
                e.seq = e.seq.wrapping_add(1);
                web::quando_desenhar(&wv, e.seq);
                unsafe {
                    SetTimer(h, TIMER, 300, None);
                }
            }
        }
        None => {
            crate::furo_da_pagina(false);
            e.espera = None;
            e.seq = e.seq.wrapping_add(1);
            e.no_quadro = true;
            unsafe {
                SetTimer(h, TIMER, 300, None);
            }
            crate::invalidar();
        }
    }
    true
}

/// a página nova desenhou (o aviso da troca `seq`)
pub fn desenhou(seq: u32) {
    let e = estado();
    if e.seq != seq {
        return;
    }
    let Some(id) = e.espera.take() else { return };
    e.assentando = Some(id);
    e.frente = Some(id);
    for f in std::mem::take(&mut e.por_cima) {
        empilhar(f, HWND_BOTTOM);
    }
    crate::furo_da_pagina(true);
    crate::invalidar();
    unsafe {
        SetTimer(a().hwnd, TIMER, 120, None);
    }
}
/// depois de cada quadro da moldura: se ele cobriu a página, ela já pode sumir
pub fn quadro_pintado() {
    if std::mem::take(&mut estado().no_quadro) {
        unsafe {
            let _ = DwmFlush();
        }
        web::postar(web::Ev::Coberta(estado().seq));
    }
}
pub fn coberta(seq: u32) {
    if estado().seq == seq && estado().espera.is_none() {
        terminar();
    }
}
/// esconde o que sobrou da troca e abre o furo da página nova
pub fn terminar() {
    let e = estado();
    e.espera = None;
    e.assentando = None;
    e.no_quadro = false;
    e.por_cima.clear();
    unsafe {
        let _ = KillTimer(a().hwnd, TIMER);
    }
    for c in std::mem::take(&mut e.fechar) {
        web::fechar(&c);
    }
    a().abas.iter_mut().filter(|t| t.visivel && !t.quer).for_each(esconder);
    e.frente = a().abas.get(a().atual).filter(|t| t.visivel && t.quer).map(|t| t.id);
    crate::furo_da_pagina(e.frente.is_some());
    crate::recortar_paginas();
    crate::invalidar();
}
