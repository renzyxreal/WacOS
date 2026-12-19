//! Somente a janela elevada com confirmação explícita pode chegar à execução.
use super::*;
#[cfg(not(test))]
use crate::erase::{Outcome, Outcome::*, Plan};
use crate::ops::{self, Op};
#[cfg(not(test))]
use std::sync::atomic::{AtomicBool, Ordering};

fn args(s: &Storage, class: &str, method: &str, fields: &[(&str, VARIANT)]) -> Option<Object> {
    unsafe {
        let mut cls = None;
        s.disks.GetObject(&BSTR::from(class), WBEM_FLAG_RETURN_WBEM_COMPLETE, None, Some(&mut cls), None).ok()?;
        let mut input = None;
        cls?.GetMethod(pc(&wz(method)), 0, &mut input, std::ptr::null_mut()).ok()?;
        let o = input?.SpawnInstance(0).ok()?;
        for (k, v) in fields {
            o.Put(pc(&wz(k)), 0, v, 0).ok()?
        }
        Some(o)
    }
}
fn checked_disk(s: &Storage, v: &Volume, items: &[Volume]) -> Option<(Object, Vec<Object>)> {
    let disk = v.disk?;
    let d = single(query(&s.disks, &format!("SELECT * FROM MSFT_Disk WHERE Number={disk}"))?)?;
    let parts = query(&s.disks, &format!("SELECT * FROM MSFT_Partition WHERE DiskNumber={disk}"))?;
    let system = items.iter().find(|x| x.system)?.disk;
    let (n, mut layout) = catalog::describe(&d, &parts, items, system)?;
    layout.media = v.layout.media;
    if n != disk || layout != v.layout || !layout.writable || !layout.valid() || number(&d, "BusType")? != v.bus.0 as u64 {
        return None;
    }
    Some((d, parts))
}
fn partition_path(parts: &[Object], v: &Volume) -> Option<BSTR> {
    let p = &v.partition;
    let o = parts.iter().find(|o| number(o, "PartitionNumber") == Some(p.number as u64))?;
    if number(o, "Size")? != p.length || number(o, "Offset")? != p.start as u64 {
        return None;
    }
    catalog::path(o, "MSFT_Partition")
}
fn parameters(s: &Storage, op: Op, name: &str) -> Option<(&'static str, Object)> {
    let (class, method, fields) = match op {
        Op::Defrag | Op::Trim => {
            ("MSFT_Volume", "Optimize", vec![(if op == Op::Trim { "ReTrim" } else { "Defrag" }, VARIANT::from(true))])
        }
        Op::Rename => ("MSFT_Volume", "SetFileSystemLabel", vec![("FileSystemLabel", VARIANT::from(name))]),
        Op::Repair | Op::Scan => {
            ("MSFT_Volume", "Repair", vec![(if op == Op::Repair { "OfflineScanAndFix" } else { "Scan" }, VARIANT::from(true))])
        }
        Op::Create | Op::Resize => {
            let size = VARIANT::from(ops::size(name)?.to_string().as_str());
            if op == Op::Resize {
                ("MSFT_Partition", "Resize", vec![("Size", size)])
            } else {
                ("MSFT_Disk", "CreatePartition", vec![("Size", size), ("AssignDriveLetter", VARIANT::from(true))])
            }
        }
        _ => return None,
    };
    Some((method, args(s, class, method, &fields)?))
}
#[cfg(test)]
pub(super) fn verify(s: &Storage, v: &Volume) -> bool {
    let Ok(items) = crate::volume::scan() else { return false };
    let Some((d, parts)) = checked_disk(s, v, &items) else { return false };
    if catalog::path(&d, "MSFT_Disk").is_none() || (!v.blank() && partition_path(&parts, v).is_none()) {
        return false;
    }
    for op in [Op::Rename, Op::Repair, Op::Scan, Op::Create, Op::Resize, Op::Defrag, Op::Trim] {
        let Some((_, input)) = parameters(s, op, "1024") else { return false };
        let ok = match op {
            Op::Create | Op::Resize => {
                number(&input, "Size") == Some(1024 * ops::MIB)
                    && (op == Op::Resize || flag(&input, "AssignDriveLetter") == Some(true))
            }
            Op::Defrag => flag(&input, "Defrag") == Some(true) && flag(&input, "ReTrim") != Some(true),
            Op::Trim => flag(&input, "ReTrim") == Some(true) && flag(&input, "Defrag") != Some(true),
            Op::Rename => string(&input, "FileSystemLabel").as_deref() == Some("1024"),
            Op::Scan => flag(&input, "Scan") == Some(true) && flag(&input, "OfflineScanAndFix") != Some(true),
            Op::Repair => flag(&input, "OfflineScanAndFix") == Some(true),
            _ => false,
        };
        if !ok {
            return false;
        }
    }
    true
}

