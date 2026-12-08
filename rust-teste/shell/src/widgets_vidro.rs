//! Os widgets da mesa no Tahoe e no Golden Gate: o vidro das peças da Central de Controle, com o texto branco no claro e
//! no escuro, e a disposição dos widgets do iOS 27. Três estilos (`estilo_widgets`; vazio segue o "Estilo de ícones e
//! widgets" da Aparência): Padrão, com os detalhes coloridos; Transparente, tudo branco; Tingido, o vidro na cor de
//! destaque e tudo branco. Sequoia e Leopard continuam com o desenho de widgets.rs e widgets_novos.rs.

use super::*;

const T1: Cor = Cor { r: 1.0, g: 1.0, b: 1.0, a: 0.96 };
const T2: Cor = Cor { r: 1.0, g: 1.0, b: 1.0, a: 0.72 };
const FIO: Cor = Cor { r: 1.0, g: 1.0, b: 1.0, a: 0.18 };
/// o azul e o rosa dos títulos: mais claros que os do sistema, que somem no vidro
const AZUL_T: Cor = Cor { r: 0.62, g: 0.85, b: 1.0, a: 1.0 };
const ROSA_T: Cor = Cor { r: 1.0, g: 0.66, b: 0.74, a: 1.0 };
const AMARELO: Cor = Cor { r: 1.0, g: 0.84, b: 0.20, a: 1.0 };
const ESCURO: Cor = Cor { r: 0.16, g: 0.16, b: 0.18, a: 1.0 };
const GROSSA: DWRITE_FONT_WEIGHT = DWRITE_FONT_WEIGHT_BOLD;
const FINA: DWRITE_FONT_WEIGHT = DWRITE_FONT_WEIGHT_LIGHT;

/// padrao | transparente | tingido
pub fn estilo() -> String {
    let v = match shell::setting("estilo_widgets", "").as_str() {
        "" => ui::icon_style(),
        v => v.to_string(),
    };
    if v == "transparente" || v == "tingido" {
        v
    } else {
        "padrao".into() // o Escuro dos ícones também: o vidro já é um só
    }
}
pub fn tinta() -> Cor {
    if estilo() == "tingido" {
        // a cor de destaque escurecida: o texto por cima é sempre branco
        let a = ui::accent();
        let f = escurece(a);
        return c(a.r * f, a.g * f, a.b * f, 0.78 + reforco(claridade()) * 0.4);
    }
    // a tinta da Central um pouco mais escura: aqui o texto é pequeno e fica sempre na tela, até sobre um fundo claro
    let t = central::tahoe_tint();
    c(t.r * 0.62, t.g * 0.62, t.b * 0.62, t.a + 0.09 + reforco(claridade()))
}
/// o quanto a cor de destaque escurece no Tingido: o amarelo mais que o roxo, para o texto branco aparecer em todas
fn escurece(a: Cor) -> f32 {
    (0.34 / (0.2126 * a.r + 0.7152 * a.g + 0.0722 * a.b).max(0.01)).min(0.78)
}
/// num papel de parede claro o vidro escurece mais (até 30 %), senão o texto branco some
fn reforco(luma: f32) -> f32 {
    0.30 * ((luma - 0.55) / 0.40).clamp(0.0, 1.0)
}
/// a claridade média do papel de parede, em milésimos
static CLARIDADE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
fn claridade() -> f32 {
    CLARIDADE.load(Ordering::Relaxed) as f32 / 1000.0
}
/// lê a claridade se o papel de parede mudou (a cada minuto e quando o Windows avisa). Numa thread, e pinta se mudar
pub fn le_claridade() {
    static VISTO: Mutex<String> = Mutex::new(String::new());
    if !liquid::on() {
        return;
    }
    let le = || {
        let p = crate::menubar::papel_de_parede();
        let chave = format!("{p}|{:?}", std::fs::metadata(&p).and_then(|m| m.modified()).ok());
        if std::mem::replace(&mut *VISTO.lock().unwrap(), chave.clone()) == chave {
            return false;
        }
        // sem imagem (cor sólida): o vidro normal
        let m = ui::load_photo(&p, 64).map_or(0.0, |i| i.px.chunks_exact(4).map(|q| 0.0722 * q[0] as f32 + 0.7152 * q[1] as f32 + 0.2126 * q[2] as f32).sum::<f32>() / 255.0 / (i.px.len() / 4).max(1) as f32);
        CLARIDADE.swap((m * 1000.0) as u32, Ordering::Relaxed) != (m * 1000.0) as u32
    };
    if shell::foto() {
        le();
        return;
    }
    std::thread::spawn(move || {
        let ci = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        let mudou = le();
        if ci.is_ok() {
            unsafe { CoUninitialize() };
        }
        if mudou {
            shell::na_interface(Box::new(paint_all));
        }
    });
}
/// a cor clareada, para se destacar de um fundo da mesma cor
fn claro(x: Cor, f: f32) -> Cor {
    c(x.r + (1.0 - x.r) * f, x.g + (1.0 - x.g) * f, x.b + (1.0 - x.b) * f, x.a)
}
fn grande(h: f32) -> bool {
    h > SMALL + 1.0
}
fn medio(w_: f32) -> bool {
    w_ > SMALL + 1.0
}

/// o widget inteiro por cima do vidro; `vidro`: há vidro atrás (sem ele, um fundo cinza)
#[allow(clippy::too_many_arguments)]
pub unsafe fn desenha_vidro(dc: &Dc, br: &Br, caps: Option<&ID2D1StrokeStyle>, k: Kind, w_: f32, h: f32, vidro: bool, px: f32) {
    s().mono = estilo() != "padrao";
    let (r, rad, dark) = (rf(0.0, 0.0, w_, h), raio(k), s().dark);
    if !vidro {
        br.SetColor(&c(0.24, 0.24, 0.25, 0.92));
        dc.FillRoundedRectangle(&rr(r, rad, rad), br);
    }
    br.SetColor(&c(1.0, 1.0, 1.0, if dark { 0.03 } else { 0.06 }));
    dc.FillRoundedRectangle(&rr(r, rad, rad), br);
    match k {
        Kind::World => mundial(dc, br, caps, w_, h),
        Kind::Weather => tempo(dc, br, w_, h),
        Kind::Clock => relogio(dc, br, caps, w_, h),
        Kind::Digital => digital(dc, br, w_, h),
        Kind::Music => paint_music(dc, br, w_, h, true),
        Kind::Calendar => calendario(dc, br, w_, h),
        Kind::Sun => sol(dc, br, caps, w_, h),
        Kind::Moon => paint_moon(dc, br, w_, h, true),
        Kind::Notes => paint_notes(dc, br, w_, h, true),
        Kind::Bateria => baterias(dc, br, caps, w_, h),
        Kind::Lembretes => lembretes_v(dc, br, w_, h),
        Kind::Hoje => hoje_v(dc, br, w_, h),
        Kind::Noticias => noticias_v(dc, br, w_, h, rad),
        Kind::Foto => foto_v(dc, br, w_, h, rad),
        Kind::Sistema => sistema_v(dc, br, caps, w_, h),
        Kind::Timers => timers_v(dc, br, caps, w_, h),
        Kind::Controles => controles_v(dc, br, w_, h),
        _ => desenha(dc, br, caps, k, w_, h, true),
    }
    crate::vidro::borda_central(&dc.cast().unwrap(), r, rad, px, dark);
}
/// escurece de cima (transparente) para baixo, para o texto branco por cima de uma foto
unsafe fn sombra_embaixo(dc: &Dc, w_: f32, h: f32, rad: f32, de: f32, forca: f32) {
    if let Some(g) = gradient(dc, de, h, c(0.0, 0.0, 0.0, 0.0), c(0.0, 0.0, 0.0, forca)) {
        dc.FillRoundedRectangle(&rr(rf(0.0, 0.0, w_, h), rad, rad), &g);
    }
}

