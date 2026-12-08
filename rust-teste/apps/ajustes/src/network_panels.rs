use std::{sync::{Mutex, atomic::{AtomicBool, Ordering}}, time::{SystemTime, UNIX_EPOCH}};
use comum::{*, windows::{core::*, Foundation::DateTime, Networking::{Connectivity::*, NetworkOperators::*}, Win32::System::WinRT::{RoInitialize, RoUninitialize, RO_INIT_MULTITHREADED}}};
use crate::{modelo::*, paginas::*, w_comum as wc};

pub(super) type Outcome<T> = std::result::Result<T, String>;
pub(super) struct Cache<T> { pub(super) value: Mutex<Option<T>>, pub(super) error: Mutex<String>, pub(super) busy: AtomicBool }
impl<T> Cache<T> { pub(super) const fn new() -> Self { Self { value: Mutex::new(None), error: Mutex::new(String::new()), busy: AtomicBool::new(false) } } }
pub(super) fn work<T: Send + 'static>(cache: &'static Cache<T>, read: fn() -> Outcome<T>, action: impl FnOnce() -> Outcome<()> + Send + 'static) {
    if crate::modo_foto() || cache.busy.swap(true, Ordering::SeqCst) { return; }
    std::thread::spawn(move || {
        let initialized = unsafe { RoInitialize(RO_INIT_MULTITHREADED).is_ok() };
        let result = action();
        let data = read();
        let mut error = cache.error.lock().unwrap();
        *error = result.err().unwrap_or_default();
        match data { Ok(data) => *cache.value.lock().unwrap() = Some(data), Err(e) => { if error.is_empty() { *error = e; } } }
        drop(error);
        if initialized { unsafe { RoUninitialize(); } }
        cache.busy.store(false, Ordering::SeqCst);
        crate::rebuild();
    });
    crate::rebuild();
}
pub(super) fn begin<T: Send + 'static>(cache: &'static Cache<T>, read: fn() -> Outcome<T>) {
    let empty = cache.value.lock().unwrap().is_none();
    let clean = cache.error.lock().unwrap().is_empty();
    if empty && clean { work(cache, read, || Ok(())); }
}
pub(super) fn footer<T: Send + 'static>(p: &mut Page, cache: &'static Cache<T>, read: fn() -> Outcome<T>) {
    let error = cache.error.lock().unwrap().clone();
    if !error.is_empty() { p.groups.push(g0(vec![hint(&error)])); }
    if cache.busy.load(Ordering::SeqCst) { p.groups.push(g0(vec![hint("Atualizando…")])); }
    p.groups.push(g0(vec![button("Atualizar", "Atualizar", move || work(cache, read, || Ok(())), "")]));
}
pub(super) fn hint(text: &str) -> Row {
    let text = tr(text);
    let mut row = note(&text);
    row.height = (38.0 + (text.chars().count() / 65) as f32 * 18.0).min(146.0);
    row
}
fn error(e: Error) -> String { e.to_string() }

