//! A barra de menus que se esconde (barra_ocultar, barra_ocultar_maximizada, barra_tela_cheia) desce e sobe deslizando,
//! como no Mac, e por cima de uma janela maximizada a barra de título dela desce junto (barra_deslizar=1, desligado por
//! padrão; issues #254 e #354).
//!
//! Nenhum programa move só a barra de título de outro: a janela fica onde está e o DWM desenha uma cópia viva do topo
//! dela, que desce por cima do conteúdo. Apertar a cópia entrega o clique: a barra e a cópia saem, o ponteiro sobe com
//! a barra de título e a de verdade recebe o aperto (e o arrastar ou o duplo clique que vier depois).
//!
//! Tudo na thread da interface: a barra e a cópia andam no mesmo quadro (ui::frame_clock).

use std::sync::atomic::{AtomicBool, Ordering};

use comum::windows::core::w;
use comum::windows::Win32::Foundation::*;
use comum::windows::Win32::Graphics::Dwm::*;
use comum::windows::Win32::Graphics::Gdi::*;
use comum::windows::Win32::UI::Input::KeyboardAndMouse::*;
use comum::windows::Win32::UI::WindowsAndMessaging::*;
use comum::{makelparam, Global};

use crate::{anim, apps, log, mesa, shell, ui};

/// um quadro do deslize (a barra recebe)
pub const WM_DESLIZA: u32 = WM_APP + 48;
const DESCE_MS: f64 = 240.0;
const SOBE_MS: f64 = 200.0;
/// as duas primeiras linhas da tela trazem a barra de volta: o clique entregue cai abaixo delas
const LONGE_DO_TOPO: i32 = 3;

// alturas (pt) da barra de título: a de quando a janela não diz, e os limites do que ela diz
const COMUM: f32 = 40.0;
const MENOR: f32 = 24.0;
const MAIOR: f32 = 60.0;
/// abas e barra de endereço, como os navegadores as desenham
const CHROMIUM: f32 = 86.0;
const GECKO: f32 = 84.0;
/// o máximo que desce
const LIMITE: f32 = 180.0;
/// cada pergunta à janela; a primeira sem resposta é a última
const ESPERA_MS: u32 = 30;

/// o topo de uma janela maximizada, na tela
#[derive(Clone, Copy, PartialEq)]
struct Titulo {
    janela: HWND,
    em: RECT,
    /// a faixa dos botões do Mac quando é uma janela solta por cima do app (a filha já sai na cópia dele)
    faixa: HWND,
}

struct Copia {
    wnd: HWND,
    titulo: Titulo,
    /// quanto a barra de título desce
    desce: i32,
    /// miniaturas do DWM: o conteúdo abaixo da barra de título, a barra de título e a faixa solta (0 = não há)
    resto: isize,
    topo: isize,
    faixa: isize,
}

struct Item {
    bar: HWND,
    casa: RECT,
    mostra: bool,
    animando: bool,
    /// a barra anda; com um monitor logo acima ela passaria por ele, e só a barra de título desliza
    anda: bool,
    t0: f64,
    de: f32,
    pos: f32,
    copia: Option<Copia>,
}
static ITENS: Global<Vec<Item>> = Global::new(Vec::new());
fn item(bar: HWND) -> Option<&'static mut Item> {
    ITENS.get().iter_mut().find(|i| i.bar == bar)
}

pub fn ligado() -> bool {
    shell::setting("barra_deslizar", "0") == "1" && !shell::foto()
}
/// para onde a barra está deslizando (true: aparecendo); None: parada
pub fn indo(bar: HWND) -> Option<bool> {
    item(bar).filter(|i| i.animando).map(|i| i.mostra)
}
/// uma barra de título desceu debaixo desta barra: ela tem um fundo liso, e o vidro (que mostraria a barra de título de
/// verdade atrás das letras) sai
pub fn com_fundo(bar: HWND) -> bool {
    item(bar).is_some_and(|i| i.copia.is_some())
}
/// o ponteiro está na barra de título que desceu: recolher agora a tiraria de baixo dele
pub fn no_titulo(p: POINT) -> bool {
    ITENS.get().iter().any(|i| {
        i.copia.as_ref().is_some_and(|c| {
            let t = c.titulo.em;
            i.mostra && p.x >= t.left && p.x < t.right && p.y >= t.top && p.y < t.bottom + c.desce
        })
    })
}

