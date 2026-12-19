//! Operações locais. O plano nunca contém consentimento e sempre se refere ao inventário da revisão.
use crate::{
    erase::Format,
    volume::{Guard, Health, Volume},
};
use windows::Win32::Storage::FileSystem::BusTypeUsb;
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Media {
    #[default]
    Unknown,
    Hdd,
    Ssd,
}
pub const MIB: u64 = 1 << 20;
pub const MIN_MIB: u64 = 32;
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Slot {
    pub number: u32,
    pub start: u64,
    pub len: u64,
    pub letter: Option<u8>,
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Layout {
    pub media: Media,
    pub key: String,
    pub bytes: u64,
    pub largest: u64,
    pub slots: Vec<Slot>,
    pub writable: bool,
    pub gpt: bool,
}
impl Layout {
    pub fn free(&self) -> u64 {
        self.bytes.saturating_sub(self.slots.iter().map(|p| p.len).fold(0, u64::saturating_add))
    }
    pub fn room(&self) -> u64 {
        self.free().min(self.largest) / MIB
    }
    pub fn valid(&self) -> bool {
        let mut end = 0;
        for slot in &self.slots {
            if slot.len == 0 || slot.start < end {
                return false;
            }
            let Some(last) = slot.start.checked_add(slot.len) else { return false };
            end = last;
        }
        !self.key.is_empty() && end <= self.bytes && self.bytes > 0
    }
    pub fn can_create(&self) -> bool {
        self.writable && self.valid() && self.room() >= MIN_MIB && (self.gpt || self.slots.len() < 4)
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    Format,
    Rename,
    Letter,
    Resize,
    Create,
    Delete,
    Scan,
    Repair,
    Eject,
    Analyze,
    Defrag,
    Trim,
}
pub const OPS: [Op; 12] = [
    Op::Format,
    Op::Rename,
    Op::Letter,
    Op::Resize,
    Op::Create,
    Op::Delete,
    Op::Scan,
    Op::Repair,
    Op::Eject,
    Op::Analyze,
    Op::Defrag,
    Op::Trim,
];
impl Op {
    pub fn key(self) -> &'static str {
        match self {
            Self::Analyze => "Analisar",
            Self::Defrag => "Desfragmentar",
            Self::Trim => "Otimizar SSD",
            Self::Format => "Apagar este volume",
            Self::Rename => "Renomear volume",
            Self::Letter => "Alterar letra",
            Self::Resize => "Redimensionar",
            Self::Create => "Criar partição",
            Self::Delete => "Excluir partição",
            Self::Scan => "Verificar volume",
            Self::Repair => "Reparar volume",
            Self::Eject => "Ejetar disco",
        }
    }
    pub fn warning(self) -> &'static str {
        match self{
        Self::Analyze=>"O Windows analisará a fragmentação dos arquivos. A análise não inicia a desfragmentação.",
        Self::Defrag=>"O Windows reorganizará os dados no disco rígido. A operação pode demorar. Mantenha o disco conectado.",
        Self::Trim=>"O Windows enviará novamente o comando TRIM para os blocos livres deste SSD. A recuperação de arquivos excluídos pode ser impossível.",
        Self::Rename=>"Apenas o nome do volume será alterado. Os arquivos serão mantidos.",
        Self::Letter=>"Feche os arquivos abertos. Atalhos e programas que usam a letra atual poderão parar de funcionar.",
        Self::Resize=>"Informe o tamanho final em MiB. O Windows verificará os limites antes de redimensionar. Faça um backup.",
        Self::Create=>"Uma partição será criada no espaço não alocado, sem formatação. Escolha um tamanho em MiB.",
        Self::Delete=>"A partição inteira e seus arquivos serão excluídos. Não é possível desfazer. Verifique o disco e faça um backup.",
        Self::Scan=>"O Windows verificará o volume NTFS e poderá corrigir erros online. O reparo offline exige uma confirmação separada.",
        Self::Repair=>"O Windows poderá desmontar o volume e modificar dados para corrigir erros. Feche os arquivos e faça um backup.",
        Self::Eject=>"Todos os volumes deste dispositivo USB serão desconectados. Aguarde a confirmação antes de removê-lo.",
        Self::Format=>"A formatação rápida apagará todos os dados deste volume. Não é possível desfazer. Escolha um nome e um formato.",
    }
    }
    pub fn needs_value(self) -> bool {
        matches!(self, Self::Rename | Self::Letter | Self::Resize | Self::Create | Self::Format)
    }
    pub fn upkeep(self, v: &Volume) -> bool {
        if !v.internal_ntfs() {
            return false;
        }
        match self {
            Self::Trim => v.layout.media == Media::Ssd,
            Self::Analyze | Self::Defrag => v.layout.media == Media::Hdd,
            Self::Scan => true,
            _ => false,
        }
    }
    pub fn allowed(self, v: &Volume) -> bool {
        let disk = &v.layout;
        if self == Self::Format {
            return v.can_erase();
        }
        if self.upkeep(v) {
            return true;
        }
        if !disk.writable || !disk.valid() || v.system || v.read_only {
            return false;
        }
        if self == Self::Create {
            return disk.can_create() && (v.blank() || v.managed() && v.guard == Guard::Data);
        }
        if self == Self::Eject {
            return v.bus == BusTypeUsb && (v.blank() || v.managed());
        }
        if !v.managed() {
            return false;
        }
        let healthy = v.guard == Guard::Data && v.health == Health::Healthy;
        match self {
            Self::Rename => healthy && v.ready() && Format::named(&v.fs).is_some(),
            Self::Letter => healthy && v.ready() && v.free_letters != 0,
            Self::Resize => healthy && (v.unrecognized || v.fs.eq_ignore_ascii_case("NTFS")),
            Self::Delete => {
                healthy
                    && v.partition.start > 0
                    && disk.slots.iter().any(|s| {
                        s.number == v.partition.number
                            && s.len == v.partition.length
                            && s.start == v.partition.start as u64
                            && s.letter == Some(v.letter)
                    })
            }
            Self::Scan => v.ready() && v.fs.eq_ignore_ascii_case("NTFS"),
            Self::Repair => {
                v.ready() && matches!(Format::named(&v.fs), Some(Format::Ntfs | Format::Fat | Format::Fat32 | Format::ExFat))
            }
            _ => false,
        }
    }
    pub fn default_value(self, v: &Volume) -> String {
        match self {
            Self::Rename => v.label.clone(),
            Self::Letter => letters(v).next().map(|c| (c as char).to_string()).unwrap_or_default(),
            Self::Create => v.layout.room().to_string(),
            Self::Resize => (v.partition.length / MIB).to_string(),
            _ => String::new(),
        }
    }
    pub fn error(self, v: &Volume, s: &str) -> Option<&'static str> {
        if !self.allowed(v) {
            return Some("Operação indisponível neste volume.");
        }
        match self {
            Self::Rename if s == v.label => Some("Digite um novo nome."),
            Self::Rename => Format::named(&v.fs).and_then(|fs| fs.error(s)),
            Self::Letter if !letters(v).any(|l| s.as_bytes() == [l]) => Some("Escolha uma letra livre de D a Z."),
            Self::Resize | Self::Create => {
                let Some(n) = size(s) else { return Some("Informe um número inteiro de MiB, no mínimo 32.") };
                if self == Self::Create && n / MIB > v.layout.room() {
                    return Some("O tamanho excede o espaço não alocado.");
                }
                if self == Self::Resize {
                    if n == v.partition.length {
                        return Some("Escolha outro tamanho.");
                    }
                    if n > v.partition.length.saturating_add(v.layout.largest) || v.ready() && n < v.capacity.saturating_sub(v.free)
                    {
                        return Some("O tamanho está fora dos limites disponíveis.");
                    }
                }
                None
            }
            _ if !self.needs_value() && !s.is_empty() => Some("Parâmetro inválido."),
            _ => None,
        }
    }
}
pub fn letters(v: &Volume) -> impl Iterator<Item = u8> + '_ {
    (b'D'..=b'Z').filter(|c| v.free_letters & (1u32 << (*c - b'A')) != 0)
}
pub fn size(s: &str) -> Option<u64> {
    if s.is_empty() || !s.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let n = s.parse::<u64>().ok()?;
    (n >= MIN_MIB).then_some(n)?.checked_mul(MIB)
}
#[cfg(test)]
mod tests {
    use super::*;
    fn disk() -> Volume {
        let mut d = crate::volume::tests::usb();
        d.partition.start = 1048576;
        d.health = Health::Healthy;
        d.free_letters = 1 << (b'G' - b'A');
        d.layout = Layout {
            media: Media::Unknown,
            key: "ONE".into(),
            bytes: 70_000_000_000,
            largest: 4 * 1024 * MIB,
            writable: true,
            gpt: false,
            slots: vec![Slot { number: 1, start: MIB, len: d.partition.length, letter: Some(b'F') }],
        };
        d
    }
    #[test]
    fn safe_map_and_numbers() {
        let mut v = disk();
        assert_eq!(v.layout.room(), 4096);
        for bad in ["", "-2", "64.5", "31", "1e4", "42949672960000000000", "4097"] {
            assert!(Op::Create.error(&v, bad).is_some())
        }
        assert!(Op::Create.error(&v, "4096").is_none());
        assert!(!Op::Resize.allowed(&v));
        v.fs = "NTFS".into();
        assert!(Op::Resize.allowed(&v));
        assert!(Op::Resize.error(&v, "45").is_some());
        assert!(Op::Resize.error(&v, "56000").is_none());
        assert!(Op::Letter.error(&v, "G").is_none());
        assert!(Op::Letter.error(&v, "E").is_some());
        assert!(Op::Delete.allowed(&v));
        v.layout.slots.push(v.layout.slots[0].clone());
        assert!(!v.layout.valid());
        assert!(!Op::Delete.allowed(&v));
    }
    #[test]
    fn maintenance_does_not_authorize_erase() {
        let mut v = disk();
        v.fs = "NTFS".into();
        v.bus = windows::Win32::Storage::FileSystem::BusTypeNvme;
        v.removable = false;
        v.system = true;
        v.guard = Guard::System;
        v.layout.writable = false;
        for media in [Media::Unknown, Media::Hdd, Media::Ssd] {
            v.layout.media = media;
            assert_eq!(Op::Defrag.allowed(&v), media == Media::Hdd);
            assert_eq!(Op::Analyze.allowed(&v), media == Media::Hdd);
            assert_eq!(Op::Trim.allowed(&v), media == Media::Ssd);
            for op in [Op::Delete, Op::Format, Op::Resize, Op::Letter, Op::Repair, Op::Rename, Op::Create] {
                assert!(!op.allowed(&v))
            }
        }
        v.bus = BusTypeUsb;
        assert!(!Op::Trim.allowed(&v));
        v.layout.media = Media::Hdd;
        assert!(!Op::Defrag.allowed(&v));
    }
    #[test]
    fn every_operation_requires_a_new_confirmation() {
        use crate::erase::{Form, Plan};
        for op in OPS {
            let mut d = disk();
            if matches!(op, Op::Analyze | Op::Defrag | Op::Trim) {
                d.bus = windows::Win32::Storage::FileSystem::BusTypeSata;
                d.removable = false;
                d.layout.media = if op == Op::Trim { Media::Ssd } else { Media::Hdd };
                d.system = true;
                d.guard = Guard::System;
                d.layout.writable = false;
            }
            if matches!(op, Op::Analyze | Op::Defrag | Op::Trim | Op::Resize | Op::Scan) {
                d.fs = "NTFS".into()
            }
            let mut f = if op == Op::Format { Form::new(&d, "Test".into()) } else { Form::task(&d, op) }.unwrap();
            match op {
                Op::Rename => f.edit.replace("Test", 64),
                Op::Resize => f.edit.replace("54000", 64),
                Op::Letter => f.edit.replace("g:", 64),
                _ => (),
            }
            assert!(f.clone().approve(true, false).is_none());
            let plan = f.draft().unwrap();
            let arg = plan.review_arg();
            let mut changed = d.clone();
            changed.layout.key = "SWAPPED".into();
            assert!(Plan::from_review_arg(&arg, &[changed]).is_none());
            let mut review = Form::review(Plan::from_review_arg(&arg, &[d]).unwrap());
            assert_eq!(review.plan.op, op);
            assert!(!review.matches());
            review.character('F' as u16);
            assert!(review.matches());
            assert!(review.clone().approve(false, false).is_none());
            assert!(review.clone().approve(true, true).is_none());
            assert!(review.approve(true, false).is_some());
        }
    }
    #[test]
    fn empty_initialized_disk_has_no_volume_actions() {
        use crate::erase::{Form, Plan};
        let mut layout = disk().layout;
        layout.slots.clear();
        let d = Volume::empty_space(2, Some(0), layout, BusTypeUsb, "USB".into());
        for op in OPS {
            assert_eq!(op.allowed(&d), matches!(op, Op::Create | Op::Eject))
        }
        let arg = Form::task(&d, Op::Create).unwrap().draft().unwrap().review_arg();
        let mut review = Form::review(Plan::from_review_arg(&arg, &[d]).unwrap());
        review.edit.text = "F".into();
        assert!(!review.matches());
        review.edit.text = "disk2".into();
        assert!(review.matches());
    }
    #[test]
    fn changing_layout_or_letter_invalidates_review() {
        use crate::erase::{Form, Plan};
        let mut d = disk();
        let letter = Form::task(&d, Op::Letter).unwrap().draft().unwrap();
        d.free_letters = 1 << (b'J' - b'A');
        assert!(Plan::from_review_arg(&letter.review_arg(), &[d.clone()]).is_none());
        let delete = Form::task(&d, Op::Delete).unwrap().draft().unwrap();
        d.layout.slots[0].start += MIB;
        assert!(Plan::from_review_arg(&delete.review_arg(), &[d.clone()]).is_none());
        d.layout.writable = false;
        for op in OPS {
            assert!(!op.allowed(&d))
        }
    }
    #[test]
    fn critical_storage_never_has_mutations() {
        let mut v = disk();
        for guard in [Guard::Paging, Guard::System, Guard::Unknown] {
            v.guard = guard;
            for op in OPS {
                assert!(!op.allowed(&v), "{op:?}")
            }
        }
        v.guard = Guard::Data;
        v.system = true;
        for op in OPS {
            assert!(!op.allowed(&v))
        }
    }
}
