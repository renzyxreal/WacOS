//! Porte de src\finder\textfield.cpp: campo de texto de uma linha desenhado com DirectWrite (sem o EDIT do Win32, que
//! não aparece numa janela sem bitmap de redirecionamento). Usado pelo Notas (busca, renomear, pedir à IA), Finder e Ajustes.

use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::UI::Input::Ime::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::{CreateCaret, SetCaretPos};

use crate::{clipboard_get_text, clipboard_set_text, pt, rf, RectF};

#[derive(Default, Clone)]
pub struct TextField {
    pub text: Vec<u16>,
    pub caret: i32,
    pub anchor: i32,
    pub scroll_x: f32,
    pub last_rect: RectF,
    pub last_offset: f32,
    /// o cursor no último desenho, na mesma unidade do retângulo passado ao `draw`
    pub last_caret: RectF,
}
/// issue #277: onde o teclado chinês/japonês mostra a composição e a lista de candidatos (pixels da área cliente de
/// `h`): o cursor do campo, de `top` a `bottom`. Sem isto a lista aparecia longe do campo (no canto da janela, que no
/// Launchpad é a tela inteira). O IMM32 recebe o ponto e o retângulo a evitar; os teclados TSF (Microsoft Pinyin,
/// WeType) seguem o cursor do sistema, criado aqui invisível só para isso
pub fn posiciona_ime(h: HWND, x: i32, top: i32, bottom: i32) {
    unsafe {
        let c = ImmGetContext(h);
        if !c.is_invalid() {
            let cf = COMPOSITIONFORM { dwStyle: CFS_POINT, ptCurrentPos: POINT { x, y: top }, rcArea: RECT::default() };
            let _ = ImmSetCompositionWindow(c, &cf);
            let cand = CANDIDATEFORM { dwIndex: 0, dwStyle: CFS_EXCLUDE, ptCurrentPos: POINT { x, y: bottom }, rcArea: RECT { left: x, top, right: x + 1, bottom } };
            let _ = ImmSetCandidateWindow(c, &cand);
            let _ = ImmReleaseContext(h, c);
        }
        let _ = CreateCaret(h, None, 1, (bottom - top).max(1));
        let _ = SetCaretPos(x, top);
    }
}
fn is_word(c: u16) -> bool {
    char::from_u32(c as u32).map(|c| c.is_alphanumeric() || c == '_').unwrap_or(false)
}
fn prev_word(t: &[u16], mut i: i32) -> i32 {
    while i > 0 && !is_word(t[i as usize - 1]) {
        i -= 1;
    }
    while i > 0 && is_word(t[i as usize - 1]) {
        i -= 1;
    }
    i
}
fn next_word(t: &[u16], mut i: i32) -> i32 {
    let n = t.len() as i32;
    while i < n && !is_word(t[i as usize]) {
        i += 1;
    }
    while i < n && is_word(t[i as usize]) {
        i += 1;
    }
    i
}
impl TextField {
    pub fn string(&self) -> String {
        String::from_utf16_lossy(&self.text)
    }
    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }
    pub fn set_text(&mut self, t: &str, select_all: bool) {
        self.text = t.encode_utf16().collect();
        self.caret = self.text.len() as i32;
        self.anchor = if select_all { 0 } else { self.caret };
        self.scroll_x = 0.0;
    }
    pub fn select(&mut self, from: i32, to: i32) {
        self.anchor = from;
        self.caret = to;
    }
    fn sel_min(&self) -> i32 {
        self.caret.min(self.anchor)
    }
    fn sel_max(&self) -> i32 {
        self.caret.max(self.anchor)
    }
    fn erase_selection(&mut self) {
        let (a, b) = (self.sel_min() as usize, self.sel_max() as usize);
        self.text.drain(a..b);
        self.caret = a as i32;
        self.anchor = self.caret;
    }
    fn insert(&mut self, s: &[u16]) {
        self.erase_selection();
        let c = self.caret as usize;
        self.text.splice(c..c, s.iter().copied());
        self.caret += s.len() as i32;
        self.anchor = self.caret;
    }
    fn selected(&self) -> String {
        String::from_utf16_lossy(&self.text[self.sel_min() as usize..self.sel_max() as usize])
    }
    /// true quando a tecla foi tratada
    pub fn on_key(&mut self, vk: u16, shift: bool, ctrl: bool) -> bool {
        let n = self.text.len() as i32;
        match VIRTUAL_KEY(vk) {
            VK_LEFT => {
                if !shift && self.caret != self.anchor {
                    self.caret = self.sel_min();
                    self.anchor = self.caret;
                } else {
                    self.caret = if ctrl { prev_word(&self.text, self.caret) } else { (self.caret - 1).max(0) };
                    if !shift {
                        self.anchor = self.caret;
                    }
                }
                true
            }
            VK_RIGHT => {
                if !shift && self.caret != self.anchor {
                    self.caret = self.sel_max();
                    self.anchor = self.caret;
                } else {
                    self.caret = if ctrl { next_word(&self.text, self.caret) } else { (self.caret + 1).min(n) };
                    if !shift {
                        self.anchor = self.caret;
                    }
                }
                true
            }
            VK_HOME | VK_END => {
                self.caret = if VIRTUAL_KEY(vk) == VK_HOME { 0 } else { n };
                if !shift {
                    self.anchor = self.caret;
                }
                true
            }
            VK_BACK => {
                if self.caret != self.anchor {
                    self.erase_selection();
                } else if self.caret > 0 {
                    let from = if ctrl { prev_word(&self.text, self.caret) } else { self.caret - 1 };
                    self.text.drain(from as usize..self.caret as usize);
                    self.caret = from;
                    self.anchor = from;
                }
                true
            }
            VK_DELETE => {
                if self.caret != self.anchor {
                    self.erase_selection();
                } else if self.caret < n {
                    let to = if ctrl { next_word(&self.text, self.caret) } else { self.caret + 1 };
                    self.text.drain(self.caret as usize..to as usize);
                }
                true
            }
            _ if ctrl && vk == 0x41 => {
                self.anchor = 0;
                self.caret = n;
                true
            }
            _ if ctrl && (vk == 0x43 || vk == 0x58) => {
                if self.caret != self.anchor {
                    clipboard_set_text(HWND::default(), &self.selected());
                    if vk == 0x58 {
                        self.erase_selection();
                    }
                }
                true
            }
            _ if ctrl && vk == 0x56 => {
                let s: Vec<u16> = clipboard_get_text(HWND::default()).unwrap_or_default().replace(['\r', '\n', '\t'], "").encode_utf16().collect();
                self.insert(&s);
                true
            }
            _ => false,
        }
    }
    pub fn on_char(&mut self, c: u16) {
        if c < 32 || c == 127 {
            return;
        }
        self.insert(&[c]);
    }
    /// center: centraliza quando o texto cabe (renomear); senão alinha à esquerda (busca)
    #[allow(clippy::too_many_arguments)]
    pub fn draw(&mut self, rt: &ID2D1RenderTarget, dw: &IDWriteFactory, tf: &IDWriteTextFormat, rc: RectF, text_b: &ID2D1Brush, sel_b: &ID2D1Brush, caret_b: &ID2D1Brush, show_caret: bool, center: bool) {
        let (w, h) = (rc.right - rc.left, rc.bottom - rc.top);
        unsafe {
            let Ok(tl) = dw.CreateTextLayout(&self.text, tf, 100000.0, h) else { return };
            let mut tm = DWRITE_TEXT_METRICS::default();
            let _ = tl.GetMetrics(&mut tm);
            let (mut cx, mut cy) = (0.0, 0.0);
            let mut hm = DWRITE_HIT_TEST_METRICS::default();
            let _ = tl.HitTestTextPosition(self.caret as u32, FALSE, &mut cx, &mut cy, &mut hm);
            let tw = tm.widthIncludingTrailingWhitespace;
            if center && tw <= w - 4.0 {
                self.scroll_x = 0.0;
                self.last_offset = (w - tw) / 2.0;
            } else {
                if cx - self.scroll_x > w - 4.0 {
                    self.scroll_x = cx - (w - 4.0); // mantém o cursor visível
                }
                if cx - self.scroll_x < 0.0 {
                    self.scroll_x = cx;
                }
                self.scroll_x = self.scroll_x.min((tw - (w - 4.0)).max(0.0)).max(0.0);
                self.last_offset = 2.0 - self.scroll_x;
            }
            self.last_rect = rc;
            let x = rc.left + self.last_offset + cx;
            self.last_caret = rf(x, rc.top + hm.top, x, rc.top + hm.top + hm.height);
            rt.PushAxisAlignedClip(&rc, D2D1_ANTIALIAS_MODE_ALIASED);
            if self.caret != self.anchor {
                let (a, len) = (self.sel_min() as u32, (self.sel_max() - self.sel_min()) as u32);
                let mut cnt = 0u32;
                let _ = tl.HitTestTextRange(a, len, 0.0, 0.0, None, &mut cnt);
                let mut ms = vec![DWRITE_HIT_TEST_METRICS::default(); cnt as usize];
                let _ = tl.HitTestTextRange(a, len, 0.0, 0.0, Some(&mut ms), &mut cnt);
                for m in ms.iter().take(cnt as usize) {
                    let x = rc.left + self.last_offset + m.left;
                    rt.FillRectangle(&rf(x, rc.top + m.top, x + m.width, rc.top + m.top + m.height), sel_b);
                }
            }
            rt.DrawTextLayout(pt(rc.left + self.last_offset, rc.top), &tl, text_b, D2D1_DRAW_TEXT_OPTIONS_NONE);
            if show_caret {
                rt.FillRectangle(&rf(x, rc.top + hm.top + 1.0, x + 1.2, rc.top + hm.top + hm.height - 1.0), caret_b);
            }
            rt.PopAxisAlignedClip();
        }
    }
    /// põe a janela do teclado chinês/japonês no cursor deste campo (`escala`: pixels por unidade do `draw`)
    pub fn posiciona_ime(&self, h: HWND, escala: f32) {
        let c = self.last_caret;
        posiciona_ime(h, (c.left * escala).round() as i32, (c.top * escala).round() as i32, (c.bottom * escala).round() as i32);
    }
    pub fn click(&mut self, dw: &IDWriteFactory, tf: &IDWriteTextFormat, p: crate::Ponto, shift: bool) {
        let h = self.last_rect.bottom - self.last_rect.top;
        unsafe {
            let Ok(tl) = dw.CreateTextLayout(&self.text, tf, 100000.0, h) else { return };
            let (mut tr_, mut inside) = (FALSE, FALSE);
            let mut hm = DWRITE_HIT_TEST_METRICS::default();
            let _ = tl.HitTestPoint(p.x - self.last_rect.left - self.last_offset, p.y - self.last_rect.top, &mut tr_, &mut inside, &mut hm);
            self.caret = ((hm.textPosition + tr_.as_bool() as u32) as i32).min(self.text.len() as i32);
            if !shift {
                self.anchor = self.caret;
            }
        }
    }
    /// duplo clique: seleciona a palavra sob o ponteiro
    pub fn select_word(&mut self, dw: &IDWriteFactory, tf: &IDWriteTextFormat, p: crate::Ponto) {
        self.click(dw, tf, p, false);
        let t = &self.text;
        let n = t.len();
        let c = self.caret as usize;
        let at = |k: usize| k < n && is_word(t[k]);
        if at(c) || (c > 0 && at(c - 1)) {
            let mut s = c;
            while s > 0 && is_word(t[s - 1]) {
                s -= 1;
            }
            let mut e = c;
            while e < n && is_word(t[e]) {
                e += 1;
            }
            self.anchor = s as i32;
            self.caret = e as i32;
        }
    }
}
#[cfg(test)]
mod testes {
    use super::*;
    use windows::core::w;
    use windows::Win32::Graphics::Direct2D::Common::*;
    use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
    use windows::Win32::Graphics::Imaging::*;
    use windows::Win32::System::Com::*;
    use windows::Win32::UI::WindowsAndMessaging::*;

