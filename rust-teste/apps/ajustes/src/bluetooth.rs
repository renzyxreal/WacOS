use std::{rc::Rc, sync::{Mutex, mpsc, atomic::{AtomicBool, Ordering}}};
use comum::{*, windows::{core::*, Foundation::TypedEventHandler, Devices::{Bluetooth::BluetoothDevice, Enumeration::*}, Win32::{Devices::Bluetooth::*, Foundation::*, System::SystemInformation::GetTickCount64}}};
use crate::{modelo::*, paginas::*, network_panels::{Cache, Outcome, begin, work, footer}};
#[derive(Clone)]
struct BtDevice { id:Option<String>, address:u64, name:String, connected:bool, paired:bool, audio:bool, battery:i32 }
static CACHE:Cache<Vec<BtDevice>>=Cache::new();
static SCAN:AtomicBool=AtomicBool::new(false);
struct Prompt { name:String, pin:String, input:bool, reply:mpsc::SyncSender<Option<String>> }
static PROMPT:Mutex<Option<Prompt>>=Mutex::new(None);
fn read()->Outcome<Vec<BtDevice>> {
    let mut devices=Vec::new();
    let scan=SCAN.swap(false,Ordering::SeqCst);
    unsafe {
        let params=BLUETOOTH_DEVICE_SEARCH_PARAMS { dwSize:std::mem::size_of::<BLUETOOTH_DEVICE_SEARCH_PARAMS>() as u32, fReturnAuthenticated:TRUE, fReturnRemembered:TRUE, fReturnConnected:TRUE, fReturnUnknown:BOOL::from(scan), fIssueInquiry:BOOL::from(scan), cTimeoutMultiplier:4, ..Default::default() };
        let mut info=BLUETOOTH_DEVICE_INFO { dwSize:std::mem::size_of::<BLUETOOTH_DEVICE_INFO>() as u32, ..Default::default() };
        if let Ok(handle)=BluetoothFindFirstDevice(&params,&mut info) {
            loop {
                let address=info.Address.Anonymous.ullLong;
                if address!=0 {devices.push(BtDevice {id:None,address,name:from_w(&info.szName),connected:info.fConnected.as_bool(),paired:info.fRemembered.as_bool()||info.fAuthenticated.as_bool(),audio:(info.ulClassofDevice>>8)&31==4,battery:-1});}
                if BluetoothFindNextDevice(handle,&mut info).is_err(){break;}
            }
            let _=BluetoothFindDeviceClose(handle);
        }
    }
    read_windows_bt_batteries(&mut devices);
    add_bluetooth_devices(&mut devices);
    if scan {let _=add_nearby_le(&mut devices);}
    devices.sort_by(|a,b|b.connected.cmp(&a.connected).then(b.paired.cmp(&a.paired)).then(a.name.cmp(&b.name)));
    Ok(devices)
}
fn pair(address:u64,id:Option<String>,name:String)->Result<()> {
    let info=if let Some(id)=id {
        let device=comum::windows::Devices::Bluetooth::BluetoothLEDevice::FromIdAsync(&HSTRING::from(id))?.get()?;
        let info=device.DeviceInformation()?;let _=device.Close();info
    }else{let device=BluetoothDevice::FromBluetoothAddressAsync(address)?.get()?;let info=device.DeviceInformation()?;let _=device.Close();info};
    let pairing=info.Pairing()?;
    if pairing.IsPaired()? {return Ok(());}
    let custom=pairing.Custom()?;
    let token=custom.PairingRequested(&TypedEventHandler::new(move |_:&Option<DeviceInformationCustomPairing>,args:&Option<DevicePairingRequestedEventArgs>| {
        let Some(args)=args else{return Ok(());};
        let kind=args.PairingKind()?;
        if kind==DevicePairingKinds::ConfirmOnly{return args.Accept();}
        let pin=args.Pin()?.to_string();
        let deferral=args.GetDeferral()?;
        let (reply,receive)=mpsc::sync_channel(1);
        *PROMPT.lock().unwrap()=Some(Prompt{name:name.clone(),pin,input:kind==DevicePairingKinds::ProvidePin,reply});
        crate::na_interface(Box::new(||{crate::scroll_top();crate::rebuild();}));
        let args=args.clone();
        std::thread::spawn(move || {
            use comum::windows::Win32::System::WinRT::*;
            let init=unsafe{RoInitialize(RO_INIT_MULTITHREADED).is_ok()};
            if let Ok(Some(pin))=receive.recv_timeout(std::time::Duration::from_secs(45)) {
                if kind==DevicePairingKinds::ProvidePin {let _=args.AcceptWithPin(&HSTRING::from(pin));}else{let _=args.Accept();}
            }
            let _=deferral.Complete();
            PROMPT.lock().unwrap().take(); crate::rebuild();
            drop(args);drop(deferral);
            if init {unsafe{RoUninitialize()};}
        });
        Ok(())
    }))?;
    let result=(||->Result<()> {
        let result=custom.PairAsync(DevicePairingKinds::ConfirmOnly|DevicePairingKinds::ConfirmPinMatch|DevicePairingKinds::DisplayPin|DevicePairingKinds::ProvidePin)?.get()?;
        match result.Status()? {DevicePairingResultStatus::Paired|DevicePairingResultStatus::AlreadyPaired=>Ok(()),status=>Err(Error::new(HRESULT(0x80004005u32 as i32),&format!("Bluetooth: {status:?}")))}
    })();
    let _=custom.RemovePairingRequested(token);result
}
fn act(device:BtDevice) {
    work(&CACHE,read,move || (||->Result<()> {
        if !device.paired {pair(device.address,device.id,device.name)?;}
        else if device.audio {crate::bluetooth_audio::set_connected(device.address,!device.connected)?;}
        Ok(())
    })().map_err(|e|e.to_string()));
}
fn answer(pin:Option<String>) {if let Some(prompt)=PROMPT.lock().unwrap().take(){let _=prompt.reply.send(pin);}crate::rebuild();}
pub fn page()->Page {
    begin(&CACHE,read);
    let mut p=Page::default();
    let devices=CACHE.value.lock().unwrap().clone().unwrap_or_default();
    let connected=devices.iter().any(|d|d.connected);
    p.groups.push(g0(vec![toggle("Bluetooth",move ||match crate::sistema::radio_state(crate::sistema::RADIO_BT){1=>true,0=>false,_=>connected},|on|crate::sistema::set_radio(crate::sistema::RADIO_BT,on),"Conecte acessórios para ouvir música, digitar e jogar.")]));
    let busy=CACHE.busy.load(Ordering::SeqCst);
    for paired in [true,false] {
        let mut rows=Vec::new();
        for d in devices.iter().filter(|d|d.paired==paired) {
            let status=if d.connected {tr("Conectado")}else{tr("Não Conectado")};
            let status=if d.connected&&d.battery>=0{format!("{status} · {}%",d.battery)}else if d.connected{format!("{status} · {}",tr("Carga indisponível"))}else{status};
            let action=if !paired{"Emparelhar"}else if d.connected{"Desconectar"}else{"Conectar"};
            let device=d.clone();
            let mut row=if paired {button(&d.name,"ⓘ",move || {let device=device.clone();let name=device.name.clone();crate::push(&name,Rc::new(move ||detail(device.clone())));},&status)}else{button(&d.name,action,move ||act(device.clone()),&status)};
            row.enabled=!busy;row.icon=if d.audio{0xE7F6}else{0xE702};row.icon_color=C_BLUE;rows.push(row);
        }
        if rows.is_empty(){rows.push(note(if paired{"Nenhum dispositivo emparelhado."}else{"Coloque o dispositivo no modo de emparelhamento."}));}
        p.groups.push(g(rows,if paired{"Meus Dispositivos"}else{"Dispositivos Próximos"},""));
    }
    let mut scan=button("Novo dispositivo","Adicionar…",|| {SCAN.store(true,Ordering::SeqCst);work(&CACHE,read,||Ok(()));},"");scan.enabled=!busy;p.groups.push(g0(vec![scan]));
    if let Some(prompt)=PROMPT.lock().unwrap().as_ref() {
        let name=prompt.name.clone();let pin=prompt.pin.clone();let input=prompt.input;
        p.groups.insert(1,g0(vec![value_s(&name,&pin),button("Emparelhar",if input{"PIN…"}else{"Confirmar"},move || {
            if input {crate::ask_text("Bluetooth","PIN","OK",false,Rc::new(|pin|answer(Some(pin))),"");}else{answer(Some(String::new()));}
        },""),button("Cancelar","Cancelar",||answer(None),"")]));
    }
    footer(&mut p,&CACHE,read);p
}
pub fn prepare_capture(id:&str){if id=="bluetooth"{match read(){Ok(data)=>*CACHE.value.lock().unwrap()=Some(data),Err(e)=>*CACHE.error.lock().unwrap()=e}}}
fn read_windows_bt_batteries(devices: &mut Vec<BtDevice>) {
    use comum::windows::Win32::Devices::DeviceAndDriverInstallation::*;
    use comum::windows::Win32::Devices::Properties::*;
    let battery_key = DEVPROPKEY { fmtid: GUID::from_values(0x104ea319, 0x6ee2, 0x4701, [0xbd, 0x47, 0x8d, 0xdb, 0xf4, 0x25, 0xbb, 0xe5]), pid: 2 };
    let address_key = DEVPROPKEY { fmtid: GUID::from_values(0x2bd67d8b, 0x8beb, 0x48d5, [0x87, 0xe0, 0x6c, 0xda, 0x34, 0x28, 0x04, 0x0a]), pid: 1 };
    let name_key = DEVPROPKEY { fmtid: GUID::from_values(0xb725f130, 0x47ef, 0x101a, [0xa5, 0xf1, 0x02, 0x60, 0x8c, 0x9e, 0xeb, 0xac]), pid: 10 };
    let flags = CM_GETIDLIST_FILTER_ENUMERATOR | CM_GETIDLIST_FILTER_PRESENT;
    for en in ["BTHENUM", "BTHLE"] {
        let le = en == "BTHLE";
        let enw = HSTRING::from(en);
        unsafe {
            let mut count = 0u32;
            if CM_Get_Device_ID_List_SizeW(&mut count, &enw, flags) != CR_SUCCESS || count <= 1 {
                continue;
            }
            let mut ids = vec![0u16; count as usize];
            if CM_Get_Device_ID_ListW(&enw, &mut ids, flags) != CR_SUCCESS {
                continue;
            }
            for id in ids.split(|&c| c == 0).filter(|s| !s.is_empty()) {
                let idz: Vec<u16> = id.iter().copied().chain(std::iter::once(0)).collect();
                let mut node = 0u32;
                if CM_Locate_DevNodeW(&mut node, PCWSTR(idz.as_ptr()), CM_LOCATE_DEVNODE_NORMAL) != CR_SUCCESS {
                    continue;
                }
                let (mut status, mut problem) = (CM_DEVNODE_STATUS_FLAGS(0), CM_PROB(0));
                if CM_Get_DevNode_Status(&mut status, &mut problem, node, 0) != CR_SUCCESS || (status.0 & DN_STARTED.0) == 0 || (status.0 & DN_DEVICE_DISCONNECTED.0) != 0 {
                    continue;
                }
                let mut ty = DEVPROPTYPE(0);
                let mut level = 0u8;
                let mut size = 1u32;
                if CM_Get_DevNode_PropertyW(node, &battery_key, &mut ty, Some(&mut level as *mut u8), &mut size, 0) != CR_SUCCESS || ty != DEVPROP_TYPE_BYTE || size != 1 || level > 100 {
                    continue;
                }
                let mut text = [0u16; 32];
                size = std::mem::size_of_val(&text) as u32;
                if CM_Get_DevNode_PropertyW(node, &address_key, &mut ty, Some(text.as_mut_ptr() as *mut u8), &mut size, 0) != CR_SUCCESS || ty != DEVPROP_TYPE_STRING {
                    continue;
                }
                let s = from_w(&text);
                if s.len() != 12 {
                    continue;
                }
                let Ok(address) = u64::from_str_radix(&s, 16) else { continue };
                if address == 0 {
                    continue;
                }
                if let Some(found) = devices.iter_mut().find(|d| d.address == address) {
                    if le || found.connected {
                        found.connected = true;
                        found.battery = level as i32;
                    }
                } else if le {
                    let mut name = [0u16; 256];
                    size = std::mem::size_of_val(&name) as u32;
                    if CM_Get_DevNode_PropertyW(node, &name_key, &mut ty, Some(name.as_mut_ptr() as *mut u8), &mut size, 0) == CR_SUCCESS && ty == DEVPROP_TYPE_STRING && name[0] != 0 {
                        devices.push(BtDevice { id:None,address, name: from_w(&name), connected: true, paired: true, audio: false, battery: level as i32 });
                    }
                }
            }
        }
    }
}
fn read_bt_battery(device: &comum::windows::Devices::Bluetooth::BluetoothLEDevice) -> i32 {
    use comum::windows::Devices::Bluetooth::BluetoothCacheMode;
    use comum::windows::Devices::Bluetooth::GenericAttributeProfile::*;
    use comum::windows::Foundation::AsyncStatus;
    let r = || -> Result<i32> {
        let services = device.GetGattServicesForUuidWithCacheModeAsync(GattServiceUuids::Battery()?, BluetoothCacheMode::Cached)?.get()?;
        if services.Status()? != GattCommunicationStatus::Success {
            return Ok(-1);
        }
        for service in services.Services()? {
            let chars = service.GetCharacteristicsForUuidWithCacheModeAsync(GattCharacteristicUuids::BatteryLevel()?, BluetoothCacheMode::Cached)?.get()?;
            if chars.Status()? != GattCommunicationStatus::Success {
                continue;
            }
            for ch in chars.Characteristics()? {
                let read = ch.ReadValueWithCacheModeAsync(BluetoothCacheMode::Uncached)?;
                // até 2 s por leitura (o dispositivo pode estar dormindo)
                let t0 = unsafe { GetTickCount64() };
                while read.Status()? == AsyncStatus::Started && unsafe { GetTickCount64() } - t0 < 2000 {
                    std::thread::sleep(std::time::Duration::from_millis(20));
                }
                if read.Status()? != AsyncStatus::Completed {
                    let _ = read.Cancel();
                    continue;
                }
                let value = read.GetResults()?;
                if value.Status()? != GattCommunicationStatus::Success {
                    continue;
                }
                let buf = value.Value()?;
                if buf.Length()? != 1 {
                    continue;
                }
                let level = comum::windows::Storage::Streams::DataReader::FromBuffer(&buf)?.ReadByte()? as i32;
                if level <= 100 {
                    return Ok(level);
                }
            }
        }
        Ok(-1)
    };
    r().unwrap_or(-1)
}
/// os dispositivos BLE conectados (fones, controles...), com a bateria do Windows ou lida pelo GATT
fn add_bluetooth_devices(devices: &mut Vec<BtDevice>) {
    use comum::windows::Devices::Bluetooth::*;
    use comum::windows::Devices::Enumeration::*;
    use comum::windows::Win32::System::WinRT::{RoInitialize, RoUninitialize, RO_INIT_MULTITHREADED};
    unsafe {
        if RoInitialize(RO_INIT_MULTITHREADED).is_err() {
            return;
        }
    }
    let battery_key = HSTRING::from("System.Devices.BatteryLife");
    let mut r = || -> Result<()> {
        let selector = BluetoothLEDevice::GetDeviceSelectorFromConnectionStatus(BluetoothConnectionStatus::Connected)?;
        let props = comum::windows::Foundation::Collections::IIterable::<HSTRING>::try_from(vec![battery_key.clone()])?;
        let all = DeviceInformation::FindAllAsyncWithKindAqsFilterAndAdditionalProperties(&selector, &props, DeviceInformationKind::AssociationEndpoint)?.get()?;
        for info in all {
            let mut um = || -> Result<()> {
                let device = BluetoothLEDevice::FromIdAsync(&info.Id()?)?.get()?;
                if device.ConnectionStatus()? != BluetoothConnectionStatus::Connected {
                    return Ok(());
                }
                let address = device.BluetoothAddress()?;
                let i = match devices.iter().position(|d| d.address == address) {
                    Some(i) => i,
                    None => {
                        let name = info.Name()?.to_string();
                        if name.is_empty() {
                            return Ok(());
                        }
                        devices.push(BtDevice { id:None,address, name, connected: true, paired: true, audio: false, battery: -1 });
                        devices.len() - 1
                    }
                };
                devices[i].connected = true;
                if devices[i].battery < 0 {
                    let mut level = 255i32;
                    if let Ok(v) = info.Properties().and_then(|p| p.Lookup(&battery_key)) {
                        if let Ok(pv) = v.cast::<comum::windows::Foundation::IPropertyValue>() {
                            if let Ok(b) = pv.GetUInt8() {
                                level = b as i32;
                            }
                        }
                    }
                    devices[i].battery = if level <= 100 { level } else { read_bt_battery(&device) };
                }
                Ok(())
            };
            let _ = um(); // o dispositivo pode desconectar enquanto a lista está sendo lida
        }
        Ok(())
    };
    let _ = r(); // sem a enumeração BLE: fica a lista do Win32
    unsafe { RoUninitialize() };
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reads_hardware_without_inquiry_or_connection_changes() {
        use comum::windows::Win32::System::WinRT::*;
        let init=unsafe{RoInitialize(RO_INIT_MULTITHREADED).is_ok()};
        let devices=read().unwrap();
        for d in &devices {eprintln!("{}: connected={}, battery={}",d.name,d.connected,d.battery);assert!(d.address!=0);assert!((-1..=100).contains(&d.battery));}
        if init {unsafe{RoUninitialize()};}
    }
}