#[cfg(not(test))]
fn invoke(
    s: &Storage,
    path: &BSTR,
    method: &str,
    input: Option<&Object>,
    v: &Volume,
    cancelled: &AtomicBool,
) -> Result<Object, Outcome> {
    let mut out = None;
    if !v.still_mounted() || cancelled.load(Ordering::SeqCst) {
        return Err(Changed);
    }
    unsafe {
        s.disks
            .ExecMethod(path, &BSTR::from(method), WBEM_FLAG_RETURN_WBEM_COMPLETE, None, input, Some(&mut out), None)
            .map_err(|_| Failed)?
    }
    let o = out.ok_or(Failed)?;
    match number(&o, "ReturnValue") {
        Some(0) => Ok(o),
        Some(1 | 43001) => Err(Unsupported),
        Some(4097) => Err(SizeDenied),
        Some(40001 | 42010 | 43006) => Err(Protected),
        _ => Err(Failed),
    }
}
#[cfg(not(test))]
fn eject(s: &Storage, v: &Volume, cancelled: &AtomicBool) -> Outcome {
    use windows::Win32::Devices::DeviceAndDriverInstallation::*;
    let Some(disk) = v.disk else { return Changed };
    let Some(d) = query(&s.system, &format!("SELECT PNPDeviceID FROM Win32_DiskDrive WHERE Index={disk}")).and_then(single) else {
        return Changed;
    };
    let Some(id) = string(&d, "PNPDeviceID").filter(|p| !p.is_empty()) else { return Changed };
    unsafe {
        let mut node = 0;
        if CM_Locate_DevNodeW(&mut node, pc(&wz(&id)), CM_LOCATE_DEVNODE_FLAGS(0)) != CR_SUCCESS {
            return Failed;
        }
        if !v.still_mounted() || cancelled.load(Ordering::SeqCst) {
            return Changed;
        }
        if CM_Request_Device_EjectW(node, None, Some(&mut [0u16; 260]), 0) == CR_SUCCESS {
            Completed
        } else {
            Busy
        }
    }
}
#[cfg(not(test))]
fn letter(v: &Volume, next: u8, cancelled: &AtomicBool) -> Outcome {
    use crate::volume::volume_guid;
    use windows::Win32::Storage::FileSystem::{DeleteVolumeMountPointW, GetLogicalDrives, SetVolumeMountPointW};
    let new = wz(&format!("{}:\\", next as char));
    unsafe {
        let mask = GetLogicalDrives();
        if mask == 0 || mask & (1 << (next - b'A')) != 0 || !v.still_mounted() || cancelled.load(Ordering::SeqCst) {
            return Changed;
        }
        // Criar primeiro. Nunca retirar a letra existente sem validar o novo ponto de montagem.
        if SetVolumeMountPointW(pc(&new), pc(&wz(&v.guid))).is_err() {
            return Failed;
        }
        if volume_guid(next) != v.guid || !v.still_mounted() {
            return Unverified;
        }
        if cancelled.load(Ordering::SeqCst) || DeleteVolumeMountPointW(pc(&wz(&v.root()))).is_err() {
            if volume_guid(next) == v.guid && volume_guid(v.letter) == v.guid && DeleteVolumeMountPointW(pc(&new)).is_ok() {
                return Busy;
            }
            return Unverified;
        }
        if volume_guid(next) == v.guid && volume_guid(v.letter) != v.guid {
            Completed
        } else {
            Unverified
        }
    }
}
#[cfg(not(test))]
fn check_result(result: &Object) -> Outcome {
    Outcome::repair_status(number(result, "Output"))
}
#[cfg(not(test))]
pub(super) fn perform(s: &Storage, v: &Volume, items: &[Volume], plan: &Plan, cancelled: &AtomicBool) -> Outcome {
    let op = plan.op;
    if op.upkeep(v) {
        if op == Op::Analyze {
            let Some(o) = by_guid(&s.system, "SELECT * FROM Win32_Volume", "DeviceID", v) else { return Changed };
            let Some(path) = string(&o, "__RELPATH").filter(|s| s.to_ascii_lowercase().starts_with("win32_volume.deviceid="))
            else {
                return Changed;
            };
            let mut out = None;
            if !v.still_mounted() || cancelled.load(Ordering::SeqCst) {
                return Changed;
            }
            let status = unsafe {
                s.system.ExecMethod(
                    &BSTR::from(path.as_str()),
                    &BSTR::from("DefragAnalysis"),
                    WBEM_FLAG_RETURN_WBEM_COMPLETE,
                    None,
                    None,
                    Some(&mut out),
                    None,
                )
            };
            if status.is_err() {
                return Failed;
            }
            let Some(o) = out.filter(|o| number(o, "ReturnValue") == Some(0)) else { return Failed };
            return match flag(&o, "DefragRecommended") {
                Some(true) => Recommended,
                Some(false) => NotNeeded,
                None => Unverified,
            };
        }
        let Some(o) = by_guid(&s.disks, "SELECT * FROM MSFT_Volume", "Path", v) else { return Changed };
        let Some(path) = catalog::path(&o, "MSFT_Volume") else { return Changed };
        let Some((method, input)) = parameters(s, op, &plan.name) else { return Failed };
        return match invoke(s, &path, method, Some(&input), v, cancelled) {
            Err(e) => e,
            Ok(o) if op == Op::Scan => check_result(&o),
            Ok(_) => Completed,
        };
    }
    let Some((d, parts)) = checked_disk(s, v, items) else { return Changed };
    let volume = if v.blank() {
        None
    } else {
        if s.guard(v) != Some(v.guard) {
            return Changed;
        }
        let Some(target) = s.target(v) else { return Changed };
        Some(target)
    };
    if op == Op::Letter {
        return letter(v, plan.name.as_bytes()[0], cancelled);
    }
    if op == Op::Eject {
        return eject(s, v, cancelled);
    }
    let path = match op {
        Op::Create => catalog::path(&d, "MSFT_Disk"),
        Op::Resize | Op::Delete => partition_path(&parts, v),
        Op::Rename | Op::Repair | Op::Scan => volume,
        _ => return Unsupported,
    };
    let Some(path) = path else { return Changed };
    if op == Op::Resize {
        let limits = match invoke(s, &path, "GetSupportedSize", None, v, cancelled) {
            Ok(o) => o,
            Err(e) => return e,
        };
        let (Some(min), Some(max), Some(size)) = (number(&limits, "SizeMin"), number(&limits, "SizeMax"), ops::size(&plan.name))
        else {
            return SizeDenied;
        };
        if !(min..=max).contains(&size) {
            return SizeDenied;
        }
    }
    let (method, input) = if op == Op::Delete {
        ("DeleteObject", None)
    } else {
        let Some((m, input)) = parameters(s, op, &plan.name) else { return Failed };
        (m, Some(input))
    };
    let result = match invoke(s, &path, method, input.as_ref(), v, cancelled) {
        Ok(o) => o,
        Err(e) => return e,
    };
    if matches!(op, Op::Scan | Op::Repair) {
        return check_result(&result);
    }
    for _ in 0..5 {
        let Ok(volumes) = crate::volume::scan() else { break };
        let same = volumes.iter().filter(|x| x.disk == v.disk && x.layout.key == v.layout.key);
        if same.into_iter().any(|x| match op {
            Op::Delete => {
                x.layout.valid()
                    && x.layout.slots.len() + 1 == v.layout.slots.len()
                    && !x.layout.slots.iter().any(|slot| slot.start == v.partition.start as u64)
            }
            Op::Create => {
                x.layout.slots.len() == v.layout.slots.len() + 1
                    && x.layout.slots.iter().any(|slot| !v.layout.slots.contains(slot) && Some(slot.len) == ops::size(&plan.name))
            }
            Op::Resize => x.guid == v.guid && Some(x.partition.length) == ops::size(&plan.name),
            Op::Rename => x.guid == v.guid && x.label.eq_ignore_ascii_case(&plan.name),
            _ => false,
        }) {
            return Completed;
        }
        std::thread::sleep(std::time::Duration::from_millis(300));
    }
    Unverified
}
