//! pilhas.cpp: as Pilhas do Dock, como no Mac: clicar na pasta Downloads mostra os arquivos dela em Leque (os ícones
//! sobem em arco a partir do ícone, com o nome numa etiqueta à esquerda: o "Automático" do Mac), em Grade (painel de
//! vidro com as miniaturas) ou em Lista (menu). O botão direito escolhe a ordem e o jeito de ver (pilha_ordem /
//! pilha_ver). Clicar num arquivo abre; Esc ou clique fora fecha. No Leopard há também a pilha Aplicativos (Grade).
#![allow(dead_code)]

use std::collections::HashMap;
use std::sync::atomic::{AtomicI32, AtomicUsize, Ordering};
use std::sync::Mutex;

use comum::ctxmenu::{self, Item as MItem};
use comum::windows::core::*;
use comum::windows::Win32::Foundation::*;
use comum::windows::Win32::Graphics::Direct2D::Common::*;
use comum::windows::Win32::Graphics::Direct2D::*;
use comum::windows::Win32::Graphics::DirectWrite::*;
use comum::windows::Win32::Graphics::Dwm::*;
use comum::windows::Win32::Graphics::Gdi::*;
use comum::windows::Win32::System::Com::*;
use comum::windows::Win32::System::Ole::{DROPEFFECT_COPY, DROPEFFECT_LINK, DROPEFFECT_MOVE};
use comum::windows::Win32::System::Threading::{AttachThreadInput, GetCurrentProcessId, GetCurrentThreadId};
use comum::windows::Win32::UI::Controls::WM_MOUSELEAVE;
use comum::windows::Win32::UI::Input::KeyboardAndMouse::*;
use comum::windows::Win32::UI::Shell::*;
use comum::windows::Win32::UI::WindowsAndMessaging::*;
use comum::*;

use crate::quicklook;
use crate::{anim, apps, backdrop, dock, launchpad, liquid, log, menubar, shell, ui};

const WM_PL_ICON: u32 = WM_APP + 81;
const WM_PL_FRAME: u32 = WM_APP + 82;
const WM_PL_REFOCO: u32 = WM_APP + 83;
const WM_PL_PASTA: u32 = WM_APP + 84;
const COLS: usize = 6;
const CELL_W: f32 = 78.0;
const CELL_H: f32 = 86.0;
const HEAD: f32 = 30.0;
const FOOT: f32 = 30.0;
const ICON: f32 = 52.0;
const ARROW: f32 = 9.0;
const FAN_MAX: usize = 10;
/// Leque: x (DIP) do ícone no Dock dentro da janela; à esquerda ficam as etiquetas, à direita o arco (fan_right)
const FAN_LEFT: f32 = 390.0;
/// a pasta muda com o leque aberto (download terminando, arquivo apagado): relê a cada segundo
const TIMER_PASTA: usize = 7;
/// enquanto aberta: um clique fora ou outra janela na frente fecha a pilha, como no Mac. O WM_ACTIVATE sozinho não
/// basta: quando o Windows recusa o foco à pilha, ela nunca fica ativa e por isso nunca recebe o "perdeu o foco"
const TIMER_FORA: usize = 8;
/// a janela da frente logo depois de abrir (a pilha, ou o app que o Windows deixou na frente)
static FRENTE_AO_ABRIR: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);
/// botão do mouse apertado na última olhada (para contar só o clique novo)
static BOTAO_ANTES: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// arquivos de download ainda em andamento: some quando terminam e o nome definitivo aparece
const PARCIAIS: [&str; 7] = [".crdownload", ".part", ".partial", ".download", ".opdownload", ".tmp", ".!ut"];
const FAN_ITEM: f32 = 56.0;
const FAN_ICON: f32 = 46.0;
const FAN_BOTTOM: f32 = 18.0;
/// -1 = botão do rodapé / "Abrir no Finder"; -2 = nada
const H_BTN: i32 = -1;
const H_NONE: i32 = -2;
const H_PREV: i32 = -3;
const H_NEXT: i32 = -4;

#[derive(Default)]
struct File {
    path: String,
    name: String,
    app: String,
    img: Option<ui::Img>,
    bmp: Option<ID2D1Bitmap>,
    dir: bool,
    preview: Vec<File>,
}
/// miniaturas já lidas (caminho|px|tema -> tamanho, data, imagem): reabrir a pilha mostra os ícones na hora, sem o
/// quadrado azul de espera de cada um (o vídeo da pilha piscando em azul ao reabrir)
struct Cache {
    len: u64,
    modi: std::time::SystemTime,
    img: ui::Img,
    app: String,
    when: std::time::Instant,
}
static CACHE: Mutex<Option<std::collections::HashMap<String, Cache>>> = Mutex::new(None);
fn copia(i: &ui::Img) -> ui::Img {
    ui::Img { w: i.w, h: i.h, px: i.px.clone() }
}
fn assinatura(p: &str) -> (u64, std::time::SystemTime) {
    std::fs::metadata(p).map(|m| (m.len(), m.modified().unwrap_or(std::time::UNIX_EPOCH))).unwrap_or((0, std::time::UNIX_EPOCH))
}
fn cache_get(k: &str, p: &str) -> Option<(ui::Img, String)> {
    let (len, modi) = assinatura(p);
    let c = CACHE.lock().unwrap();
    c.as_ref()?.get(k).filter(|e| e.len == len && e.modi == modi && e.when.elapsed().as_secs() < 60)
        .map(|e| (copia(&e.img), e.app.clone()))
}
fn cache_put(k: String, p: &str, img: &ui::Img, app: &str) {
    let (len, modi) = assinatura(p);
    let mut c = CACHE.lock().unwrap();
    let m = c.get_or_insert_with(Default::default);
    if m.len() > 300 {
        m.clear();
    }
    m.insert(k, Cache { len, modi, img: copia(img), app: app.into(), when: std::time::Instant::now() });
}
struct Parent {
    title: String,
    items: Vec<String>,
    page: usize,
}

struct Press {
    hit: i32,
    path: String,
    start: DragStart,
}

impl Press {
    fn click(&self, hit: i32, path: &str, at: POINT) -> bool {
        self.hit == hit && self.path == path && !self.start.moved(at)
    }

    fn can_drag(&self, apps: bool, at: POINT) -> bool {
        !apps && self.hit >= 0 && !self.path.is_empty() && self.start.moved(at)
    }
}

