//! WacOS Dock Settings — a lightweight standalone settings window for the Dock.
//! Drawn with Direct2D in the same visual style as System Settings (Sequoia / Liquid Glass).

#![windows_subsystem = "windows"]

use std::ffi::c_void;
use std::path::PathBuf;
use std::mem::size_of;

use comum::windows::core::*;
use comum::windows::Win32::Foundation::*;
use comum::windows::Win32::Graphics::DirectWrite::*;
use comum::windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWINDOWATTRIBUTE};
use comum::windows::Win32::Graphics::Gdi::*;
use comum::windows::Win32::Graphics::Imaging::*;
use comum::windows::Win32::System::Com::*;
use comum::windows::Win32::System::LibraryLoader::GetModuleHandleW;
use comum::windows::Win32::UI::Controls::WM_MOUSELEAVE;
use comum::windows::Win32::UI::HiDpi::{GetDpiForSystem, GetDpiForWindow};
use comum::windows::Win32::UI::Input::KeyboardAndMouse::*;
use comum::windows::Win32::UI::Shell::SHCreateMemStream;
use comum::windows::Win32::UI::WindowsAndMessaging::*;
use comum::*;

const ICON_PNG: &[u8] = include_bytes!("../assets/dock-settings.png");

const CLASS: PCWSTR = w!("WacOSDockSettings");
const WIN_W: f32 = 560.0;
const HEADER_H: f32 = 54.0;
const X_PAD: f32 = 20.0;
const ROW_H: f32 = 32.0;
const SLIDER_H: f32 = 46.0;
const SECTION_H: f32 = 18.0;
const SECTION_GAP: f32 = 4.0;
const GROUP_GAP: f32 = 12.0;

const KEY_SIZE: &str = "tamanho";
const KEY_MAG: &str = "ampliacao";
const KEY_MAG_SIZE: &str = "ampliacao_tamanho";
const KEY_POS: &str = "dock_posicao";
const KEY_HIDE: &str = "ocultar";
const KEY_HIDE_BAR: &str = "dock_barra_oculto";
const KEY_MIN_ICON: &str = "dock_minimizar_no_icone";
const KEY_INDICATORS: &str = "indicadores";
const KEY_DOWNLOADS: &str = "dock_downloads";
const KEY_MESA: &str = "dock_mostrar_mesa";
const KEY_FINDER: &str = "dock_finder";
const KEY_LOCK: &str = "dock_travar_icones";
const KEY_CLICK_HIDE: &str = "dock_clique_oculta";
const KEY_MIDDLE_CLOSE: &str = "dock_meio_fecha";
const KEY_PREVIEW: &str = "dock_previa";
const KEY_ISLAND: &str = "ilha_ativa";
const KEY_THEME: &str = "tema";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Act {
    Size,
    MagOn,
    MagSize,
    Position,
    Hide,
    HideBar,
    MinIcon,
    Indicators,
    Downloads,
    Mesa,
    Finder,
    Lock,
    ClickHide,
    MiddleClose,
    Preview,
    Island,
    Theme,
}

#[derive(Clone, Copy)]
struct Hit {
    r: RectF,
    act: Act,
}

struct State {
    size: f32,
    mag_on: bool,
    mag_size: f32,
    pos: usize,
    hide: usize,
    hide_bar: bool,
    min_icon: bool,
    indicators: bool,
    downloads: bool,
    mesa: bool,
    finder: bool,
    lock: bool,
    click_hide: bool,
    middle_close: bool,
    preview: bool,
    island: bool,
    theme: usize,
    hover: Option<Act>,
    drag: Option<Act>,
    scroll: f32,
    content_h: f32,
    hits: Vec<Hit>,
    size_track: RectF,
    mag_track: RectF,
    scroll_hover: bool,
    scroll_drag: Option<f32>,
    dark: bool,
}

static ST: Global<Option<State>> = Global::new(None);

fn st() -> &'static mut State {
    ST.get().as_mut().expect("Dock Settings state")
}

#[derive(Clone, Copy)]
struct Pal {
    content: Cor,
    card: Cor,
    card_border: Cor,
    line: Cor,
    text: Cor,
    text2: Cor,
    text3: Cor,
    control: Cor,
    switch_off: Cor,
    knob: Cor,
    hover: Cor,
    accent: Cor,
    dark: bool,
    glass: bool,
}

struct Fonts {
    title: IDWriteTextFormat,
    section: IDWriteTextFormat,
    body: IDWriteTextFormat,
    trailing: IDWriteTextFormat,
    small: IDWriteTextFormat,
}

impl Fonts {
    fn new() -> Self {
        Self {
            title: app2d::fmt_w(21.0, DWRITE_FONT_WEIGHT_SEMI_BOLD),
            section: app2d::fmt_w(12.5, DWRITE_FONT_WEIGHT_SEMI_BOLD),
            body: app2d::fmt(13.0),
            trailing: app2d::fmt_wa(13.0, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_TRAILING),
            small: app2d::fmt(11.5),
        }
    }
}

fn path() -> PathBuf {
    comum::ajustes::caminho_padrao().unwrap_or_else(|| PathBuf::from("ajustes.txt"))
}

fn read_setting(map: &std::collections::BTreeMap<String, String>, key: &str, default: &str) -> String {
    map.get(key).cloned().unwrap_or_else(|| default.to_string())
}

fn write(key: &str, value: &str) {
    let _ = comum::ajustes::atualizar(&path(), |m| {
        m.insert(key.to_string(), value.to_string());
    });
    if let Some(h) = comum::find_window("ShellMensagens") {
        unsafe {
            let _ = PostMessageW(h, comum::reg_msg("ShellAjustesMudaram"), WPARAM(0), LPARAM(0));
        }
    }
}

