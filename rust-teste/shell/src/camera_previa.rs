//! Prévia de câmera ao vivo via Windows Media Foundation (`IMFSourceReader`) para a Ilha Dinâmica.
//! Só abre o dispositivo após clique explícito do usuário e fecha imediatamente ao sair da página
//! ou recolher a ilha — zero uso de câmera em repouso.
#![allow(dead_code)]

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use comum::windows::core::*;
use comum::windows::Win32::Media::MediaFoundation::*;
use comum::windows::Win32::System::Com::{CoInitializeEx, CoTaskMemFree, CoUninitialize, COINIT_MULTITHREADED};
use comum::*;

#[derive(Clone, Default)]
pub struct DispositivoCamera {
    pub link: String,
    pub nome: String,
}

#[derive(Clone)]
pub struct QuadroCamera {
    pub w: u32,
    pub h: u32,
    /// BGRA pré-multiplicado (já espelhado horizontalmente para efeito espelho)
    pub px: Arc<Vec<u8>>,
    pub geracao: u64,
}

#[derive(Clone, Default)]
pub struct EstadoCamera {
    pub rodando: bool,
    pub erro: Option<String>,
    pub dispositivo_atual: String,
    pub dispositivos: Vec<DispositivoCamera>,
    pub quadro: Option<QuadroCamera>,
}

static RODAR: AtomicBool = AtomicBool::new(false);
static SESSAO_ID: AtomicU64 = AtomicU64::new(0);
static QUADRO_GEN: AtomicU64 = AtomicU64::new(0);
static ESTADO: Mutex<EstadoCamera> = Mutex::new(EstadoCamera {
    rodando: false,
    erro: None,
    dispositivo_atual: String::new(),
    dispositivos: Vec::new(),
    quadro: None,
});
static AO_QUADRO: Mutex<Option<fn()>> = Mutex::new(None);

pub fn registrar_aviso(f: fn()) {
    if let Ok(mut g) = AO_QUADRO.lock() {
        *g = Some(f);
    }
}

fn notificar() {
    let cb = AO_QUADRO.lock().ok().and_then(|g| *g);
    if let Some(f) = cb {
        f();
    }
}

unsafe fn ler_str_attr(a: &IMFAttributes, k: &GUID) -> String {
    let mut ptr = PWSTR::null();
    let mut len = 0u32;
    if a.GetAllocatedString(k, &mut ptr, &mut len).is_ok() && !ptr.0.is_null() {
        let s = String::from_utf16_lossy(std::slice::from_raw_parts(ptr.0, len as usize));
        CoTaskMemFree(Some(ptr.0 as *const _));
        s
    } else {
        String::new()
    }
}

unsafe fn listar_mf() -> Vec<DispositivoCamera> {
    let mut out = Vec::new();
    let mut attrs: Option<IMFAttributes> = None;
    if MFCreateAttributes(&mut attrs, 1).is_err() {
        return out;
    }
    let Some(attrs) = attrs else { return out };
    if attrs.SetGUID(&MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE, &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_GUID).is_err() {
        return out;
    }
    let mut ptr: *mut Option<IMFActivate> = std::ptr::null_mut();
    let mut count = 0u32;
    if MFEnumDeviceSources(&attrs, &mut ptr, &mut count).is_ok() && !ptr.is_null() {
        let slice = std::slice::from_raw_parts(ptr, count as usize);
        for item in slice {
            if let Some(act) = item {
                if let Ok(ia) = act.cast::<IMFAttributes>() {
                    let nome = ler_str_attr(&ia, &MF_DEVSOURCE_ATTRIBUTE_FRIENDLY_NAME);
                    let link = ler_str_attr(&ia, &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_SYMBOLIC_LINK);
                    if !link.is_empty() {
                        out.push(DispositivoCamera {
                            nome: if nome.is_empty() { "Camera".into() } else { nome },
                            link,
                        });
                    }
                }
            }
        }
        for item in std::slice::from_raw_parts_mut(ptr, count as usize) {
            let _ = item.take();
        }
        CoTaskMemFree(Some(ptr as *const _));
    }
    out
}