#[derive(Default)]
struct S {
    wnd: HWND,
    back: HWND,
    prev_fg: HWND,
    s: ui::GpuSurface,
    glass: bool,
    open: bool,
    open_at: f64,
    closing: bool,
    close_at: f64,
    hover: i32,
    press: Option<Press>,
    in_glass: bool,
    arrow_x: f32,
    /// Dock à esquerda (1) ou à direita (2): a Grade abre ao lado, sem setinha
    side: i32,
    fan: bool,
    /// Leopard: a pasta Aplicativos como Pilha em Grade (os atalhos do Menu Iniciar)
    apps: bool,
    /// Caminho real das pastas fixadas. Vazio nos itens nativos.
    folder: String,
    catalog: HashMap<String, String>,
    groups: HashMap<String, Vec<String>>,
    parent: Option<Parent>,
    pages: Vec<String>,
    page: usize,
    wheel: i32,
    maxn: usize,
    tf: Option<[IDWriteTextFormat; 4]>,
    foto: bool,
    /// Leque: quanto o arco vai para a direita (menos perto da borda da tela, para o de cima não sair dela)
    curve: f32,
    /// onde a pilha abriu (para pôr no lugar de novo quando a pasta muda com ela aberta)
    anchor: POINT,
    /// quantos itens a lista pediu ao abrir (o Leque cabe na altura da tela)
    pedidos: usize,
    /// a pasta como estava na última leitura (caminho, tamanho, data)
    sig: Vec<(String, u64, std::time::SystemTime)>,
    leitura: Option<std::sync::mpsc::Receiver<Vec<String>>>,
    lista_aguardando: Option<(POINT, HWND)>,
    /// modo foto: a largura da tela em px (a borda direita)
    foto_w: i32,
}
static FILES: Mutex<Vec<File>> = Mutex::new(Vec::new());
static GEN: AtomicI32 = AtomicI32::new(0);
/// quantos itens há em FILES (lido sem travar: o desenho já segura a trava)
static COUNT: AtomicUsize = AtomicUsize::new(0);
static SS: Global<Option<S>> = Global::new(None);
fn s() -> &'static mut S {
    SS.get().get_or_insert_with(|| S { hover: H_NONE, maxn: 18, curve: 0.9, ..Default::default() })
}
fn sc() -> f32 {
    if s().foto {
        ui::foto_scale()
    } else {
        ui::scale(s().wnd)
    }
}
fn r_() -> f32 {
    if liquid::on() {
        20.0 // a pilha em grade é um popover: no Tahoe raio 20 e 13 de margem
    } else {
        12.0
    }
}
fn pad() -> f32 {
    if liquid::on() {
        13.0
    } else {
        12.0
    }
}
fn n_files() -> usize {
    COUNT.load(Ordering::Relaxed)
}
fn rows() -> usize {
    // A última página mantém a posição das setas e do botão do Finder.
    s().pages.len().min(s().maxn).max(n_files()).div_ceil(COLS).max(1)
}
fn pw() -> f32 {
    pad() * 2.0 + COLS as f32 * CELL_W
}
fn ph() -> f32 {
    HEAD + rows() as f32 * CELL_H + FOOT + ARROW // com a setinha embaixo (fora do vidro)
}
fn cell_rect(i: usize) -> RectF {
    let (x, y) = (pad() + (i % COLS) as f32 * CELL_W, HEAD + (i / COLS) as f32 * CELL_H);
    rf(x, y, x + CELL_W, y + CELL_H)
}
fn btn_rect() -> RectF {
    let y = HEAD + rows() as f32 * CELL_H;
    rf(pw() / 2.0 - 70.0, y + 2.0, pw() / 2.0 + 70.0, y + 26.0)
}
/// o ponto (px no painel) de onde o painel cresce e para onde volta: o ícone no Dock
fn grow_x(wpx: i32, k: f32) -> f32 {
    match s().side {
        1 => 0.0,
        2 => wpx as f32,
        _ => s().arrow_x * k,
    }
}
fn grow_y(hpx: i32) -> f32 {
    if s().side != 0 {
        hpx as f32 / 2.0
    } else {
        hpx as f32
    }
}
fn fan_h() -> f32 {
    FAN_BOTTOM + (n_files() + 1) as f32 * FAN_ITEM + 24.0
}
/// o arco à direita do ícone no Dock: cabe o de cima inteiro ("Abrir no Finder"; antes ele saía da janela e só a
/// etiqueta aparecia)
fn fan_right() -> f32 {
    let n = n_files() as f32;
    (s().curve * n * n + FAN_ICON / 2.0 + 10.0).max(70.0)
}
fn fan_w() -> f32 {
    FAN_LEFT + fan_right()
}
/// posição final do item i (0 = o de baixo, mais perto do Dock; n = "Abrir no Finder"), em DIP
fn fan_pos(i: usize) -> Ponto {
    let fi = i as f32;
    pt(FAN_LEFT + s().curve * fi * fi, fan_h() - FAN_BOTTOM - (fi + 0.5) * FAN_ITEM) // o arco: sobe e vai para a direita
}
fn tfs() -> &'static [IDWriteTextFormat; 4] {
    s().tf.get_or_insert_with(|| {
        let c = DWRITE_TEXT_ALIGNMENT_CENTER;
        let title = ui::format(11.5, DWRITE_FONT_WEIGHT_SEMI_BOLD, false, c);
        let name = ui::format(10.0, DWRITE_FONT_WEIGHT_NORMAL, false, c);
        let btn = ui::format(11.5, DWRITE_FONT_WEIGHT_NORMAL, false, c);
        // etiqueta do Leque: uma linha só, com "…" no nome comprido (antes quebrava em duas e a caixa de 22 px mostrava
        // só o meio do nome, "serves a Great Space — Find Yours in These Fre")
        let label = ui::format(11.5, DWRITE_FONT_WEIGHT_NORMAL, false, DWRITE_TEXT_ALIGNMENT_LEADING);
        unsafe {
            let _ = label.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
            let _ = comum::cjk::quebrar(&label, DWRITE_WORD_WRAPPING_NO_WRAP);
            let dots = ui::dw().CreateEllipsisTrimmingSign(&label).ok();
            let _ = label.SetTrimming(&DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, delimiter: 0, delimiterCount: 0 }, dots.as_ref());
        }
        unsafe {
            let _ = title.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_NEAR);
            let _ = name.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_NEAR);
            // a célula só tem uma linha: quebrar mostrava só as primeiras palavras ("Outro nome"); agora com "…"
            let _ = comum::cjk::quebrar(&name, DWRITE_WORD_WRAPPING_NO_WRAP);
            let dots = ui::dw().CreateEllipsisTrimmingSign(&name).ok();
            let _ = name.SetTrimming(&DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, delimiter: 0, delimiterCount: 0 }, dots.as_ref());
        }
        [title, name, btn, label]
    })
}
fn hide(restore: bool) {
    take_press();
    let st = s();
    if !st.open || st.closing {
        return;
    }
    unsafe {
        if restore && !st.prev_fg.0.is_null() && IsWindow(st.prev_fg).as_bool() {
            let _ = SetForegroundWindow(st.prev_fg);
        }
    }
    st.closing = true; // some na mola de volta para o ícone; o relógio de quadros esconde no fim
    st.close_at = anim::now();
    ui::frame_clock(st.wnd, WM_PL_FRAME, true);
}
fn hide_now() {
    take_press();
    let st = s();
    st.leitura = None;
    st.lista_aguardando = None;
    st.open = false;
    st.closing = false;
    ui::frame_clock(st.wnd, WM_PL_FRAME, false);
    unsafe {
        let _ = KillTimer(st.wnd, TIMER_PASTA);
        let _ = KillTimer(st.wnd, TIMER_FORA);
        let _ = ShowWindow(st.wnd, SW_HIDE);
        let _ = ShowWindow(st.back, SW_HIDE);
    }
}
/// a mola de abrir (crescendo a partir do ícone): só escala e opacidade, sem redesenhar
fn motion() {
    let st = s();
    if st.foto {
        return;
    }
    if st.fan {
        paint_fan();
        return;
    }
    let k = sc();
    let (wpx, hpx) = ((pw() * k).round() as i32, (ph() * k).round() as i32);
    let mo = anim::painel(!st.closing, st.open_at, st.close_at, anim::now());
    let (cx, cy) = (grow_x(wpx, k), grow_y(hpx));
    if st.in_glass {
        backdrop::fade(st.back, mo.fade, mo.scale, cx, cy); // o desenho está dentro do vidro: vão juntos
    } else {
        ui::gpu_motion(&st.s, mo.scale, cx, cy, mo.fade);
        if st.glass {
            backdrop::fade(st.back, mo.fade, mo.scale, cx, cy);
        }
    }
}
unsafe fn draw_icon(dc: &ID2D1DeviceContext, f: &mut File, cx: f32, cy: f32, size: f32, ir: RectF) {
    let rt: ID2D1RenderTarget = dc.cast().unwrap();
    if f.bmp.is_none() {
        if let Some(img) = f.img.take() {
            f.bmp = ui::bitmap(&rt, img.w, img.h, &img.px);
        }
    }
    if let Some(b) = &f.bmp {
        let sz = b.GetSize();
        let kk = (size / sz.width).min(size / sz.height);
        let (w_, hh) = (sz.width * kk, sz.height * kk);
        dc.DrawBitmap(b, Some(&rf(cx - w_ / 2.0, cy - hh / 2.0, cx + w_ / 2.0, cy + hh / 2.0)), 1.0, D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, None, None);
    } else if f.dir {
        ui::draw_folder(&rt, ir, 0);
    } else {
        // enquanto a miniatura não chega: uma folha clara (antes todo arquivo virava uma pasta azul)
        let (pw_, ph_) = (size * 0.70, size * 0.90);
        let pg = rf(cx - pw_ / 2.0, cy - ph_ / 2.0, cx + pw_ / 2.0, cy + ph_ / 2.0);
        if let Ok(br) = dc.CreateSolidColorBrush(&col(1.0, 1.0, 1.0, 0.92), None) {
            dc.FillRoundedRectangle(&rr(pg, size * 0.05, size * 0.05), &br);
            br.SetColor(&col(0.0, 0.0, 0.0, 0.18));
            dc.DrawRoundedRectangle(&rr(pg, size * 0.05, size * 0.05), &br, 1.0, None);
        }
    }
    for (i, app) in f.preview.iter_mut().enumerate() {
        let x = cx + (i % 2) as f32 * size * 0.26 - size * 0.13;
        let y = cy + (i / 2) as f32 * size * 0.26 - size * 0.065;
        draw_icon(dc, app, x, y, size * 0.23, ir);
    }
}
unsafe fn txt(dc: &ID2D1DeviceContext, br: &ID2D1SolidColorBrush, t: &str, tf: &IDWriteTextFormat, r: RectF) {
    dc.DrawText(&w(t), tf, &r, br, D2D1_DRAW_TEXT_OPTIONS_CLIP, DWRITE_MEASURING_MODE_NATURAL);
}
/// o corpo e a setinha numa peça só (Leopard) ou só a setinha
unsafe fn arrow_shape(body: f32, rr_: f32, with_body: bool) -> Option<ID2D1PathGeometry> {
    let g = ui::d2d().CreatePathGeometry().ok()?;
    let sk = g.Open().ok()?;
    let ax = s().arrow_x.clamp(rr_ + ARROW, pw() - rr_ - ARROW);
    let arc = |p: Ponto| D2D1_ARC_SEGMENT { point: p, size: D2D_SIZE_F { width: rr_, height: rr_ }, rotationAngle: 0.0, sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE, arcSize: D2D1_ARC_SIZE_SMALL };
    if with_body {
        let w_ = pw();
        sk.BeginFigure(pt(rr_, 0.0), D2D1_FIGURE_BEGIN_FILLED);
        sk.AddLine(pt(w_ - rr_, 0.0));
        sk.AddArc(&arc(pt(w_, rr_)));
        sk.AddLine(pt(w_, body - rr_));
        sk.AddArc(&arc(pt(w_ - rr_, body)));
        sk.AddLine(pt(ax + ARROW, body));
        sk.AddLine(pt(ax, body + ARROW - 1.0));
        sk.AddLine(pt(ax - ARROW, body));
        sk.AddLine(pt(rr_, body));
        sk.AddArc(&arc(pt(0.0, body - rr_)));
        sk.AddLine(pt(0.0, rr_));
        sk.AddArc(&arc(pt(rr_, 0.0)));
    } else {
        sk.BeginFigure(pt(ax - ARROW, body - 0.5), D2D1_FIGURE_BEGIN_FILLED);
        sk.AddLine(pt(ax, body + ARROW - 1.0));
        sk.AddLine(pt(ax + ARROW, body - 0.5));
    }
    sk.EndFigure(D2D1_FIGURE_END_CLOSED);
    sk.Close().ok()?;
    Some(g)
}
fn total_pages() -> usize {
    s().pages.len().div_ceil(s().maxn.max(1)).max(1)
}
fn page_files(files: Vec<String>) -> Vec<String> {
    if s().fan { return files; }
    s().pages = files;
    s().page = s().page.min(total_pages() - 1);
    visible_page(&s().pages, s().page, s().maxn)
}
fn visible_page(items: &[String], page: usize, n: usize) -> Vec<String> {
    items.iter().skip(page * n).take(n).cloned().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stack_click_and_drag_are_exclusive_and_keep_the_original_file() {
        let at = POINT { x: 180, y: 120 };
        let away = POINT { x: -250, y: 120 };
        let mut press = Press {
            hit: 3, path: r"C:\test\one.txt".to_owned(),
            start: DragStart::new(unsafe { GetDesktopWindow() }, at),
        };
        assert!(press.click(3, &press.path, at));
        assert!(!press.click(3, r"C:\test\two.txt", at));
        assert!(!press.click(2, &press.path, at));
        assert!(!press.can_drag(false, at));
        assert!(press.can_drag(false, away));
        assert!(!press.click(3, &press.path, away));
        assert!(!press.can_drag(true, away));
        for id in [H_BTN, H_NEXT, H_PREV, H_NONE] {
            press.hit = id;
            assert!(!press.can_drag(false, away));
        }
        assert!(drag_object("launchpad:folder").is_none());
    }

    #[test]
    fn shell_drag_exports_a_real_file_and_copies_it_to_a_folder() {
        use comum::windows::Win32::System::Ole::{IDropTarget, OleInitialize, OleUninitialize};
        use comum::windows::Win32::System::SystemServices::{MK_CONTROL, MK_LBUTTON};
        use std::fs;
        let root = std::env::temp_dir().join(format!("wacos-pilha-ole-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let dest = root.join("Destino");
        fs::create_dir(&dest).unwrap();
        let name = "Проверка & Drag (1).txt";
        let src = root.join(name);
        fs::write(&src, b"stack test").unwrap();
        unsafe {
            OleInitialize(None).unwrap();
            {
                let path = src.to_str().unwrap();
                let (item, obj) = drag_object(path).unwrap();
                drag_image(&item, &obj, 48);
                assert_eq!(dock::files_of(Some(&obj)), [path]);
                assert!(dock_pastas::caminho(&obj).is_none());
                let target: IDropTarget = ctxmenu::get_ui_object(HWND::default(), &[dest.to_str().unwrap().to_owned()]).unwrap();
                let mut effect = DROPEFFECT_COPY;
                let pt = POINTL::default();
                target.DragEnter(&obj, MK_LBUTTON | MK_CONTROL, pt, &mut effect).unwrap();
                assert_eq!(effect, DROPEFFECT_COPY);
                target.DragLeave().unwrap();
                assert!(!dest.join(name).exists());
                target.DragEnter(&obj, MK_LBUTTON | MK_CONTROL, pt, &mut effect).unwrap();
                target.Drop(&obj, MK_CONTROL, pt, &mut effect).unwrap();
            }
            OleUninitialize();
        }
        assert_eq!(fs::read(&src).unwrap(), b"stack test");
        assert_eq!(fs::read(dest.join(name)).unwrap(), b"stack test");
        fs::remove_file(dest.join(name)).unwrap();
        fs::remove_file(src).unwrap();
        fs::remove_dir(dest).unwrap();
        fs::remove_dir(root).unwrap();
    }

    #[test]
    fn grid_reaches_last_application_without_overlap() {
        let paths: Vec<_> = (0..169).map(|i| format!("app{i}")).collect();
        let pages: Vec<_> = (0..5).flat_map(|i| visible_page(&paths, i, 42)).collect();
        assert_eq!(paths, pages);
        assert_eq!(visible_page(&paths, 4, 42), ["app168"]);
        assert!(visible_page(&[], 0, 42).is_empty());
    }
    #[test]
    fn dock_uses_launchpad_order_and_returns_to_same_page() {
        let mut st = S { maxn: 2, ..Default::default() };
        let mut ids = Vec::new();
        for (id, name) in [("a", "Alpha"), ("b", "Beta"), ("c", "Clock"), ("d", "Delta"), ("e", "Echo"), ("f", "Foxtrot")] {
            st.catalog.insert(id.into(), name.into());
            ids.push(id.to_owned());
        }
        let groups = vec![
            ("Утилиты".into(), vec!["D".into(), "c".into(), "hidden".into(), "C".into(), "a".into()]),
            ("Empty".into(), vec!["unknown".into(), "d".into()]),
        ];
        let key = launchpad::chave_pasta("Утилиты");
        st.group_apps(&mut ids, groups, &["Foxtrot".into(), "Echo".into(), key.clone()], true);
        assert_eq!(ids, ["f", "e", "pasta:Утилиты", "b"]);
        assert_eq!(st.groups.len(), 1);
        st.pages = ids.clone();
        st.page = 1;
        assert!(!st.enter_group("b"));
        assert!(st.enter_group(&key));
        assert_eq!(st.page, 0);
        assert_eq!(st.parent.as_ref().unwrap().title, "Утилиты");
        assert_eq!(st.pages, ["d", "c", "a"]);
        assert!(!st.enter_group(&key));
        assert_eq!(visible_page(&st.pages, 1, st.maxn), ["a"]);
        assert!(st.leave_group());
        assert_eq!((st.page, &st.pages), (1, &ids));
        assert!(!st.leave_group());
    }

    #[test]
    fn dock_classic_uses_launchpad_ids_and_keeps_real_shortcuts() {
        let mut st = S::default();
        st.catalog = [("1", "Alpha"), ("2", "Delta"), ("3", "Doc"), ("4", "Echo")].into_iter()
            .map(|(id, name)| (id.into(), name.into())).collect();
        let mut ids: Vec<_> = st.catalog.keys().cloned().collect();
        st.group_apps(&mut ids, vec![("Tools".into(), vec!["1".into(), "4".into()])], &["2".into()], false);
        assert_eq!(ids, ["2", "3", "pasta:Tools"]);
        assert!(!st.enter_group("3"));
        assert_eq!(apps::app_label(".lnk".into(), r"{Folder}\ATOL\Drivers8\Doc"), "Doc");
        assert_eq!(apps::app_label("Named shortcut".into(), r"{Folder}\Something"), "Named shortcut");
    }

    #[test]
    fn folder_settings_stay_separate() {
        assert_eq!(key("", "ver"), "pilha_ver");
        assert_ne!(key(r"D:\A", "ver"), key(r"C:\A", "ver"));
        assert_eq!(key(r"D:\A", "ver"), key(r"d:\a\", "ver"));
        assert_ne!(key(r"D:\A", "ver"), key(r"D:\A", "ordem"));
    }
    #[test]
    fn dock_folder_menu_keeps_three_independent_choices() {
        // A foto não grava preferências. O processo filho isola o idioma e o mapa global do Shell.
        if std::env::var_os("WACOS_TEST_FOLDER_MENU").is_none() {
            let status = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "pilhas::tests::dock_folder_menu_keeps_three_independent_choices"])
                .env("WACOS_TEST_FOLDER_MENU", "1").status().unwrap();
            assert!(status.success());
            return;
        }
        shell::set_foto();
        idioma::set(idioma::from_code("ru"));
        let checked = |p: &str| menu_pasta(p, true, false).into_iter()
            .filter(|item| item.checked).map(|item| item.id).collect::<Vec<_>>();
        let pasta = r"D:\Work";
        for id in [101, 400, 200] {
            assert!(opcao_pasta("", id));
        }
        let menu = menu_pasta("", true, false);
        assert_eq!(menu.iter().filter(|m| m.header).map(|m| m.label.as_str()).collect::<Vec<_>>(),
            ["Сортировать по", "Отображать", "Показывать содержимое как"]);
        assert_eq!(menu.iter().filter(|m| m.checked).map(|m| m.label.as_str()).collect::<Vec<_>>(),
            ["Дате добавления", "Папкой", "Веер"]);
        assert_eq!(menu.iter().filter(|m| !m.sub.is_empty()).count(), 1);
        assert_eq!(menu.last().unwrap().label, "Открыть «Загрузки»");
        assert_eq!(checked(""), [101, 400, 200]);
        assert!(opcao_pasta(pasta, 401));
        assert!(!ativa(pasta));
        for ord in 100..=104 {
            assert!(opcao_pasta(pasta, ord));
            for ex in [400, 401] {
                assert!(opcao_pasta(pasta, ex));
                for ver in 200..=203 {
                    assert!(opcao_pasta(pasta, ver));
                    assert_eq!(checked(pasta), [ord, ex, ver]);
                    assert!(ativa(pasta));
                }
            }
        }
        assert_eq!(checked(""), [101, 400, 200]);
        assert!(opcao_pasta(pasta, 402) && !ativa(pasta));
        assert!(opcao_pasta(pasta, 400) && !ativa(pasta));
        assert!(opcao_pasta(pasta, 200) && ativa(pasta));
        assert_eq!(checked(pasta), [104, 400, 200]);
        idioma::set(idioma::from_code("en"));
        let menu = menu_pasta(pasta, true, true);
        assert_eq!(menu[0].label, "Sort By");
        assert_eq!(menu.last().unwrap().label, "Open “Work”");
        assert!(menu.iter().any(|m| m.sub.iter().any(|opt| opt.id == 4)));
    }
    #[test]
    fn ordinary_folders_include_tmp_files_and_sort_by_name() {
        let dir = std::env::temp_dir().join(format!("wacos-pilha-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let p = dir.to_str().unwrap();
        let a = dir.join("A.tmp");
        let b = dir.join("b.txt");
        std::fs::write(&b, b"B").unwrap();
        std::fs::write(&a, b"A").unwrap();
        let all = folder_files(p, "nome", 5, false);
        let downloads = folder_files(p, "nome", 5, true);
        std::fs::remove_file(&b).unwrap();
        std::fs::remove_file(&a).unwrap();
        std::fs::remove_dir(&dir).unwrap();
        assert_eq!(all, [a.to_str().unwrap(), b.to_str().unwrap()]);
        assert_eq!(downloads, [b.to_str().unwrap()]);
    }
}
impl S {
    fn enter_group(&mut self, key: &str) -> bool {
        let Some(members) = self.groups.get(key) else { return false };
        if self.parent.is_some() { return false; }
        self.parent = Some(Parent {
            title: self.catalog[key].clone(),
            items: std::mem::replace(&mut self.pages, members.clone()),
            page: std::mem::take(&mut self.page),
        });
        true
    }

    fn leave_group(&mut self) -> bool {
        let Some(parent) = self.parent.take() else { return false };
        self.pages = parent.items;
        self.page = parent.page;
        true
    }
}

fn redraw_group() {
    let st = s();
    st.wheel = 0;
    st.hover = H_NONE;
    let files = visible_page(&st.pages, st.page, st.maxn);
    load_files(&files, (ICON * sc()).round() as i32, false);
    place(st.anchor);
    paint();
}

fn footer() -> String {
    if s().parent.is_some() { format!("‹  {}", tr("Aplicativos")) } else { format!("{}  ›", tr("Abrir no Finder")) }
}

fn change_page(delta: i32) {
    let st = s();
    let next = st.page.saturating_add_signed(delta as isize).min(total_pages() - 1);
    if next == st.page { return; }
    st.page = next;
    st.hover = H_NONE;
    let files = visible_page(&st.pages, st.page, st.maxn);
    load_files(&files, (ICON * sc()).round() as i32, false);
    if !st.apps { st.sig = assinaturas(&files); }
    paint();
}
unsafe fn draw_header(dc: &ID2D1DeviceContext, br: &ID2D1SolidColorBrush, tf: &IDWriteTextFormat) {
    let st = s();
    let title = grid_title();
    let pages = total_pages();
    if pages > 1 {
        txt(dc, br, &format!("{}   {}/{}", title, st.page + 1, pages), tf, rf(42.0, 7.0, pw() - 42.0, HEAD));
        if st.page > 0 { txt(dc, br, "◀", tf, rf(0.0, 7.0, 42.0, HEAD)); }
        if st.page + 1 < pages { txt(dc, br, "▶", tf, rf(pw() - 42.0, 7.0, pw(), HEAD)); }
    } else {
        txt(dc, br, &title, tf, rf(0.0, 7.0, pw(), HEAD));
    }
}
/// Mac OS X Leopard: a Pilha em Grade do 10.5 — painel preto translúcido (sem desfoque) de cantos redondos com o fio
/// claro em volta, o nome da pasta em branco, ícones com o nome em branco e o botão escuro "Abrir no Finder ›"
fn grid_title() -> String {
    let st = s();
    if let Some(parent) = &st.parent { return parent.title.clone(); }
    if st.apps { return tr("Aplicativos"); }
    if st.hover >= 0 {
        let files = FILES.lock().unwrap();
        if let Some(f) = files.get(st.hover as usize).filter(|f| !f.app.is_empty()) {
            return format!("{}{}", tr("Abrir com "), f.app);
        }
    }
    if st.folder.is_empty() { "Downloads".into() } else { dock::folder_name(&st.folder) }
}

unsafe fn paint_leopard_on(dc: &ID2D1DeviceContext) {
    let st = s();
    let tf = tfs();
    let Ok(br) = dc.CreateSolidColorBrush(&col(1.0, 1.0, 1.0, 1.0), None) else { return };
    let body = ph() - ARROW;
    if let Some(shape) = arrow_shape(body, 12.0, true) {
        br.SetColor(&col(0.11, 0.11, 0.12, 0.92)); // a grade do 10.5 quase não deixava ver o fundo
        dc.FillGeometry(&shape, &br, None);
        br.SetColor(&col(1.0, 1.0, 1.0, 0.28));
        dc.DrawGeometry(&shape, &br, 1.2, None);
    }
    br.SetColor(&col(1.0, 1.0, 1.0, 0.95));
    draw_header(dc, &br, &tf[0]);
    let mut files = FILES.lock().unwrap();
    if files.is_empty() {
        br.SetColor(&col(1.0, 1.0, 1.0, 0.6));
        txt(dc, &br, &tr("Nenhum item"), &tf[1], rf(0.0, HEAD + 30.0, pw(), HEAD + 60.0));
    }
    for (i, f) in files.iter_mut().enumerate() {
        let c = cell_rect(i);
        let cx = (c.left + c.right) / 2.0;
        let ir = rf(cx - ICON / 2.0, c.top + 8.0, cx + ICON / 2.0, c.top + 8.0 + ICON);
        if i as i32 == st.hover {
            // o item embaixo do ponteiro: quadro claro translúcido
            br.SetColor(&col(1.0, 1.0, 1.0, 0.16));
            dc.FillRoundedRectangle(&rr(rf(ir.left - 6.0, ir.top - 6.0, ir.right + 6.0, ir.bottom + 6.0), 6.0, 6.0), &br);
        }
        draw_icon(dc, f, cx, (ir.top + ir.bottom) / 2.0, ICON, ir);
        br.SetColor(&col(1.0, 1.0, 1.0, 0.95));
        txt(dc, &br, &f.name, &tf[1], rf(c.left + 4.0, ir.bottom + 4.0, c.right - 4.0, c.bottom - 2.0));
    }
    drop(files);
    // "Abrir no Finder ›" numa pílula escura com fio claro
    let b = btn_rect();
    let btn = footer();
    let tw = ui::text_width(&tf[2], &btn) + 24.0;
    let bc = (b.left + b.right) / 2.0;
    let pill = rf(bc - tw / 2.0, (b.top + b.bottom) / 2.0 - 10.0, bc + tw / 2.0, (b.top + b.bottom) / 2.0 + 10.0);
    br.SetColor(&col(1.0, 1.0, 1.0, if st.hover == H_BTN { 0.22 } else { 0.10 }));
    dc.FillRoundedRectangle(&rr(pill, 10.0, 10.0), &br);
    br.SetColor(&col(1.0, 1.0, 1.0, 0.35));
    dc.DrawRoundedRectangle(&rr(pill, 10.0, 10.0), &br, 1.0, None);
    br.SetColor(&col(1.0, 1.0, 1.0, 0.95));
    let _ = tf[2].SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
    txt(dc, &br, &btn, &tf[2], pill);
}
unsafe fn paint_grid_on(dc: &ID2D1DeviceContext) {
    let st = s();
    let tf = tfs();
    let dark = ui::dark();
    let Ok(br) = dc.CreateSolidColorBrush(&col(1.0, 1.0, 1.0, 1.0), None) else { return };
    let rt: ID2D1RenderTarget = dc.cast().unwrap();
    let (body, rad) = (ph() - ARROW, r_());
    let tint = if dark { col(0.13, 0.13, 0.14, 0.55) } else { col(0.96, 0.96, 0.97, 0.50) };
    if st.foto {
        backdrop::foto_vidro(dc, rf(0.0, 0.0, pw(), body), rad, tint);
    } else if !st.glass {
        br.SetColor(&if dark { col(0.16, 0.16, 0.17, 0.92) } else { col(0.95, 0.95, 0.96, 0.92) });
        dc.FillRoundedRectangle(&rr(rf(0.0, 0.0, pw(), body), rad, rad), &br);
    }
    if liquid::on() {
        liquid::rim0(&rt, rf(0.0, 0.0, pw(), body), rad, dark);
    } else {
        // contorno fino, como os painéis do Sequoia
        br.SetColor(&if dark { col(1.0, 1.0, 1.0, 0.14) } else { col(0.0, 0.0, 0.0, 0.12) });
        dc.DrawRoundedRectangle(&rr(rf(0.5, 0.5, pw() - 0.5, body - 0.5), rad, rad), &br, 1.0, None);
    }
    if st.side == 0 {
        // setinha apontando para o ícone no Dock (na cor do vidro); com o Dock do lado não há
        if let Some(tri) = arrow_shape(body, rad, false) {
            br.SetColor(&if dark { col(0.20, 0.20, 0.21, 0.92) } else { col(0.90, 0.90, 0.91, 0.95) });
            dc.FillGeometry(&tri, &br, None);
        }
    }
    let text = if dark { col(1.0, 1.0, 1.0, 0.92) } else { col(0.0, 0.0, 0.0, 0.85) };
    br.SetColor(&if dark { col(1.0, 1.0, 1.0, 0.55) } else { col(0.0, 0.0, 0.0, 0.5) }); // título pequeno, cinza, no meio
    draw_header(dc, &br, &tf[0]);
    let mut files = FILES.lock().unwrap();
    if files.is_empty() {
        br.SetColor(&if dark { col(1.0, 1.0, 1.0, 0.5) } else { col(0.0, 0.0, 0.0, 0.45) });
        txt(dc, &br, &tr("Nenhum item"), &tf[1], rf(0.0, HEAD + 30.0, pw(), HEAD + 60.0));
    }
    for (i, f) in files.iter_mut().enumerate() {
        let c = cell_rect(i);
        if i as i32 == st.hover {
            br.SetColor(&if dark { col(1.0, 1.0, 1.0, 0.12) } else { col(0.0, 0.0, 0.0, 0.08) });
            dc.FillRoundedRectangle(&rr(rf(c.left + 4.0, c.top + 2.0, c.right - 4.0, c.bottom - 2.0), 10.0, 10.0), &br);
        }
        let cx = (c.left + c.right) / 2.0;
        let ir = rf(cx - ICON / 2.0, c.top + 8.0, cx + ICON / 2.0, c.top + 8.0 + ICON);
        draw_icon(dc, f, cx, (ir.top + ir.bottom) / 2.0, ICON, ir); // miniatura no quadrado, sem esticar
        br.SetColor(&text);
        txt(dc, &br, &f.name, &tf[1], rf(c.left + 4.0, ir.bottom + 4.0, c.right - 4.0, c.bottom - 2.0));
    }
    drop(files);
    // rodapé: "Abrir no Finder", um link discreto como no Mac (azul com o mouse em cima)
    br.SetColor(&if st.hover == H_BTN {
        col(0.25, 0.56, 1.0, 1.0)
    } else if dark {
        col(1.0, 1.0, 1.0, 0.62)
    } else {
        col(0.0, 0.0, 0.0, 0.55)
    });
    let _ = tf[2].SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
    txt(dc, &br, &footer(), &tf[2], btn_rect());
}
fn paint() {
    let st = s();
    if !st.open {
        return;
    }
    if st.fan {
        paint_fan();
        return;
    }
    let k = sc();
    let (wpx, hpx) = ((pw() * k).round() as i32, (ph() * k).round() as i32);
    if liquid::leopard() {
        unsafe {
            if !st.back.0.is_null() && IsWindowVisible(st.back).as_bool() {
                let _ = ShowWindow(st.back, SW_HIDE);
            }
        }
        st.in_glass = false;
        let Some(dc) = ui::gpu_begin(&mut st.s, wpx, hpx, k) else { return };
        unsafe { paint_leopard_on(&dc) };
        ui::gpu_end(&mut st.s);
        motion();
        return;
    }
    let dark = ui::dark();
    // o vidro primeiro, já no tamanho certo
    let body_px = ((ph() - ARROW) * k).round();
    if st.glass && !st.foto {
        backdrop::set_pieces(st.back, wpx as f32, hpx as f32, &[backdrop::Piece { r: rf(0.0, 0.0, wpx as f32, body_px), radius: r_() * k, ..Default::default() }], if dark { col(0.13, 0.13, 0.14, 0.55) } else { col(0.96, 0.96, 0.97, 0.50) }, 24.0);
    }
    let gdc = if st.glass && !st.foto { backdrop::content_begin(st.back, wpx, hpx, k) } else { None };
    st.in_glass = gdc.is_some();
    let dc = match gdc {
        Some(d) => d,
        None => {
            let Some(d) = ui::gpu_begin(&mut st.s, wpx, hpx, k) else { return };
            d
        }
    };
    unsafe { paint_grid_on(&dc) };
    if st.in_glass {
        backdrop::content_end(st.back);
    } else {
        ui::gpu_end(&mut st.s);
    }
    motion();
}
/// Leque: cada item sobe do ícone no Dock com a sua mola, um pouco depois do de baixo; fechando, voltam todos juntos
fn fan_progress(i: usize) -> f32 {
    let st = s();
    if st.foto {
        return 1.0;
    }
    if anim::reduce_motion() {
        return if st.closing { 0.0 } else { 1.0 }; // Reduzir movimento: o leque aparece e some sem subir
    }
    if st.closing {
        let u = (((anim::now() - st.close_at) / 160.0) as f32).min(1.0);
        return 1.0 - u * u;
    }
    let t = ((anim::now() - st.open_at) / 1000.0) as f32 - i as f32 * 0.022;
    if t <= 0.0 {
        0.0
    } else {
        anim::spring(t, 0.34, 0.82)
    }
}
fn fan_done() -> bool {
    let st = s();
    if st.closing {
        anim::now() - st.close_at > 170.0
    } else {
        anim::now() - st.open_at > 380.0 + n_files() as f64 * 22.0
    }
}
fn fan_name(file: &File, hot: bool) -> String {
    if hot && !file.app.is_empty() {
        format!("{} · {}", file.app, file.name)
    } else {
        file.name.clone()
    }
}
fn fan_label(t: &str, c: Ponto) -> RectF {
    let tw = (ui::text_width(&tfs()[3], t) + 22.0).min(260.0);
    rf(c.x - FAN_ICON / 2.0 - 10.0 - tw, c.y - 11.0, c.x - FAN_ICON / 2.0 - 10.0, c.y + 11.0)
}
unsafe fn paint_fan_on(dc: &ID2D1DeviceContext) {
    let st = s();
    let tf = tfs();
    let Ok(br) = dc.CreateSolidColorBrush(&col(1.0, 1.0, 1.0, 1.0), None) else { return };
    let dark = ui::dark();
    let from = pt(st.arrow_x, fan_h() + 10.0); // o ícone no Dock, logo abaixo
    let mut base = mat::ident();
    dc.GetTransform(&mut base);
    let _ = tf[2].SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
    let mut files = FILES.lock().unwrap();
    let n = files.len();
    for i in (0..=n).rev() {
        // de cima para baixo: o de baixo fica por cima (como no Mac)
        let pr = fan_progress(i);
        if pr <= 0.001 {
            continue;
        }
        let to = fan_pos(i);
        let c = pt(from.x + (to.x - from.x) * pr, from.y + (to.y - from.y) * pr);
        let (k, a) = (0.35 + 0.65 * pr.min(1.0), (pr * 1.4).clamp(0.0, 1.0));
        dc.SetTransform(&mat::mul(&mat::scale(k, k, c.x, c.y), &base));
        let lp = D2D1_LAYER_PARAMETERS1 { contentBounds: rf(-1e7, -1e7, 1e7, 1e7), geometricMask: std::mem::ManuallyDrop::new(None), maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, maskTransform: mat::ident(), opacity: a, opacityBrush: std::mem::ManuallyDrop::new(None), layerOptions: D2D1_LAYER_OPTIONS1_NONE };
        dc.PushLayer(&lp, None);
        let ir = rf(c.x - FAN_ICON / 2.0, c.y - FAN_ICON / 2.0, c.x + FAN_ICON / 2.0, c.y + FAN_ICON / 2.0);
        let hot = i as i32 == st.hover || (i == n && st.hover == H_BTN);
        let name = if i == n {
            // topo: "Abrir no Finder" (círculo com a seta)
            br.SetColor(&if dark { col(0.30, 0.30, 0.32, 0.95) } else { col(0.96, 0.96, 0.97, 0.98) });
            dc.FillEllipse(&ell(c, 17.0, 17.0), &br);
            br.SetColor(&if dark { col(1.0, 1.0, 1.0, 0.9) } else { col(0.0, 0.0, 0.0, 0.75) });
            draw_strokes(dc, &br, &[(pt(c.x - 5.0, c.y + 5.0), pt(c.x + 5.0, c.y - 5.0)), (pt(c.x - 2.0, c.y - 5.0), pt(c.x + 5.0, c.y - 5.0)), (pt(c.x + 5.0, c.y - 5.0), pt(c.x + 5.0, c.y + 2.0))], 2.0, None);
            tr("Abrir no Finder")
        } else {
            let f = &mut files[i];
            draw_icon(dc, f, c.x, c.y, FAN_ICON, ir);
            fan_name(f, hot)
        };
        // etiqueta com o nome, à esquerda (escura e arredondada, como no Mac; azul com o mouse em cima)
        let lr = fan_label(&name, c);
        br.SetColor(&if hot { col(0.04, 0.48, 1.0, 0.95) } else { col(0.12, 0.12, 0.13, 0.82) });
        dc.FillRoundedRectangle(&rr(lr, 11.0, 11.0), &br);
        br.SetColor(&col(1.0, 1.0, 1.0, 0.95));
        txt(dc, &br, &name, &tf[3], rf(lr.left + 11.0, lr.top, lr.right - 9.0, lr.bottom));
        dc.PopLayer();
        dc.SetTransform(&base);
    }
}
fn paint_fan() {
    let st = s();
    let k = sc();
    let (wpx, hpx) = ((fan_w() * k).round() as i32, (fan_h() * k).round() as i32);
    let Some(dc) = ui::gpu_begin(&mut st.s, wpx, hpx, k) else { return };
    unsafe { paint_fan_on(&dc) };
    ui::gpu_end(&mut st.s);
}
fn hit_at(l: LPARAM) -> i32 {
    let st = s();
    let k = sc();
    let (x, y) = (get_x_lparam(l) as f32 / k, get_y_lparam(l) as f32 / k);
    let files = FILES.lock().unwrap();
    if st.fan {
        // ícone ou etiqueta de cada item; o de cima é o "Abrir no Finder"
        let n = files.len();
        for i in 0..=n {
            let c = fan_pos(i);
            let name = if i == n { tr("Abrir no Finder") } else { fan_name(&files[i], st.hover == i as i32) };
            let lr = fan_label(&name, c);
            if y >= c.y - FAN_ITEM / 2.0 && y < c.y + FAN_ITEM / 2.0 && x >= lr.left && x < c.x + FAN_ICON / 2.0 {
                return if i == n { H_BTN } else { i as i32 };
            }
        }
        return H_NONE;
    }
    if y < HEAD && total_pages() > 1 {
        if x < 42.0 { return H_PREV; }
        if x > pw() - 42.0 { return H_NEXT; }
    }
    if in_rect(&btn_rect(), x, y) {
        return H_BTN;
    }
    (0..files.len()).find(|&i| in_rect(&cell_rect(i), x, y)).map(|i| i as i32).unwrap_or(H_NONE)
}
fn open_in_finder() {
    let arg = if !s().folder.is_empty() { s().folder.as_str() }
        else if s().apps { "shell:Programs" } else { "shell:Downloads" };
    dock::open_finder(arg);
}
fn open_file(p: &str) {
    if s().apps && s().catalog.contains_key(p) {
        launchpad::pilha_abrir(p);
        return;
    }
    if !p.is_empty() && !std::path::Path::new(p).exists() {
        log!("pilha: {p} não existe mais (apagado ou renomeado com a pilha aberta)");
        return;
    }
    if p.is_empty() || shell::foto() { return; }
    if std::path::Path::new(p).is_dir() || ui::doc_is_app(p) {
        shell::abrir(Some("open"), p, "", "", SW_SHOWNORMAL);
        return;
    }
    // A escolha do Finder tem precedência. Consultar e invocar o handler
    // pode demorar, por isso fazemos ambos na mesma thread COM de fundo.
    let path = p.to_owned();
    std::thread::spawn(move || {
        let ci = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) };
        let ext = format!(".{}", ui::doc_ext(&path));
        if !comum::abrircom::abrir(HWND::default(), &path, &ext) && !comum::nomes::abrir_no_app_mac(&path) {
            shell::abrir(None, &path, "", "", SW_SHOWNORMAL);
        }
        if ci.is_ok() { unsafe { CoUninitialize() }; }
    });
}
fn path_at(i: i32) -> String {
    FILES.lock().unwrap().get(i.max(0) as usize).map(|f| f.path.clone()).filter(|_| i >= 0).unwrap_or_default()
}

fn take_press() -> Option<Press> {
    let press = s().press.take()?;
    unsafe {
        if GetCapture() == s().wnd {
            let _ = ReleaseCapture();
        }
    }
    Some(press)
}

fn point(l: LPARAM) -> POINT {
    POINT { x: get_x_lparam(l), y: get_y_lparam(l) }
}

// O objeto do arquivo inclui CF_HDROP e os formatos do Explorer. Uma pasta
// virtual do Launchpad, um botão ou uma referência da barra lateral não serve.
fn drag_object(path: &str) -> Option<(IShellItem, IDataObject)> {
    if !std::path::Path::new(path).is_absolute() || path.contains('\0') {
        return None;
    }
    unsafe {
        let item = SHCreateItemFromParsingName::<_, _, IShellItem>(pc(&wz(path)), None).ok()?;
        let data = item.BindToHandler::<_, IDataObject>(None, &BHID_DataObject).ok()?;
        Some((item, data))
    }
}

// A miniatura é opcional. Não esperar por um gerador de prévias ou baixar um arquivo da nuvem.
unsafe fn drag_image(item: &IShellItem, data: &IDataObject, px: i32) {
    let Ok(helper) = CoCreateInstance::<_, IDragSourceHelper>(&CLSID_DragDropHelper, None, CLSCTX_INPROC_SERVER) else { return };
    let Ok(factory) = item.cast::<IShellItemImageFactory>() else { return };
    let size = SIZE { cx: px, cy: px };
    let Ok(hb) = factory.GetImage(size, SIIGBF_INCACHEONLY).or_else(|_| factory.GetImage(size, SIIGBF_ICONONLY | SIIGBF_MEMORYONLY)) else { return };
    let mut bm = BITMAP::default();
    GetObjectW(hb, std::mem::size_of::<BITMAP>() as i32, Some(&mut bm as *mut _ as *mut _));
    let size = SIZE { cx: bm.bmWidth, cy: bm.bmHeight.abs() };
    let image = SHDRAGIMAGE {
        sizeDragImage: size, ptOffset: POINT { x: size.cx / 2, y: size.cy / 2 },
        hbmpDragImage: hb, crColorKey: COLORREF(0xFFFFFFFF),
    };
    if size.cx <= 0 || size.cy <= 0 || helper.InitializeFromBitmap(&image, data).is_err() {
        let _ = DeleteObject(hb);
    }
}

fn drag_file(path: &str) {
    if shell::foto() || s().apps {
        return;
    }
    let h = s().wnd;
    let px = (FAN_ICON * sc()).round() as i32;
    // O painel e o vidro não podem tapar o destino durante o laço modal do OLE.
    if s().open {
        hide_now();
    }
    let Some((item, data)) = drag_object(path) else { return };
    unsafe {
        drag_image(&item, &data, px);
        if GetAsyncKeyState(VK_LBUTTON.0 as i32) >= 0 {
            return;
        }
        crate::mesa::arrastando(true);
        let _ = SHDoDragDrop(h, &data, None, DROPEFFECT_COPY | DROPEFFECT_MOVE | DROPEFFECT_LINK);
        crate::mesa::arrastando(false);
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
            LRESULT(0)
        }
        WM_PL_ICON => {
            if w_.0 as i32 == GEN.load(Ordering::Relaxed) {
                paint();
            }
            LRESULT(0)
        }
        WM_PL_PASTA => {
            if let Some(rx) = &st.leitura {
                if let Ok(files) = rx.try_recv() {
                    st.leitura = None;
                    if let Some((anchor, fg)) = st.lista_aguardando.take() {
                        if fg == GetForegroundWindow() { show_list(anchor, files); }
                    } else if st.open && !st.closing {
                        atualiza_pasta(files);
                    }
                }
            }
            LRESULT(0)
        }
        WM_TIMER if w_.0 == TIMER_PASTA => {
            rele_pasta();
            LRESULT(0)
        }
        WM_TIMER if w_.0 == TIMER_FORA => {
            if fora_fecha() {
                hide(false);
            }
            LRESULT(0)
        }
        WM_INITMENUPOPUP | WM_DRAWITEM | WM_MEASUREITEM | WM_MENUCHAR => match ctxmenu::forward_owner_msg(m, w_, l) {
            Some(r) => r,
            None => DefWindowProcW(h, m, w_, l),
        },
        WM_PL_FRAME => {
            ui::frame_ack(h, WM_PL_FRAME);
            motion(); // Grade: só a mola; Leque: cada item na sua mola
            if st.fan {
                if fan_done() {
                    if st.closing {
                        hide_now();
                    } else {
                        ui::frame_clock(h, WM_PL_FRAME, false);
                    }
                }
            } else if st.closing {
                if anim::panel_out(anim::now() - st.close_at).done {
                    hide_now();
                }
            } else if anim::panel_in(anim::now() - st.open_at).done {
                ui::frame_clock(h, WM_PL_FRAME, false);
            }
            LRESULT(0)
        }
        WM_LBUTTONDOWN if st.open && !st.closing => {
            let hit = hit_at(l);
            st.press = Some(Press { hit, path: path_at(hit), start: DragStart::new(h, point(l)) });
            SetCapture(h);
            LRESULT(0)
        }
        WM_CAPTURECHANGED => {
            st.press = None;
            LRESULT(0)
        }
        WM_CANCELMODE => {
            take_press();
            DefWindowProcW(h, m, w_, l)
        }
        WM_MOUSEMOVE => {
            if let Some(press) = &st.press {
                if w_.0 & 1 == 0 || GetCapture() != h {
                    take_press();
                } else if press.can_drag(st.apps, point(l)) {
                    if let Some(press) = take_press() {
                        drag_file(&press.path);
                    }
                }
                return LRESULT(0);
            }
            let hv = hit_at(l);
            if hv != st.hover {
                st.hover = hv;
                paint();
            }
            let mut t = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 };
            let _ = TrackMouseEvent(&mut t);
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            if st.hover != H_NONE {
                st.hover = H_NONE;
                paint();
            }
            LRESULT(0)
        }
        WM_MOUSEWHEEL if !st.fan && total_pages() > 1 => {
            if st.press.is_some() { return LRESULT(0); }
            st.wheel += (w_.0 >> 16) as i16 as i32;
            let steps = st.wheel / 120;
            st.wheel %= 120;
            if steps != 0 { change_page(-steps); }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let Some(press) = take_press() else { return LRESULT(0) };
            if !is_open() || !press.click(hit_at(l), &path_at(press.hit), point(l)) {
                return LRESULT(0);
            }
            match press.hit {
                H_PREV => change_page(-1),
                H_NEXT => change_page(1),
                H_BTN if st.leave_group() => redraw_group(),
                H_BTN => {
                    hide(false);
                    open_in_finder();
                }
                H_NONE => hide(true), // clique no vazio do painel: fecha e volta para a janela de antes
                _ => {
                    let p = press.path;
                    if st.enter_group(&p) {
                        redraw_group();
                    } else {
                        hide(false);
                        open_file(&p);
                    }
                }
            }
            LRESULT(0)
        }
        WM_KEYDOWN => {
            let vk = VIRTUAL_KEY(w_.0 as u16);
            if st.press.is_some() {
                if vk == VK_ESCAPE { take_press(); }
                return LRESULT(0);
            }
            if (vk == VK_ESCAPE || vk == VK_BACK) && st.leave_group() {
                redraw_group();
                return LRESULT(0);
            }
            if vk == VK_ESCAPE {
                hide(true);
            }
            if !st.fan && total_pages() > 1 {
                if vk == VK_LEFT || vk == VK_PRIOR { change_page(-1); }
                if vk == VK_RIGHT || vk == VK_NEXT { change_page(1); }
            }
            if vk == VK_SPACE && st.hover >= 0 && !st.apps {
                // Quick Look do arquivo sob o mouse, como no Mac
                let p = path_at(st.hover);
                hide(false);
                quicklook::toggle(&p);
            }
            LRESULT(0)
        }
        WM_ACTIVATE => {
            if loword(w_.0) == WA_INACTIVE {
                // issue #314: logo depois de abrir, o clique no Dock às vezes ativava o Dock e a pilha fechava na hora.
                // Perdeu o foco para uma janela nossa sem clique novo: pega de volta em vez de fechar
                let st = s();
                let to = if l.0 != 0 { HWND(l.0 as *mut _) } else { GetForegroundWindow() };
                let clicou = GetAsyncKeyState(VK_LBUTTON.0 as i32) < 0 || GetAsyncKeyState(VK_RBUTTON.0 as i32) < 0;
                // o mesmo com o app que estava na frente antes do clique no Dock (clicar num app e logo na pasta
                // Downloads): o Windows devolvia o foco a ele e a pilha abria e fechava sozinha
                if st.open && !st.closing && !clicou && anim::now() - st.open_at < 700.0 {
                    log!("pilha: o foco foi para outra janela ({}) logo depois de abrir; pegando de volta", if to.0.is_null() { String::new() } else { shell::class_name(to) });
                    let _ = PostMessageW(h, WM_PL_REFOCO, WPARAM(0), LPARAM(0));
                    return LRESULT(0);
                }
                hide(false);
            }
            LRESULT(0)
        }
        WM_PL_REFOCO => {
            let st = s();
            if st.open && !st.closing {
                let _ = SetForegroundWindow(h);
                let _ = SetFocus(h);
            }
            LRESULT(0)
        }
        WM_CLOSE => {
            hide(true); // nunca destruir: a janela é reaproveitada
            LRESULT(0)
        }
        _ => DefWindowProcW(h, m, w_, l),
    }
}
unsafe extern "system" fn back_proc(h: HWND, m: u32, w_: WPARAM, l: LPARAM) -> LRESULT {
    if m == WM_MOUSEACTIVATE {
        return LRESULT(MA_NOACTIVATE as isize);
    }
    DefWindowProcW(h, m, w_, l)
}
fn ready() -> bool {
    let st = s();
    unsafe {
        if !st.wnd.0.is_null() && IsWindow(st.wnd).as_bool() {
            return true;
        }
        if !st.wnd.0.is_null() {
            // alguém destruiu: refaz
            if IsWindow(st.back).as_bool() {
                let _ = DestroyWindow(st.back);
            }
            st.open = false;
            st.closing = false;
        }
        let hi = shell::inst();
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(proc_), hInstance: hi, lpszClassName: w!("ShellPilha"), hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(), ..Default::default() });
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(back_proc), hInstance: hi, lpszClassName: w!("ShellPilhaFundo"), ..Default::default() });
        st.wnd = CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOREDIRECTIONBITMAP, w!("ShellPilha"), w!("Downloads"), WS_POPUP, 0, 0, 10, 10, None, None, hi, None).unwrap_or_default();
        st.back = CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_NOREDIRECTIONBITMAP, w!("ShellPilhaFundo"), w!(""), WS_POPUP, 0, 0, 10, 10, None, None, hi, None).unwrap_or_default();
        if st.wnd.0.is_null() || st.back.0.is_null() {
            log!("pilha: janela não criada ({:?})", GetLastError());
            return false;
        }
        st.glass = backdrop::attach(st.back);
        if !st.glass {
            let _ = DestroyWindow(st.back);
            st.back = CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, w!("ShellPilhaFundo"), w!(""), WS_POPUP, 0, 0, 10, 10, None, None, hi, None).unwrap_or_default();
        }
        let corner: u32 = 1;
        let none: u32 = 0xFFFF_FFFE;
        let _ = DwmSetWindowAttribute(st.back, DWMWINDOWATTRIBUTE(33), &corner as *const _ as *const _, 4);
        let _ = DwmSetWindowAttribute(st.back, DWMWINDOWATTRIBUTE(34), &none as *const _ as *const _, 4);
    }
    apps::ours().push(st.wnd);
    apps::ours().push(st.back);
    st.s.hwnd = st.wnd;
    true
}
/// Leopard, pilha Aplicativos: os atalhos dos apps do Menu Iniciar (do usuário e de todos), sem desinstaladores e
/// manuais, em ordem alfabética
fn list_apps(max: usize) -> Vec<String> {
    let mut v: Vec<(String, String)> = Vec::new(); // nome, caminho
    for id in [FOLDERID_Programs, FOLDERID_CommonPrograms] {
        let root = menubar::known_folder(&id);
        if root.is_empty() {
            continue;
        }
        let mut dirs = vec![root];
        let mut k = 0;
        while k < dirs.len() && k < 200 {
            let Ok(rd) = std::fs::read_dir(&dirs[k]) else {
                k += 1;
                continue;
            };
            for e in rd.flatten() {
                let n = e.file_name().to_string_lossy().to_string();
                if n.starts_with('.') {
                    continue;
                }
                let full = format!("{}\\{n}", dirs[k]);
                if e.file_type().map(|t| t.is_dir()).unwrap_or(false) {
                    if k == 0 {
                        dirs.push(full); // um nível de pastas
                    }
                    continue;
                }
                let Some(name) = n.strip_suffix(".lnk").or_else(|| n.strip_suffix(".LNK")) else { continue };
                let low = name.to_lowercase();
                if ["uninstall", "desinstal", "readme", "leia-me", "help", "ajuda", "manual", "website", "license"].iter().any(|w_| low.contains(w_)) {
                    continue;
                }
                if !v.iter().any(|x| x.0.eq_ignore_ascii_case(name)) {
                    v.push((name.to_string(), full));
                }
            }
            k += 1;
        }
    }
    v.sort_by_key(|a| a.0.to_lowercase());
    v.into_iter().take(max).map(|x| x.1).collect()
}
impl S {
    fn group_apps(&mut self, paths: &mut Vec<String>, groups: Vec<(String, Vec<String>)>, order: &[String], by_name: bool) {
        self.groups = launchpad::agrupar_apps(paths, groups, |p| p, |key, name| {
            self.catalog.insert(key.clone(), name);
            key
        });
        // O painel guarda nomes em apps_ordem, a grade clássica guarda os IDs.
        let rank: HashMap<_, _> = order.iter().enumerate().map(|(i, k)| (k.to_ascii_lowercase(), i)).collect();
        paths.sort_by_cached_key(|p| {
            let key = if by_name && !self.groups.contains_key(p) { &self.catalog[p] } else { p };
            (rank.get(&key.to_ascii_lowercase()).copied().unwrap_or(usize::MAX), self.catalog[p].to_lowercase())
        });
    }
}