#[derive(Clone)]
struct Hotspot { name: String, ssid: String, clients: u32, state: TetheringOperationalState, source: GUID }
static HOTSPOT: Cache<Hotspot> = Cache::new();
fn manager(expected: Option<GUID>) -> Result<(NetworkOperatorTetheringManager, ConnectionProfile)> {
    let profile = NetworkInformation::GetInternetConnectionProfile()?;
    if expected.is_some_and(|id| profile.NetworkAdapter().and_then(|a| a.NetworkAdapterId()).ok() != Some(id)) {
        return Err(Error::new(HRESULT(0x80070490u32 as i32), "The shared connection changed. Refresh and try again."));
    }
    Ok((NetworkOperatorTetheringManager::CreateFromConnectionProfile(&profile)?, profile))
}
fn read_hotspot() -> Outcome<Hotspot> {
    (|| -> Result<_> {
        let (manager, profile) = manager(None)?;
        let config = manager.GetCurrentAccessPointConfiguration()?;
        Ok(Hotspot { name: profile.ProfileName()?.to_string(), ssid: config.Ssid()?.to_string(), clients: manager.ClientCount()?, state: manager.TetheringOperationalState()?, source: profile.NetworkAdapter()?.NetworkAdapterId()? })
    })().map_err(|e| format!("{}: {e}", tr("Hotspot indisponível")))
}
fn hotspot_action(source: GUID, action: impl FnOnce(NetworkOperatorTetheringManager) -> Result<()> + Send + 'static) {
    work(&HOTSPOT, read_hotspot, move || action(manager(Some(source)).map_err(error)?.0).map_err(error));
}
fn hotspot_switch(manager: NetworkOperatorTetheringManager, on: bool) -> Result<()> {
    let result = if on { manager.StartTetheringAsync()?.get()? } else { manager.StopTetheringAsync()?.get()? };
    if result.Status()? != TetheringOperationStatus::Success {
        return Err(Error::new(HRESULT(0x80004005u32 as i32), &format!("{:?}: {}", result.Status()?, result.AdditionalErrorMessage()?)));
    }
    Ok(())
}
fn valid_ssid(text: &str) -> bool { !text.is_empty() && text.len() <= 32 && !text.chars().any(char::is_control) }
fn valid_password(text: &str) -> bool { (8..=63).contains(&text.len()) && text.bytes().all(|b| (32..=126).contains(&b)) }
pub fn hotspot() -> Page {
    begin(&HOTSPOT, read_hotspot);
    let mut p = Page::default();
    if let Some(h) = HOTSPOT.value.lock().unwrap().clone() {
        let on = h.state == TetheringOperationalState::On;
        p.groups.push(g0(vec![value_s("Compartilhar conexão de", &h.name), value_s("Status", if on { "Ligado" } else { "Desligado" }), value_s("Dispositivos conectados", &h.clients.to_string())]));
        if !HOTSPOT.busy.load(Ordering::SeqCst) && h.state != TetheringOperationalState::InTransition {
            p.groups.push(g0(vec![button("Hotspot móvel", if on { "Desligar hotspot" } else { "Ligar" }, move || hotspot_action(h.source, move |m| hotspot_switch(m, !on)), "")]));
            if !on {
                let source = h.source;
                let ssid = h.ssid.clone();
                p.groups.push(g0(vec![
                    button("Nome da rede", "Editar…", move || {
                        crate::ask_text(&tr("Nome da rede"), &tr("Até 32 bytes."), "OK", false, std::rc::Rc::new(move |text| {
                            if !valid_ssid(&text) { *HOTSPOT.error.lock().unwrap() = tr("Nome de rede inválido."); crate::rebuild(); return; }
                            hotspot_action(source, move |m| { if m.TetheringOperationalState()? != TetheringOperationalState::Off { return Err(Error::new(HRESULT(0x800700AAu32 as i32), "Turn off the hotspot before editing its configuration.")); } let c = m.GetCurrentAccessPointConfiguration()?; c.SetSsid(&HSTRING::from(text))?; m.ConfigureAccessPointAsync(&c)?.get() });
                        }), &h.ssid);
                    }, &ssid),
                    button("Senha", "Alterar…", move || {
                        crate::ask_text(&tr("Senha"), &tr("De 8 a 63 caracteres ASCII."), "OK", true, std::rc::Rc::new(move |text| {
                            if !valid_password(&text) { *HOTSPOT.error.lock().unwrap() = tr("Senha inválida."); crate::rebuild(); return; }
                            hotspot_action(source, move |m| { if m.TetheringOperationalState()? != TetheringOperationalState::Off { return Err(Error::new(HRESULT(0x800700AAu32 as i32), "Turn off the hotspot before editing its configuration.")); } let c = m.GetCurrentAccessPointConfiguration()?; c.SetPassphrase(&HSTRING::from(text))?; m.ConfigureAccessPointAsync(&c)?.get() });
                        }), "");
                    }, ""),
                ]));
            }
        }
    }
    footer(&mut p, &HOTSPOT, read_hotspot);
    p
}

#[derive(Clone)]
struct Usage { name: String, received: u64, sent: u64, failed: bool }
static USAGE: Cache<Vec<Usage>> = Cache::new();
fn read_usage() -> Outcome<Vec<Usage>> {
    (|| -> Result<_> {
        let end = DateTime { UniversalTime: ((SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs() + 11644473600) * 10_000_000) as i64 };
        let start = DateTime { UniversalTime: end.UniversalTime - 30 * 86400 * 10_000_000 };
        let mut rows = Vec::new();
        for profile in NetworkInformation::GetConnectionProfiles()? {
            let mut row = Usage { name: profile.ProfileName()?.to_string(), received: 0, sent: 0, failed: false };
            let result = (|| -> Result<()> {
                let states = NetworkUsageStates { Roaming: TriStates::DoNotCare, Shared: TriStates::DoNotCare };
                for usage in profile.GetNetworkUsageAsync(start, end, DataUsageGranularity::Total, states)?.get()? {
                    row.received = row.received.saturating_add(usage.BytesReceived()?);
                    row.sent = row.sent.saturating_add(usage.BytesSent()?);
                }
                Ok(())
            })();
            row.failed = result.is_err();
            rows.push(row);
        }
        Ok(rows)
    })().map_err(error)
}
fn bytes(value: u64) -> String {
    if value >= 1_073_741_824 { format!("{:.2} GiB", value as f64 / 1_073_741_824.0) }
    else { format!("{:.2} MiB", value as f64 / 1_048_576.0) }
}
pub fn usage() -> Page {
    begin(&USAGE, read_usage);
    let mut p = Page::default();
    if let Some(rows) = USAGE.value.lock().unwrap().clone() {
        if rows.is_empty() { p.groups.push(g0(vec![hint("Nenhum perfil de rede encontrado.")])); }
        for row in rows {
            p.groups.push(g(if row.failed { vec![hint("Estatísticas indisponíveis para esta conexão.")] } else {
                vec![value_s("Recebido", &bytes(row.received)), value_s("Enviado", &bytes(row.sent)), value_s("Total", &bytes(row.received.saturating_add(row.sent)))]
            }, &row.name, "Últimos 30 dias"));
        }
    }
    footer(&mut p, &USAGE, read_usage);
    p
}

