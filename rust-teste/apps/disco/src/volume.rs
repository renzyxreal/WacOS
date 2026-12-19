//! Inventário somente para leitura. A letra de unidade não identifica o suporte.
use comum::{from_w, pc, wz};
use std::mem::{offset_of, size_of, size_of_val};
use windows::Win32::{
    Foundation::{CloseHandle, ERROR_UNRECOGNIZED_VOLUME, ERROR_WRITE_PROTECT, HANDLE},
    Storage::FileSystem::*,
    System::{
        Diagnostics::Debug::{SetThreadErrorMode, SEM_FAILCRITICALERRORS},
        Ioctl::*,
        SystemInformation::GetWindowsDirectoryW,
        SystemServices::FILE_READ_ONLY_VOLUME,
        WindowsProgramming::{DRIVE_FIXED, DRIVE_REMOVABLE},
        IO::DeviceIoControl,
    },
};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Partition {
    pub scheme: &'static str,
    pub number: u32,
    pub start: i64,
    pub length: u64,
    data: bool,
    writable: Option<bool>,
    device_id: Option<windows::core::GUID>,
    media_generation: Option<u32>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Volume {
    pub letter: u8,
    pub label: String,
    pub fs: String,
    pub capacity: u64,
    pub free: u64,
    pub system: bool,
    pub removable: bool,
    pub read_only: bool,
    pub disk: Option<u32>,
    pub model: String,
    pub partition: Partition,
    pub unrecognized: bool,
    pub bus: STORAGE_BUS_TYPE,
    pub guid: String,
    pub guard: Guard,
    pub layout: crate::ops::Layout,
    pub supported: Option<Vec<crate::erase::Format>>,
    pub free_letters: u32,
    pub health: Health,
    serial: u32,
    system_disk: Option<u32>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Health {
    #[default]
    Unknown,
    Healthy,
    Repair,
    Warning,
    Failed,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Guard {
    #[default]
    Unknown,
    System,
    Paging,
    Data,
    Repair,
}

impl Volume {
    pub fn empty_space(
        id: u32,
        system_disk: Option<u32>,
        layout: crate::ops::Layout,
        bus: STORAGE_BUS_TYPE,
        model: String,
    ) -> Self {
        Self {
            disk: Some(id),
            system_disk,
            guard: Guard::Data,
            health: Health::Healthy,
            capacity: layout.bytes,
            guid: layout.key.clone(),
            partition: Partition { scheme: if layout.gpt { "GPT" } else { "MBR" }, ..Default::default() },
            layout,
            bus,
            model,
            ..Default::default()
        }
    }
    pub fn blank(&self) -> bool {
        self.letter == 0
            && self.disk.is_some()
            && self.layout.valid()
            && self.layout.can_create()
            && self.guard == Guard::Data
            && self.disk != self.system_disk
            && self.system_disk.is_some()
    }
    pub fn code(&self) -> String {
        if self.blank() {
            format!("disk{}", self.disk.unwrap_or_default())
        } else {
            (self.letter as char).to_string()
        }
    }
    pub fn root(&self) -> String {
        if self.blank() {
            self.code()
        } else {
            format!("{}:\\", self.letter as char)
        }
    }

    pub fn external(&self) -> bool {
        self.removable || [BusTypeUsb, BusType1394, BusTypeSd, BusTypeMmc].contains(&self.bus)
    }

    pub fn ready(&self) -> bool {
        self.capacity > 0 && !self.fs.is_empty() && !self.unrecognized && !self.fs.eq_ignore_ascii_case("RAW")
    }

    pub fn internal_ntfs(&self) -> bool {
        !self.removable
            && [BusTypeAta, BusTypeSata, BusTypeNvme, BusTypeSas].contains(&self.bus)
            && !self.read_only
            && self.disk.is_some()
            && self.layout.valid()
            && self.letter.is_ascii_uppercase()
            && (self.system || self.guard != Guard::System)
            && matches!(self.guard, Guard::Data | Guard::System | Guard::Paging)
            && self.health == Health::Healthy
            && self.ready()
            && self.fs.eq_ignore_ascii_case("NTFS")
            && self.partition.data
            && self.partition.writable == Some(true)
            && !self.guid.is_empty()
            && self.layout.slots.iter().any(|s| {
                s.letter == Some(self.letter)
                    && s.start == self.partition.start as u64
                    && s.len == self.partition.length
                    && s.number == self.partition.number
            })
    }
    pub fn managed(&self) -> bool {
        matches!(self.guard, Guard::Data | Guard::Repair) && self.candidate()
    }
    pub fn can_erase(&self) -> bool {
        self.managed() && self.layout.writable && self.layout.valid() && crate::erase::formats(self).next().is_some()
    }

    pub fn candidate(&self) -> bool {
        let local = self.bus == BusTypeUsb
            || self.bus == BusTypeSd
            || self.bus == BusTypeMmc
            || (!self.removable && [BusTypeAta, BusTypeSata, BusTypeNvme, BusTypeSas, BusTypeScsi].contains(&self.bus));
        self.letter.is_ascii_uppercase()
            && local
            && self.partition.number > 0
            && self.partition.length > 0
            && self.capacity <= self.partition.length
            && self.partition.start >= 0
            && matches!(self.partition.scheme, "GPT" | "MBR")
            && (self.ready() || (self.unrecognized && self.capacity > 0 && self.capacity == self.partition.length))
            && self.partition.data
            && self.partition.writable == Some(true)
            && !self.system
            && !self.read_only
            && !self.guid.is_empty()
            && matches!((self.disk,self.system_disk), (Some(a),Some(b)) if a != b)
    }

    fn same_media(&self, other: &Self) -> bool {
        self.letter == other.letter
            && !self.guid.is_empty()
            && self.guid == other.guid
            && self.serial == other.serial
            && self.bus == other.bus
            && self.removable == other.removable
            && self.disk == other.disk
            && self.partition == other.partition
            && self.unrecognized == other.unrecognized
    }

    pub fn usage(&self) -> f32 {
        if self.capacity == 0 {
            return 0.0;
        }
        self.capacity.saturating_sub(self.free) as f32 / self.capacity as f32
    }
}

// Só para o destaque após uma formatação verificada. O serial do sistema de arquivos
// pode mudar. Uma autorização de escrita continua a exigir same_target.
pub fn formatted_partition(volumes: &[Volume], previous: &Volume) -> Option<usize> {
    let disk = previous.disk?;
    let p = &previous.partition;
    if !previous.layout.valid() || p.number == 0 || p.length == 0 {
        return None;
    }
    let mut matches = volumes.iter().enumerate().filter(|(_, v)| {
        v.disk == Some(disk)
            && v.layout.key == previous.layout.key
            && v.layout.bytes == previous.layout.bytes
            && v.bus == previous.bus
            && v.removable == previous.removable
            && v.partition.scheme == p.scheme
            && v.partition.number == p.number
            && v.partition.start == p.start
            && v.partition.length == p.length
            && v.ready()
            && !v.system
    });
    let (index, _) = matches.next()?;
    matches.next().is_none().then_some(index)
}

pub fn selection(volumes: &[Volume], previous: Option<&Volume>) -> Option<usize> {
    previous
        .and_then(|v| volumes.iter().position(|x| v.same_media(x)))
        .or_else(|| {
            previous.and_then(|v| {
                volumes.iter().position(|x| {
                    (v.blank() || x.blank()) && v.disk == x.disk && !v.layout.key.is_empty() && v.layout.key == x.layout.key
                })
            })
        })
        .or_else(|| volumes.iter().position(|v| v.system))
        .or_else(|| (!volumes.is_empty()).then_some(0))
}

// Os IOCTLs abaixo apenas consultam o volume. Não abrir o disco para leitura de setores ou escrita.
fn partition(h: HANDLE, disk: Option<u32>) -> Partition {
    let mut p = Partition::default();
    let mut n = 0;
    let mut info = PARTITION_INFORMATION_EX::default();
    unsafe {
        if DeviceIoControl(
            h,
            IOCTL_DISK_GET_PARTITION_INFO_EX,
            None,
            0,
            Some((&mut info as *mut PARTITION_INFORMATION_EX).cast()),
            size_of_val(&info) as u32,
            Some(&mut n),
            None,
        )
        .is_err()
            || (n as usize) < size_of_val(&info)
            || info.PartitionLength <= 0
            || info.StartingOffset < 0
        {
            return p;
        }
        p.start = info.StartingOffset;
        p.length = info.PartitionLength as u64;
        p.number = info.PartitionNumber;
        let ordinary = if info.PartitionStyle == PARTITION_STYLE_MBR {
            p.scheme = "MBR";
            let m = info.Anonymous.Mbr;
            !m.BootIndicator.as_bool() && matches!(m.PartitionType, 0x01 | 0x04 | 0x06 | 0x07 | 0x0b | 0x0c | 0x0e)
        } else if info.PartitionStyle == PARTITION_STYLE_GPT {
            p.scheme = "GPT";
            let g = info.Anonymous.Gpt;
            let reserved = GPT_ATTRIBUTE_PLATFORM_REQUIRED.0
                | GPT_BASIC_DATA_ATTRIBUTE_READ_ONLY.0
                | GPT_BASIC_DATA_ATTRIBUTE_HIDDEN.0
                | GPT_BASIC_DATA_ATTRIBUTE_SHADOW_COPY.0
                | GPT_ATTRIBUTE_LEGACY_BIOS_BOOTABLE
                | GPT_BASIC_DATA_ATTRIBUTE_OFFLINE;
            g.PartitionType == PARTITION_BASIC_DATA_GUID && g.Attributes.0 & reserved == 0
        } else {
            false
        };
        let mut ext = VOLUME_DISK_EXTENTS::default();
        p.data = ordinary
            && !info.IsServicePartition.as_bool()
            && DeviceIoControl(
                h,
                IOCTL_VOLUME_GET_VOLUME_DISK_EXTENTS,
                None,
                0,
                Some((&mut ext as *mut VOLUME_DISK_EXTENTS).cast()),
                size_of_val(&ext) as u32,
                Some(&mut n),
                None,
            )
            .is_ok()
            && n as usize >= size_of_val(&ext)
            && ext.NumberOfDiskExtents == 1
            && Some(ext.Extents[0].DiskNumber) == disk
            && ext.Extents[0].StartingOffset == p.start
            && ext.Extents[0].ExtentLength == info.PartitionLength;
        p.writable = match DeviceIoControl(h, IOCTL_DISK_IS_WRITABLE, None, 0, None, 0, Some(&mut n), None) {
            Ok(()) => Some(true),
            Err(e) if e.code() == ERROR_WRITE_PROTECT.to_hresult() => Some(false),
            Err(_) => None,
        };
        let mut id = STORAGE_DEVICE_NUMBER_EX::default();
        if DeviceIoControl(
            h,
            IOCTL_STORAGE_GET_DEVICE_NUMBER_EX,
            None,
            0,
            Some((&mut id as *mut STORAGE_DEVICE_NUMBER_EX).cast()),
            size_of_val(&id) as u32,
            Some(&mut n),
            None,
        )
        .is_ok()
            && n as usize >= size_of_val(&id)
            && id.DeviceGuid != windows::core::GUID::zeroed()
            && Some(id.DeviceNumber) == disk
        {
            p.device_id = Some(id.DeviceGuid);
        }
        let mut generation = 0u32;
        if DeviceIoControl(
            h,
            IOCTL_STORAGE_CHECK_VERIFY2,
            None,
            0,
            Some((&mut generation as *mut u32).cast()),
            size_of_val(&generation) as u32,
            Some(&mut n),
            None,
        )
        .is_ok()
            && n == 4
        {
            p.media_generation = Some(generation);
        }
    }
    p
}

fn model_name(data: &[u8]) -> String {
    let field = |offset: usize| -> Option<&str> {
        let start = u32::from_le_bytes(data.get(offset..offset + 4)?.try_into().ok()?) as usize;
        if start < offset_of!(STORAGE_DEVICE_DESCRIPTOR, RawDeviceProperties) {
            return None;
        }
        let rest = data.get(start..)?;
        let text = std::str::from_utf8(rest.get(..rest.iter().position(|v| *v == 0)?)?).ok()?.trim();
        (!text.is_empty() && text.is_ascii() && !text.chars().any(char::is_control)).then_some(text)
    };
    [field(offset_of!(STORAGE_DEVICE_DESCRIPTOR, VendorIdOffset)), field(offset_of!(STORAGE_DEVICE_DESCRIPTOR, ProductIdOffset))]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" ")
}

fn hardware(letter: u8) -> (Option<u32>, STORAGE_BUS_TYPE, String, Partition) {
    let path = wz(&format!(r"\\.\{}:", letter as char));
    unsafe {
        let Ok(h) =
            CreateFileW(pc(&path), 0, FILE_SHARE_READ | FILE_SHARE_WRITE, None, OPEN_EXISTING, FILE_FLAGS_AND_ATTRIBUTES(0), None)
        else {
            return (None, BusTypeUnknown, String::new(), Partition::default());
        };
        let mut num = STORAGE_DEVICE_NUMBER::default();
        let mut len = 0;
        let disk = (DeviceIoControl(
            h,
            IOCTL_STORAGE_GET_DEVICE_NUMBER,
            None,
            0,
            Some((&mut num as *mut STORAGE_DEVICE_NUMBER).cast()),
            size_of_val(&num) as u32,
            Some(&mut len),
            None,
        )
        .is_ok()
            && len as usize >= size_of_val(&num)
            && num.DeviceType == FILE_DEVICE_DISK.0
            && num.DeviceNumber != u32::MAX)
            .then_some(num.DeviceNumber);

        let query =
            STORAGE_PROPERTY_QUERY { PropertyId: StorageDeviceProperty, QueryType: PropertyStandardQuery, ..Default::default() };
        let mut buf = [0u8; 1024];
        let offset = offset_of!(STORAGE_DEVICE_DESCRIPTOR, BusType);
        let ok = DeviceIoControl(
            h,
            IOCTL_STORAGE_QUERY_PROPERTY,
            Some((&query as *const STORAGE_PROPERTY_QUERY).cast()),
            size_of_val(&query) as u32,
            Some(buf.as_mut_ptr().cast()),
            buf.len() as u32,
            Some(&mut len),
            None,
        )
        .is_ok();
        let p = partition(h, disk);
        let _ = CloseHandle(h);
        let bus = if ok && len as usize >= offset + size_of::<STORAGE_BUS_TYPE>() {
            STORAGE_BUS_TYPE(i32::from_le_bytes(buf[offset..offset + 4].try_into().unwrap()))
        } else {
            BusTypeUnknown
        };
        let model = if ok { model_name(&buf[..(len as usize).min(buf.len())]) } else { String::new() };
        (disk, bus, model, p)
    }
}

fn system_letter() -> Option<u8> {
    let mut path = [0u16; 260];
    let n = unsafe { GetWindowsDirectoryW(Some(&mut path)) } as usize;
    let c = u8::try_from(path[0]).ok()?.to_ascii_uppercase();
    (n >= 3 && n < path.len() && path[1] == b':' as u16 && c.is_ascii_uppercase()).then_some(c)
}

pub(crate) fn volume_guid(letter: u8) -> String {
    let path = wz(&format!("{}:\\", letter as char));
    let mut guid = [0u16; 64];
    if unsafe { GetVolumeNameForVolumeMountPointW(pc(&path), &mut guid) }.is_ok() {
        from_w(&guid)
    } else {
        String::new()
    }
}

fn read_volume(letter: u8, system: Option<u8>, system_disk: Option<u32>) -> Option<Volume> {
    let mut v = Volume { letter, system: Some(letter) == system, system_disk, ..Default::default() };
    let path = wz(&v.root());
    unsafe {
        match GetDriveTypeW(pc(&path)) {
            DRIVE_REMOVABLE => v.removable = true,
            DRIVE_FIXED => (),
            _ => return None,
        }
        v.guid = volume_guid(letter);
        (v.disk, v.bus, v.model, v.partition) = hardware(letter);
        let mut label = [0u16; 261];
        let mut fs = [0u16; 64];
        let mut flags = 0;
        let info = GetVolumeInformationW(pc(&path), Some(&mut label), Some(&mut v.serial), None, Some(&mut flags), Some(&mut fs));
        if info.is_ok() {
            v.fs = from_w(&fs);
            v.label = from_w(&label)
                .chars()
                .filter(|c| !c.is_control() && !matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'))
                .collect();
            v.read_only = flags & FILE_READ_ONLY_VOLUME != 0;
            let (mut capacity, mut free) = (0, 0);
            if GetDiskFreeSpaceExW(pc(&path), None, Some(&mut capacity), Some(&mut free)).is_ok() {
                v.capacity = capacity;
                v.free = free.min(capacity);
            }
        }
        // Só RAW explícito ou ERROR_UNRECOGNIZED_VOLUME. Acesso negado, leitor vazio,
        // falha de E/S ou um erro de espaço livre não habilitam a formatação.
        v.unrecognized = match info {
            Ok(()) => v.fs.eq_ignore_ascii_case("RAW"),
            Err(e) => e.code() == ERROR_UNRECOGNIZED_VOLUME.to_hresult(),
        };
        if v.unrecognized {
            v.capacity = v.partition.length;
            v.free = 0;
        }
        v.read_only |= v.partition.writable == Some(false);
    }
    Some(v)
}

pub fn scan() -> Result<Vec<Volume>, ()> {
    // Esta função é executada em uma thread dedicada. Evita avisos de leitores sem cartão.
    unsafe {
        let _ = SetThreadErrorMode(SEM_FAILCRITICALERRORS, None);
    }
    let mask = unsafe { GetLogicalDrives() };
    if mask == 0 {
        return Err(());
    }
    let sys = system_letter();
    let disk = sys.and_then(|c| hardware(c).0);
    let mut volumes: Vec<_> = (b'A'..=b'Z')
        .filter(|letter| mask & (1 << (letter - b'A')) != 0)
        .filter_map(|letter| read_volume(letter, sys, disk))
        .collect();
    for v in &mut volumes {
        v.free_letters = !mask;
        if v.system || v.disk.is_some() && v.disk == v.system_disk {
            v.guard = Guard::System;
        }
    }
    crate::storage::classify(&mut volumes, disk);
    volumes.sort_by_key(|v| (v.external(), v.disk, v.letter));
    Ok(volumes)
}

// A letra pode mudar de dono enquanto o usuário lê a confirmação.
pub fn same_target(selected: &Volume, now: &Volume) -> bool {
    (selected.managed() || selected.blank()) && (now.managed() || now.blank()) && same_identity(selected, now)
}
pub fn same_identity(selected: &Volume, now: &Volume) -> bool {
    selected.layout == now.layout
        && selected.guard == now.guard
        && selected.same_media(now)
        && selected.capacity == now.capacity
        && selected.fs == now.fs
        && selected.model == now.model
        && selected.label == now.label
}

impl Volume {
    pub fn still_mounted(&self) -> bool {
        if self.blank() {
            return true;
        }
        if !(self.managed() || self.internal_ntfs()) || volume_guid(self.letter) != self.guid {
            return false;
        }
        let (disk, bus, model, partition) = hardware(self.letter);
        disk == self.disk && bus == self.bus && model == self.model && partition == self.partition
    }
    // A segunda janela apenas apresenta uma revisão. Nenhuma autorização é serializada.
    pub fn identity(&self) -> String {
        format!(
            "{:?}",
            (
                &self.guid,
                self.disk,
                self.serial,
                &self.partition,
                self.capacity,
                &self.fs,
                &self.model,
                &self.label,
                self.bus.0,
                self.removable,
                self.unrecognized,
                (self.guard, &self.layout)
            )
        )
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    pub(crate) fn usb() -> Volume {
        Volume {
            letter: b'F',
            label: "BACKUP".into(),
            fs: "exFAT".into(),
            capacity: 64_000_000_000,
            free: 16_000_000_000,
            removable: true,
            bus: BusTypeUsb,
            disk: Some(2),
            system_disk: Some(0),
            partition: Partition {
                scheme: "MBR",
                number: 1,
                length: 64_000_000_000,
                data: true,
                writable: Some(true),
                ..Default::default()
            },
            guid: "id-usb".into(),
            guard: Guard::Data,
            layout: crate::ops::Layout { key: "ONE".into(), bytes: 64_100_000_000, writable: true, ..Default::default() },
            serial: 12,
            ..Default::default()
        }
    }

    #[test]
    fn ordinary_data_volumes_only() {
        let v = usb();
        assert!(same_target(&v, &v));
        for bus in [BusTypeNvme, BusTypeAta, BusTypeSata, BusTypeUsb, BusTypeScsi] {
            let fixed = Volume { bus, removable: false, ..usb() };
            assert!(fixed.can_erase());
            assert!(!same_target(&fixed, &v));
            assert!(!Volume { guard: Guard::Paging, ..fixed.clone() }.can_erase());
            assert!(!Volume { system_disk: fixed.disk, ..fixed }.can_erase());
        }
        for change in [
            Volume { guard: Guard::Unknown, ..usb() },
            Volume { guard: Guard::Paging, ..usb() },
            Volume { guard: Guard::System, ..usb() },
            Volume { bus: BusTypeVirtual, removable: false, ..usb() },
            Volume { bus: BusTypeUnknown, ..usb() },
            Volume { system: true, ..usb() },
            Volume { disk: Some(0), ..usb() },
            Volume { disk: None, ..usb() },
            Volume { system_disk: None, ..usb() },
            Volume { read_only: true, ..usb() },
            Volume { capacity: 0, ..usb() },
            Volume { fs: "RAW".into(), ..usb() },
            Volume { guid: String::new(), ..usb() },
            Volume { letter: b'0', ..usb() },
        ] {
            assert!(!change.can_erase());
            assert!(!same_target(&v, &change));
        }
    }

    fn raw_usb() -> Volume {
        Volume { fs: String::new(), serial: 0, unrecognized: true, free: 0, ..usb() }
    }

    #[test]
    fn unrecognized_usb_is_erasable_but_not_browsable() {
        let d = raw_usb();
        assert!(!d.ready());
        assert!(same_target(&d, &d));
        assert!(Volume { fs: "RAW".into(), ..d.clone() }.can_erase());
        assert!(!Volume { unrecognized: false, ..d.clone() }.can_erase());
        assert!(!Volume { capacity: 0, ..d.clone() }.can_erase());
        assert!(!Volume { capacity: 10, ..d.clone() }.can_erase());
        assert!(!same_target(&d, &usb()));
    }

    #[test]
    fn protected_and_uncertain_media_are_blocked() {
        for d in [raw_usb(), usb()] {
            for p in [
                Partition { writable: None, ..d.partition.clone() },
                Partition { writable: Some(false), ..d.partition.clone() },
                Partition { data: false, ..d.partition.clone() },
                Partition::default(),
            ] {
                assert!(!Volume { partition: p, ..d.clone() }.can_erase());
            }
            assert!(Volume { removable: false, ..d.clone() }.can_erase());
            assert!(!Volume { system_disk: Some(2), ..d.clone() }.can_erase());
            assert!(!Volume { read_only: true, ..d.clone() }.can_erase());
            assert!(!Volume { guid: String::new(), ..d.clone() }.can_erase());
            assert!(!Volume { bus: BusTypeNvme, ..d }.can_erase());
        }
    }

    #[test]
    fn new_media_on_same_letter_cancels_the_request() {
        let d = raw_usb();
        for p in [
            Partition { number: 2, ..d.partition.clone() },
            Partition { start: 4096, ..d.partition.clone() },
            Partition { device_id: Some(windows::core::GUID::from_u128(1)), ..d.partition.clone() },
            Partition { media_generation: Some(2), ..d.partition.clone() },
        ] {
            assert!(!same_target(&d, &Volume { partition: p, ..d.clone() }));
        }
    }

    #[test]
    fn recheck_after_confirmation() {
        let v = usb();
        for other in [
            Volume { letter: b'H', ..usb() },
            Volume { serial: 77, ..usb() },
            Volume { guid: "another".into(), ..usb() },
            Volume { disk: Some(4), ..usb() },
            Volume { capacity: 63_000_000_000, ..usb() },
            Volume { fs: "NTFS".into(), ..usb() },
            Volume { label: "RENAMED".into(), ..usb() },
        ] {
            assert!(other.can_erase());
            assert!(!same_target(&v, &other));
        }
        assert!(same_target(&v, &Volume { free: 1, ..usb() }));
    }

    #[test]
    fn formatted_second_partition_keeps_selection() {
        let sys = Volume { system: true, letter: b'C', ..Default::default() };
        let mut first = usb();
        first.partition.start = 1 << 20;
        first.partition.length = 16 << 30;
        first.capacity = first.partition.length;
        let mut before = raw_usb();
        before.letter = b'G';
        before.partition.number = 2;
        before.partition.start = first.partition.start + first.partition.length as i64;
        before.partition.length = 43615 << 20;
        before.capacity = before.partition.length;
        before.guid = "old-volume".into();
        let mut after = before.clone();
        after.serial = 987;
        after.guid = "new-volume".into();
        after.fs = "exFAT".into();
        after.label = "TEST_EXFAT".into();
        after.capacity -= 4 << 20;
        after.unrecognized = false;
        assert!(!same_target(&before, &after));
        let mut app = crate::App { volumes: vec![before], current: Some(0), ..Default::default() };
        app.finish_operation(crate::Outcome::Done);
        app.replace_volumes(vec![first, sys.clone(), after.clone()]);
        assert_eq!(app.current, Some(2));
        assert_eq!(app.selected().unwrap().label, "TEST_EXFAT");
        app.replace_volumes(vec![sys.clone(), after.clone()]);
        assert_eq!(app.current, Some(1));
        app.replace_volumes(vec![sys, Volume { serial: 123, ..after }]);
        assert_eq!(app.current, Some(0));
    }

    #[test]
    fn formatted_selection_rejects_replacement_and_ambiguous_devices() {
        let v = usb();
        let mut next = v.clone();
        next.serial += 1;
        assert_eq!(formatted_partition(&[next.clone()], &v), Some(0));
        assert!(!same_target(&v, &next));
        let mut alias = next.clone();
        alias.letter = b'Z';
        assert_eq!(formatted_partition(&[next.clone(), alias], &v), None);
        for change in [
            Volume { disk: Some(3), ..next.clone() },
            Volume { layout: crate::ops::Layout { key: "OTHER".into(), ..v.layout.clone() }, ..next.clone() },
            Volume { partition: Partition { number: 2, ..v.partition.clone() }, ..next.clone() },
            Volume { partition: Partition { start: 1048576, ..v.partition.clone() }, ..next.clone() },
            Volume { partition: Partition { length: 12345, ..v.partition.clone() }, ..next.clone() },
            Volume { system: true, ..next.clone() },
        ] {
            assert_eq!(formatted_partition(&[change], &v), None);
        }
        let mut missing = v;
        missing.layout.key.clear();
        assert_eq!(formatted_partition(std::slice::from_ref(&missing), &missing), None);
    }

    #[test]
    fn cancelled_or_unverified_format_does_not_relax_selection() {
        use crate::Outcome;
        for outcome in [Outcome::Cancelled, Outcome::Changed, Outcome::Failed, Outcome::Unverified, Outcome::Completed] {
            let mut app = crate::App { volumes: vec![usb()], current: Some(0), ..Default::default() };
            app.finish_operation(outcome);
            app.replace_volumes(vec![Volume { serial: 99, ..usb() }, Volume { system: true, ..Default::default() }]);
            assert_eq!(app.current, Some(1));
        }
    }

    #[test]
    fn read_only_formatted_selection() {
        let volumes = scan().unwrap();
        for (i, current) in volumes.iter().enumerate().filter(|(_, v)| v.ready() && v.can_erase()) {
            let mut previous = current.clone();
            previous.serial = previous.serial.wrapping_add(1);
            previous.label.clear();
            previous.fs.clear();
            previous.unrecognized = true;
            previous.capacity = previous.partition.length;
            let mut app = crate::App { volumes: vec![previous], current: Some(0), ..Default::default() };
            app.finish_operation(crate::Outcome::Done);
            app.replace_volumes(volumes.clone());
            assert_eq!(app.current, Some(i));
            eprintln!("{}: selected partition {} after simulated format", current.code(), current.partition.number);
        }
    }

    #[test]
    fn preserve_identity_or_select_system() {
        let sys = Volume { system: true, letter: b'C', ..Default::default() };
        assert_eq!(selection(&[], Some(&usb())), None);
        assert_eq!(selection(&[sys.clone(), usb()], Some(&usb())), Some(1));
        assert_eq!(selection(&[Volume { guid: "new".into(), ..usb() }, sys], Some(&usb())), Some(1));
    }

    #[test]
    fn space_bounds() {
        assert_eq!(usb().usage(), 0.75);
        assert_eq!(Volume::default().usage(), 0.);
        assert_eq!(Volume { free: u64::MAX, ..usb() }.usage(), 0.);
        assert_eq!(Volume { free: 0, ..usb() }.usage(), 1.);
    }

    #[test]
    fn read_only_target_recheck() {
        let initial = scan().unwrap();
        let current = scan().unwrap();
        for selected in initial.iter().filter(|v| v.blank()) {
            let checked = current.iter().find(|x| x.disk == selected.disk && x.blank()).expect("unallocated device missing");
            assert!(same_target(selected, checked));
            let mut form = crate::erase::Form::task(selected, crate::ops::Op::Create).unwrap();
            form.edit.replace("32", 64);
            let plan = form.draft().unwrap();
            let recovered = crate::erase::Plan::from_review_arg(&plan.review_arg(), &current).unwrap();
            assert!(!crate::erase::Form::review(recovered).matches());
            assert!(crate::storage::verify_inputs(checked));
            eprintln!("{}: unallocated space and creation inputs verified without execution", selected.code());
        }
        for selected in initial.iter().filter(|v| v.can_erase()) {
            let checked = current.iter().find(|v| v.letter == selected.letter).expect("volume disconnected during rescan");
            assert!(same_target(selected, checked));
            assert!(crate::storage::verify_inputs(checked), "Windows Storage method or target unavailable");
            assert_eq!(volume_guid(selected.letter), selected.guid);
            let p = crate::erase::Form::new(selected, "USB".to_owned()).unwrap().plan;
            let encoded = p.review_arg();
            assert!(crate::erase::Plan::from_review_arg(&encoded, &current).is_some());
            eprintln!("{}: target and Windows Storage parameters confirmed by read-only rescan", selected.letter as char);
        }
    }

    #[test]
    fn read_only_inventory() {
        let v = scan().unwrap();
        assert!(v.iter().any(|d| d.system && !d.can_erase() && d.ready()));
        for d in &v {
            eprintln!(
                "{} disk={:?} bus={} scheme={} bytes={} data={} write={:?} unknown_fs={} system={} removable={} ready={} guard={:?} erase={}",
                d.letter as char,
                d.disk,
                d.bus.0,
                d.partition.scheme,
                d.capacity,
                d.partition.data,
                d.partition.writable,
                d.unrecognized,
                d.system,
                d.removable,
                d.ready(),d.guard,
                d.can_erase()
            );
            eprintln!(
                "{} media={:?} trim={} analyze={} scan={}",
                d.code(),
                d.layout.media,
                crate::ops::Op::Trim.allowed(d),
                crate::ops::Op::Analyze.allowed(d),
                crate::ops::Op::Scan.allowed(d)
            );
            eprintln!(
                "{}: fs={:?}, slots={}, free MiB={}, writable={}",
                d.code(),
                d.supported,
                d.layout.slots.len(),
                d.layout.room(),
                d.layout.writable
            );
            assert!(d.free <= d.capacity);
        }
    }
}
