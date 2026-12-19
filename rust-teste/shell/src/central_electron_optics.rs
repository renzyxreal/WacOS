//! Native Rust port of Search/companions/dock/optics.js's controlGlass path.
//! Source profiles: golden-gate-theme.js and shared/glass-refraction.js.
//! Scene coordinates are logical pixels; input is straight RGBA and output is
//! premultiplied BGRA. This module does not capture the desktop or call Windows.
//! The caller supplies the ControlZone-filtered scene and paints the group shadow.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Media,
    Pill,
    Round,
    Wide,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Surface {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub kind: Kind,
}

#[derive(Debug)]
pub(crate) struct Layer {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Options {
    pub dark: bool,
    pub amount: f32,
}
impl Default for Options {
    fn default() -> Self {
        Self {
            dark: false,
            amount: 0.5,
        }
    }
}

/// O controle "Liquid Glass" dos Ajustes (vidro_tinta): 0 = transparente, 1 = opaco. No meio os dois valores são zero e
/// o material é o desenho original. Devolve (transparência, véu); as mesmas contas estão no HLSL.
pub(crate) fn glass_strength(amount: f32) -> (f32, f32) {
    let amount = if amount.is_finite() { sat(amount) } else { 0.5 };
    ((1.0 - 2.0 * amount).max(0.0), 0.88 * (2.0 * amount - 1.0).max(0.0))
}
/// A cor do véu. O texto da Central é branco nos dois modos, então o véu claro também é um cinza escuro o bastante.
fn veil(dark: f32) -> f32 {
    mix(0.34, 0.17, dark)
}

type Rgb = [f32; 3];
#[inline]
fn sat(x: f32) -> f32 {
    x.clamp(0.0, 1.0)
}
#[inline]
fn mix(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}
#[inline]
fn smooth(a: f32, b: f32, x: f32) -> f32 {
    let t = sat((x - a) / (b - a));
    t * t * (3.0 - 2.0 * t)
}
#[inline]
fn luma(c: Rgb) -> f32 {
    c[0] * 0.2126 + c[1] * 0.7152 + c[2] * 0.0722
}
#[inline]
fn blend(a: Rgb, b: Rgb, t: f32) -> Rgb {
    [mix(a[0], b[0], t), mix(a[1], b[1], t), mix(a[2], b[2], t)]
}
#[inline]
fn scale(a: Rgb, t: f32) -> Rgb {
    [a[0] * t, a[1] * t, a[2] * t]
}
#[inline]
fn byte(v: f32) -> u8 {
    (sat(v) * 255.0 + 0.5) as u8
}
#[inline]
fn quant(c: Rgb) -> Rgb {
    [
        byte(c[0]) as f32 / 255.0,
        byte(c[1]) as f32 / 255.0,
        byte(c[2]) as f32 / 255.0,
    ]
}
#[inline]
fn chroma(c: Rgb) -> f32 {
    c[0].max(c[1]).max(c[2]) - c[0].min(c[1]).min(c[2])
}

// The C2 spline coefficients are source values, not a fitted rounded rectangle.
const PILL: [[f32; 4]; 9] = [
    [
        0.133974596216,
        -0.57735026919,
        0.76980035892,
        0.068865706166477,
    ],
    [
        0.073968446507731,
        -0.38167209948345,
        0.79562499873243,
        -0.58760729982197,
    ],
    [
        0.03754340417003,
        -0.21030994197949,
        0.57527226129919,
        -0.70973560465053,
    ],
    [
        0.01885708815256,
        -0.099760733122691,
        0.30912140955524,
        -0.52084609267993,
    ],
    [
        0.010199741011759,
        -0.046895041328253,
        0.11380412480026,
        -0.22867762373746,
    ],
    [
        0.0056694143118689,
        -0.02916327374088,
        0.028050015898716,
        0.013685709311113,
    ],
    [
        0.0024890164936745,
        -0.021509252142243,
        0.033182156890384,
        0.071784791597989,
    ],
    [
        0.00045903584839625,
        -0.0098488008134913,
        0.060101453739629,
        -0.060596128541407,
    ],
    [
        6.3463124528796e-5,
        -0.0030462299773822,
        0.048739679638116,
        -0.25994495806995,
    ],
];
const WIDE: [[f32; 4]; 9] = [
    [
        0.133974596216,
        -0.57735026919,
        0.76980035892,
        0.050456576289513,
    ],
    [
        0.07393249117594,
        -0.38253502744643,
        0.78872157502857,
        -0.56951682223449,
    ],
    [
        0.037327049811531,
        -0.21205073473153,
        0.57515276669063,
        -0.69502407273657,
    ],
    [
        0.018450001057566,
        -0.1008417964684,
        0.31451873941442,
        -0.5223544252553,
    ],
    [
        0.0097389083155397,
        -0.04669747529864,
        0.11863582994368,
        -0.23430418432222,
    ],
    [
        0.0052977833860753,
        -0.028021526452825,
        0.030771760822846,
        0.0061084393616619,
    ],
    [
        0.0022878318879575,
        -0.020042253152035,
        0.033062425583469,
        0.059868110838121,
    ],
    [
        0.00041608054767547,
        -0.0089703290606311,
        0.055512967147764,
        -0.061369697261858,
    ],
    [
        5.7299673061417e-5,
        -0.0027503843069479,
        0.044006148911166,
        -0.23469946085955,
    ],
];
fn sweep(x: f32, wide: bool) -> [f32; 3] {
    const START: [f32; 9] = [0.5, 0.625, 0.75, 0.875, 1.0, 1.125, 1.25, 1.375, 1.4375];
    let i = START.iter().rposition(|&v| x >= v).unwrap_or(0);
    let c = if wide { WIDE[i] } else { PILL[i] };
    let u = x - START[i];
    [
        ((c[3] * u + c[2]) * u + c[1]) * u + c[0],
        (3.0 * c[3] * u + 2.0 * c[2]) * u + c[1],
        6.0 * c[3] * u + 2.0 * c[2],
    ]
}
fn normalized(x: f32, y: f32) -> [f32; 2] {
    let length = x.hypot(y).max(1e-20);
    [x / length, y / length]
}
impl Surface {
    fn bounds(self) -> [f32; 4] {
        if self.kind == Kind::Media {
            [self.x - 0.225, self.y, self.w + 0.025, self.h]
        } else if matches!(self.kind, Kind::Wide | Kind::Pill) {
            // O aro fino cobre a borda geométrica, sem ocupar sozinho o primeiro
            // pixel interno. Folga óptica de 3/4 de pixel na referência nativa 2x;
            // a caixa de layout e os hits não recebem esta expansão.
            [self.x - 0.375, self.y, self.w + 0.75, self.h]
        } else if self.kind == Kind::Round {
            [self.x - 0.25, self.y, self.w + 0.5, self.h]
        } else {
            [self.x, self.y, self.w, self.h]
        }
    }
    fn radius(self) -> f32 {
        match self.kind {
            Kind::Media => 44.0,
            Kind::Wide => 26.0,
            _ => self.h.min(self.w) * 0.5,
        }
    }
    fn power(self) -> f32 {
        match self.kind {
            Kind::Media => 2.95,
            Kind::Wide => 2.15,
            _ => 2.0,
        }
    }
    fn swept(self) -> bool {
        self.kind == Kind::Pill && self.w > self.h * 1.6
    }
}
fn sdf(s: Surface, x: f32, y: f32) -> f32 {
    let [bx, by, w, h] = s.bounds();
    let r = s.radius();
    let qx = (x - bx - w * 0.5).abs() - (w * 0.5 - r);
    let qy = (y - by - h * 0.5).abs() - (h * 0.5 - r);
    let vx = (qx / r).max(0.0);
    let vy = (qy / r).max(0.0);
    let p = s.power();
    let level = (vx.powf(p) + vy.powf(p)).powf(1.0 / p);
    if level > 1e-5 {
        let gx = (vx / level).powf(p - 1.0) / r;
        let gy = (vy / level).powf(p - 1.0) / r;
        (level - 1.0) / gx.hypot(gy).max(1e-5)
    } else {
        ((x - bx - w * 0.5).abs() - w * 0.5).max((y - by - h * 0.5).abs() - h * 0.5)
    }
}
fn contour(s: Surface, x: f32, y: f32) -> [f32; 3] {
    if !s.swept() {
        let d = sdf(s, x, y);
        if s.kind==Kind::Wide {
            // Normal analítica da superelipse: na junção com a lateral reta a
            // curvatura se apaga, sem a troca abrupta arco/linha da cápsula.
            let [bx,by,w,h]=s.bounds();
            let r=s.radius();
            let (lx,ly)=(x-bx-w*0.5,y-by-h*0.5);
            let (qx,qy)=(lx.abs()-(w*0.5-r),ly.abs()-(h*0.5-r));
            let n=if qx>0.0 || qy>0.0 {
                normalized((qx/r).max(0.0).powf(s.power()-1.0)*lx.signum(),
                    (qy/r).max(0.0).powf(s.power()-1.0)*ly.signum())
            } else if qx>qy {[lx.signum(),0.0]} else {[0.0,ly.signum()]};
            return [d,n[0],n[1]];
        }
        let n = normalized(
            sdf(s, x + 0.25, y) - sdf(s, x - 0.25, y) + 1e-6,
            sdf(s, x, y + 0.25) - sdf(s, x, y - 0.25) + 1e-6,
        );
        return [d, n[0], n[1]];
    }
    let [bx, by, w, h] = s.bounds();
    let r = s.radius();
    let lx = x - bx - w * 0.5;
    let ly = y - by - h * 0.5;
    let dir = [lx.signum(), ly.signum()];
    let ix = w * 0.5 - lx.abs();
    let iy = h * 0.5 - ly.abs();
    if ix >= r * 1.5 || iy >= r {
        return if ix < iy {
            [-ix, dir[0], 0.0]
        } else {
            [-iy, 0.0, dir[1]]
        };
    }
    let p = [ix / r, iy / r];
    let wide = w > h * 3.0;
    let mut ad = normalized(1.0 - p[0] + 1e-7, 1.0 - p[1] + 1e-7);
    if ad[1] < 0.0 {
        ad = [1.0, 0.0]
    } else if ad[0] < 0.5 {
        ad = [0.5, 0.866025403784]
    }
    let arc_distance = (p[0] - 1.0 + ad[0]).hypot(p[1] - 1.0 + ad[1]);
    let mut t = p[0].clamp(0.5, 1.5);
    for _ in 0..4 {
        let f = sweep(t, wide);
        let den = 1.0 + f[1] * f[1] + (f[0] - p[1]) * f[2];
        if den.abs() > 1e-5 {
            t = (t - ((t - p[0]) + (f[0] - p[1]) * f[1]) / den).clamp(0.5, 1.5)
        }
    }
    let f = sweep(t, wide);
    let mut d = (p[0] - t).hypot(p[1] - f[0]);
    let mut n = normalized(f[1], -1.0);
    let inside = if p[0] < 0.5 {
        (1.0 - p[0]).hypot(1.0 - p[1]) <= 1.0
    } else {
        p[1] >= sweep(p[0], wide)[0]
    };
    if arc_distance < d {
        d = arc_distance;
        n = [-ad[0], -ad[1]]
    }
    [
        d * r * if inside { -1.0 } else { 1.0 },
        -n[0] * dir[0],
        -n[1] * dir[1],
    ]
}

#[derive(Clone)]
struct Image {
    w: usize,
    h: usize,
    pixels: Vec<Rgb>,
}
impl Image {
    fn sample(&self, x: f32, y: f32) -> Rgb {
        let x = x.clamp(0.0, (self.w - 1) as f32);
        let y = y.clamp(0.0, (self.h - 1) as f32);
        let ix = x.floor() as usize;
        let iy = y.floor() as usize;
        let xx = (ix + 1).min(self.w - 1);
        let yy = (iy + 1).min(self.h - 1);
        blend(
            blend(
                self.pixels[iy * self.w + ix],
                self.pixels[iy * self.w + xx],
                x - ix as f32,
            ),
            blend(
                self.pixels[yy * self.w + ix],
                self.pixels[yy * self.w + xx],
                x - ix as f32,
            ),
            y - iy as f32,
        )
    }
    fn mip(&self) -> Self {
        let w = (self.w / 2).max(1);
        let h = (self.h / 2).max(1);
        let mut pixels = Vec::with_capacity(w * h);
        for y in 0..h {
            for x in 0..w {
                let mut c = [0.0; 3];
                for dy in 0..2 {
                    for dx in 0..2 {
                        let s = self.pixels[((2 * y + dy).min(self.h - 1)) * self.w
                            + (2 * x + dx).min(self.w - 1)];
                        for k in 0..3 {
                            c[k] += s[k] * 0.25
                        }
                    }
                }
                pixels.push(quant(c));
            }
        }
        Self { w, h, pixels }
    }
}
struct Texture {
    levels: Vec<Image>,
}
impl Texture {
    fn new(image: Image, maximum: f32) -> Self {
        let mut levels = vec![image];
        while levels.len() <= maximum.ceil() as usize
            && (levels.last().unwrap().w > 1 || levels.last().unwrap().h > 1)
        {
            levels.push(levels.last().unwrap().mip())
        }
        Self { levels }
    }
    fn sample(&self, x: f32, y: f32, lod: f32) -> Rgb {
        let lod = lod.clamp(0.0, (self.levels.len() - 1) as f32);
        let l = lod.floor() as usize;
        let u = (l + 1).min(self.levels.len() - 1);
        let a = 2.0f32.powi(l as i32);
        let b = 2.0f32.powi(u as i32);
        blend(
            self.levels[l].sample((x + 0.5) / a - 0.5, (y + 0.5) / a - 0.5),
            self.levels[u].sample((x + 0.5) / b - 0.5, (y + 0.5) / b - 0.5),
            lod - l as f32,
        )
    }
}
fn diffuse(scene: &Texture, s: Surface, dpr: f32) -> Image {
    let [bx, by, w, h] = s.bounds();
    let crop = [bx - 48.0, by - 48.0, w + 96.0, h + 96.0];
    let bw = (crop[2] * dpr).ceil().max(1.0) as usize;
    let bh = (crop[3] * dpr).ceil().max(1.0) as usize;
    let step = 2.2 / 1.99;
    let lod = (step * dpr).log2().max(0.0);
    let mut weights = [0.0; 13];
    let mut total = 0.0;
    for (j, v) in weights.iter_mut().enumerate() {
        let i = j as i32 - 6;
        *v = (-(i * i) as f32 / 8.0).exp();
        total += *v
    }
    for w in &mut weights {
        *w /= total
    }
    let mut first = Image {
        w: bw,
        h: bh,
        pixels: vec![[0.0; 3]; bw * bh],
    };
    for y in 0..bh {
        let py = (crop[1] + (y as f32 + 0.5) / bh as f32 * crop[3]) * dpr - 0.5;
        for x in 0..bw {
            let px = (crop[0] + (x as f32 + 0.5) / bw as f32 * crop[2]) * dpr - 0.5;
            let mut c = [0.0; 3];
            for (j, &weight) in weights.iter().enumerate() {
                let t = scene.sample(px + (j as f32 - 6.0) * step * dpr, py, lod);
                for k in 0..3 {
                    c[k] += t[k] * weight
                }
            }
            first.pixels[y * bw + x] = quant(c)
        }
    }
    let intermediate = Texture::new(first, lod);
    let mut second = Image {
        w: bw,
        h: bh,
        pixels: vec![[0.0; 3]; bw * bh],
    };
    for y in 0..bh {
        for x in 0..bw {
            let mut c = [0.0; 3];
            for (j, &weight) in weights.iter().enumerate() {
                let t =
                    intermediate.sample(x as f32, y as f32 + (j as f32 - 6.0) * step * dpr, lod);
                for k in 0..3 {
                    c[k] += t[k] * weight
                }
            }
            second.pixels[y * bw + x] = quant(c)
        }
    }
    second
}

#[derive(Clone, Copy)]
struct Profile {
    reflection: [f32; 4],
    dark_fade: [f32; 3],
    specular: f32,
    glow: [f32; 3],
    gain: [f32; 4],
    highlight_range: [f32; 2],
    top_width: f32,
    lip_width: f32,
}
fn profile(s: Surface) -> Profile {
    match s.kind {
        Kind::Media => Profile {
            reflection: [1.5, 0.5, 0.4, 0.4],
            dark_fade: [0.9985, 1.0, 1.0],
            specular: 0.15,
            glow: [1.0, 1.8, 1.6],
            gain: [1.15, 1.25, 1.15, 1.18],
            highlight_range: [0.0, 0.0],
            top_width: 0.65,
            lip_width: 0.5,
        },
        Kind::Round => Profile {
            reflection: [1.5, 0.35, 0.4, 0.2],
            dark_fade: [0.985, 1.0, 0.4],
            specular: 0.35,
            glow: [1.7, 1.4, 0.5],
            gain: [1.0, 1.2, 1.0, 1.1],
            highlight_range: [0.45, 0.9],
            top_width: 0.65,
            lip_width: 0.5,
        },
        _ => Profile {
            reflection: if s.kind == Kind::Wide { [2.0, 0.7, 0.8, 0.0] } else { [0.8, 0.45, 0.8, 0.0] },
            dark_fade: [0.9985, 1.0, 0.4],
            specular: if s.kind == Kind::Pill { 0.5 } else { 0.35 },
            glow: [2.0, 1.8, if s.kind == Kind::Pill { 0.0 } else { 1.6 }],
            gain: [1.0, 1.2, 1.0, 1.3],
            highlight_range: [0.45, 0.9],
            top_width: if s.kind == Kind::Wide { 0.45 } else { 0.46 },
            lip_width: if s.kind == Kind::Wide { 0.43 } else { 0.5 },
        },
    }
}

/// Constantes do mesmo material para o caminho GPU; sem cópia de perfis no shader.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub(crate) struct GpuSurface {
    pub rect: [f32;4],
    pub params: [f32;4],
    pub reflection: [f32;4],
    pub fade_specular: [f32;4],
    pub glow_top: [f32;4],
    pub gain: [f32;4],
    pub range_lip: [f32;4],
}
impl GpuSurface {
    pub(crate) fn new(s: Surface) -> Self {
        let p=profile(s);
        Self {rect:s.bounds(),params:[s.radius(),s.power(),match s.kind {Kind::Media=>0.0,Kind::Pill=>1.0,Kind::Round=>2.0,Kind::Wide=>3.0},if s.kind==Kind::Wide {5.0}else{3.0}],
            reflection:p.reflection,fade_specular:[p.dark_fade[0],p.dark_fade[1],p.dark_fade[2],p.specular],
            glow_top:[p.glow[0],p.glow[1],p.glow[2],p.top_width],gain:p.gain,
            range_lip:[p.highlight_range[0],p.highlight_range[1],p.lip_width,0.0]}
    }
}
pub(crate) fn gpu_splines() -> [[f32;4];18] {
    let mut result=[[0.0;4];18];
    result[..9].copy_from_slice(&PILL);result[9..].copy_from_slice(&WIDE);result
}
#[inline]
fn positive(v: f32) -> f32 {
    if v <= 0.0 {
        0.0
    } else if v >= 0.08 {
        v
    } else {
        let t = v / 0.08;
        0.08 * t * t * t * (6.0 - 8.0 * t + 3.0 * t * t)
    }
}
#[inline]
fn absolute(v: f32) -> f32 {
    positive(v) + positive(-v)
}
fn erf(x: f32) -> f32 {
    let a = x.abs();
    let t = 1.0 / (1.0 + 0.3275911 * a);
    let p = (((((1.061405429 * t - 1.453152027) * t) + 1.421413741) * t - 0.284496736) * t
        + 0.254829592)
        * t;
    x.signum() * (1.0 - p * (-a * a).exp())
}
fn rim_coverage(d: f32, centre: f32, width: f32, pixel: f32) -> f32 {
    let a = d - pixel * 0.5;
    let b = (d + pixel * 0.5).min(0.0);
    if b <= a {
        0.0
    } else {
        sat(0.886226925 * width / pixel * (erf((b - centre) / width) - erf((a - centre) / width)))
    }
}
fn plateau(d: f32, width: f32, pixel: f32) -> f32 {
    let a = d - pixel * 0.5;
    let b = (d + pixel * 0.5).min(0.0);
    let centre = -0.5;
    if b <= a {
        return 0.0;
    }
    let end = b.min(centre);
    let integral = if end > a {
        0.886226925 * width * (erf((end - centre) / width) - erf((a - centre) / width))
    } else {
        0.0
    };
    sat((integral + (b - a.max(centre)).max(0.0)) / pixel)
}
/// Exact settled shared/glass-refraction.js curved cross-section.
pub(crate) fn curved_sag(depth: f32) -> f32 {
    let cap = sat(1.0 - depth / 14.4);
    80.0 * (1.0 - (1.0 - cap * cap).max(0.0).sqrt())
}

