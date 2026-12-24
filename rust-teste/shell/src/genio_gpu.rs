//! Motor do efeito Gênio na GPU — é o GenieEffect de alphrancis
//! (github.com/alphrancis/macOS-Genie-Effect) trazido para dentro do Shell.
//!
//! Do projeto de referência vêm:
//! - a geometria (`mesh`): 60 linhas, com `span` (início/fim da linha no eixo paralelo) para o shader
//!   calcular a textura exata por pixel, sem zigue-zague; fases de curva (`bend`) e de puxão (`pull`),
//!   pescoço/boca do funil no alvo e margem de pena (`add_feather_margin`);
//! - o shader HLSL: UV exato pela `span`, contorno SDF arredondado com `fwidth` (antisserrilhado de um
//!   pixel mesmo com o contorno muito curvado), saída premultiplicada;
//! - o desenho: textura com mipmaps (upload em faixas de 128 linhas), sampler anisotrópico 8x,
//!   swapchain de composição por animação (flip-discard, premultiplicada, fila de 1 quadro) e
//!   `D3D11CreateDevice` próprio, preferindo a GPU integrada.
//!
//! O que é do WacOS continua igual: a foto (`genio::capture_raw`), o alvo no Dock, o relógio de quadros
//! (`ui::frame_clock`), a rede de segurança (`watchdog`), o pedido de esconder a capa depois do
//! primeiro quadro (`WM_GG_HIDE_CAP`) e o `genio::real_back` na volta. A espera (`Pacer`) da
//! referência não entra: o relógio do Shell já cadencia no refresco do monitor e a thread da interface
//! não pode ficar bloqueada esperando quadro.

#![allow(dead_code)]

use std::ffi::c_void;
use std::mem::size_of;
use std::sync::atomic::{AtomicBool, Ordering};

use comum::windows::core::*;
use comum::windows::Foundation::Numerics::Matrix3x2;
use comum::windows::Win32::Foundation::*;
use comum::windows::Win32::Graphics::Direct3D::*;
use comum::windows::Win32::Graphics::Direct3D11::*;
use comum::windows::Win32::Graphics::DirectComposition::*;
use comum::windows::Win32::Graphics::Dxgi::Common::*;
use comum::windows::Win32::Graphics::Dxgi::*;
use comum::windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use comum::windows::Win32::UI::WindowsAndMessaging::*;
use comum::*;

use crate::{anim, apps, dock, genio, log, ui};

/// Linhas da malha (a referência usa 60).
const ROWS: usize = 60;
const VERTICES: usize = (ROWS + 1) * 2;
/// Folga em volta da forma para a borda antisserrilhada.
const PADDING: i32 = 2;
/// Overlays maiores (4K) são desenhados numa resolução menor e esticados pelo compositor: dois
/// buffers desse tamanho ocupam uns 19 MB.
const MAX_PIXELS: f32 = 2_400_000.0;
/// Suficiente para encolher uma janela até um ícone do Dock sem cintilar.
const MIP_LEVELS: u32 = 6;
/// Linhas enviadas de cada vez no upload da foto.
const BAND: u32 = 128;
const T_GUARD: usize = 30;
const T_RELEASE: usize = 31;
const WM_GG_FRAME: u32 = WM_APP + 195;
const WM_GG_HIDE_CAP: u32 = WM_APP + 196;

// ---------------------------------------------------------------- geometria (genie/geometry.rs)

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Rect {
    pub l: i32,
    pub t: i32,
    pub r: i32,
    pub b: i32,
}

impl Rect {
    pub fn w(&self) -> i32 {
        self.r - self.l
    }
    pub fn h(&self) -> i32 {
        self.b - self.t
    }
    pub fn is_empty(&self) -> bool {
        self.w() <= 0 || self.h() <= 0
    }
    pub fn union(&self, o: &Rect) -> Rect {
        Rect { l: self.l.min(o.l), t: self.t.min(o.t), r: self.r.max(o.r), b: self.b.max(o.b) }
    }
}

