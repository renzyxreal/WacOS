//! Backend compartilhado de sessões de áudio (Core Audio) para o Mixer e Controles da Ilha Dinâmica.
//! Lê saída padrão, microfone padrão, lista de saídas ativas e o volume/mudo/estado por aplicativo
//! via `IMMDeviceEnumerator`, `IAudioEndpointVolume` e `IAudioSessionManager2`.
#![allow(dead_code)]

use std::ffi::c_void;

use comum::windows::core::*;
use comum::windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
use comum::windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use comum::windows::Win32::Media::Audio::*;
use comum::windows::Win32::System::Com::*;
use comum::windows::Win32::System::Threading::{
    GetCurrentProcessId, OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
    PROCESS_QUERY_LIMITED_INFORMATION,
};
use comum::windows::Win32::Foundation::{CloseHandle, S_OK};
use comum::*;

use crate::{apps, central, shell};

#[derive(Clone, Default)]
pub struct SaidaAudio {
    pub id: String,
    pub nome: String,
    pub padrao: bool,
}

#[derive(Clone, Default)]
pub struct AppSessao {
    pub exe: String,
    pub nome: String,
    pub volume: f32,
    pub mudo: bool,
    pub tocando: bool,
}

#[derive(Clone, Default)]
pub struct SnapshotAudio {
    pub ok: bool,
    pub vol_saida: f32,
    pub mudo_saida: bool,
    pub nome_saida: String,
    pub tem_mic: bool,
    pub vol_mic: f32,
    pub mudo_mic: bool,
    pub nome_mic: String,
    pub saidas: Vec<SaidaAudio>,
    pub apps: Vec<AppSessao>,
}

fn enumerador() -> Option<IMMDeviceEnumerator> {
    unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok() }
}

fn id_dispositivo(d: &IMMDevice) -> String {
    unsafe {
        match d.GetId() {
            Ok(p) => {
                let s = from_w(p.as_wide());
                CoTaskMemFree(Some(p.0 as *const c_void));
                s
            }
            Err(_) => String::new(),
        }
    }
}

fn nome_dispositivo(d: &IMMDevice) -> String {
    unsafe {
        let Ok(ps) = d.OpenPropertyStore(STGM_READ) else {
            return String::new();
        };
        prop_text(&ps, &PKEY_Device_FriendlyName)
    }
}

fn nome_app(exe: &str) -> String {
    let low = exe.to_lowercase();
    for a in apps::list().iter() {
        if !a.exe.is_empty() && a.exe.to_lowercase() == low {
            return if a.finder { a.name.clone() } else { apps::nome_visivel(&a.name, &a.exe) };
        }
    }
    let mut n = exe.rsplit('\\').next().unwrap_or("").to_string();
    if n.len() > 4 && n.to_lowercase().ends_with(".exe") {
        n.truncate(n.len() - 4);
    }
    let mut c = n.chars();
    let n = match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
        None => n,
    };
    apps::nome_visivel(&n, exe)
}

fn exe_do_pid(pid: u32) -> String {
    if pid == 0 {
        return String::new();
    }
    unsafe {
        if pid == GetCurrentProcessId() {
            return String::new();
        }
        let Ok(ph) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            return String::new();
        };
        let mut buf = [0u16; 260];
        let mut len = buf.len() as u32;
        let out = if QueryFullProcessImageNameW(ph, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len).is_ok() {
            String::from_utf16_lossy(&buf[..len as usize])
        } else {
            String::new()
        };
        let _ = CloseHandle(ph);
        out
    }
}

/// Lê um retrato instantâneo da saída padrão, microfone, saídas disponíveis e apps com sessões ativas.
pub fn ler_snapshot() -> SnapshotAudio {
    let mut snap = SnapshotAudio::default();
    if shell::foto() {
        return snap;
    }
    let Some(en) = enumerador() else {
        return snap;
    };
    unsafe {
        let mut def_id = String::new();
        if let Ok(d) = en.GetDefaultAudioEndpoint(eRender, eConsole) {
            def_id = id_dispositivo(&d);
            snap.nome_saida = nome_dispositivo(&d);
            if let Ok(v) = d.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None) {
                snap.vol_saida = v.GetMasterVolumeLevelScalar().unwrap_or(0.0).clamp(0.0, 1.0);
                snap.mudo_saida = v.GetMute().map(|b| b.as_bool()).unwrap_or(false);
                snap.ok = true;
            }
            // Sessões por aplicativo
            if let Ok(mg) = d.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None) {
                if let Ok(se) = mg.GetSessionEnumerator() {
                    let total = se.GetCount().unwrap_or(0);
                    for i in 0..total {
                        let Ok(c) = se.GetSession(i) else { continue };
                        let st = c.GetState().unwrap_or(AudioSessionStateExpired);
                        if st == AudioSessionStateExpired {
                            continue;
                        }
                        let tocando = st == AudioSessionStateActive;
                        let Ok(c2) = c.cast::<IAudioSessionControl2>() else { continue };
                        if c2.IsSystemSoundsSession() == S_OK {
                            continue;
                        }
                        let exe = exe_do_pid(c2.GetProcessId().unwrap_or(0));
                        if exe.is_empty() {
                            continue;
                        }
                        let Ok(sv) = c.cast::<ISimpleAudioVolume>() else { continue };
                        let vol = sv.GetMasterVolume().unwrap_or(1.0).clamp(0.0, 1.0);
                        let mudo = sv.GetMute().map(|b| b.as_bool()).unwrap_or(false);
                        if let Some(a) = snap.apps.iter_mut().find(|a| a.exe.eq_ignore_ascii_case(&exe)) {
                            a.tocando |= tocando;
                            a.volume = a.volume.max(vol);
                            a.mudo &= mudo;
                        } else if snap.apps.len() < 16 {
                            snap.apps.push(AppSessao { nome: nome_app(&exe), exe, volume: vol, mudo, tocando });
                        }
                    }
                }
            }
        }
        // Microfone padrão
        if let Ok(mic) = en.GetDefaultAudioEndpoint(eCapture, eConsole) {
            snap.nome_mic = nome_dispositivo(&mic);
            if let Ok(v) = mic.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None) {
                snap.vol_mic = v.GetMasterVolumeLevelScalar().unwrap_or(1.0).clamp(0.0, 1.0);
                snap.mudo_mic = v.GetMute().map(|b| b.as_bool()).unwrap_or(false);
                snap.tem_mic = true;
            }
        }
        // Lista de saídas de áudio ativas
        if let Ok(col) = en.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE) {
            let n = col.GetCount().unwrap_or(0);
            for i in 0..n {
                let Ok(dev) = col.Item(i) else { continue };
                let id = id_dispositivo(&dev);
                if id.is_empty() {
                    continue;
                }
                let nome = nome_dispositivo(&dev);
                snap.saidas.push(SaidaAudio { padrao: id == def_id, id, nome });
            }
        }
    }
    snap.apps.sort_by(|a, b| b.tocando.cmp(&a.tocando).then_with(|| a.nome.to_lowercase().cmp(&b.nome.to_lowercase())));
    snap
}

