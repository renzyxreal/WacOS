use std::{ffi::c_void, sync::atomic::Ordering, time::{Duration, Instant}};
use comum::{*, windows::{core::*, Data::Xml::Dom::XmlDocument, Win32::{NetworkManagement::{IpHelper::*, MobileBroadband::*}, Networking::WinSock::AF_UNSPEC, System::{Com::*, Ole::*}}}};
use crate::{modelo::*, paginas::*, network_panels::{Cache, Outcome, begin, footer, hint, work}, w_comum as wc};

// Undocumented system-wide radio API; do not replace it with registry writes.
windows_core::imp::define_interface!(SystemRadio, SystemRadioVtbl, 0xdb3afbfb_08e6_46c6_aa70_bf9a34c30ab7);
#[repr(C)]
pub struct SystemRadioVtbl {
    base: IUnknown_Vtbl, supported: usize, instances: usize,
    get: unsafe extern "system" fn(*mut c_void, *mut i32, *mut i32, *mut u32) -> HRESULT,
    set: unsafe extern "system" fn(*mut c_void, i32) -> HRESULT,
}
fn radio_manager() -> Result<SystemRadio> {
    unsafe { CoCreateInstance(&GUID::from_u128(0x581333f6_28db_41be_bc7a_ff201f12f3f6), None, CLSCTX_LOCAL_SERVER) }
}
fn flight_state(manager: &SystemRadio) -> Result<bool> {
    let (mut enabled, mut flags, mut reason) = (0, 0, 0);
    unsafe { (Interface::vtable(manager).get)(manager.as_raw(), &mut enabled, &mut flags, &mut reason).ok()?; }
    if !(0..=1).contains(&enabled) { return Err(Error::from_hresult(HRESULT(0x8007000Du32 as i32))); }
    Ok(enabled == 0)
}
fn read_flight() -> Outcome<bool> { radio_manager().and_then(|m| flight_state(&m)).map_err(|e| e.to_string()) }
static FLIGHT: Cache<bool> = Cache::new();
pub fn airplane() -> Page {
    begin(&FLIGHT, read_flight);
    let mut p = Page::default();
    if let Some(on) = *FLIGHT.value.lock().unwrap() {
        p.groups.push(g0(vec![value_s("Modo Avião", if on { "Ligado" } else { "Desligado" })]));
        if !FLIGHT.busy.load(Ordering::SeqCst) {
            p.groups.push(g0(vec![button("Modo Avião", if on { "Desativar" } else { "Ativar" }, move || {
                if !wc::confirma("Modo Avião", "Alterar o modo avião pode interromper as conexões sem fio.") { return; }
                work(&FLIGHT, read_flight, move || (|| -> Result<()> {
                    let m = radio_manager()?;
                    if flight_state(&m)? != on { return Err(Error::new(HRESULT(0x800700AAu32 as i32), "Refresh the radio state and try again.")); }
                    unsafe { (Interface::vtable(&m).set)(m.as_raw(), on as i32).ok()?; }
                    wait_for(|| flight_state(&m).map(|state| state != on), Duration::from_secs(15))
                })().map_err(|e| e.to_string()));
            }, "")]));
        }
    }
    footer(&mut p, &FLIGHT, read_flight);
    p
}
fn wait_for(mut check: impl FnMut() -> Result<bool>, timeout: Duration) -> Result<()> {
    let start = Instant::now();
    loop {
        if check()? { return Ok(()); }
        if start.elapsed() >= timeout { return Err(Error::from_hresult(HRESULT(0x800705B4u32 as i32))); }
        std::thread::sleep(Duration::from_millis(250));
    }
}