fn load_state() -> State {
    let m = comum::ajustes::ler(&path()).unwrap_or_default();
    let size = read_setting(&m, KEY_SIZE, "48").parse::<f32>().unwrap_or(48.0).clamp(16.0, 128.0).round();
    let mag_size = read_setting(&m, KEY_MAG_SIZE, "128").parse::<f32>().unwrap_or(128.0).clamp(16.0, 256.0).round();
    let pos = match read_setting(&m, KEY_POS, "baixo").as_str() {
        "esquerda" => 0,
        "direita" => 2,
        _ => 1,
    };
    let hide = match read_setting(&m, KEY_HIDE, "0").as_str() {
        "1" => 1,
        "inteligente" => 2,
        "desligado" => 3,
        _ => 0,
    };
    let theme = match read_setting(&m, KEY_THEME, "auto").as_str() {
        "claro" => 1,
        "escuro" => 2,
        _ => 0,
    };
    State {
        size,
        mag_on: read_setting(&m, KEY_MAG, "0") == "1",
        mag_size,
        pos,
        hide,
        hide_bar: read_setting(&m, KEY_HIDE_BAR, "1") == "1",
        min_icon: read_setting(&m, KEY_MIN_ICON, "0") == "1",
        indicators: read_setting(&m, KEY_INDICATORS, "1") == "1",
        downloads: read_setting(&m, KEY_DOWNLOADS, "1") == "1",
        mesa: read_setting(&m, KEY_MESA, "0") == "1",
        finder: read_setting(&m, KEY_FINDER, "1") == "1",
        lock: read_setting(&m, KEY_LOCK, "0") == "1",
        click_hide: read_setting(&m, KEY_CLICK_HIDE, "1") == "1",
        middle_close: read_setting(&m, KEY_MIDDLE_CLOSE, "0") == "1",
        preview: read_setting(&m, KEY_PREVIEW, "0") == "1",
        island: read_setting(&m, KEY_ISLAND, "1") == "1",
        theme,
        hover: None,
        drag: None,
        scroll: 0.0,
        content_h: 0.0,
        hits: Vec::new(),
        size_track: rf(0.0, 0.0, 0.0, 0.0),
        mag_track: rf(0.0, 0.0, 0.0, 0.0),
        scroll_hover: false,
        scroll_drag: None,
        dark: app2d::dark(),
    }
}

fn client_dip(h: HWND) -> (f32, f32) {
    let mut r = RECT::default();
    unsafe {
        let _ = GetClientRect(h, &mut r);
    }
    let s = app2d::sc().max(0.01);
    (r.right as f32 / s, r.bottom as f32 / s)
}

fn with_alpha(c: Cor, a: f32) -> Cor {
    Cor { a: c.a * a, ..c }
}

fn lighten(c: Cor, d: f32) -> Cor {
    col((c.r + d).min(1.0), (c.g + d).min(1.0), (c.b + d).min(1.0), c.a)
}

fn darken(c: Cor, d: f32) -> Cor {
    col((c.r - d).max(0.0), (c.g - d).max(0.0), (c.b - d).max(0.0), c.a)
}

fn palette() -> Pal {
    let dark = app2d::dark();
    let glass = tema::vidro();
    let accent = comum::ajustes::destaque_rgb()
        .map(|(r, g, b)| col(r, g, b, 1.0))
        .unwrap_or_else(|| if dark { rgb(10, 132, 255, 1.0) } else { rgb(0, 122, 255, 1.0) });
    if dark {
        let base = col(0.122, 0.125, 0.137, 1.0);
        let content = if glass { app2d::tinted(base) } else { base };
        Pal {
            content,
            card: col(1.0, 1.0, 1.0, 0.045),
            card_border: col(1.0, 1.0, 1.0, 0.075),
            line: col(1.0, 1.0, 1.0, 0.08),
            text: col(1.0, 1.0, 1.0, 0.90),
            text2: col(1.0, 1.0, 1.0, 0.55),
            text3: col(1.0, 1.0, 1.0, 0.30),
            control: col(1.0, 1.0, 1.0, 0.16),
            switch_off: col(1.0, 1.0, 1.0, 0.16),
            knob: col(0.86, 0.86, 0.88, 1.0),
            hover: col(1.0, 1.0, 1.0, 0.08),
            accent,
            dark,
            glass,
        }
    } else {
        let base = if glass { rgb(242, 242, 245, 1.0) } else { rgb(237, 237, 236, 1.0) };
        let content = if glass { app2d::tinted(base) } else { base };
        Pal {
            content,
            card: if glass { col(1.0, 1.0, 1.0, 0.62) } else { col(0.0, 0.0, 0.0, 0.022) },
            card_border: if glass { col(1.0, 1.0, 1.0, 0.85) } else { col(0.0, 0.0, 0.0, 0.045) },
            line: if glass { col(0.0, 0.0, 0.0, 0.07) } else { col(0.0, 0.0, 0.0, 0.05) },
            text: col(0.0, 0.0, 0.0, 0.85),
            text2: col(0.0, 0.0, 0.0, 0.50),
            text3: col(0.0, 0.0, 0.0, 0.26),
            control: col(0.0, 0.0, 0.0, 0.10),
            switch_off: col(0.0, 0.0, 0.0, 0.09),
            knob: col(1.0, 1.0, 1.0, 1.0),
            hover: col(0.0, 0.0, 0.0, 0.06),
            accent,
            dark,
            glass,
        }
    }
}

fn opt_left() -> String { tr_pick("Esquerda", "Left") }
fn opt_bottom() -> String { tr_pick("Embaixo", "Bottom") }
fn opt_right() -> String { tr_pick("Direita", "Right") }

fn pos_options() -> Vec<String> {
    vec![opt_left(), opt_bottom(), opt_right()]
}

fn hide_options() -> Vec<String> {
    vec![
        tr_pick("Nunca", "Never"),
        tr_pick("Automaticamente", "Automatically"),
        tr_pick("Quando uma janela encostar nele", "When a window touches it"),
        tr_pick("Desligado", "Off"),
    ]
}

fn theme_options() -> Vec<String> {
    vec![
        tr_pick("Automático", "Automatic"),
        tr_pick("Claro", "Light"),
        tr_pick("Escuro", "Dark"),
    ]
}