/// mostra ou esconde a barra deslizando. `titulo`: ela cobre a janela maximizada, então a barra de título desce junto
pub fn desliza(bar: HWND, mostra: bool, titulo: bool, escuro: bool) {
    unsafe {
        let (casa, de) = match item(bar) {
            Some(i) if i.animando => {
                if i.mostra == mostra {
                    return;
                }
                (i.casa, i.pos)
            }
            _ => {
                if IsWindowVisible(bar).as_bool() == mostra {
                    return;
                }
                let mut r = RECT::default();
                if GetWindowRect(bar, &mut r).is_err() {
                    return;
                }
                (r, if mostra { 0.0 } else { 1.0 })
            }
        };
        if item(bar).is_none() {
            let acima = RECT { top: casa.top - (casa.bottom - casa.top), bottom: casa.top, ..casa };
            let anda = MonitorFromRect(&acima, MONITOR_DEFAULTTONULL).is_invalid();
            ITENS.get().push(Item { bar, casa, mostra, animando: false, anda, t0: 0.0, de, pos: de, copia: None });
        }
        if mostra && titulo && !com_fundo(bar) {
            let c = titulo_sob(casa).and_then(|t| abre_copia(t, casa, escuro));
            if let Some(i) = item(bar) {
                i.copia = c;
            }
        }
        if let Some(i) = item(bar) {
            (i.mostra, i.animando, i.t0, i.de, i.pos) = (mostra, true, anim::now(), de, de);
        }
        if mostra {
            poe(bar);
            let _ = SetWindowPos(bar, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW);
            mostra_copia(bar);
        }
        ui::frame_clock(bar, WM_DESLIZA, true);
        if anim::reduce_motion() {
            quadro(bar);
        }
    }
}

/// um passo do deslize, pela hora
pub fn quadro(bar: HWND) {
    let Some(i) = item(bar).filter(|i| i.animando) else {
        ui::frame_clock(bar, WM_DESLIZA, false);
        return;
    };
    let dur = if i.mostra { DESCE_MS } else { SOBE_MS } * anim::velocidade() as f64;
    let t = if anim::reduce_motion() { 1.0 } else { ((anim::now() - i.t0) / dur.max(1.0)) as f32 };
    i.pos = entre(i.de, i.mostra, t);
    let (acabou, mostra) = (t >= 1.0, i.mostra);
    poe(bar);
    if !acabou {
        return;
    }
    if mostra {
        ui::frame_clock(bar, WM_DESLIZA, false);
        if let Some(i) = item(bar) {
            i.animando = false;
        }
    } else {
        unsafe {
            let _ = ShowWindow(bar, SW_HIDE);
        }
        solta(bar);
    }
}
/// um quadro das que ainda andam, se o relógio de quadros falhar (o timer de 50 ms da barra)
pub fn adianta() {
    let andando: Vec<HWND> = ITENS.get().iter().filter(|i| i.animando).map(|i| i.bar).collect();
    for b in andando {
        quadro(b);
    }
}

/// acaba já: a cópia some e a barra volta para o lugar dela. Mostrar ou esconder a barra fica com quem chamou
pub fn solta(bar: HWND) {
    let Some(n) = ITENS.get().iter().position(|i| i.bar == bar) else { return };
    let i = ITENS.get().remove(n);
    ui::frame_clock(bar, WM_DESLIZA, false);
    if i.animando && i.anda {
        move_barra(bar, i.casa.left, i.casa.top);
    }
    if let Some(c) = i.copia {
        fecha_copia(c);
        crate::menubar::vidro_mudou(bar);
    }
}
pub fn solta_todas() {
    let todas: Vec<HWND> = ITENS.get().iter().map(|i| i.bar).collect();
    for b in todas {
        solta(b);
    }
}