pub fn atualizar_lista() -> Vec<DispositivoCamera> {
    // Executa enumeração MF/COM em thread MTA dedicada para jamais mexer no apartamento STA da UI do Shell.
    let lista = std::thread::spawn(|| unsafe {
        let co_ok = CoInitializeEx(None, COINIT_MULTITHREADED).is_ok();
        let ok_mf = MFStartup(MF_VERSION, MFSTARTUP_LITE).is_ok();
        let v = if ok_mf { listar_mf() } else { Vec::new() };
        if ok_mf {
            let _ = MFShutdown();
        }
        if co_ok {
            CoUninitialize();
        }
        v
    })
    .join()
    .unwrap_or_default();
    if let Ok(mut g) = ESTADO.lock() {
        g.dispositivos = lista.clone();
        if g.dispositivo_atual.is_empty() {
            if let Some(d) = lista.first() {
                g.dispositivo_atual = d.link.clone();
            }
        }
    }
    lista
}

pub fn estado() -> EstadoCamera {
    ESTADO.lock().map(|g| g.clone()).unwrap_or_default()
}

pub fn rodando() -> bool {
    RODAR.load(Ordering::Relaxed)
}

pub fn parar() {
    SESSAO_ID.fetch_add(1, Ordering::SeqCst);
    RODAR.store(false, Ordering::SeqCst);
    if let Ok(mut g) = ESTADO.lock() {
        g.rodando = false;
        g.quadro = None;
    }
    notificar();
}

pub fn iniciar(link_preferido: Option<String>) {
    let sessao = SESSAO_ID.fetch_add(1, Ordering::SeqCst) + 1;
    RODAR.store(true, Ordering::SeqCst);
    if let Ok(mut g) = ESTADO.lock() {
        g.rodando = true;
        g.erro = None;
        g.quadro = None;
        if let Some(l) = link_preferido.as_ref().filter(|s| !s.is_empty()) {
            g.dispositivo_atual = l.clone();
        }
    }
    notificar();

    std::thread::spawn(move || {
        unsafe {
            let co_ok = CoInitializeEx(None, COINIT_MULTITHREADED).is_ok();
            if MFStartup(MF_VERSION, MFSTARTUP_LITE).is_err() {
                falha(sessao, "Media Foundation indisponível");
                if co_ok {
                    CoUninitialize();
                }
                return;
            }
            let dispositivos = listar_mf();
            let escolhido = link_preferido
                .filter(|l| dispositivos.iter().any(|d| d.link == *l))
                .or_else(|| {
                    ESTADO.lock().ok().and_then(|g| {
                        dispositivos.iter().find(|d| d.link == g.dispositivo_atual).map(|d| d.link.clone())
                    })
                })
                .or_else(|| dispositivos.first().map(|d| d.link.clone()));

            if let Ok(mut g) = ESTADO.lock() {
                g.dispositivos = dispositivos;
                if let Some(ref l) = escolhido {
                    g.dispositivo_atual = l.clone();
                }
            }
            let Some(link) = escolhido else {
                falha(sessao, "Nenhuma câmera encontrada");
                let _ = MFShutdown();
                if co_ok {
                    CoUninitialize();
                }
                return;
            };

            let res = rodar_captura(sessao, &link);
            if let Err(msg) = res {
                falha(sessao, &msg);
            } else if SESSAO_ID.load(Ordering::SeqCst) == sessao {
                // Garante encerramento limpo caso o stream termine (EOF / câmera desconectada)
                RODAR.store(false, Ordering::SeqCst);
                if let Ok(mut g) = ESTADO.lock() {
                    g.rodando = false;
                    g.quadro = None;
                }
                notificar();
            }
            let _ = MFShutdown();
            if co_ok {
                CoUninitialize();
            }
        }
    });
}

fn falha(sessao: u64, msg: &str) {
    if SESSAO_ID.load(Ordering::SeqCst) != sessao {
        return;
    }
    RODAR.store(false, Ordering::SeqCst);
    if let Ok(mut g) = ESTADO.lock() {
        g.rodando = false;
        g.erro = Some(comum::tr(msg));
    }
    notificar();
}