fn list(max: usize) -> Vec<String> {
    let st = s();
    st.groups.clear();
    st.parent = None;
    if st.apps {
        let apps = launchpad::pilha_apps();
        if apps.is_empty() {
            return list_apps(max);
        }
        let mut paths: Vec<_> = apps.iter().map(|a| a.0.clone()).collect();
        st.catalog = apps.into_iter().collect();
        if agrupamento() {
            st.group_apps(&mut paths, launchpad::pastas_painel(), &launchpad::ordem_pilha(), launchpad::usa_spotlight());
        }
        paths.truncate(max);
        return paths;
    }
    if !s().folder.is_empty() {
        let p = s().folder.clone();
        return folder_files(&p, &order_for(&p), max, false);
    }
    downloads(max)
}
fn downloads(max: usize) -> Vec<String> {
    // modo foto: --ajuste=pilha_pasta_teste=<pasta> fotografa outra pasta (nomes longos, muitos arquivos)
    let teste = if shell::foto() { shell::setting("pilha_pasta_teste", "") } else { String::new() };
    let d = if teste.is_empty() { menubar::known_folder(&FOLDERID_Downloads) } else { teste };
    let order = shell::setting("pilha_ordem", "adicao");
    folder_files(&d, &order, max, true)
}
pub(crate) fn folder_files(d: &str, order: &str, max: usize, downloads: bool) -> Vec<String> {
    struct E {
        path: String,
        name: String,
        ext: String,
        made: std::time::SystemTime,
        modi: std::time::SystemTime,
    }
    let mut v: Vec<E> = Vec::new();
    if let Ok(rd) = std::fs::read_dir(&d) {
        use std::os::windows::fs::MetadataExt;
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            let Ok(md) = e.metadata() else { continue };
            if name.starts_with('.') || md.file_attributes() & 0x6 != 0 {
                continue; // escondidos e do sistema
            }
            let low = name.to_lowercase();
            if downloads && !md.is_dir() && PARCIAIS.iter().any(|x| low.ends_with(x)) {
                continue; // ainda baixando: entra quando terminar (a pilha relê a pasta)
            }
            let ext = if md.is_dir() { String::new() } else { name.rfind('.').map(|i| name[i..].to_lowercase()).unwrap_or_default() };
            let made = md.created().unwrap_or(std::time::UNIX_EPOCH);
            let modi = md.modified().unwrap_or(std::time::UNIX_EPOCH);
            v.push(E { path: e.path().to_string_lossy().into_owned(), name, ext, made, modi });
        }
    }
    match order {
        "nome" => v.sort_by_cached_key(|a| a.name.to_lowercase()),
        "modificacao" => v.sort_by(|a, b| b.modi.cmp(&a.modi)),
        "tipo" => v.sort_by(|a, b| a.ext.cmp(&b.ext).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))),
        _ => v.sort_by(|a, b| b.made.cmp(&a.made)), // adição / criação
    }
    v.into_iter().take(max).map(|e| e.path).collect()
}
/// onde abrir um menu que sai do ícone no Dock: embaixo, para cima dele; com o Dock do lado, ao lado, na altura do ícone
fn menu_pt(anchor: POINT, hpx: i32) -> POINT {
    if dock::posicao() == 0 {
        POINT { x: anchor.x - (60.0 * sc()).round() as i32, y: anchor.y - hpx }
    } else {
        POINT { x: anchor.x, y: anchor.y - hpx / 2 }
    }
}
/// Lista: um menu com os nomes (como o "Lista" do Mac)
fn show_list(anchor: POINT, files: Vec<String>) {
    let mut m: Vec<MItem> = files.iter().enumerate().map(|(k, f)| MItem::new(f.rsplit('\\').next().unwrap_or(""), 5000 + k as i32)).collect();
    if m.is_empty() {
        m.push(MItem::new(tr("Nenhum item"), 0).disabled(true));
    }
    m.push(MItem::sep());
    m.push(MItem::new(tr("Abrir no Finder"), 30));
    ctxmenu::plain_next();
    unsafe {
        let _ = SetForegroundWindow(s().wnd);
    }
    let pt_ = menu_pt(anchor, ((m.len() as f32 * 22.0 + 14.0) * sc()).round() as i32);
    let ids = if s().apps { 0..0 } else { 5000..5000 + files.len() as u32 };
    let (id, dragged) = ctxmenu::show_items_with_drag(s().wnd, pt_, &m, ids);
    if id == 30 {
        open_in_finder();
    } else if id >= 5000 && ((id - 5000) as usize) < files.len() {
        let path = &files[(id - 5000) as usize];
        if dragged { drag_file(path); } else { open_file(path); }
    }
}
const ORDENS: [&str; 5] = ["nome", "adicao", "modificacao", "criacao", "tipo"];
const VISTAS: [&str; 4] = ["leque", "grade", "lista", "auto"];
fn key(p: &str, name: &str) -> String {
    if p.is_empty() { return format!("pilha_{name}"); }
    let h = dock_pastas::chave(p).bytes().fold(0xcbf29ce484222325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100000001b3));
    format!("pilha_{name}_{h:016x}")
}
fn pref(p: &str, name: &str, fallback: &str) -> String {
    shell::setting(&key(p, name), fallback)
}
pub fn nova_pasta(p: &str) {
    if pref(p, "abrir", "").is_empty() {
        shell::set_setting(&key(p, "abrir"), "1");
    }
}
pub fn ativa(p: &str) -> bool {
    pref(p, "abrir", "0") == "1"
}
pub fn empilhada(p: &str) -> bool {
    pref(p, "exibir", if p.is_empty() { "pilha" } else { "pasta" }) == "pilha"
}
pub fn order_for(p: &str) -> String {
    pref(p, "ordem", if p.is_empty() { "adicao" } else { "nome" })
}
fn agrupamento() -> bool {
    shell::setting("pilha_agrupar_launchpad", "0") == "1"
}