impl From<RECT> for Rect {
    fn from(r: RECT) -> Self {
        Rect { l: r.left, t: r.top, r: r.right, b: r.bottom }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edge {
    Bottom,
    Top,
    Left,
    Right,
}

#[derive(Clone, Copy, Debug)]
pub struct Target {
    pub rect: Rect,
    pub edge: Edge,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Vertex {
    pub pos: [f32; 2],
    pub uv: [f32; 2],
    /// Início e fim da linha deste vértice no eixo paralelo (`across`), para a textura exata por pixel.
    pub span: [f32; 2],
}

/// Ritmo do progresso no tempo da referência: levemente suavizado, porque as fases abaixo já
/// suavizam por conta própria.
pub fn ease(t: f32) -> f32 {
    let t = clamp01(t);
    0.4 * t + 0.6 * smooth(t)
}

/// Sólido até o conteúdo quase ser engolido; depois some para nada estourar no fim.
pub fn opacity(progress: f32) -> f32 {
    1.0 - smooth(fase(progress, 0.88, 1.0))
}

/// Escreve uma fita de triângulos de `rows` linhas. Progresso 0 é a janela; 1 fica dentro do alvo.
/// (Cópia fiel de `geometry::mesh` do GenieEffect: a barra/Dock é considerada embaixo, no eixo
/// `along`; para as outras bordas só muda o mapeamento dos eixos em x/y.)
pub fn mesh(window: Rect, target: Target, progress: f32, rows: usize, out: &mut Vec<Vertex>) {
    let p = clamp01(progress);
    let rows = rows.max(1);
    let edge = target.edge;
    let (win_far, win_near, win_lo, win_hi) = to_axes(window, edge);
    let (tgt_far, tgt_near, tgt_lo, tgt_hi) = to_axes(target.rect, edge);

    // Um ícone mais largo que a janela não pode alargá-la.
    let half = (tgt_hi - tgt_lo).min(win_hi - win_lo) / 2.0;
    let mid = (tgt_lo + tgt_hi) / 2.0;

    // Fase 1: os lados entortam enquanto a ponta de baixo alcança o ícone.
    // Fase 2: a ponta de cima segue pelo funil, acelerando.
    let bend = smooth(fase(p, 0.0, 0.5));
    let pull = fase(p, 0.2, 1.0).powi(2);
    // Uma janela que começa depois do ícone viraria do avesso se as pontas andassem separadas.
    let reach = if tgt_near >= win_near || win_far <= tgt_far { bend } else { pull };
    let near = lerp(win_near, tgt_near, reach);
    let far = lerp(win_far, tgt_far, pull);

    // O funil fica parado e termina no ícone. Uma janela que invada o Dock não deixa espaço para
    // ele, então o funil passa a começar acima da janela.
    let neck = tgt_far;
    let mouth = win_far.min(neck - (win_near - win_far) / 2.0);

    out.clear();
    out.reserve((rows + 1) * 2);
    for i in 0..=rows {
        let s = i as f32 / rows as f32;
        let along = lerp(far, near, s);
        let squeeze = bend * smooth(clamp01((along - mouth) / (neck - mouth)));
        let span = [lerp(win_lo, mid - half, squeeze), lerp(win_hi, mid + half, squeeze)];
        for (k, across) in span.into_iter().enumerate() {
            let k = k as f32;
            let (pos, uv) = match edge {
                Edge::Bottom => ([across, along], [k, s]),
                Edge::Top => ([across, -along], [k, 1.0 - s]),
                Edge::Right => ([along, across], [s, k]),
                Edge::Left => ([-along, across], [1.0 - s, k]),
            };
            out.push(Vertex { pos, uv, span });
        }
    }
}

/// (far, near, low, high), com retângulos degenerados crescidos para um pixel.
fn to_axes(r: Rect, edge: Edge) -> (f32, f32, f32, f32) {
    let (l, t) = (r.l as f32, r.t as f32);
    let (r, b) = ((r.r as f32).max(l + 1.0), (r.b as f32).max(t + 1.0));
    match edge {
        Edge::Bottom => (t, b, l, r),
        Edge::Top => (-b, -t, l, r),
        Edge::Right => (l, r, t, b),
        Edge::Left => (-r, -l, t, b),
    }
}

/// Também mapeia NaN para 0.
fn clamp01(x: f32) -> f32 {
    x.max(0.0).min(1.0)
}

fn fase(p: f32, start: f32, end: f32) -> f32 {
    clamp01((p - start) / (end - start))
}

fn smooth(x: f32) -> f32 {
    x * x * (3.0 - 2.0 * x)
}

/// Esta forma é exata nas duas pontas.
fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a * (1.0 - t) + b * t
}

/// Cresce a fita para que a borda antisserrilhada, que fica metade para fora do contorno, seja
/// rasterizada. A textura e o contorno vêm de `span` e `uv`, então a figura em si não cresce.
fn add_feather_margin(v: &mut [Vertex], sideways: bool) {
    const MARGIN: f32 = 1.5;
    let (along, across) = if sideways { (0, 1) } else { (1, 0) };
    let last = v.len() / 2 - 1;

    // Contornos íngremes precisam de margem maior no eixo paralelo para dar MARGIN na perpendicular.
    let step = (v[2].pos[along] - v[0].pos[along]).abs().max(0.01);
    let mut before = 0.0f32;
    for row in 0..=last {
        let after = if row < last {
            let (a, b) = (v[row * 2].span, v[row * 2 + 2].span);
            (b[0] - a[0]).abs().max((b[1] - a[1]).abs()) / step
        } else {
            0.0
        };
        let margin = (MARGIN * (1.0 + before.max(after))).min(100.0);
        v[row * 2].pos[across] -= margin;
        v[row * 2 + 1].pos[across] += margin;
        before = after;
    }

    // Continua a primeira e a última linha para além das pontas.
    let extend = MARGIN / step;
    for (end, inner) in [(0, 2), (1, 3), (last * 2, last * 2 - 2), (last * 2 + 1, last * 2 - 1)] {
        let (a, b) = (v[end], v[inner]);
        let beyond = |a: f32, b: f32| a + (a - b) * extend;
        v[end].pos[along] = beyond(a.pos[along], b.pos[along]);
        v[end].uv[along] = beyond(a.uv[along], b.uv[along]);
        // Limitada para que uma ponta curta e muito curvada não vire a linha do avesso.
        if extend < 1.0 {
            v[end].span = [beyond(a.span[0], b.span[0]), beyond(a.span[1], b.span[1])];
        }
    }
}

// ---------------------------------------------------------------- shader (genie/shaders.hlsl)

/// Uniformes, no layout do cbuffer `Frame` do shader.
#[repr(C)]
#[derive(Default, Clone, Copy)]
struct Frame {
    origin: [f32; 2],
    to_clip: [f32; 2],
    size: [f32; 2],
    radius: f32,
    opacity: f32,
    sideways: f32,
    unused: f32,
    pixel: [f32; 2],
}

/// HLSL do GenieEffect (src/shaders.hlsl).
const SHADER: &str = r#"
// Must match `Frame` in renderer.rs.
cbuffer Frame : register(b0) {
    float2 origin;     // overlay position on screen
    float2 to_clip;    // 2 / overlay size
    float2 size;       // window size in pixels
    float  radius;     // corner radius in pixels
    float  opacity;
    float  sideways;   // 1 when the taskbar is on the left or right
    float  unused;
    float2 pixel;      // screen pixels per buffer pixel; above 1 when a big overlay is drawn smaller
};
Texture2D    window : register(t0);
SamplerState smp    : register(s0);

struct V2P {
    float4 pos  : SV_Position;
    float2 uv   : TEXCOORD0;
    float2 span : TEXCOORD1; // where this row starts and ends, in overlay pixels
};

V2P vs_main(float2 pos : POSITION, float2 uv : TEXCOORD0, float2 span : TEXCOORD1) {
    V2P o;
    float2 p = (pos - origin) * to_clip - 1;
    o.pos = float4(p.x, -p.y, 0, 1);
    o.uv = uv;
    o.span = span - (sideways > 0.5 ? origin.y : origin.x);
    return o;
}

float4 ps_main(V2P i) : SV_Target {
    // Interpolated texture coordinates would differ between the two triangles of a trapezoid and
    // zigzag. Along a row the exact position is known, so compute it here instead.
    float2 uv = i.uv;
    float2 pos = i.pos.xy * pixel;
    if (sideways > 0.5) uv.y = (pos.y - i.span.x) / (i.span.y - i.span.x);
    else                uv.x = (pos.x - i.span.x) / (i.span.y - i.span.x);

    // Distance to the rounded window outline in window pixels; its gradient converts that to
    // screen pixels, which yields a one pixel wide antialiased edge however bent the outline is.
    float2 q = abs(uv - 0.5) * size - (size * 0.5 - radius);
    float  d = length(max(q, 0)) + min(max(q.x, q.y), 0) - radius;
    float  coverage = saturate(0.5 - d / max(length(float2(ddx(d), ddy(d))), 1e-6));

    // Captured pixels are opaque but may carry a zero alpha channel, so it is ignored.
    return float4(window.Sample(smp, uv).rgb, 1) * (coverage * opacity);
}
"#;

type D3DCompileFn = unsafe extern "system" fn(
    p_src_data: *const c_void,
    src_data_size: usize,
    p_source_name: PCSTR,
    p_defines: *const c_void,
    p_include: *const c_void,
    p_entrypoint: PCSTR,
    p_target: PCSTR,
    flags1: u32,
    flags2: u32,
    pp_code: *mut Option<ID3DBlob>,
    pp_error_msgs: *mut Option<ID3DBlob>,
) -> HRESULT;

fn compile_hlsl(entry: PCSTR, target: PCSTR) -> std::result::Result<Vec<u8>, String> {
    unsafe {
        let m = LoadLibraryW(w!("d3dcompiler_47.dll")).map_err(|e| format!("LoadLibraryW d3dcompiler_47: {e}"))?;
        let proc_ptr = GetProcAddress(m, s!("D3DCompile")).ok_or_else(|| "D3DCompile missing".to_string())?;
        let f: D3DCompileFn = std::mem::transmute(proc_ptr);
        let mut code: Option<ID3DBlob> = None;
        let mut errs: Option<ID3DBlob> = None;
        let hr = f(
            SHADER.as_ptr() as *const c_void,
            SHADER.len(),
            PCSTR::null(),
            std::ptr::null(),
            std::ptr::null(),
            entry,
            target,
            0,
            0,
            &mut code,
            &mut errs,
        );
        if hr.is_err() {
            let msg = errs
                .map(|b| String::from_utf8_lossy(std::slice::from_raw_parts(b.GetBufferPointer() as *const u8, b.GetBufferSize())).into_owned())
                .unwrap_or_else(|| format!("hr=0x{:08x}", hr.0 as u32));
            return Err(msg);
        }
        let b = code.ok_or_else(|| "empty shader blob".to_string())?;
        Ok(std::slice::from_raw_parts(b.GetBufferPointer() as *const u8, b.GetBufferSize()).to_vec())
    }
}

static SHADER_CACHE: std::sync::Mutex<Option<(Vec<u8>, Vec<u8>)>> = std::sync::Mutex::new(None);
static PREWARM_STARTED: AtomicBool = AtomicBool::new(false);

fn get_or_compile_shaders_with<F>(
    cache: &std::sync::Mutex<Option<(Vec<u8>, Vec<u8>)>>,
    compile: F,
) -> std::result::Result<(Vec<u8>, Vec<u8>), String>
where
    F: FnOnce() -> std::result::Result<(Vec<u8>, Vec<u8>), String>,
{
    if let Some(hit) = cache.lock().unwrap().as_ref().cloned() {
        return Ok(hit);
    }
    let compiled = compile()?;
    let mut guard = cache.lock().unwrap();
    if let Some(hit) = guard.as_ref().cloned() {
        return Ok(hit);
    }
    *guard = Some(compiled.clone());
    Ok(compiled)
}

fn compiled_shaders() -> std::result::Result<(Vec<u8>, Vec<u8>), String> {
    get_or_compile_shaders_with(&SHADER_CACHE, || {
        let vs = compile_hlsl(s!("vs_main\0"), s!("vs_4_0\0"))?;
        let ps = compile_hlsl(s!("ps_main\0"), s!("ps_4_0\0"))?;
        Ok((vs, ps))
    })
}

pub fn prewarm_shaders() {
    if !PREWARM_STARTED.swap(true, Ordering::Relaxed) {
        let _ = std::thread::Builder::new().name("genio-gpu-prewarm".into()).spawn(|| {
            let _ = compiled_shaders();
        });
    }
}

// ---------------------------------------------------------------- cena e motor

/// O que uma animação desenha, e onde.
#[derive(Clone, Copy)]
struct Scene {
    window: Rect,
    target: Target,
    /// Área da tela ocupada pelo overlay (união janela + alvo, com a folga).
    area: Rect,
    /// Tamanho do buffer da swapchain (pode ser menor que `area`; o compositor estica).
    buffer: (u32, u32),
    radius: f32,
}

impl Scene {
    fn new(window: Rect, target: Target, radius: f32) -> Self {
        let u = if target.rect.is_empty() { window } else { window.union(&target.rect) };
        let area = Rect { l: u.l - PADDING, t: u.t - PADDING, r: u.r + PADDING, b: u.b + PADDING };
        let (w, h) = (area.w().max(1) as f32, area.h().max(1) as f32);
        let k = (MAX_PIXELS / (w * h)).sqrt().min(1.0);
        // piso (e não teto): com o teto o buffer podia passar um pouco do orçamento (2,402,400 px no 3200x1920)
        let buffer = (((w * k).floor() as u32).max(1), ((h * k).floor() as u32).max(1));
        Self { window, target, area, buffer, radius }
    }

    fn sideways(&self) -> bool {
        matches!(self.target.edge, Edge::Left | Edge::Right)
    }
}

struct Motor {
    hwnd: HWND,
    dev: ID3D11Device,
    ctx: ID3D11DeviceContext,
    dcomp: IDCompositionDevice,
    visual: IDCompositionVisual,
    _target: IDCompositionTarget,
    vs: ID3D11VertexShader,
    ps: ID3D11PixelShader,
    layout: ID3D11InputLayout,
    vbuf: ID3D11Buffer,
    cbuf: ID3D11Buffer,
    sampler: ID3D11SamplerState,
    raster: ID3D11RasterizerState,
    // animação corrente
    active: bool,
    restore: bool,
    target_hwnd: HWND,
    t0: f64,
    duration: f32,
    raised: bool,
    hide_gen: u32,
    // sessão (swapchain/textura de uma animação; some no fim dela)
    scene: Option<Scene>,
    swap: Option<IDXGISwapChain2>,
    rtv: Option<ID3D11RenderTargetView>,
    srv: Option<ID3D11ShaderResourceView>,
    vertices: Vec<Vertex>,
}

static GS: Global<Option<Motor>> = Global::new(None);
static ACTIVE_FLAG: AtomicBool = AtomicBool::new(false);

fn motor() -> Option<&'static mut Motor> {
    GS.get().as_mut()
}

/// Prefere a GPU integrada: é de sobra para uma fita texturizada, gasta bem menos memória que o
/// driver de uma placa dedicada e não acorda a dedicada.
fn create_device() -> Result<(ID3D11Device, ID3D11DeviceContext)> {
    let low_power = unsafe {
        CreateDXGIFactory1::<IDXGIFactory6>()
            .and_then(|f| f.EnumAdapterByGpuPreference::<IDXGIAdapter>(0, DXGI_GPU_PREFERENCE_MINIMUM_POWER))
    };
    low_power
        .and_then(|adapter| create_device_on(Some(&adapter), D3D_DRIVER_TYPE_UNKNOWN))
        .or_else(|_| create_device_on(None, D3D_DRIVER_TYPE_HARDWARE))
        .or_else(|_| create_device_on(None, D3D_DRIVER_TYPE_WARP))
}

fn create_device_on(adapter: Option<&IDXGIAdapter>, kind: D3D_DRIVER_TYPE) -> Result<(ID3D11Device, ID3D11DeviceContext)> {
    let (mut device, mut context) = (None, None);
    unsafe {
        D3D11CreateDevice(
            adapter,
            kind,
            HMODULE::default(),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_SINGLETHREADED,
            Some(&[D3D_FEATURE_LEVEL_11_0, D3D_FEATURE_LEVEL_10_1, D3D_FEATURE_LEVEL_10_0]),
            D3D11_SDK_VERSION,
            Some(&mut device),
            None,
            Some(&mut context),
        )?;
    }
    device.zip(context).ok_or_else(|| E_FAIL.into())
}

/// Transforma os parâmetros de saída opcionais do D3D11 num Result simples.
fn create<T>(f: impl FnOnce(*mut Option<T>) -> Result<()>) -> Result<T> {
    let mut out = None;
    f(&mut out)?;
    out.ok_or_else(|| E_FAIL.into())
}

fn dynamic_buffer(device: &ID3D11Device, bytes: usize, bind: D3D11_BIND_FLAG) -> Result<ID3D11Buffer> {
    let desc = D3D11_BUFFER_DESC {
        ByteWidth: bytes as u32,
        Usage: D3D11_USAGE_DYNAMIC,
        BindFlags: bind.0 as u32,
        CPUAccessFlags: D3D11_CPU_ACCESS_WRITE.0 as u32,
        ..Default::default()
    };
    create(|out| unsafe { device.CreateBuffer(&desc, None, Some(out)) })
}

unsafe extern "system" fn gpu_proc(h: HWND, m: u32, w_: WPARAM, l: LPARAM) -> LRESULT {
    match m {
        WM_NCHITTEST => LRESULT(HTTRANSPARENT as isize),
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_TIMER if w_.0 == T_GUARD => {
            watchdog();
            LRESULT(0)
        }
        WM_TIMER if w_.0 == T_RELEASE => {
            let _ = KillTimer(h, T_RELEASE);
            if let Some(g) = motor() {
                if !g.active {
                    relaxar(g);
                }
            }
            LRESULT(0)
        }
        WM_GG_FRAME => {
            ui::frame_ack(h, WM_GG_FRAME);
            tick_frame();
            LRESULT(0)
        }
        WM_GG_HIDE_CAP => {
            if let Some(g) = motor() {
                if g.active && w_.0 == g.hide_gen as usize {
                    genio::hide_cap();
                }
            }
            LRESULT(0)
        }
        _ => DefWindowProcW(h, m, w_, l),
    }
}

/// Devolve os caches do driver depois de um tempo parado (o aparelho fica para a próxima).
fn relaxar(g: &Motor) {
    if let Ok(device) = g.dev.cast::<IDXGIDevice3>() {
        unsafe { device.Trim() };
    }
}

/// Cria janela, aparelho e recursos fixos (uma vez por vida do motor).
fn construir(hi: HINSTANCE) -> std::result::Result<Motor, String> {
    let (dev, ctx) = create_device().map_err(|e| format!("D3D11CreateDevice: {e}"))?;
    let (vsb, psb) = compiled_shaders()?;

    let (attribute, offset): (fn(PCSTR, u32, u32) -> D3D11_INPUT_ELEMENT_DESC, [u32; 3]) = (
        |name, index, offset| D3D11_INPUT_ELEMENT_DESC {
            SemanticName: name,
            SemanticIndex: index,
            Format: DXGI_FORMAT_R32G32_FLOAT,
            AlignedByteOffset: offset,
            InputSlotClass: D3D11_INPUT_PER_VERTEX_DATA,
            ..Default::default()
        },
        [0, 8, 16],
    );
    let attributes = [
        attribute(s!("POSITION\0"), 0, offset[0]),
        attribute(s!("TEXCOORD\0"), 0, offset[1]),
        attribute(s!("TEXCOORD\0"), 1, offset[2]),
    ];
    // As linhas são esmagadas muito mais no eixo paralelo do que no outro; filtragem trilinear
    // simples borraria.
    let sampler = D3D11_SAMPLER_DESC {
        Filter: D3D11_FILTER_ANISOTROPIC,
        AddressU: D3D11_TEXTURE_ADDRESS_CLAMP,
        AddressV: D3D11_TEXTURE_ADDRESS_CLAMP,
        AddressW: D3D11_TEXTURE_ADDRESS_CLAMP,
        MaxAnisotropy: 8,
        ComparisonFunc: D3D11_COMPARISON_NEVER,
        MaxLOD: f32::MAX,
        ..Default::default()
    };
    let rasterizer = D3D11_RASTERIZER_DESC {
        FillMode: D3D11_FILL_SOLID,
        CullMode: D3D11_CULL_NONE,
        DepthClipEnable: true.into(),
        ..Default::default()
    };
    let motor = unsafe {
        // Primeiro o que só depende do aparelho; a janela fica para o fim, para não sobrar janela
        // criada se algum recurso falhar.
        let vs = create(|out| dev.CreateVertexShader(&vsb, None, Some(out))).map_err(|e| format!("VS: {e}"))?;
        let ps = create(|out| dev.CreatePixelShader(&psb, None, Some(out))).map_err(|e| format!("PS: {e}"))?;
        let layout = create(|out| dev.CreateInputLayout(&attributes, &vsb, Some(out))).map_err(|e| format!("layout: {e}"))?;
        let vbuf = dynamic_buffer(&dev, VERTICES * size_of::<Vertex>(), D3D11_BIND_VERTEX_BUFFER).map_err(|e| format!("vbuf: {e}"))?;
        let cbuf = dynamic_buffer(&dev, size_of::<Frame>(), D3D11_BIND_CONSTANT_BUFFER).map_err(|e| format!("cbuf: {e}"))?;
        let sampler_state = create(|out| dev.CreateSamplerState(&sampler, Some(out))).map_err(|e| format!("sampler: {e}"))?;
        let raster_state = create(|out| dev.CreateRasterizerState(&rasterizer, Some(out))).map_err(|e| format!("raster: {e}"))?;
        let composition: IDCompositionDevice =
            DCompositionCreateDevice(&dev.cast::<IDXGIDevice>().map_err(|e| format!("IDXGIDevice: {e}"))?).map_err(|e| format!("DCompositionCreateDevice: {e}"))?;
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(gpu_proc),
            hInstance: hi,
            lpszClassName: w!("ShellGenioGpu"),
            ..Default::default()
        });
        let hwnd = CreateWindowExW(
            WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOPMOST | WS_EX_TRANSPARENT | WS_EX_LAYERED | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
            w!("ShellGenioGpu"),
            w!(""),
            WS_POPUP,
            0,
            0,
            8,
            8,
            None,
            None,
            hi,
            None,
        )
        .map_err(|e| format!("CreateWindowExW: {e}"))?;
        let target = match composition.CreateTargetForHwnd(hwnd, true) {
            Ok(t) => t,
            Err(e) => {
                let _ = DestroyWindow(hwnd);
                return Err(format!("CreateTargetForHwnd: {e}"));
            }
        };
        let visual = match composition.CreateVisual() {
            Ok(v) => v,
            Err(e) => {
                let _ = DestroyWindow(hwnd);
                return Err(format!("CreateVisual: {e}"));
            }
        };
        if let Err(e) = target.SetRoot(&visual) {
            let _ = DestroyWindow(hwnd);
            return Err(format!("SetRoot: {e}"));
        }
        Motor {
            hwnd,
            dev,
            ctx,
            dcomp: composition,
            visual,
            _target: target,
            vs,
            ps,
            layout,
            vbuf,
            cbuf,
            sampler: sampler_state,
            raster: raster_state,
            active: false,
            restore: false,
            target_hwnd: HWND::default(),
            t0: 0.0,
            duration: genio::DURATION,
            raised: false,
            hide_gen: 0,
            scene: None,
            swap: None,
            rtv: None,
            srv: None,
            vertices: Vec::with_capacity(VERTICES),
        }
    };
    apps::ours().push(motor.hwnd);
    Ok(motor)
}