struct Material<'a> {
    s: Surface,
    scene: &'a Texture,
    soft: &'a Image,
    dpr: f32,
    brightness: f32,
    saturation: f32,
    profile: Profile,
    options: Options,
}
impl<'a> Material<'a> {
    fn new(s: Surface, scene: &'a Texture, soft: &'a Image, dpr: f32, options: Options) -> Self {
        let [bx, by, w, h] = s.bounds();
        let mut average = [0.0; 3];
        for y in 0..3 {
            for x in 0..9 {
                let c = Self::soft_at(
                    soft,
                    s,
                    bx + w * (x as f32 + 0.5) / 9.0,
                    by + h * (y as f32 + 0.5) / 3.0,
                );
                for k in 0..3 {
                    average[k] += c[k] / 27.0
                }
            }
        }
        let brightness = byte(luma(average)) as f32 / 255.0;
        average = quant(average);
        Self {
            s,
            scene,
            soft,
            dpr,
            brightness,
            saturation: chroma(average) / luma(average).max(0.08),
            profile: profile(s),
            options,
        }
    }
    fn soft_at(image: &Image, s: Surface, x: f32, y: f32) -> Rgb {
        let [bx, by, w, h] = s.bounds();
        image.sample(
            (x - bx + 48.0) / (w + 96.0) * image.w as f32 - 0.5,
            (y - by + 48.0) / (h + 96.0) * image.h as f32 - 0.5,
        )
    }
    fn sample(&self, x: f32, y: f32) -> Rgb {
        self.scene
            .sample(x * self.dpr - 0.5, y * self.dpr - 0.5, 0.0)
    }
    fn ray(&self, x: f32, y: f32, n: [f32; 2], depth: f32) -> Rgb {
        let sag = curved_sag(depth);
        Self::soft_at(self.soft, self.s, x - n[0] * sag, y - n[1] * sag)
    }
    fn shade(&self, x: f32, y: f32, g: [f32; 3], density: f32) -> [f32; 4] {
        let [d, nx, ny] = g;
        let n = [nx, ny];
        let aa = 1.0 / density;
        let cover = sat(0.5 - d / aa);
        let outside = d.max(0.0);
        let shadow = 0.012 * (-outside / 1.2).exp();
        if cover < 0.001 {
            return [0.0, 0.0, 0.0, shadow];
        }
        let depth = (-d).max(0.0);
        let up = positive(-ny);
        let down = positive(ny);
        let side = 1.0 - absolute(ny);
        let p = self.profile;
        let contour_turn = if ny < 0.0 {
            mix(
                up.powf(2.5),
                smooth(p.dark_fade[0], p.dark_fade[1], up),
                p.dark_fade[2],
            )
        } else {
            ny.abs().powf(2.5)
        };
        let inner = sat(0.5 - (d + 0.35) / aa);
        let edge = if d > -0.8 && d < 0.8 {
            cover.min((cover - inner).max(0.0)) * (1.0 - contour_turn)
        } else {
            0.0
        };
        let mut diffused = scale(self.ray(x, y, n, depth), 0.375);
        let spread = 0.6 * (1.0 - smooth(7.2, 14.4, depth));
        if spread > 0.001 {
            for j in [-2i32, -1, 1, 2] {
                let offset = (j as f32 * spread).min(depth);
                let c = self.ray(
                    x + nx * offset,
                    y + ny * offset,
                    n,
                    (depth - offset).max(0.0),
                );
                let weight = if j.abs() == 1 { 0.25 } else { 0.0625 };
                for k in 0..3 {
                    diffused[k] += c[k] * weight
                }
            }
        } else {
            diffused = self.ray(x, y, n, depth)
        }
        let (clear, solid) = glass_strength(self.options.amount);
        if clear > 0.0 {
            // menos difusão no miolo; a borda, onde a lente comprime a imagem, continua suave
            let sag = curved_sag(depth);
            let sharp = self.sample(x - nx * sag, y - ny * sag);
            let k = 0.85 * clear * smooth(0.0, 14.4, depth);
            for i in 0..3 {
                diffused[i] = mix(diffused[i], sharp[i], k)
            }
        }
        let response = luma(diffused);
        let dark = if self.options.dark { 1.0 } else { 0.0 };
        let amount = sat(self.options.amount);
        let dimming = smooth(0.70, 0.99, response) * (0.10 + 0.08 * amount + 0.02 * dark);
        let lift = (1.0 - smooth(0.08, 0.20, response))
            * mix(0.025 + 0.060 * amount, 0.018 + 0.047 * amount, dark);
        let mut c = blend(scale(diffused, 1.0 - dimming), [1.0; 3], lift);
        let luminance = luma(c);
        // A referência Golden Gate comprime mais a luminância dos fundos claros;
        // o véu continua neutro e cede à cromaticidade, sem uma paleta por papel.
        let coating = 0.34 / (1.0 + (self.saturation - 0.30).max(0.0) * 4.0);
        // transparente: sem a camada cinza, menos nos fundos claros, onde ela segura a leitura do texto branco
        let coating = coating * (1.0 - clear * (1.0 - 0.7 * smooth(0.45, 0.80, luminance)));
        let light = mix(luminance, 0.315, coating);
        for k in 0..3 {
            c[k] = mix(sat(light + (c[k] - luminance) * 1.2), veil(dark), solid)
        }
        let pill = self.s.w > self.s.h * 1.6;
        let wide = pill && self.s.w > self.s.h * 3.0;
        let mut strength = mix(0.26, 0.46, smooth(0.3, 0.6, self.brightness));
        strength = mix(0.14, strength, absolute(ny));
        let mut span = up * p.glow[0] + down * p.glow[1] + side * p.glow[2];
        if pill && !wide {
            let darkface = 1.0 - smooth(0.4, 0.6, self.brightness);
            strength *= 1.0 - 0.08 * up * darkface;
            span *= 1.0 - 0.10 * up * darkface
        }
        let glow = strength * (-depth / span.max(1e-6)).exp() * smooth(0.15, 0.40, depth);
        let reflected = self.sample(x, y);
        let mut glow_light = [0.0; 3];
        for k in 0..3 {
            glow_light[k] = mix(
                1.0,
                sat(reflected[k] * 1.8 + 0.05),
                smooth(0.25, 0.5, self.saturation),
            );
            c[k] = mix(c[k], c[k].max(glow_light[k]), glow)
        }
        let corner_spread = 1.0 + p.reflection[2] * absolute(nx) * up;
        let top_width = p.top_width * corner_spread;
        let mut lip = sat(rim_coverage(d, -0.10, top_width, aa) / cover.max(0.001));
        let shoulder = (-depth / 1.2).exp();
        let mut lower = 0.98 * (-((depth - 0.20) / p.lip_width).powi(2)).exp() + 0.025 * shoulder;
        if pill && !wide {
            lip = mix(
                lip,
                sat(rim_coverage(d, -0.25, top_width * 1.2, aa) / cover.max(0.001)),
                1.0 - smooth(0.4, 0.6, self.brightness),
            )
        }
        if wide {
            lip = sat(plateau(d, top_width * 0.85, aa) / cover.max(0.001)) / 0.95
        }
        lip /= corner_spread.sqrt();
        if pill {
            let [bx, _, w, _] = self.s.bounds();
            let along = ((x - bx).min(bx + w - x)) / self.s.radius();
            if wide {
                lower = (-((depth - 0.5).max(0.0) / (p.lip_width * 0.85)).powi(2)).exp()
            }
            lower *= mix(0.8, 1.0, smooth(1.35, 1.5, along));
        }
        let top_gain = 1.0 + (p.gain[0] - 1.0) * up.powi(4);
        let bottom_gain = 1.0 + (p.gain[1] - 1.0) * down.powi(4);
        let rim_light_strength = sat(up.powf(p.reflection[0])
            * (0.95 * lip * top_gain + 0.16 * shoulder)
            + side * if matches!(self.s.kind, Kind::Pill | Kind::Round) { 0.0 } else { 0.18 * (-((depth - 0.40) / 0.35).powi(2)).exp() }
            + down.powf(2.5) * lower * bottom_gain);
        let mut rim_light = [0.0; 3];
        for k in 0..3 {
            rim_light[k] = sat((reflected[k] * 1.8 + 0.05) * (1.0 - 0.10 * down));
            rim_light[k] = mix(rim_light[k], 1.0, sat(p.specular * up.powi(8) * lip))
        }
        let exposure = if p.highlight_range[1] > p.highlight_range[0] {
            1.0 - smooth(p.highlight_range[0], p.highlight_range[1], luma(rim_light))
        } else {
            1.0
        };
        for k in 0..3 {
            rim_light[k] = sat(rim_light[k]
                * (1.0
                    + exposure
                        * ((p.gain[2] - 1.0) * up.powi(4) * lip
                            + (p.gain[3] - 1.0) * down.powi(4) * lower)));
            rim_light[k] *=
                1.0 - (p.reflection[1] * positive(-nx) + p.reflection[3] * positive(nx)) * up;
            c[k] = mix(c[k], c[k].max(rim_light[k]), rim_light_strength)
        }
        let outside_alpha = shadow * (1.0 - cover);
        let alpha = cover + outside_alpha;
        let dark_edge = edge * (1.0 - rim_light_strength);
        let face = (cover - dark_edge).max(0.0);
        [c[0] * face, c[1] * face, c[2] * face, alpha]
    }
}