unsafe fn draw_header(sw: f32, f: &Fonts, p: &Pal) {
    let tile = rf(X_PAD, 12.0, X_PAD + 30.0, 42.0);
    let mut painted = false;
    if let Some(lb) = linear(app2d::rt(), &[(0.0, lighten(p.accent, 0.18)), (1.0, darken(p.accent, 0.12))], pt(tile.left, tile.top), pt(tile.right, tile.bottom)) {
        app2d::rt().FillRoundedRectangle(&rr(tile, 7.0, 7.0), &lb);
        painted = true;
    }
    if !painted {
        app2d::fill(tile, p.accent, 7.0);
    }
    // a small Dock bar inside the icon
    app2d::fill(rf(tile.left + 5.0, tile.top + 14.0, tile.right - 5.0, tile.bottom - 6.0), col(1.0, 1.0, 1.0, 0.92), 3.0);
    for i in 0..3 {
        let cx = tile.left + 9.5 + i as f32 * 5.5;
        app2d::circle(pt(cx, tile.top + 19.0), 1.55, darken(p.accent, 0.10), true, 0.0);
    }
    let title = tr_pick("Ajustes do Dock", "Dock Settings");
    app2d::text(&title, &f.title, rf(X_PAD + 40.0, 8.0, sw - X_PAD, 46.0), p.text);
}

unsafe fn draw_card(r: RectF, radius: f32, p: &Pal) {
    let shadow = if p.dark { col(0.0, 0.0, 0.0, 0.14) } else { col(0.0, 0.0, 0.0, 0.035) };
    app2d::fill(rf(r.left, r.top + 1.0, r.right, r.bottom + 1.5), shadow, radius);
    app2d::fill(r, p.card, radius);
    app2d::stroke_rect(inflate(r, -0.5), p.card_border, (radius - 0.5).max(0.0), 1.0);
}

unsafe fn draw_switch(r: RectF, on: bool, enabled: bool, hov: bool, p: &Pal) {
    let a = if enabled { 1.0 } else { 0.4 };
    let rad = (r.bottom - r.top) / 2.0;
    let track = if on {
        Cor { a: a, ..p.accent }
    } else {
        Cor { a: p.switch_off.a * a, ..p.switch_off }
    };
    app2d::fill(r, track, rad);
    if !p.dark && !on {
        app2d::stroke_rect(inflate(r, -0.5), col(0.0, 0.0, 0.0, 0.06 * a), (rad - 0.5).max(0.0), 0.6);
    }
    let d = (r.bottom - r.top) - 4.0;
    let kx = if on { r.right - 2.0 - d } else { r.left + 2.0 };
    let cy = (r.top + r.bottom) / 2.0;
    let kc = if hov && enabled { lighten(p.knob, 0.02) } else { p.knob };
    app2d::circle(pt(kx + d / 2.0, cy + 0.9), d / 2.0 + 0.6, col(0.0, 0.0, 0.0, 0.18 * a), true, 0.0);
    app2d::circle(pt(kx + d / 2.0, cy), d / 2.0, Cor { a: kc.a * a, ..kc }, true, 0.0);
}

unsafe fn draw_toggle_row(hits: &mut Vec<Hit>, rect: RectF, label: &str, on: bool, enabled: bool, act: Act, hov: Option<Act>, f: &Fonts, p: &Pal) {
    let color = if enabled { p.text } else { p.text3 };
    app2d::text(label, &f.body, rf(rect.left + 12.0, rect.top, rect.right - 68.0, rect.bottom), color);
    let sw = rf(rect.right - 12.0 - 38.0, rect.top + (ROW_H - 22.0) / 2.0, rect.right - 12.0, rect.top + (ROW_H + 22.0) / 2.0);
    draw_switch(sw, on, enabled, hov == Some(act), p);
    hits.push(Hit { r: rect, act });
}

unsafe fn draw_slider_row(hits: &mut Vec<Hit>, rect: RectF, label: &str, value: &str, frac: f32, enabled: bool, act: Act, f: &Fonts, p: &Pal) -> RectF {
    let color = if enabled { p.text } else { p.text3 };
    let value_color = if enabled { p.text2 } else { p.text3 };
    app2d::text(label, &f.body, rf(rect.left + 12.0, rect.top + 3.0, rect.right - 100.0, rect.top + 23.0), color);
    app2d::text(value, &f.trailing, rf(rect.right - 100.0, rect.top + 3.0, rect.right - 12.0, rect.top + 23.0), value_color);
    let track = rf(rect.left + 12.0, rect.top + 31.0, rect.right - 12.0, rect.top + 35.0);
    let rad = 2.0;
    app2d::fill(track, if enabled { p.control } else { with_alpha(p.control, 0.5) }, rad);
    let frac = frac.clamp(0.0, 1.0);
    let kx = track.left + frac * (track.right - track.left);
    let fill_color = if enabled { p.accent } else { with_alpha(p.text3, 0.8) };
    if frac > 0.001 {
        app2d::fill(rf(track.left, track.top, kx, track.bottom), fill_color, rad);
    }
    let cy = (track.top + track.bottom) / 2.0;
    let a = if enabled { 1.0 } else { 0.45 };
    app2d::circle(pt(kx, cy + 0.8), 8.8, col(0.0, 0.0, 0.0, if p.dark { 0.4 } else { 0.18 } * a), true, 0.0);
    app2d::circle(pt(kx, cy), 8.0, Cor { a: p.knob.a * a, ..p.knob }, true, 0.0);
    if enabled {
        hits.push(Hit { r: rect, act });
    }
    track
}

