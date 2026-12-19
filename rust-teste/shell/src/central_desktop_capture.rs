//! Cena privada do DWM para a Central: conserva sombras nativas fora do retângulo
//! de cada app. A exclusão vale só para esta cena; nenhuma janela recebe WDA_EXCLUDEFROMCAPTURE.
use comum::windows::{
    core::*,
    Foundation::{Numerics::Vector2, TimeSpan, TypedEventHandler},
    Graphics::{
        Capture::*,
        DirectX::{Direct3D11::IDirect3DDevice, DirectXPixelFormat},
    },
    Win32::{
        Foundation::*,
        Graphics::{
            Direct2D::*,
            Direct3D11::*,
            DirectComposition::*,
            Dwm::*,
            Dxgi::{Common::*, IDXGIDevice},
        },
        System::{LibraryLoader::*, Threading::GetCurrentProcessId, WinRT::Direct3D11::*},
        UI::WindowsAndMessaging::*,
    },
    UI::Composition::{Compositor, Visual},
};
use std::{
    ffi::c_void,
    sync::atomic::{AtomicU64, Ordering},
    sync::{Arc, Mutex},
    time::Instant,
};

// Interfaces opcionais do compositor, obtidas dinamicamente. Se o contrato não
// existir neste Windows, a montagem anterior por janela continua funcionando.
windows_core::imp::define_interface!(
    InteropFactory,
    InteropFactoryVtbl,
    0x22118adf_23f1_4801_bcfa_66cbf48cc51b
);
#[repr(C)]
pub struct InteropFactoryVtbl {
    base: windows_core::IInspectable_Vtbl,
    create: unsafe extern "system" fn(
        *mut c_void,
        *mut c_void,
        *mut c_void,
        *const GUID,
        *mut *mut c_void,
    ) -> HRESULT,
    check: unsafe extern "system" fn(*mut c_void, *mut bool, *mut bool) -> HRESULT,
}
type CreateScene =
    unsafe extern "system" fn(HWND, *mut c_void, *mut *mut c_void, *mut isize) -> HRESULT;
type UpdateScene = unsafe extern "system" fn(
    isize,
    *const HWND,
    u32,
    *const HWND,
    u32,
    *mut RECT,
    *mut SIZE,
    u32,
) -> HRESULT;
type CreateThumbnail = unsafe extern "system" fn(
    HWND,
    HWND,
    u32,
    *const DWM_THUMBNAIL_PROPERTIES,
    *mut c_void,
    *mut *mut c_void,
    *mut isize,
) -> HRESULT;
type SetAttribute = unsafe extern "system" fn(HWND, *const Attribute) -> BOOL;
#[repr(C)]
struct Attribute {
    kind: u32,
    data: *mut c_void,
    size: usize,
}
unsafe extern "system" fn scene_proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    DefWindowProcW(h, m, w, l)
}

struct Window(HWND);
impl Drop for Window {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.0);
        }
    }
}
struct Thumbnail(isize);
impl Drop for Thumbnail {
    fn drop(&mut self) {
        unsafe {
            let _ = DwmUnregisterThumbnail(self.0);
        }
    }
}
#[derive(Default)]
struct Latest {
    frame: Option<Direct3D11CaptureFrame>,
    generation: u64,
    timing: [f64; 2],
}
static GENERATION: AtomicU64 = AtomicU64::new(1 << 63);
fn trace_latency() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("WACOS_CC_LATENCY").is_some())
}