// ================= relógios
/// (mostrador, números e ponteiros, ponteiro dos segundos)
pub fn cores_relogio(noite: bool) -> (Cor, Cor, Cor) {
    if s().mono {
        (c(1.0, 1.0, 1.0, if noite { 0.10 } else { 0.22 }), WHITE, WHITE)
    } else if noite {
        (c(0.08, 0.08, 0.09, 0.80), WHITE, ORANGE)
    } else {
        (c(1.0, 1.0, 1.0, 0.96), c(0.0, 0.0, 0.0, 1.0), ORANGE)
    }
}
unsafe fn relogio(dc: &Dc, br: &Br, st: Option<&ID2D1StrokeStyle>, w_: f32, h: f32) {
    let (t, cidade) = hora_do_widget("relogio");
    let (fc, ink, seg) = cores_relogio(false);
    if grande(h) {
        face(dc, br, st, w_ / 2.0, h / 2.0, 158.0, fc, ink, seg, 40.0, true, &t, &cidade);
        return;
    }
    let cx = if medio(w_) { h / 2.0 } else { w_ / 2.0 };
    face(dc, br, st, cx, h / 2.0, 73.0, fc, ink, seg, 19.5, true, &t, &cidade);
    if medio(w_) {
        txt(dc, br, &format!("{}:{:02}", t.wHour, t.wMinute), 50.0, FINA, ESQ, rf(h + 8.0, 36.0, w_ - 12.0, 94.0), T1, true);
        txt(dc, br, &idioma::cap(&idioma::day_name(t.wDayOfWeek as i32, 0)), 14.0, FORTE, ESQ, rf(h + 10.0, 97.0, w_ - 12.0, 115.0), T1, false);
        txt(dc, br, &idioma::date(&t, 4), 13.0, MEDIA, ESQ, rf(h + 10.0, 115.0, w_ - 12.0, 133.0), T2, false);
    }
}
unsafe fn mundial(dc: &Dc, br: &Br, st: Option<&ID2D1StrokeStyle>, w_: f32, h: f32) {
    let (utc, local) = (GetSystemTime(), GetLocalTime());
    let cs = cities();
    // uma ou duas cidades: os mostradores crescem e dividem o espaço
    if cs.len() == 1 || (cs.len() == 2 && medio(w_)) {
        let colw = w_ / cs.len() as f32;
        let (cy, r) = if !grande(h) { (65.0, 47.0) } else if cs.len() == 1 { (154.0, 126.0) } else { (150.0, 72.0) };
        for (i, cz) in cs.iter().enumerate() {
            world_one(dc, br, st, cz, &utc, &local, colw * (i as f32 + 0.5), cy, r, colw, true, true);
        }
        return;
    }
    for (i, cz) in cs.iter().enumerate().take(4) {
        let (col_, lin) = ((i % 2) as f32, (i / 2) as f32);
        if grande(h) {
            world_one(dc, br, st, cz, &utc, &local, w_ / 4.0 + col_ * w_ / 2.0, 74.0 + lin * (h / 2.0 - 4.0), 50.0, w_ / 2.0, true, true);
        } else if medio(w_) {
            let colw = (w_ - 12.0) / 4.0;
            world_one(dc, br, st, cz, &utc, &local, 6.0 + colw * (i as f32 + 0.5), 60.0, 34.0, colw, true, false);
        } else if let Some(mut t) = time_in(&cz.tz, &utc) {
            // pequeno: os quatro, com as três primeiras letras da cidade dentro
            t.wMilliseconds = local.wMilliseconds;
            let (fc, ink, seg) = cores_relogio(t.wHour < 6 || t.wHour >= 18);
            let sigla = sigla(&tr(&cz.name));
            face(dc, br, st, 48.5 + col_ * (w_ - 97.0), 48.5 + lin * (h - 97.0), 33.0, fc, ink, seg, 0.0, false, &t, &sigla);
        }
    }
}
/// um ponto do contorno de um retângulo redondo (f de 0 a 1, do meio de cima, no sentido do relógio) e a direção para fora
fn no_contorno(w_: f32, h: f32, rad: f32, f: f32) -> (D2D_POINT_2F, D2D_POINT_2F) {
    let (a, b, q) = (w_ / 2.0 - rad, h / 2.0 - rad, PI * rad / 2.0);
    let mut d = f.rem_euclid(1.0) * (4.0 * (a + b) + 4.0 * q);
    let (cx, cy) = (w_ / 2.0, h / 2.0);
    // metade de cima, e os quatro cantos com o lado que vem depois de cada um
    if d <= a {
        return (pt(cx + d, 0.0), pt(0.0, -1.0));
    }
    d -= a;
    for (k, lado) in [2.0 * b, 2.0 * a, 2.0 * b, a].into_iter().enumerate() {
        let ang0 = k as f32 * PI / 2.0;
        let (kx, ky) = [(cx + a, cy - b), (cx + a, cy + b), (cx - a, cy + b), (cx - a, cy - b)][k];
        if d <= q {
            let ang = ang0 + d / rad;
            let n = pt(ang.sin(), -ang.cos());
            return (pt(kx + n.x * rad, ky + n.y * rad), n);
        }
        d -= q;
        let n = [pt(1.0, 0.0), pt(0.0, 1.0), pt(-1.0, 0.0), pt(0.0, -1.0)][k];
        if d <= lado || k == 3 {
            let d = d.min(lado);
            return (pt(kx + n.x * rad - n.y * d, ky + n.y * rad + n.x * d), n);
        }
        d -= lado;
    }
    (pt(cx, 0.0), pt(0.0, -1.0))
}
/// um trecho do traço de um número: uma reta, um quarto de elipse (o lado para onde ele vira) ou uma curva
#[derive(Clone, Copy)]
enum Tr {
    L(f32, f32),
    /// até o ponto, no sentido do relógio
    H(f32, f32),
    /// até o ponto, no sentido contrário
    A(f32, f32),
    C(f32, f32, f32, f32, f32, f32),
}
/// o caminho do meio do traço do número `n`, numa caixa de l por h: cada parte é (começo, trechos)
fn numero(n: u32, l: f32, h: f32) -> ((f32, f32), Vec<Tr>) {
    use Tr::*;
    let m = l / 2.0;
    // a altura das curvas de cima e de baixo
    let y = (m * 1.12).min(h * 0.22);
    match n {
        0 => ((0.0, y), vec![H(m, 0.0), H(l, y), L(l, h - y), H(m, h), H(0.0, h - y), L(0.0, y)]),
        1 => ((0.0, h * 0.15), vec![L(l, 0.0), L(l, h)]),
        2 => ((0.0, y), vec![H(m, 0.0), H(l, y), C(l, h * 0.50, 0.0, h * 0.62, 0.0, h), L(l, h)]),
        3 => {
            let k = h * 0.47;
            let (e, y2) = (l * 0.95, y.min(k / 2.0));
            ((l * 0.03, y2), vec![H(m, 0.0), H(e, y2), L(e, k - y2), H(m, k), L(l * 0.36, k), L(m, k), H(l, k + y), L(l, h - y), H(m, h), H(0.0, h - y)])
        }
        4 => ((l * 0.76, h), vec![L(l * 0.76, 0.0), L(0.0, h * 0.70), L(l * 1.06, h * 0.70)]),
        5 => {
            let k = h * 0.37;
            ((l * 0.94, 0.0), vec![L(l * 0.08, 0.0), L(l * 0.02, k + y * 0.75), C(l * 0.10, k + y * 0.25, l * 0.28, k, m, k), H(l, k + y), L(l, h - y), H(m, h), H(0.0, h - y)])
        }
        6 => {
            let k = h * 0.39;
            ((l * 0.97, y), vec![A(m, 0.0), A(0.0, y), L(0.0, h - y), A(m, h), A(l, h - y), L(l, k + y), A(m, k), A(0.0, k + y)])
        }
        7 => ((0.0, 0.0), vec![L(l, 0.0), C(l * 0.72, h * 0.28, l * 0.36, h * 0.62, l * 0.30, h)]),
        8 => {
            let k = h * 0.47;
            let (f, y2) = (l * 0.05, y.min(k / 2.0));
            ((m, k), vec![H(f, k - y2), L(f, y2), H(m, 0.0), H(l - f, y2), L(l - f, k - y2), H(m, k), H(l, k + y), L(l, h - y), H(m, h), H(0.0, h - y), L(0.0, k + y), H(m, k)])
        }
        _ => {
            let k = h * 0.61;
            ((l * 0.03, h - y), vec![A(m, h), A(l, h - y), L(l, y), A(m, 0.0), A(0.0, y), L(0.0, k - y), A(m, k), A(l, k - y)])
        }
    }
}
/// as larguras: (número, o 1, espaço, dois-pontos), com a hora cabendo em `larg`; `g`: a grossura do traço
fn medidas_hora(t: &str, larg: f32, alt: f32, g: f32) -> (f32, f32, f32, f32) {
    let (esp, dois) = (g * 0.72, g * 1.16);
    let n = t.chars().count() as f32;
    let uns = t.chars().filter(|x| *x == '1').count() as f32;
    let cheios = t.chars().filter(|x| x.is_ascii_digit()).count() as f32 - uns;
    let pontos = n - uns - cheios;
    // o 1 ocupa pouco mais da metade de um número
    let l = (larg - (n - 1.0) * esp - pontos * dois - (cheios + uns) * g) / (cheios + 0.5 * uns).max(1.0);
    let l = l.clamp(1.0, alt * 0.40);
    (l, l * 0.5, esp, dois)
}
/// a hora em números altos e estreitos. Não há uma SF condensada, e esticar a SF deformava as curvas e deixava os traços
/// com grossuras diferentes: aqui cada número é um traço só, da mesma grossura e com as pontas redondas
unsafe fn hora_alta(dc: &Dc, br: &Br, t: &str, r: RectF) {
    // as quinas também redondas
    static TRACO: Global<Option<ID2D1StrokeStyle>> = Global::new(None);
    if TRACO.get().is_none() {
        let props = D2D1_STROKE_STYLE_PROPERTIES { startCap: D2D1_CAP_STYLE_ROUND, endCap: D2D1_CAP_STYLE_ROUND, dashCap: D2D1_CAP_STYLE_ROUND, lineJoin: D2D1_LINE_JOIN_ROUND, ..Default::default() };
        *TRACO.get() = ui::d2d().CreateStrokeStyle(&props, None).ok().and_then(|s| s.cast().ok());
    }
    let traco = TRACO.get().clone();
    let alt = r.bottom - r.top;
    let g = alt * 0.125;
    let (l, l1, esp, dois) = medidas_hora(t, r.right - r.left, alt, g);
    let larg = |x: char| match x {
        '1' => l1 + g,
        '0'..='9' => l + g,
        _ => dois,
    };
    let total = t.chars().map(larg).sum::<f32>() + (t.chars().count() as f32 - 1.0) * esp;
    let mut x = (r.left + r.right - total) / 2.0;
    br.SetColor(&T1);
    for ch in t.chars() {
        if let Some(n) = ch.to_digit(10) {
            let (ox, oy, lg) = (x + g / 2.0, r.top + g / 2.0, if n == 1 { l1 } else { l });
            let (ini, v) = numero(n, lg, alt - g);
            let p = |a: f32, b: f32| pt(ox + a, oy + b);
            let Ok(geo) = ui::d2d().CreatePathGeometry() else { return };
            let Ok(sk) = geo.Open() else { return };
            sk.BeginFigure(p(ini.0, ini.1), D2D1_FIGURE_BEGIN_HOLLOW);
            let mut de = ini;
            for q in v {
                let mut arco = |a: f32, b: f32, s_: D2D1_SWEEP_DIRECTION| {
                    sk.AddArc(&D2D1_ARC_SEGMENT { point: p(a, b), size: D2D_SIZE_F { width: (a - de.0).abs(), height: (b - de.1).abs() }, rotationAngle: 0.0, sweepDirection: s_, arcSize: D2D1_ARC_SIZE_SMALL });
                    de = (a, b);
                };
                match q {
                    Tr::L(a, b) => {
                        sk.AddLine(p(a, b));
                        de = (a, b);
                    }
                    Tr::H(a, b) => arco(a, b, D2D1_SWEEP_DIRECTION_CLOCKWISE),
                    Tr::A(a, b) => arco(a, b, D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE),
                    Tr::C(a, b, c_, d_, e, f) => {
                        sk.AddBezier(&D2D1_BEZIER_SEGMENT { point1: p(a, b), point2: p(c_, d_), point3: p(e, f) });
                        de = (e, f);
                    }
                }
            }
            sk.EndFigure(D2D1_FIGURE_END_OPEN);
            if sk.Close().is_ok() {
                dc.DrawGeometry(&geo, br, g, traco.as_ref());
            }
        } else {
            for f in [0.33, 0.67] {
                dc.FillEllipse(&ell(pt(x + dois / 2.0, r.top + alt * f), dois / 2.0, dois / 2.0), br);
            }
        }
        x += larg(ch) + esp;
    }
}
/// os contornos dos números e dos dois-pontos, na altura 1 (a de um número reto), e o avanço de cada um
struct Numeros(Vec<(char, ID2D1PathGeometry, f32, f32)>);
/// a SF Pro variável na largura comprimida, a do relógio digital do iPhone. Não é instalada no Windows nem vem no pacote:
/// é o SF-Pro.ttf do site da Apple na pasta fontes do WacOS. Lida uma vez; sem ela, None
/// `estreita`: para as horas largas (20:08), que encostariam nos traços
fn numeros_apple(estreita: bool) -> Option<&'static Numeros> {
    static N: Global<[Option<Option<Numeros>>; 2]> = Global::new([None, None]);
    let largura = if estreita { 32.0 } else { 40.0 };
    N.get()[estreita as usize].get_or_insert_with(|| unsafe { le_numeros(&comum::install_dir().join("fontes").join("SF-Pro.ttf"), largura) }).as_ref()
}
unsafe fn le_numeros(arq: &std::path::Path, largura: f32) -> Option<Numeros> {
    if !arq.exists() {
        return None;
    }
    let f: IDWriteFactory6 = ui::dw().cast().ok()?;
    let arq = f.CreateFontFileReference(&HSTRING::from(arq.as_os_str()), None).ok()?;
    let eixo = |tag, value| DWRITE_FONT_AXIS_VALUE { axisTag: tag, value };
    let eixos = [eixo(DWRITE_FONT_AXIS_TAG_WIDTH, largura), eixo(DWRITE_FONT_AXIS_TAG_WEIGHT, 600.0), eixo(DWRITE_FONT_AXIS_TAG_OPTICAL_SIZE, 28.0)];
    let face: IDWriteFontFace = f.CreateFontFaceReference(&arq, 0, DWRITE_FONT_SIMULATIONS_NONE, &eixos).ok()?.CreateFontFace().ok()?.cast().ok()?;
    let mut fm = DWRITE_FONT_METRICS::default();
    face.GetMetrics(&mut fm);
    let cp: Vec<u32> = "0123456789:".chars().map(|x| x as u32).collect();
    let (mut ids, mut gm) = ([0u16; 11], [DWRITE_GLYPH_METRICS::default(); 11]);
    face.GetGlyphIndices(cp.as_ptr(), 11, ids.as_mut_ptr()).ok()?;
    if ids.contains(&0) {
        return None;
    }
    face.GetDesignGlyphMetrics(ids.as_ptr(), 11, gm.as_mut_ptr(), false).ok()?;
    let contorno = |i: usize, em: f32| -> Option<(ID2D1PathGeometry, RectF)> {
        let g = ui::d2d().CreatePathGeometry().ok()?;
        let sk = g.Open().ok()?;
        let simples: ID2D1SimplifiedGeometrySink = sk.cast().ok()?;
        face.GetGlyphRunOutline(em, &ids[i], None, None, 1, false, false, &simples).ok()?;
        sk.Close().ok()?;
        let r = g.GetBounds(None).ok()?;
        Some((g.cast().ok()?, r))
    };
    // o 4 é reto em cima e embaixo: a altura dele é a dos números
    let r = contorno(4, 1000.0)?.1;
    let em = 1000.0 / (r.bottom - r.top).max(1.0);
    let mut v = Vec::new();
    for (i, x) in "0123456789:".chars().enumerate() {
        let (g, r) = contorno(i, em * 100.0)?;
        // a base do número em 0,5; os dois-pontos, centrados na altura
        let y = if x == ':' { -(r.top + r.bottom) / 2.0 } else { 50.0 };
        v.push((x, g, gm[i].advanceWidth as f32 * em / fm.designUnitsPerEm.max(1) as f32, y));
    }
    Some(Numeros(v))
}
/// a hora na fonte da Apple, centrada; false: sem a fonte (ou sem um dos números)
unsafe fn hora_apple(dc: &Dc, br: &Br, t: &str, cx: f32, cy: f32, alt: f32, max: f32) -> bool {
    let monta = |estreita| {
        let n = numeros_apple(estreita)?;
        let v = t.chars().map(|x| n.0.iter().find(|y| y.0 == x)).collect::<Option<Vec<_>>>()?;
        let total: f32 = v.iter().map(|x| x.2).sum();
        Some((v, total))
    };
    let Some((v, total)) = monta(false).filter(|x| x.1 * alt <= max).or_else(|| monta(true)) else { return false };
    let alt = alt.min(max / total.max(0.01));
    let mut x = cx - total * alt / 2.0;
    let mut old = Matrix3x2::default();
    dc.GetTransform(&mut old);
    br.SetColor(&T1);
    let k = alt / 100.0;
    for (_, g, av, y) in v {
        dc.SetTransform(&mat::mul(&Matrix3x2 { M11: k, M12: 0.0, M21: 0.0, M22: k, M31: x, M32: cy + y * k }, &old));
        dc.FillGeometry(g, br, None);
        x += av * alt;
    }
    dc.SetTransform(&old);
    true
}
/// onde o raio que sai do centro (f de 0 a 1, do meio de cima, no sentido do relógio) cruza o retângulo redondo, e a
/// direção dele
fn no_raio(w_: f32, h: f32, rad: f32, f: f32) -> (D2D_POINT_2F, D2D_POINT_2F) {
    let ang = f * 2.0 * PI;
    let n = pt(ang.sin(), -ang.cos());
    let (mut a, mut b) = (0.0, w_ + h);
    for _ in 0..24 {
        let m = (a + b) / 2.0;
        let (x, y) = ((n.x * m).abs() - (w_ / 2.0 - rad), (n.y * m).abs() - (h / 2.0 - rad));
        if x.max(0.0).hypot(y.max(0.0)) + x.max(y).min(0.0) < rad {
            a = m;
        } else {
            b = m;
        }
    }
    (pt(w_ / 2.0 + n.x * a, h / 2.0 + n.y * a), n)
}
/// a sigla de uma cidade: NYC, ou as três primeiras letras
fn sigla(nome: &str) -> String {
    match nome {
        "Nova York" | "Nova Iorque" | "New York" => "NYC".into(),
        _ => nome.chars().filter(|x| x.is_alphanumeric()).take(3).collect::<String>().to_uppercase(),
    }
}
/// a diferença de horas como no widget da Apple: +3, −2, +5:30
fn diferenca(min: i64) -> String {
    let (s_, m) = (if min < 0 { "−" } else { "+" }, min.abs());
    if m % 60 == 0 { format!("{s_}{}", m / 60) } else { format!("{s_}{}:{:02}", m / 60, m % 60) }
}
/// o "Cidade Digital" do iPhone (medidas do widget de 158 pt, aqui de 170)
unsafe fn digital(dc: &Dc, br: &Br, w_: f32, h: f32) {
    let (t, cidade) = hora_do_widget("digital");
    let (hm, ampm) = hora_digital(&t);
    let (peq, gra) = (!medio(w_), grande(h));
    // um traço por segundo, virado para o centro: o de agora é o mais forte, e os de antes vão sumindo
    const M: f32 = 5.8;
    let (lw, lh, rad) = (w_ - 2.0 * M, h - 2.0 * M, raio(Kind::Digital) - M);
    let k = if gra { 1.6 } else { 1.0 };
    for i in 0..60 {
        let f = i as f32 / 60.0;
        // no médio, comprido, os raios se juntariam no meio: os traços seguem a borda
        let (p, n) = if peq || gra { no_raio(lw, lh, rad, f) } else { no_contorno(lw, lh, rad, f) };
        let idade = (t.wSecond as i32 - i).rem_euclid(60) as f32 / 59.0;
        br.SetColor(&c(1.0, 1.0, 1.0, 0.96 - 0.84 * idade));
        dc.DrawLine(pt(M + p.x, M + p.y), pt(M + p.x - n.x * 7.0 * k, M + p.y - n.y * 7.0 * k), br, 1.5 * k, None);
    }
    let dif = diferenca((minutes(&t) - minutes(&GetLocalTime())) as i64);
    if peq {
        if !cidade.is_empty() {
            txt(dc, br, &sigla(&cidade), 15.5, MEDIA, MEIO, rf(20.0, 18.0, w_ - 20.0, 40.0), T2, false);
            txt(dc, br, &dif, 15.5, MEDIA, MEIO, rf(20.0, h - 40.0, w_ - 20.0, h - 18.0), T2, false);
        }
        if !hora_apple(dc, br, &hm, w_ / 2.0, h / 2.0, 62.0, w_ - 34.0) {
            hora_alta(dc, br, &hm, rf(31.0, h / 2.0 - 29.0, w_ - 31.0, h / 2.0 + 29.0));
        }
        return;
    }
    // com espaço: AM/PM, a cidade com a diferença, o dia e a data
    let data = if cidade.is_empty() { idioma::cap(&idioma::date(&t, 0)) } else { idioma::cap(&idioma::day_name(t.wDayOfWeek as i32, 0)) };
    let cid = if cidade.is_empty() { String::new() } else { format!("{cidade} {dif}") };
    let v: Vec<&str> = [ampm.as_str(), &cid, &data].into_iter().filter(|x| !x.is_empty()).collect();
    let (sz, alt) = if gra { (19.0, 146.0) } else { (14.0, 80.0) };
    let y0 = (h - alt - sz - 14.0) / 2.0;
    if !hora_apple(dc, br, &hm, w_ / 2.0, y0 + alt / 2.0, alt, w_ - 72.0) {
        hora_alta(dc, br, &hm, rf(46.0, y0, w_ - 46.0, y0 + alt));
    }
    let y = y0 + alt + 11.0;
    txt(dc, br, &corta(&v.join(" · "), sz, MEDIA, w_ - 52.0), sz, MEDIA, MEIO, rf(20.0, y - 2.0, w_ - 20.0, y + sz + 4.0), T2, false);
}

