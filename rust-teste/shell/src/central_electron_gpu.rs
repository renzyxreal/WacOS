//! Material vivo do Golden Gate: captura, filtros e refração permanecem na GPU.
//! O caminho CPU continua como oráculo de comparação, não como fila de quadros.
use crate::{central_electron_optics as optics, central_electron_scene as scene, ui};
use comum::windows::core::*;
use comum::windows::Win32::Foundation::*;
use comum::windows::Win32::Graphics::Direct2D::Common::*;
use comum::windows::Win32::Graphics::Direct2D::*;
use comum::windows::Win32::Graphics::Direct3D::Fxc::*;
use comum::windows::Win32::Graphics::Direct3D11::*;
use comum::windows::Win32::Graphics::Dxgi::Common::*;
use comum::windows::Win32::Graphics::Dxgi::{IDXGIDevice, IDXGISurface};
use std::{
    ffi::CString,
    mem::{size_of, ManuallyDrop},
};

pub(crate) struct Trace {
    name: &'static str,
    start: Option<std::time::Instant>,
}
impl Trace {
    pub(crate) fn new(name: &'static str) -> Self {
        static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        Self {
            name,
            start: if *ON.get_or_init(|| std::env::var_os("WACOS_CC_TRACE").is_some()) {
                Some(std::time::Instant::now())
            } else {
                None
            },
        }
    }
}
impl Drop for Trace {
    fn drop(&mut self) {
        if let Some(t) = self.start {
            crate::log!(
                "central tempo: {} {:.3} ms",
                self.name,
                t.elapsed().as_secs_f64() * 1000.0
            );
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
struct SceneGeometry {
    w: u32,
    h: u32,
    dpr: f32,
    group: scene::Rect,
    clip: f32,
}
const MAX_SURFACES: usize = 128;
/// posições de cada núcleo de desfoque (o mesmo tamanho de `weights` no HLSL)
const KERNEL: usize = 48;
/// O raio do desfoque cresce com a escala da tela: acima de ~440 % ele passava do fim da tabela e derrubava o Shell.
fn kernel_radius(sigma: f32) -> usize {
    ((sigma * 4.0).ceil() as usize).min(KERNEL - 1)
}
const SOURCE: &str = include_str!("central_electron_gpu.hlsl");
#[repr(C)]
struct Uniforms {
    extent: [f32; 4],
    group: [f32; 4],
    tuning: [f32; 4],
    soft: [f32; 4],
    motion: [f32; 4],
    visibility: [f32; 4],
    splines: [[f32; 4]; 18],
    weights: [[f32; 4]; KERNEL],
    soft_weights: [[f32; 4]; 4],
}
impl Uniforms {
    fn new(
        w: u32,
        h: u32,
        dpr: f32,
        surfaces: usize,
        group: scene::Rect,
        clip: f32,
        dark: bool,
        amount: f32,
    ) -> Self {
        let mut u = Self {
            extent: [w as f32, h as f32, dpr, surfaces as f32],
            group: [group.x, group.y, group.width, group.height],
            tuning: [
                if dark { 1.0 } else { 0.0 },
                amount,
                clip,
                kernel_radius(scene::ZONE_SIGMA * dpr) as f32,
            ],
            soft: [2.2 / 1.99, ((2.2 / 1.99) * dpr).log2().max(0.0), 0.0, 0.0],
            motion: [1.0, 1.0, 0.0, 1.0],
            visibility: [1.0, 1.0, 1.0, 0.0],
            splines: optics::gpu_splines(),
            weights: [[0.0; 4]; KERNEL],
            soft_weights: [[0.0; 4]; 4],
        };
        for level in 0..4 {
            let sigma = scene::ZONE_SIGMA * dpr * (level + 1) as f32 / 4.0;
            let radius = kernel_radius(sigma);
            let mut total = 0.0;
            for i in 0..=radius {
                let v = (-0.5 * (i as f32 / sigma).powi(2)).exp();
                u.weights[i][level] = v;
                total += v * if i == 0 { 1.0 } else { 2.0 };
            }
            for i in 0..=radius {
                u.weights[i][level] /= total;
            }
        }
        let total = (0..13)
            .map(|i| (-((i as f32 - 6.0).powi(2)) / 8.0).exp())
            .sum::<f32>();
        for i in 0..13 {
            u.soft_weights[i / 4][i % 4] = (-((i as f32 - 6.0).powi(2)) / 8.0).exp() / total;
        }
        u
    }
}
unsafe fn bytes<T>(items: &[T]) -> &[u8] {
    // Somente estruturas repr(C) de f32, sem preenchimento ou ponteiros.
    std::slice::from_raw_parts(items.as_ptr().cast(), std::mem::size_of_val(items))
}
unsafe fn shader(device: &ID3D11Device, entry: &str) -> Result<ID3D11ComputeShader> {
    let entry = CString::new(entry).map_err(|_| Error::from(E_INVALIDARG))?;
    let (mut code, mut errors) = (None, None);
    let result = D3DCompile(
        SOURCE.as_ptr().cast(),
        SOURCE.len(),
        s!("central_electron_gpu.hlsl"),
        None,
        None,
        PCSTR(entry.as_ptr().cast()),
        s!("cs_5_0"),
        D3DCOMPILE_OPTIMIZATION_LEVEL3 | D3DCOMPILE_ENABLE_STRICTNESS,
        0,
        &mut code,
        Some(&mut errors),
    );
    if let Err(error) = result {
        if let Some(errors) = errors {
            let message = std::slice::from_raw_parts(
                errors.GetBufferPointer().cast::<u8>(),
                errors.GetBufferSize(),
            );
            let message = String::from_utf8_lossy(message);
            crate::log!(
                "central GPU: shader {}: {}",
                entry.to_string_lossy(),
                message
            );
            return Err(Error::new(error.code(), message.as_ref()));
        }
        return Err(error);
    }
    let code = code.ok_or(Error::from(E_FAIL))?;
    let data =
        std::slice::from_raw_parts(code.GetBufferPointer().cast::<u8>(), code.GetBufferSize());
    let mut result = None;
    device.CreateComputeShader(data, None, Some(&mut result))?;
    result.ok_or(Error::from(E_FAIL))
}
struct Texture {
    texture: ID3D11Texture2D,
    srv: ID3D11ShaderResourceView,
    uav: Option<ID3D11UnorderedAccessView>,
    rtv: Option<ID3D11RenderTargetView>,
}
impl Texture {
    unsafe fn new(
        device: &ID3D11Device,
        w: u32,
        h: u32,
        format: DXGI_FORMAT,
        array: u32,
        mips: u32,
        writable: bool,
    ) -> Result<Self> {
        let desc = D3D11_TEXTURE2D_DESC {
            Width: w,
            Height: h,
            MipLevels: mips,
            ArraySize: array,
            Format: format,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: (D3D11_BIND_SHADER_RESOURCE.0
                | D3D11_BIND_RENDER_TARGET.0
                | if writable {
                    D3D11_BIND_UNORDERED_ACCESS.0
                } else {
                    0
                }) as u32,
            MiscFlags: if mips > 1 {
                D3D11_RESOURCE_MISC_GENERATE_MIPS.0 as u32
            } else {
                0
            },
            ..Default::default()
        };
        let mut texture = None;
        device.CreateTexture2D(&desc, None, Some(&mut texture))?;
        let texture = texture.ok_or(Error::from(E_FAIL))?;
        let mut srv = None;
        device.CreateShaderResourceView(&texture, None, Some(&mut srv))?;
        let mut uav = None;
        if writable {
            let desc = if array > 1 {
                D3D11_UNORDERED_ACCESS_VIEW_DESC {
                    Format: format,
                    ViewDimension: D3D11_UAV_DIMENSION_TEXTURE2DARRAY,
                    Anonymous: D3D11_UNORDERED_ACCESS_VIEW_DESC_0 {
                        Texture2DArray: D3D11_TEX2D_ARRAY_UAV {
                            MipSlice: 0,
                            FirstArraySlice: 0,
                            ArraySize: array,
                        },
                    },
                }
            } else {
                D3D11_UNORDERED_ACCESS_VIEW_DESC {
                    Format: format,
                    ViewDimension: D3D11_UAV_DIMENSION_TEXTURE2D,
                    Anonymous: D3D11_UNORDERED_ACCESS_VIEW_DESC_0 {
                        Texture2D: D3D11_TEX2D_UAV { MipSlice: 0 },
                    },
                }
            };
            device.CreateUnorderedAccessView(&texture, Some(&desc), Some(&mut uav))?;
        }
        let mut rtv = None;
        if array == 1 {
            device.CreateRenderTargetView(&texture, None, Some(&mut rtv))?;
        }
        Ok(Self {
            texture,
            srv: srv.ok_or(Error::from(E_FAIL))?,
            uav,
            rtv,
        })
    }
    unsafe fn bitmap(&self, dc: &ID2D1DeviceContext, target: bool) -> Result<ID2D1Bitmap1> {
        let surface: IDXGISurface = self.texture.cast()?;
        dc.CreateBitmapFromDxgiSurface(
            &surface,
            Some(&D2D1_BITMAP_PROPERTIES1 {
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_R8G8B8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: 96.0,
                dpiY: 96.0,
                bitmapOptions: if target {
                    D2D1_BITMAP_OPTIONS_TARGET
                } else {
                    D2D1_BITMAP_OPTIONS_NONE
                },
                colorContext: ManuallyDrop::new(None),
            }),
        )
    }
}
struct Images {
    w: u32,
    h: u32,
    input: Texture,
    blur_h: Texture,
    blur_v: Texture,
    zone: Texture,
    soft_h: Texture,
    soft: Texture,
    output: Texture,
    shadow_mask: Texture,
    shadow: Texture,
}
impl Images {
    unsafe fn new(device: &ID3D11Device, w: u32, h: u32) -> Result<Self> {
        let color = |mips| Texture::new(device, w, h, DXGI_FORMAT_R8G8B8A8_UNORM, 1, mips, true);
        Ok(Self {
            w,
            h,
            input: Texture::new(device, w, h, DXGI_FORMAT_B8G8R8A8_UNORM, 1, 1, false)?,
            blur_h: Texture::new(device, w, h, DXGI_FORMAT_R32G32B32A32_FLOAT, 4, 1, true)?,
            blur_v: Texture::new(device, w, h, DXGI_FORMAT_R8G8B8A8_UNORM, 4, 1, true)?,
            zone: color(4)?,
            soft_h: color(4)?,
            soft: color(1)?,
            output: color(1)?,
            shadow_mask: color(1)?,
            shadow: color(1)?,
        })
    }
}
pub(crate) struct Renderer {
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    d2d: ID2D1DeviceContext,
    shaders: Vec<ID3D11ComputeShader>,
    sampler: ID3D11SamplerState,
    uniforms: ID3D11Buffer,
    surfaces: ID3D11Buffer,
    surface_srv: ID3D11ShaderResourceView,
    _stats: ID3D11Buffer,
    stats_srv: ID3D11ShaderResourceView,
    stats_uav: ID3D11UnorderedAccessView,
    images: Option<Images>,
    shape_key: String,
    motion: crate::anim::ControlExit,
    filter_phase: Option<(f32, f32)>,
    scene_geometry: Option<SceneGeometry>,
    shadow_geometry: Option<(scene::Rect, f32)>,
    output_bitmap: Option<ID2D1Bitmap>,
    latency_queries: std::collections::VecDeque<(ID3D11Query,f64,u64)>,
}
impl Renderer {
    pub(crate) fn new(device: ID3D11Device) -> Result<Self> {
        unsafe {
            let context = device.GetImmediateContext()?;
            let factory: ID2D1Factory1 = ui::d2d().cast()?;
            let dxgi: IDXGIDevice = device.cast()?;
            let d2d = factory
                .CreateDevice(&dxgi)?
                .CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?;
            let shaders = [
                "BlurHorizontal",
                "BlurVertical",
                "FilterZone",
                "SoftHorizontal",
                "SoftVertical",
                "MeasureSurfaces",
                "Compose",
            ]
            .iter()
            .map(|entry| shader(&device, entry))
            .collect::<Result<Vec<_>>>()?;
            let mut sampler = None;
            device.CreateSamplerState(
                &D3D11_SAMPLER_DESC {
                    Filter: D3D11_FILTER_MIN_MAG_MIP_LINEAR,
                    AddressU: D3D11_TEXTURE_ADDRESS_CLAMP,
                    AddressV: D3D11_TEXTURE_ADDRESS_CLAMP,
                    AddressW: D3D11_TEXTURE_ADDRESS_CLAMP,
                    MaxLOD: 3.0,
                    ComparisonFunc: D3D11_COMPARISON_NEVER,
                    ..Default::default()
                },
                Some(&mut sampler),
            )?;
            let buffer = |width: u32, stride: u32, bind: u32| -> Result<ID3D11Buffer> {
                let mut b = None;
                device.CreateBuffer(
                    &D3D11_BUFFER_DESC {
                        ByteWidth: width,
                        Usage: D3D11_USAGE_DEFAULT,
                        BindFlags: bind,
                        MiscFlags: if stride > 0 {
                            D3D11_RESOURCE_MISC_BUFFER_STRUCTURED.0 as u32
                        } else {
                            0
                        },
                        StructureByteStride: stride,
                        ..Default::default()
                    },
                    None,
                    Some(&mut b),
                )?;
                b.ok_or(Error::from(E_FAIL))
            };
            let uniforms = buffer(
                size_of::<Uniforms>() as u32,
                0,
                D3D11_BIND_CONSTANT_BUFFER.0 as u32,
            )?;
            let surfaces = buffer(
                (MAX_SURFACES * size_of::<optics::GpuSurface>()) as u32,
                size_of::<optics::GpuSurface>() as u32,
                D3D11_BIND_SHADER_RESOURCE.0 as u32,
            )?;
            let mut surface_srv = None;
            device.CreateShaderResourceView(&surfaces, None, Some(&mut surface_srv))?;
            let stats = buffer(
                (MAX_SURFACES * 16) as u32,
                16,
                (D3D11_BIND_SHADER_RESOURCE.0 | D3D11_BIND_UNORDERED_ACCESS.0) as u32,
            )?;
            let (mut stats_srv, mut stats_uav) = (None, None);
            device.CreateShaderResourceView(&stats, None, Some(&mut stats_srv))?;
            device.CreateUnorderedAccessView(&stats, None, Some(&mut stats_uav))?;
            Ok(Self {
                device,
                context,
                d2d,
                shaders,
                sampler: sampler.ok_or(Error::from(E_FAIL))?,
                uniforms,
                surfaces,
                surface_srv: surface_srv.ok_or(Error::from(E_FAIL))?,
                _stats: stats,
                stats_srv: stats_srv.ok_or(Error::from(E_FAIL))?,
                stats_uav: stats_uav.ok_or(Error::from(E_FAIL))?,
                images: None,
                shape_key: String::new(),
                motion: crate::anim::ControlExit::default(),
                filter_phase: None,
                scene_geometry: None,
                shadow_geometry: None,
                output_bitmap: None,
                latency_queries: std::collections::VecDeque::new(),
            })
        }
    }
    // Consulta não bloqueante: mede a fila real da GPU sem Map/espera por quadro.
    fn trace_gpu(&mut self,generation:u64,started:f64) {
        if started==0.0 {return;}
        unsafe {
            while let Some((query,start,gen))=self.latency_queries.front() {
                let mut done=BOOL(0);
                if self.context.GetData(query,Some((&mut done as *mut BOOL).cast()),size_of::<BOOL>() as u32,D3D11_ASYNC_GETDATA_DONOTFLUSH.0 as u32).is_err() || !done.as_bool() {break;}
                if gen%15==0 {crate::log!("central latência GPU: gen={} até_concluir_ms={:.3} pendentes={}",gen,crate::anim::now()-start,self.latency_queries.len());}
                self.latency_queries.pop_front();
            }
            if self.latency_queries.len()<64 {
                let mut query=None;
                if self.device.CreateQuery(&D3D11_QUERY_DESC{Query:D3D11_QUERY_EVENT,MiscFlags:0},Some(&mut query)).is_ok() {
                    if let Some(query)=query {self.context.End(&query);self.latency_queries.push_back((query,started,generation));}
                }
            }
        }
    }
    unsafe fn dispatch(
        &self,
        shader: usize,
        inputs: &[(usize, &ID3D11ShaderResourceView)],
        output: usize,
        uav: &ID3D11UnorderedAccessView,
        w: u32,
        h: u32,
    ) {
        let none = [None, None, None, None, None, None, None, None];
        self.context.CSSetShaderResources(0, Some(&none));
        let empty = [None, None, None];
        self.context
            .CSSetUnorderedAccessViews(0, 3, Some(empty.as_ptr()), None);
        let mut resources = none.clone();
        for (slot, resource) in inputs {
            resources[*slot] = Some((*resource).clone());
        }
        let mut outputs = empty.clone();
        outputs[output] = Some(uav.clone());
        self.context.CSSetShaderResources(0, Some(&resources));
        self.context
            .CSSetUnorderedAccessViews(0, 3, Some(outputs.as_ptr()), None);
        self.context.CSSetShader(&self.shaders[shader], None);
        self.context
            .CSSetConstantBuffers(0, Some(&[Some(self.uniforms.clone())]));
        self.context
            .CSSetSamplers(0, Some(&[Some(self.sampler.clone())]));
        self.context.Dispatch(w, h, 1);
        self.context.CSSetShaderResources(0, Some(&none));
        self.context
            .CSSetUnorderedAccessViews(0, 3, Some(empty.as_ptr()), None);
        self.context.CSSetShader(None, None);
    }
    unsafe fn shadow(&self, images: &Images, group: scene::Rect, dpr: f32) -> Result<()> {
        let mask = images.shadow_mask.bitmap(&self.d2d, true)?;
        let target = images.shadow.bitmap(&self.d2d, true)?;
        self.d2d.SetDpi(96.0, 96.0);
        self.d2d.SetTransform(&comum::mat::ident());
        self.d2d.SetTarget(&mask);
        self.d2d.BeginDraw();
        self.d2d.Clear(Some(&comum::col(0.0, 0.0, 0.0, 0.0)));
        let rect = scene::group_shadow_rect(group);
        let brush = self
            .d2d
            .CreateSolidColorBrush(&comum::col(0.0, 0.0, 0.0, scene::SHADOW_OPACITY), None)?;
        self.d2d.FillRoundedRectangle(
            &comum::rr(
                comum::rf(
                    rect.x * dpr,
                    rect.y * dpr,
                    (rect.x + rect.width) * dpr,
                    (rect.y + rect.height) * dpr,
                ),
                scene::SHADOW_RADIUS * dpr,
                scene::SHADOW_RADIUS * dpr,
            ),
            &brush,
        );
        self.d2d.EndDraw(None, None)?;
        let blur = self.d2d.CreateEffect(&CLSID_D2D1GaussianBlur)?;
        blur.SetInput(0, &mask, true);
        blur.SetValue(
            D2D1_GAUSSIANBLUR_PROP_STANDARD_DEVIATION.0 as u32,
            D2D1_PROPERTY_TYPE_FLOAT,
            &(scene::SHADOW_SIGMA * dpr).to_le_bytes(),
        )?;
        blur.SetValue(
            D2D1_GAUSSIANBLUR_PROP_BORDER_MODE.0 as u32,
            D2D1_PROPERTY_TYPE_ENUM,
            &(D2D1_BORDER_MODE_HARD.0 as u32).to_le_bytes(),
        )?;
        self.d2d.SetTarget(&target);
        self.d2d.BeginDraw();
        self.d2d.Clear(Some(&comum::col(0.0, 0.0, 0.0, 0.0)));
        self.d2d.DrawImage(
            &blur.GetOutput()?,
            Some(&comum::pt(0.0, 0.0)),
            Some(&comum::rf(0.0, 0.0, images.w as f32, images.h as f32)),
            D2D1_INTERPOLATION_MODE_LINEAR,
            D2D1_COMPOSITE_MODE_SOURCE_OVER,
        );
        let result = self.d2d.EndDraw(None, None);
        self.d2d.SetTarget(None);
        result
    }
    /// Uma cópia GPU da região limpa e sete passes; nenhum Map/CopyFromBitmap.
    pub(crate) fn render(
        &mut self,
        key: &str,
        input: Option<(&ID3D11Texture2D, D3D11_BOX)>,
        w: u32,
        h: u32,
        dpr: f32,
        surfaces: &[optics::Surface],
        group: scene::Rect,
        clip: f32,
        dark: bool,
        amount: f32,
        source_changed: bool,
    ) -> Result<()> {
        unsafe {
            if w < 8
                || h < 8
                || w > 8192
                || h > 8192
                || surfaces.len() > MAX_SURFACES
                || !(0.5..=4.0).contains(&dpr)
            {
                return Err(Error::from(E_INVALIDARG));
            }
            let resized = self.images.as_ref().is_none_or(|i| i.w != w || i.h != h);
            if resized {
                self.images = Some(Images::new(&self.device, w, h)?);
                self.output_bitmap = None;
            }
            let images = self.images.as_ref().unwrap();
            if resized || self.shadow_geometry != Some((group, dpr)) {
                let _trace = Trace::new("sombra");
                self.shadow(images, group, dpr)?;
                self.shadow_geometry = Some((group, dpr));
            }
            if resized || self.shape_key != key {
                let mut uniform =
                    Uniforms::new(w, h, dpr, surfaces.len(), group, clip, dark, amount);
                let m = self.motion;
                uniform.motion = [m.optical, m.coating, m.dissolve, m.face];
                uniform.visibility = [m.rim, m.zone, m.ink, 0.0];
                uniform.soft[0] = (2.2 * m.optical).max(0.05) / 1.99;
                uniform.soft[1] = (uniform.soft[0] * dpr).log2().max(0.0);
                self.context.UpdateSubresource(
                    &self.uniforms,
                    0,
                    None,
                    bytes(std::slice::from_ref(&uniform)).as_ptr().cast(),
                    0,
                    0,
                );
                let mut data = [optics::GpuSurface::default(); MAX_SURFACES];
                for (dst, src) in data.iter_mut().zip(surfaces) {
                    *dst = optics::GpuSurface::new(*src);
                }
                self.context.UpdateSubresource(
                    &self.surfaces,
                    0,
                    None,
                    bytes(&data).as_ptr().cast(),
                    0,
                    0,
                );
                self.shape_key = key.into();
            }
            let (gx, gy) = ((w + 7) / 8, (h + 7) / 8);
            let geometry = SceneGeometry {
                w,
                h,
                dpr,
                group,
                clip,
            };
            let scene_changed = source_changed || resized || self.scene_geometry != Some(geometry);
            let zone_changed =
                scene_changed || self.filter_phase.is_none_or(|p| p.0 != self.motion.zone);
            let soft_changed =
                zone_changed || self.filter_phase.is_none_or(|p| p.1 != self.motion.optical);
            if scene_changed {
                let _trace = Trace::new("fundo");
                if let Some((source, region)) = input {
                    self.context.CopySubresourceRegion(
                        &images.input.texture,
                        0,
                        0,
                        0,
                        0,
                        source,
                        0,
                        Some(&region),
                    );
                } else if let Some(rtv) = &images.input.rtv {
                    let value = if dark { 0.20 } else { 0.55 };
                    self.context
                        .ClearRenderTargetView(rtv, &[value, value, value, 1.0]);
                }
                self.dispatch(
                    0,
                    &[(0, &images.input.srv)],
                    0,
                    images.blur_h.uav.as_ref().unwrap(),
                    gx,
                    gy,
                );
                self.dispatch(
                    1,
                    &[(1, &images.blur_h.srv)],
                    0,
                    images.blur_v.uav.as_ref().unwrap(),
                    gx,
                    gy,
                );
                self.scene_geometry = Some(geometry);
            }
            if zone_changed {
                self.dispatch(
                    2,
                    &[(0, &images.input.srv), (1, &images.blur_v.srv)],
                    1,
                    images.zone.uav.as_ref().unwrap(),
                    gx,
                    gy,
                );
                self.context.GenerateMips(&images.zone.srv);
            }
            if soft_changed {
                self.dispatch(
                    3,
                    &[(2, &images.zone.srv)],
                    1,
                    images.soft_h.uav.as_ref().unwrap(),
                    gx,
                    gy,
                );
                self.context.GenerateMips(&images.soft_h.srv);
                self.dispatch(
                    4,
                    &[(7, &images.soft_h.srv)],
                    1,
                    images.soft.uav.as_ref().unwrap(),
                    gx,
                    gy,
                );
                self.filter_phase = Some((self.motion.zone, self.motion.optical));
            }
            self.dispatch(
                5,
                &[(3, &images.soft.srv), (5, &self.surface_srv)],
                2,
                &self.stats_uav,
                surfaces.len() as u32,
                1,
            );
            self.dispatch(
                6,
                &[
                    (0, &images.input.srv),
                    (1, &images.blur_v.srv),
                    (2, &images.zone.srv),
                    (3, &images.soft.srv),
                    (4, &self.stats_srv),
                    (5, &self.surface_srv),
                    (6, &images.shadow.srv),
                ],
                1,
                images.output.uav.as_ref().unwrap(),
                gx,
                gy,
            );
            self.device.GetDeviceRemovedReason()?;
            Ok(())
        }
    }
    pub(crate) fn bitmap(&mut self) -> Result<ID2D1Bitmap> {
        unsafe {
            if self.output_bitmap.is_none() {
                let context = ui::gpu().ok_or(Error::from(E_FAIL))?;
                self.output_bitmap = Some(
                    self.images
                        .as_ref()
                        .ok_or(Error::from(E_FAIL))?
                        .output
                        .bitmap(&context, false)?
                        .cast()?,
                );
            }
            self.output_bitmap.clone().ok_or(Error::from(E_FAIL))
        }
    }
    /// Apenas para a foto/teste: leitura explícita do resultado, nunca no caminho vivo.
    pub(crate) fn readback(&self) -> Result<(u32, u32, Vec<u8>)> {
        unsafe {
            let images = self.images.as_ref().ok_or(Error::from(E_FAIL))?;
            let mut desc = D3D11_TEXTURE2D_DESC::default();
            images.output.texture.GetDesc(&mut desc);
            desc.Usage = D3D11_USAGE_STAGING;
            desc.BindFlags = 0;
            desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
            desc.MiscFlags = 0;
            let mut staging = None;
            self.device
                .CreateTexture2D(&desc, None, Some(&mut staging))?;
            let staging = staging.ok_or(Error::from(E_FAIL))?;
            self.context.CopyResource(&staging, &images.output.texture);
            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            self.context
                .Map(&staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped))?;
            let mut output = vec![0u8; (images.w * images.h * 4) as usize];
            for y in 0..images.h as usize {
                let row = std::slice::from_raw_parts(
                    (mapped.pData as *const u8).add(y * mapped.RowPitch as usize),
                    images.w as usize * 4,
                );
                output[y * images.w as usize * 4..(y + 1) * images.w as usize * 4]
                    .copy_from_slice(row);
            }
            self.context.Unmap(&staging, 0);
            Ok((images.w, images.h, output))
        }
    }
    pub(crate) fn fixture(
        &mut self,
        pixels: &[u8],
        w: u32,
        h: u32,
        dpr: f32,
        surfaces: &[optics::Surface],
        group: scene::Rect,
        dark: bool,
        amount: f32,
    ) -> Result<Vec<u8>> {
        unsafe {
            if pixels.len() != w as usize * h as usize * 4 {
                return Err(Error::from(E_INVALIDARG));
            }
            let input = Texture::new(&self.device, w, h, DXGI_FORMAT_B8G8R8A8_UNORM, 1, 1, false)?;
            let mut bgra = pixels.to_vec();
            for p in bgra.chunks_exact_mut(4) {
                p.swap(0, 2);
            }
            self.context
                .UpdateSubresource(&input.texture, 0, None, bgra.as_ptr().cast(), w * 4, 0);
            if let Some(path) = std::env::var_os("WACOS_CC_GPU_PROBE") {
                self.probe(
                    w,
                    h,
                    dpr,
                    surfaces,
                    group,
                    dark,
                    amount,
                    &std::path::PathBuf::from(path),
                )?;
            }
            self.render(
                "fixture",
                Some((
                    &input.texture,
                    D3D11_BOX {
                        left: 0,
                        top: 0,
                        front: 0,
                        right: w,
                        bottom: h,
                        back: 1,
                    },
                )),
                w,
                h,
                dpr,
                surfaces,
                group,
                0.0,
                dark,
                amount,
                true,
            )?;
            let (_, _, mut result) = self.readback()?;
            for p in result.chunks_exact_mut(4) {
                p.swap(0, 2);
            }
            Ok(result)
        }
    }
    /// Diagnóstico opt-in: Map de um retalho espera a conclusão real da GPU.
    /// O caminho vivo não chama este método nem faz leitura de pixels.
    unsafe fn probe(
        &mut self,
        w: u32,
        h: u32,
        dpr: f32,
        surfaces: &[optics::Surface],
        group: scene::Rect,
        dark: bool,
        amount: f32,
        path: &std::path::Path,
    ) -> Result<()> {
        let input = Texture::new(
            &self.device,
            w + 64,
            h,
            DXGI_FORMAT_B8G8R8A8_UNORM,
            1,
            1,
            false,
        )?;
        let mut pixels = vec![0u8; ((w + 64) * h * 4) as usize];
        for y in 0..h {
            for x in 0..w + 64 {
                let i = ((y * (w + 64) + x) * 4) as usize;
                let v = ((x / 12 + y / 48) % 2) * 210 + 20;
                pixels[i..i + 4].copy_from_slice(&[v as u8, (255 - v) as u8, v as u8, 255]);
            }
        }
        self.context.UpdateSubresource(
            &input.texture,
            0,
            None,
            pixels.as_ptr().cast(),
            (w + 64) * 4,
            0,
        );
        let desc = D3D11_TEXTURE2D_DESC {
            Width: 16,
            Height: 4,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_R8G8B8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_STAGING,
            CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
            ..Default::default()
        };
        let mut staging = None;
        self.device
            .CreateTexture2D(&desc, None, Some(&mut staging))?;
        let staging = staging.ok_or(Error::from(E_FAIL))?;
        let surface = surfaces.first().ok_or(Error::from(E_INVALIDARG))?;
        let x = ((surface.x + surface.w * 0.5) * dpr)
            .max(0.0)
            .min((w - 16) as f32) as u32;
        let y = ((surface.y + surface.h * 0.5) * dpr)
            .max(0.0)
            .min((h - 4) as f32) as u32;
        let mut times = Vec::new();
        let mut previous = Vec::new();
        let mut changed = 0;
        for frame in 0..36 {
            let started = std::time::Instant::now();
            let shift = frame % 32 * 2;
            self.render(
                "temporal-probe",
                Some((
                    &input.texture,
                    D3D11_BOX {
                        left: shift,
                        top: 0,
                        front: 0,
                        right: w + shift,
                        bottom: h,
                        back: 1,
                    },
                )),
                w,
                h,
                dpr,
                surfaces,
                group,
                0.0,
                dark,
                amount,
                true,
            )?;
            self.context.CopySubresourceRegion(
                &staging,
                0,
                0,
                0,
                0,
                &self.images.as_ref().unwrap().output.texture,
                0,
                Some(&D3D11_BOX {
                    left: x,
                    top: y,
                    front: 0,
                    right: x + 16,
                    bottom: y + 4,
                    back: 1,
                }),
            );
            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            self.context
                .Map(&staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped))?;
            let mut sample = Vec::with_capacity(256);
            for row in 0..4 {
                sample.extend_from_slice(std::slice::from_raw_parts(
                    (mapped.pData as *const u8).add(row * mapped.RowPitch as usize),
                    64,
                ));
            }
            self.context.Unmap(&staging, 0);
            if frame >= 4 {
                times.push(started.elapsed().as_secs_f64() * 1000.0);
                if sample != previous {
                    changed += 1;
                }
            }
            previous = sample;
        }
        let mean = times.iter().sum::<f64>() / times.len() as f64;
        times.sort_by(f64::total_cmp);
        // Uma deformação de controle com cena parada deve dar exatamente os
        // mesmos pixels com os filtros reutilizados ou refeitos do zero.
        let mut deformed = surfaces.to_vec();
        deformed[0].x += 0.75;
        let started = std::time::Instant::now();
        self.render(
            "probe-cached",
            None,
            w,
            h,
            dpr,
            &deformed,
            group,
            0.0,
            dark,
            amount,
            false,
        )?;
        let (_, _, cached) = self.readback()?;
        let cached_ms = started.elapsed().as_secs_f64() * 1000.0;
        self.render(
            "probe-fresh",
            Some((
                &input.texture,
                D3D11_BOX {
                    left: 6,
                    top: 0,
                    front: 0,
                    right: w + 6,
                    bottom: h,
                    back: 1,
                },
            )),
            w,
            h,
            dpr,
            &deformed,
            group,
            0.0,
            dark,
            amount,
            true,
        )?;
        let (_, _, fresh) = self.readback()?;
        let mut entry_samples=Vec::new();
        for ms in [0.0,16.0,48.0,96.0,160.0,240.0,320.0] {
            let e=crate::anim::control_entry(ms);
            self.motion=crate::anim::ControlExit{face:e.glass,rim:e.glass,ink:e.ink,
                zone:e.zone,optical:e.glass,coating:e.glass,dissolve:1.0-e.glass,
                ..Default::default()};
            self.render(&format!("probe-entry-{ms}"),None,w,h,dpr,&deformed,group,0.0,dark,amount,false)?;
            let (_,_,pixels)=self.readback()?;
            let s=deformed[0];
            let x=((s.x+s.w*0.5)*dpr) as usize;
            let y=((s.y+s.h*0.5)*dpr) as usize;
            let alpha=pixels[(y*w as usize+x)*4+3];
            entry_samples.push((ms,alpha));
        }
        if entry_samples.iter().any(|&(ms,alpha)|ms>=48.0 && alpha==0) {
            return Err(Error::new(E_FAIL,"material da entrada ausente"));
        }
        if cached != fresh {
            return Err(Error::new(E_FAIL, "cache da cena mudou os pixels"));
        }
        // Exercita todas as fases da saída no shader real, inclusive a cauda
        // transparente. Volta ao material estável antes da foto final.
        for ms in [0.0, 51.0, 100.0, 133.0, 167.0, 200.0, 233.0, 267.0] {
            self.motion = crate::anim::control_exit(ms);
            self.render(
                &format!("probe-exit-{ms}"),
                None,
                w,
                h,
                dpr,
                &deformed,
                group,
                0.0,
                dark,
                amount,
                false,
            )?;
        }
        let (_, _, gone) = self.readback()?;
        if gone.iter().any(|v| *v != 0) {
            return Err(Error::new(E_FAIL, "saída deixou pixels no fundo"));
        }
        self.motion = crate::anim::ControlExit::default();
        let report=format!("{{\"width\":{w},\"height\":{h},\"density\":{dpr},\"frames\":32,\"changed_frames\":{changed},\"gpu_completion_mean_ms\":{mean:.3},\"gpu_completion_p95_ms\":{:.3},\"gpu_completion_max_ms\":{:.3},\"cached_deformation_ms\":{cached_ms:.3},\"cached_scene_matches_fresh\":true,\"exit_shader_fully_transparent_at_267ms\":true}}",times[30],times[31]);
        std::fs::write(path, report).map_err(|_| Error::from(E_FAIL))?;
        Ok(())
    }
}

fn renderer_needs_rebuild(present:bool,built:u32,current:u32)->bool {!present || built!=current}
#[derive(Default)]
pub struct Native {
    renderer: Option<Renderer>,
    device_generation:u32,
    key: String,
    generation: Option<u64>,
    rect: Option<comum::RectF>,
    active: bool,
    frames: u64,
    motion: crate::anim::ControlExit,
    offset: (f32, f32),
    panel: Option<RECT>,
    input_style: Option<u32>,
    size: (i32, i32),
    density: f32,
}
impl Native {
    pub fn set_motion(&mut self, motion: crate::anim::ControlExit) {
        self.motion = motion;
    }
    pub fn active(&self) -> bool {
        self.active
    }
    pub fn prepare(&mut self) -> bool {
        let current=ui::gpu_geracao();
        if !renderer_needs_rebuild(self.renderer.is_some(),self.device_generation,current){return true;}
        // Build 70 recria o dispositivo da interface. Texturas, shaders e bitmaps
        // do dispositivo antigo não podem ser publicados no novo conteúdo.
        self.renderer=None;self.key.clear();self.generation=None;self.rect=None;
        let Some(device) = ui::d3d() else {
            return false;
        };
        match Renderer::new(device) {
            Ok(renderer) => {
                self.device_generation=ui::gpu_geracao();
                self.renderer = Some(renderer);
                crate::log!("central GPU: shaders prontos, sem leitura de quadros pela CPU");
                true
            }
            Err(error) => {
                crate::log!(
                    "central GPU: inicialização {:08X}: {}",
                    error.code().0 as u32,
                    error.message()
                );
                false
            }
        }
    }
    pub fn clear(&mut self, back: HWND) {self.clear_capture(back,false);}
    pub fn hide(&mut self, back: HWND) {self.clear_capture(back,true);}
    fn clear_capture(&mut self, back: HWND, keep_warm:bool) {
        if let Some(original)=self.input_style.take() {
            unsafe {
                use comum::windows::Win32::UI::WindowsAndMessaging::*;
                let mask=(WS_EX_LAYERED|WS_EX_TRANSPARENT).0;
                let current=GetWindowLongPtrW(back,GWL_EXSTYLE) as u32;
                SetWindowLongPtrW(back,GWL_EXSTYLE,((current & !mask)|(original & mask)) as isize);
            }
        }
        if keep_warm {crate::backdrop::lumen_suspend();}
        else {crate::backdrop::lumen_live(HWND::default(), 0, None);}
        crate::backdrop::lumen_content_only(back, false);
        if let Some(dc) =
            crate::backdrop::content_begin(back, self.size.0, self.size.1, self.density.max(0.5))
        {
            unsafe {
                dc.Clear(Some(&comum::col(0.0, 0.0, 0.0, 0.0)));
            }
            crate::backdrop::content_end(back);
        }
        if let Some(panel) = self.panel.take() {
            unsafe {
                use comum::windows::Win32::UI::WindowsAndMessaging::*;
                let _ = SetWindowPos(
                    back,
                    None,
                    panel.left,
                    panel.top,
                    panel.right - panel.left,
                    panel.bottom - panel.top,
                    SWP_NOACTIVATE | SWP_NOZORDER,
                );
            }
        }
        self.active = false;
        self.key.clear();
        self.generation = None;
        self.rect = None;
    }
    pub fn paint(
        &mut self,
        back: HWND,
        notify: HWND,
        message: u32,
        wpx: i32,
        hpx: i32,
        dpr: f32,
        surfaces: &[optics::Surface],
        group: scene::Rect,
        clip: f32,
        dark: bool,
        amount: f32,
        ink: impl FnOnce(&ID2D1DeviceContext),
    ) -> bool {
        use comum::windows::Win32::Graphics::Gdi::*;
        use comum::windows::Win32::UI::WindowsAndMessaging::GetWindowRect;
        if back.0.is_null() || wpx <= 0 || hpx <= 0 || !crate::backdrop::rg::sync_native_device() || !self.prepare() {
            return false;
        }
        let mut wr = RECT::default();
        if unsafe { GetWindowRect(notify, &mut wr) }.is_err() {
            return false;
        }
        let source = crate::backdrop::lumen_gpu_scene();
        let mut monitor = source.as_ref().map(|s| s.1).unwrap_or_default();
        if monitor.right <= wr.left
            || monitor.left >= wr.right
            || monitor.bottom <= wr.top
            || monitor.top >= wr.bottom
        {
            let mut info = MONITORINFO {
                cbSize: size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            unsafe {
                let _ =
                    GetMonitorInfoW(MonitorFromWindow(back, MONITOR_DEFAULTTOPRIMARY), &mut info);
            }
            monitor = info.rcMonitor;
        }
        // Fora do monitor disponível, preserva o material de reserva em vez de aguardar para sempre.
        if source.as_ref().is_some_and(|s|s.1.left!=monitor.left || s.1.top!=monitor.top){return false;}
        let pad = (200.0 * dpr).ceil() as i32;
        let bounds = RECT {
            left: (wr.left - pad).max(monitor.left),
            top: (wr.top - pad).max(monitor.top),
            right: (wr.right + pad).min(monitor.right),
            bottom: (wr.bottom + pad).min(monitor.bottom),
        };
        let (w, h) = (
            (bounds.right - bounds.left).max(0) as u32,
            (bounds.bottom - bounds.top).max(0) as u32,
        );
        crate::backdrop::lumen_live(notify, message, Some(bounds));
        if !crate::backdrop::lumen_prepare_region(bounds)
        {
            // A montagem já está ocupada: aguarda o aviso do próximo quadro,
            // sem revelar o material antigo ou amostrar pixels não preparados.
            crate::backdrop::lumen_content_only(back, true);
            return true;
        }
        let source = crate::backdrop::lumen_gpu_scene();
        let live = source
            .as_ref()
            .filter(|s| s.1.left == monitor.left && s.1.top == monitor.top);
        let generation = live.map_or(0, |s| s.0);
        if self.active && self.generation.is_some_and(|old|(old>>63)!=(generation>>63)) {
            crate::log!("central fonte: troca de captura nativa={} geração={}",generation>>63!=0,generation);
        }
        if !self.active && std::env::var_os("WACOS_CC_TRACE").is_some() {
            let visible =
                unsafe { comum::windows::Win32::UI::WindowsAndMessaging::IsWindowVisible(back) }
                    .as_bool();
            crate::log!(
                "central abertura: margem preparada, fundo ainda escondido={}",
                !visible
            );
        }

        let (dx, dy) = (
            (wr.left - bounds.left) as f32 / dpr,
            (wr.top - bounds.top) as f32 / dpr,
        );
        let key = format!(
            "{wpx}|{hpx}|{dpr}|{}|{}|{w}|{h}|{dark}|{amount}|{clip}|{}|{surfaces:?}|{group:?}|{:?}",
            wr.left,
            wr.top,
            live.is_some(),
            self.motion
        );
        let renderer = self.renderer.as_mut().unwrap();
        renderer.motion = self.motion;
        let latency_started=crate::backdrop::lumen_latency_start();
        let updated = self.key != key || self.generation != Some(generation);
        if updated {
            let _trace = Trace::new("material");
            let shifted = surfaces
                .iter()
                .map(|s| optics::Surface {
                    x: s.x + dx,
                    y: s.y + dy,
                    ..*s
                })
                .collect::<Vec<_>>();
            let shifted_group = scene::Rect {
                x: group.x + dx,
                y: group.y + dy,
                ..group
            };
            let input = live.map(|s| {
                (
                    &s.2,
                    D3D11_BOX {
                        left: (bounds.left - monitor.left) as u32,
                        top: (bounds.top - monitor.top) as u32,
                        front: 0,
                        right: (bounds.right - monitor.left) as u32,
                        bottom: (bounds.bottom - monitor.top) as u32,
                        back: 1,
                    },
                )
            });
            let started = std::time::Instant::now();
            if let Err(error) = renderer.render(
                &key,
                input,
                w,
                h,
                dpr,
                &shifted,
                shifted_group,
                (dy - 4.0).max(0.0),
                dark,
                amount,
                self.generation != Some(generation),
            ) {
                crate::log!(
                    "central GPU: quadro recusado {:08X}: {}",
                    error.code().0 as u32,
                    error.message()
                );
                return false;
            }
            self.frames += 1;
            if self.frames == 1 || self.frames % 120 == 0 {
                crate::log!(
                    "central GPU: quadro={} fonte={} envio_ms={:.2}",
                    self.frames,
                    generation,
                    started.elapsed().as_secs_f64() * 1000.0
                );
            }
            self.key = key;
            self.generation = Some(generation);
            self.rect = Some(comum::rf(0.0, 0.0, w as f32 / dpr, h as f32 / dpr));
        }
        // A janela de fundo inclui toda a cauda do desfoque e da sombra. O
        // clip da Composição também precisa dessa dimensão, nunca zero.
        let mut current_back = RECT::default();
        unsafe {
            let _ = GetWindowRect(back, &mut current_back);
        }
        let changed = current_back != bounds
            || self.panel != Some(wr)
            || self.size != (w as i32, h as i32)
            || self.density != dpr;
        if changed {
            // apply() pode tentar redesenhar o vidro antigo e montar o desktop
            // dentro desta abertura. Desativa esse trabalho antes de configurar.
            crate::backdrop::lumen_content_only(back, true);
            unsafe {
                use comum::windows::Win32::UI::WindowsAndMessaging::*;
                let _ = SetWindowPos(
                    back,
                    notify,
                    bounds.left,
                    bounds.top,
                    w as i32,
                    h as i32,
                    SWP_NOACTIVATE,
                );
            }
            crate::backdrop::set(
                back,
                w as f32,
                h as f32,
                0.0,
                comum::col(0.0, 0.0, 0.0, 0.0),
            );
        }
        // Vidro e texto são publicados no mesmo EndDraw. A superfície do
        // material não acompanha a swap chain de entrada em commits separados.
        {
            let _trace = Trace::new("publicar");
            let Ok(bitmap) = renderer.bitmap() else {
                return false;
            };
            let Some(dc) = crate::backdrop::content_begin(back, w as i32, h as i32, dpr) else {
                return false;
            };
            unsafe {
                dc.DrawBitmap(
                    &bitmap,
                    self.rect.as_ref().map(|r| r as *const _),
                    1.0,
                    D2D1_INTERPOLATION_MODE_LINEAR,
                    None,
                    None,
                );
            }
            unsafe {
                let mut original=comum::mat::ident();
                dc.GetTransform(&mut original);
                let mut transform=original;
                transform.M31+=dx;
                transform.M32+=dy;
                dc.SetTransform(&transform);
                ink(&dc);
                dc.SetTransform(&original);
            }
            crate::backdrop::content_end(back);
            crate::backdrop::lumen_latency_end(generation,latency_started);
            renderer.trace_gpu(generation,latency_started);
        }
        // HTTRANSPARENT sozinho só atravessa janelas da mesma thread. O
        // fundo óptico precisa deixar hover/cliques chegarem a outros apps.
        if self.input_style.is_none() {
            unsafe {
                use comum::windows::Win32::UI::WindowsAndMessaging::*;
                let original=GetWindowLongPtrW(back,GWL_EXSTYLE) as u32;
                SetWindowLongPtrW(back,GWL_EXSTYLE,(original|WS_EX_LAYERED.0|WS_EX_TRANSPARENT.0) as isize);
                let _=SetLayeredWindowAttributes(back,COLORREF(0),255,LWA_ALPHA);
                self.input_style=Some(original);
            }
        }
        crate::backdrop::lumen_content_only(back, true);
        self.offset = (dx * dpr, dy * dpr);
        self.panel = Some(wr);
        self.size = (w as i32, h as i32);
        self.density = dpr;
        self.active = true;
        true
    }
    pub fn fade(&self, back: HWND, opacity: f32, scale: f32, cx: f32, cy: f32) {
        crate::backdrop::fade(back, opacity, scale, cx + self.offset.0, cy + self.offset.1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_renderer_cache_rebuilds_after_ui_device_recovery() {
        assert!(renderer_needs_rebuild(false,0,0));
        assert!(!renderer_needs_rebuild(true,0,0));
        assert!(renderer_needs_rebuild(true,0,1));
        assert!(!renderer_needs_rebuild(true,1,1));
        assert!(renderer_needs_rebuild(true,u32::MAX,0));
    }
    #[test]
    fn central_gpu_shader_layout_and_kernels() {
        assert_eq!(size_of::<optics::GpuSurface>(), 112);
        assert_eq!(size_of::<Uniforms>(), 1216);
        for dpr in [0.5, 1.0, 1.25, 1.5, 2.0, 3.0, 4.0, 4.5, 5.0] {
            let u = Uniforms::new(
                640,
                960,
                dpr,
                8,
                scene::Rect {
                    x: 0.0,
                    y: 0.0,
                    width: 292.0,
                    height: 500.0,
                },
                0.0,
                false,
                1.0,
            );
            assert!((u.tuning[3] as usize) < u.weights.len());
            for level in 0..4 {
                let sum = u.weights[0][level]
                    + u.weights
                        .iter()
                        .skip(1)
                        .map(|w| w[level] * 2.0)
                        .sum::<f32>();
                assert!((sum - 1.0).abs() < 0.00001);
            }
            assert!((u.soft_weights.iter().flatten().sum::<f32>() - 1.0).abs() < 0.00001);
        }
    }
}
