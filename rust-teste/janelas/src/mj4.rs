// macjanela.cpp, parte 4: a foto da faixa de cima do app (barra própria) e a medida dela (botões do app, grupo movido,
// ˅ do Chrome, recusa), e o gancho das abas do Chrome.

/// foto só do que o app desenha (para medir a barra), sem a nossa faixa filha: o Chromium desenha tudo numa filha do
/// processo da GPU ("Intermediate D3D Window"); a foto é dela, posta no lugar dela dentro da janela
pub fn foto_do_app(i: &mut Info, mdc: HDC, wr: &RECT, ww: i32, hh: i32) -> bool {
    let h = i.owner;
    unsafe {
        if i.filho {
            struct B {
                achou: HWND,
                area: i32,
            }
            unsafe extern "system" fn cb(c: HWND, l: LPARAM) -> BOOL {
                // pânico aqui não pode derrubar o programa onde a DLL está (vira o valor neutro)
                crate::guarda(FALSE, || {
                    let b = &mut *(l.0 as *mut B);
                    if !IsWindowVisible(c).as_bool() || class_name(c) != "Intermediate D3D Window" {
                        return TRUE;
                    }
                    let r = win_rect(c);
                    let a = (r.right - r.left) * (r.bottom - r.top);
                    if a > b.area {
                        b.area = a;
                        b.achou = c;
                    }
                    TRUE
                })
            }
            let mut b = B { achou: HWND::default(), area: 0 };
            let _ = EnumChildWindows(h, Some(cb), LPARAM(&mut b as *mut _ as isize));
            // a janela de desenho é de OUTRO processo (o da GPU): o PrintWindow espera por ele. Travado, a foto travaria a
            // janela do app junto; antes, confere se ele responde (100 ms)
            if !b.achou.0.is_null() {
                let mut rr_ = 0usize;
                if IsHungAppWindow(b.achou).as_bool() || SendMessageTimeoutW(b.achou, WM_NULL, WPARAM(0), LPARAM(0), SMTO_ABORTIFHUNG | SMTO_BLOCK, 100, Some(&mut rr_)).0 == 0 {
                    return false;
                }
                let cr = win_rect(b.achou);
                let (cw, ch) = (cr.right - cr.left, (cr.bottom - cr.top).min(hh + 8));
                let d2 = CreateCompatibleDC(mdc);
                let b2 = CreateCompatibleBitmap(mdc, cw.max(1), ch.max(1)); // só a faixa de cima
                let o2 = SelectObject(d2, b2);
                let ok = PrintWindow(b.achou, d2, PRINT_WINDOW_FLAGS(2)).as_bool(); // PW_RENDERFULLCONTENT
                if ok {
                    let all = RECT { left: 0, top: 0, right: ww, bottom: hh };
                    FillRect(mdc, &all, HBRUSH(GetStockObject(BLACK_BRUSH).0));
                    let _ = BitBlt(mdc, cr.left - wr.left, cr.top - wr.top, cw, ch, d2, 0, 0, SRCCOPY);
                }
                SelectObject(d2, o2);
                let _ = DeleteObject(b2);
                let _ = DeleteDC(d2);
                if ok {
                    return true;
                }
            }
        }
        // sem a janela de desenho do Chromium: a foto da janela inteira traria a nossa faixa filha; some durante a foto
        let esconde = i.filho && visible(i.overlay);
        if esconde {
            let _ = SetWindowPos(i.overlay, None, 0, 0, 0, 0, SWP_HIDEWINDOW | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOREDRAW);
        }
        let ok = PrintWindow(h, mdc, PRINT_WINDOW_FLAGS(2)).as_bool();
        if esconde {
            let _ = SetWindowPos(i.overlay, None, 0, 0, 0, 0, SWP_SHOWWINDOW | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
        }
        ok
    }
}
fn dist3(a: u32, b: u32) -> i32 {
    ((a & 255) as i32 - (b & 255) as i32).abs() + (((a >> 8) & 255) as i32 - ((b >> 8) & 255) as i32).abs() + (((a >> 16) & 255) as i32 - ((b >> 16) & 255) as i32).abs()
}
/// altura da barra do app quando ela acaba entre 20 e 30 pt: a primeira linha em que quase toda a largura muda de cor
/// logo depois de uma linha vazia (a borda do conteúdo). O Discord tem 26 pt, e a medida pela cor da tela não desce de 30:
/// o ícone da lista de servidores entrava na conta e a janela recusava os botões do Mac. O limite de 16 pega a borda
/// também na janela inativa, quando ela quase some
fn pe_da_barra(at: &dyn Fn(i32, i32) -> u32, bg: u32, x0: i32, x1: i32, y0: i32, hh: i32, sc: f32) -> Option<i32> {
    let tinta = |y: i32| (x0..x1).filter(|&x| dist3(at(x, y), bg) > 16).count() as i32;
    let (de, ate) = (y0 + (20.0 * sc) as i32, hh.min(y0 + (30.0 * sc) as i32));
    (de.max(1)..ate).find(|&y| tinta(y) * 10 >= (x1 - x0) * 8 && tinta(y - 1) <= 2).map(|y| y - y0)
}
pub fn medir_barra(i: &mut Info) {
    let h = i.owner;
    if !visible(h) || iconic(h) || fullscreen(h) || i.moving || i.transit {
        return;
    }
    let wr = win_rect(h);
    let f = frame_rect(h);
    let sc = scale(h);
    let bh = if i.bar_h != 0 { i.bar_h } else { (32.0 * sc) as i32 };
    // a foto vai 24 pt abaixo da barra: o pé de um ícone que atravessa a barra
    let ww = wr.right - wr.left;
    let hb = (f.top - wr.top) + bh;
    let hh = (hb + (24.0 * sc) as i32).min(wr.bottom - wr.top);
    if !(200..=16384).contains(&ww) || hb < 16 || hh > 1024 {
        return;
    }
    let mut done = false;
    unsafe {
        let mdc = CreateCompatibleDC(None);
        let bi = BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32, biWidth: ww, biHeight: -hh, biPlanes: 1, biBitCount: 32, ..Default::default() }, ..Default::default() };
        let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
        let Ok(bmp) = CreateDIBSection(mdc, &bi, DIB_RGB_COLORS, &mut bits, None, 0) else {
            let _ = DeleteDC(mdc);
            return;
        };
        let old = SelectObject(mdc, bmp);
        let ok = foto_do_app(i, mdc, &wr, ww, hh);
        let _ = GdiFlush();
        let px: Vec<u32> = std::slice::from_raw_parts(bits as *const u32, (ww * hh) as usize).to_vec();
        SelectObject(mdc, old);
        let _ = DeleteObject(bmp);
        let _ = DeleteDC(mdc);
        let at = |x: i32, y: i32| px[(y * ww + x) as usize] & 0xFFFFFF;
        let (x0, x1, y0) = ((f.left - wr.left).max(0), ww.min(f.right - wr.left), f.top - wr.top);
        let ya = y0 + (3.0 * sc) as i32;
        let yb = hb.min(y0 + bh - (3.0 * sc) as i32);
        if ok && yb > ya && x1 - x0 > 200 {
            // fundo da barra: a cor mais comum
            let mut cnt: Vec<(u32, i32)> = Vec::new();
            let mut y = ya;
            while y < yb {
                let mut x = x0;
                while x < x1 {
                    let v = at(x, y);
                    match cnt.iter_mut().find(|p| p.0 == v) {
                        Some(p) => p.1 += 1,
                        None => {
                            if cnt.len() < 256 {
                                cnt.push((v, 1));
                            }
                        }
                    }
                    x += 4;
                }
                y += 3;
            }
            let mut bg = 0u32;
            let mut best = 0;
            for c in &cnt {
                if c.1 > best {
                    best = c.1;
                    bg = c.0;
                }
            }
            // tudo preto: o app ainda não desenhou (o Discord escuro tem a barra preto puro: só o fundo não basta)
            let mut drawn = bg != 0;
            let mut y = ya;
            while y < yb && !drawn {
                let mut x = x0;
                while x < x1 && !drawn {
                    drawn = at(x, y) != 0;
                    x += 3;
                }
                y += 2;
            }
            if drawn {
                done = true;
                let pe = if G_LP_SLOT.load(Ordering::SeqCst) == 0 { pe_da_barra(&at, bg, x0, x1, y0, hh, sc) } else { None };
                let (bh, yb) = pe.map_or((bh, yb), |p| (p, y0 + p - (3.0 * sc) as i32));
                medir_desenho(i, &px, ww, hh, &at, bg, x0, x1, y0, ya, yb, pe, bh, sc);
            }
        }
    }
    if done {
        i.layout_at = if i.remedir { 0 } else { tick() | 1 };
    }
    i.remedir = false;
}
#[allow(clippy::too_many_arguments)]
fn medir_desenho(i: &mut Info, px: &[u32], ww: i32, hh: i32, at: &dyn Fn(i32, i32) -> u32, bg: u32, x0: i32, x1: i32, y0: i32, ya: i32, yb: i32, pe: Option<i32>, bh: i32, sc: f32) {
    let h = i.owner;
    // os três botões do app: os três grupos de colunas com desenho mais à direita (×, □ e —), com o mesmo passo; a
    // faixa vai até meio passo antes do centro do "—"
    let mut gr: Vec<(i32, i32)> = Vec::new(); // [começo, fim] de cada grupo, da direita para a esquerda
    let (mut ink, mut end) = (false, 0);
    let lim = x0.max(x1 - (240.0 * sc) as i32);
    // só nos 30 pt de cima: com a barra medida alta demais entrava o traço que separa a barra do conteúdo
    let yg = yb.min(y0 + (30.0 * sc) as i32);
    let mut x = x1 - 2;
    while x >= lim {
        let any = (ya..yg).any(|y| dist3(at(x, y), bg) > 40);
        if any && !ink {
            ink = true;
            end = x;
        } else if !any && ink {
            ink = false;
            gr.push((x + 1, end));
            if gr.len() == 4 {
                break;
            }
        }
        x -= 1;
    }
    let mut pr = 0.0f32;
    if gr.len() >= 3 {
        let c = |k: usize| (gr[k].0 + gr[k].1) as f32 / 2.0;
        let (c0, c1, c2) = (c(0), c(1), c(2));
        let (p1, p2) = (c0 - c1, c1 - c2);
        if (p1 - p2).abs() <= 4.0 * sc && p1 >= 24.0 * sc && p1 <= 64.0 * sc {
            pr = ((x1 as f32 - c2) + p1 / 2.0) / sc + 2.0;
            // um traço fino logo antes dos botões (o separador do Discord antes do —): a faixa cobre ele também
            if gr.len() == 4 && gr[3].1 - gr[3].0 <= (2.0 * sc) as i32 && gr[2].0 - gr[3].1 <= (24.0 * sc) as i32 {
                pr = pr.max((x1 - gr[3].0) as f32 / sc + 4.0);
            }
            // a altura pelos botões do app (o centro do desenho deles), quando a medida pela cor não acertou
            let (mut ymin, mut ymax) = (i32::MAX, -1);
            for xx in gr[2].0..=gr[0].1 {
                for y in ya..yg {
                    if dist3(at(xx, y), bg) > 40 {
                        ymin = ymin.min(y);
                        ymax = ymax.max(y);
                    }
                }
            }
            if ymax >= 0 {
                let cc = (ymin + ymax) / 2 - y0;
                let want = ((20.0 * sc) as i32).max(2 * cc + 1);
                let rf_ = if i.bar_cor != 0 { i.bar_cor } else { i.bar_h };
                let nb = if let Some(p) = pe {
                    p
                } else if rf_ >= (48.0 * sc) as i32 || (rf_ / 2 - cc).abs() > (4.0 * sc) as i32 {
                    want
                } else {
                    0
                };
                if nb != i.bar_glyph {
                    i.bar_glyph = nb;
                    if nb != 0 {
                        i.bar_h = nb;
                        // esta medida usou outra altura: repete já com a certa. O Spotify parado no outro monitor ficava
                        // recusado até ser ativado
                        i.remedir |= nb != bh;
                    }
                    place_overlay(i);
                }
            }
        }
    }
    if pr > 0.0 && (pr - i.patch_r).abs() >= 1.0 {
        i.patch_r = pr;
        *G_ULTIMO_PATCH.get() = pr;
        place_overlay(i);
    }
    // (3) sem o gancho (a barra é a página do app): o grupo de ícones que começa debaixo dos botões do Mac e termina num
    // vão de 24 pt anda para depois deles, se lá estiver vazio
    let (old_w, old_dst, old_src) = (i.chunk_w, i.chunk_dst, i.chunk_src);
    let old_seta = [i.seta_x, i.seta_y, i.seta_w, i.seta_h];
    let old_gr = [i.gr_w, i.gr_src];
    i.gr_w = 0;
    i.chunk_w = 0;
    // sem os três botões do app medidos, a faixa da direita cobriria uma largura chutada: também recusa
    let mut recusa = i.patch_r <= 0.0;
    let mut porque: i32 = if recusa { 1 } else { 0 }; // 1 botões do app não medidos, 2 desenho do app debaixo dos botões do Mac
    if G_LP_SLOT.load(Ordering::SeqCst) != 0 {
        medir_seta(i, at, &dist3, bg, x0, x1, y0, ya, yb, sc);
    } else {
        // só numa faixa de ±10 pt em volta do centro dos botões
        let cy = y0 + (lights_y(i, bh as f32 / sc) * sc) as i32;
        let (ba, bb) = (ya.max(cy - (10.0 * sc) as i32), yb.min(cy + (10.0 * sc) as i32));
        let ink = |x: i32| (ba..bb).any(|y| dist3(at(x, y), bg) > 40);
        let lights = (patch_l(i) * sc) as i32;
        let s0 = (x0 + 1..x1.min(x0 + lights)).find(|&x| ink(x)).unwrap_or(-1);
        if s0 >= 0 {
            let need = (24.0 * sc) as i32;
            let (mut e0, mut gap) = (s0, 0);
            let mut x = s0;
            while x < x1.min(x0 + (220.0 * sc) as i32) {
                if ink(x) {
                    e0 = x;
                    gap = 0;
                } else {
                    gap += 1;
                    if gap >= need {
                        break;
                    }
                }
                x += 1;
            }
            let cw = e0 - s0 + 1 + (4.0 * sc) as i32; // com uma folga em volta
            // como no Mac (medido no Chrome do Mac): o 1º item da barra ~16 pt depois do verde
            let (lx0, lp, lr) = lights_layout(i);
            let src = x0.max(s0 - (2.0 * sc) as i32);
            let dst = x0 + ((lx0 + 2.0 * lp + lr + 16.0) * sc) as i32 - (s0 - src);
            // vazio só precisa estar o que fica além do fim do grupo
            let mut livre = gap >= need && dst + cw + need / 2 < x1;
            let mut xx = dst.max(e0 + 1);
            while livre && xx < dst + cw + need / 2 {
                if ink(xx) {
                    livre = false;
                }
                xx += 1;
            }
            // a altura de verdade do grupo dentro da barra; e ele tem de acabar dentro da barra (o sino do TeamSpeak)
            let (mut gt, mut gb) = (i32::MAX, -1);
            for yy in ya..=yb.min(hh - 1) {
                if (s0..=e0).any(|xx| dist3(at(xx, yy), bg) > 40) {
                    gt = gt.min(yy);
                    gb = yy;
                }
            }
            if gb < 0 || gb >= yb {
                livre = false;
            }
            let (ta, tb) = ((y0 + 1).max(gt - (2.0 * sc) as i32), (y0 + bh).min(gb + 1 + (2.0 * sc) as i32));
            if livre && tb - ta > 0 {
                i.chunk_w = cw;
                i.chunk_h = tb - ta;
                i.chunk_src = src - x0;
                i.chunk_dst = dst - x0;
                i.chunk_top = ta - y0;
            }
        }
        // (4) a faixa NUNCA come o app: se embaixo dos botões do Mac sobra desenho do app que não andou, a janela fica com
        // a barra do próprio app (recusa). Linhas quase inteiras de desenho são traços e não contam.
        let pl = x1.min(x0 + lights);
        let sw = pl - (x0 + 2);
        let (mut px1, mut py1, mut sobra) = (0, 0, false);
        let mut y = ya;
        while y < yb && !sobra && sw > 0 {
            let (mut n, mut fora) = (0, 0);
            for x in x0 + 2..pl {
                if dist3(at(x, y), bg) > 40 {
                    n += 1;
                    let fora_do_grupo = i.chunk_w == 0 || x < x0 + i.chunk_src || x >= x0 + i.chunk_src + i.chunk_w || y < y0 + i.chunk_top || y >= y0 + i.chunk_top + i.chunk_h;
                    if fora_do_grupo {
                        if fora == 0 {
                            px1 = x - x0;
                            py1 = y - y0;
                        }
                        fora += 1;
                    }
                }
            }
            if fora > 0 && n * 10 < sw * 8 {
                sobra = true;
            }
            y += 1;
        }
        // (5) o grupo do app logo antes dos botões do Windows vai para a borda direita (só com a faixa filha)
        if i.filho && i.patch_r > 0.0 {
            let pr0 = x1 - (i.patch_r * sc) as i32;
            let need = (24.0 * sc) as i32;
            let mut e1 = -1;
            let mut x = pr0 - 1;
            while x > (x0 + lights).max(pr0 - (80.0 * sc) as i32) {
                if ink(x) {
                    e1 = x;
                    break;
                }
                x -= 1;
            }
            if e1 >= 0 {
                let (mut s1, mut gap) = (e1, 0);
                let mut x = e1;
                while x > x0 + lights + (40.0 * sc) as i32 {
                    if ink(x) {
                        s1 = x;
                        gap = 0;
                    } else {
                        gap += 1;
                        if gap >= need {
                            break;
                        }
                    }
                    x -= 1;
                }
                // (e sem pegar o grupo da esquerda, numa janela estreita: sairia desenhado duas vezes)
                let mut ok = gap >= need && e1 - s1 < (200.0 * sc) as i32 && (i.chunk_w == 0 || s1 > x0 + i.chunk_src + i.chunk_w + need);
                let (mut gt, mut gb) = (i32::MAX, -1);
                if ok {
                    for yy in ya..=yb.min(hh - 1) {
                        if (s1..=e1).any(|xx| dist3(at(xx, yy), bg) > 40) {
                            gt = gt.min(yy);
                            gb = yy;
                        }
                    }
                }
                if gb < 0 || gb >= yb {
                    ok = false;
                }
                if ok {
                    let (ta, tb) = ((y0 + 1).max(gt - (2.0 * sc) as i32), (y0 + bh).min(gb + 1 + (2.0 * sc) as i32));
                    let src = s1 - (2.0 * sc) as i32;
                    i.gr_src = src - x0;
                    i.gr_w = e1 + (2.0 * sc) as i32 + 1 - src;
                    i.gr_top = ta - y0;
                    i.gr_h = tb - ta;
                }
            }
        }
        if sobra && !recusa {
            recusa = true;
            porque = 2 | px1.min(4095) << 4 | py1.min(4095) << 16 | if i.chunk_w != 0 { 1 << 30 } else { 0 }; // e onde
        }
    }
    let mut img_mudou = false;
    if i.filho {
        // as cópias do grupo e do ˅ para a faixa filha desenhar, sem o fundo: a cor da barra vira transparente e a borda
        // suave do ícone é separada dela (alfa pela distância até o fundo)
        let copia = |v: &mut Vec<u32>, sx: i32, sy: i32, cw: i32, chh: i32| -> bool {
            let mut n: Vec<u32> = Vec::new();
            if cw > 0 && chh > 0 {
                n = vec![0u32; (cw * chh) as usize];
                let pxa = |x: i32, y: i32| px[(y.clamp(0, hh - 1) * ww + x.clamp(0, ww - 1)) as usize] & 0xFFFFFF;
                // o fundo daqui: a cor mais comum na borda do recorte
                let mut bc: Vec<u32> = Vec::new();
                for y in 0..chh {
                    let passo = if y == 0 || y == chh - 1 { 1 } else { (cw - 1).max(1) };
                    let mut x = 0;
                    while x < cw {
                        bc.push(pxa(sx + x, sy + y));
                        x += passo;
                    }
                }
                let bgc = mais_comum(&bc).unwrap_or(bg);
                let (b_r, b_g, b_b) = (((bgc >> 16) & 255) as i32, ((bgc >> 8) & 255) as i32, (bgc & 255) as i32);
                for y in 0..chh {
                    for x in 0..cw {
                        let v = pxa(sx + x, sy + y);
                        let (r, g, b) = (((v >> 16) & 255) as i32, ((v >> 8) & 255) as i32, (v & 255) as i32);
                        let d = (r - b_r).abs().max((g - b_g).abs()).max((b - b_b).abs());
                        let a = (d * 255 / 48).clamp(0, 255); // 48 de diferença no canal mais distante: opaco
                        let un = |c: i32, f: i32| (c - (255 - a) * f / 255).clamp(0, a); // pré-multiplicado
                        n[(y * cw + x) as usize] = if a != 0 { (a as u32) << 24 | (un(r, b_r) as u32) << 16 | (un(g, b_g) as u32) << 8 | un(b, b_b) as u32 } else { 0 };
                    }
                }
            }
            if n != *v {
                *v = n;
                return true;
            }
            false
        };
        img_mudou |= copia(&mut i.img_grupo, x0 + i.chunk_src, y0 + i.chunk_top, i.chunk_w, i.chunk_h);
        img_mudou |= copia(&mut i.img_seta, x0 + i.seta_x, y0 + i.seta_y, i.seta_w, i.seta_h);
        img_mudou |= copia(&mut i.img_grupo_r, x0 + i.gr_src, y0 + i.gr_top, i.gr_w, i.gr_h);
    }
    if G_LP_SLOT.load(Ordering::SeqCst) != 0 {
        recusa = false; // Chrome com o gancho: o espaço é aberto pelo próprio Chrome
        porque = 0;
    }
    // (issue #497) trocar de aba, passar o mouse num ícone ou um quadro do app no meio do desenho mudava a medida por um
    // instante e a faixa sumia e voltava (os botões do Windows piscando no Discord e no Spotify). A mudança só vale
    // repetida numa segunda medida ~1,5 s depois; e uma janela que já trocou 4 vezes fica com a barra do app.
    if i.layout_at != 0 && recusa != i.recusa {
        if i.recusa_trocas >= 4 {
            recusa = true;
        } else if i.recusa_n == 0 {
            i.recusa_n = 1;
            recusa = i.recusa;
            i.remedir = true; // confere na próxima volta do timer
        } else {
            i.recusa_n = 0;
            i.recusa_trocas = i.recusa_trocas.saturating_add(1);
        }
    } else {
        i.recusa_n = 0;
    }
    if !recusa {
        porque = 0;
    } else if porque == 0 {
        porque = 1;
    }
    unsafe {
        let _ = SetPropW(h, w!("MacJanelaRecusa"), HANDLE(if recusa { porque as isize } else { 0 } as *mut _));
    }
    let mudou_recusa = recusa != i.recusa;
    i.recusa = recusa;
    if i.chunk_w != old_w || i.chunk_dst != old_dst || i.chunk_src != old_src || [i.seta_x, i.seta_y, i.seta_w, i.seta_h] != old_seta || mudou_recusa || img_mudou || [i.gr_w, i.gr_src] != old_gr {
        place_overlay(i);
    }
}
// ---- abas horizontais com espaço para os botões do Mac (Chrome), como o Chrome do Mac. O gancho troca o ponteiro do
// BrowserFrameViewWin::GetBrowserLayoutParams na tabela virtual da classe (sem reescrever instruções do app), chama a
// original e põe na "área reservada" do começo da linha a largura dos botões do Mac. Só para as versões medidas: o
// ponteiro na tabela tem de apontar exatamente para a função e os primeiros 16 bytes dela têm de bater.
struct GanchoChromium {
    dll: &'static str,
    vt: u32,
    slot: usize,
    func: u32,
    sig: [u8; 16],
}
const G_GANCHOS: [GanchoChromium; 2] = [
    // Chrome 157.0.8103.79 (chrome.dll.pdb 57DD8BAFFD89996F4C4C44205044422E1): vftable 0x100845a0, slot 123
    GanchoChromium { dll: "chrome.dll", vt: 0x100845a0, slot: 123, func: 0x371cb40, sig: [0x48, 0x89, 0xd0, 0x0f, 0x57, 0xc0, 0x0f, 0x11, 0x42, 0x20, 0x0f, 0x11, 0x42, 0x10, 0x0f, 0x10] },
    // Chrome 158.0.8127.37, medido sem o .pdb (27/11/2026): a única função do chrome.dll com os 16 bytes da 157 está em
    // 0x3706430 e o único ponteiro para ela fica numa tabela de 144 entradas que começa em 0x103506d8, no slot 123 (o
    // mesmo da 157)
    GanchoChromium { dll: "chrome.dll", vt: 0x103506d8, slot: 123, func: 0x3706430, sig: [0x48, 0x89, 0xd0, 0x0f, 0x57, 0xc0, 0x0f, 0x11, 0x42, 0x20, 0x0f, 0x11, 0x42, 0x10, 0x0f, 0x10] },
];
#[cfg(target_arch = "x86_64")]
type LayoutParamsFn = unsafe extern "system" fn(*mut core::ffi::c_void, *mut core::ffi::c_void) -> *mut core::ffi::c_void;
#[cfg(target_arch = "x86")]
type LayoutParamsFn = unsafe extern "fastcall" fn(*mut core::ffi::c_void, *mut core::ffi::c_void) -> *mut core::ffi::c_void;
static G_LP_ORIG: AtomicIsize = AtomicIsize::new(0);
/// BrowserLayoutParams: gfx::Rect visual_client_area (0x00), leading_exclusion { SizeF content; float hpad, vpad } (0x10),
/// trailing_exclusion (0x20). Em floats: [4] largura e [5] altura do começo, [9] altura do fim.
unsafe fn layout_params_corpo(self_: *mut core::ffi::c_void, out: *mut core::ffi::c_void) -> *mut core::ffi::c_void {
    let orig: LayoutParamsFn = std::mem::transmute(G_LP_ORIG.load(Ordering::SeqCst));
    let r = orig(self_, out);
    let need = lead_w_get();
    if !out.is_null() && need > 0.0 {
        let p = out as *mut f32;
        if *p.add(4) < need {
            *p.add(4) = need;
            if *p.add(5) < *p.add(9) {
                *p.add(5) = *p.add(9);
            }
            if *p.add(5) <= 0.0 {
                *p.add(5) = 30.0;
            }
        }
    }
    r
}
#[cfg(target_arch = "x86_64")]
unsafe extern "system" fn layout_params_hook(self_: *mut core::ffi::c_void, out: *mut core::ffi::c_void) -> *mut core::ffi::c_void {
    layout_params_corpo(self_, out)
}
#[cfg(target_arch = "x86")]
unsafe extern "fastcall" fn layout_params_hook(self_: *mut core::ffi::c_void, out: *mut core::ffi::c_void) -> *mut core::ffi::c_void {
    layout_params_corpo(self_, out)
}
/// PROVA: só no Chrome de teste aberto com --wacos-teste-abas
pub fn prova_abas() -> bool {
    unsafe { GetCommandLineW().to_string().unwrap_or_default().contains("--wacos-teste-abas") }
}
/// liga (true) ou desfaz (false). true: o gancho está posto (agora ou antes)
pub fn gancho_abas(on: bool) -> bool {
    unsafe {
        let slot = G_LP_SLOT.load(Ordering::SeqCst) as *mut usize;
        if !on {
            if !slot.is_null() && *slot == layout_params_hook as *const () as usize {
                let mut old = PAGE_PROTECTION_FLAGS(0);
                if VirtualProtect(slot as *const _, std::mem::size_of::<usize>(), PAGE_READWRITE, &mut old).is_ok() {
                    std::ptr::write_volatile(slot, G_LP_ORIG.load(Ordering::SeqCst) as usize);
                    let _ = VirtualProtect(slot as *const _, std::mem::size_of::<usize>(), old, &mut old);
                }
            }
            G_LP_SLOT.store(0, Ordering::SeqCst);
            return false;
        }
        if !slot.is_null() {
            return *slot == layout_params_hook as *const () as usize;
        }
        use comum::windows::Win32::System::Diagnostics::Debug::*;
        use comum::windows::Win32::System::SystemServices::IMAGE_DOS_HEADER;
        for e in &G_GANCHOS {
            let Ok(m) = GetModuleHandleW(pc(&wz(e.dll))) else { continue };
            let base = m.0 as *mut u8;
            let dos = &*(base as *const IMAGE_DOS_HEADER);
            #[cfg(target_pointer_width = "64")]
            let size = (*(base.add(dos.e_lfanew as usize) as *const IMAGE_NT_HEADERS64)).OptionalHeader.SizeOfImage as usize;
            #[cfg(target_pointer_width = "32")]
            let size = (*(base.add(dos.e_lfanew as usize) as *const IMAGE_NT_HEADERS32)).OptionalHeader.SizeOfImage as usize;
            if e.vt as usize + (e.slot + 1) * std::mem::size_of::<usize>() > size || e.func as usize + e.sig.len() > size {
                continue;
            }
            let slot = (base.add(e.vt as usize) as *mut usize).add(e.slot);
            let func = base.add(e.func as usize);
            if *slot != func as usize || std::slice::from_raw_parts(func, 16) != e.sig {
                continue; // outra versão: não mexe
            }
            let mut old = PAGE_PROTECTION_FLAGS(0);
            if VirtualProtect(slot as *const _, std::mem::size_of::<usize>(), PAGE_READWRITE, &mut old).is_err() {
                continue;
            }
            G_LP_ORIG.store(func as isize, Ordering::SeqCst);
            std::ptr::write_volatile(slot, layout_params_hook as *const () as usize);
            let _ = VirtualProtect(slot as *const _, std::mem::size_of::<usize>(), old, &mut old);
            G_LP_SLOT.store(slot as isize, Ordering::SeqCst);
            return true;
        }
        // versão fora da tabela: não mexe (build-63, issues #529 #545 #520 #562 #564 #524). A busca automática pela
        // assinatura (02/12) casava com funções de builds nunca medidas (Brave, Chrome Beta, Helium; no Chromium 156 caiu
        // no slot 124): só versões conferidas ao vivo entram na tabela; nas outras a faixa recusa como antes
    }
    false
}

#[cfg(test)]
mod testes {
    use super::pe_da_barra;

    #[test]
    fn pe_da_barra_do_discord() {
        // barra até a linha `fim`, depois o conteúdo em toda a largura menos os 60 px da esquerda; um ícone na barra
        let mede = |fim: i32, cor: u32, icone: i32| {
            let at = move |x: i32, y: i32| if (y >= fim && x >= 60) || (y < icone && x < 30) { cor } else { 0x121214 };
            pe_da_barra(&at, 0x121214, 0, 1400, 0, 54, 1.0)
        };
        assert_eq!(mede(26, 0x222225, 18), Some(26));
        assert_eq!(mede(26, 0x1a1a1e, 18), Some(26)); // sem a borda, só o fundo do conteúdo
        assert_eq!(mede(43, 0x222225, 18), None); // barra alta: fica a medida de sempre
        assert_eq!(mede(26, 0x222225, 40), None); // um desenho atravessa a borda
    }
}