unsafe fn draw_popup_row(hits: &mut Vec<Hit>, rect: RectF, label: &str, value: &str, act: Act, hov: Option<Act>, f: &Fonts, p: &Pal) {
    app2d::text(label, &f.body, rf(rect.left + 12.0, rect.top, rect.right - 140.0, rect.bottom), p.text);
    let cy = (rect.top + rect.bottom) / 2.0;
    let cx = rect.right - 17.0;
    let vw = app2d::text_w(&f.body, value).min(230.0);
    let hovered = hov == Some(act);
    if hovered {
        app2d::circle(pt(cx, cy), 10.0, p.hover, true, 0.0);
    }
    app2d::text(value, &f.trailing, rf(rect.right - 34.0 - vw - 4.0, rect.top, rect.right - 34.0, rect.bottom), p.text);
    let ch = if hovered { p.text } else { p.text2 };
    app2d::strokes(
        &[
            (pt(cx - 3.1, cy - 2.0), pt(cx, cy - 4.9)),
            (pt(cx, cy - 4.9), pt(cx + 3.1, cy - 2.0)),
            (pt(cx - 3.1, cy + 2.0), pt(cx, cy + 4.9)),
            (pt(cx, cy + 4.9), pt(cx + 3.1, cy + 2.0)),
        ],
        ch,
        1.4,
    );
    let hit_left = (rect.right - 34.0 - vw - 12.0).max(rect.left + 120.0);
    hits.push(Hit { r: rf(hit_left, rect.top, rect.right - 4.0, rect.bottom), act });
}

fn scrollbar_geo(_sw: f32, sh: f32, max_scroll: f32, scroll: f32) -> (f32, f32, f32, f32) {
    let top = HEADER_H + 6.0;
    let h = (sh - top - 6.0).max(1.0);
    let bh = (h * h / (h + max_scroll.max(1.0))).max(28.0).min(h);
    let by = top + (h - bh) * (scroll / max_scroll.max(0.0001)).clamp(0.0, 1.0);
    (top, h, by, bh)
}