fn ensure_init(hi: HINSTANCE) -> Option<&'static mut Motor> {
    if motor().is_some() {
        return motor();
    }
    match construir(hi) {
        Ok(m) => {
            *GS.get() = Some(m);
            motor()
        }
        Err(e) => {
            log!("gênio_gpu: motor não criado: {e}");
            None
        }
    }
}

/// Desfaz janela e aparelho (erro de GPU, aparelho perdido). A próxima animação cria de novo.
fn reset() {
    let hwnd = motor().map(|g| g.hwnd);
    *GS.get() = None;
    ACTIVE_FLAG.store(false, Ordering::Relaxed);
    if let Some(h) = hwnd {
        if !h.0.is_null() {
            ui::frame_clock(h, WM_GG_FRAME, false);
            apps::ours().retain(|&v| v != h);
            unsafe {
                let _ = KillTimer(h, T_GUARD);
                let _ = KillTimer(h, T_RELEASE);
                let _ = DestroyWindow(h);
            }
        }
    }
}

fn write_buffer<T>(ctx: &ID3D11DeviceContext, buffer: &ID3D11Buffer, data: &[T]) -> Result<()> {
    let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
    unsafe {
        ctx.Map(buffer, 0, D3D11_MAP_WRITE_DISCARD, 0, Some(&mut mapped))?;
        std::ptr::copy_nonoverlapping(data.as_ptr().cast::<u8>(), mapped.pData.cast::<u8>(), size_of_val(data));
        ctx.Unmap(buffer, 0);
    }
    Ok(())
}

