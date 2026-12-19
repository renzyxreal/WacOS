//! Inventário físico. A lista inclui partições ocultas para o cálculo de espaço, sem torná-las editáveis.
use super::*;
use crate::{
    erase::Format,
    ops::{Layout, Slot},
};
use windows::Win32::Storage::FileSystem::*;

pub(super) fn path(o: &Object, class: &str) -> Option<BSTR> {
    let s = string(o, "__RELPATH")?;
    s.to_ascii_lowercase().starts_with(&format!("{}.objectid=", class.to_ascii_lowercase())).then(|| BSTR::from(s.as_str()))
}
pub(super) fn supported(s: &Storage, o: &Object) -> Option<Vec<Format>> {
    use windows::Win32::System::Variant::*;
    let id = path(o, "MSFT_Volume")?;
    let mut result = None;
    unsafe {
        s.disks
            .ExecMethod(
                &id,
                &BSTR::from("GetSupportedFileSystems"),
                WBEM_FLAG_RETURN_WBEM_COMPLETE,
                None,
                None,
                Some(&mut result),
                None,
            )
            .ok()?;
        let out = result?;
        if number(&out, "ReturnValue")? != 0 {
            return None;
        }
        let a = read(&out, "SupportedFileSystems")?;
        let mut choices = Vec::new();
        for n in 0..VariantGetElementCount(&a).min(32) {
            let p = VariantGetStringElem(&a, n).ok()?;
            if p.is_null() {
                return None;
            }
            let name = p.to_string();
            CoTaskMemFree(Some(p.0.cast()));
            if let Some(f) = Format::named(&name.ok()?) {
                if !choices.contains(&f) {
                    choices.push(f)
                }
            }
        }
        Some(choices)
    }
}