    /// issue #1358: a janela do IME fica no cursor do campo, também em telas com escala
    #[test]
    fn ime_window_follows_the_caret_of_the_drawn_field() {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            assert!(crate::app2d::init());
            let dw = crate::app2d::dw();
            let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).unwrap();
            let bmp = wic.CreateBitmap(300, 60, &GUID_WICPixelFormat32bppPBGRA, WICBitmapCacheOnLoad).unwrap();
            let props = D2D1_RENDER_TARGET_PROPERTIES {
                pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
                ..Default::default()
            };
            let rt = crate::app2d::d2d().CreateWicBitmapRenderTarget(&bmp, &props).unwrap();
            let b: ID2D1Brush = windows::core::Interface::cast(&rt.CreateSolidColorBrush(&D2D1_COLOR_F::default(), None).unwrap()).unwrap();
            let tf = dw.CreateTextFormat(w!("Segoe UI"), None, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, 12.0, w!("en-us")).unwrap();
            let rc = rf(40.0, 20.0, 240.0, 40.0);
            let desenha = |f: &mut TextField| {
                rt.BeginDraw();
                f.draw(&rt, dw, &tf, rc, &b, &b, &b, true, false);
                rt.EndDraw(None, None).unwrap();
            };
            let mut f = TextField::default();
            desenha(&mut f);
            let vazio = f.last_caret;
            assert!(vazio.left >= rc.left && vazio.left < rc.left + 6.0);
            assert!(vazio.top >= rc.top && vazio.bottom > vazio.top);
            f.set_text("relatorio", false);
            desenha(&mut f);
            assert!(f.last_caret.left > vazio.left + 20.0);

            let h = CreateWindowExW(WINDOW_EX_STYLE(0), w!("STATIC"), None, WS_POPUP, 0, 0, 600, 120, None, None, None, None).unwrap();
            f.posiciona_ime(h, 1.5);
            let mut p = POINT::default();
            GetCaretPos(&mut p).unwrap();
            assert_eq!((p.x, p.y), ((f.last_caret.left * 1.5).round() as i32, (f.last_caret.top * 1.5).round() as i32));
            let _ = DestroyWindow(h);
        }
    }
}