// Um quadro novo pode chegar sem uma superfície completa durante uma troca do DWM.
// O cursor examinado anda, mas o publicado só muda depois de uma cópia válida.
#[derive(Default)]
struct CaptureCursor {examined:u64,published:u64}
impl CaptureCursor {
    fn examine(&mut self,generation:u64)->bool {
        if generation==self.examined{return false;}self.examined=generation;true
    }
    fn publish(&mut self,generation:u64){self.published=generation;}
}
fn valid_extent(content:(i32,i32),texture:(u32,u32),expected:(i32,i32))->bool {
    expected.0>0 && expected.1>0 && content==expected
        && texture.0>=expected.0 as u32 && texture.1>=expected.1 as u32
}
pub(crate) fn scene_event_matters(class:&str,own:bool)->bool {!(own && class.starts_with("ShellCentral"))}
pub(crate) struct DesktopScene {
    window: Window,
    thumbnail: Thumbnail,
    _wallpaper: Option<Thumbnail>,
    update: UpdateScene,
    compositor: Compositor,
    device: IDCompositionDevice2,
    _root: IDCompositionVisual2,
    _target: IDCompositionTarget,
    _visual: Visual,
    session: Option<GraphicsCaptureSession>,
    pool: Option<Direct3D11CaptureFramePool>,
    latest: Arc<Mutex<Latest>>,
    monitor: RECT,
    texture: ID3D11Texture2D,
    cursor: CaptureCursor,
    timing: [f64; 4],
    interval: i64,
    started: Instant,
    snapshot: Option<SceneSnapshot>,
    probe: ID3D11Texture2D,
    changed: Instant,
    missing_since: Option<Instant>,
    parked_generation: Option<u64>,
}