// ================= tempo e sol
/// a cor de uma temperatura (°C) na barra dos dias
fn cor_temp(t: f32) -> Cor {
    const V: [(f32, f32, f32, f32); 6] = [(-5.0, 0.45, 0.55, 1.0), (8.0, 0.35, 0.78, 0.98), (17.0, 0.45, 0.86, 0.62), (24.0, 0.98, 0.84, 0.30), (31.0, 1.0, 0.62, 0.20), (38.0, 1.0, 0.36, 0.28)];
    let t = t.clamp(V[0].0, V[5].0);
    let i = (1..5).find(|&i| t <= V[i].0).unwrap_or(5);
    let (a, b) = (V[i - 1], V[i]);
    let f = (t - a.0) / (b.0 - a.0);
    c(a.1 + (b.1 - a.1) * f, a.2 + (b.2 - a.2) * f, a.3 + (b.3 - a.3) * f, 1.0)
}
unsafe fn cidade_e_seta(dc: &Dc, br: &Br, max: f32) {
    let nome = corta(&city(), 15.0, FORTE, max - 16.0);
    txt(dc, br, &nome, 15.0, FORTE, ESQ, rf(18.0, 14.0, 18.0 + max + 10.0, 34.0), T1, false);
    simb(dc, br, "location.fill", 0xE707, 18.0 + width(&nome, 15.0, FORTE) + 10.0, 24.5, 5.0, T1);
}
unsafe fn tempo(dc: &Dc, br: &Br, w_: f32, h: f32) {
    let wx = wx();
    let mono = s().mono;
    let deg = |v: f32| format!("{}°", tf_(v).round() as i64);
    let temp = if wx.ok { deg(wx.temp) } else { "--°".to_string() };
    let maxmin = || tr("Máx.: %ld° Mín.: %ld°").replacen("%ld", &(tf_(wx.hi).round() as i64).to_string(), 1).replacen("%ld", &(tf_(wx.lo).round() as i64).to_string(), 1);
    if !medio(w_) {
        cidade_e_seta(dc, br, w_ - 34.0);
        txt(dc, br, &temp, 46.0, FINA, ESQ, rf(15.0, 32.0, w_, 88.0), T1, true);
        if !wx.ok {
            return;
        }
        draw_icon(dc, br, icon_of(wx.code, wx.day), 28.0, 103.0, 21.0, mono);
        txt(dc, br, &corta(&condition_of(wx.code, wx.day), 12.5, FORTE, w_ - 32.0), 12.5, FORTE, ESQ, rf(18.0, 117.0, w_ - 8.0, 135.0), T1, false);
        txt(dc, br, &corta(&maxmin(), 12.5, FORTE, w_ - 30.0), 12.5, FORTE, ESQ, rf(18.0, 134.0, w_ - 8.0, 152.0), T1, false);
        return;
    }
    cidade_e_seta(dc, br, w_ - 90.0);
    txt(dc, br, &temp, 46.0, FINA, ESQ, rf(15.0, 30.0, 200.0, 86.0), T1, true);
    if !wx.ok {
        txt(dc, br, &tr("Buscando o tempo…"), 13.0, FORTE, MEIO, rf(0.0, 110.0, w_, 140.0), T2, false);
        return;
    }
    draw_icon(dc, br, icon_of(wx.code, wx.day), w_ - 30.0, 25.0, 23.0, mono);
    txt(dc, br, &condition_of(wx.code, wx.day), 13.0, FORTE, DIR, rf(120.0, 39.0, w_ - 18.0, 57.0), T1, false);
    txt(dc, br, &maxmin(), 13.0, FORTE, DIR, rf(120.0, 57.0, w_ - 18.0, 75.0), T1, false);
    let now = unix_now();
    let first = wx.hours.iter().position(|hr| hr.t > now).unwrap_or(wx.hours.len());
    let pitch = (w_ - 24.0) / 6.0;
    for (i, hr) in wx.hours[first..].iter().take(6).enumerate() {
        let cx = 12.0 + pitch * (i as f32 + 0.5);
        txt(dc, br, &format!("{}h", local_minute_of_day(hr.t, wx.utc_offset) / 60), 11.5, FORTE, MEIO, rf(cx - 30.0, 90.0, cx + 30.0, 106.0), T2, false);
        draw_icon(dc, br, icon_of(hr.code, hr.day), cx, 122.0, 22.0, mono);
        txt(dc, br, &deg(hr.temp), 14.0, FORTE, MEIO, rf(cx - 30.0, 138.0, cx + 30.0, 156.0), T1, false);
    }
    if !grande(h) {
        return;
    }
    // os próximos dias: a mínima, a barra dentro da faixa da semana e a máxima
    let dias = &wx.dias[wx.dias.len().min(1)..];
    let (lo, hi) = dias.iter().fold((f32::MAX, f32::MIN), |m, d| (m.0.min(d.lo), m.1.max(d.hi)));
    for (i, d) in dias.iter().take(5).enumerate() {
        let y = 168.0 + i as f32 * 35.0;
        let cy = y + 17.5;
        br.SetColor(&FIO);
        dc.DrawLine(pt(18.0, y), pt(w_ - 18.0, y), br, 1.0, None);
        let dow = (((d.t as i64 + wx.utc_offset as i64).div_euclid(86400) + 4).rem_euclid(7)) as i32; // 1/1/1970: quinta
        txt(dc, br, idioma::cap(&weekday_short(dow)).trim_end_matches('.'), 14.5, FORTE, ESQ, rf(18.0, y, 90.0, y + 35.0), T1, false);
        draw_icon(dc, br, icon_of(d.code, true), 104.0, cy, 21.0, mono);
        txt(dc, br, &deg(d.lo), 14.5, FORTE, DIR, rf(120.0, y, 168.0, y + 35.0), T2, false);
        txt(dc, br, &deg(d.hi), 14.5, FORTE, DIR, rf(w_ - 70.0, y, w_ - 18.0, y + 35.0), T1, false);
        let (x0, x1) = (180.0, w_ - 62.0);
        br.SetColor(&FIO);
        dc.FillRoundedRectangle(&rr(rf(x0, cy - 2.5, x1, cy + 2.5), 2.5, 2.5), br);
        let x = |t: f32| x0 + (x1 - x0) * (t - lo) / (hi - lo).max(1.0);
        let b = rf(x(d.lo), cy - 2.5, x(d.hi).max(x(d.lo) + 5.0), cy + 2.5);
        let (ca, cb) = if mono { (WHITE, WHITE) } else { (cor_temp(d.lo), cor_temp(d.hi)) };
        if let Some(g) = gradient(dc, 0.0, 1.0, ca, cb) {
            g.SetStartPoint(pt(b.left, 0.0));
            g.SetEndPoint(pt(b.right, 0.0));
            dc.FillRoundedRectangle(&rr(b, 2.5, 2.5), &g);
        }
    }
}
unsafe fn sol(dc: &Dc, br: &Br, st: Option<&ID2D1StrokeStyle>, w_: f32, h: f32) {
    let wx = wx();
    let now = unix_now();
    let (poe, ev, outro) = if !wx.ok {
        (false, 0.0, 0.0)
    } else if now < wx.sunrise[0] {
        (false, wx.sunrise[0], wx.sunset[0])
    } else if now < wx.sunset[0] {
        (true, wx.sunset[0], wx.sunrise[1])
    } else {
        (false, wx.sunrise[1], wx.sunset[1])
    };
    let brilho = tom(AMARELO);
    sun(dc, br, st, 25.0, 24.0, 14.0, brilho);
    let titulo = tr(if poe { "PÔR DO SOL" } else { "NASCER DO SOL" });
    txt(dc, br, &corta(&titulo, 11.5, FORTE, w_ - 48.0), 11.5, FORTE, ESQ, rf(37.0, 15.0, w_, 33.0), T2, false);
    txt(dc, br, &if wx.ok { hour_min(ev, wx.utc_offset) } else { "--:--".into() }, 38.0, FINA, ESQ, rf(16.0, 32.0, w_, 78.0), T1, true);
    // a curva do dia: meia-noite embaixo, meio-dia em cima; o horizonte passa no nascer do sol
    let (cy, a) = (108.0f32, 18.0f32);
    let y_of = |u: f32| cy + a * (2.0 * PI * u).cos();
    let horizonte = if wx.ok { y_of(local_minute_of_day(wx.sunrise[0], wx.utc_offset) as f32 / 1440.0) } else { cy };
    let Ok(p) = ui::d2d().CreatePathGeometry() else { return };
    let Ok(sk) = p.Open() else { return };
    sk.BeginFigure(pt(1.0, y_of(0.0)), D2D1_FIGURE_BEGIN_HOLLOW);
    for i in 1..=96 {
        sk.AddLine(pt(1.0 + (w_ - 2.0) * i as f32 / 96.0, y_of(i as f32 / 96.0)));
    }
    sk.EndFigure(D2D1_FIGURE_END_OPEN);
    let _ = sk.Close();
    for (clip, forca) in [(rf(0.0, horizonte, w_, h), 0.30), (rf(0.0, 0.0, w_, horizonte), 0.90)] {
        dc.PushAxisAlignedClip(&clip, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
        br.SetColor(&c(1.0, 1.0, 1.0, forca));
        dc.DrawGeometry(&p, br, 2.5, st);
        dc.PopAxisAlignedClip();
    }
    br.SetColor(&c(1.0, 1.0, 1.0, 0.40));
    dc.DrawLine(pt(1.0, horizonte), pt(w_ - 1.0, horizonte), br, 1.0, None);
    if !wx.ok {
        return;
    }
    let u = local_minute_of_day(now, wx.utc_offset) as f32 / 1440.0;
    let (x, y) = (w_ * u, y_of(u));
    // acima do horizonte o sol brilha; embaixo, só o ponto
    let luz = if y <= horizonte { 1.0 } else { 0.35 };
    for (r, al) in [(15.0, 0.08), (11.5, 0.14), (8.5, 0.28)] {
        br.SetColor(&c(brilho.r, brilho.g, brilho.b, al * luz));
        dc.FillEllipse(&ell(pt(x, y), r, r), br);
    }
    br.SetColor(&WHITE);
    dc.FillEllipse(&ell(pt(x, y), 5.5, 5.5), br);
    let baixo = format!("{}{}", tr(if poe { "Nascer do sol: " } else { "Pôr do sol: " }), hour_min(outro, wx.utc_offset));
    txt(dc, br, &corta(&baixo, 12.0, FORTE, w_ - 30.0), 12.0, FORTE, ESQ, rf(18.0, 136.0, w_ - 8.0, 154.0), T1, false);
}

// ================= calendário e hoje
unsafe fn calendario(dc: &Dc, br: &Br, w_: f32, h: f32) {
    let t = GetLocalTime();
    let k = if grande(h) { 2.0 } else { 1.0 };
    let lado = medio(w_) && !grande(h);
    let ox = if lado { w_ - SMALL - 4.0 } else { (w_ - SMALL * k) / 2.0 };
    if lado {
        txt(dc, br, &idioma::cap(&idioma::day_name(t.wDayOfWeek as i32, 0)), 14.0, GROSSA, ESQ, rf(19.0, 15.0, ox, 34.0), vermelho(true), false);
        txt(dc, br, &t.wDay.to_string(), 78.0, FINA, ESQ, rf(14.0, 30.0, ox, 124.0), T1, true);
    }
    // no branco, o dia de hoje é uma bola branca com o número escuro
    let (bola, num) = if s().mono { (WHITE, ESCURO) } else { (RED, WHITE) };
    mes(dc, br, ox, 0.0, k, true, [vermelho(true), bola, num]);
}
/// um evento: um bloco da cor dele, com a barra ao lado; o de dia inteiro é uma cápsula
unsafe fn evento(dc: &Dc, br: &Br, r: RectF, e: &Evento, quando: &str) {
    let cor = tom(cor_evento(e.cor));
    let cy = (r.top + r.bottom) / 2.0;
    if e.dia {
        let p = rf(r.left, cy - 11.0, r.right, cy + 11.0);
        br.SetColor(&c(cor.r, cor.g, cor.b, if s().mono { 0.28 } else { 0.75 }));
        dc.FillRoundedRectangle(&rr(p, 11.0, 11.0), br);
        simb(dc, br, "calendar", 0xE787, p.left + 12.0, cy, 5.5, WHITE);
        txt(dc, br, &corta(&e.titulo, 12.0, FORTE, p.right - p.left - 32.0), 12.0, FORTE, ESQ, rf(p.left + 22.0, p.top, p.right - 4.0, p.bottom - 1.0), WHITE, false);
        return;
    }
    // uma base escura por baixo: o evento azul sumia sobre um papel de parede azul
    let cl = c(cor.r * 0.45, cor.g * 0.45, cor.b * 0.45, 0.50);
    br.SetColor(&if s().mono { c(1.0, 1.0, 1.0, 0.16) } else { cl });
    dc.FillRoundedRectangle(&rr(r, 8.0, 8.0), br);
    br.SetColor(&claro(cor, 0.30));
    dc.FillRoundedRectangle(&rr(rf(r.left + 4.0, r.top + 5.0, r.left + 7.0, r.bottom - 5.0), 1.5, 1.5), br);
    let (x, x1) = (r.left + 12.0, r.right - 4.0);
    txt(dc, br, &corta(&e.titulo, 12.5, GROSSA, x1 - x), 12.5, GROSSA, ESQ, rf(x, cy - 16.0, x1 + 4.0, cy + 1.0), T1, false);
    txt(dc, br, &corta(quando, 11.0, MEDIA, x1 - x), 11.0, MEDIA, ESQ, rf(x, cy - 1.0, x1 + 4.0, cy + 15.0), T1, false);
}
/// os eventos de um dia a partir de (x0, y0), até `n`; devolve quantos ficaram de fora
#[allow(clippy::too_many_arguments)]
unsafe fn eventos_do_dia(dc: &Dc, br: &Br, dia: i64, x0: f32, x1: f32, y0: f32, n: usize) -> usize {
    let v: Vec<&Evento> = d().eventos.iter().filter(|e| no_dia(e, dia)).collect();
    if v.is_empty() {
        txt(dc, br, &corta(&tr("Sem eventos"), 13.0, MEDIA, x1 - x0), 13.0, MEDIA, ESQ, rf(x0, y0, x1, y0 + 24.0), T2, false);
    }
    for (i, e) in v.iter().take(n).enumerate() {
        let y = y0 + i as f32 * 40.0;
        let hora = |m: i64| hora_em(&from_min(m), false, true, shell::hora12());
        // que começou ontem ou acaba amanhã: só o lado que é deste dia
        let q = format!("{} – {}", if e.ini >= dia { hora(e.ini) } else { "…".into() }, if e.fim <= dia_seguinte(dia) { hora(e.fim) } else { "…".into() });
        evento(dc, br, rf(x0, y, x1, y + 37.0), e, &q);
    }
    v.len().saturating_sub(n)
}
unsafe fn resto(dc: &Dc, br: &Br, n: usize, x1: f32, y: f32) {
    if n > 0 {
        txt(dc, br, &format!("+{n}"), 12.0, FORTE, DIR, rf(x1 - 50.0, y, x1, y + 18.0), T2, false);
    }
}
unsafe fn hoje_v(dc: &Dc, br: &Br, w_: f32, h: f32) {
    let t = GetLocalTime();
    let agora = now_min();
    let hj = day_start(agora);
    let amanha = dia_seguinte(hj);
    let (med, gra) = (medio(w_), grande(h));
    let meio = if med && !gra { w_ / 2.0 - 6.0 } else { w_ - 18.0 };
    let larg_dia = if gra { 200.0 } else { meio - 18.0 };
    txt(dc, br, &corta(&idioma::cap(&idioma::day_name(t.wDayOfWeek as i32, 0)), 13.0, GROSSA, larg_dia), 13.0, GROSSA, ESQ, rf(18.0, 14.0, 18.0 + larg_dia + 6.0, 32.0), vermelho(true), false);
    txt(dc, br, &t.wDay.to_string(), 36.0, DWRITE_FONT_WEIGHT_NORMAL, ESQ, rf(16.0, 28.0, meio, 72.0), T1, true);
    if !med {
        // pequeno: os dois próximos, mesmo que sejam de outro dia
        if d().eventos.is_empty() {
            txt(dc, br, &corta(&tr("Sem eventos"), 13.0, MEDIA, meio - 18.0), 13.0, MEDIA, ESQ, rf(18.0, 78.0, meio, 102.0), T2, false);
        }
        for (i, e) in d().eventos.iter().take(2).enumerate() {
            let y = 75.0 + i as f32 * 40.0;
            evento(dc, br, rf(14.0, y, w_ - 14.0, y + 37.0), e, &quando(e.ini.max(hj), agora, e.ini >= hj));
        }
        return;
    }
    if !gra {
        let x = w_ / 2.0 + 6.0;
        let n = eventos_do_dia(dc, br, hj, 16.0, meio, 75.0, 2);
        resto(dc, br, n, meio, 42.0);
        txt(dc, br, &corta(&tr("Amanhã"), 13.0, GROSSA, w_ - x - 50.0), 13.0, GROSSA, ESQ, rf(x + 2.0, 14.0, w_ - 18.0, 32.0), T2, false);
        let n = eventos_do_dia(dc, br, amanha, x, w_ - 16.0, 35.0, 3);
        resto(dc, br, n, w_ - 18.0, 14.0);
        return;
    }
    let n = eventos_do_dia(dc, br, hj, 16.0, w_ - 16.0, 76.0, 3);
    resto(dc, br, n, w_ - 18.0, 44.0);
    txt(dc, br, &tr("Amanhã"), 13.0, GROSSA, ESQ, rf(18.0, 201.0, w_ - 70.0, 219.0), T2, false);
    let n = eventos_do_dia(dc, br, amanha, 16.0, w_ - 16.0, 223.0, 3);
    resto(dc, br, n, w_ - 18.0, 201.0);
}

// ================= lembretes
pub fn linhas_lembretes_v(w_: f32, h: f32) -> (f32, f32, f32, usize) {
    if grande(h) {
        (18.0, 78.0, 38.0, 7)
    } else if medio(w_) {
        (122.0, 13.0, 36.0, 4)
    } else {
        (17.0, 56.0, 33.0, 3)
    }
}
unsafe fn lembretes_v(dc: &Dc, br: &Br, w_: f32, h: f32) {
    let dd = d();
    let (x0, y0, passo, n) = linhas_lembretes_v(w_, h);
    let azul = tom(AZUL_T);
    let botao = |x: f32, y: f32| {
        br.SetColor(&if s().mono { WHITE } else { AZUL });
        dc.FillEllipse(&ell(pt(x, y), 17.0, 17.0), br);
        simb(dc, br, "list.bullet", 0xE8FD, x, y, 8.5, if s().mono { ESCURO } else { WHITE });
    };
    let total = dd.lembretes.iter().filter(|l| l.id != dd.feito).count().to_string();
    let nome = |max: f32, sz: f32| corta(&tr("Lembretes"), sz, GROSSA, max);
    if grande(h) {
        txt(dc, br, &total, 34.0, FORTE, ESQ, rf(18.0, 8.0, 120.0, 48.0), T1, true);
        txt(dc, br, &nome(w_ - 90.0, 15.0), 15.0, GROSSA, ESQ, rf(18.0, 46.0, w_ - 60.0, 66.0), azul, false);
        botao(w_ - 35.0, 35.0);
        br.SetColor(&FIO);
        dc.DrawLine(pt(18.0, 74.0), pt(w_ - 18.0, 74.0), br, 1.0, None);
    } else if medio(w_) {
        botao(35.0, 35.0);
        txt(dc, br, &total, 34.0, FORTE, ESQ, rf(18.0, 92.0, x0 - 8.0, 134.0), T1, true);
        txt(dc, br, &nome(x0 - 28.0, 14.5), 14.5, GROSSA, ESQ, rf(18.0, 133.0, x0 - 4.0, 153.0), azul, false);
    } else {
        txt(dc, br, &nome(w_ - 76.0, 15.0), 15.0, GROSSA, ESQ, rf(18.0, 17.0, w_ - 50.0, 39.0), azul, false);
        txt(dc, br, &total, 28.0, FORTE, DIR, rf(w_ - 70.0, 10.0, w_ - 18.0, 46.0), T1, true);
    }
    if dd.lembretes.is_empty() {
        bloco_meio(dc, br, &tr("Nenhum Lembrete"), rf(if medio(w_) && !grande(h) { x0 } else { 10.0 }, h / 2.0 - 8.0, w_ - 10.0, h / 2.0 + 30.0), T2);
        return;
    }
    let agora = now_min();
    for (i, l) in dd.lembretes.iter().take(n).enumerate() {
        let y = y0 + i as f32 * passo;
        let cy = y + passo / 2.0;
        let cor = tom(cor_lista(l.cor));
        let feito = l.id == dd.feito;
        br.SetColor(&if feito { cor } else { c(1.0, 1.0, 1.0, 0.62) });
        dc.DrawEllipse(&ell(pt(x0 + 9.0, cy), 7.8, 7.8), br, 1.5, None);
        if feito {
            dc.FillEllipse(&ell(pt(x0 + 9.0, cy), 5.2, 5.2), br);
        }
        let (tx, dir) = (x0 + 25.0, w_ - 16.0);
        let sz = if medio(w_) { 13.5 } else { 12.5 };
        let t = corta(&l.titulo, sz, MEDIA, dir - tx);
        let cl = if feito { T2 } else { T1 };
        if l.data == 0 {
            txt(dc, br, &t, sz, MEDIA, ESQ, rf(tx, cy - 9.0, dir + 4.0, cy + 9.0), cl, false);
        } else {
            txt(dc, br, &t, sz, MEDIA, ESQ, rf(tx, cy - 16.0, dir + 4.0, cy + 1.0), cl, false);
            let q = corta(&quando(l.data, agora, true), 11.0, MEDIA, dir - tx);
            txt(dc, br, &q, 11.0, MEDIA, ESQ, rf(tx, cy, dir + 4.0, cy + 14.0), if l.data < agora && !feito { vermelho(true) } else { T2 }, false);
        }
        if i + 1 < n.min(dd.lembretes.len()) {
            br.SetColor(&FIO);
            dc.DrawLine(pt(tx, y + passo), pt(dir, y + passo), br, 1.0, None);
        }
    }
}

// ================= baterias
unsafe fn baterias(dc: &Dc, br: &Br, caps: Option<&ID2D1StrokeStyle>, w_: f32, h: f32) {
    let v = &d().baterias;
    let cor = |n: i32, carga: bool| tom(if n <= 20 && !carga { vermelho(true) } else { VERDE });
    if v.is_empty() || (medio(w_) && !grande(h)) {
        bateria(dc, br, caps, w_, h, true);
        return;
    }
    if grande(h) {
        // lista: o símbolo, o nome, a porcentagem e a pilha
        for (i, (nome, n, carga, sy)) in v.iter().take(6).enumerate() {
            let y = 14.0 + i as f32 * 54.5;
            let cy = y + 27.0;
            if i > 0 {
                br.SetColor(&FIO);
                dc.DrawLine(pt(62.0, y), pt(w_ - 18.0, y), br, 1.0, None);
            }
            simb(dc, br, sy, 0xE702, 36.0, cy, 14.0, T1);
            txt(dc, br, &corta(nome, 15.0, FORTE, w_ - 178.0), 15.0, FORTE, ESQ, rf(62.0, y, w_ - 112.0, y + 54.0), T1, false);
            txt(dc, br, &format!("{n}%"), 15.0, MEDIA, DIR, rf(w_ - 124.0, y, w_ - 60.0, y + 54.0), T2, false);
            let b = rf(w_ - 52.0, cy - 7.5, w_ - 22.0, cy + 7.5);
            br.SetColor(&c(1.0, 1.0, 1.0, 0.55));
            dc.DrawRoundedRectangle(&rr(b, 4.5, 4.5), br, 1.2, None);
            dc.FillRoundedRectangle(&rr(rf(b.right + 1.5, cy - 2.8, b.right + 3.5, cy + 2.8), 1.0, 1.0), br);
            br.SetColor(&cor(*n, *carga));
            dc.FillRoundedRectangle(&rr(rf(b.left + 2.2, b.top + 2.2, b.left + 2.2 + (b.right - b.left - 4.4) * (*n as f32 / 100.0).max(0.08), b.bottom - 2.2), 2.6, 2.6), br);
            if *carga {
                simb(dc, br, "bolt.fill", 0xE945, (b.left + b.right) / 2.0, cy, 5.5, if s().mono { ESCURO } else { WHITE });
            }
        }
        return;
    }
    if let [(_, n, carga, sy)] = v.as_slice() {
        // um aparelho só: o anel dele e a porcentagem grande
        anel(dc, br, caps, 49.0, 49.0, 27.0, 6.5, *n as f32 / 100.0, cor(*n, *carga), FIO);
        simb(dc, br, sy, 0xE702, 49.0, 49.0, 11.5, T1);
        if *carga {
            simb(dc, br, "bolt.fill", 0xE945, 49.0, 22.0, 6.5, T1);
        }
        txt(dc, br, &format!("{n}%"), 48.0, FINA, ESQ, rf(16.0, 98.0, w_, 156.0), T1, true);
        return;
    }
    bateria(dc, br, caps, w_, h, true);
}

// ================= sistema, timers e controles
/// o laranja dos timers: mais claro que o do sistema, que some no vidro
const LARANJA_T: Cor = Cor { r: 1.0, g: 0.80, b: 0.48, a: 1.0 };
const TRILHO: Cor = Cor { r: 1.0, g: 1.0, b: 1.0, a: 0.20 };
unsafe fn sistema_v(dc: &Dc, br: &Br, caps: Option<&ID2D1StrokeStyle>, w_: f32, h: f32) {
    let dd = d();
    let v = [("CPU".to_string(), dd.cpu as f32 / 100.0, tom(AZUL), "proprio.cpu"), (tr("Memória"), dd.mem as f32 / 100.0, tom(VERDE), "proprio.memoria"), (tr("Disco"), disco_uso(), tom(ORANGE), "internaldrive.fill")];
    if !medio(w_) {
        // pequeno: os três anéis, um dentro do outro, e os números embaixo
        for (i, x) in v.iter().enumerate() {
            anel(dc, br, caps, w_ / 2.0, 55.0, 37.0 - i as f32 * 9.5, 6.0, x.1, x.2, TRILHO);
        }
        for (i, x) in v.iter().enumerate() {
            let y = 100.0 + i as f32 * 18.0;
            simb(dc, br, x.3, 0xE950, 25.0, y + 8.5, 6.5, claro(x.2, 0.4));
            txt(dc, br, &corta(&x.0, 12.0, MEDIA, 76.0), 12.0, MEDIA, ESQ, rf(38.0, y, 118.0, y + 17.0), T2, false);
            txt(dc, br, &format!("{:.0}%", x.1 * 100.0), 12.0, FORTE, DIR, rf(100.0, y, w_ - 18.0, y + 17.0), T1, false);
        }
        return;
    }
    // como as Baterias do Mac: o ícone no anel e a porcentagem embaixo
    let passo = (w_ - 20.0) / 3.0;
    for (i, x) in v.iter().enumerate() {
        let cx = 10.0 + passo * (i as f32 + 0.5);
        anel(dc, br, caps, cx, 51.0, 30.0, 5.5, x.1, x.2, TRILHO);
        simb(dc, br, x.3, 0xE950, cx, 51.0, 12.5, T1);
        txt(dc, br, &format!("{:.0}%", x.1 * 100.0), 28.0, FINA, MEIO, rf(cx - 50.0, 88.0, cx + 50.0, 124.0), T1, true);
        txt(dc, br, &corta(&x.0, 12.0, FORTE, passo - 8.0), 12.0, FORTE, MEIO, rf(cx - passo / 2.0, 124.0, cx + passo / 2.0, 142.0), T2, false);
    }
    if grande(h) {
        for (i, (a, b)) in linhas_sistema().iter().enumerate() {
            let y = 168.0 + i as f32 * 34.0;
            br.SetColor(&FIO);
            dc.DrawLine(pt(20.0, y), pt(w_ - 20.0, y), br, 1.0, None);
            txt(dc, br, a, 14.0, MEDIA, ESQ, rf(20.0, y, w_ - 130.0, y + 34.0), T2, false);
            txt(dc, br, b, 14.0, FORTE, DIR, rf(w_ - 160.0, y, w_ - 20.0, y + 34.0), T1, false);
        }
    }
}
unsafe fn timers_v(dc: &Dc, br: &Br, caps: Option<&ID2D1StrokeStyle>, w_: f32, h: f32) {
    let (total, resta) = if d().exemplo { (300000.0, 200000.0) } else { ilha::timer_estado() };
    let (b, r) = botoes_timer(w_, h);
    let cor = tom(LARANJA_T);
    let com = |a: f32| c(cor.r, cor.g, cor.b, a);
    for (p, m) in b.iter().zip(MINUTOS) {
        let anda = resta > 0.0 && (total - m as f64 * 60000.0).abs() < 1.0;
        br.SetColor(&com(if anda { 0.20 } else { 0.10 }));
        dc.FillEllipse(&ell(*p, r, r), br);
        // parado: o anel inteiro, fino; andando: o arco que esvazia e o tempo que falta
        anel(dc, br, caps, p.x, p.y, r - 1.5, if anda { 3.0 } else { 1.5 }, if anda { (resta / total) as f32 } else { 0.0 }, cor, com(if anda { 0.25 } else { 0.65 }));
        if anda {
            let seg = (resta / 1000.0).ceil() as u32;
            txt(dc, br, &format!("{}:{:02}", seg / 60, seg % 60), 17.0, MEDIA, MEIO, rf(p.x - r, p.y - 12.0, p.x + r, p.y + 12.0), T1, true);
            continue;
        }
        txt(dc, br, &m.to_string(), 28.0, FINA, MEIO, rf(p.x - r, p.y - 24.0, p.x + r, p.y + 10.0), T1, true);
        txt(dc, br, "min", 10.5, FORTE, MEIO, rf(p.x - r, p.y + 7.0, p.x + r, p.y + 22.0), T2, false);
    }
}
/// o trilho dentro da área do volume, entre os dois alto-falantes
pub fn trilho_volume(r: &RectF) -> (f32, f32) {
    (r.left + 24.0, r.right - 28.0)
}
unsafe fn controles_v(dc: &Dc, br: &Br, w_: f32, h: f32) {
    let dd = d();
    let [v, m, b] = pecas_controles(w_, h);
    let vol = if dd.mudo { 0.0 } else { dd.vol.clamp(0.0, 1.0) };
    // o Som da Central: o título, o trilho fino com o botão e um alto-falante em cada ponta
    txt(dc, br, &tr("Som"), 14.0, FORTE, ESQ, rf(v.left + 2.0, 15.0, w_ - 18.0, 35.0), T1, false);
    let (x0, x1) = trilho_volume(&v);
    let cy = (v.top + v.bottom) / 2.0;
    simb(dc, br, "speaker.fill", 0xE74F, v.left + 8.0, cy, 6.5, T1);
    simb(dc, br, "speaker.wave.3.fill", 0xE767, v.right - 10.0, cy, 8.5, T1);
    // o botão de 20 por 14 fica dentro do trilho nas duas pontas
    let kx = x0 + 10.0 + vol * (x1 - x0 - 20.0);
    br.SetColor(&c(1.0, 1.0, 1.0, 0.28));
    dc.FillRoundedRectangle(&rr(rf(x0, cy - 2.5, x1, cy + 2.5), 2.5, 2.5), br);
    br.SetColor(&WHITE);
    dc.FillRoundedRectangle(&rr(rf(x0, cy - 2.5, kx, cy + 2.5), 2.5, 2.5), br);
    for g in [3.0, 2.0, 1.0] {
        br.SetColor(&c(0.0, 0.0, 0.0, 0.12 / (g + 1.0)));
        dc.FillRoundedRectangle(&rr(rf(kx - 10.0 - g, cy - 6.0 - g, kx + 10.0 + g, cy + 8.0 + g), 7.0 + g, 7.0 + g), br);
    }
    br.SetColor(&WHITE);
    dc.FillRoundedRectangle(&rr(rf(kx - 10.0, cy - 7.0, kx + 10.0, cy + 7.0), 7.0, 7.0), br);
    let on = dd.radio == 1;
    for (r, sy, fb, aceso, cor, nome) in [(m, "speaker.slash.fill", 0xE74F, dd.mudo, RED, "Mudo"), (b, "proprio.bluetooth", 0xE702, on, AZUL, "Bluetooth")] {
        // como na Central: aceso é branco, com o símbolo na cor
        let rad = (r.bottom - r.top) / 2.0;
        let (cx, cy, raio_b) = (r.left + rad, r.top + rad, if medio(w_) { rad - 9.0 } else { rad });
        if medio(w_) {
            br.SetColor(&c(1.0, 1.0, 1.0, 0.12));
            dc.FillRoundedRectangle(&rr(r, rad, rad), br);
        }
        br.SetColor(&if aceso { c(1.0, 1.0, 1.0, 0.98) } else { TRILHO });
        dc.FillEllipse(&ell(pt(cx, cy), raio_b, raio_b), br);
        let q = if nome == "Bluetooth" { 0.58 } else { 0.42 };
        // sem Bluetooth no PC: apagado
        let cl = if aceso && s().mono { ESCURO } else if aceso { cor } else if nome == "Bluetooth" && dd.radio < 0 { T2 } else { T1 };
        simb(dc, br, sy, fb, cx, cy, raio_b * q, cl);
        if medio(w_) {
            let x = cx + raio_b + 9.0;
            txt(dc, br, &corta(&tr(nome), 13.0, FORTE, r.right - x - 10.0), 13.0, FORTE, ESQ, rf(x, cy - 17.0, r.right - 8.0, cy + 1.0), T1, false);
            txt(dc, br, &corta(&tr(if aceso { "Ligado" } else { "Desligado" }), 11.0, MEDIA, r.right - x - 10.0), 11.0, MEDIA, ESQ, rf(x, cy, r.right - 8.0, cy + 16.0), T2, false);
        }
    }
}

// ================= notícias e foto
pub fn casas_noticias_v(w_: f32, h: f32) -> Vec<RectF> {
    if grande(h) {
        return (0..4).map(|i| 42.0 + i as f32 * 76.0).map(|y| rf(18.0, y, w_ - 18.0, y + 76.0)).collect();
    }
    if medio(w_) {
        return (0..2).map(|i| 38.0 + i as f32 * 60.0).map(|y| rf(18.0, y, w_ - 18.0, y + 60.0)).collect();
    }
    vec![rf(0.0, 0.0, w_, h)]
}
unsafe fn noticias_v(dc: &Dc, br: &Br, w_: f32, h: f32, rad: f32) {
    let dd = d();
    let peq = !medio(w_);
    let com_foto = peq && dd.noticias.first().and_then(|n| n.foto.as_ref()).is_some_and(|i| imagem(dc, i, rf(0.0, 0.0, w_, h), rad));
    if com_foto {
        br.SetColor(&c(0.0, 0.0, 0.0, 0.22));
        dc.FillRoundedRectangle(&rr(rf(0.0, 0.0, w_, h), rad, rad), br);
        sombra_embaixo(dc, w_, h, rad, h * 0.25, 0.70);
    }
    let nome = if dd.exemplo { tr("Notícias") } else { fonte().1 };
    txt(dc, br, &corta(&nome, 15.0, GROSSA, w_ - 36.0), 15.0, GROSSA, ESQ, rf(18.0, 13.0, w_ - 10.0, 35.0), if com_foto { WHITE } else { tom(ROSA_T) }, false);
    if dd.noticias.is_empty() {
        bloco_meio(dc, br, &tr(if dd.not_erro { "Não foi possível carregar as notícias" } else { "Carregando…" }), rf(14.0, h / 2.0 - 8.0, w_ - 14.0, h / 2.0 + 40.0), T2);
        return;
    }
    for (i, (r, n)) in casas_noticias_v(w_, h).into_iter().zip(&dd.noticias).enumerate() {
        if peq {
            // embaixo, por cima da foto; sem foto, logo depois do título
            let t = if com_foto { rf(18.0, h - 84.0, w_ - 14.0, h - 16.0) } else { rf(18.0, 42.0, w_ - 14.0, h - 14.0) };
            bloco(dc, br, &n.titulo, 13.0, FORTE, t, T1, false);
            continue;
        }
        if i > 0 {
            br.SetColor(&FIO);
            dc.DrawLine(pt(r.left, r.top), pt(r.right, r.top), br, 1.0, None);
        }
        let lado = if grande(h) { 62.0 } else { 48.0 };
        let cy = (r.top + r.bottom) / 2.0;
        let q = rf(r.right - lado, cy - lado / 2.0, r.right, cy + lado / 2.0);
        let dir = if n.foto.as_ref().is_some_and(|f| imagem(dc, f, q, 9.0)) { q.left - 12.0 } else { r.right };
        let sz = if grande(h) { 14.0 } else { 13.0 };
        bloco(dc, br, &n.titulo, sz, FORTE, rf(r.left, r.top + 5.0, dir, r.bottom - 5.0), T1, true);
    }
}
unsafe fn foto_v(dc: &Dc, br: &Br, w_: f32, h: f32, rad: f32) {
    foto_w(dc, br, 0, w_, h, true);
    let f = &d().fotos[0];
    if f.img.is_some() && !f.data.is_empty() {
        sombra_embaixo(dc, w_, h, rad, h - 64.0, 0.45);
        txt(dc, br, &corta(&f.data, 13.0, FORTE, w_ - 34.0), 13.0, FORTE, ESQ, rf(18.0, h - 35.0, w_ - 8.0, h - 15.0), WHITE, false);
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn tracos_dos_segundos_no_contorno() {
        for (w_, h) in [(148.0, 148.0), (339.0, 148.0)] {
            let p: Vec<_> = (0..60).map(|i| no_contorno(w_, h, 18.0, i as f32 / 60.0)).collect();
            assert!((p[0].0.x - w_ / 2.0).abs() < 0.01 && p[0].0.y.abs() < 0.01);
            assert!((p[30].0.x - w_ / 2.0).abs() < 0.05 && (p[30].0.y - h).abs() < 0.05);
            // todos na borda, em sequência (nenhum pulo) e com a direção para fora
            for i in 0..60 {
                let ((a, n), b) = (p[i], p[(i + 1) % 60].0);
                assert!(a.x >= -0.01 && a.y >= -0.01 && a.x <= w_ + 0.01 && a.y <= h + 0.01);
                assert!((a.x - b.x).hypot(a.y - b.y) < (w_ + h) / 25.0, "{i}");
                assert!((n.x.hypot(n.y) - 1.0).abs() < 0.01 && n.x * (a.x - w_ / 2.0) + n.y * (a.y - h / 2.0) > 0.0);
            }
        }
    }
    #[test]
    fn relogio_da_apple() {
        for (w_, h) in [(158.4, 158.4), (349.4, 344.4)] {
            let p: Vec<_> = (0..60).map(|i| no_raio(w_, h, 23.0, i as f32 / 60.0).0).collect();
            assert!((p[0].x - w_ / 2.0).abs() < 0.05 && p[0].y.abs() < 0.05 && (p[15].x - w_).abs() < 0.05 && (p[30].y - h).abs() < 0.05);
            assert!(p.iter().all(|a| a.x >= -0.01 && a.y >= -0.01 && a.x <= w_ + 0.01 && a.y <= h + 0.01));
            // no canto redondo, longe da quina
            assert!((p[7].x - w_).hypot(p[7].y) > 8.0);
        }
        assert_eq!([0, 180, -120, 330, -210].map(diferenca), ["+0", "+3", "−2", "+5:30", "−3:30"]);
        assert_eq!([sigla("Nova York"), sigla("São Paulo"), sigla("")], ["NYC", "SÃO", ""]);
        assert!(unsafe { le_numeros(std::path::Path::new("Z:\\nao-existe.ttf"), 40.0) }.is_none());
    }
    #[test]
    fn numeros_dentro_da_caixa() {
        for (l, h) in [(14.0, 51.0), (30.0, 65.0), (40.0, 120.0)] {
            for n in 0..10 {
                let (ini, v) = numero(n, l, h);
                let mut pts = vec![ini];
                for q in &v {
                    match *q {
                        Tr::L(a, b) => pts.push((a, b)),
                        // um quarto de elipse: os dois raios têm de ser positivos
                        Tr::H(a, b) | Tr::A(a, b) => {
                            let u = *pts.last().unwrap();
                            assert!((a - u.0).abs() > 0.1 && (b - u.1).abs() > 0.1, "{n}");
                            pts.push((a, b));
                        }
                        Tr::C(a, b, c_, d_, e, f) => pts.extend([(a, b), (c_, d_), (e, f)]),
                    }
                }
                // a barra do 4 passa um pouco
                assert!(pts.iter().all(|p| p.0 >= -0.01 && p.0 <= l * 1.07 && p.1 >= -0.01 && p.1 <= h + 0.01), "{n}");
                assert!(pts.iter().any(|p| p.1 == 0.0) && pts.iter().any(|p| (p.1 - h).abs() < 0.01), "{n}");
            }
        }
        // toda hora cabe na largura
        for t in ["00:00", "11:11", "9:41", "23:58"] {
            let (l, l1, esp, dois) = medidas_hora(t, 108.0, 58.0, 7.25);
            let w_: f32 = t.chars().map(|x| if x == '1' { l1 + 7.25 } else if x == ':' { dois } else { l + 7.25 }).sum();
            assert!(w_ + (t.len() - 1) as f32 * esp <= 108.1 && l > 8.0, "{t}");
        }
    }
    #[test]
    fn vidro_no_fundo_claro() {
        assert_eq!((reforco(0.0), reforco(0.5)), (0.0, 0.0));
        assert!((reforco(1.0) - 0.30).abs() < 0.001 && reforco(0.7) < reforco(0.8));
    }
    #[test]
    fn cor_da_temperatura() {
        assert_eq!(cor_temp(-40.0).b, 1.0);
        assert_eq!((cor_temp(60.0).r, cor_temp(38.0).g), (1.0, 0.36));
        assert!(cor_temp(24.0).r > cor_temp(8.0).r);
    }
}
