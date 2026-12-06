//! seletor.cpp: o seletor de apps (Cmd+Tab do Mac) no Alt+Tab: um ícone por app, na ordem de uso, num painel de vidro
//! no meio da tela; o escolhido num quadrado com o nome embaixo. Segurando o Alt: Tab avança, Shift+Tab volta, setas
//! andam, Q encerra o escolhido, H oculta, Esc cancela; soltar o Alt troca. Sequoia (medidas das capturas), Tahoe (guia
//! seção 37 a ~78%), Leopard (painel preto translúcido do 10.5, ícones grandes).
//! Com seletor_janelas=1 (padrão desligado) é uma miniatura viva por janela, com o ícone e o título, numa grade: duas
//! janelas do mesmo app são dois itens, e só a escolhida vem para a frente. Com seletor_janelas=2 são os ícones do Mac e,
//! embaixo, as janelas do app escolhido (previa.rs): a seta para baixo ou o mouse escolhe uma delas.
#![allow(dead_code)]

use std::collections::HashMap;

use comum::windows::core::*;
use comum::windows::Win32::Foundation::*;
use comum::windows::Win32::Graphics::Direct2D::*;
use comum::windows::Win32::Graphics::DirectWrite::*;
use comum::windows::Win32::Graphics::Dwm::*;
use comum::windows::Win32::Graphics::Gdi::{BeginPaint, EndPaint, GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTOPRIMARY, PAINTSTRUCT};
use comum::windows::Win32::UI::Input::KeyboardAndMouse::*;
use comum::windows::Win32::UI::WindowsAndMessaging::*;
use comum::*;

use crate::{anim, apps, backdrop, liquid, log, shell, ui};

const RADIUS: f32 = 15.0;
const T_SHOW: usize = 1;
const T_SHOWNOW: usize = 2;
const WM_SHOWNOW: u32 = WM_APP + 31; // o vidro já está na tela: mostra as janelas