/// com a barra à vista: outra janela veio para a frente, ou a maximizada saiu. A cópia troca ou some
pub fn confere(bar: HWND, titulo: bool, escuro: bool) {
    if indo(bar).is_some() || !unsafe { IsWindowVisible(bar).as_bool() } {
        return;
    }
    let mut casa = RECT::default();
    if unsafe { GetWindowRect(bar, &mut casa) }.is_err() {
        return;
    }
    let atual = item(bar).and_then(|i| i.copia.as_ref()).map(|c| c.titulo);
    let frente = if titulo { maximizada_sob(casa) } else { None };
    if frente.map(|f| (f.0, f.1.left, f.1.top, f.1.right)) == atual.map(|t| (t.janela, t.em.left, t.em.top, t.em.right)) {
        return;
    }
    solta(bar);
    let Some(c) = frente.and_then(|_| titulo_sob(casa)).and_then(|t| abre_copia(t, casa, escuro)) else { return };
    ITENS.get().push(Item { bar, casa, mostra: true, animando: false, anda: true, t0: 0.0, de: 1.0, pos: 1.0, copia: Some(c) });
    poe(bar);
    mostra_copia(bar);
    crate::menubar::vidro_mudou(bar);
}

/// sai rápido e chega devagar, da posição em que estava até o fim
fn entre(de: f32, mostra: bool, t: f32) -> f32 {
    let ate = if mostra { 1.0 } else { 0.0 };
    if t >= 1.0 {
        ate
    } else {
        de + (ate - de) * anim::ease(t.max(0.0))
    }
}

fn move_barra(bar: HWND, x: i32, y: i32) {
    unsafe {
        let _ = SetWindowPos(bar, None, x, y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
    }
}

/// a barra e a cópia na posição de agora
fn poe(bar: HWND) {
    let Some(i) = item(bar) else { return };
    let (casa, pos) = (i.casa, i.pos);
    if let Some(c) = &i.copia {
        desenha(c, (c.desce as f32 * pos).round() as i32);
    }
    if i.anda {
        let alto = (casa.bottom - casa.top) as f32;
        move_barra(bar, casa.left, casa.top - (alto * (1.0 - pos)).round() as i32);
    }
}

fn desenha(c: &Copia, desceu: i32) {
    let mut quadro = RECT::default();
    unsafe {
        if GetWindowRect(c.titulo.janela, &mut quadro).is_err() {
            return;
        }
    }
    let em = c.titulo.em;
    let (larg, alto) = (em.right - em.left, em.bottom - em.top);
    // a origem conta da janela inteira, com a borda invisível
    let origem = parte(em, quadro);
    let mini = |th: isize, destino: RECT, fonte: RECT| {
        if th == 0 {
            return;
        }
        let p = DWM_THUMBNAIL_PROPERTIES {
            dwFlags: DWM_TNP_RECTDESTINATION | DWM_TNP_RECTSOURCE | DWM_TNP_VISIBLE | DWM_TNP_OPACITY | DWM_TNP_SOURCECLIENTAREAONLY,
            rcDestination: destino,
            rcSource: fonte,
            opacity: 255,
            fVisible: (destino.bottom > destino.top).into(),
            fSourceClientAreaOnly: false.into(),
        };
        unsafe {
            let _ = DwmUpdateThumbnailProperties(th, &p);
        }
    };
    let fim = c.desce + alto;
    let pe = desceu + alto;
    // abaixo da barra de título ainda a caminho, o conteúdo que já está lá: a janela da cópia é lisa
    mini(c.resto, RECT { left: 0, top: pe, right: larg, bottom: fim }, RECT { top: origem.top + pe, bottom: origem.top + fim, ..origem });
    mini(c.topo, RECT { left: 0, top: desceu, right: larg, bottom: pe }, origem);
    if c.faixa != 0 {
        let mut f = RECT::default();
        unsafe {
            let _ = GetWindowRect(c.titulo.faixa, &mut f);
        }
        let v = RECT { left: f.left.max(em.left), top: f.top.max(em.top), right: f.right.min(em.right), bottom: f.bottom.min(em.bottom) };
        mini(c.faixa, RECT { left: v.left - em.left, top: v.top - em.top + desceu, right: v.right - em.left, bottom: v.bottom - em.top + desceu }, parte(v, f));
    }
}
/// `r`, na tela, como uma parte da janela que está em `dentro`
fn parte(r: RECT, dentro: RECT) -> RECT {
    RECT { left: r.left - dentro.left, top: r.top - dentro.top, right: r.right - dentro.left, bottom: r.bottom - dentro.top }
}

fn abre_copia(t: Titulo, casa: RECT, escuro: bool) -> Option<Copia> {
    unsafe {
        static REG: AtomicBool = AtomicBool::new(false);
        if !REG.swap(true, Ordering::Relaxed) {
            let c = WNDCLASSW { lpfnWndProc: Some(copia_proc), hInstance: shell::inst(), hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(), lpszClassName: w!("ShellBarraTitulo"), ..Default::default() };
            RegisterClassW(&c);
        }
        let desce = casa.bottom - t.em.top;
        let wnd = CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, w!("ShellBarraTitulo"), w!(""), WS_POPUP, t.em.left, t.em.top, t.em.right - t.em.left, desce + t.em.bottom - t.em.top, None, None, shell::inst(), None).ok()?;
        SetWindowLongPtrW(wnd, GWLP_USERDATA, escuro as isize);
        let canto = 1u32; // sem cantos arredondados nem a animação do Windows ao aparecer
        let _ = DwmSetWindowAttribute(wnd, DWMWA_WINDOW_CORNER_PREFERENCE, &canto as *const _ as *const _, 4);
        let sem = BOOL(1);
        let _ = DwmSetWindowAttribute(wnd, DWMWA_TRANSITIONS_FORCEDISABLED, &sem as *const _ as *const _, 4);
        // a última registrada fica por cima
        let mini = |h: HWND| if h.0.is_null() { 0 } else { DwmRegisterThumbnail(wnd, h).unwrap_or(0) };
        let c = Copia { wnd, titulo: t, desce, resto: mini(t.janela), topo: mini(t.janela), faixa: mini(t.faixa) };
        if c.topo == 0 || c.resto == 0 {
            fecha_copia(c);
            return None;
        }
        apps::ours().push(wnd);
        log!("barra de menus: a barra de título de {} desce {} px ({} px de altura{})", shell::class_name(t.janela), desce, t.em.bottom - t.em.top, if c.faixa != 0 { ", com a faixa solta" } else { "" });
        Some(c)
    }
}
fn mostra_copia(bar: HWND) {
    if let Some(wnd) = item(bar).and_then(|i| i.copia.as_ref()).map(|c| c.wnd) {
        unsafe {
            let _ = SetWindowPos(wnd, bar, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW);
        }
    }
}
fn fecha_copia(c: Copia) {
    unsafe {
        let _ = ShowWindow(c.wnd, SW_HIDE);
        for th in [c.resto, c.topo, c.faixa] {
            if th != 0 {
                let _ = DwmUnregisterThumbnail(th);
            }
        }
        apps::ours().retain(|x| *x != c.wnd);
        let _ = DestroyWindow(c.wnd);
    }
}