/// Geometria em cache; os controles largos recebem mais amostras no contorno.
pub(crate) struct PreparedSurface {
    pub surface: Surface,
    dpr: f32,
    scene_width: u32,
    scene_height: u32,
    x: i32,
    y: i32,
    width: u32,
    height: u32,
    grid: usize,
    geometry: Vec<[f32; 3]>,
}

// Independent canvases are also independent CPU jobs. Preserve submission order
// because callers composite these translucent layers in that order.
fn parallel_surfaces<T: Sync, R: Send>(items: &[T], f: impl Fn(&T) -> Option<R> + Sync) -> Vec<R> {
    let workers = std::thread::available_parallelism()
        .map_or(1, |n| n.get())
        .min(items.len())
        .min(16);
    if workers < 2 {
        return items.iter().filter_map(f).collect();
    }
    std::thread::scope(|scope| {
        let f = &f;
        let jobs: Vec<_> = (0..workers)
            .map(|worker| {
                scope.spawn(move || {
                    (worker..items.len())
                        .step_by(workers)
                        .filter_map(|index| f(&items[index]).map(|value| (index, value)))
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        let mut results: Vec<_> = jobs
            .into_iter()
            .flat_map(|job| job.join().expect("material worker panicked"))
            .collect();
        results.sort_unstable_by_key(|(index, _)| *index);
        results.into_iter().map(|(_, value)| value).collect()
    })
}

pub(crate) fn prepare(
    width: u32,
    height: u32,
    surfaces: &[Surface],
    dpr: f32,
) -> Vec<PreparedSurface> {
    if width == 0 || height == 0 || !dpr.is_finite() || !(0.25..=4.0).contains(&dpr) {
        return Vec::new();
    }
    parallel_surfaces(surfaces, |&s| {
        if [s.x, s.y, s.w, s.h].iter().any(|v| !v.is_finite())
            || s.w < 1.0
            || s.h < 1.0
            || s.w > width as f32 / dpr + 128.0
            || s.h > height as f32 / dpr + 128.0
        {
            return None;
        }
        let x0 = ((s.x - 20.0) * dpr).floor().max(0.0).min(width as f32) as i32;
        let y0 = ((s.y - 20.0) * dpr).floor().max(0.0).min(height as f32) as i32;
        let x1 = ((s.x + s.w + 20.0) * dpr).ceil().max(0.0).min(width as f32) as i32;
        let y1 = ((s.y + s.h + 20.0) * dpr)
            .ceil()
            .max(0.0)
            .min(height as f32) as i32;
        if x1 <= x0 || y1 <= y0 {
            return None;
        }
        let w = (x1 - x0) as u32;
        let h = (y1 - y0) as u32;
        let count = w as usize * h as usize;
        if count > 2 * 1024 * 1024 {
            return None;
        }
        let grid = if s.kind == Kind::Wide { 5 } else { 3 };
        let mut geometry = Vec::with_capacity(count * grid * grid);
        for y in y0..y1 {
            for x in x0..x1 {
                for sy in 0..grid {
                    for sx in 0..grid {
                        let px = (x as f32 + (sx as f32 + 0.5) / grid as f32) / dpr;
                        let py = (y as f32 + (sy as f32 + 0.5) / grid as f32) / dpr;
                        geometry.push(contour(s, px, py));
                    }
                }
            }
        }
        Some(PreparedSurface {
            surface: s,
            dpr,
            scene_width: width,
            scene_height: height,
            x: x0,
            y: y0,
            width: w,
            height: h,
            grid, geometry,
        })
    })
}
pub(crate) fn render_prepared_with_options(
    scene_rgba: &[u8],
    width: u32,
    height: u32,
    prepared: &[PreparedSurface],
    options: Options,
) -> Vec<Layer> {
    let Some(required) = (width as usize)
        .checked_mul(height as usize)
        .and_then(|n| n.checked_mul(4))
    else {
        return Vec::new();
    };
    if width == 0 || height == 0 || required > scene_rgba.len() {
        return Vec::new();
    }
    let scene = Texture::new(
        Image {
            w: width as usize,
            h: height as usize,
            pixels: scene_rgba[..required]
                .chunks_exact(4)
                .map(|p| {
                    [
                        p[0] as f32 / 255.0,
                        p[1] as f32 / 255.0,
                        p[2] as f32 / 255.0,
                    ]
                })
                .collect(),
        },
        3.0,
    );
    parallel_surfaces(prepared, |p| {
        if p.scene_width != width || p.scene_height != height {
            return None;
        }
        let soft = diffuse(&scene, p.surface, p.dpr);
        let material = Material::new(p.surface, &scene, &soft, p.dpr, options);
        let mut pixels = vec![0u8; p.width as usize * p.height as usize * 4];
        for (index, samples) in p.geometry.chunks_exact(p.grid * p.grid).enumerate() {
            let px = p.x + index as i32 % p.width as i32;
            let py = p.y + index as i32 / p.width as i32;
            let mut sum = [0.0; 4];
            for sy in 0..p.grid {
                for sx in 0..p.grid {
                    let x = (px as f32 + (sx as f32 + 0.5) / p.grid as f32) / p.dpr;
                    let y = (py as f32 + (sy as f32 + 0.5) / p.grid as f32) / p.dpr;
                    let c = material.shade(x, y, samples[sy * p.grid + sx], p.dpr * p.grid as f32);
                    for k in 0..4 {
                        sum[k] += c[k] / (p.grid * p.grid) as f32
                    }
                }
            }
            let i = index * 4;
            pixels[i] = byte(sum[2].min(sum[3]));
            pixels[i + 1] = byte(sum[1].min(sum[3]));
            pixels[i + 2] = byte(sum[0].min(sum[3]));
            pixels[i + 3] = byte(sum[3]);
        }
        Some(Layer {
            x: p.x,
            y: p.y,
            width: p.width,
            height: p.height,
            pixels,
        })
    })
}
pub(crate) fn render_prepared(
    scene_rgba: &[u8],
    width: u32,
    height: u32,
    prepared: &[PreparedSurface],
) -> Vec<Layer> {
    render_prepared_with_options(scene_rgba, width, height, prepared, Options::default())
}
pub(crate) fn render(
    scene_rgba: &[u8],
    width: u32,
    height: u32,
    surfaces: &[Surface],
    dpr: f32,
) -> Vec<Layer> {
    render_prepared(
        scene_rgba,
        width,
        height,
        &prepare(width, height, surfaces, dpr),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn one_x_curved_rim_matches_dense_pixel_integration() {
        let (w,h)=(128,80);
        let s=Surface{x:14.13,y:12.21,w:100.0,h:48.0,kind:Kind::Pill};
        let rgba=[128,128,128,255].repeat(w*h);
        let layers=render(&rgba,w as u32,h as u32,&[s],1.0);
        let layer=&layers[0];
        let scene=Texture::new(Image{w,h,pixels:vec![[128.0/255.0;3];w*h]},3.0);
        let soft=diffuse(&scene,s,1.0);
        let material=Material::new(s,&scene,&soft,1.0,Options::default());
        let mut error=0.0;
        let mut maximum=0.0_f32;
        let mut count=0;
        // Integração independente em 32x32 subpixels na curva superior esquerda.
        for y in 12..37 { for x in 12..39 {
            if contour(s,x as f32+0.5,y as f32+0.5)[0].abs()>1.1 {continue;}
            let mut expected=0.0;
            for sy in 0..32 {for sx in 0..32 {
                let (px,py)=(x as f32+(sx as f32+0.5)/32.0,y as f32+(sy as f32+0.5)/32.0);
                expected+=material.shade(px,py,contour(s,px,py),32.0)[0]/1024.0;
            }}
            let i=((y-layer.y)*layer.width as i32+x-layer.x) as usize*4;
            let difference=(layer.pixels[i+2] as f32-expected*255.0).abs();
            error+=difference; maximum=maximum.max(difference);count+=1;
        }}
        let mean=error/count as f32;
        assert!(count>40);
        assert!(mean<0.45 && maximum<2.0,"curved-rim resolve: mean={mean:.3}, max={maximum:.3}, pixels={count}");
    }
    #[test]
    fn wide_corner_normal_eases_into_both_vertical_sides() {
        let s=Surface{x:0.0,y:0.0,w:292.0,h:64.0,kind:Kind::Wide};
        assert!(!s.swept());
        let join=s.radius();
        for x in [-0.25,292.25] {
            let before=contour(s,x,join-0.05);
            let after=contour(s,x,join+0.05);
            assert!(before[2].abs()<0.001);
            assert_eq!(after[2],0.0);
            assert!((before[1]-after[1]).abs()<0.00001);
        }
    }
    #[test]
    fn shared_cross_section_is_finite_and_uses_source_depth_and_bend() {
        assert_eq!(curved_sag(0.0), 80.0);
        assert_eq!(curved_sag(14.4), 0.0);
        assert_eq!(curved_sag(20.0), 0.0);
        assert!((curved_sag(7.2) - 10.717967).abs() < 0.0001)
    }
    #[test]
    fn spline_has_the_source_tangent_and_flat_endpoint() {
        for wide in [false, true] {
            let a = sweep(0.5, wide);
            assert!((a[0] - 0.1339746).abs() < 1e-6);
            assert!((a[1] + 0.57735026).abs() < 1e-6);
            let b = sweep(1.5, wide);
            assert!(b[0].abs() < 1e-6 && b[1].abs() < 1e-5 && b[2].abs() < 1e-4)
        }
    }
    #[test]
    fn source_shape_families_are_distinct_and_symmetric() {
        for kind in [Kind::Media, Kind::Round, Kind::Pill, Kind::Wide] {
            let s = Surface {
                x: 10.0,
                y: 10.0,
                w: if kind == Kind::Round { 64.0 } else { 140.0 },
                h: if kind == Kind::Media { 140.0 } else { 64.0 },
                kind,
            };
            let [b, _, w, _] = s.bounds();
            for (x, y) in [(12.0, 12.0), (23.0, 22.0), (60.0, 15.0)] {
                let a = contour(s, x, y);
                let z = contour(s, b + w - (x - b), y);
                assert!(a.iter().all(|v| v.is_finite()));
                assert!((a[0] - z[0]).abs() < 0.001)
            }
        }
    }
    #[test]
    fn pixels_are_bounded_and_premultiplied_at_fractional_scale() {
        let w = 96;
        let h = 80;
        let scene = [64, 112, 160, 255].repeat(w * h);
        let s = Surface {
            x: 12.0,
            y: 10.0,
            w: 40.0,
            h: 28.0,
            kind: Kind::Pill,
        };
        let layers = render(&scene, w as u32, h as u32, &[s], 1.5);
        assert_eq!(layers.len(), 1);
        for p in layers[0].pixels.chunks_exact(4) {
            assert!(p[0] <= p[3] && p[1] <= p[3] && p[2] <= p[3])
        }
        assert!(render(&[], 96, 80, &[s], 1.5).is_empty())
    }
    /// O miolo de um botão sobre listras verticais de 8 px, ou sobre uma cor só.
    fn centre_pixels(amount: f32, dark: bool, a: u8, b: u8) -> Vec<u8> {
        let (w, h) = (200usize, 120usize);
        let scene: Vec<u8> = (0..w * h)
            .flat_map(|i| {
                let v = if (i % w) / 8 % 2 == 0 { a } else { b };
                [v, v, v, 255]
            })
            .collect();
        let s = Surface { x: 30.0, y: 20.0, w: 140.0, h: 80.0, kind: Kind::Media };
        let prepared = prepare(w as u32, h as u32, &[s], 1.0);
        let layers = render_prepared_with_options(&scene, w as u32, h as u32, &prepared, Options { dark, amount });
        let l = &layers[0];
        let y = (60 - l.y) as usize;
        (80..120).map(|x| l.pixels[(y * l.width as usize + (x - l.x) as usize) * 4]).collect()
    }
    #[test]
    fn liquid_glass_slider_goes_from_clear_to_opaque() {
        // o meio do controle é o material original, sem nenhuma das duas contas
        assert_eq!(glass_strength(0.5), (0.0, 0.0));
        assert_eq!(glass_strength(f32::NAN), (0.0, 0.0));
        assert_eq!(glass_strength(-3.0), (1.0, 0.0));
        assert_eq!(glass_strength(9.0).0, 0.0);
        for dark in [false, true] {
            let contrast = |amount| {
                let p = centre_pixels(amount, dark, 60, 200);
                (*p.iter().max().unwrap() - *p.iter().min().unwrap()) as i32
            };
            let levels = [0.0, 0.25, 0.5, 0.75, 1.0].map(contrast);
            assert!(levels.windows(2).all(|w| w[0] > w[1]), "dark={dark} {levels:?}");
            assert!(levels[4] * 4 < levels[2], "dark={dark} {levels:?}");
        }
    }
    #[test]
    fn opaque_glass_keeps_white_text_readable_on_a_white_desktop() {
        for dark in [false, true] {
            let v = *centre_pixels(1.0, dark, 255, 255).iter().max().unwrap() as f32 / 255.0;
            let linear = ((v + 0.055) / 1.055).powf(2.4);
            assert!(1.05 / (linear + 0.05) >= 4.5, "dark={dark} {v}");
        }
    }
    #[test]
    fn parallel_canvases_preserve_compositing_order_and_filter_invalid_entries() {
        let result = parallel_surfaces(&[7, 3, 8, 1, 9, 2], |&n| (n % 2 == 1).then_some(n));
        assert_eq!(result, vec![7, 3, 1, 9]);
    }
    #[test]
    fn source_boundary_integrals_have_exact_inside_coverage() {
        // A half-pixel flat crest lies wholly inside the silhouette. At its
        // boundary the source analytic resolve covers exactly half a pixel.
        assert!((plateau(0.0, 0.4, 0.5) - 0.5).abs() < 1e-6);
        assert_eq!(plateau(0.5, 0.4, 0.5), 0.0);
        assert_eq!(rim_coverage(0.5, -0.10, 0.46, 0.5), 0.0);
        // A amostra cruza a borda: os 0,025 externos não pertencem ao aro.
        // Confere a integral analítica contra integração numérica independente.
        let n=4096;
        let numerical=(0..n).map(|i| {
            let d=-0.225+(i as f32+0.5)*0.25/n as f32;
            if d<=0.0 { (-((d+0.10)/0.46).powi(2)).exp() } else {0.0}
        }).sum::<f32>()/n as f32;
        assert!((rim_coverage(-0.10,-0.10,0.46,0.25)-numerical).abs()<0.0003);
    }
}