#[derive(Clone, serde::Deserialize)]
struct Adapter { #[serde(rename="Name")] name: String, #[serde(rename="InterfaceGuid")] id: String, #[serde(rename="InterfaceDescription")] description: String, #[serde(rename="AdminStatus")] admin: u32 }
static ADAPTERS: Cache<Vec<Adapter>> = Cache::new();
fn read_adapters() -> Outcome<Vec<Adapter>> {
    let text = wc::ps_saida("ConvertTo-Json -Compress -InputObject @(Get-NetAdapter -ErrorAction Stop | Sort-Object Name | Select-Object Name,InterfaceGuid,InterfaceDescription,@{n='AdminStatus';e={[int]$_.AdminStatus}})", 15000).ok_or_else(|| tr("Não foi possível ler os adaptadores."))?;
    serde_json::from_str(text.trim_start_matches('\u{feff}').trim()).map_err(|e| e.to_string())
}
fn adapter_script(id: &str, enable: bool) -> Option<String> {
    let id = crate::network_config::guid(id)?;
    let command = if enable { "Enable-NetAdapter" } else { "Disable-NetAdapter" };
    Some(format!("$ErrorActionPreference='Stop';try {{$a=@(Get-NetAdapter -IncludeHidden | Where-Object {{[guid]$_.InterfaceGuid -eq [guid]'{id}'}});if($a.Count -ne 1){{exit 10}};$a | {command} -Confirm:$false -ErrorAction Stop;exit 0}}catch{{exit 20}}"))
}
pub fn prepare_capture(id: &str) {
    fn fill<T>(cache: &Cache<T>, result: Outcome<T>) {
        match result { Ok(data) => *cache.value.lock().unwrap() = Some(data), Err(e) => *cache.error.lock().unwrap() = e }
    }
    match id {
        "hotspot" => fill(&HOTSPOT, read_hotspot()),
        "datausage" => fill(&USAGE, read_usage()),
        "adapters" => fill(&ADAPTERS, read_adapters()),
        _ => (),
    }
}
pub fn adapters() -> Page {
    begin(&ADAPTERS, read_adapters);
    let mut p = Page::default();
    if let Some(rows) = ADAPTERS.value.lock().unwrap().clone() {
        if rows.is_empty() { p.groups.push(g0(vec![hint("Nenhum adaptador de rede encontrado.")])); }
        for row in rows {
            let enabled = row.admin == 1;
            let mut controls = vec![value_s("Hardware", &row.description), value_s("Status", if enabled { "Ativado" } else { "Desativado" })];
            if !ADAPTERS.busy.load(Ordering::SeqCst) {
                let title = row.name.clone();
                controls.push(button(&row.name, if enabled { "Desativar" } else { "Ativar" }, move || {
                    if !wc::confirma(&title, if enabled { "A conexão deste adaptador será interrompida ao desativar." } else { "Ativar este adaptador de rede?" }) { return; }
                    let Some(script) = adapter_script(&row.id, !enabled) else { return; };
                    work(&ADAPTERS, read_adapters, move || {
                        match crate::network_config::run_elevated(&script) { 0 => Ok(()), 1223 => Err(tr("Alteração cancelada.")), _ => Err(tr("Não foi possível alterar o adaptador.")) }
                    });
                }, ""));
            }
            p.groups.push(g(controls, &row.name, ""));
        }
    }
    footer(&mut p, &ADAPTERS, read_adapters);
    p
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn hotspot_input() {
        assert!(valid_ssid("My Wi-Fi")); assert!(!valid_ssid("")); assert!(!valid_ssid(&"я".repeat(17)));
        assert!(valid_password("test passphrase")); assert!(!valid_password("short")); assert!(!valid_password("пароль123"));
        assert!(adapter_script("';exit;#",false).is_none());
    }
    #[test] fn adapter_json() {
        let rows: Vec<Adapter> = serde_json::from_str(r#"[{"Name":"Ethernet","InterfaceGuid":"{12345678-1234-1234-1234-123456789abc}","InterfaceDescription":"NIC","AdminStatus":1}]"#).unwrap();
        assert_eq!(rows.len(),1); assert!(adapter_script(&rows[0].id,false).unwrap().contains("Disable-NetAdapter"));
    }
    #[test]
    #[ignore = "reads real hardware and usage without changing network settings"]
    fn read_system() {
        let initialized=unsafe { RoInitialize(RO_INIT_MULTITHREADED).is_ok() };
        let adapters=read_adapters().unwrap();
        assert!(adapters.iter().all(|a| crate::network_config::guid(&a.id).is_some()));
        println!("Adapters: {}",adapters.len());
        let usage=read_usage().unwrap();
        println!("Usage profiles: {}, unavailable: {}",usage.len(),usage.iter().filter(|u|u.failed).count());
        match read_hotspot() { Ok(h) => println!("Hotspot state: {:?}",h.state), Err(e) => println!("Hotspot unavailable: {e}") }
        if initialized { unsafe { RoUninitialize(); } }
    }
}