#[derive(Clone, Copy)]
struct M {
    icon: f32,
    pitch: f32,
    tile: f32,
    pad_x: f32,
    pad_top: f32,
    panel_h: f32,
    label_cy: f32,
}
fn metricas() -> M {
    if liquid::on() {
        // o usuário achou grande (16/11/2026): o guia em ~78%
        M { icon: 100.0 * 0.805, pitch: 105.0, tile: 100.0, pad_x: 19.0, pad_top: 19.0, panel_h: 138.0, label_cy: 129.0 }
    } else if liquid::leopard() {
        M { icon: 96.0, pitch: 118.0, tile: 114.0, pad_x: 16.0, pad_top: 14.0, panel_h: 160.0, label_cy: 143.0 }
    } else {
        M { icon: 78.0, pitch: 101.5, tile: 103.0, pad_x: 13.5, pad_top: 18.5, panel_h: 141.0, label_cy: 132.5 }
    }
}
struct Entry {
    id: String,
    name: String,
    bmp: Option<ID2D1Bitmap>,
    mac: bool,
    /// por janela: a janela (o título fica em name), se está minimizada e a miniatura do DWM
    win: HWND,
    min: bool,
    th: isize,
}
/// por janela (DIPs): a célula, a caixa da miniatura dentro dela e a margem do painel
const CEL_W: f32 = 220.0;
const CEL_H: f32 = 176.0;
const MINI_W: f32 = 200.0;
const MINI_H: f32 = 116.0;
const CEL_PAD: f32 = 10.0;
const GRADE_PAD: f32 = 16.0;
pub fn por_janela() -> bool {
    shell::setting("seletor_janelas", "0") == "1"
}
/// os ícones do Mac com as janelas do app escolhido embaixo
pub fn do_app() -> bool {
    shell::setting("seletor_janelas", "0") == "2"
}
/// a 1ª janela que a seta para baixo escolhe: no app da frente, a outra (a primeira já está na tela)
fn primeira(app_da_frente: bool, n: usize) -> i32 {
    (app_da_frente && n > 1) as i32
}
/// colunas e escala para n janelas caberem em larg × alt (DIPs); as linhas ficam equilibradas (9 = 5 + 4, não 8 + 1)
fn grade(n: usize, larg: f32, alt: f32) -> (usize, f32) {
    let n = n.max(1);
    let mut k = 1.0f32;
    loop {
        let cabem = (((larg / k - 2.0 * GRADE_PAD) / CEL_W).floor() as usize).clamp(1, n);
        let linhas = n.div_ceil(cabem);
        if (linhas as f32 * CEL_H + 2.0 * GRADE_PAD) * k <= alt && (CEL_W + 2.0 * GRADE_PAD) * k <= larg || k <= 0.25 {
            return (n.div_ceil(linhas), k);
        }
        k -= 0.05;
    }
}
/// a célula i de n em cols colunas (a última linha fica centrada)
fn celula(i: usize, n: usize, cols: usize) -> RectF {
    let (lin, col_) = (i / cols, i % cols);
    let na_linha = cols.min(n - lin * cols);
    let x = GRADE_PAD + (cols - na_linha) as f32 * CEL_W / 2.0 + col_ as f32 * CEL_W;
    let y = GRADE_PAD + lin as f32 * CEL_H;
    rf(x, y, x + CEL_W, y + CEL_H)
}
/// a janela logo acima (-1) ou abaixo (1); na primeira e na última linha fica onde está
fn outra_linha(i: usize, n: usize, cols: usize, dir: i32) -> usize {
    let lin = (i / cols) as i32 + dir;
    let x = celula(i, n, cols).left;
    let dist = |j: usize| (celula(j, n, cols).left - x).abs();
    (0..n).filter(|&j| (j / cols) as i32 == lin).min_by(|&a, &b| dist(a).total_cmp(&dist(b))).unwrap_or(i)
}
/// a ordem do Alt+Tab por janela: a da frente, as usadas por último, o resto como está na tela e as minimizadas no fim.
/// Só a ordem da tela não basta: uma janela "sempre por cima" seria sempre a primeira
fn ordena(tela: &[(isize, bool)], recentes: &[isize], frente: isize) -> Vec<isize> {
    let mut v = tela.to_vec();
    v.sort_by_key(|&(h, min)| (min, h != frente, recentes.iter().position(|&r| r == h).unwrap_or(usize::MAX)));
    v.into_iter().map(|x| x.0).collect()
}
/// as janelas que vieram para a frente, da mais nova para a mais velha
static RECENTES: Global<Vec<isize>> = Global::new(Vec::new());
/// a janela veio para a frente (e a dona dela: num diálogo, é ela que está na lista)
pub fn veio_pra_frente(h: HWND) {
    let v = RECENTES.get();
    for h in [unsafe { GetAncestor(h, GA_ROOTOWNER) }.0 as isize, h.0 as isize] {
        if h != 0 {
            v.retain(|&x| x != h);
            v.insert(0, h);
        }
    }
    v.truncate(64);
}
struct S {
    wnd: HWND,
    back: HWND,
    glass: bool,
    s: ui::GpuSurface,
    list: Vec<Entry>,
    sel: usize,
    frente_na_lista: bool,
    active: bool,
    visible: bool,
    k: f32,
    m: M,
    /// ícone de cada app, guardado entre uma abertura e outra
    cache: HashMap<String, Option<ID2D1Bitmap>>,
    cache_rt: usize,
    foto: Option<(f32, f32)>,
    /// uma miniatura por janela, em quantas colunas
    janelas: bool,
    cols: usize,
}
static SS: Global<Option<S>> = Global::new(None);
fn s() -> &'static mut S {
    SS.get().get_or_insert_with(|| S { wnd: HWND::default(), back: HWND::default(), glass: false, s: ui::GpuSurface::default(), list: Vec::new(), sel: 0, frente_na_lista: false, active: false, visible: false, k: 1.0, m: metricas(), cache: HashMap::new(), cache_rt: 0, foto: None, janelas: false, cols: 1 })
}
fn sc() -> f32 {
    if s().foto.is_some() {
        ui::foto_scale()
    } else {
        ui::scale(s().wnd)
    }
}
fn panel_r() -> f32 {
    if liquid::on() && s().janelas {
        GRADE_PAD + 18.0 // concêntrico com o quadro da escolhida
    } else if liquid::on() {
        s().m.panel_h * 0.4 // Tahoe: cantos de ~40% da altura
    } else {
        RADIUS
    }
}
fn panel_h() -> f32 {
    if s().janelas {
        s().list.len().div_ceil(s().cols) as f32 * CEL_H + 2.0 * GRADE_PAD
    } else {
        s().m.panel_h
    }
}
fn panel_w() -> f32 {
    if s().janelas {
        return s().cols as f32 * CEL_W + 2.0 * GRADE_PAD;
    }
    let m = &s().m;
    m.pad_x * 2.0 + s().list.len() as f32 * m.pitch + (m.tile - m.pitch)
}
/// ordem de uso: a ordem das janelas na tela (a de cima é a mais recente), depois os minimizados
fn collect() {
    let st = s();
    st.list.clear();
    apps::refresh();
    let mut order: Vec<String> = Vec::new();
    let mut add = |id: &str| {
        if !order.iter().any(|x| x == id) {
            order.push(id.to_string());
        }
    };
    unsafe {
        let me = comum::windows::Win32::System::Threading::GetCurrentProcessId();
        let mut h = GetTopWindow(None).unwrap_or_default();
        while !h.0.is_null() {
            let mut pid = 0;
            GetWindowThreadProcessId(h, Some(&mut pid));
            if IsWindowVisible(h).as_bool() && !IsIconic(h).as_bool() && pid != me {
                if let Some(a) = apps::of_window(h) {
                    if !a.wins.is_empty() {
                        add(&a.id);
                    }
                }
            }
            h = GetWindow(h, GW_HWNDNEXT).unwrap_or_default();
        }
    }
    for a in apps::list().iter().filter(|a| !a.wins.is_empty()) {
        add(&a.id); // minimizados
    }
    // o Finder está sempre na lista, como no Mac; seletor_finder=0: só com janela aberta (issue #4)
    if shell::setting("seletor_finder", "1") != "0" {
        for a in apps::list().iter().filter(|a| a.finder) {
            add(&a.id);
        }
    }
    // fechou a janela da frente: ninguém está "na frente" e o 1º da lista já é o app anterior (issue #4)
    let fg = unsafe { GetForegroundWindow() };
    st.frente_na_lista = !order.is_empty() && apps::of_window(fg).is_some_and(|a| a.id == order[0]);
    fill(order);
}
/// uma entrada por janela (as do app sem janela, como o Finder fechado, não entram)
fn collect_janelas() {
    let st = s();
    solta_miniaturas();
    st.list.clear();
    apps::refresh();
    let mut tela: Vec<(isize, bool)> = Vec::new();
    let mut h = unsafe { GetTopWindow(None) }.unwrap_or_default();
    let todas: Vec<isize> = apps::list().iter().flat_map(|a| a.wins.iter().map(|w| w.hwnd.0 as isize)).collect();
    while !h.0.is_null() && tela.len() < todas.len() {
        let k = h.0 as isize;
        if todas.contains(&k) && !tela.iter().any(|t| t.0 == k) {
            tela.push((k, unsafe { IsIconic(h) }.as_bool() || apps::is_hidden(h)));
        }
        h = unsafe { GetWindow(h, GW_HWNDNEXT) }.unwrap_or_default();
    }
    let fg = unsafe { GetForegroundWindow() };
    let frente = if todas.contains(&(fg.0 as isize)) { fg.0 } else { unsafe { GetAncestor(fg, GA_ROOTOWNER) }.0 } as isize;
    for k in ordena(&tela, RECENTES.get(), frente) {
        let win = HWND(k as *mut _);
        let Some(a) = apps::of_window(win) else { continue };
        apps::ensure_icon(a, 128);
        let name = a.wins.iter().find(|w| w.hwnd == win).map(|w| w.title.clone()).filter(|t| !t.is_empty()).unwrap_or_else(|| a.name.clone());
        st.list.push(Entry { id: a.id.clone(), name, bmp: None, mac: a.mac, win, min: tela.contains(&(k, true)), th: 0 });
    }
    st.frente_na_lista = st.list.first().is_some_and(|e| e.win.0 as isize == frente);
}
fn solta_miniaturas() {
    for e in s().list.iter_mut().filter(|e| e.th != 0) {
        unsafe {
            let _ = DwmUnregisterThumbnail(e.th);
        }
        e.th = 0;
    }
}
/// as miniaturas vivas no lugar delas (o DWM desenha por cima do painel)
fn poe_miniaturas() {
    let st = s();
    let (n, k) = (st.list.len(), sc() * st.k);
    for i in 0..n {
        let c = celula(i, n, st.cols);
        let e = &mut st.list[i];
        unsafe {
            if e.min {
                continue;
            }
            if e.th == 0 {
                e.th = DwmRegisterThumbnail(st.wnd, e.win).unwrap_or(0);
            }
            let src = DwmQueryThumbnailSourceSize(e.th).unwrap_or_default();
            if e.th == 0 || src.cx <= 0 || src.cy <= 0 {
                continue;
            }
            let f = (MINI_W * k / src.cx as f32).min(MINI_H * k / src.cy as f32).min(1.0);
            let (w_, h_) = ((src.cx as f32 * f).round() as i32, (src.cy as f32 * f).round() as i32);
            let x = ((c.left + c.right) / 2.0 * k).round() as i32 - w_ / 2;
            let y = ((c.top + CEL_PAD + MINI_H / 2.0) * k).round() as i32 - h_ / 2;
            let p = DWM_THUMBNAIL_PROPERTIES { dwFlags: DWM_TNP_RECTDESTINATION | DWM_TNP_VISIBLE | DWM_TNP_SOURCECLIENTAREAONLY | DWM_TNP_OPACITY, rcDestination: RECT { left: x, top: y, right: x + w_, bottom: y + h_ }, fVisible: TRUE, fSourceClientAreaOnly: FALSE, opacity: 255, ..Default::default() };
            let _ = DwmUpdateThumbnailProperties(e.th, &p);
        }
    }
}
/// o desenho por janela: o quadro da escolhida, o cartão das minimizadas, o ícone e o título (em até duas linhas: no VS
/// Code o nome do projeto vem depois do nome do arquivo)
unsafe fn paint_janelas(dc: &ID2D1DeviceContext, br: &ID2D1SolidColorBrush, dark: bool) {
    let st = s();
    let n = st.list.len();
    thread_local!(static TF: IDWriteTextFormat = {
        let t = ui::format(12.0, DWRITE_FONT_WEIGHT_NORMAL, false, DWRITE_TEXT_ALIGNMENT_LEADING);
        unsafe {
            let _ = t.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
            let _ = t.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP);
            if let Ok(sinal) = ui::dw().CreateEllipsisTrimmingSign(&t) {
                let _ = t.SetTrimming(&DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, delimiter: 0, delimiterCount: 0 }, &sinal);
            }
        }
        t
    });
    let tf = TF.with(|t| t.clone());
    let r = if liquid::on() { 18.0 } else { 8.0 };
    for i in 0..n {
        let c = celula(i, n, st.cols);
        if i == st.sel {
            br.SetColor(&if dark { col(1.0, 1.0, 1.0, 0.18) } else { col(0.0, 0.0, 0.0, 0.16) });
            dc.FillRoundedRectangle(&comum::rr(c, r, r), br);
            br.SetColor(&col(1.0, 1.0, 1.0, if dark { 0.30 } else { 0.50 }));
            dc.DrawRoundedRectangle(&comum::rr(rf(c.left + 0.5, c.top + 0.5, c.right - 0.5, c.bottom - 0.5), r - 0.5, r - 0.5), br, 1.0, None);
        }
        // sem imagem viva (minimizada ou recusada pelo DWM): um cartão com o ícone
        if st.list[i].min || st.list[i].th == 0 {
            let x = (c.left + c.right - MINI_W) / 2.0;
            let caixa = rf(x, c.top + CEL_PAD, x + MINI_W, c.top + CEL_PAD + MINI_H);
            br.SetColor(&if dark { col(1.0, 1.0, 1.0, 0.08) } else { col(0.0, 0.0, 0.0, 0.07) });
            dc.FillRoundedRectangle(&comum::rr(caixa, 8.0, 8.0), br);
            icone(dc, i, caixa, 56.0);
        }
        let (topo, pe) = (c.top + CEL_PAD + MINI_H + 6.0, c.bottom - 6.0);
        icone(dc, i, rf(c.left + CEL_PAD, topo, c.left + CEL_PAD + 22.0, pe), 22.0);
        br.SetColor(&if dark { col(1.0, 1.0, 1.0, 0.92) } else { col(0.0, 0.0, 0.0, 0.82) });
        dc.DrawText(&w(&st.list[i].name), &tf, &rf(c.left + CEL_PAD + 28.0, topo, c.right - CEL_PAD, pe), br, D2D1_DRAW_TEXT_OPTIONS_CLIP, DWRITE_MEASURING_MODE_NATURAL);
    }
}
fn fill(order: Vec<String>) {
    let st = s();
    for id in order {
        let Some(a) = apps::find_by_id(&id) else { continue };
        apps::ensure_icon(a, 128);
        st.list.push(Entry { id: a.id.clone(), name: a.name.clone(), bmp: None, mac: a.mac, win: HWND::default(), min: false, th: 0 });
    }
}
fn bmp_of(rt: &ID2D1RenderTarget, i: usize) -> Option<ID2D1Bitmap> {
    let st = s();
    let k = rt.as_raw() as usize;
    if st.cache_rt != k {
        st.cache.clear();
        st.cache_rt = k;
    }
    let id = st.list[i].id.clone();
    if let Some(b) = st.cache.get(&id) {
        return b.clone();
    }
    let a = apps::find_by_id(&id)?;
    let b = if a.icon.is_empty() { None } else { ui::bitmap(rt, a.iw, a.ih, &a.icon) };
    st.cache.insert(id, b.clone());
    b
}
unsafe fn draw_icon(dc: &ID2D1DeviceContext, i: usize, tile: RectF, div: f32) {
    let m = s().m;
    icone(dc, i, tile, if s().list[i].mac { m.icon / div } else { m.icon });
}
/// o ícone do app da entrada i no meio de tile, com k_ de lado
unsafe fn icone(dc: &ID2D1DeviceContext, i: usize, tile: RectF, k_: f32) {
    let rt: ID2D1RenderTarget = dc.cast().unwrap();
    let Some(b) = bmp_of(&rt, i) else { return };
    let (cx, cy) = ((tile.left + tile.right) / 2.0, (tile.top + tile.bottom) / 2.0);
    let sz = b.GetSize();
    let k = (k_ / sz.width).min(k_ / sz.height);
    dc.DrawBitmap(&b, Some(&rf(cx - sz.width * k / 2.0, cy - sz.height * k / 2.0, cx + sz.width * k / 2.0, cy + sz.height * k / 2.0)), 1.0, D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, None, None);
}
fn begin() -> Option<(ID2D1DeviceContext, f32, f32, i32, i32)> {
    let st = s();
    let (w, h) = (panel_w(), panel_h());
    let k = sc();
    let (wpx, hpx) = ((w * st.k * k).round() as i32, (h * st.k * k).round() as i32);
    if let Some(fp) = st.foto {
        st.s.foto_pos = fp;
    }
    let dc = ui::gpu_begin(&mut st.s, wpx, hpx, k * st.k)?;
    Some((dc, w, h, wpx, hpx))
}
/// Leopard: o seletor do 10.5 — painel preto translúcido de cantos 18 com o fio claro, o escolhido num quadrado cinza
fn paint_leopard() {
    let st = s();
    unsafe {
        if !st.back.0.is_null() && IsWindowVisible(st.back).as_bool() {
            let _ = ShowWindow(st.back, SW_HIDE); // sem o vidro desfocado: o 10.5 não desfocava
        }
    }
    let Some((dc, pw, ph, _, _)) = begin() else { return };
    let m = st.m;
    unsafe {
        let Ok(br) = dc.CreateSolidColorBrush(&col(0.0, 0.0, 0.0, 1.0), None) else {
            ui::gpu_end(&mut st.s);
            return;
        };
        let r = 18.0;
        if st.foto.is_some() {
            backdrop::foto_vidro(&dc, rf(0.0, 0.0, pw, ph), r, col(0.06, 0.06, 0.07, 0.0));
        }
        br.SetColor(&col(0.06, 0.06, 0.07, 0.66));
        dc.FillRoundedRectangle(&comum::rr(rf(0.0, 0.0, pw, ph), r, r), &br);
        br.SetColor(&col(1.0, 1.0, 1.0, 0.22));
        dc.DrawRoundedRectangle(&comum::rr(rf(0.5, 0.5, pw - 0.5, ph - 0.5), r - 0.5, r - 0.5), &br, 1.0, None);
        if st.janelas {
            paint_janelas(&dc, &br, true);
            ui::gpu_end(&mut st.s);
            return;
        }
        for i in 0..st.list.len() {
            let x = m.pad_x + i as f32 * m.pitch;
            let tile = rf(x, m.pad_top, x + m.tile, m.pad_top + m.tile);
            if i == st.sel {
                br.SetColor(&col(1.0, 1.0, 1.0, 0.20));
                dc.FillRoundedRectangle(&comum::rr(tile, 10.0, 10.0), &br);
                br.SetColor(&col(1.0, 1.0, 1.0, 0.30));
                dc.DrawRoundedRectangle(&comum::rr(rf(tile.left + 0.5, tile.top + 0.5, tile.right - 0.5, tile.bottom - 0.5), 9.5, 9.5), &br, 1.0, None);
            }
            draw_icon(&dc, i, tile, 0.8);
        }
        if let Some(e) = st.list.get(st.sel) {
            thread_local!(static TF: IDWriteTextFormat = {
                let f = ui::format_face("Lucida Sans Unicode", 13.0, DWRITE_FONT_WEIGHT_BOLD);
                unsafe { let _ = f.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER); }
                f
            });
            let cx = m.pad_x + st.sel as f32 * m.pitch + m.tile / 2.0;
            br.SetColor(&col(1.0, 1.0, 1.0, 0.97));
            dc.DrawText(&w(&e.name), &TF.with(|t| t.clone()), &rf(cx - 140.0, m.label_cy - 10.0, cx + 140.0, m.label_cy + 10.0), &br, D2D1_DRAW_TEXT_OPTIONS_NONE, DWRITE_MEASURING_MODE_NATURAL);
        }
    }
    ui::gpu_end(&mut st.s);
}
fn paint() {
    let st = s();
    if !st.visible {
        return;
    }
    if liquid::leopard() {
        paint_leopard();
        return;
    }
    let Some((dc, pw, ph, wpx, hpx)) = begin() else { return };
    let m = st.m;
    let dark = ui::dark();
    let tahoe = liquid::on();
    let r = panel_r();
    let tint = if dark { col(0.15, 0.15, 0.16, if tahoe { 0.45 } else { 0.62 }) } else { col(0.96, 0.96, 0.95, if tahoe { 0.30 } else { 0.42 }) };
    unsafe {
        let Ok(br) = dc.CreateSolidColorBrush(&col(0.0, 0.0, 0.0, 1.0), None) else {
            ui::gpu_end(&mut st.s);
            return;
        };
        let rt: ID2D1RenderTarget = dc.cast().unwrap();
        if st.foto.is_some() {
            backdrop::foto_vidro(&dc, rf(0.0, 0.0, pw, ph), r, tint);
        } else if !st.glass {
            br.SetColor(&if dark { col(0.17, 0.17, 0.18, 0.96) } else { col(0.93, 0.93, 0.93, 0.96) });
            dc.FillRoundedRectangle(&comum::rr(rf(0.0, 0.0, pw, ph), r, r), &br);
        }
        if tahoe {
            if !backdrop::liquid() || st.foto.is_some() {
                liquid::rim0(&rt, rf(0.0, 0.0, pw, ph), r, dark); // com o Liquid Glass o vidro já tem o contorno
            }
        } else {
            br.SetColor(&if dark { col(1.0, 1.0, 1.0, 0.14) } else { col(1.0, 1.0, 1.0, 0.35) });
            dc.DrawRoundedRectangle(&comum::rr(rf(0.5, 0.5, pw - 0.5, ph - 0.5), r - 0.5, r - 0.5), &br, 1.0, None);
        }
        if st.janelas {
            paint_janelas(&dc, &br, dark);
        }
        for i in 0..if st.janelas { 0 } else { st.list.len() } {
            let x = m.pad_x + i as f32 * m.pitch;
            let tile = rf(x, m.pad_top, x + m.tile, m.pad_top + m.tile);
            if i == st.sel && tahoe {
                // Tahoe: o escolhido num quadrado MAIS ESCURO e translúcido, cantos de ~26% e um fio claro
                let tr_ = (tile.right - tile.left) * 0.26;
                br.SetColor(&if dark { col(0.0, 0.0, 0.0, 0.34) } else { col(0.0, 0.0, 0.0, 0.14) });
                dc.FillRoundedRectangle(&comum::rr(tile, tr_, tr_), &br);
                br.SetColor(&col(1.0, 1.0, 1.0, if dark { 0.18 } else { 0.40 }));
                dc.DrawRoundedRectangle(&comum::rr(rf(tile.left + 0.5, tile.top + 0.5, tile.right - 0.5, tile.bottom - 0.5), tr_, tr_), &br, 1.0, None);
            } else if i == st.sel {
                br.SetColor(&if dark { col(1.0, 1.0, 1.0, 0.14) } else { col(0.0, 0.0, 0.0, 0.22) });
                dc.FillRoundedRectangle(&comum::rr(tile, 5.0, 5.0), &br);
            }
            // o desenho visível do ícone tem 78: os do Mac têm margem transparente (corpo = 80,5% da imagem)
            draw_icon(&dc, i, tile, 0.805);
        }
        if let Some(e) = st.list.get(st.sel).filter(|_| !st.janelas) {
            let tf = ui::format(12.0, DWRITE_FONT_WEIGHT_NORMAL, false, DWRITE_TEXT_ALIGNMENT_CENTER);
            let _ = tf.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
            let _ = tf.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
            let cx = m.pad_x + st.sel as f32 * m.pitch + m.tile / 2.0;
            br.SetColor(&if dark { col(1.0, 1.0, 1.0, 0.80) } else { col(0.0, 0.0, 0.0, 0.70) });
            dc.DrawText(&w(&e.name), &tf, &rf(cx - 120.0, m.label_cy - 10.0, cx + 120.0, m.label_cy + 10.0), &br, D2D1_DRAW_TEXT_OPTIONS_NONE, DWRITE_MEASURING_MODE_NATURAL);
        }
    }
    ui::gpu_end(&mut st.s);
    if st.glass && st.foto.is_none() {
        backdrop::set(st.back, wpx as f32, hpx as f32, r * st.k * sc(), tint);
    }
}
/// as janelas do app escolhido, embaixo do painel dos ícones
fn mostra_janelas() {
    let st = s();
    if st.janelas || !st.visible || st.foto.is_some() || !do_app() {
        return;
    }
    let mut wins = Vec::new();
    if let Some(a) = selected_id().and_then(|i| apps::find_by_id(&i)) {
        let tela: Vec<(isize, bool)> = a.wins.iter().map(|w| (w.hwnd.0 as isize, unsafe { IsIconic(w.hwnd) }.as_bool())).collect();
        for k in ordena(&tela, RECENTES.get(), unsafe { GetForegroundWindow() }.0 as isize) {
            wins.extend(a.wins.iter().find(|w| w.hwnd.0 as isize == k).map(|w| (w.hwnd, w.title.clone())));
        }
    }
    let mut r = RECT::default();
    let _ = unsafe { GetWindowRect(st.wnd, &mut r) };
    crate::previa::no_seletor(wins, POINT { x: (r.left + r.right) / 2, y: r.bottom + (10.0 * sc()).round() as i32 }, sc());
}
fn show_now() {
    let st = s();
    unsafe {
        let _ = KillTimer(st.wnd, T_SHOWNOW);
        if !st.visible || IsWindowVisible(st.wnd).as_bool() {
            return;
        }
        if !liquid::leopard() {
            let _ = SetWindowPos(st.back, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW);
        }
        let _ = SetWindowPos(st.wnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW);
    }
    mostra_janelas();
}
static CURSOR_REF: Global<POINT> = Global::new(POINT { x: 0, y: 0 });
fn show() {
    let st = s();
    if st.visible || !st.active {
        return;
    }
    st.m = metricas();
    unsafe {
        let mut c = POINT::default();
        let _ = GetCursorPos(&mut c);
        *CURSOR_REF.get() = c; // issue #324: só mexer o mouse muda a seleção
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(MonitorFromPoint(c, MONITOR_DEFAULTTOPRIMARY), &mut mi);
        let mon = mi.rcMonitor;
        let k = sc();
        let (larg, alt) = ((mon.right - mon.left) as f32 * 0.94 / k, (mon.bottom - mon.top) as f32 * 0.86 / k);
        if st.janelas {
            (st.cols, st.k) = grade(st.list.len(), larg, alt);
        } else {
            st.k = 1f32.min(larg / panel_w()); // encolhe quando não cabe
        }
        let (wpx, hpx) = ((panel_w() * st.k * k).round() as i32, (panel_h() * st.k * k).round() as i32);
        let (x, y) = ((mon.left + mon.right - wpx) / 2, (mon.top + mon.bottom - hpx) / 2);
        // desenha antes de aparecer: o primeiro quadro já vem com os ícones
        let _ = SetWindowPos(st.wnd, HWND_TOPMOST, x, y, wpx, hpx, SWP_NOACTIVATE);
        st.visible = true;
        if st.janelas {
            poe_miniaturas(); // antes do desenho: as que o DWM recusar ganham o cartão
        }
        paint();
        let _ = SetWindowPos(st.back, HWND_TOPMOST, x, y, wpx, hpx, SWP_NOACTIVATE);
        // mostra só depois que o vidro redesenhado chegou à tela (senão a janela antiga aparecia por um quadro)
        if st.glass {
            backdrop::after_commit(st.wnd, WM_SHOWNOW);
            SetTimer(st.wnd, T_SHOWNOW, 50, None);
        } else {
            show_now();
        }
    }
}
fn hide() {
    let st = s();
    unsafe {
        let _ = KillTimer(st.wnd, T_SHOW);
        let _ = KillTimer(st.wnd, T_SHOWNOW);
        let _ = ShowWindow(st.wnd, SW_HIDE);
        let _ = ShowWindow(st.back, SW_HIDE);
    }
    solta_miniaturas();
    crate::previa::fim_do_seletor();
    st.visible = false;
    st.active = false;
}
fn selected_id() -> Option<String> {
    s().list.get(s().sel).map(|e| e.id.clone())
}
fn hit_icon(l: LPARAM) -> Option<usize> {
    let st = s();
    let k = sc() * st.k;
    let (x, y) = (get_x_lparam(l) as f32 / k, get_y_lparam(l) as f32 / k);
    if st.janelas {
        let n = st.list.len();
        return (0..n).find(|&i| {
            let c = celula(i, n, st.cols);
            x >= c.left && x < c.right && y >= c.top && y < c.bottom
        });
    }
    if y < st.m.pad_top || y > st.m.pad_top + st.m.tile {
        return None;
    }
    let i = ((x - st.m.pad_x) / st.m.pitch).floor();
    (i >= 0.0 && (i as usize) < st.list.len()).then_some(i as usize)
}
fn commit() {
    let id = selected_id();
    let win = if s().janelas { s().list.get(s().sel).map(|e| e.win) } else { crate::previa::escolhida() };
    hide();
    if let Some(h) = win {
        log!("seletor: uma janela de {}", id.and_then(|i| apps::find_by_id(&i)).map(|a| a.name.clone()).unwrap_or_default());
        apps::activate_window(h);
        return;
    }
    let Some(a) = id.and_then(|i| apps::find_by_id(&i)) else { return };
    log!("seletor: {}", a.name);
    if a.wins.is_empty() {
        apps::launch(a, ""); // o Finder sem janela: abre uma
    } else {
        apps::activate(a);
    }
}
unsafe extern "system" fn proc_(h: HWND, m: u32, w_: WPARAM, l: LPARAM) -> LRESULT {
    let st = s();
    match m {
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            BeginPaint(h, &mut ps);
            let _ = EndPaint(h, &ps);
            paint();
            return LRESULT(0);
        }
        WM_TIMER => {
            if w_.0 == T_SHOW {
                let _ = KillTimer(h, T_SHOW);
                show();
            } else if w_.0 == T_SHOWNOW {
                show_now(); // segurança: o aviso não veio
            }
            return LRESULT(0);
        }
        WM_SHOWNOW => {
            show_now();
            return LRESULT(0);
        }
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize), // o app de baixo continua com o teclado
        WM_CLOSE => {
            if st.active {
                hide(); // nunca destrói
            }
            return LRESULT(0);
        }
        WM_MOUSEMOVE => {
            // issue #324: o Windows manda WM_MOUSEMOVE para a janela que aparece debaixo de um cursor parado (jogo que
            // prende o mouse no centro): sem mexer o mouse, a seleção do teclado não é trocada pelo ícone embaixo dele
            let mut p = POINT::default();
            let _ = GetCursorPos(&mut p);
            let r = CURSOR_REF.get();
            if p.x == r.x && p.y == r.y {
                return LRESULT(0);
            }
            *r = p;
            if let Some(i) = hit_icon(l) {
                if i != st.sel {
                    st.sel = i;
                    paint();
                    mostra_janelas();
                }
            }
            return LRESULT(0);
        }
        WM_LBUTTONUP => {
            if let Some(i) = hit_icon(l) {
                st.sel = i;
                crate::previa::escolhe(-1); // clicou no ícone: o app
                commit();
            }
            return LRESULT(0);
        }
        _ => {}
    }
    DefWindowProcW(h, m, w_, l)
}
unsafe extern "system" fn back_proc(h: HWND, m: u32, w_: WPARAM, l: LPARAM) -> LRESULT {
    if m == WM_MOUSEACTIVATE {
        return LRESULT(MA_NOACTIVATE as isize);
    }
    DefWindowProcW(h, m, w_, l)
}
pub fn icons_changed() {
    let st = s();
    st.cache.clear();
    for e in st.list.iter_mut() {
        e.bmp = None;
    }
}
pub fn create(hi: HINSTANCE) -> bool {
    let st = s();
    unsafe {
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(back_proc), hInstance: hi, lpszClassName: w!("ShellSeletorFundo"), ..Default::default() });
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(proc_), hInstance: hi, lpszClassName: w!("ShellSeletor"), hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(), ..Default::default() });
        let ex = WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
        st.back = CreateWindowExW(ex | WS_EX_NOREDIRECTIONBITMAP, w!("ShellSeletorFundo"), w!(""), WS_POPUP, 0, 0, 10, 10, None, None, hi, None).unwrap_or_default();
        st.wnd = CreateWindowExW(ex | WS_EX_NOREDIRECTIONBITMAP, w!("ShellSeletor"), w!("Seletor de Apps"), WS_POPUP, 0, 0, 10, 10, None, None, hi, None).unwrap_or_default();
        if st.wnd.0.is_null() || st.back.0.is_null() {
            return false;
        }
        st.glass = backdrop::attach(st.back);
        let corner: u32 = if st.glass { 1 } else { 2 };
        if !st.glass {
            let _ = DestroyWindow(st.back);
            st.back = CreateWindowExW(ex, w!("ShellSeletorFundo"), w!(""), WS_POPUP, 0, 0, 10, 10, None, None, hi, None).unwrap_or_default();
            ui::acrylic(st.back, if ui::dark() { 0xC020_1E1E } else { 0xC0F6_F6F6 });
        }
        let _ = DwmSetWindowAttribute(st.back, DWMWINDOWATTRIBUTE(33), &corner as *const _ as *const _, 4);
        let none: u32 = 0xFFFF_FFFE;
        let _ = DwmSetWindowAttribute(st.back, DWMWINDOWATTRIBUTE(34), &none as *const _ as *const _, 4);
    }
    apps::ours().push(st.wnd);
    apps::ours().push(st.back);
    st.s.hwnd = st.wnd;
    true
}
pub fn is_active() -> bool {
    s().active
}
/// Tab/Shift+Tab com o Alt seguro (vem do gancho de teclado)
pub fn step(dir: i32) {
    let st = s();
    if !st.active {
        let t0 = anim::now();
        st.janelas = por_janela();
        if st.janelas {
            collect_janelas();
        } else {
            collect();
        }
        log!("seletor: lista em {:.1} ms", anim::now() - t0);
        if st.list.is_empty() {
            return;
        }
        st.active = true;
        let n = st.list.len();
        st.sel = if n > 1 {
            if dir > 0 {
                st.frente_na_lista as usize // o app anterior
            } else {
                n - 1
            }
        } else {
            0
        };
        show(); // aparece junto com o Tab, como o Cmd+Tab do Mac
        return;
    }
    let n = st.list.len() as i32;
    st.sel = (((st.sel as i32 + dir) % n + n) % n) as usize;
    if !st.visible {
        unsafe {
            let _ = KillTimer(st.wnd, T_SHOW);
        }
        show();
    } else {
        paint();
        mostra_janelas();
    }
}
pub fn key(vk: u32) {
    let st = s();
    if !st.active {
        return;
    }
    match vk {
        x if x == VK_ESCAPE.0 as u32 => hide(),
        x if x == VK_LEFT.0 as u32 || x == VK_RIGHT.0 as u32 => {
            let dir = if x == VK_LEFT.0 as u32 { -1 } else { 1 };
            match crate::previa::escolha() {
                (i, n) if crate::previa::escolhida().is_some() => crate::previa::escolhe((i + dir + n) % n), // entre as janelas
                _ => step(dir),
            }
        }
        x if x == VK_UP.0 as u32 || x == VK_DOWN.0 as u32 => {
            if !st.janelas && st.visible && do_app() {
                if x == VK_UP.0 as u32 {
                    crate::previa::escolhe(-1);
                } else if crate::previa::escolhida().is_none() {
                    let n = selected_id().and_then(|i| apps::find_by_id(&i)).map_or(0, |a| a.wins.len());
                    crate::previa::escolhe(primeira(st.frente_na_lista && st.sel == 0, n));
                }
            } else if st.janelas && st.visible {
                st.sel = outra_linha(st.sel, st.list.len(), st.cols, if x == VK_UP.0 as u32 { -1 } else { 1 });
                paint();
            }
        }
        x if x == 'Q' as u32 => {
            // encerra o escolhido e continua no seletor (como no Mac)
            let Some(a) = selected_id().and_then(|i| apps::find_by_id(&i)) else { return };
            apps::quit(a);
            if st.janelas {
                solta_miniaturas();
                let id = st.list[st.sel].id.clone();
                st.list.retain(|e| e.id != id); // todas as janelas do app
            } else {
                st.list.remove(st.sel);
            }
            if st.list.is_empty() {
                hide();
                return;
            }
            st.sel = st.sel.min(st.list.len() - 1);
            st.visible = false; // o painel encolhe: mostra de novo, recentrado
            show();
            mostra_janelas();
        }
        x if x == 'H' as u32 => {
            if let Some(a) = selected_id().and_then(|i| apps::find_by_id(&i)) {
                apps::hide(a);
                if st.janelas {
                    solta_miniaturas();
                    let id = st.list[st.sel].id.clone();
                    st.list.iter_mut().filter(|e| e.id == id).for_each(|e| e.min = true); // viram cartões
                    poe_miniaturas();
                    paint();
                }
            }
        }
        _ => {}
    }
}
pub fn release() {
    if s().active {
        commit();
    }
}
/// modo foto: o seletor no meio da tela com os apps fixos do Dock (o 2º escolhido, como num Alt+Tab)
pub fn foto(tela_w: f32, tela_h: f32) {
    let st = s();
    st.m = metricas();
    let order: Vec<String> = apps::list().iter().filter(|a| a.pinned || a.finder).take(8).map(|a| a.id.clone()).collect();
    fill(order);
    st.janelas = por_janela();
    if st.janelas {
        // janelas de exemplo (a foto não mostra as do usuário): duas do 2º app
        if let Some(e) = st.list.get(1) {
            let e = Entry { id: e.id.clone(), name: e.name.clone(), bmp: None, mac: e.mac, win: HWND::default(), min: true, th: 0 };
            st.list.insert(1, e);
        }
        for (i, e) in st.list.iter_mut().enumerate() {
            e.name = format!("{} {} - {}", tr("Janela"), i + 1, e.name);
        }
        if let Some(e) = st.list.get_mut(2) {
            e.name = format!("{0} - {0} - {0} - {0}", e.name); // um título que não cabe
        }
    }
    st.sel = 1.min(st.list.len().saturating_sub(1));
    st.active = true;
    st.visible = true;
    if st.janelas {
        (st.cols, st.k) = grade(st.list.len(), tela_w * 0.94, tela_h * 0.86);
    } else {
        st.k = 1f32.min(tela_w * 0.94 / panel_w());
    }
    let k = ui::foto_scale();
    st.foto = Some(((tela_w - panel_w() * st.k) / 2.0 * k, (tela_h - panel_h() * st.k) / 2.0 * k));
    paint();
    if !st.janelas && do_app() {
        let Some(nome) = st.list.get(st.sel).map(|e| e.name.clone()) else { return };
        let y = (tela_h + panel_h() * st.k) / 2.0 + 10.0;
        let caixas = crate::previa::foto_seletor((1..=2).map(|i| format!("{} {i} - {nome}", tr("Janela"))).collect(), tela_w / 2.0 * k, y * k);
        let mut surf = ui::GpuSurface::default();
        if let Some(dc) = ui::gpu_begin(&mut surf, (tela_w * k) as i32, (tela_h * k) as i32, 1.0) {
            for c in caixas {
                unsafe { icone(&dc, st.sel, c, 64.0 * k) };
            }
            ui::gpu_end(&mut surf);
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    #[test]
    fn ordem_das_janelas() {
        // a 9 fica sempre por cima, mas a última usada antes da 1 foi a 2; a 5 está minimizada
        let tela = [(9, false), (1, false), (3, false), (2, false), (5, true)];
        assert_eq!(ordena(&tela, &[1, 2, 5], 1), [1, 2, 9, 3, 5]);
        assert_eq!(ordena(&tela, &[], 0), [9, 1, 3, 2, 5]);
    }
    #[test]
    fn seta_para_baixo() {
        assert_eq!([primeira(true, 2), primeira(true, 1), primeira(false, 2)], [1, 0, 0]);
    }
    #[test]
    fn grade_das_janelas() {
        let (larg, alt) = (1920.0 * 0.94, 1080.0 * 0.86);
        assert_eq!(grade(1, larg, alt), (1, 1.0));
        assert_eq!(grade(8, larg, alt), (8, 1.0));
        assert_eq!(grade(9, larg, alt), (5, 1.0));
        for n in 1..=60 {
            for (l, a) in [(larg, alt), (1280.0 * 0.94, 720.0 * 0.86), (720.0, 1200.0)] {
                let (cols, k) = grade(n, l, a);
                let u = celula(n - 1, n, cols);
                assert!((cols as f32 * CEL_W + 2.0 * GRADE_PAD) * k <= l + 0.5 && (u.bottom + GRADE_PAD) * k <= a + 0.5, "{n} em {l}x{a}: {cols} {k}");
            }
        }
    }
    #[test]
    fn setas_entre_linhas() {
        // 5 em cima e 4 centradas embaixo
        assert_eq!(outra_linha(0, 9, 5, 1), 5);
        assert_eq!(outra_linha(4, 9, 5, 1), 8);
        assert_eq!(outra_linha(8, 9, 5, 1), 8);
        assert_eq!(outra_linha(2, 9, 5, -1), 2);
        assert!([3, 4].contains(&outra_linha(8, 9, 5, -1)));
    }
}
