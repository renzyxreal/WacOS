use comum::windows::core::*;
use comum::windows::Win32::Devices::DeviceAndDriverInstallation::*;
use comum::windows::Win32::Devices::FunctionDiscovery::PKEY_Device_InstanceId;
use comum::windows::Win32::Foundation::*;
use comum::windows::Win32::Media::Audio::*;
use comum::windows::Win32::Media::KernelStreaming::*;
use comum::windows::Win32::System::Com::*;

fn address_matches(id: &str, address: u64) -> bool {
    let id = id.to_ascii_uppercase();
    let address = format!("{address:012X}");
    if id.starts_with(&format!("BTHENUM\\DEV_{address}\\")) { return true; }
    if !id.starts_with("BTHENUM\\{") && !id.starts_with("BTHHFENUM\\") { return false; }
    id.rsplit('\\').next().unwrap_or("").split('&').any(|part| part.split_once('_').is_some_and(|(mac, _)| mac == address))
}
unsafe fn belongs_to(device: &IMMDevice, address: u64) -> Result<bool> {
    let store = device.OpenPropertyStore(STGM_READ)?;
    let value = store.GetValue(&PKEY_Device_InstanceId)?;
    let id = comum::windows::Win32::System::Com::StructuredStorage::PropVariantToStringAlloc(&value)?;
    let mut node = 0;
    let status = CM_Locate_DevNodeW(&mut node, PCWSTR(id.0), CM_LOCATE_DEVNODE_NORMAL);
    CoTaskMemFree(Some(id.0 as _));
    if status != CR_SUCCESS { return Ok(false); }
    // Match the hardware address, not a potentially duplicated display name.
    for _ in 0..16 {
        let mut id = [0u16; 512];
        if CM_Get_Device_IDW(node, &mut id, 0) != CR_SUCCESS { break; }
        if address_matches(&comum::from_w(&id), address) { return Ok(true); }
        let mut parent = 0;
        if CM_Get_Parent(&mut parent, node, 0) != CR_SUCCESS { break; }
        node = parent;
    }
    Ok(false)
}
pub fn find(address: u64) -> Result<(IMMDevice, IMMDevice)> {
    unsafe {
        let enumerator: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let devices = enumerator.EnumAudioEndpoints(eRender, DEVICE_STATE(DEVICE_STATE_ACTIVE.0 | DEVICE_STATE_UNPLUGGED.0))?;
        for i in 0..devices.GetCount()? {
            let endpoint = devices.Item(i)?;
            let Ok(topology) = endpoint.Activate::<IDeviceTopology>(CLSCTX_ALL, None) else { continue; };
            for j in 0..topology.GetConnectorCount()? {
                let candidate = (|| -> Result<IMMDevice> {
                    let connector = topology.GetConnector(j)?;
                    let other: IPart = connector.GetConnectedTo()?.cast()?;
                    let id = other.GetTopologyObject()?.GetDeviceId()?;
                    let adapter = enumerator.GetDevice(PCWSTR(id.0));
                    CoTaskMemFree(Some(id.0 as _));
                    let adapter = adapter?;
                    if !belongs_to(&adapter, address)? { return Err(Error::from_hresult(E_NOTIMPL)); }
                    Ok(adapter)
                })();
                if let Ok(adapter) = candidate { return Ok((endpoint, adapter)); }
            }
        }
        Err(Error::from_hresult(E_NOTIMPL))
    }
}

pub fn set_connected(address: u64, connected: bool) -> Result<IMMDevice> {
    let (endpoint, adapter) = find(address)?;
    unsafe {
        if (endpoint.GetState()? == DEVICE_STATE_ACTIVE) != connected {
            let control: IKsControl = adapter.Activate(CLSCTX_ALL, None)?;
            let property = KSIDENTIFIER { Anonymous: KSIDENTIFIER_0 { Anonymous: KSIDENTIFIER_0_0 {
                Set: KSPROPSETID_BtAudio, Id: if connected { KSPROPERTY_ONESHOT_RECONNECT.0 } else { KSPROPERTY_ONESHOT_DISCONNECT.0 } as u32, Flags: KSPROPERTY_TYPE_GET,
            } } };
            let mut returned = 0;
            control.KsProperty(&property, std::mem::size_of_val(&property) as u32, std::ptr::null_mut(), 0, &mut returned)?;
        }
    }
    Ok(endpoint)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn matches_exact_address_in_bluetooth_parent() {
        assert!(address_matches(r"BTHENUM\DEV_AABBCCDDEEFF\8&1&0", 0xaabbccddeeff));
        assert!(address_matches(r"bthenum\dev_aabbccddeeff\8&1&0", 0xaabbccddeeff));
        assert!(!address_matches(r"BTHENUM\DEV_AABBCCDDEEFF0\8&1&0", 0xaabbccddeeff));
        assert!(address_matches(r"BTHENUM\{0000110b-0000-1000-8000-00805f9b34fb}\8&123&0&AABBCCDDEEFF_C00000000", 0xaabbccddeeff));
        assert!(!address_matches(r"BTHENUM\{0000110b-0000-1000-8000-00805f9b34fb}\8&123&0&AABBCCDDEEFF0_C00000000", 0xaabbccddeeff));
        assert!(!address_matches(r"USB\DEV_AABBCCDDEEFF\8&1&0", 0xaabbccddeeff));
        assert!(!address_matches(r"BTHENUM\DEV_112233445566\8&1&0", 0xaabbccddeeff));
    }
}
