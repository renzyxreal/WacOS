#[path = "catalog.rs"]
mod catalog;
#[path = "tasks.rs"]
mod tasks;
use crate::volume::Health;
use crate::volume::{Guard, Volume};
use comum::{pc, wz};
use windows::{
    core::{w, BSTR, VARIANT},
    Win32::System::{Com::*, Wmi::*},
};

struct Apartment;
impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { CoUninitialize() }
    }
}
struct Storage {
    disks: IWbemServices,
    system: IWbemServices,
    _apartment: Apartment,
}
type Object = IWbemClassObject;
fn read(o: &Object, k: &str) -> Option<VARIANT> {
    let mut v = VARIANT::default();
    unsafe { o.Get(pc(&wz(k)), 0, &mut v, None, None).ok()? };
    (!v.is_empty()).then_some(v)
}
fn string(o: &Object, k: &str) -> Option<String> {
    Some(BSTR::try_from(&read(o, k)?).ok()?.to_string())
}
fn number(o: &Object, k: &str) -> Option<u64> {
    u64::try_from(&read(o, k)?).ok()
}
fn flag(o: &Object, k: &str) -> Option<bool> {
    bool::try_from(&read(o, k)?).ok()
}
fn query(s: &IWbemServices, q: &str) -> Option<Vec<Object>> {
    unsafe {
        let e =
            s.ExecQuery(&BSTR::from("WQL"), &BSTR::from(q), WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY, None).ok()?;
        let mut rows = Vec::new();
        loop {
            let mut item = [None];
            let mut n = 0;
            let hr = e.Next(6000, &mut item, &mut n);
            if hr.0 == 1 && n == 0 {
                return Some(rows);
            }
            if hr.0 != 0 || n != 1 {
                return None;
            }
            rows.push(item[0].take()?);
        }
    }
}
fn single(mut rows: Vec<Object>) -> Option<Object> {
    if rows.len() == 1 {
        rows.pop()
    } else {
        None
    }
}
fn by_guid(service: &IWbemServices, q: &str, key: &str, v: &Volume) -> Option<Object> {
    single(query(service, q)?.into_iter().filter(|o| string(o, key).is_some_and(|s| s.eq_ignore_ascii_case(&v.guid))).collect())
}
// A falha lógica em um sistema de arquivos removível não equivale a uma falha física do disco.
// Só tratamos este estado quando o disco está saudável e o próprio volume confirma a inconsistência.
fn logical_status(v: &Volume, health: u64, code: Option<u32>, dirty: bool) -> Option<Guard> {
    const FULL_REPAIR_NEEDED: u32 = 53263;
    match health {
        0 => Some(Guard::Data),
        1 if code == Some(FULL_REPAIR_NEEDED)
            && dirty
            && v.removable
            && v.bus == windows::Win32::Storage::FileSystem::BusTypeUsb
            && v.ready() =>
        {
            Some(Guard::Repair)
        }
        _ => None,
    }
}
fn single_status(o: &Object) -> Option<u32> {
    use windows::Win32::System::Variant::*;
    let arr = read(o, "OperationalStatus")?;
    unsafe {
        if VariantGetElementCount(&arr) != 1 {
            return None;
        }
        VariantGetInt32Elem(&arr, 0).ok().map(|n| n as u32).or_else(|| VariantGetUInt16Elem(&arr, 0).ok().map(u32::from))
    }
}
impl Storage {
    fn open() -> Option<Self> {
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok().ok()?;
            let _apartment = Apartment;
            let locator: IWbemLocator = CoCreateInstance(&WbemLocator, None, CLSCTX_INPROC_SERVER).ok()?;
            let connect = |path: &str| -> Option<IWbemServices> {
                let empty = BSTR::new();
                let svc = locator.ConnectServer(&BSTR::from(path), &empty, &empty, &empty, 0, &empty, None).ok()?;
                CoSetProxyBlanket(&svc, 10, 0, None, RPC_C_AUTHN_LEVEL_CALL, RPC_C_IMP_LEVEL_IMPERSONATE, None, EOAC_NONE).ok()?;
                Some(svc)
            };
            Some(Self { disks: connect(r"ROOT\Microsoft\Windows\Storage")?, system: connect(r"ROOT\CIMV2")?, _apartment })
        }
    }
    fn health(&self, v: &Volume, items: &[Object]) -> Health {
        let mut matches = items.iter().filter(|o| string(o, "Path").is_some_and(|p| p.eq_ignore_ascii_case(&v.guid)));
        let Some(o) = matches.next() else { return Health::Unknown };
        if matches.next().is_some() {
            return Health::Unknown;
        }
        match number(o, "HealthStatus") {
            Some(0) => Health::Healthy,
            Some(1) if self.volume_guard(v, o) == Some(Guard::Repair) => Health::Repair,
            Some(1) => Health::Warning,
            Some(2) => Health::Failed,
            _ => Health::Unknown,
        }
    }
    fn guard(&self, v: &Volume) -> Option<Guard> {
        let disk = v.disk?;
        let d=single(query(&self.disks,&format!("SELECT * FROM MSFT_Disk WHERE Number={disk} AND IsBoot=FALSE AND IsSystem=FALSE AND IsOffline=FALSE AND IsReadOnly=FALSE AND HealthStatus=0"))?)?;
        if number(&d, "BusType")? != v.bus.0 as u64 || flag(&d, "IsClustered") == Some(true) {
            return None;
        }
        let p = &v.partition;
        let part=single(query(&self.disks,&format!("SELECT * FROM MSFT_Partition WHERE DiskNumber={disk} AND PartitionNumber={} AND IsBoot=FALSE AND IsSystem=FALSE AND IsActive=FALSE AND IsOffline=FALSE",p.number))?)?;
        if number(&part, "Size")? != p.length || number(&part, "Offset")? != p.start as u64 {
            return None;
        }
        for key in ["IsReadOnly", "IsHidden", "IsShadowCopy", "NoDefaultDriveLetter"] {
            if flag(&part, key) == Some(true) {
                return None;
            }
        }
        match v.health {
            Health::Healthy => Some(Guard::Data),
            Health::Repair if v.removable && v.bus == windows::Win32::Storage::FileSystem::BusTypeUsb && v.ready() => {
                Some(Guard::Repair)
            }
            _ => None,
        }
    }
    fn volume_guard(&self, v: &Volume, o: &Object) -> Option<Guard> {
        let health = number(o, "HealthStatus")?;
        if health == 0 {
            return Some(Guard::Data);
        }
        let legacy = by_guid(&self.system, "SELECT DeviceID,DirtyBitSet FROM Win32_Volume", "DeviceID", v)?;
        logical_status(v, health, single_status(o), flag(&legacy, "DirtyBitSet")?)
    }
    fn target(&self, v: &Volume) -> Option<BSTR> {
        let legacy =
            by_guid(&self.system, "SELECT DeviceID,PageFilePresent,BootVolume,SystemVolume FROM Win32_Volume", "DeviceID", v)?;
        for key in ["PageFilePresent", "BootVolume", "SystemVolume"] {
            match flag(&legacy, key) {
                Some(true) => return None,
                Some(false) => (),
                None if v.unrecognized && v.removable => (),
                None => return None,
            }
        }
        let o = by_guid(&self.disks, "SELECT * FROM MSFT_Volume", "Path", v)?;
        if !string(&o, "UniqueId")?.eq_ignore_ascii_case(&v.guid)
            || number(&o, "DriveType")? != if v.removable { 2 } else { 3 }
            || self.volume_guard(v, &o)? != v.guard
        {
            return None;
        }
        let path = string(&o, "__RELPATH")?;
        path.to_ascii_lowercase().starts_with("msft_volume.objectid=").then(|| BSTR::from(path.as_str()))
    }
    fn arguments(&self, fs: &str, name: &str) -> Option<Object> {
        unsafe {
            let mut class = None;
            self.disks.GetObject(&BSTR::from("MSFT_Volume"), WBEM_FLAG_RETURN_WBEM_COMPLETE, None, Some(&mut class), None).ok()?;
            let mut input = None;
            class?.GetMethod(w!("Format"), 0, &mut input, std::ptr::null_mut()).ok()?;
            let input = input?.SpawnInstance(0).ok()?;
            input.Put(w!("FileSystem"), 0, &VARIANT::from(fs), 0).ok()?;
            input.Put(w!("FileSystemLabel"), 0, &VARIANT::from(name), 0).ok()?;
            input.Put(w!("Full"), 0, &VARIANT::from(false), 0).ok()?;
            input.Put(w!("Force"), 0, &VARIANT::from(false), 0).ok()?;
            Some(input)
        }
    }
}
pub fn classify(volumes: &mut Vec<Volume>, system_disk: Option<u32>) {
    if volumes.is_empty() {
        return;
    }
    let Some(s) = Storage::open() else { return };
    // Uma consulta para todos os volumes. O destino é validado de novo antes de escrever.
    let Some(items) = query(&s.disks, "SELECT * FROM MSFT_Volume") else { return };
    for v in volumes.iter_mut() {
        v.health = s.health(v, &items);
    }
    let Some(files) = query(&s.system, "SELECT Name FROM Win32_PageFileUsage") else { return };
    let mut paging = Vec::new();
    for file in &files {
        let Some(name) = string(file, "Name") else { return };
        let b = name.as_bytes();
        if b.len() < 3 || !b[0].is_ascii_alphabetic() || b[1] != b':' {
            return;
        }
        paging.push(b[0].to_ascii_uppercase());
    }
    for v in volumes.iter_mut().filter(|v| v.candidate()) {
        v.guard = if paging.contains(&v.letter) { Guard::Paging } else { s.guard(v).unwrap_or_default() };
        if v.managed() {
            if let Some(o) = items.iter().find(|o| string(o, "Path").is_some_and(|p| p.eq_ignore_ascii_case(&v.guid))) {
                v.supported = catalog::supported(&s, o);
            }
        }
    }
    catalog::load(&s, volumes, system_disk);
}