// A cena só é criada, atualizada e descartada na thread da interface. O callback
// da captura compartilha apenas Latest; nunca toca no compositor nem no contexto D3D.
impl DesktopScene {
    pub(crate) fn start(d3d: &ID3D11Device, monitor: RECT) -> Result<Self> {
        unsafe {
            let module = GetModuleHandleW(None)?;
            RegisterClassW(&WNDCLASSW {
                lpfnWndProc: Some(scene_proc),
                hInstance: module.into(),
                lpszClassName: w!("ShellCentralCena"),
                ..Default::default()
            });
            let window = Window(CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_NOREDIRECTIONBITMAP,
                w!("ShellCentralCena"),
                w!(""),
                WS_POPUP,
                GetSystemMetrics(SM_XVIRTUALSCREEN) + GetSystemMetrics(SM_CXVIRTUALSCREEN) + 100,
                monitor.top,
                monitor.right - monitor.left,
                monitor.bottom - monitor.top,
                None,
                None,
                module,
                None,
            )?);
            let user = GetModuleHandleW(w!("user32.dll"))?;
            let set: SetAttribute = std::mem::transmute(
                GetProcAddress(user, s!("SetWindowCompositionAttribute"))
                    .ok_or(Error::from(E_NOTIMPL))?,
            );
            let mut on = BOOL(1);
            // O host fica fora de todos os monitores e nunca recebe foco ou entrada.
            if !set(
                window.0,
                &Attribute {
                    kind: 13,
                    data: &mut on as *mut _ as _,
                    size: 4,
                },
            )
            .as_bool()
            {
                return Err(Error::from_win32());
            }
            let dx: IDXGIDevice = d3d.cast()?;
            let d2d_factory: ID2D1Factory1 =
                D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let d2d = d2d_factory.CreateDevice(&dx)?;
            let interop = factory::<Compositor, InteropFactory>()?;
            let mut raw = std::ptr::null_mut();
            (interop.vtable().create)(
                interop.as_raw(),
                d2d.as_raw(),
                std::ptr::null_mut(),
                &IUnknown::IID,
                &mut raw,
            )
            .ok()?;
            if raw.is_null() {
                return Err(Error::from(E_FAIL));
            }
            let unknown = IUnknown::from_raw(raw);
            let compositor: Compositor = unknown.cast()?;
            let desktop: IDCompositionDesktopDevice = unknown.cast()?;
            let device: IDCompositionDevice2 = unknown.cast()?;
            let root = device.CreateVisual()?;
            let target = desktop.CreateTargetForHwnd(window.0, true)?;
            target.SetRoot(&root)?;
            let dll = GetModuleHandleW(w!("dwmapi.dll"))?;
            let wallpaper = wallpaper_visual(window.0, &desktop, &root, dll, monitor)?;
            let create: CreateScene = std::mem::transmute(
                GetProcAddress(dll, PCSTR(163usize as *const u8)).ok_or(Error::from(E_NOTIMPL))?,
            );
            let update: UpdateScene = std::mem::transmute(
                GetProcAddress(dll, PCSTR(164usize as *const u8)).ok_or(Error::from(E_NOTIMPL))?,
            );
            let mut id = 0;
            let mut raw = std::ptr::null_mut();
            create(window.0, desktop.as_raw(), &mut raw, &mut id).ok()?;
            let thumbnail = Thumbnail(id);
            if raw.is_null() {
                return Err(Error::from(E_FAIL));
            }
            let scene = IDCompositionVisual::from_raw(raw);
            // Sem referência, FALSE insere acima de todos os irmãos; TRUE fica abaixo.
            root.AddVisual(&scene, false, None)?;
            let visual: Visual = root.cast()?;
            let width = monitor.right - monitor.left;
            let height = monitor.bottom - monitor.top;
            if width <= 0 || height <= 0 {
                return Err(Error::from(E_INVALIDARG));
            }
            visual.SetSize(Vector2 {
                X: width as f32,
                Y: height as f32,
            })?;
            let item = GraphicsCaptureItem::CreateFromVisual(&visual)?;
            let capture_device: IDirect3DDevice =
                CreateDirect3D11DeviceFromDXGIDevice(&dx)?.cast()?;
            let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(
                &capture_device,
                DirectXPixelFormat::B8G8R8A8UIntNormalized,
                2,
                item.Size()?,
            )?;
            let latest = Arc::new(Mutex::new(Latest::default()));
            let weak = Arc::downgrade(&latest);
            pool.FrameArrived(
                &TypedEventHandler::<Direct3D11CaptureFramePool, IInspectable>::new(
                    move |pool, _| {
                        let (Some(pool), Some(latest)) = (pool.as_ref(), weak.upgrade()) else {
                            return Ok(());
                        };
                        let Ok(mut frame) = pool.TryGetNextFrame() else {
                            return Ok(());
                        };
                        // Não acumula ping: consome o quadro mais recente disponível.
                        while let Ok(newer) = pool.TryGetNextFrame() {
                            frame = newer;
                        }
                        let timing = if trace_latency() {
                            [
                                frame
                                    .SystemRelativeTime()
                                    .map(|t| t.Duration as f64 / 10_000.0)
                                    .unwrap_or(0.0),
                                crate::anim::now(),
                            ]
                        } else {
                            [0.0; 2]
                        };
                        let old = {
                            let mut value = latest.lock().unwrap();
                            value.generation = GENERATION.fetch_add(1, Ordering::Relaxed);
                            value.timing = timing;
                            value.frame.replace(frame)
                        };
                        drop(old);
                        crate::backdrop::rg::desktop_frame_ready();
                        Ok(())
                    },
                ),
            )?;
            let session = pool.CreateCaptureSession(&item)?;
            let _ = session.SetIsCursorCaptureEnabled(false);
            let _ = session.SetIsBorderRequired(false);
            let interval = if crate::leve::economia() { 33 } else { 0 };
            session.SetMinUpdateInterval(TimeSpan {
                Duration: interval * 10_000,
            })?;
            let desc = D3D11_TEXTURE2D_DESC {
                Width: width as u32,
                Height: height as u32,
                MipLevels: 1,
                ArraySize: 1,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                Usage: D3D11_USAGE_DEFAULT,
                BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
                ..Default::default()
            };
            let mut texture = None;
            d3d.CreateTexture2D(&desc, None, Some(&mut texture))?;
            let mut probe=None;
            d3d.CreateTexture2D(&D3D11_TEXTURE2D_DESC {
                Width:1, Height:1, Usage:D3D11_USAGE_STAGING, BindFlags:0,
                CPUAccessFlags:D3D11_CPU_ACCESS_READ.0 as u32, ..desc
            },None,Some(&mut probe))?;
            let mut result = Self {
                probe:probe.ok_or(Error::from(E_FAIL))?,changed:Instant::now(),missing_since:None,parked_generation:None,
                window,
                thumbnail,
                _wallpaper: wallpaper,
                update,
                compositor,
                device,
                _root: root,
                _target: target,
                _visual: visual,
                session: Some(session),
                pool: Some(pool),
                latest,
                monitor,
                texture: texture.ok_or(Error::from(E_FAIL))?,
                cursor: CaptureCursor::default(),
                timing: [0.0; 4],
                interval,
                started: Instant::now(),
                snapshot: None,
            };
            result.refresh()?;
            let _ = ShowWindow(result.window.0, SW_SHOWNOACTIVATE);
            result.session.as_ref().unwrap().StartCapture()?;
            crate::log!(
                "central cena DWM: captura visual sem exclusão de screenshots ({}x{})",
                width,
                height
            );
            Ok(result)
        }
    }

    fn current_snapshot(&self) -> Result<SceneSnapshot> {
        let mut snapshot=scene_snapshot(self._wallpaper.is_some())?;
        snapshot.excluded.push(self.window.0);
        snapshot.excluded.sort_unstable_by_key(|h|h.0 as usize);
        snapshot.excluded.dedup();
        Ok(snapshot)
    }

    fn set_interval(&mut self, interval:i64) -> Result<()> {
        if self.interval!=interval {
            self.session.as_ref().ok_or(Error::from(E_FAIL))?
                .SetMinUpdateInterval(TimeSpan{Duration:interval*10_000})?;
            self.interval=interval;
        }
        Ok(())
    }

    // Conserva por pouco tempo a captura limpa, sem a montagem nem os avisos
    // do painel fechado. O próximo uso ainda depende da mesma cena validada.
    pub(crate) fn park(&mut self) -> Result<()> {self.set_interval(33)}
    // A troca de foco pode terminar depois que a Central desaparece.
    // Atualiza a ordem das janelas sem subir a taxa nem renovar o prazo.
    pub(crate) fn refresh_parked(&mut self)->Result<()> {
        if self.update_snapshot(self.current_snapshot()?)? {
            self.parked_generation=Some(self.latest.lock().unwrap().generation);
        }
        Ok(())
    }
    pub(crate) fn resume(&mut self, monitor:RECT) -> Result<bool> {
        if self.monitor!=monitor || self.snapshot.as_ref()!=Some(&self.current_snapshot()?){return Ok(false);}
        // Nunca reutiliza a imagem que antecede a troca de janela.
        if let Some(previous)=self.parked_generation.take() {
            if self.latest.lock().unwrap().generation==previous {return Ok(false);}
        }
        self.set_interval(if crate::leve::economia(){33}else{0})?;
        // Revalida a última superfície da pool, inclusive numa mesa parada.
        // Um quadro incompleto não pode reutilizar a cópia anterior ao fechamento.
        self.cursor=CaptureCursor::default();self.started=Instant::now();
        self.missing_since=None;
        Ok(true)
    }
    pub(crate) fn identity(&self)->isize {self.window.0.0 as isize}

    pub(crate) fn refresh(&mut self) -> Result<()> {
        let snapshot=self.current_snapshot()?;
        self.set_interval(if crate::leve::economia(){33}else{0})?;
        self.update_snapshot(snapshot).map(|_|())
    }
    fn update_snapshot(&mut self,snapshot:SceneSnapshot)->Result<bool> {
        // O polling também detecta eventos perdidos, mas uma cena idêntica não
        // deve ser reconstruída a cada 250 ms sobre o papel de parede.
        if self.snapshot.as_ref()==Some(&snapshot){return Ok(false);}
        let mut source = self.monitor;
        let mut size = SIZE {
            cx: source.right - source.left,
            cy: source.bottom - source.top,
        };
        unsafe {
            (self.update)(
                self.thumbnail.0,
                std::ptr::null(),
                0,
                snapshot.excluded.as_ptr(),
                snapshot.excluded.len() as u32,
                &mut source,
                &mut size,
                1,
            )
            .ok()?;
            self.device.Commit()?;
        }
        self.changed=Instant::now();
        self.snapshot=Some(snapshot);
        Ok(true)
    }

    pub(crate) fn timing(&self) -> [f64; 4] {
        self.timing
    }

    pub(crate) fn pending(&self) -> bool {
        self.started.elapsed().as_millis() < 500
    }

    pub(crate) fn sample(
        &mut self,
        context: &ID3D11DeviceContext,
    ) -> Option<(u64, RECT, ID3D11Texture2D)> {
        let latest = self.latest.lock().unwrap();
        let retry=self.missing_since.is_some_and(|t|t.elapsed().as_millis()>=50)
            && self.cursor.published!=latest.generation;
        if self.cursor.examine(latest.generation) || retry {
            let source=(||->Option<(ID3D11Texture2D,bool)> {
                let frame=latest.frame.as_ref()?;
                let size=frame.ContentSize().ok()?;
                let access:IDirect3DDxgiInterfaceAccess=frame.Surface().ok()?.cast().ok()?;
                let texture:ID3D11Texture2D=unsafe{access.GetInterface().ok()?};
                let mut desc=D3D11_TEXTURE2D_DESC::default();unsafe{texture.GetDesc(&mut desc);}
                if !valid_extent((size.Width,size.Height),(desc.Width,desc.Height),
                    (self.monitor.right-self.monitor.left,self.monitor.bottom-self.monitor.top))
                    || desc.Format!=DXGI_FORMAT_B8G8R8A8_UNORM || desc.SampleDesc.Count!=1 || desc.SampleDesc.Quality!=0 {return None;}
                let exact=desc.Width==(self.monitor.right-self.monitor.left) as u32
                    && desc.Height==(self.monitor.bottom-self.monitor.top) as u32 && desc.MipLevels==1 && desc.ArraySize==1;
                // Durante a atualização do DWM uma superfície de tamanho correto
                // pode conter só o papel (alfa 254). Verifica um ponto interno de
                // uma janela opaca apenas na troca, nunca no vídeo estável.
                if self._wallpaper.is_some() && self.changed.elapsed().as_millis()<100 {
                    if let Some((x,y))=self.snapshot.as_ref().and_then(|s|s.anchor(self.monitor)) {
                        let alpha=unsafe{probe_alpha(context,&texture,&self.probe,x,y)};
                        if alpha.is_some_and(|a|a<255) {
                            if self.missing_since.get_or_insert_with(Instant::now).elapsed().as_millis()<50 {return None;}
                        }
                    }
                }
                self.missing_since=None;
                Some((texture,exact))
            })();
            if let Some((source,exact))=source {
                // Copia sob a trava: a pool não pode reciclar o quadro enquanto é lido.
                let begin=if trace_latency(){crate::anim::now()}else{0.0};
                let region=D3D11_BOX{left:0,top:0,front:0,
                    right:(self.monitor.right-self.monitor.left) as u32,
                    bottom:(self.monitor.bottom-self.monitor.top) as u32,back:1};
                unsafe{if exact{context.CopyResource(&self.texture,&source);}
                    else{context.CopySubresourceRegion(&self.texture,0,0,0,0,&source,0,Some(&region));}}
                self.cursor.publish(latest.generation);
                self.timing=[latest.timing[0],latest.timing[1],begin,
                    if trace_latency(){crate::anim::now()}else{0.0}];
            } else if trace_latency() {
                crate::log!("central cena DWM: quadro incompleto ignorado, mantido={}",self.cursor.published);
            }
        }
        // Nunca troca uma cena nativa válida pelo papel da montagem de reserva
        // só porque o próximo quadro ainda não pode ser copiado.
        (self.cursor.published!=0).then(||(self.cursor.published,self.monitor,self.texture.clone()))
    }
}