/// Sobe a foto para a GPU com mipmaps, passando por uma textura de passagem pequena (em faixas de
/// `BAND` linhas): `UpdateSubresource` seria mais simples, mas o driver guardaria uma cópia
/// inteira da foto por segundos.
unsafe fn upload_photo(g: &Motor, w: u32, h: u32, px: &[u32]) -> Result<ID3D11ShaderResourceView> {
    if w == 0 || h == 0 || px.len() < w as usize * h as usize {
        return Err(Error::new(E_INVALIDARG, "bad bitmap"));
    }
    let bgra: &[u8] = std::slice::from_raw_parts(px.as_ptr() as *const u8, w as usize * h as usize * 4);
    let desc = D3D11_TEXTURE2D_DESC {
        Width: w,
        Height: h,
        MipLevels: MIP_LEVELS.min(w.max(h).ilog2() + 1),
        ArraySize: 1,
        Format: DXGI_FORMAT_B8G8R8A8_UNORM,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Usage: D3D11_USAGE_DEFAULT,
        BindFlags: (D3D11_BIND_SHADER_RESOURCE | D3D11_BIND_RENDER_TARGET).0 as u32,
        MiscFlags: D3D11_RESOURCE_MISC_GENERATE_MIPS.0 as u32,
        ..Default::default()
    };
    let texture: ID3D11Texture2D = create(|out| g.dev.CreateTexture2D(&desc, None, Some(out)))?;
    let view = create(|out| g.dev.CreateShaderResourceView(&texture, None, Some(out)))?;
    let staging_desc = D3D11_TEXTURE2D_DESC {
        Height: BAND.min(h),
        MipLevels: 1,
        Usage: D3D11_USAGE_STAGING,
        BindFlags: 0,
        CPUAccessFlags: D3D11_CPU_ACCESS_WRITE.0 as u32,
        MiscFlags: 0,
        ..desc
    };
    let staging: ID3D11Texture2D = create(|out| g.dev.CreateTexture2D(&staging_desc, None, Some(out)))?;
    let stride = w as usize * 4;
    for (i, band) in bgra[..stride * h as usize].chunks(stride * BAND as usize).enumerate() {
        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        g.ctx.Map(&staging, 0, D3D11_MAP_WRITE, 0, Some(&mut mapped))?;
        for (y, row) in band.chunks_exact(stride).enumerate() {
            let to = mapped.pData.cast::<u8>().add(y * mapped.RowPitch as usize);
            std::ptr::copy_nonoverlapping(row.as_ptr(), to, stride);
        }
        g.ctx.Unmap(&staging, 0);
        let rows = (band.len() / stride) as u32;
        let area = D3D11_BOX { left: 0, top: 0, front: 0, right: w, bottom: rows, back: 1 };
        g.ctx.CopySubresourceRegion(&texture, 0, 0, i as u32 * BAND, 0, &staging, 0, Some(&area));
    }
    g.ctx.GenerateMips(&view);
    g.ctx.Flush();
    Ok(view)
}