fn add_nearby_le(devices:&mut Vec<BtDevice>)->Result<()> {
    use comum::windows::Devices::Bluetooth::BluetoothLEDevice;
    let selector=BluetoothLEDevice::GetDeviceSelectorFromPairingState(false)?;
    for info in DeviceInformation::FindAllAsyncAqsFilter(&selector)?.get()? {
        let name=info.Name()?.to_string();
        if name.is_empty(){continue;}
        let Ok(device)=BluetoothLEDevice::FromIdAsync(&info.Id()?).and_then(|op|op.get()) else{continue;};
        let address=device.BluetoothAddress();let _=device.Close();let Ok(address)=address else{continue;};
        if address!=0&&!devices.iter().any(|d|d.address==address){devices.push(BtDevice{id:Some(info.Id()?.to_string()),address,name,connected:false,paired:false,audio:false,battery:-1});}
    }
    Ok(())
}

fn detail(device:BtDevice)->Page {
    let device=CACHE.value.lock().unwrap().as_ref().and_then(|v|v.iter().find(|d|d.address==device.address)).cloned().unwrap_or(device);
    let mut p=Page::default();
    p.groups.push(g0(vec![value_s("Nome",&device.name),value_s("Status",if device.connected{"Conectado"}else{"Não Conectado"}),value_s("Bateria",&if device.connected&&device.battery>=0{format!("{}%",device.battery)}else{tr("Carga indisponível")})]));
    let busy=CACHE.busy.load(Ordering::SeqCst);
    if device.audio {let d=device.clone();let mut row=button("Bluetooth",if device.connected{"Desconectar"}else{"Conectar"},move ||act(d.clone()),"");row.enabled=!busy;p.groups.push(g0(vec![row]));}
    let mut forget=button("Esquecer","Esquecer",move || {
        let address=device.address;
        if crate::w_comum::confirma(&tr("Esquecer"),&device.name){work(&CACHE,read,move ||unsafe{WIN32_ERROR(BluetoothRemoveDevice(&BLUETOOTH_ADDRESS{Anonymous:BLUETOOTH_ADDRESS_0{ullLong:address}})).ok().map_err(|e|e.to_string())});}
    },"");forget.enabled=!busy;p.groups.push(g0(vec![forget]));footer(&mut p,&CACHE,read);p
}