// A cena multijanela não inclui a camada de papel de parede do DWM. Mantém ela
// no fundo também no teste isolado, onde a Mesa do WacOS pode nem estar aberta.
unsafe fn wallpaper_visual(
    host: HWND,
    device: &IDCompositionDesktopDevice,
    root: &IDCompositionVisual2,
    dll: HMODULE,
    monitor: RECT,
) -> Result<Option<Thumbnail>> {
    let Ok(source) = FindWindowW(w!("SequoiaMesa"), None)
        .ok().filter(|h|IsWindowVisible(*h).as_bool() && {
            let mut r=RECT::default();
            GetWindowRect(*h,&mut r).is_ok() && r==monitor
        }).map(Ok).unwrap_or_else(||FindWindowW(w!("Progman"),None)) else {
        return Ok(None);
    };
    let Some(address) = GetProcAddress(dll, PCSTR(147usize as *const u8)) else {
        return Ok(None);
    };
    let create: CreateThumbnail = std::mem::transmute(address);
    let mut bounds = RECT::default();
    GetWindowRect(source, &mut bounds)?;
    let props = DWM_THUMBNAIL_PROPERTIES {
        dwFlags: DWM_TNP_RECTDESTINATION
            | DWM_TNP_RECTSOURCE
            | DWM_TNP_VISIBLE
            | DWM_TNP_OPACITY
            | DWM_TNP_SOURCECLIENTAREAONLY
            | 0x04000000,
        rcDestination: RECT {
            left: 0,
            top: 0,
            right: monitor.right - monitor.left,
            bottom: monitor.bottom - monitor.top,
        },
        rcSource: RECT {
            left: monitor.left - bounds.left,
            top: monitor.top - bounds.top,
            right: monitor.right - bounds.left,
            bottom: monitor.bottom - bounds.top,
        },
        opacity: 254,
        fVisible: TRUE,
        fSourceClientAreaOnly: FALSE,
    };
    let (mut raw, mut id) = (std::ptr::null_mut(), 0);
    create(host, source, 2, &props, device.as_raw(), &mut raw, &mut id).ok()?;
    let thumbnail = Thumbnail(id);
    if raw.is_null() {
        return Err(Error::from(E_FAIL));
    }
    let visual = IDCompositionVisual::from_raw(raw);
    root.AddVisual(&visual, true, None)?;
    Ok(Some(thumbnail))
}