/// Uma swapchain de composição por animação (flip-discard, premultiplicada, fila de 1 quadro).
unsafe fn criar_swapchain(g: &Motor, scene: Scene) -> Result<IDXGISwapChain2> {
    let desc = DXGI_SWAP_CHAIN_DESC1 {
        Width: scene.buffer.0,
        Height: scene.buffer.1,
        Format: DXGI_FORMAT_B8G8R8A8_UNORM,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
        BufferCount: 2,
        Scaling: DXGI_SCALING_STRETCH,
        SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD,
        AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED,
        ..Default::default()
    };
    let factory: IDXGIFactory2 = g.dev.cast::<IDXGIDevice>()?.GetAdapter()?.GetParent()?;
    let swap: IDXGISwapChain2 = factory.CreateSwapChainForComposition(&g.dev, &desc, None)?.cast()?;
    // Sem `SetMaximumFrameLatency`: só vale em swapchain criada com
    // DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT; sem a flag ele devolve DXGI_ERROR_INVALID_CALL
    // (0x887A0001) e o motor nem começava (shell.log 25/12/2026 00:55-01:04: `gênio_gpu: início falhou`).
    // O limite de fila padrão já é 1 quadro.
    Ok(swap)
}

/// Renderiza um quadro com a malha da referência: `mesh` + margem de pena, uniformes `Frame`,
/// triângulo em fita sobre o render target da swapchain.
fn render_at(g: &mut Motor, progress: f32) -> Result<()> {
    let Some(scene) = g.scene else { return Err(Error::new(E_UNEXPECTED, "sem cena")) };
    let Some(rtv) = g.rtv.clone() else { return Err(Error::new(E_UNEXPECTED, "sem render target")) };
    let Some(srv) = g.srv.clone() else { return Err(Error::new(E_UNEXPECTED, "sem textura")) };
    let mut vertices = std::mem::take(&mut g.vertices);
    mesh(scene.window, scene.target, progress, ROWS, &mut vertices);
    add_feather_margin(&mut vertices, scene.sideways());
    let (w, h) = (scene.area.w() as f32, scene.area.h() as f32);
    let (bw, bh) = (scene.buffer.0 as f32, scene.buffer.1 as f32);
    let frame = Frame {
        origin: [scene.area.l as f32, scene.area.t as f32],
        to_clip: [2.0 / w, 2.0 / h],
        size: [scene.window.w() as f32, scene.window.h() as f32],
        radius: scene.radius,
        opacity: opacity(progress),
        sideways: scene.sideways() as u8 as f32,
        unused: 0.0,
        pixel: [w / bw, h / bh],
    };
    let r = (|| -> Result<()> {
        write_buffer(&g.ctx, &g.vbuf, &vertices)?;
        write_buffer(&g.ctx, &g.cbuf, &[frame])?;
        unsafe {
            g.ctx.ClearRenderTargetView(&rtv, &[0.0; 4]);
            g.ctx.OMSetRenderTargets(Some(&[Some(rtv.clone())]), None);
            let vp = D3D11_VIEWPORT {
                TopLeftX: 0.0,
                TopLeftY: 0.0,
                Width: bw,
                Height: bh,
                MinDepth: 0.0,
                MaxDepth: 1.0,
            };
            g.ctx.RSSetViewports(Some(&[vp]));
            g.ctx.RSSetState(&g.raster);
            g.ctx.IASetInputLayout(&g.layout);
            g.ctx.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP);
            let (stride, offset) = (size_of::<Vertex>() as u32, 0u32);
            g.ctx.IASetVertexBuffers(0, 1, Some(&Some(g.vbuf.clone())), Some(&stride), Some(&offset));
            g.ctx.VSSetShader(&g.vs, None);
            g.ctx.VSSetConstantBuffers(0, Some(&[Some(g.cbuf.clone())]));
            g.ctx.PSSetShader(&g.ps, None);
            g.ctx.PSSetConstantBuffers(0, Some(&[Some(g.cbuf.clone())]));
            g.ctx.PSSetShaderResources(0, Some(&[Some(srv.clone())]));
            g.ctx.PSSetSamplers(0, Some(&[Some(g.sampler.clone())]));
            g.ctx.Draw(vertices.len() as u32, 0);
            g.ctx.PSSetShaderResources(0, Some(&[None]));
            g.ctx.OMSetRenderTargets(None, None);
        }
        Ok(())
    })();
    g.vertices = vertices;
    r
}