unsafe extern "system" fn copia_proc(h: HWND, m: u32, wp: WPARAM, l: LPARAM) -> LRESULT {
    let botao = match m {
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        WM_ERASEBKGND => return LRESULT(1),
        WM_PAINT => {
            // atrás das letras da barra: liso, no contraste delas
            let mut ps = PAINTSTRUCT::default();
            let dc = BeginPaint(h, &mut ps);
            let cor = if GetWindowLongPtrW(h, GWLP_USERDATA) != 0 { 0x0020_1E1E } else { 0x00F6_F6F6 };
            let b = CreateSolidBrush(COLORREF(cor));
            FillRect(dc, &ps.rcPaint, b);
            let _ = DeleteObject(b);
            let _ = EndPaint(h, &ps);
            return LRESULT(0);
        }
        WM_LBUTTONDOWN => Botao::Esquerdo,
        WM_RBUTTONDOWN => Botao::Direito,
        WM_MBUTTONDOWN => Botao::Meio,
        _ => return DefWindowProcW(h, m, wp, l),
    };
    let mut p = POINT::default();
    let achou = ITENS.get().iter().find_map(|i| i.copia.as_ref().filter(|c| c.wnd == h).map(|c| (i.pos, c.desce, c.titulo.em.top)));
    if let (Some((pos, desce, topo)), Ok(())) = (achou, GetCursorPos(&mut p)) {
        let p = POINT { x: p.x, y: no_lugar(p.y, (desce as f32 * pos).round() as i32, topo) };
        crate::menubar::recolhe_ja(); // fecha esta janela: nada de `h` daqui para baixo
        aperta(p, botao);
    }
    LRESULT(0)
}
/// a altura, na barra de título de verdade, do que a cópia mostra em `y`
fn no_lugar(y: i32, desceu: i32, topo: i32) -> i32 {
    (y - desceu).max(topo + LONGE_DO_TOPO)
}