unsafe fn draw_content(st: &mut State, h: HWND, sh: f32) {
    let p = palette();
    let f = Fonts::new();
    let sw = client_dip(h).0;
    let x0 = X_PAD;
    let x1 = (sw - X_PAD).max(x0 + 120.0);
    let radius = if p.glass { 11.0 } else { 8.0 };
    let area_h = (sh - HEADER_H).max(0.0);
    let mut y = HEADER_H + 8.0 - st.scroll;

    let section = |yy: &mut f32, title: &str| {
        app2d::text(title, &f.section, rf(x0 + 10.0, *yy, x1 - 10.0, *yy + SECTION_H), p.text);
        *yy += SECTION_H + SECTION_GAP;
    };
    let hov = st.hover;

    // ---- Dock
    section(&mut y, &tr_pick("Dock", "Dock"));
    let card1_top = y;
    let card1_h = SLIDER_H + ROW_H + SLIDER_H + ROW_H + ROW_H + ROW_H;
    let card1 = rf(x0, card1_top, x1, card1_top + card1_h);
    draw_card(card1, radius, &p);

    let mut row_y = card1_top;
    // Size
    {
        let r = rf(x0, row_y, x1, row_y + SLIDER_H);
        let frac = (st.size - 16.0) / (128.0 - 16.0);
        let value = format!("{} px", st.size.round() as i32);
        let track = draw_slider_row(&mut st.hits, r, &tr_pick("Tamanho", "Size"), &value, frac, true, Act::Size, &f, &p);
        st.size_track = track;
        row_y += SLIDER_H;
    }
    // Magnification
    {
        let r = rf(x0, row_y, x1, row_y + ROW_H);
        app2d::fill(rf(x0 + 12.0, row_y - 0.5, x1 - 12.0, row_y + 0.5), p.line, 0.0);
        let label = tr_pick("Ampliação", "Magnification");
        draw_toggle_row(&mut st.hits, r, &label, st.mag_on, true, Act::MagOn, hov, &f, &p);
        row_y += ROW_H;
    }
    // Magnification size
    {
        let r = rf(x0, row_y, x1, row_y + SLIDER_H);
        app2d::fill(rf(x0 + 12.0, row_y - 0.5, x1 - 12.0, row_y + 0.5), p.line, 0.0);
        let frac = (st.mag_size - 16.0) / (256.0 - 16.0);
        let value = format!("{} px", st.mag_size.round() as i32);
        let track = draw_slider_row(&mut st.hits, r, &tr_pick("Tamanho da ampliação", "Magnification size"), &value, frac, st.mag_on, Act::MagSize, &f, &p);
        st.mag_track = track;
        row_y += SLIDER_H;
    }
    // Position on screen
    {
        let r = rf(x0, row_y, x1, row_y + ROW_H);
        app2d::fill(rf(x0 + 12.0, row_y - 0.5, x1 - 12.0, row_y + 0.5), p.line, 0.0);
        let opts = pos_options();
        let value = opts.get(st.pos).cloned().unwrap_or_default();
        draw_popup_row(&mut st.hits, r, &tr_pick("Posição na tela", "Position on screen"), &value, Act::Position, hov, &f, &p);
        row_y += ROW_H;
    }
    // Hide the Dock
    {
        let r = rf(x0, row_y, x1, row_y + ROW_H);
        app2d::fill(rf(x0 + 12.0, row_y - 0.5, x1 - 12.0, row_y + 0.5), p.line, 0.0);
        let opts = hide_options();
        let value = opts.get(st.hide).cloned().unwrap_or_default();
        draw_popup_row(&mut st.hits, r, &tr_pick("Ocultar o Dock", "Hide the Dock"), &value, Act::Hide, hov, &f, &p);
        row_y += ROW_H;
    }
    // Show bar when hidden
    {
        let r = rf(x0, row_y, x1, row_y + ROW_H);
        app2d::fill(rf(x0 + 12.0, row_y - 0.5, x1 - 12.0, row_y + 0.5), p.line, 0.0);
        let label = tr_pick("Mostrar barra quando o Dock estiver oculto", "Show bar when the Dock is hidden");
        draw_toggle_row(&mut st.hits, r, &label, st.hide_bar, true, Act::HideBar, hov, &f, &p);
    }
    y = card1_top + card1_h + GROUP_GAP;

    // ---- Behavior
    section(&mut y, &tr_pick("Comportamento", "Behavior"));
    let rows: [(Act, &str, &str, bool); 10] = [
        (Act::MinIcon, "Minimizar janelas no ícone do aplicativo", "Minimize windows into the app icon", st.min_icon),
        (Act::Indicators, "Mostrar indicadores de aplicativos abertos", "Show indicators for open apps", st.indicators),
        (Act::Downloads, "Mostrar a pasta Downloads no Dock", "Show Downloads folder in the Dock", st.downloads),
        (Act::Mesa, "Mostrar a pasta Desktop no Dock", "Show Desktop folder in the Dock", st.mesa),
        (Act::Finder, "Mostrar o Finder", "Show Finder icon in the Dock", st.finder),
        (Act::Lock, "Travar os ícones do Dock", "Lock Dock icons", st.lock),
        (Act::ClickHide, "Ocultar o app ao clicar no ícone dele", "Hide app when clicking its active icon", st.click_hide),
        (Act::MiddleClose, "Fechar o app com o botão do meio", "Middle-click closes an app", st.middle_close),
        (Act::Preview, "Mostrar a prévia das janelas ao parar o ponteiro", "Show window previews on hover", st.preview),
        (Act::Island, "Mostrar a Ilha Dinâmica", "Show Dynamic Island", st.island),
    ];
    let card2_top = y;
    let card2_h = ROW_H * rows.len() as f32;
    let card2 = rf(x0, card2_top, x1, card2_top + card2_h);
    draw_card(card2, radius, &p);
    for (i, (act, pt_label, en_label, on)) in rows.iter().enumerate() {
        let ry = card2_top + i as f32 * ROW_H;
        if i > 0 {
            app2d::fill(rf(x0 + 12.0, ry - 0.5, x1 - 12.0, ry + 0.5), p.line, 0.0);
        }
        let r = rf(x0, ry, x1, ry + ROW_H);
        let label = tr_pick(pt_label, en_label);
        draw_toggle_row(&mut st.hits, r, &label, *on, true, *act, hov, &f, &p);
    }
    y = card2_top + card2_h + GROUP_GAP;

    // ---- Appearance (standalone card, like the bottom group in System Settings)
    let card3 = rf(x0, y, x1, y + ROW_H);
    draw_card(card3, radius, &p);
    let opts = theme_options();
    let value = opts.get(st.theme).cloned().unwrap_or_default();
    draw_popup_row(&mut st.hits, rf(x0, y, x1, y + ROW_H), &tr_pick("Aparência", "Appearance"), &value, Act::Theme, hov, &f, &p);
    y += ROW_H;

    // footer note
    y += 10.0;
    let note = tr_pick(
        "Arquivos e pastas abrem no Explorador de Arquivos do Windows.",
        "Files and folders open in Windows File Explorer.",
    );
    app2d::text(&note, &f.small, rf(x0 + 10.0, y, x1 - 10.0, y + 16.0), p.text2);
    y += 16.0 + 10.0;

    st.content_h = (y - HEADER_H + st.scroll).max(1.0);

    // Only keep hit rects that are visible inside the content area.
    st.hits.retain(|hit| hit.r.bottom > HEADER_H && hit.r.top < sh);

    let max_scroll = (st.content_h - area_h).max(0.0);
    if max_scroll > 0.5 {
        let (top, hh, by, bh) = scrollbar_geo(sw, sh, max_scroll, st.scroll);
        if st.scroll_hover || st.scroll_drag.is_some() {
            let track = if p.dark { col(1.0, 1.0, 1.0, 0.08) } else { col(0.0, 0.0, 0.0, 0.05) };
            app2d::fill(rf(sw - 13.0, top, sw - 2.0, top + hh), track, 5.5);
        }
        let (bx0, bx1) = if st.scroll_hover || st.scroll_drag.is_some() { (sw - 11.0, sw - 4.0) } else { (sw - 9.0, sw - 4.0) };
        let thumb = if p.dark {
            col(1.0, 1.0, 1.0, if st.scroll_hover || st.scroll_drag.is_some() { 0.5 } else { 0.38 })
        } else {
            col(0.0, 0.0, 0.0, if st.scroll_hover || st.scroll_drag.is_some() { 0.45 } else { 0.32 })
        };
        app2d::fill(rf(bx0, by, bx1, by + bh), thumb, (bx1 - bx0) / 2.0);
    }
}

unsafe fn paint(h: HWND) {
    let p = palette();
    let f = Fonts::new();
    let (sw, sh) = client_dip(h);
    app2d::clear(p.content);
    // keep the scroll position valid before drawing
    let area_h = (sh - HEADER_H).max(0.0);
    let max_scroll = (st().content_h - area_h).max(0.0);
    if st().scroll > max_scroll {
        st().scroll = max_scroll;
    }
    st().dark = p.dark;

    draw_header(sw, &f, &p);

    // content is clipped below the fixed header
    app2d::push_clip(rf(0.0, HEADER_H, sw, sh));
    draw_content(st(), h, sh);
    app2d::pop_clip();

    // hairline under the header when the content is scrolled
    if st().scroll > 0.5 {
        let line = if p.dark { col(0.0, 0.0, 0.0, 0.5) } else { col(0.0, 0.0, 0.0, 0.10) };
        app2d::fill(rf(0.0, HEADER_H - 1.0, sw, HEADER_H), line, 0.0);
    }
}

fn apply_window_theme(h: HWND, dark: bool) {
    unsafe {
        let d = BOOL::from(dark);
        let _ = DwmSetWindowAttribute(h, DWMWINDOWATTRIBUTE(20), &d as *const _ as *const c_void, 4);
        let corner: u32 = 2; // DWMWCP_ROUND
        let _ = DwmSetWindowAttribute(h, DWMWINDOWATTRIBUTE(33), &corner as *const _ as *const c_void, 4);
    }
}