impl Drop for DesktopScene {
    fn drop(&mut self) {
        let session = self.session.take();
        let pool = self.pool.take();
        let frame = self.latest.lock().unwrap().frame.take();
        // O Close da captura pode esperar pelo DWM: não bloqueia a animação de saída.
        std::thread::spawn(move || {
            if let Some(session) = session {
                let _ = session.Close();
            }
            if let Some(pool) = pool {
                let _ = pool.Close();
            }
            if let Some(frame) = frame {
                let _ = frame.Close();
            }
        });
        let _ = self.compositor.Close();
    }
}

#[derive(Default,Clone,PartialEq)]
struct SceneSnapshot {
    separate_desktop:bool,
    excluded:Vec<HWND>,
    visible:Vec<(isize,RECT,u32)>,
}
impl SceneSnapshot {
    fn anchor(&self,mon:RECT)->Option<(u32,u32)> {
        self.visible.iter().find_map(|&(_,r,style)|{
            if style & WS_EX_LAYERED.0!=0 || (style & WS_EX_NOREDIRECTIONBITMAP.0!=0 && style & WS_EX_TOOLWINDOW.0!=0){return None;}
            let (l,t,r,b)=(r.left.max(mon.left),r.top.max(mon.top),r.right.min(mon.right),r.bottom.min(mon.bottom));
            if r-l<64 || b-t<64{return None;}
            Some(((l-mon.left+(r-l)/2) as u32,(t-mon.top+(b-t)/2) as u32))
        })
    }
}
unsafe fn probe_alpha(ctx:&ID3D11DeviceContext,source:&ID3D11Texture2D,read:&ID3D11Texture2D,x:u32,y:u32)->Option<u8> {
    let area=D3D11_BOX{left:x,top:y,front:0,right:x+1,bottom:y+1,back:1};
    ctx.CopySubresourceRegion(read,0,0,0,0,source,0,Some(&area));
    let mut mapped=D3D11_MAPPED_SUBRESOURCE::default();
    ctx.Map(read,0,D3D11_MAP_READ,0,Some(&mut mapped)).ok()?;
    let alpha=*(mapped.pData as *const u8).add(3);
    ctx.Unmap(read,0);
    Some(alpha)
}
fn scene_snapshot(separate_desktop:bool) -> Result<SceneSnapshot> {
    unsafe extern "system" fn window(h: HWND, data: LPARAM) -> BOOL {
        let snapshot = &mut *(data.0 as *mut SceneSnapshot);
        let mut pid = 0;
        GetWindowThreadProcessId(h, Some(&mut pid));
        // A Central e seu fundo entram na exclusão ainda escondidos: o primeiro
        // quadro publicado não pode conter a própria Central.
        if pid != GetCurrentProcessId() && !IsWindowVisible(h).as_bool() {
            return TRUE;
        }
        let class = crate::shell::class_name(h);
        let ex = GetWindowLongPtrW(h, GWL_EXSTYLE) as u32;
        let mut affinity = 0;
        let protected = GetWindowDisplayAffinity(h, &mut affinity).is_ok() && affinity != 0;
        if (snapshot.separate_desktop && matches!(class.as_str(),"SequoiaMesa"|"Progman"|"WorkerW")) || exclude_window(&class, pid == GetCurrentProcessId(), ex, protected) {
            snapshot.excluded.push(h);
        } else if IsWindowVisible(h).as_bool() && !IsIconic(h).as_bool() {
            let mut cloaked=0u32;
            let _=DwmGetWindowAttribute(h,DWMWA_CLOAKED,&mut cloaked as *mut _ as _,4);
            let mut rect=RECT::default();
            if cloaked==0 && GetWindowRect(h,&mut rect).is_ok(){snapshot.visible.push((h.0 as isize,rect,ex));}
        }
        TRUE
    }
    let mut result=SceneSnapshot{separate_desktop,..Default::default()};
    unsafe{EnumWindows(Some(window),LPARAM(&mut result as *mut _ as isize))?;}
    Ok(result)
}