#[derive(Clone, Copy)]
enum Botao {
    Esquerdo,
    Direito,
    Meio,
}
/// o botão físico: SendInput e GetAsyncKeyState não sabem dos botões trocados
fn fisico(b: Botao, trocados: bool) -> (VIRTUAL_KEY, MOUSE_EVENT_FLAGS, MOUSE_EVENT_FLAGS) {
    match (b, trocados) {
        (Botao::Esquerdo, false) | (Botao::Direito, true) => (VK_LBUTTON, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP),
        (Botao::Direito, false) | (Botao::Esquerdo, true) => (VK_RBUTTON, MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP),
        (Botao::Meio, _) => (VK_MBUTTON, MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP),
    }
}
/// nenhuma janela recebe o aperto de um botão que já está apertado: o que a pessoa ainda segura sobe antes. Solto, o
/// toque já acabou e a janela recebe o soltar também
fn gesto<T>(segura: bool, desce: T, sobe: T) -> [T; 2] {
    if segura {
        [sobe, desce]
    } else {
        [desce, sobe]
    }
}
/// aperta o botão em `p`, sem nada nosso por cima. Num programa aberto como administrador o Windows barra o aperto: a
/// barra de título já está à vista e a pessoa clica de novo
fn aperta(p: POINT, b: Botao) {
    unsafe {
        let (tecla, desce, sobe) = fisico(b, GetSystemMetrics(SM_SWAPBUTTON) != 0);
        if SetCursorPos(p.x, p.y).is_err() {
            return;
        }
        let segura = GetAsyncKeyState(tecla.0 as i32) < 0;
        let e = gesto(segura, desce, sobe).map(|f| INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi: MOUSEINPUT { dwFlags: f, ..Default::default() } } });
        SendInput(&e, std::mem::size_of::<INPUT>() as i32);
    }
}

// ---- a barra de título que a barra de menus cobre (a janela só é consultada)