fn apresentar(g: &Motor) -> Result<()> {
    let Some(swap) = &g.swap else { return Err(Error::new(E_UNEXPECTED, "sem swapchain")) };
    unsafe { swap.Present(0, DXGI_PRESENT(0)).ok() }
}

/// Começa uma sessão: foto na GPU, swapchain do tamanho da cena, primeiro quadro já apresentado
/// antes de a janela aparecer (assim ela nunca pisca vazia), e só então o overlay vai para a tela.
fn iniciar_sessao(g: &mut Motor, scene: Scene, px: &[u32], w: u32, h: u32, restore: bool) -> Result<()> {
    let srv = unsafe { upload_photo(g, w, h, px)? };
    g.srv = Some(srv);
    let swap = unsafe { criar_swapchain(g, scene)? };
    let buffer: ID3D11Texture2D = unsafe { swap.GetBuffer(0)? };
    let rtv = create(|out| unsafe { g.dev.CreateRenderTargetView(&buffer, None, Some(out)) })?;
    g.scene = Some(scene);
    g.swap = Some(swap);
    g.rtv = Some(rtv);
    render_at(g, if restore { 1.0 } else { 0.0 })?;
    apresentar(g)?;
    unsafe {
        let scale = Matrix3x2 {
            M11: scene.area.w() as f32 / scene.buffer.0 as f32,
            M22: scene.area.h() as f32 / scene.buffer.1 as f32,
            ..Default::default()
        };
        g.visual.SetTransform2(&scale)?;
        if let Some(swap) = g.swap.as_ref() {
            g.visual.SetContent(swap)?;
        }
        g.dcomp.Commit()?;
        let _ = SetWindowPos(
            g.hwnd,
            HWND_TOPMOST,
            scene.area.l,
            scene.area.t,
            scene.area.w(),
            scene.area.h(),
            SWP_NOACTIVATE | SWP_NOREDRAW | SWP_SHOWWINDOW,
        );
    }
    Ok(())
}

/// Fecha a sessão da animação: o visual solta a swapchain e o D3D11 solta os buffers na hora.
fn encerrar_sessao(g: &mut Motor) {
    unsafe {
        let _ = g.visual.SetContent(None);
        let _ = g.dcomp.Commit();
    }
    g.swap = None;
    g.rtv = None;
    g.srv = None;
    g.scene = None;
    unsafe {
        g.ctx.ClearState();
        g.ctx.Flush();
    }
}

fn transition_duration(speed: f32) -> f32 {
    genio::DURATION * speed
}

// Marca a passagem antes de devolver a janela de verdade, que pode despachar mensagens.
fn advance(elapsed: f32, duration: f32, restore: bool, raised: &mut bool) -> (f32, bool) {
    let u = (elapsed / duration).clamp(0.0, 1.0);
    let raise = restore && !*raised && u >= 0.45;
    *raised |= raise;
    (u, raise)
}