struct Array(*mut SAFEARRAY);
impl Drop for Array { fn drop(&mut self) { unsafe { let _ = SafeArrayDestroy(self.0); } } }
unsafe fn interfaces<T: Interface>(array: *mut SAFEARRAY) -> Result<Vec<T>> {
    if array.is_null() { return Ok(Vec::new()); }
    let array = Array(array);
    let mut values = Vec::new();
    for index in SafeArrayGetLBound(array.0, 1)?..=SafeArrayGetUBound(array.0, 1)? {
        let mut value: Option<IUnknown> = None;
        SafeArrayGetElement(array.0, &index, (&mut value as *mut Option<IUnknown>).cast())?;
        values.push(value.ok_or_else(|| Error::from_hresult(HRESULT(0x80004003u32 as i32)))?.cast()?);
    }
    Ok(values)
}
fn has_modem() -> Result<bool> {
    unsafe {
        let mut size = 65536;
        let mut buffer = vec![0u8; size as usize];
        let flags = GAA_FLAG_INCLUDE_ALL_INTERFACES | GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST | GAA_FLAG_SKIP_DNS_SERVER;
        let mut status = GetAdaptersAddresses(AF_UNSPEC.0 as u32, flags, None, Some(buffer.as_mut_ptr().cast()), &mut size);
        if status == 111 { buffer.resize(size as usize, 0); status = GetAdaptersAddresses(AF_UNSPEC.0 as u32, flags, None, Some(buffer.as_mut_ptr().cast()), &mut size); }
        if status != 0 { return Err(Error::from_hresult(HRESULT::from_win32(status))); }
        let mut next = buffer.as_ptr() as *const IP_ADAPTER_ADDRESSES_LH;
        while !next.is_null() { if [243, 244].contains(&(*next).IfType) { return Ok(true); } next = (*next).Next; }
        Ok(false)
    }
}
fn modem(id: &str) -> Result<IMbnInterface> {
    let manager: IMbnInterfaceManager = unsafe { CoCreateInstance(&MbnInterfaceManager, None, CLSCTX_ALL)? };
    unsafe { manager.GetInterface(pc(&wz(id))) }
}
fn document() -> Result<XmlDocument> {
    unsafe { comum::windows::Win32::System::WinRT::RoActivateInstance(&HSTRING::from("Windows.Data.Xml.Dom.XmlDocument"))?.cast() }
}
fn xml_name(xml: &str) -> Result<String> {
    let document = document()?;
    document.LoadXml(&HSTRING::from(xml))?;
    Ok(document.SelectSingleNode(&HSTRING::from("/*/*[local-name()='Name']"))?.InnerText()?.to_string())
}
fn connection_state(connection: &IMbnConnection) -> Result<(MBN_ACTIVATION_STATE, String)> {
    let mut state = MBN_ACTIVATION_STATE_NONE;
    let mut name = BSTR::new();
    unsafe { connection.GetConnectionState(&mut state, &mut name)?; }
    Ok((state, name.to_string()))
}
fn ready_label(state: MBN_READY_STATE) -> &'static str {
    match state {
        MBN_READY_STATE_INITIALIZED => "Pronto",
        MBN_READY_STATE_SIM_NOT_INSERTED => "SIM não inserido",
        MBN_READY_STATE_BAD_SIM => "SIM inválido",
        MBN_READY_STATE_DEVICE_LOCKED => "SIM bloqueado (PIN)",
        MBN_READY_STATE_DEVICE_BLOCKED => "Modem bloqueado",
        MBN_READY_STATE_NO_ESIM_PROFILE => "Nenhum perfil eSIM",
        MBN_READY_STATE_OFF => "Desligado",
        _ => "Indisponível",
    }
}
#[derive(Clone)]
struct Modem { id: String, name: String, provider: String, ready: MBN_READY_STATE, radio: bool, hardware: bool, state: MBN_ACTIVATION_STATE, profile: String, profiles: Vec<String> }
static CELLULAR: Cache<Vec<Modem>> = Cache::new();
struct Caps(MBN_INTERFACE_CAPS);
impl Drop for Caps { fn drop(&mut self) { unsafe {
    for value in [&mut self.0.customDataClass, &mut self.0.customBandClass, &mut self.0.deviceID, &mut self.0.manufacturer, &mut self.0.model, &mut self.0.firmwareInfo] { std::mem::ManuallyDrop::drop(value); }
} } }
fn read_cellular() -> Outcome<Vec<Modem>> {
    (|| -> Result<Vec<Modem>> { unsafe {
        if !has_modem()? { return Ok(Vec::new()); }
        let manager: IMbnInterfaceManager = CoCreateInstance(&MbnInterfaceManager, None, CLSCTX_ALL)?;
        let profiles: IMbnConnectionProfileManager = CoCreateInstance(&MbnConnectionProfileManager, None, CLSCTX_ALL)?;
        let mut rows = Vec::new();
        for device in interfaces::<IMbnInterface>(manager.GetInterfaces()?)? {
            let id = device.InterfaceID()?.to_string();
            let radio: IMbnRadio = device.cast()?;
            let mut caps = Caps(MBN_INTERFACE_CAPS::default());
            device.GetInterfaceCapability(&mut caps.0)?;
            let ready = device.GetReadyState()?;
            let (state, profile) = if ready == MBN_READY_STATE_INITIALIZED {
                match device.GetConnection() {
                    Ok(connection) => connection_state(&connection)?,
                    Err(e) if e.code() == HRESULT(0x80070490u32 as i32) => (MBN_ACTIVATION_STATE_NONE, String::new()),
                    Err(e) => return Err(e),
                }
            } else { (MBN_ACTIVATION_STATE_NONE, String::new()) };
            let mut names = Vec::new();
            if ready == MBN_READY_STATE_INITIALIZED {
                for profile in interfaces::<IMbnConnectionProfile>(profiles.GetConnectionProfiles(&device)?)? { names.push(xml_name(&profile.GetProfileXmlData()?.to_string())?); }
            }
            rows.push(Modem { id, name: format!("{} {}", &*caps.0.manufacturer, &*caps.0.model).trim().to_string(), provider: device.cast::<IMbnRegistration>().and_then(|r| r.GetProviderName()).map(|s| s.to_string()).unwrap_or_default(), ready, radio: radio.SoftwareRadioState()? == MBN_RADIO_ON, hardware: radio.HardwareRadioState()? == MBN_RADIO_ON, state, profile, profiles: names });
        }
        Ok(rows)
    } })().map_err(|e| e.to_string())
}
fn cellular_action(id: String, action: impl FnOnce(IMbnInterface) -> Result<()> + Send + 'static) {
    work(&CELLULAR, read_cellular, move || modem(&id).and_then(action).map_err(|e| e.to_string()));
}
pub fn cellular() -> Page {
    begin(&CELLULAR, read_cellular);
    let mut p = Page::default();
    if let Some(rows) = CELLULAR.value.lock().unwrap().clone() {
        if rows.is_empty() { p.groups.push(g0(vec![hint("Não foi encontrado um modem celular neste computador.")])); }
        for row in rows {
            let connected = row.state == MBN_ACTIVATION_STATE_ACTIVATED;
            let mut controls = vec![value_s("SIM", ready_label(row.ready)), value_s("Operadora", &row.provider), value_s("Status", if connected { "Conectado" } else { "Não conectado" }), value_s("Perfil", &row.profile)];
            if !row.hardware { controls.push(hint("O rádio celular está bloqueado pelo hardware.")); }
            if !CELLULAR.busy.load(Ordering::SeqCst) && row.hardware {
                let (id, on) = (row.id.clone(), row.radio);
                controls.push(button("Rádio celular", if on { "Desativar" } else { "Ativar" }, move || {
                    if !wc::confirma("Rádio celular", "Alterar o rádio celular pode interromper a conexão.") { return; }
                    cellular_action(id.clone(), move |m| unsafe {
                        let r: IMbnRadio = m.cast()?;
                        r.SetSoftwareRadioState(if on { MBN_RADIO_OFF } else { MBN_RADIO_ON })?;
                        wait_for(|| r.SoftwareRadioState().map(|state| (state == MBN_RADIO_ON) != on), Duration::from_secs(15))
                    });
                }, ""));
                if connected {
                    let id = row.id.clone();
                    controls.push(button("Dados celulares", "Desconectar", move || cellular_action(id.clone(), |m| unsafe {
                        let c = m.GetConnection()?; c.Disconnect()?;
                        wait_for(|| connection_state(&c).map(|(s,_)| s == MBN_ACTIVATION_STATE_DEACTIVATED || s == MBN_ACTIVATION_STATE_NONE), Duration::from_secs(30))
                    }), ""));
                } else if row.radio && row.ready == MBN_READY_STATE_INITIALIZED {
                    if row.profiles.is_empty() { controls.push(hint("Nenhum perfil celular salvo.")); }
                    for name in row.profiles {
                        let id = row.id.clone();
                        controls.push(button(&name.clone(), "Conectar", move || cellular_action(id.clone(), {
                            let name = name.clone();
                            move |m| unsafe { let c = m.GetConnection()?; c.Connect(MBN_CONNECTION_MODE_PROFILE, pc(&wz(&name)))?; wait_for(|| connection_state(&c).map(|(s,p)| s == MBN_ACTIVATION_STATE_ACTIVATED && p == name), Duration::from_secs(30)) }
                        }), ""));
                    }
                }
            }
            p.groups.push(g(controls, &row.name, ""));
        }
    }
    footer(&mut p, &CELLULAR, read_cellular);
    p
}
pub fn prepare_capture(id: &str) {
    match id {
        "airplane" => match read_flight() { Ok(on) => *FLIGHT.value.lock().unwrap() = Some(on), Err(e) => *FLIGHT.error.lock().unwrap() = e },
        "cellular" => match read_cellular() { Ok(rows) => *CELLULAR.value.lock().unwrap() = Some(rows), Err(e) => *CELLULAR.error.lock().unwrap() = e },
        _ => (),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn profile_name() {
        let initialized = unsafe { comum::windows::Win32::System::WinRT::RoInitialize(comum::windows::Win32::System::WinRT::RO_INIT_MULTITHREADED).is_ok() };
        assert_eq!(xml_name(r#"<MBNProfile xmlns="http://www.microsoft.com/networking/WWAN/profile/v1"><Name>ACME &amp; LTE</Name></MBNProfile>"#).unwrap(), "ACME & LTE");
        assert!(xml_name("<bad>").is_err());
        if initialized { unsafe { comum::windows::Win32::System::WinRT::RoUninitialize(); } }
    }
    #[test] fn pending_request_times_out() { assert!(wait_for(|| Ok(false), Duration::ZERO).is_err()); assert!(wait_for(|| Ok(true), Duration::ZERO).is_ok()); }
    #[test] fn interface_array_owns_references() {
        unsafe {
            let initialized = comum::windows::Win32::System::WinRT::RoInitialize(comum::windows::Win32::System::WinRT::RO_INIT_MULTITHREADED).is_ok();
            let document = document().unwrap();
            let unknown: IUnknown = document.cast().unwrap();
            let array = SafeArrayCreateVector(comum::windows::Win32::System::Variant::VT_UNKNOWN, 4, 1);
            assert!(!array.is_null());
            SafeArrayPutElement(array, &4, unknown.as_raw()).unwrap();
            let values = interfaces::<IUnknown>(array).unwrap();
            assert_eq!(values.len(), 1);
            assert!(values[0].cast::<XmlDocument>().is_ok());
            assert!(interfaces::<IUnknown>(std::ptr::null_mut()).unwrap().is_empty());
            drop(values); drop(unknown); drop(document);
            if initialized { comum::windows::Win32::System::WinRT::RoUninitialize(); }
        }
    }
    #[test]
    #[ignore = "reads system radio state and modem list without changing them"]
    fn read_system() {
        let initialized = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).is_ok() };
        println!("Airplane mode: {:?}", read_flight());
        println!("Cellular modems: {}", read_cellular().unwrap().len());
        if initialized { unsafe { CoUninitialize(); } }
    }
}
