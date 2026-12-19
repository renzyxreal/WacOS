//! Diagnóstico passivo: compara pixels sem ativar, mover ou mostrar janelas na tela.
use comum::windows::{
    core::*,
    Foundation::TypedEventHandler,
    Graphics::{
        Capture::*,
        DirectX::{Direct3D11::IDirect3DDevice, DirectXPixelFormat},
    },
    Win32::{
        Foundation::*,
        Graphics::{
            Direct3D::*,
            Direct3D11::*,
            Dwm::*,
            Dxgi::{Common::*, IDXGIDevice},
            Gdi::*,
        },
        System::{
            Com::*,
            WinRT::{self, Direct3D11::*, Graphics::Capture::IGraphicsCaptureItemInterop},
        },
        UI::{HiDpi::*, WindowsAndMessaging::*},
    },
};
use std::{
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use crate::{central_desktop_capture as capture, shell};
struct Report {
    interior_samples: usize,
    interior_matches: usize,
    interior_error: f64,
    shadow_samples: usize,
    shadow_matches: usize,
    shadow_error: f64,
}
impl Report {
    fn passed(&self) -> bool {
        self.interior_matches * 10 >= self.interior_samples * 9
            && self.shadow_samples >= 8
            && self.shadow_matches * 10 >= self.shadow_samples * 9
            && self.shadow_error <= 4.0
    }
    fn json(&self) -> String {
        format!("{{\"passed\":{},\"interior_samples\":{},\"interior_matches\":{},\"interior_mean_error\":{:.4},\"shadow_samples\":{},\"shadow_matches\":{},\"shadow_mean_error\":{:.4},\"visible_test_windows\":0}}\n",self.passed(),self.interior_samples,self.interior_matches,self.interior_error,self.shadow_samples,self.shadow_matches,self.shadow_error)
    }
}

pub(crate) fn run(path: &str) -> i32 {
    match check() {
        Ok(report) => {
            let code = if report.passed() { 0 } else { 1 };
            let json = report.json();
            println!("{json}");
            if std::fs::write(path, json).is_err() {
                2
            } else {
                code
            }
        }
        Err(error) => {
            let json = format!(
                "{{\"passed\":false,\"error_hresult\":\"{:08X}\",\"visible_test_windows\":0}}\n",
                error.code().0 as u32
            );
            let _ = std::fs::write(path, &json);
            println!("{json}");
            2
        }
    }
}
struct Reference {
    session: GraphicsCaptureSession,
    pool: Direct3D11CaptureFramePool,
    latest: Arc<Mutex<Option<Direct3D11CaptureFrame>>>,
}
impl Reference {
    unsafe fn start(item: GraphicsCaptureItem, device: &IDirect3DDevice) -> Result<Self> {
        let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(
            device,
            DirectXPixelFormat::B8G8R8A8UIntNormalized,
            2,
            item.Size()?,
        )?;
        let latest = Arc::new(Mutex::new(None));
        let weak = Arc::downgrade(&latest);
        pool.FrameArrived(
            &TypedEventHandler::<Direct3D11CaptureFramePool, IInspectable>::new(move |pool, _| {
                let (Some(pool), Some(latest)) = (pool.as_ref(), weak.upgrade()) else {
                    return Ok(());
                };
                if let Ok(frame) = pool.TryGetNextFrame() {
                    *latest.lock().unwrap() = Some(frame);
                }
                Ok(())
            }),
        )?;
        let session = pool.CreateCaptureSession(&item)?;
        // Recusa a captura se ela exigir diálogo ou borda visível.
        session.SetIsBorderRequired(false)?;
        if session.IsBorderRequired()? {
            return Err(Error::from(E_ACCESSDENIED));
        }
        session.SetIsCursorCaptureEnabled(false)?;
        session.SetMinUpdateInterval(comum::windows::Foundation::TimeSpan { Duration: 0 })?;
        session.StartCapture()?;
        Ok(Self {
            session,
            pool,
            latest,
        })
    }
}
impl Drop for Reference {
    fn drop(&mut self) {
        let _ = self.session.Close();
        let _ = self.pool.Close();
    }
}

unsafe fn pixels(
    device: &ID3D11Device,
    context: &ID3D11DeviceContext,
    texture: &ID3D11Texture2D,
    points: &[(i32, i32)],
) -> Result<Vec<[u8; 4]>> {
    let mut desc = D3D11_TEXTURE2D_DESC::default();
    texture.GetDesc(&mut desc);
    if points
        .iter()
        .any(|&(x, y)| x < 0 || y < 0 || x >= desc.Width as i32 || y >= desc.Height as i32)
    {
        return Err(Error::from(E_INVALIDARG));
    }
    let read_desc = D3D11_TEXTURE2D_DESC {
        Width: points.len() as u32,
        Height: 1,
        MipLevels: 1,
        ArraySize: 1,
        Format: desc.Format,
        SampleDesc: DXGI_SAMPLE_DESC {
            Count: 1,
            Quality: 0,
        },
        Usage: D3D11_USAGE_STAGING,
        CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
        ..Default::default()
    };
    let mut read = None;
    device.CreateTexture2D(&read_desc, None, Some(&mut read))?;
    let read = read.ok_or(Error::from(E_FAIL))?;
    for (i, &(x, y)) in points.iter().enumerate() {
        context.CopySubresourceRegion(
            &read,
            0,
            i as u32,
            0,
            0,
            texture,
            0,
            Some(&D3D11_BOX {
                left: x as u32,
                top: y as u32,
                front: 0,
                right: x as u32 + 1,
                bottom: y as u32 + 1,
                back: 1,
            }),
        );
    }
    let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
    context.Map(&read, 0, D3D11_MAP_READ, 0, Some(&mut mapped))?;
    let result = std::slice::from_raw_parts(mapped.pData as *const u8, points.len() * 4)
        .chunks_exact(4)
        .map(|p| [p[0], p[1], p[2], p[3]])
        .collect();
    context.Unmap(&read, 0);
    Ok(result)
}
unsafe fn texture(frame: &Direct3D11CaptureFrame) -> Result<ID3D11Texture2D> {
    frame
        .Surface()?
        .cast::<IDirect3DDxgiInterfaceAccess>()?
        .GetInterface()
}
fn comparison(a: &[[u8; 4]], b: &[[u8; 4]]) -> (usize, f64) {
    let mut matches = 0;
    let mut sum = 0u64;
    for (a, b) in a.iter().zip(b) {
        let mut worst = 0;
        for k in 0..3 {
            let d = a[k].abs_diff(b[k]);
            worst = worst.max(d);
            sum += d as u64;
        }
        if worst <= 12 {
            matches += 1;
        }
    }
    (matches, sum as f64 / (a.len().max(1) * 3) as f64)
}

unsafe fn excluded_regions() -> Vec<RECT> {
    unsafe extern "system" fn collect(h: HWND, p: LPARAM) -> BOOL {
        if IsWindowVisible(h).as_bool() {
            let class = shell::class_name(h);
            if class.starts_with("ShellCentral")
                || matches!(
                    class.as_str(),
                    "ShellDock" | "ShellBarraDeMenus" | "ShellIlha"
                )
            {
                let mut rect = RECT::default();
                if GetWindowRect(h, &mut rect).is_ok() {
                    (*(p.0 as *mut Vec<RECT>)).push(rect);
                }
            }
        }
        TRUE
    }
    let mut result = Vec::new();
    let _ = EnumWindows(Some(collect), LPARAM(&mut result as *mut _ as isize));
    result
}

fn shadow_points(frame: RECT, monitor: RECT, excluded: &[RECT]) -> Vec<(i32, i32)> {
    let mut points = Vec::new();
    for offset in [2, 6, 12, 24, 40] {
        for fraction in [1, 2, 3] {
            let x = frame.left + (frame.right - frame.left) * fraction / 4;
            let y = frame.top + (frame.bottom - frame.top) * fraction / 4;
            for point in [
                (frame.left - offset, y),
                (frame.right + offset, y),
                (x, frame.top - offset),
                (x, frame.bottom + offset),
            ] {
                let inside = |r: &RECT| {
                    point.0 >= r.left && point.0 < r.right && point.1 >= r.top && point.1 < r.bottom
                };
                if inside(&monitor) && !excluded.iter().any(inside) {
                    points.push(point);
                }
            }
        }
    }
    points
}

fn check() -> Result<Report> {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        let _queue = WinRT::CreateDispatcherQueueController(WinRT::DispatcherQueueOptions {
            dwSize: std::mem::size_of::<WinRT::DispatcherQueueOptions>() as u32,
            threadType: WinRT::DQTYPE_THREAD_CURRENT,
            apartmentType: WinRT::DQTAT_COM_NONE,
        })?;
        let foreground_before = GetForegroundWindow();
        let window = foreground_before;
        if window.0.is_null() {
            return Err(Error::from(E_FAIL));
        }
        let mut affinity = 0;
        if GetWindowDisplayAffinity(window, &mut affinity).is_ok() && affinity != 0 {
            return Err(Error::from(E_ACCESSDENIED));
        }
        let monitor = MonitorFromWindow(window, MONITOR_DEFAULTTOPRIMARY);
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if !GetMonitorInfoW(monitor, &mut info).as_bool() {
            return Err(Error::from_win32());
        }
        let mon = info.rcMonitor;
        let (mut device, mut context) = (None, None);
        D3D11CreateDevice(
            None,
            D3D_DRIVER_TYPE_HARDWARE,
            None,
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            None,
            D3D11_SDK_VERSION,
            Some(&mut device),
            None,
            Some(&mut context),
        )?;
        let device = device.ok_or(Error::from(E_FAIL))?;
        let context = context.ok_or(Error::from(E_FAIL))?;
        let dx: IDXGIDevice = device.cast()?;
        let capture_device: IDirect3DDevice = CreateDirect3D11DeviceFromDXGIDevice(&dx)?.cast()?;
        let interop = factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?;
        let reference = Reference::start(interop.CreateForWindow(window)?, &capture_device)?;
        let desktop_reference =
            Reference::start(interop.CreateForMonitor(monitor)?, &capture_device)?;
        let mut scene = capture::DesktopScene::start(&device, mon)?;
        let start = Instant::now();
        let mut native = None;
        while start.elapsed() < Duration::from_secs(4) {
            let mut msg = MSG::default();
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            if native.is_none() {
                native = scene.sample(&context);
            }
            if native.is_some()
                && reference.latest.lock().unwrap().is_some()
                && desktop_reference.latest.lock().unwrap().is_some()
                && start.elapsed() > Duration::from_millis(400)
            {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        let (_, _, native) = scene.sample(&context).ok_or(Error::from(E_FAIL))?;
        if std::env::var_os("WACOS_CC_LATENCY").is_some() {
            let timing = scene.timing();
            if timing[0] <= 0.0 || !timing.windows(2).all(|p| p[1] >= p[0]) {
                return Err(Error::from(E_UNEXPECTED));
            }
        }
        let lock = reference.latest.lock().unwrap();
        let frame = lock.as_ref().ok_or(Error::from(E_FAIL))?;
        let size = frame.ContentSize()?;
        let ref_texture = texture(frame)?;
        let mut wr = RECT::default();
        GetWindowRect(window, &mut wr)?;
        if size.Width != wr.right - wr.left || size.Height != wr.bottom - wr.top {
            DwmGetWindowAttribute(
                window,
                DWMWA_EXTENDED_FRAME_BOUNDS,
                &mut wr as *mut _ as _,
                std::mem::size_of::<RECT>() as u32,
            )?;
        }
        let mut client = RECT::default();
        GetClientRect(window, &mut client)?;
        let mut origin = POINT::default();
        let _ = ClientToScreen(window, &mut origin);
        let (left, top, right, bottom) = (
            (origin.x + 48).max(mon.left),
            (origin.y + 64).max(mon.top),
            (origin.x + client.right - 48).min(mon.right),
            (origin.y + client.bottom - 48).min(mon.bottom),
        );
        if right - left < 100 || bottom - top < 100 {
            return Err(Error::from(E_INVALIDARG));
        }
        let mut screen_points = Vec::new();
        for y in 1..=5 {
            for x in 1..=5 {
                screen_points.push((left + (right - left) * x / 6, top + (bottom - top) * y / 6));
            }
        }
        let native_points: Vec<_> = screen_points
            .iter()
            .map(|&(x, y)| (x - mon.left, y - mon.top))
            .collect();
        let window_points: Vec<_> = screen_points
            .iter()
            .map(|&(x, y)| (x - wr.left, y - wr.top))
            .collect();
        let a = pixels(&device, &context, &native, &native_points)?;
        let b = pixels(&device, &context, &ref_texture, &window_points)?;
        let (matches, error) = comparison(&a, &b);
        let unchanged = GetForegroundWindow() == window;
        println!(
            "foreground_class={} samples={} matches={} mean_error={:.3} foreground_unchanged={}",
            shell::class_name(window),
            a.len(),
            matches,
            error,
            unchanged
        );
        if !unchanged || matches < 23 {
            return Err(Error::from(E_FAIL));
        }
        let mut frame_bounds = RECT::default();
        DwmGetWindowAttribute(
            window,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            &mut frame_bounds as *mut _ as _,
            std::mem::size_of::<RECT>() as u32,
        )?;
        let shadow = shadow_points(frame_bounds, mon, &excluded_regions());
        let screen_lock = desktop_reference.latest.lock().unwrap();
        let desktop = texture(screen_lock.as_ref().ok_or(Error::from(E_FAIL))?)?;
        let shadow_texture_points: Vec<_> = shadow
            .iter()
            .map(|&(x, y)| (x - mon.left, y - mon.top))
            .collect();
        let (shadow_matches, shadow_error) = if shadow.is_empty() {
            (0, 0.0)
        } else {
            comparison(
                &pixels(&device, &context, &native, &shadow_texture_points)?,
                &pixels(&device, &context, &desktop, &shadow_texture_points)?,
            )
        };
        Ok(Report {
            interior_samples: a.len(),
            interior_matches: matches,
            interior_error: error,
            shadow_samples: shadow.len(),
            shadow_matches,
            shadow_error,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shadow_samples_cover_all_sides_beyond_frame_and_avoid_excluded_surfaces() {
        let frame = RECT {
            left: 100,
            top: 100,
            right: 300,
            bottom: 300,
        };
        let monitor = RECT {
            left: 0,
            top: 0,
            right: 400,
            bottom: 400,
        };
        let excluded = RECT {
            left: 300,
            top: 0,
            right: 400,
            bottom: 400,
        };
        let points = shadow_points(frame, monitor, &[excluded]);
        assert_eq!(points.len(), 45);
        assert!(points
            .iter()
            .all(|&(x, y)| x < frame.left || y < frame.top || y >= frame.bottom));
        assert!(points.contains(&(60, 150)) && points.contains(&(150, 340)));
    }
    #[test]
    fn opaque_pixels_alone_cannot_pass_a_shadow_check() {
        let report = Report {
            interior_samples: 25,
            interior_matches: 25,
            interior_error: 0.0,
            shadow_samples: 0,
            shadow_matches: 0,
            shadow_error: 0.0,
        };
        assert!(!report.passed());
    }
}