pub(super) fn describe(d: &Object, parts: &[Object], volumes: &[Volume], system: Option<u32>) -> Option<(u32, Layout)> {
    let id = u32::try_from(number(d, "Number")?).ok()?;
    let bytes = number(d, "Size")?;
    let style = number(d, "PartitionStyle")?;
    let gpt = style == 2;
    let key = string(d, "UniqueId")
        .filter(|s| !s.trim().is_empty())
        .or_else(|| string(d, "SerialNumber").filter(|s| !s.trim().is_empty()))
        .unwrap_or_default();
    let mut slots = Vec::new();
    let mut writable = system.is_some_and(|x| x != id)
        && matches!(style, 1 | 2)
        && ["IsBoot", "IsSystem", "IsOffline", "IsReadOnly"].iter().all(|k| flag(d, k) == Some(false))
        && flag(d, "IsClustered") != Some(true)
        && number(d, "HealthStatus") == Some(0)
        && !volumes.iter().any(|v| v.disk == Some(id) && (v.system || v.guard == Guard::Paging));
    for part in parts.iter().filter(|p| number(p, "DiskNumber") == Some(id as u64)) {
        let number_id = u32::try_from(number(part, "PartitionNumber")?).ok()?;
        let start = number(part, "Offset")?;
        let len = number(part, "Size")?;
        let letter = volumes
            .iter()
            .find(|v| {
                v.disk == Some(id)
                    && v.partition.number == number_id
                    && v.partition.start as u64 == start
                    && v.partition.length == len
            })
            .map(|v| v.letter);
        if ["IsBoot", "IsSystem", "IsActive"].iter().any(|k| flag(part, k) == Some(true)) {
            writable = false
        }
        slots.push(Slot { number: number_id, start, len, letter });
    }
    slots.sort_by_key(|p| p.start);
    if number(d, "NumberOfPartitions") != Some(slots.len() as u64) {
        writable = false
    }
    let largest = number(d, "LargestFreeExtent").unwrap_or(0);
    Some((id, Layout { media: crate::ops::Media::Unknown, key, bytes, gpt, writable, largest, slots }))
}
fn media(d: &Object, physical: &[Object]) -> crate::ops::Media {
    use crate::ops::Media::*;
    if number(d, "HealthStatus") != Some(0)
        || flag(d, "IsOffline") != Some(false)
        || flag(d, "IsReadOnly") != Some(false)
        || flag(d, "IsClustered") == Some(true)
    {
        return Unknown;
    }
    let Some(key) = string(d, "UniqueId").filter(|s| !s.trim().is_empty()) else { return Unknown };
    let mut matched = physical
        .iter()
        .filter(|x| string(x, "UniqueId").is_some_and(|k| k.eq_ignore_ascii_case(&key)) && number(x, "Size") == number(d, "Size"));
    let Some(pd) = matched.next() else { return Unknown };
    if matched.next().is_some() || number(pd, "HealthStatus") != Some(0) {
        return Unknown;
    }
    match number(pd, "MediaType") {
        Some(3) => Hdd,
        Some(4) => Ssd,
        _ => Unknown,
    }
}
// Alguns leitores USB mantêm uma letra sem volume após a remoção da última partição.
// Só descartar o marcador se o provedor confirmar que o disco não tem partições.
fn ignore_empty_mounts(volumes: &mut Vec<Volume>, id: u32, layout: &Layout) {
    if layout.slots.is_empty() && layout.can_create() {
        volumes.retain(|v| {
            !(v.disk == Some(id)
                && v.bus == BusTypeUsb
                && v.removable
                && v.letter != 0
                && !v.system
                && v.guard == Guard::Unknown
                && v.capacity == 0
                && v.partition.number == 0
                && v.partition.length == 0
                && v.fs.is_empty())
        });
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn usb_letter_without_a_partition_does_not_mask_free_space() {
        let mut v = crate::volume::tests::usb();
        v.fs.clear();
        v.capacity = 0;
        v.free = 0;
        v.guard = Guard::Unknown;
        v.partition = Default::default();
        let mut l = Layout { writable: true, bytes: 62914560000, largest: 62913511424, key: "test".into(), ..Default::default() };
        let mut other = v.clone();
        other.disk = Some(7);
        let mut items = vec![v.clone(), other.clone()];
        ignore_empty_mounts(&mut items, 2, &l);
        assert_eq!(items, vec![other]);
        let mut items = vec![v.clone()];
        l.writable = false;
        ignore_empty_mounts(&mut items, 2, &l);
        assert_eq!(items.len(), 1);
        l.writable = true;
        l.slots.push(Slot { number: 1, start: 1048576, len: 17179869184, letter: Some(b'F') });
        ignore_empty_mounts(&mut items, 2, &l);
        assert_eq!(items.len(), 1);
    }
}
pub(super) fn load(s: &Storage, volumes: &mut Vec<Volume>, system: Option<u32>) {
    let Some(disks) = query(&s.disks, "SELECT * FROM MSFT_Disk") else { return };
    let Some(parts) = query(&s.disks, "SELECT * FROM MSFT_Partition") else { return };
    let phys = query(&s.disks, "SELECT * FROM MSFT_PhysicalDisk").unwrap_or_default();
    for d in disks {
        let Some((id, mut layout)) = describe(&d, &parts, volumes, system) else { continue };
        layout.media = media(&d, &phys);
        ignore_empty_mounts(volumes, id, &layout);
        let mut attached = false;
        for v in volumes.iter_mut().filter(|v| v.disk == Some(id)) {
            v.layout = layout.clone();
            attached = true;
        }
        if attached || !layout.can_create() {
            continue;
        }
        let Some(bus) = number(&d, "BusType").map(|n| STORAGE_BUS_TYPE(n as i32)) else { continue };
        if ![BusTypeUsb, BusTypeNvme, BusTypeAta, BusTypeSata, BusTypeSd].contains(&bus) {
            continue;
        }
        let model = string(&d, "FriendlyName").unwrap_or_default();
        volumes.push(Volume::empty_space(id, system, layout, bus, model));
    }
}