/// a janela da frente debaixo de `faixa`, se está maximizada, e o topo à vista dela (sem a altura)
fn maximizada_sob(faixa: RECT) -> Option<(HWND, RECT)> {
    let h = janela_sob(faixa)?;
    unsafe {
        let estilo = GetWindowLongW(h, GWL_STYLE) as u32;
        let moldura = estilo & WS_CAPTION.0 == WS_CAPTION.0 || estilo & WS_THICKFRAME.0 != 0;
        let mon = MonitorFromRect(&faixa, MONITOR_DEFAULTTONEAREST);
        if !moldura || !(IsZoomed(h).as_bool() || crate::menubar::ampliada_com_cantos(h, mon)) {
            return None;
        }
    }
    // a borda de redimensionar de uma maximizada fica fora da tela
    let v = comum::ampliacao::visivel(h);
    let em = RECT { left: v.left.max(faixa.left), top: v.top.max(faixa.top), right: v.right.min(faixa.right), bottom: 0 };
    (em.top < faixa.bottom && em.right > em.left).then_some((h, em))
}
fn titulo_sob(faixa: RECT) -> Option<Titulo> {
    let (h, em) = maximizada_sob(faixa)?;
    let sc = unsafe { comum::windows::Win32::UI::HiDpi::GetDpiForWindow(h) }.max(96) as f32 / 96.0;
    let (solta, nossa) = faixa_mac(h);
    let limite = (LIMITE * sc) as i32;
    // a faixa dos botões do Mac tem a altura certa; sem ela, a janela diz o que é barra de título
    let alto = nossa
        .map(|r| r.bottom - em.top)
        .filter(|a| *a >= (MENOR * sc) as i32 && *a <= limite)
        .unwrap_or_else(|| altura(sc, |y| pergunta(h, em.right - (20.0 * sc) as i32, em.top + y)));
    let alto = conteudo(h, em, sc).filter(|c| *c <= limite).map_or(alto, |c| c.max(alto));
    Some(Titulo { janela: h, em: RECT { bottom: em.top + alto, ..em }, faixa: solta })
}
/// a faixa que a nossa DLL põe na janela (botões e título do Mac): a solta, se é uma janela à parte, e onde ela está
fn faixa_mac(h: HWND) -> (HWND, Option<RECT>) {
    unsafe {
        let onde = |f: HWND| {
            let mut r = RECT::default();
            (IsWindowVisible(f).as_bool() && GetWindowRect(f, &mut r).is_ok()).then_some(r)
        };
        if let Ok(f) = FindWindowExW(h, None, w!("MacJanelaBarra"), None) {
            return (HWND::default(), onde(f));
        }
        let mut f = HWND::default();
        while let Ok(n) = FindWindowExW(None, f, w!("MacJanelaBarra"), None) {
            if GetWindow(n, GW_OWNER).unwrap_or_default() == h {
                let r = onde(n);
                return (if r.is_some() { n } else { HWND::default() }, r);
            }
            f = n;
        }
        (HWND::default(), None)
    }
}
/// onde começa a página ou a pasta, nas janelas que têm mais que a barra de título acima dela
fn conteudo(h: HWND, em: RECT, sc: f32) -> Option<i32> {
    if shell::class_name(h) == "CabinetWClass" {
        let mut aba = HWND::default();
        unsafe {
            while let Ok(a) = FindWindowExW(h, aba, w!("ShellTabWindowClass"), None) {
                let mut r = RECT::default();
                if IsWindowVisible(a).as_bool() && GetWindowRect(a, &mut r).is_ok() {
                    return Some(r.top - em.top);
                }
                aba = a;
            }
        }
        return None;
    }
    let pt = navegador(&apps::exe_of_window(h))?;
    // um app da web instalado é o programa do navegador, sem barra de endereço
    (!apps::aumid_of_window(h).contains("_crx_")).then(|| (pt * sc).round() as i32)
}
fn navegador(exe: &str) -> Option<f32> {
    match exe.rsplit(['\\', '/']).next()?.to_lowercase().as_str() {
        "chrome.exe" | "msedge.exe" | "brave.exe" | "vivaldi.exe" | "opera.exe" | "chromium.exe" | "thorium.exe" => Some(CHROMIUM),
        "firefox.exe" | "librewolf.exe" | "waterfox.exe" => Some(GECKO),
        _ => None,
    }
}
/// a altura da barra de título, pelo que `parte` diz que há em cada linha
fn altura(sc: f32, parte: impl Fn(i32) -> Option<u32>) -> i32 {
    let px = |v: f32| (v * sc).round() as i32;
    let passo = px(2.0).max(1);
    let titulo = |y: i32| matches!(parte(y), Some(HTCAPTION | HTCLOSE | HTMAXBUTTON | HTMINBUTTON | HTTOP | HTTOPRIGHT));
    let mut ult = 0;
    // abaixo da borda de redimensionar, que nem sempre diz que é barra de título
    for y in (px(8.0)..=px(MAIOR)).step_by(passo as usize) {
        if !titulo(y) {
            break;
        }
        ult = y;
    }
    if ult < px(MENOR) {
        return px(COMUM);
    }
    // até o pixel, senão uma linha do conteúdo descia junto
    (ult + 1..ult + passo).find(|y| !titulo(*y)).unwrap_or(ult + passo).min(px(MAIOR))
}
/// o que há naquele ponto da tela, pela própria janela
fn pergunta(h: HWND, x: i32, y: i32) -> Option<u32> {
    let mut r = 0usize;
    let ok = unsafe { SendMessageTimeoutW(h, WM_NCHITTEST, WPARAM(0), makelparam(x, y), SMTO_ABORTIFHUNG, ESPERA_MS, Some(&mut r)) };
    (ok.0 != 0).then_some(r as u32)
}
fn janela_sob(faixa: RECT) -> Option<HWND> {
    unsafe extern "system" fn junta(h: HWND, l: LPARAM) -> BOOL {
        (*(l.0 as *mut Vec<HWND>)).push(h);
        TRUE
    }
    let mut todas: Vec<HWND> = Vec::new(); // da frente para trás
    unsafe {
        let _ = EnumWindows(Some(junta), LPARAM(&mut todas as *mut _ as isize));
    }
    todas.into_iter().find(|&h| unsafe {
        let fora = WS_EX_TOOLWINDOW.0 | WS_EX_TRANSPARENT.0 | WS_EX_NOACTIVATE.0 | WS_EX_TOPMOST.0;
        if !IsWindowVisible(h).as_bool() || IsIconic(h).as_bool() || GetWindowLongW(h, GWL_EXSTYLE) as u32 & fora != 0 || shell::nossa(h) {
            return false;
        }
        let mut oculta = 0u32;
        if DwmGetWindowAttribute(h, DWMWA_CLOAKED, &mut oculta as *mut _ as *mut _, 4).is_ok() && oculta != 0 {
            return false;
        }
        let v = comum::ampliacao::visivel(h);
        v.left < faixa.right && v.right > faixa.left && v.top < faixa.bottom && v.bottom > faixa.top && !mesa::is_desk_class(&shell::class_name(h))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const CLIENTE: u32 = HTCLIENT;

    #[test]
    fn o_deslize_sai_de_onde_esta_e_chega_exato() {
        for mostra in [true, false] {
            assert_eq!(entre(0.4, mostra, 0.0), 0.4);
            assert_eq!(entre(0.4, mostra, 1.0), if mostra { 1.0 } else { 0.0 });
            let mut ant = entre(0.4, mostra, 0.0);
            for n in 1..=20 {
                let p = entre(0.4, mostra, n as f32 / 20.0);
                assert!(if mostra { p >= ant } else { p <= ant });
                ant = p;
            }
        }
    }

    #[test]
    fn a_copia_deixa_de_fora_a_borda_da_maximizada() {
        let r = |left, top, right, bottom| RECT { left, top, right, bottom };
        assert_eq!(parte(r(0, 0, 1920, 50), r(-9, -9, 1929, 1089)), r(9, 9, 1929, 59));
        // num monitor à esquerda, mais baixo que o principal
        assert_eq!(parte(r(-2560, 100, 0, 140), r(-2568, 92, 8, 1548)), r(8, 8, 2568, 48));
    }

    #[test]
    fn o_clique_cai_no_mesmo_ponto_da_barra_de_verdade() {
        assert_eq!(no_lugar(50, 30, 0), 20);
        assert_eq!(no_lugar(31, 30, 0), LONGE_DO_TOPO); // não traz a barra de volta
        assert_eq!(no_lugar(-1050, 30, -1100), -1080);
    }

    #[test]
    fn a_barra_de_titulo_tem_a_altura_do_botao_de_fechar() {
        let ate = |fim: i32| move |y: i32| Some(if y < fim { HTCLOSE } else { CLIENTE });
        assert_eq!(altura(1.0, ate(32)), 32);
        assert_eq!(altura(1.0, ate(41)), 41);
        assert_eq!(altura(1.25, ate(53)), 53);
        assert_eq!(altura(2.0, ate(81)), 81);
    }

    #[test]
    fn a_janela_que_nao_diz_fica_com_a_altura_comum() {
        assert_eq!(altura(1.0, |_| None), 40);
        assert_eq!(altura(1.5, |_| Some(CLIENTE)), 60);
        assert_eq!(altura(1.0, |_| Some(HTCAPTION)), MAIOR as i32);
    }

    #[test]
    fn so_os_navegadores_trazem_a_barra_de_endereco() {
        assert_eq!(navegador(r"C:\Program Files\Google\Chrome\Application\chrome.exe"), Some(CHROMIUM));
        assert_eq!(navegador(r"c:\mozilla\Firefox.exe"), Some(GECKO));
        assert_eq!(navegador(r"c:\code\code.exe"), None);
    }

    #[test]
    fn o_botao_segurado_sobe_antes_de_apertar() {
        assert_eq!(gesto(true, "desce", "sobe"), ["sobe", "desce"]);
        assert_eq!(gesto(false, "desce", "sobe"), ["desce", "sobe"]);
        assert_eq!(fisico(Botao::Esquerdo, true).0, VK_RBUTTON);
        assert_eq!(fisico(Botao::Direito, true).1, MOUSEEVENTF_LEFTDOWN);
    }
}