unsafe fn rodar_captura(sessao: u64, link: &str) -> std::result::Result<(), String> {
    let mut attrs: Option<IMFAttributes> = None;
    MFCreateAttributes(&mut attrs, 2).map_err(|_| "Falha ao configurar captura")?;
    let attrs = attrs.ok_or("Atributos ausentes")?;
    attrs.SetGUID(&MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE, &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_GUID)
        .map_err(|_| "Tipo de vídeo inválido")?;
    let wlink = wz(link);
    attrs.SetString(&MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_SYMBOLIC_LINK, pc(&wlink))
        .map_err(|_| "Link de câmera inválido")?;

    let source: IMFMediaSource = MFCreateDeviceSource(&attrs).map_err(|_| "Não foi possível abrir a câmera (em uso ou sem permissão)")?;

    let mut r_attrs: Option<IMFAttributes> = None;
    let _ = MFCreateAttributes(&mut r_attrs, 1);
    if let Some(ref ra) = r_attrs {
        let _ = ra.SetUINT32(&MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, 1);
    }
    let reader: IMFSourceReader = MFCreateSourceReaderFromMediaSource(&source, r_attrs.as_ref())
        .map_err(|_| "Falha ao criar leitor de vídeo")?;

    // Negocia RGB32 (BGRA em little-endian)
    let mt = MFCreateMediaType().map_err(|_| "Falha ao criar tipo de mídia")?;
    let _ = mt.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video);
    let _ = mt.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32);
    reader.SetCurrentMediaType(MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32, None, &mt)
        .map_err(|_| "Formato de vídeo não suportado")?;

    let cur = reader.GetCurrentMediaType(MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32)
        .map_err(|_| "Dimensões de vídeo indisponíveis")?;
    let frame_size = cur.GetUINT64(&MF_MT_FRAME_SIZE).unwrap_or((640u64 << 32) | 360u64);
    let src_w = ((frame_size >> 32) as u32).clamp(16, 4096);
    let src_h = ((frame_size & 0xFFFF_FFFF) as u32).clamp(16, 4096);
    let stride_i32 = cur.GetUINT32(&MF_MT_DEFAULT_STRIDE).map(|v| v as i32).unwrap_or((src_w * 4) as i32);
    let bottom_up = stride_i32 < 0;
    let src_stride = stride_i32.unsigned_abs().max(src_w * 4) as usize;

    // Reduz para uma prévia leve (máx 480px de largura) para economizar GPU/CPU
    let scale = (480.0 / src_w as f32).min(1.0);
    let dst_w = ((src_w as f32 * scale).round() as u32).max(16);
    let dst_h = ((src_h as f32 * scale).round() as u32).max(16);

    while RODAR.load(Ordering::Relaxed) && SESSAO_ID.load(Ordering::SeqCst) == sessao {
        let mut flags = 0u32;
        let mut sample: Option<IMFSample> = None;
        let hr = reader.ReadSample(
            MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32,
            0,
            None,
            Some(&mut flags),
            None,
            Some(&mut sample),
        );
        if hr.is_err() || (flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32) != 0 {
            break;
        }
        if let Some(smp) = sample {
            if let Ok(buf) = smp.ConvertToContiguousBuffer() {
                let mut data_ptr: *mut u8 = std::ptr::null_mut();
                let mut cur_len = 0u32;
                if buf.Lock(&mut data_ptr, None, Some(&mut cur_len)).is_ok() && !data_ptr.is_null() {
                    let bytes = std::slice::from_raw_parts(data_ptr, cur_len as usize);
                    let mut out = vec![0u8; (dst_w * dst_h * 4) as usize];
                    for dy in 0..dst_h {
                        let sy0 = (dy as u64 * src_h as u64 / dst_h as u64) as usize;
                        let sy = if bottom_up { (src_h as usize - 1).saturating_sub(sy0) } else { sy0 };
                        let row_off = sy * src_stride;
                        for dx in 0..dst_w {
                            // Espelhamento horizontal para prévia tipo espelho
                            let sx = ((dst_w - 1 - dx) as u64 * src_w as u64 / dst_w as u64) as usize;
                            let si = row_off + sx * 4;
                            let di = ((dy * dst_w + dx) * 4) as usize;
                            if si + 3 < bytes.len() && di + 3 < out.len() {
                                out[di] = bytes[si];
                                out[di + 1] = bytes[si + 1];
                                out[di + 2] = bytes[si + 2];
                                out[di + 3] = 255;
                            }
                        }
                    }
                    let _ = buf.Unlock();
                    let gen = QUADRO_GEN.fetch_add(1, Ordering::Relaxed) + 1;
                    if let Ok(mut g) = ESTADO.lock() {
                        if SESSAO_ID.load(Ordering::SeqCst) == sessao && RODAR.load(Ordering::Relaxed) {
                            g.quadro = Some(QuadroCamera { w: dst_w, h: dst_h, px: Arc::new(out), geracao: gen });
                        }
                    }
                    notificar();
                }
            }
        }
        // ~20 fps bastam para prévia na ilha
        std::thread::sleep(Duration::from_millis(45));
    }
    let _ = source.Shutdown();
    Ok(())
}