pub fn definir_volume_saida(v: f32) {
    if shell::foto() {
        return;
    }
    let v = v.clamp(0.0, 1.0);
    unsafe {
        if let Some(en) = enumerador() {
            if let Ok(d) = en.GetDefaultAudioEndpoint(eRender, eConsole) {
                if let Ok(ep) = d.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None) {
                    let _ = ep.SetMasterVolumeLevelScalar(v, std::ptr::null());
                    if v > 0.005 {
                        let _ = ep.SetMute(false, std::ptr::null());
                    }
                }
            }
        }
    }
}

pub fn definir_mudo_saida(mudo: bool) {
    if shell::foto() {
        return;
    }
    unsafe {
        if let Some(en) = enumerador() {
            if let Ok(d) = en.GetDefaultAudioEndpoint(eRender, eConsole) {
                if let Ok(ep) = d.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None) {
                    let _ = ep.SetMute(mudo, std::ptr::null());
                }
            }
        }
    }
}

pub fn alternar_mudo_saida() -> bool {
    let snap = ler_snapshot();
    let novo = !snap.mudo_saida;
    definir_mudo_saida(novo);
    novo
}

pub fn definir_volume_mic(v: f32) {
    if shell::foto() {
        return;
    }
    let v = v.clamp(0.0, 1.0);
    unsafe {
        if let Some(en) = enumerador() {
            if let Ok(d) = en.GetDefaultAudioEndpoint(eCapture, eConsole) {
                if let Ok(ep) = d.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None) {
                    let _ = ep.SetMasterVolumeLevelScalar(v, std::ptr::null());
                    if v > 0.005 {
                        let _ = ep.SetMute(false, std::ptr::null());
                    }
                }
            }
        }
    }
}

pub fn definir_mudo_mic(mudo: bool) {
    if shell::foto() {
        return;
    }
    unsafe {
        if let Some(en) = enumerador() {
            if let Ok(d) = en.GetDefaultAudioEndpoint(eCapture, eConsole) {
                if let Ok(ep) = d.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None) {
                    let _ = ep.SetMute(mudo, std::ptr::null());
                }
            }
        }
    }
}

pub fn alternar_mudo_mic() -> bool {
    let snap = ler_snapshot();
    let novo = !snap.mudo_mic;
    definir_mudo_mic(novo);
    novo
}

pub fn mic_mudo() -> bool {
    ler_snapshot().mudo_mic
}

/// Ajusta o volume e/ou mudo de todas as sessões Core Audio pertencentes a `exe`.
pub fn definir_app_audio(exe: &str, volume: Option<f32>, mudo: Option<bool>) {
    if shell::foto() || exe.is_empty() {
        return;
    }
    let Some(en) = enumerador() else {
        return;
    };
    unsafe {
        let Ok(d) = en.GetDefaultAudioEndpoint(eRender, eConsole) else { return };
        let Ok(mg) = d.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None) else { return };
        let Ok(se) = mg.GetSessionEnumerator() else { return };
        let total = se.GetCount().unwrap_or(0);
        for i in 0..total {
            let Ok(c) = se.GetSession(i) else { continue };
            let Ok(c2) = c.cast::<IAudioSessionControl2>() else { continue };
            let cur = exe_do_pid(c2.GetProcessId().unwrap_or(0));
            if !cur.eq_ignore_ascii_case(exe) {
                continue;
            }
            let Ok(sv) = c.cast::<ISimpleAudioVolume>() else { continue };
            if let Some(v) = volume {
                let vc = v.clamp(0.0, 1.0);
                let _ = sv.SetMasterVolume(vc, std::ptr::null());
                if mudo.is_none() && vc > 0.005 {
                    let _ = sv.SetMute(false, std::ptr::null());
                }
            }
            if let Some(m) = mudo {
                let _ = sv.SetMute(m, std::ptr::null());
            }
        }
    }
}

pub fn trocar_saida_padrao(id: &str) {
    if !id.is_empty() {
        central::set_default_output(id);
    }
}