fn hit_at(p: Ponto) -> Option<Hit> {
    let state = st();
    state.hits.iter().rev().find(|hit| in_rect(&hit.r, p.x, p.y)).copied()
}

fn scroll_limits(h: HWND) -> (f32, f32) {
    let (_, sh) = client_dip(h);
    let area_h = (sh - HEADER_H).max(0.0);
    let max_scroll = (st().content_h - area_h).max(0.0);
    (sh, max_scroll)
}

fn clamp_scroll(h: HWND) {
    let (_, max_scroll) = scroll_limits(h);
    let state = st();
    state.scroll = state.scroll.clamp(0.0, max_scroll);
}

fn set_scroll(h: HWND, v: f32) {
    let (_, max_scroll) = scroll_limits(h);
    let state = st();
    let nv = v.clamp(0.0, max_scroll);
    if (state.scroll - nv).abs() > 0.01 {
        state.scroll = nv;
        app2d::invalidate();
    }
}

fn client_point(l: LPARAM) -> Ponto {
    let s = app2d::sc().max(0.01);
    pt(get_x_lparam(l) as f32 / s, get_y_lparam(l) as f32 / s)
}

fn set_slider_from_x(h: HWND, act: Act, x: f32) {
    let state = st();
    let (track, min, max, key) = match act {
        Act::Size => (state.size_track, 16.0f32, 128.0f32, KEY_SIZE),
        Act::MagSize => {
            if !state.mag_on {
                return;
            }
            (state.mag_track, 16.0f32, 256.0f32, KEY_MAG_SIZE)
        }
        _ => return,
    };
    let tw = (track.right - track.left).max(1.0);
    let frac = ((x - track.left) / tw).clamp(0.0, 1.0);
    let value = (min + frac * (max - min)).round();
    let changed = match act {
        Act::Size => {
            if (state.size - value).abs() < 0.5 {
                false
            } else {
                state.size = value;
                true
            }
        }
        _ => {
            if (state.mag_size - value).abs() < 0.5 {
                false
            } else {
                state.mag_size = value;
                true
            }
        }
    };
    if changed {
        write(key, &(value.round() as i32).to_string());
        app2d::invalidate();
    }
    let _ = h;
}

fn toggle_setting(act: Act) {
    let state = st();
    let (on, key) = match act {
        Act::MagOn => {
            state.mag_on = !state.mag_on;
            (state.mag_on, KEY_MAG)
        }
        Act::HideBar => {
            state.hide_bar = !state.hide_bar;
            (state.hide_bar, KEY_HIDE_BAR)
        }
        Act::MinIcon => {
            state.min_icon = !state.min_icon;
            (state.min_icon, KEY_MIN_ICON)
        }
        Act::Indicators => {
            state.indicators = !state.indicators;
            (state.indicators, KEY_INDICATORS)
        }
        Act::Downloads => {
            state.downloads = !state.downloads;
            (state.downloads, KEY_DOWNLOADS)
        }
        Act::Mesa => {
            state.mesa = !state.mesa;
            (state.mesa, KEY_MESA)
        }
        Act::Finder => {
            state.finder = !state.finder;
            (state.finder, KEY_FINDER)
        }
        Act::Lock => {
            state.lock = !state.lock;
            (state.lock, KEY_LOCK)
        }
        Act::ClickHide => {
            state.click_hide = !state.click_hide;
            (state.click_hide, KEY_CLICK_HIDE)
        }
        Act::MiddleClose => {
            state.middle_close = !state.middle_close;
            (state.middle_close, KEY_MIDDLE_CLOSE)
        }
        Act::Preview => {
            state.preview = !state.preview;
            (state.preview, KEY_PREVIEW)
        }
        Act::Island => {
            state.island = !state.island;
            (state.island, KEY_ISLAND)
        }
        _ => return,
    };
    write(key, if on { "1" } else { "0" });
    app2d::invalidate();
}

fn open_popup(h: HWND, hit: &Hit) {
    let state = st();
    let (current, options, key, values): (usize, Vec<String>, &str, &[&str]) = match hit.act {
        Act::Position => (
            state.pos,
            pos_options(),
            KEY_POS,
            &["esquerda", "baixo", "direita"],
        ),
        Act::Hide => (
            state.hide,
            hide_options(),
            KEY_HIDE,
            &["0", "1", "inteligente", "desligado"],
        ),
        Act::Theme => (
            state.theme,
            theme_options(),
            KEY_THEME,
            &["auto", "claro", "escuro"],
        ),
        _ => return,
    };
    let items: Vec<ctxmenu::Item> = options
        .iter()
        .enumerate()
        .map(|(i, o)| ctxmenu::Item::new(o.clone(), i as i32 + 1).checked(i == current))
        .collect();
    let scale = app2d::sc().max(0.01);
    let p0 = app2d::to_screen(h, (hit.r.left * scale) as i32, (hit.r.top * scale) as i32);
    let p1 = app2d::to_screen(h, (hit.r.right * scale) as i32, (hit.r.bottom * scale) as i32);
    let field = RECT { left: p0.x, top: p0.y, right: p1.x, bottom: p1.y };
    let id = ctxmenu::show_dropdown(h, field, &items, state.dark);
    if id > 0 {
        let idx = (id - 1).clamp(0, values.len() as i32 - 1) as usize;
        match hit.act {
            Act::Position => state.pos = idx,
            Act::Hide => state.hide = idx,
            Act::Theme => state.theme = idx,
            _ => {}
        }
        write(key, values[idx]);
    }
    app2d::invalidate();
}