pub(crate) fn menu_agrupamento() -> MItem {
    MItem::new(tr("Usar agrupamento do Launchpad"), 403).checked(agrupamento())
}

// A flexão depende do título da seção em alguns idiomas. Os demais usam o dicionário comum.
fn rotulo(texto: &str) -> String {
    idioma::lookup(&format!("Dock|{texto}")).map(str::to_owned).unwrap_or_else(|| tr(texto))
}

pub fn menu_pasta(p: &str, pode_editar: bool, personalizado: bool) -> Vec<MItem> {
    let mut menu = Vec::new();
    let mut opts = Vec::new();
    let downloads = p.is_empty();
    if !downloads && dock::programas(p) {
        // Aplicativos usa a grade do Launchpad, sem a ordenação dos arquivos.
        menu.push(MItem::new(tr("Pilha"), 402).checked(ativa(p)));
        menu.push(menu_agrupamento());
    } else {
        let ord = order_for(p);
        let ver = pref(p, "ver", "auto");
        let ex = empilhada(p);
        menu.push(MItem::header(tr("Ordenar por")));
        let nomes = ["Nome", "Data de Adição", "Data de Modificação", "Data de Criação", "Tipo"];
        for (i, nome) in nomes.iter().enumerate() {
            menu.push(MItem::new(rotulo(nome), 100 + i as i32).checked(ord == ORDENS[i]));
        }
        menu.push(MItem::sep());
        menu.push(MItem::header(rotulo("Exibir como")));
        menu.push(MItem::new(rotulo("Pasta"), 400).checked(!ex));
        menu.push(MItem::new(rotulo("Pilha"), 401).checked(ex));
        menu.push(MItem::sep());
        menu.push(MItem::header(tr("Ver conteúdo como")));
        for (i, nome) in ["Leque", "Grade", "Lista", "Automático"].iter().enumerate() {
            menu.push(MItem::new(rotulo(nome), 200 + i as i32).checked(ver == VISTAS[i]));
        }
        if !downloads {
            opts.push(MItem::new(tr_pick("Abrir sempre no Finder", "Always Open in Finder"), 402).checked(!ativa(p)));
        }
    }
    if pode_editar {
        opts.push(MItem::new(tr("Alterar Ícone…"), 3));
        if personalizado {
            opts.push(MItem::new(tr("Restaurar Ícone Original"), 4));
        }
    }
    if !downloads {
        if !opts.is_empty() {
            opts.push(MItem::sep());
        }
        opts.push(MItem::new(tr("Remover do Dock"), 2));
    }
    if !opts.is_empty() {
        menu.push(MItem::sep());
        menu.push(MItem::new(tr("Opções"), 0).sub(opts));
    }
    menu.push(MItem::sep());
    let abrir = if downloads {
        rotulo("Abrir “Downloads”")
    } else {
        let nome = dock::folder_name(p);
        match idioma::lookup("Dock|Abrir “%s”") {
            Some(fmt) => fmt.replace("%s", &nome),
            None => format!("{} “{}”", tr("Abrir"), nome),
        }
    };
    menu.push(MItem::new(abrir, 1));
    menu
}
pub fn opcao_pasta(p: &str, id: i32) -> bool {
    let (name, value) = match id {
        100..=104 => ("ordem", ORDENS[(id - 100) as usize]),
        200..=203 => ("ver", VISTAS[(id - 200) as usize]),
        400 | 401 => ("exibir", if id == 400 { "pasta" } else { "pilha" }),
        402 => ("abrir", if ativa(p) { "0" } else { "1" }),
        403 if p.is_empty() || dock::programas(p) => {
            let on = !agrupamento();
            shell::set_setting("pilha_agrupar_launchpad", if on { "1" } else { "0" });
            if on && !p.is_empty() && !ativa(p) {
                shell::set_setting(&key(p, "abrir"), "1");
            }
            return true;
        }
        _ => return false,
    };
    shell::set_setting(&key(p, name), value);
    if !p.is_empty() && (200..=203).contains(&id) && !ativa(p) {
        shell::set_setting(&key(p, "abrir"), "1");
    }
    true
}
/// os primeiros arquivos de Downloads na ordem escolhida (a pilha no Dock)
pub fn recentes(max: usize) -> Vec<String> {
    downloads(max)
}
pub fn show(anchor: POINT) {
    show_stack(anchor, false, "");
}
pub fn show_apps(anchor: POINT) {
    show_stack(anchor, true, "");
}
pub fn show_folder(anchor: POINT, path: &str) {
    show_stack(anchor, dock::programas(path), path);
}
pub fn is_open() -> bool {
    s().open && !s().closing
}
/// carrega os arquivos e manda as miniaturas numa thread (as que já vierem aparecem enquanto o painel abre)
fn load_files(files: &[String], px: i32, manter: bool) {
    let st = s();
    let gen = GEN.fetch_add(1, Ordering::Relaxed) + 1;
    let apps_icons = st.apps;
    let leo = liquid::leopard();
    let version = comum::abrircom::versao();
    let theme = (leo as u8, liquid::golden() as u8, liquid::on() as u8);
    let chave = move |p: &str| format!("{p}|{px}|{version:?}|{theme:?}|{}", apps_icons as u8);
    let mut falta: Vec<(usize, String, bool)> = Vec::new();
    let folder = if files.iter().any(|p| st.groups.contains_key(p)) {
        dock::pack_image("folder default").map(|mut img| {
            ui::downscale(&mut img, px.max(1) as u32);
            img
        })
    } else { None };
    {
        let mut v = FILES.lock().unwrap();
        // a pasta mudou com a pilha aberta: os ícones que já estavam desenhados continuam (sem piscar)
        // (só com ela aberta: outra abertura pode desenhar em outra superfície, vidro ou não)
        let mut velhos: Vec<File> = std::mem::take(&mut *v);
        if !manter {
            velhos.clear();
        }
        for (i, p) in files.iter().take(st.maxn).enumerate() {
            if let Some(members) = st.groups.get(p) {
                let preview = members.iter().filter_map(|id| launchpad::pilha_icone(id)).take(4)
                    .map(|img| File { img: Some(img), ..Default::default() }).collect();
                v.push(File { path: p.clone(), name: st.catalog[p].clone(), img: folder.as_ref().map(copia), dir: true, preview, ..Default::default() });
                continue;
            }
            if let Some(name) = st.catalog.get(p) {
                v.push(File { path: p.clone(), name: name.clone(), img: launchpad::pilha_icone(p), ..Default::default() });
                continue;
            }
            let mut name = p.rsplit('\\').next().unwrap_or("").to_string();
            if st.apps && name.to_lowercase().ends_with(".lnk") {
                name.truncate(name.len() - 4); // Aplicativos: sem o ".lnk"
            }
            let dir = std::path::Path::new(p).is_dir();
            let mut f = File { path: p.clone(), name, dir, ..Default::default() };
            match cache_get(&chave(p), p) {
                Some((img, app)) => {
                    f.app = app;
                    // o mesmo arquivo, sem mudança: reaproveita o bitmap pronto; senão a imagem guardada
                    match velhos.iter().position(|o| o.path == *p && o.app == f.app && o.bmp.is_some()) {
                        Some(j) => f.bmp = velhos.swap_remove(j).bmp,
                        None => f.img = Some(img),
                    }
                }
                None => falta.push((i, p.clone(), dir)),
            }
            v.push(f);
        }
        COUNT.store(v.len(), Ordering::Relaxed);
    }
    if falta.is_empty() {
        return;
    }
    let job = move || {
        for (i, p, dir) in falta.iter() {
            let (i, p) = (*i, p);
            let mut img = if *dir { dock::pack_image(dock::folder_icon(p)) } else { None };
            if img.is_none() && apps_icons {
                // Aplicativos: o ícone do tema quando o pacote conhece o app
                let nm = p.rsplit('\\').next().unwrap_or("");
                let nm = &nm[..nm.len().saturating_sub(4)];
                let png = apps::pack_icon_by_name(nm, "");
                if !png.is_empty() {
                    img = ui::load_png(&png);
                }
            }
            let mut app = String::new();
            if img.is_none() {
                if let Some((icon, name)) = ui::file_image_info(p, px) {
                    app = name;
                    img = Some(icon);
                }
            }
            if !apps_icons && leo && !*dir && app.is_empty() {
                let nm = comum::leopard::doc_icon(p);
                if !nm.is_empty() {
                    img = ui::load_png(&ui::pack_icon(nm)).or(img);
                }
            }
            if let Some(icon) = img.as_mut().filter(|_| *dir) {
                ui::downscale(icon, px.max(1) as u32);
            }
            let Some(img) = img else { continue };
            cache_put(chave(p), p, &img, &app);
            {
                let mut v = FILES.lock().unwrap();
                if gen != GEN.load(Ordering::Relaxed) || i >= v.len() || v[i].path != *p {
                    break;
                }
                v[i].app = app;
                v[i].img = Some(img);
                v[i].bmp = None;
            }
            if !s().foto {
                unsafe {
                    let _ = PostMessageW(s().wnd, WM_PL_ICON, WPARAM(gen as usize), LPARAM(0));
                }
            }
        }
    };
    if st.foto {
        job(); // modo foto: as miniaturas antes da foto
    } else {
        std::thread::spawn(move || {
            unsafe {
                let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            }
            job();
            unsafe { CoUninitialize() };
        });
    }
}
fn show_stack(anchor: POINT, apps_: bool, folder: &str) {
    let st = s();
    log!("pilha: abrir {} (aberta={} fechando={})", if apps_ { "Aplicativos" } else if folder.is_empty() { "Downloads" } else { folder }, st.open as i32, st.closing as i32);
    let agora = anim::now();
    if st.open && !st.closing {
        let same = st.apps == apps_ && st.folder == folder;
        if same && agora - st.open_at < 350.0 {
            // o segundo clique de um duplo clique no ícone: antes fechava o leque logo depois de abrir
            log!("pilha: clique duplo no ícone; continua aberta");
            return;
        }
        hide(true);
        if same {
            return;
        }
        hide_now();
    }
    if st.closing && st.apps == apps_ && st.folder == folder && agora - st.close_at < 500.0 {
        // o clique no ícone já fechou a pilha ao apertar (a janela perdeu o foco): soltar não pode abrir de novo,
        // senão ela some e volta (o log mostrava "aberta=1 fechando=1" e a pilha reaparecendo)
        if st.close_at - st.open_at < 350.0 {
            // ...a menos que seja o segundo clique de um duplo clique: aí ela fica aberta
            log!("pilha: clique duplo fechou a pilha ao perder o foco; abrindo de volta");
            st.closing = false;
            pega_foco();
            ui::frame_clock(st.wnd, WM_PL_FRAME, true);
        } else {
            log!("pilha: o clique no ícone fechou a pilha; não abre de novo");
        }
        return;
    }
    if st.closing {
        hide_now();
    }
    if !ready() {
        return;
    }
    st.apps = apps_;
    st.leitura = None;
    st.lista_aguardando = None;
    st.folder = folder.to_owned();
    st.catalog.clear();
    st.pages.clear();
    st.page = 0;
    st.wheel = 0;
    let work = area(anchor);
    let height = (work.bottom - work.top) as f32 / sc() - HEAD - FOOT - ARROW - 16.0;
    let rows = ((height / CELL_H) as usize).clamp(1, if apps_ { 7 } else { 3 });
    st.maxn = COLS * rows;
    let ver = if apps_ { "grade".into() } else if folder.is_empty() { shell::setting("pilha_ver", "auto") }
        else { pref(folder, "ver", "auto") };
    if ver == "lista" {
        if folder.is_empty() {
            show_list(anchor, list(14));
        } else {
            st.lista_aguardando = Some((anchor, unsafe { GetForegroundWindow() }));
            ler_em_fundo(14);
        }
        return;
    }
    st.fan = ver != "grade" && dock::posicao() == 0; // Automático: o Leque; Dock do lado: a Grade (no Mac também)
    st.pedidos = if st.fan { fan_cabe(anchor) } else { st.maxn };
    let max = if st.fan { st.pedidos } else { usize::MAX };
    let files = if apps_ || folder.is_empty() {
        page_files(list(max))
    } else {
        ler_em_fundo(max);
        Vec::new()
    };
    unsafe {
        // quem estava na frente (não o Shell): volta para ela ao fechar sem abrir nada
        let fg = GetForegroundWindow();
        let mut pid = 0u32;
        if !fg.0.is_null() {
            GetWindowThreadProcessId(fg, Some(&mut pid));
        }
        st.prev_fg = if !fg.0.is_null() && pid != GetCurrentProcessId() { fg } else { HWND::default() };
    }
    let k = sc();
    load_files(&files, (ICON * k).round() as i32, false);
    st.sig = if apps_ { Vec::new() } else { assinaturas(&files) };
    st.anchor = anchor;
    place(anchor);
    let (wpx, hpx) = (((if st.fan { fan_w() } else { pw() }) * k).round() as i32, ((if st.fan { fan_h() } else { ph() }) * k).round() as i32);
    st.open = true;
    st.hover = H_NONE;
    st.open_at = anim::now();
    if st.glass {
        backdrop::fade(st.back, 0.0, 0.96, grow_x(wpx, k), grow_y(hpx)); // a última abertura deixou em 100%: piscava
    }
    ui::gpu_motion(&st.s, if st.fan { 1.0 } else { 0.96 }, grow_x(wpx, k), grow_y(hpx), if st.fan { 1.0 } else { 0.0 });
    paint(); // vidro e conteúdo prontos (e invisíveis: a mola começa em 0) antes de mostrar
    unsafe {
        let _ = ShowWindow(st.back, if st.fan { SW_HIDE } else { SW_SHOWNOACTIVATE });
        let _ = ShowWindow(st.wnd, SW_SHOW);
    }
    pega_foco();
    unsafe {
        FRENTE_AO_ABRIR.store(GetForegroundWindow().0 as isize, Ordering::Relaxed);
        BOTAO_ANTES.store(GetAsyncKeyState(VK_LBUTTON.0 as i32) < 0 || GetAsyncKeyState(VK_RBUTTON.0 as i32) < 0, Ordering::Relaxed);
        let _ = SetTimer(st.wnd, TIMER_FORA, 50, None);
    }
    ui::frame_clock(st.wnd, WM_PL_FRAME, true);
    if !st.apps {
        unsafe {
            let _ = SetTimer(st.wnd, TIMER_PASTA, 1000, None);
        }
    }
}
/// a pilha deve fechar? Um clique novo fora dela e fora do Dock (o clique no ícone do Dock já abre e fecha), ou outra
/// janela que não é nossa veio para a frente depois de abrir. Os primeiros 300 ms não contam (o próprio clique de abrir)
fn fora_fecha() -> bool {
    let st = s();
    if !st.open || st.closing || st.press.is_some() || anim::now() - st.open_at < 300.0 {
        return false;
    }
    unsafe {
        let botao = GetAsyncKeyState(VK_LBUTTON.0 as i32) < 0 || GetAsyncKeyState(VK_RBUTTON.0 as i32) < 0;
        let novo = botao && !BOTAO_ANTES.swap(botao, Ordering::Relaxed);
        if !botao {
            BOTAO_ANTES.store(false, Ordering::Relaxed);
        }
        let nossa = |w: HWND| {
            if w.0.is_null() {
                return true;
            }
            let r = GetAncestor(w, GA_ROOT);
            let r = if r.0.is_null() { w } else { r };
            let c = shell::class_name(r);
            r == st.wnd || r == st.back || c == "ShellDock" || c == "ShellDockFundo" || c == "#32768"
        };
        if novo {
            let mut p = POINT::default();
            let _ = GetCursorPos(&mut p);
            if !nossa(WindowFromPoint(p)) {
                return true;
            }
        }
        let fg = GetForegroundWindow();
        !fg.0.is_null() && fg.0 as isize != FRENTE_AO_ABRIR.load(Ordering::Relaxed) && !nossa(fg)
    }
}
fn pega_foco() {
    let st = s();
    unsafe {
        let fg = GetForegroundWindow();
        let ft = if fg.0.is_null() { 0 } else { GetWindowThreadProcessId(fg, None) };
        let me = GetCurrentThreadId();
        let att = ft != 0 && ft != me && AttachThreadInput(me, ft, true).as_bool();
        let _ = SetForegroundWindow(st.wnd);
        let _ = SetFocus(st.wnd);
        if att {
            let _ = AttachThreadInput(me, ft, false);
        }
    }
}
fn assinaturas(files: &[String]) -> Vec<(String, u64, std::time::SystemTime)> {
    files.iter().map(|p| {
        let (l, m) = assinatura(p);
        (p.clone(), l, m)
    }).collect()
}
/// a área de trabalho do monitor do ícone (no modo foto, a tela da foto)
fn area(anchor: POINT) -> RECT {
    if s().foto {
        return RECT { left: 0, top: 0, right: if s().foto_w > 0 { s().foto_w } else { i32::MAX / 4 }, bottom: anchor.y };
    }
    let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
    unsafe {
        let _ = GetMonitorInfoW(MonitorFromPoint(anchor, MONITOR_DEFAULTTOPRIMARY), &mut mi);
    }
    mi.rcWork
}
/// quantos arquivos o Leque mostra sem passar do alto da tela (o de cima é o "Abrir no Finder")
fn fan_cabe(anchor: POINT) -> usize {
    if s().foto {
        return FAN_MAX;
    }
    let k = sc();
    let alto = (anchor.y - area(anchor).top) as f32 / k - FAN_BOTTOM - 24.0 - 6.0;
    ((alto / FAN_ITEM).floor() as i64 - 1).clamp(1, FAN_MAX as i64) as usize
}
/// a pasta mudou com a pilha aberta (download terminou, arquivo apagado ou trocado): relê e redesenha sem animar
/// de novo; os ícones que não mudaram continuam
// Cada abertura tem seu próprio receptor. A resposta de uma pasta lenta
// nunca substitui o conteúdo da pasta para a qual a pessoa já mudou.
fn ler_em_fundo(max: usize) {
    let st = s();
    if st.leitura.is_some() { return; }
    let (tx, rx) = std::sync::mpsc::channel();
    let p = st.folder.clone();
    let order = order_for(&p);
    let wnd = st.wnd.0 as isize;
    st.leitura = Some(rx);
    std::thread::spawn(move || {
        if tx.send(folder_files(&p, &order, max, false)).is_ok() {
            unsafe { let _ = PostMessageW(HWND(wnd as *mut _), WM_PL_PASTA, WPARAM(0), LPARAM(0)); }
        }
    });
}
fn rele_pasta() {
    let st = s();
    if !st.open || st.closing || st.apps || st.press.is_some() {
        return;
    }
    let max = if st.fan { st.pedidos } else { usize::MAX };
    if st.folder.is_empty() {
        atualiza_pasta(list(max));
    } else {
        ler_em_fundo(max);
    }
}
fn atualiza_pasta(files: Vec<String>) {
    let st = s();
    if st.press.is_some() { return; }
    let pages = total_pages();
    let files = page_files(files);
    let sig = assinaturas(&files);
    if sig == st.sig && pages == total_pages() {
        return;
    }
    log!("pilha: a pasta mudou com a pilha aberta ({} -> {} itens); relendo", st.sig.len(), sig.len());
    st.sig = sig;
    let k = sc();
    load_files(&files, (ICON * k).round() as i32, true);
    st.hover = H_NONE;
    place(st.anchor);
    paint();
}
/// põe o painel no lugar (px de tela; no modo foto, a posição da foto)
fn place(anchor: POINT) {
    let st = s();
    let k = sc();
    let work = area(anchor);
    if st.fan {
        // o arco vai para a direita; perto da borda da tela ele fecha para o de cima caber inteiro
        let n = n_files() as f32;
        let cabe = (work.right - anchor.x) as f32 / k - FAN_ICON / 2.0 - 6.0;
        st.curve = if n < 1.0 { 0.9 } else { (cabe / (n * n)).clamp(0.0, 0.9) };
    }
    let (wpx, hpx) = (((if st.fan { fan_w() } else { pw() }) * k).round() as i32, ((if st.fan { fan_h() } else { ph() }) * k).round() as i32);
    st.side = 0;
    let (x, y);
    if st.fan {
        // o arco sai do ícone: o ícone fica embaixo, a FAN_LEFT da borda esquerda da janela
        x = anchor.x - (FAN_LEFT * k).round() as i32;
        y = anchor.y - hpx;
        st.arrow_x = FAN_LEFT;
    } else if !st.foto && dock::posicao() != 0 {
        // Dock à esquerda ou à direita: a Grade abre ao lado do ícone, na altura dele (sem a setinha de baixo)
        let pos = dock::posicao();
        x = if pos == 1 { anchor.x + (4.0 * k).round() as i32 } else { anchor.x - wpx - (4.0 * k).round() as i32 };
        y = (anchor.y - hpx / 2).clamp(work.top + 8, (work.top + 8).max(work.bottom - hpx - 8));
        st.arrow_x = 0.0;
        st.side = pos;
    } else {
        let right = work.right; // no modo foto, a borda da tela da foto
        x = (anchor.x - wpx / 2).clamp(work.left + 8, (work.left + 8).max(right - wpx - 8));
        y = anchor.y - hpx - (2.0 * k).round() as i32;
        st.arrow_x = (anchor.x - x) as f32 / k;
    }
    if st.foto {
        st.s.foto_pos = (x as f32, y as f32);
        return;
    }
    unsafe {
        let _ = SetWindowPos(st.wnd, HWND_TOPMOST, x, y, wpx, hpx, SWP_NOACTIVATE);
        let _ = SetWindowPos(st.back, st.wnd, x, y, wpx, hpx, SWP_NOACTIVATE);
    }
}
/// modo foto: a pilha aberta sobre o ícone de Downloads (`modo`: "grade", "apps" ou o Leque); lê a pasta, nada muda
pub fn foto(tela_w: f32, tela_h: f32, modo: &str) {
    let st = s();
    st.foto = true;
    st.apps = modo == "apps";
    st.folder = shell::setting("pilha_pasta_fixa", "");
    st.pages.clear();
    st.catalog.clear();
    st.page = 0;
    st.maxn = if st.apps { 42 } else { 18 };
    st.fan = modo != "grade" && !st.apps;
    let k = ui::foto_scale();
    st.foto_w = (tela_w * k) as i32;
    // o ícone de Downloads fica perto da ponta direita do Dock, antes da Lixeira
    let anchor = POINT { x: (tela_w * 0.86 * k) as i32, y: ((tela_h - 78.0) * k) as i32 };
    st.pedidos = if st.fan { FAN_MAX } else { st.maxn };
    let mut files = page_files(list(if st.fan { st.pedidos } else { usize::MAX }));
    let group = shell::setting("pilha_grupo_foto", "");
    if !group.is_empty() && st.enter_group(&launchpad::chave_pasta(&group)) {
        files = visible_page(&st.pages, st.page, st.maxn);
    }
    st.hover = shell::setting("pilha_hover_foto", "").parse().unwrap_or(H_NONE);
    load_files(&files, (ICON * k).round() as i32, false);
    // --ajuste=pilha_foto_x=0.97: o ícone perto da borda direita da tela (o arco fecha para caber)
    let fx = shell::setting("pilha_foto_x", "").parse::<f32>().ok();
    let anchor = match fx {
        Some(f) => POINT { x: (tela_w * f * k) as i32, y: anchor.y },
        None => anchor,
    };
    st.anchor = anchor;
    place(anchor);
    st.open = true;
    paint();
}