fn tick_frame() {
    let Some(g) = motor() else { return };
    if !g.active {
        return;
    }
    let elapsed = ((anim::now() - g.t0) / 1000.0) as f32;
    let (dur, restore) = (g.duration, g.restore);
    let (u, raise) = advance(elapsed, dur, restore, &mut g.raised);
    // Ritmo e fases da referência: o progresso passa por `ease` e a malha já tem as suas fases
    // (curva e puxão); na volta é o mesmo caminho ao contrário.
    let p = if restore { ease(1.0 - u) } else { ease(u) };
    if raise {
        genio::real_back();
        unsafe {
            let _ = SetWindowPos(g.hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        }
        dock::raise();
    }
    let ok = render_at(g, p).and_then(|()| apresentar(g)).is_ok();
    if !ok {
        finish();
        reset();
    } else if u >= 1.0 {
        finish();
    }
}

pub fn busy(h: HWND) -> bool {
    ACTIVE_FLAG.load(Ordering::Relaxed) && motor().is_some_and(|g| g.target_hwnd == h)
}

pub fn phase(h: HWND) -> i32 {
    if busy(h) {
        if motor().is_some_and(|g| g.restore) {
            2
        } else {
            1
        }
    } else {
        0
    }
}

pub fn is_active() -> bool {
    ACTIVE_FLAG.load(Ordering::Relaxed)
}

pub fn watchdog() {
    let Some(g) = motor() else { return };
    if g.active && anim::now() - g.t0 > f64::from(g.duration) * 1000.0 + 500.0 {
        finish();
    }
}

pub fn finish() {
    let Some(g) = motor() else { return };
    if !g.active {
        return;
    }
    let hwnd = g.hwnd;
    g.active = false;
    g.hide_gen = g.hide_gen.wrapping_add(1);
    ACTIVE_FLAG.store(false, Ordering::Relaxed);
    ui::frame_clock(hwnd, WM_GG_FRAME, false);
    unsafe {
        let _ = KillTimer(hwnd, T_GUARD);
        let _ = ShowWindow(hwnd, SW_HIDE);
        let _ = SetTimer(hwnd, T_RELEASE, 2000, None);
    }
    encerrar_sessao(g);
    genio::hide_cap();
    genio::end_common();
}

/// Começa o gênio na GPU: foto da janela (`genio::capture_raw`), geometria do GenieEffect e
/// swapchain de composição. `false` deixa o chamador cair no compositor ou no motor antigo.
pub fn start(hi: HINSTANCE, target_h: HWND, _ov_rect: RECT, restore: bool) -> bool {
    if ACTIVE_FLAG.load(Ordering::Relaxed) {
        finish();
    }
    let Some(g) = ensure_init(hi) else { return false };
    let Some((win, slot)) = genio::alvo_geometria() else { return false };
    let window = Rect::from(win);
    let target = Target { rect: Rect::from(slot), edge: Edge::Bottom };
    if window.is_empty() || target.rect.is_empty() {
        return false;
    }
    let Some((px, w, h, radius)) = genio::capture_raw(target_h, !restore) else { return false };
    if w <= 0 || h <= 0 {
        genio::hide_cap();
        return false;
    }
    let scene = Scene::new(window, target, radius);
    if let Err(e) = iniciar_sessao(g, scene, &px, w as u32, h as u32, restore) {
        log!("gênio_gpu: início falhou: {e}");
        genio::hide_cap();
        reset();
        return false;
    }
    let Some(g) = motor() else { return false };
    g.raised = false;
    g.duration = transition_duration(anim::velocidade());
    g.restore = restore;
    g.target_hwnd = target_h;
    g.t0 = anim::now();
    unsafe {
        let _ = KillTimer(g.hwnd, T_RELEASE);
        if SetTimer(g.hwnd, T_GUARD, 250, None) == 0 {
            genio::hide_cap();
            reset();
            return false;
        }
    }
    g.active = true;
    ACTIVE_FLAG.store(true, Ordering::Relaxed);
    dock::raise();
    if !restore {
        let g = motor().expect("motor ativo");
        g.hide_gen = g.hide_gen.wrapping_add(1);
        genio::schedule_async_flush_post(g.hwnd, WM_GG_HIDE_CAP, g.hide_gen);
    }
    if let Some(g) = motor() {
        ui::frame_clock(g.hwnd, WM_GG_FRAME, true);
    }
    dock::update();
    true
}

#[cfg(test)]
mod genio_gpu_tests {
    use super::*;

    // ---------------------------------------------------------------- geometria (testes da referência)

    const TEST_ROWS: usize = 56;
    const EDGES: [Edge; 4] = [Edge::Bottom, Edge::Top, Edge::Left, Edge::Right];

    fn rect(l: i32, t: i32, r: i32, b: i32) -> Rect {
        Rect { l, t, r, b }
    }

    fn target(edge: Edge, at: i32) -> Target {
        let rect = match edge {
            Edge::Bottom => rect(at, 1032, at + 48, 1080),
            Edge::Top => rect(at, 0, at + 48, 48),
            Edge::Left => rect(0, at, 48, at + 48),
            Edge::Right => rect(1872, at, 1920, at + 48),
        };
        Target { rect, edge }
    }

    /// Centrada, fora para os dois lados, invadindo a barra, tela cheia, pequena e além do ícone.
    fn casos() -> Vec<(Rect, Target)> {
        let windows = [
            rect(400, 200, 1400, 900),
            rect(0, 0, 1920, 1080),
            rect(0, 0, 1920, 1032),
            rect(1500, 700, 1900, 1075),
            rect(20, 10, 420, 310),
            rect(900, 1040, 930, 1070),
            rect(-1800, -500, -900, 1300),
            rect(600, 1200, 1400, 1900),
        ];
        let mut all = vec![];
        for w in windows {
            for edge in EDGES {
                for at in [0, 500, 1000] {
                    all.push((w, target(edge, at)));
                }
            }
        }
        all
    }

    fn at(w: Rect, t: Target, p: f32) -> Vec<Vertex> {
        let mut v = vec![];
        mesh(w, t, p, TEST_ROWS, &mut v);
        v
    }

    fn bounds(v: &[Vertex]) -> [f32; 4] {
        v.iter().fold([f32::MAX, f32::MAX, f32::MIN, f32::MIN], |b, v| {
            [b[0].min(v.pos[0]), b[1].min(v.pos[1]), b[2].max(v.pos[0]), b[3].max(v.pos[1])]
        })
    }

    fn sideways(e: Edge) -> bool {
        matches!(e, Edge::Left | Edge::Right)
    }

    /// Posição no eixo em direção à barra/Dock.
    fn along(v: &Vertex, e: Edge) -> f32 {
        match e {
            Edge::Bottom => v.pos[1],
            Edge::Top => -v.pos[1],
            Edge::Right => v.pos[0],
            Edge::Left => -v.pos[0],
        }
    }

    #[test]
    fn starts_exactly_at_window() {
        for (w, t) in casos() {
            let v = at(w, t, 0.0);
            assert_eq!(v.len(), (TEST_ROWS + 1) * 2);
            assert_eq!(bounds(&v), [w.l as f32, w.t as f32, w.r as f32, w.b as f32]);
            for v in v {
                let expect = [w.l as f32 + v.uv[0] * w.w() as f32, w.t as f32 + v.uv[1] * w.h() as f32];
                assert!((v.pos[0] - expect[0]).abs() < 0.01 && (v.pos[1] - expect[1]).abs() < 0.01);
            }
        }
    }

    #[test]
    fn ends_inside_target() {
        for (w, t) in casos() {
            let b = bounds(&at(w, t, 1.0));
            let r = t.rect;
            assert!(b[0] >= r.l as f32 && b[1] >= r.t as f32 && b[2] <= r.r as f32 && b[3] <= r.b as f32, "{w:?} {t:?} {b:?}");
        }
    }

    #[test]
    fn stays_within_window_and_target_and_never_widens() {
        for (w, t) in casos() {
            let u = w.union(&t.rect);
            let width = if sideways(t.edge) { w.h() } else { w.w() } as f32;
            for i in 0..=100 {
                let v = at(w, t, i as f32 / 100.0);
                let b = bounds(&v);
                assert!(b[0] >= u.l as f32 - 0.01 && b[1] >= u.t as f32 - 0.01 && b[2] <= u.r as f32 + 0.01 && b[3] <= u.b as f32 + 0.01);
                assert!(v.iter().all(|v| v.span[1] - v.span[0] <= width + 0.01 && v.span[1] > v.span[0]));
            }
        }
    }

    #[test]
    fn rows_never_fold_over() {
        for (w, t) in casos() {
            for i in 0..=200 {
                let v = at(w, t, i as f32 / 200.0);
                for r in v.chunks(2).collect::<Vec<_>>().windows(2) {
                    assert!(along(&r[1][0], t.edge) > along(&r[0][0], t.edge), "{w:?} {t:?} step {i}");
                }
            }
        }
    }

    #[test]
    fn moves_continuously() {
        const STEPS: usize = 1000;
        for (w, t) in casos() {
            let u = w.union(&t.rect);
            let limit = 6.0 * u.w().max(u.h()) as f32 / STEPS as f32;
            let mut last = at(w, t, 0.0);
            for i in 1..=STEPS {
                let v = at(w, t, i as f32 / STEPS as f32);
                for (a, b) in last.iter().zip(&v) {
                    let d = (a.pos[0] - b.pos[0]).hypot(a.pos[1] - b.pos[1]);
                    assert!(d <= limit, "{w:?} {t:?} step {i}: {d} > {limit}");
                }
                last = v;
            }
        }
    }

    #[test]
    fn outline_has_no_kink() {
        let (w, t) = (rect(400, 200, 1400, 900), target(Edge::Bottom, 100));
        for i in 0..=100 {
            let v = at(w, t, i as f32 / 100.0);
            let left: Vec<_> = v.iter().step_by(2).collect();
            let angle = |a: &Vertex, b: &Vertex| (b.pos[0] - a.pos[0]).atan2(b.pos[1] - a.pos[1]);
            for r in left.windows(3) {
                let turn = (angle(r[1], r[2]) - angle(r[0], r[1])).abs().to_degrees();
                assert!(turn < 8.0, "step {i}: {turn}");
            }
        }
    }

    #[test]
    fn neck_reaches_button_width_before_the_far_end_arrives() {
        let (w, t) = (rect(400, 200, 1400, 900), target(Edge::Bottom, 900));
        let v = at(w, t, 0.5);
        let (first, last) = (v[0], v[v.len() - 1]);
        assert!(first.span[1] - first.span[0] > 800.0);
        assert_eq!(last.span, [900.0, 948.0]);
    }

    #[test]
    fn a_wide_button_does_not_widen_the_window() {
        let t = Target { rect: rect(0, 1032, 300, 1080), edge: Edge::Bottom };
        let v = at(rect(500, 100, 600, 200), t, 1.0);
        assert_eq!(v[0].span, [100.0, 200.0]);
    }

    #[test]
    fn degenerate_input_stays_finite() {
        let rects = [rect(0, 0, 0, 0), rect(5, 5, 5, 500), rect(9, 9, 3, 3), rect(0, 0, 1920, 1080)];
        for w in rects {
            for r in rects {
                for edge in EDGES {
                    for p in [f32::NAN, f32::NEG_INFINITY, -1.0, 0.0, 0.3, 0.7, 1.0, 2.0, f32::INFINITY] {
                        for rows in [0, 1, 64] {
                            let mut v = vec![];
                            mesh(w, Target { rect: r, edge }, p, rows, &mut v);
                            assert!(v.iter().all(|v| v.pos.iter().chain(&v.uv).chain(&v.span).all(|x| x.is_finite())));
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn easing_is_monotonic_from_0_to_1() {
        assert_eq!((ease(0.0), ease(1.0), ease(f32::NAN)), (0.0, 1.0, 0.0));
        assert_eq!((opacity(0.0), opacity(0.8), opacity(1.0)), (1.0, 1.0, 0.0));
        for i in 0..100 {
            let (a, b) = (i as f32 / 100.0, (i + 1) as f32 / 100.0);
            assert!(ease(b) > ease(a) && opacity(b) <= opacity(a));
        }
    }

    // ---------------------------------------------------------------- integração com o WacOS

    #[test]
    fn window_fades_only_at_the_end_of_the_funnel() {
        assert_eq!(opacity(0.88), 1.0);
        assert!((opacity(0.94) - 0.5).abs() < 1e-5);
        assert_eq!(opacity(1.0), 0.0);
        // o mesmo fade do resto do gênio (compositor/motor antigo)
        for i in 0..=100 {
            let p = i as f32 / 100.0;
            assert!((opacity(p) - genio::genie_fade(p)).abs() < 1e-6);
        }
    }

    #[test]
    fn restore_raises_once_even_when_frames_skip_or_repeat() {
        for speed in [0.5, 1.0, 2.0] {
            let duration = transition_duration(speed);
            assert!((duration - 0.52 * speed).abs() < 1e-6);
            for restore in [true, false] {
                let mut raised = false;
                for t in [0.0, 0.44, 0.6, 0.6, 0.8, 1.2] {
                    let prior = raised;
                    let (u, raise) = advance(t * duration, duration, restore, &mut raised);
                    assert_eq!(raise, restore && !prior && t >= 0.45);
                    assert!((u - t.min(1.0)).abs() < 1e-6);
                }
                assert_eq!(raised, restore);
            }
        }
    }

    #[test]
    fn d3dcompiler_compiles_vs_and_ps_cleanly() {
        let vs = compile_hlsl(s!("vs_main\0"), s!("vs_4_0\0"));
        assert!(vs.is_ok(), "VS compile failed: {:?}", vs.err());
        assert!(!vs.unwrap().is_empty());

        let ps = compile_hlsl(s!("ps_main\0"), s!("ps_4_0\0"));
        assert!(ps.is_ok(), "PS compile failed: {:?}", ps.err());
        assert!(!ps.unwrap().is_empty());
    }

    #[test]
    fn shader_quads_and_frame_match_the_cbuffer_layout() {
        // 3 atributos de 2 floats: POSITION (0), TEXCOORD0 (8), TEXCOORD1 (16); vértice = 24 bytes.
        assert_eq!(size_of::<Vertex>(), 24);
        let v = Vertex::default();
        let base = &v as *const Vertex as usize;
        assert_eq!(&v.span as *const _ as usize - base, 16);
        // Frame: 2+2+2+1+1+1+1+2 = 12 floats = 48 bytes, alinhado ao cbuffer (16).
        assert_eq!(size_of::<Frame>(), 48);
        let f = Frame::default();
        let base = &f as *const Frame as usize;
        let off = |p: *const f32| p as usize - base;
        assert_eq!(off(&f.origin[0]), 0);
        assert_eq!(off(&f.to_clip[0]), 8);
        assert_eq!(off(&f.size[0]), 16);
        assert_eq!(off(&f.radius), 24);
        assert_eq!(off(&f.opacity), 28);
        assert_eq!(off(&f.sideways), 32);
        assert_eq!(off(&f.unused), 36);
        assert_eq!(off(&f.pixel[0]), 40);
    }

    #[test]
    fn big_overlays_are_downscaled_to_the_buffer_budget() {
        // janela maximizada 3200x1940 + ícone no Dock (canto de baixo à direita): união ~ 3204x1920
        let scene = Scene::new(Rect { l: 0, t: 60, r: 3200, b: 1940 }, Target { rect: rect(2079, 1720, 2335, 1976), edge: Edge::Bottom }, 16.0);
        let (w, h) = scene.buffer;
        let px = w as f32 * h as f32;
        assert!(px <= MAX_PIXELS, "{px}");
        assert!(px > MAX_PIXELS * 0.9, "{px}");
        assert!(scene.area.w() >= 3200 + 2 * PADDING - 1);
        // cena pequena: o buffer é exatamente a área
        let small = Scene::new(rect(100, 100, 500, 400), Target { rect: rect(200, 950, 248, 998), edge: Edge::Bottom }, 8.0);
        assert_eq!((small.buffer.0 as i32, small.buffer.1 as i32), (small.area.w(), small.area.h()));
    }

    #[test]
    fn feather_margin_grows_and_stays_finite() {
        let w = rect(300, 100, 900, 700);
        let t = Target { rect: rect(520, 1000, 584, 1064), edge: Edge::Bottom };
        for p in [0.0, 0.25, 0.5, 0.75, 1.0] {
            let mut v = vec![];
            mesh(w, t, p, ROWS, &mut v);
            let before = bounds(&v);
            add_feather_margin(&mut v, false);
            let after = bounds(&v);
            assert_eq!(v.len(), (ROWS + 1) * 2);
            assert!(v.iter().all(|v| v.pos.iter().chain(&v.uv).chain(&v.span).all(|x| x.is_finite())), "p={p}");
            assert!(after[0] < before[0] && after[2] > before[2] && after[1] < before[1] && after[3] > before[3], "p={p}");
            assert!(after[0] > before[0] - 120.0, "margem grande demais em p={p}");
        }
    }

    #[test]
    fn compiled_shaders_are_cached_and_reused() {
        let cache = std::sync::Mutex::new(None);
        let calls = std::cell::Cell::new(0usize);
        let first = get_or_compile_shaders_with(&cache, || {
            calls.set(calls.get() + 1);
            Ok((vec![1, 2, 3], vec![4, 5, 6]))
        })
        .unwrap();
        let second = get_or_compile_shaders_with(&cache, || {
            calls.set(calls.get() + 1);
            Ok((vec![9], vec![9]))
        })
        .unwrap();
        assert_eq!(calls.get(), 1);
        assert_eq!(first, second);
    }

    #[test]
    fn transient_shader_failure_is_not_latched() {
        let cache = std::sync::Mutex::new(None);
        let err = get_or_compile_shaders_with(&cache, || Err("transient".to_string()));
        assert!(err.is_err());
        assert!(cache.lock().unwrap().is_none());
        let ok = get_or_compile_shaders_with(&cache, || Ok((vec![7], vec![8]))).unwrap();
        assert_eq!(ok, (vec![7], vec![8]));
    }
}