extern "system" fn wnd_proc(h: HWND, m: u32, w_: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        if ST.get().is_none() {
            return DefWindowProcW(h, m, w_, l);
        }
        match m {
            WM_GETMINMAXINFO => {
                let mm = &mut *(l.0 as *mut MINMAXINFO);
                let s = GetDpiForWindow(h).max(96) as f32 / 96.0;
                mm.ptMinTrackSize = POINT { x: (420.0 * s) as i32, y: (320.0 * s) as i32 };
                LRESULT(0)
            }
            WM_SIZE => {
                if !app2d::wnd().0.is_null() {
                    app2d::on_size(l);
                    clamp_scroll(h);
                }
                LRESULT(0)
            }
            WM_DPICHANGED => {
                app2d::on_dpi(w_, l);
                app2d::invalidate();
                LRESULT(0)
            }
            WM_ERASEBKGND => LRESULT(1),
            WM_PAINT => app2d::wm_paint(h, || {
                if app2d::begin_paint() {
                    paint(h);
                    app2d::end_paint();
                }
            }),
            WM_SETTINGCHANGE => {
                let dark = app2d::dark();
                if dark != st().dark {
                    st().dark = dark;
                    apply_window_theme(h, dark);
                    app2d::invalidate();
                }
                LRESULT(0)
            }
            WM_MOUSEMOVE => {
                let p = client_point(l);
                let state = st();
                if let Some(act) = state.drag {
                    set_slider_from_x(h, act, p.x);
                    return LRESULT(0);
                }
                if let Some(off) = state.scroll_drag {
                    let (_, sh) = client_dip(h);
                    let (_, max_scroll) = scroll_limits(h);
                    let (top, hh, _, bh) = scrollbar_geo(client_dip(h).0, sh, max_scroll, state.scroll);
                    if hh > bh {
                        let by = p.y - off;
                        let frac = ((by - top) / (hh - bh)).clamp(0.0, 1.0);
                        set_scroll(h, frac * max_scroll);
                    }
                    return LRESULT(0);
                }
                let (sw, sh) = client_dip(h);
                let (_, max_scroll) = scroll_limits(h);
                let mut shov = false;
                if max_scroll > 0.5 && p.x >= sw - 14.0 {
                    let (top, hh, _, _) = scrollbar_geo(sw, sh, max_scroll, state.scroll);
                    if p.y >= top && p.y <= top + hh {
                        shov = true;
                    }
                }
                let hov = if p.y >= HEADER_H { hit_at(p).map(|x| x.act) } else { None };
                let changed = state.hover != hov || state.scroll_hover != shov;
                state.hover = hov;
                state.scroll_hover = shov;
                if changed {
                    app2d::invalidate();
                }
                let mut t = TRACKMOUSEEVENT {
                    cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: h,
                    dwHoverTime: 0,
                };
                let _ = TrackMouseEvent(&mut t);
                LRESULT(0)
            }
            WM_MOUSELEAVE => {
                let state = st();
                let changed = state.hover.is_some() || state.scroll_hover;
                state.hover = None;
                state.scroll_hover = false;
                if changed {
                    app2d::invalidate();
                }
                LRESULT(0)
            }
            WM_SETCURSOR if loword(l.0 as usize) == HTCLIENT => {
                SetCursor(LoadCursorW(None, IDC_ARROW).unwrap_or_default());
                LRESULT(1)
            }
            WM_LBUTTONDOWN => {
                let _ = SetFocus(h);
                let p = client_point(l);
                let state = st();
                let (sw, sh) = client_dip(h);
                let (_, max_scroll) = scroll_limits(h);
                if max_scroll > 0.5 && p.x >= sw - 14.0 {
                    let (top, hh, by, bh) = scrollbar_geo(sw, sh, max_scroll, state.scroll);
                    if p.y >= top && p.y <= top + hh {
                        if p.y >= by && p.y <= by + bh {
                            state.scroll_drag = Some(p.y - by);
                            let _ = SetCapture(h);
                        } else {
                            let page = (sh - HEADER_H - 40.0).max(40.0);
                            let target = state.scroll + if p.y < by { -page } else { page };
                            set_scroll(h, target);
                        }
                        app2d::invalidate();
                        return LRESULT(0);
                    }
                }
                let Some(hit) = hit_at(p) else {
                    return LRESULT(0);
                };
                match hit.act {
                    Act::Size | Act::MagSize => {
                        if hit.act == Act::MagSize && !state.mag_on {
                            return LRESULT(0);
                        }
                        state.drag = Some(hit.act);
                        let _ = SetCapture(h);
                        set_slider_from_x(h, hit.act, p.x);
                        app2d::invalidate();
                    }
                    Act::Position | Act::Hide | Act::Theme => open_popup(h, &hit),
                    _ => toggle_setting(hit.act),
                }
                LRESULT(0)
            }
            WM_LBUTTONUP => {
                let state = st();
                if state.drag.take().is_some() {
                    let _ = ReleaseCapture();
                    app2d::invalidate();
                }
                if state.scroll_drag.take().is_some() {
                    let _ = ReleaseCapture();
                    app2d::invalidate();
                }
                LRESULT(0)
            }
            WM_CAPTURECHANGED | WM_CANCELMODE => {
                let state = st();
                if state.drag.take().is_some() || state.scroll_drag.take().is_some() {
                    app2d::invalidate();
                }
                LRESULT(0)
            }
            WM_MOUSEWHEEL => {
                let delta = app2d::wheel_delta(w_);
                let state = st();
                let step = -delta / 120.0 * 3.0 * 36.0;
                let (_, max_scroll) = scroll_limits(h);
                state.scroll = (state.scroll + step).clamp(0.0, max_scroll);
                app2d::invalidate();
                LRESULT(0)
            }
            WM_KEYDOWN => {
                let k = w_.0 as u16;
                let state = st();
                let (_, sh) = client_dip(h);
                let (_, max_scroll) = scroll_limits(h);
                let page = (sh - HEADER_H - 40.0).max(40.0);
                match k {
                    0x1B => {
                        let _ = PostMessageW(h, WM_CLOSE, WPARAM(0), LPARAM(0));
                    }
                    0x21 => set_scroll(h, state.scroll - page), // Page Up
                    0x22 => set_scroll(h, state.scroll + page), // Page Down
                    0x24 => set_scroll(h, 0.0),                 // Home
                    0x23 => set_scroll(h, max_scroll),          // End
                    _ => {}
                }
                LRESULT(0)
            }
            WM_CLOSE => {
                let _ = DestroyWindow(h);
                LRESULT(0)
            }
            WM_DESTROY => {
                PostQuitMessage(0);
                LRESULT(0)
            }
            _ => DefWindowProcW(h, m, w_, l),
        }
    }
}