#[cfg(test)]
pub fn verify_inputs(v: &Volume) -> bool {
    let Some(s) = Storage::open() else { return false };
    if v.blank() {
        return tasks::verify(&s, v);
    }
    for fs in crate::erase::formats(v) {
        let Some(input) = s.arguments(fs.id(), "TEST") else { return false };
        if string(&input, "FileSystem").as_deref() != Some(fs.id())
            || string(&input, "FileSystemLabel").as_deref() != Some("TEST")
            || flag(&input, "Force") != Some(false)
            || flag(&input, "Full") != Some(false)
        {
            return false;
        }
    }
    s.guard(v) == Some(v.guard) && s.target(v).is_some() && v.still_mounted() && tasks::verify(&s, v)
}

#[cfg(not(test))]
pub fn execute(approved: crate::erase::Approved) -> crate::erase::Outcome {
    use crate::erase::Outcome::*;
    let (plan, cancelled) = approved.into_parts();
    if !crate::erase::is_admin() || !plan.valid() {
        return Failed;
    }
    let Ok(items) = crate::volume::scan() else { return Changed };
    let Some(v) = items.iter().find(|x| {
        if plan.op.upkeep(&plan.volume) {
            plan.op.upkeep(x) && crate::volume::same_identity(&plan.volume, x)
        } else {
            crate::volume::same_target(&plan.volume, x)
        }
    }) else {
        return Changed;
    };
    let Some(s) = Storage::open() else { return Failed };
    if plan.op.error(v, &plan.name).is_some() {
        return Protected;
    }
    if plan.op != crate::ops::Op::Format {
        return tasks::perform(&s, v, &items, &plan, &cancelled);
    }
    if !crate::erase::formats(v).any(|fs| fs == plan.fs) {
        return Unsupported;
    }
    let Some(input) = s.arguments(plan.fs.id(), &plan.name) else { return Failed };
    if s.guard(v) != Some(v.guard) {
        return Changed;
    }
    let Some(path) = s.target(v) else { return Changed };
    if !v.still_mounted() || cancelled.load(std::sync::atomic::Ordering::SeqCst) {
        return Changed;
    }
    let mut out = None;
    // Um único volume já existente, sem reparticionar ou forçar a desmontagem.
    let result = unsafe {
        s.disks.ExecMethod(&path, &BSTR::from("Format"), WBEM_FLAG_RETURN_WBEM_COMPLETE, None, &input, Some(&mut out), None)
    };
    if result.is_err() {
        return Failed;
    }
    match out.and_then(|o| number(&o, "ReturnValue")) {
        Some(0) => {
            for _ in 0..6 {
                let Ok(info) = crate::volume::scan() else { break };
                if info.iter().any(|d| {
                    d.disk == v.disk
                        && d.letter == v.letter
                        && d.partition.number == v.partition.number
                        && d.partition.start == v.partition.start
                        && d.partition.length == v.partition.length
                        && d.fs.eq_ignore_ascii_case(plan.fs.id())
                        && d.label.eq_ignore_ascii_case(&plan.name)
                }) {
                    return Done;
                }
                std::thread::sleep(std::time::Duration::from_millis(300));
            }
            Unverified
        }
        Some(40001 | 42010 | 43006) => Protected,
        Some(43001 | 43002 | 43003 | 43004 | 43005) => Unsupported,
        _ => Failed,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_confirmed_logical_repair_on_removable_usb_is_eligible() {
        let mut v = crate::volume::tests::usb();
        assert_eq!(logical_status(&v, 1, Some(53263), true), Some(Guard::Repair));
        for (h, code, dirty) in [(1, None, true), (1, Some(2), true), (1, Some(53263), false), (2, Some(53263), true)] {
            assert!(logical_status(&v, h, code, dirty).is_none());
        }
        v.removable = false;
        assert!(logical_status(&v, 1, Some(53263), true).is_none());
    }
}