fn exclude_window(class: &str, own: bool, ex: u32, protected: bool) -> bool {
    let shadow = matches!(class, "ShellSombra" | "MacJanelaSombra");
    let _ = own; // A regra da cena é a mesma para janelas de outros processos.
    let overlay_styles = WS_EX_LAYERED.0 | WS_EX_NOACTIVATE.0;
    let overlay =
        !shadow && (ex & WS_EX_TRANSPARENT.0 != 0 || ex & overlay_styles == overlay_styles);
    class.starts_with("ShellCentral") || overlay || protected
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn motion_probe_follows_visible_window_and_releases_desktop() {
        let screen=RECT{left:-800,top:0,right:0,bottom:600};
        let mut scene=SceneSnapshot::default();
        scene.visible.push((1,screen,WS_EX_LAYERED.0));
        scene.visible.push((2,RECT{left:-100,top:100,right:400,bottom:500},0));
        assert_eq!(scene.anchor(screen),Some((750,300)));
        scene.visible[1].1.left=10;
        assert_eq!(scene.anchor(screen),None);
    }
    #[test]
    fn incomplete_capture_keeps_last_published_generation_and_resumes_without_queue() {
        let mut cursor=CaptureCursor::default();
        assert_eq!(cursor.published,0);
        assert!(cursor.examine(10));cursor.publish(10);
        for rejected in [11,12,15] {
            assert!(cursor.examine(rejected));assert_eq!(cursor.published,10);
            assert!(!cursor.examine(rejected));
        }
        assert!(cursor.examine(20));cursor.publish(20);assert_eq!(cursor.published,20);
    }
    #[test]
    fn capture_copy_requires_full_content_and_allows_padded_texture_extent() {
        let expected=(3840,2160);
        assert!(valid_extent(expected,(3840,2160),expected));
        for content in [(0,0),(3840,0),(1920,1080),(3840,2159)] {
            assert!(!valid_extent(content,(3840,2160),expected));
        }
        assert!(valid_extent(expected,(3840,2176),expected));
        assert!(!valid_extent(expected,(1920,1080),expected));
        assert!(!valid_extent((0,0),(0,0),(0,0)));
    }
    #[test]
    fn excluded_control_centre_events_do_not_rebuild_window_scene() {
        for class in ["ShellCentral","ShellCentralFundo","ShellCentralVeu","ShellCentralCena"] {
            assert!(!scene_event_matters(class,true));
            assert!(scene_event_matters(class,false));
        }
        for class in ["Chrome_WidgetWin_1","ShellSombra","MacJanelaSombra","SequoiaMesa"] {
            assert!(scene_event_matters(class,true));
        }
    }
    #[test]
    fn scene_keeps_both_shadow_classes_and_opaque_apps() {
        let styles = WS_EX_LAYERED.0 | WS_EX_TRANSPARENT.0 | WS_EX_NOACTIVATE.0;
        for class in ["ShellSombra", "MacJanelaSombra"] {
            for own in [false, true] {
                assert!(!exclude_window(class, own, styles, false));
            }
        }
        assert!(!exclude_window("Chrome_WidgetWin_1", false, 0, false));
        assert!(!exclude_window("SequoiaMesa", true, 0, false));
    }

    #[test]
    fn scene_excludes_glass_overlays_and_protected_content() {
        for own in [false, true] {
            for class in [
                "ShellCentral",
                "ShellCentralFundo",
                "ShellCentralVeu",
                "ShellCentralCena",
            ] {
                assert!(exclude_window(class, own, 0, false));
            }
        }
        assert!(!exclude_window("ShellDock", true, 0, false));
        assert!(exclude_window("Overlay", false, WS_EX_TRANSPARENT.0, false));
        assert!(exclude_window("Protected", false, 0, true));
        assert!(exclude_window("ShellSombra", false, 0, true));
    }
}