unsafe fn make_window_icon(px: u32) -> HICON {
    (|| -> Result<HICON> {
        let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let stream = SHCreateMemStream(Some(ICON_PNG)).ok_or_else(|| Error::from(E_FAIL))?;
        let dec = wic.CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand)?;
        let fr = dec.GetFrame(0)?;
        let scl = wic.CreateBitmapScaler()?;
        scl.Initialize(&fr, px, px, WICBitmapInterpolationModeFant)?;
        let cv = wic.CreateFormatConverter()?;
        cv.Initialize(&scl, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)?;
        let mut bits = vec![0u8; (px * px * 4) as usize];
        cv.CopyPixels(std::ptr::null(), px * 4, &mut bits)?;
        let color = CreateBitmap(px as i32, px as i32, 1, 32, Some(bits.as_ptr() as *const c_void));
        let mask = CreateBitmap(px as i32, px as i32, 1, 1, None);
        let ii = ICONINFO { fIcon: TRUE, xHotspot: 0, yHotspot: 0, hbmMask: mask, hbmColor: color };
        let ic = CreateIconIndirect(&ii);
        let _ = DeleteObject(mask);
        let _ = DeleteObject(color);
        ic
    })()
    .unwrap_or_default()
}

fn main() {
    unsafe {
        if !app2d::init() {
            return;
        }
        if let Ok(old) = FindWindowW(CLASS, None) {
            if !old.0.is_null() {
                let _ = ShowWindow(old, SW_RESTORE);
                let _ = SetForegroundWindow(old);
                return;
            }
        }
        *ST.get() = Some(load_state());

        let dpi = GetDpiForSystem().max(96) as f32;
        let sc = dpi / 96.0;
        let icon_big = make_window_icon((32.0 * sc).round().max(16.0) as u32);
        let icon_small = make_window_icon((16.0 * sc).round().max(16.0) as u32);

        let hi: HINSTANCE = GetModuleHandleW(None).map(|m| HINSTANCE(m.0)).unwrap_or_default();
        let fallback_icon = LoadIconW(hi, PCWSTR(1 as *const u16)).unwrap_or_default();
        let wc = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            style: CS_DBLCLKS,
            lpfnWndProc: Some(wnd_proc),
            hInstance: hi,
            lpszClassName: CLASS,
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            hIcon: if icon_big.0.is_null() { fallback_icon } else { icon_big },
            hIconSm: icon_small,
            ..Default::default()
        };
        RegisterClassExW(&wc);

        let mut mi = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let mut cpos = POINT::default();
        let _ = GetCursorPos(&mut cpos);
        let mon = MonitorFromPoint(cpos, MONITOR_DEFAULTTOPRIMARY);
        if !GetMonitorInfoW(mon, &mut mi).as_bool() {
            let mut wa = RECT::default();
            let _ = SystemParametersInfoW(SPI_GETWORKAREA, 0, Some(&mut wa as *mut _ as *mut c_void), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0));
            mi.rcWork = wa;
            mi.rcMonitor = wa;
        }
        let work_w = (mi.rcWork.right - mi.rcWork.left).max(320);
        let work_h = (mi.rcWork.bottom - mi.rcWork.top).max(240);
        let ww0 = (WIN_W * sc).round() as i32;
        let hh0 = (760.0 * sc).round() as i32;
        let xx = mi.rcWork.left + (work_w - ww0) / 2;
        let yy = mi.rcWork.top + (work_h - hh0) / 2;
        let style = WS_OVERLAPPEDWINDOW;
        let title = wstr(&tr_pick("Ajustes do Dock", "Dock Settings"));

        let hwnd = match CreateWindowExW(
            WINDOW_EX_STYLE(0),
            CLASS,
            pc(&title),
            style,
            xx,
            yy,
            ww0,
            hh0,
            HWND::default(),
            HMENU::default(),
            hi,
            None,
        ) {
            Ok(h) if !h.0.is_null() => h,
            _ => return,
        };
        app2d::s().wnd = hwnd;
        if !icon_big.0.is_null() {
            SendMessageW(hwnd, WM_SETICON, WPARAM(ICON_BIG as usize), LPARAM(icon_big.0 as isize));
        }
        if !icon_small.0.is_null() {
            SendMessageW(hwnd, WM_SETICON, WPARAM(ICON_SMALL as usize), LPARAM(icon_small.0 as isize));
        }

        // Make the default window tall enough that the whole page fits without scrolling.
        let mut wr = RECT::default();
        let mut cr = RECT::default();
        let _ = GetWindowRect(hwnd, &mut wr);
        let _ = GetClientRect(hwnd, &mut cr);
        let nonclient_h = (wr.bottom - wr.top) - cr.bottom;
        let dpi_w = GetDpiForWindow(hwnd).max(96) as f32;
        let sc_w = dpi_w / 96.0;
        let want_client = ((HEADER_H + 684.0) * sc_w).ceil() as i32 + 2;
        let mut want_outer = want_client + nonclient_h;
        if want_outer > work_h {
            want_outer = work_h;
        }
        if (want_outer - (wr.bottom - wr.top)).abs() > 1 {
            let ny = mi.rcWork.top + (work_h - want_outer) / 2;
            let _ = SetWindowPos(hwnd, None, wr.left, ny, wr.right - wr.left, want_outer, SWP_NOZORDER | SWP_NOACTIVATE);
        }

        let dark = app2d::dark();
        st().dark = dark;
        apply_window_theme(hwnd, dark);

        let _ = ShowWindow(hwnd, SW_SHOWNORMAL);
        let _ = UpdateWindow(hwnd);
        let _ = SetForegroundWindow(hwnd);
        app2d::run();
    }
}

fn wstr(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}
