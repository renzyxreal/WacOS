//! Preparar, revisar e autorizar são estados distintos. Nem argumentos nem fotos autorizam uma operação.
use crate::{
    ops::{Op, OPS},
    volume::Volume,
};
use std::sync::{atomic::AtomicBool, Arc};
const MIB: u64 = 1024 * 1024;
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Format {
    ExFat,
    Ntfs,
    Fat32,
    Fat,
    Refs,
}
impl Format {
    pub fn named(s: &str) -> Option<Self> {
        [Self::Ntfs, Self::ExFat, Self::Fat32, Self::Fat, Self::Refs].into_iter().find(|f| f.id().eq_ignore_ascii_case(s))
    }
    pub fn id(self) -> &'static str {
        match self {
            Self::ExFat => "exFAT",
            Self::Ntfs => "NTFS",
            Self::Fat32 => "FAT32",
            Self::Fat => "FAT",
            Self::Refs => "ReFS",
        }
    }
    fn supports(self, bytes: u64) -> bool {
        match self {
            Self::ExFat => bytes >= 32 * MIB,
            Self::Ntfs => (32 * MIB..=16 * 1024 * 1024 * MIB).contains(&bytes),
            Self::Fat | Self::Refs => false,
            Self::Fat32 => (64 * MIB..=32 * 1024 * MIB).contains(&bytes),
        }
    }
    pub fn error(self, name: &str) -> Option<&'static str> {
        if name.trim().is_empty() {
            return Some("Digite um nome para o volume.");
        }
        if name.trim() != name
            || name.ends_with('.')
            || name.chars().any(|c| {
                c.is_control()
                    || r#"\/:*?"<>|"#.contains(c)
                    || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'|'\u{200b}'..='\u{200f}'|'\u{feff}')
            })
        {
            return Some("Remova caracteres inválidos e espaços nas extremidades.");
        }
        let n = name.encode_utf16().count();
        match self {
            Self::ExFat if n > 15 => Some("exFAT aceita até 15 caracteres."),
            Self::Refs if n > 32 => Some("ReFS aceita até 32 caracteres."),
            Self::Fat if n > 11 || !name.bytes().all(|c| c.is_ascii_alphanumeric() || b" -_".contains(&c)) => {
                Some("FAT aceita até 11 letras latinas, números, espaços, - ou _.")
            }
            Self::Ntfs if n > 32 => Some("NTFS aceita até 32 caracteres."),
            Self::Fat32 if n > 11 || !name.bytes().all(|c| c.is_ascii_alphanumeric() || b" -_".contains(&c)) => {
                Some("FAT32: até 11 letras latinas, números, espaços, - ou _.")
            }
            _ => None,
        }
    }
}
pub fn formats(v: &Volume) -> impl Iterator<Item = Format> {
    let len = v.partition.length;
    let supported = v.supported.clone();
    [Format::ExFat, Format::Ntfs, Format::Fat32, Format::Fat, Format::Refs]
        .into_iter()
        .filter(move |fs| supported.as_ref().map_or_else(|| fs.supports(len), |list| list.contains(fs)))
}
#[derive(Clone, Debug)]
pub struct Plan {
    pub volume: Volume,
    pub op: Op,
    pub name: String,
    pub fs: Format,
}
impl Plan {
    pub fn valid(&self) -> bool {
        if self.op != Op::Format {
            return self.op.error(&self.volume, &self.name).is_none();
        }
        self.volume.can_erase() && formats(&self.volume).any(|f| f == self.fs) && self.fs.error(&self.name).is_none()
    }
    pub fn review_arg(&self) -> String {
        fn hex(s: &str) -> String {
            s.bytes().map(|b| format!("{b:02x}")).collect()
        }
        format!("{}-{:?}-{}-{}-{}", self.volume.code(), self.op, self.fs.id(), hex(&self.name), hex(&self.volume.identity()))
    }
    pub fn from_review_arg(arg: &str, volumes: &[Volume]) -> Option<Self> {
        if !arg.is_ascii() || arg.len() > 16000 {
            return None;
        }
        let mut parts = arg.split('-');
        let letter = parts.next()?;
        let v = volumes.iter().find(|v| letter == v.code())?;
        let key = parts.next()?;
        let op = OPS.into_iter().find(|x| format!("{x:?}") == key)?;
        let id = parts.next()?;
        let fs = Format::named(id)?;
        let bytes = parts.next()?;
        if bytes.len() > 256 || bytes.len() % 2 != 0 {
            return None;
        }
        let name = String::from_utf8(
            (0..bytes.len()).step_by(2).map(|i| u8::from_str_radix(&bytes[i..i + 2], 16)).collect::<Result<Vec<_>, _>>().ok()?,
        )
        .ok()?;
        let plan = Self { volume: v.clone(), op, name, fs };
        (plan.valid() && plan.review_arg() == arg).then_some(plan)
    }
}

#[derive(Clone, Default)]
pub struct Edit {
    pub text: String,
    pub anchor: usize,
    pub caret: usize,
}
impl Edit {
    pub fn select_all(&mut self) {
        self.anchor = 0;
        self.caret = self.text.len();
    }
    pub fn range(&self) -> std::ops::Range<usize> {
        self.anchor.min(self.caret)..self.anchor.max(self.caret)
    }
    pub fn place(&mut self, pos: usize, extend: bool) {
        if !self.text.is_char_boundary(pos) {
            return;
        }
        self.caret = pos;
        if !extend {
            self.anchor = pos
        }
    }
    pub fn step(&mut self, right: bool, extend: bool) {
        let range = self.range();
        let pos = if !extend && !range.is_empty() {
            if right {
                range.end
            } else {
                range.start
            }
        } else if right {
            self.caret + self.text[self.caret..].chars().next().map_or(0, char::len_utf8)
        } else {
            self.text[..self.caret].char_indices().next_back().map_or(0, |(i, _)| i)
        };
        self.place(pos, extend);
    }
    pub fn remove(&mut self, forward: bool) {
        if self.range().is_empty() {
            self.step(forward, true)
        }
        self.replace("", 64);
    }
    pub fn replace(&mut self, s: &str, limit: usize) {
        let r = self.range();
        if s.chars().any(char::is_control)
            || self.text.chars().count() - self.text[r.clone()].chars().count() + s.chars().count() > limit
        {
            return;
        }
        let end = r.start + s.len();
        self.text.replace_range(r, s);
        self.place(end, false);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Focus {
    Input,
    Format,
    Cancel,
    Continue,
}
#[derive(Clone)]
pub struct Form {
    pub plan: Plan,
    pub edit: Edit,
    pub reviewing: bool,
    pub focus: Focus,
    pub menu: Option<Format>,
    pub offset: f32,
    pub high: Option<u16>,
}
impl Form {
    pub fn new(v: &Volume, default_name: String) -> Option<Self> {
        if !v.can_erase() {
            return None;
        }
        let fs = formats(v)
            .find(|f| f.id().eq_ignore_ascii_case(&v.fs))
            .or_else(|| formats(v).find(|f| !v.external() && *f == Format::Ntfs))
            .or_else(|| formats(v).next())?;
        let name = if v.label.is_empty() {
            if matches!(fs, Format::Fat32 | Format::Fat) {
                "UNTITLED".to_owned()
            } else {
                default_name
            }
        } else {
            v.label.clone()
        };
        let mut edit = Edit { text: name.clone(), ..Edit::default() };
        edit.select_all();
        Some(Self {
            plan: Plan { volume: v.clone(), op: Op::Format, name, fs },
            edit,
            reviewing: false,
            focus: Focus::Input,
            menu: None,
            offset: 0.,
            high: None,
        })
    }
    pub fn task(v: &Volume, op: Op) -> Option<Self> {
        if !op.allowed(v) || op == Op::Format {
            return None;
        }
        let plan = Plan { volume: v.clone(), name: op.default_value(v), fs: Format::named(&v.fs).unwrap_or(Format::ExFat), op };
        let mut f = Self::review(plan);
        f.reviewing = false;
        f.edit.text = f.plan.name.clone();
        f.edit.select_all();
        if !op.needs_value() {
            f.focus = Focus::Cancel
        }
        Some(f)
    }
    pub fn review(plan: Plan) -> Self {
        Self { plan, edit: Edit::default(), reviewing: true, focus: Focus::Input, menu: None, offset: 0., high: None }
    }
    pub fn draft(&self) -> Option<Plan> {
        if self.reviewing || self.menu.is_some() {
            return None;
        }
        let mut p = self.plan.clone();
        p.name = self.edit.text.clone();
        if p.op == Op::Letter {
            p.name = p.name.strip_suffix(':').unwrap_or(&p.name).to_ascii_uppercase();
        }
        if matches!(p.op, Op::Format | Op::Rename) && matches!(p.fs, Format::Fat32 | Format::Fat) {
            p.name.make_ascii_uppercase()
        }
        p.valid().then_some(p)
    }
    pub fn challenge(&self) -> String {
        self.plan.volume.code()
    }
    pub fn matches(&self) -> bool {
        self.reviewing
            && self.menu.is_none()
            && self.plan.valid()
            && self.edit.text.strip_suffix(':').unwrap_or(&self.edit.text).eq_ignore_ascii_case(&self.challenge())
    }
    pub fn character(&mut self, unit: u16) {
        if !self.reviewing && !self.plan.op.needs_value() {
            return;
        }
        if self.focus != Focus::Input || self.menu.is_some() || unit < 32 {
            return;
        }
        if (0xd800..=0xdbff).contains(&unit) {
            self.high = Some(unit);
            return;
        }
        let c = if let Some(h) = self.high.take() {
            char::decode_utf16([h, unit]).next().and_then(Result::ok)
        } else {
            char::from_u32(unit as u32)
        };
        if let Some(ch) = c {
            self.edit.replace(&ch.to_string(), if self.reviewing { 16 } else { 64 })
        }
    }
    pub fn approve(self, admin: bool, preview: bool) -> Option<Approved> {
        if !admin || preview || !self.matches() {
            return None;
        }
        Some(Approved { plan: self.plan, cancelled: Arc::new(AtomicBool::new(false)) })
    }
}
pub struct Approved {
    plan: Plan,
    cancelled: Arc<AtomicBool>,
}
impl Approved {
    pub fn cancel_token(&self) -> Arc<AtomicBool> {
        self.cancelled.clone()
    }
    pub fn into_parts(self) -> (Plan, Arc<AtomicBool>) {
        (self.plan, self.cancelled)
    }
}
pub fn is_admin() -> bool {
    unsafe { windows::Win32::UI::Shell::IsUserAnAdmin().as_bool() }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum Outcome {
    Cancelled = 0,
    Changed = 31,
    Failed = 32,
    Done = 33,
    Protected = 34,
    Unsupported = 35,
    Completed = 36,
    SizeDenied = 37,
    Busy = 38,
    NeedsRepair = 39,
    Unverified = 40,
    Recommended = 41,
    NotNeeded = 42,
    Clean = 43,
    Fixed = 44,
    Retry = 45,
}
impl Outcome {
    pub fn repair_status(code: Option<u64>) -> Self {
        match code {
            Some(0 | 4) => Self::Clean,
            Some(1 | 2 | 5 | 16) => Self::Fixed,
            Some(6 | 7 | 13 | 15) => Self::NeedsRepair,
            Some(8 | 9 | 10 | 12) => Self::Retry,
            Some(3 | 11) => Self::Failed,
            _ => Self::Unverified,
        }
    }
    pub fn from_code(code: u32) -> Self {
        match code {
            0 => Self::Cancelled,
            31 => Self::Changed,
            33 => Self::Done,
            34 => Self::Protected,
            35 => Self::Unsupported,
            36 => Self::Completed,
            37 => Self::SizeDenied,
            38 => Self::Busy,
            39 => Self::NeedsRepair,
            40 => Self::Unverified,
            41 => Self::Recommended,
            42 => Self::NotNeeded,
            43 => Self::Clean,
            44 => Self::Fixed,
            45 => Self::Retry,
            _ => Self::Failed,
        }
    }
    pub fn message(self) -> &'static str {
        match self {
            Self::Cancelled => "Operação cancelada.",
            Self::Clean => "Verificação concluída. Nenhum erro encontrado.",
            Self::Fixed => "O Windows corrigiu erros no volume.",
            Self::Retry => "A verificação não terminou. Tente de novo mais tarde.",
            Self::Recommended => "O Windows recomenda a desfragmentação deste disco.",
            Self::NotNeeded => "O Windows não recomenda a desfragmentação neste momento.",
            Self::Completed => "Operação concluída.",
            Self::Busy => "O dispositivo está em uso. Feche os arquivos e tente novamente.",
            Self::SizeDenied => "O Windows não permite este tamanho de partição.",
            Self::NeedsRepair => "A verificação encontrou erros. Use Primeiros Socorros.",
            Self::Unverified => "O Windows terminou, mas não foi possível confirmar o resultado. Atualize os dados.",
            Self::Changed => "O volume mudou. Selecione-o novamente.",
            Self::Done => "Formatação concluída.",
            Self::Failed => "Falha na operação. Verifique a unidade e feche os arquivos abertos.",
            Self::Protected => "O volume está protegido ou não há permissão para a operação.",
            Self::Unsupported => "O Windows não oferece esta operação para o volume selecionado.",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::volume::tests::usb;
    fn form() -> Form {
        Form::new(&usb(), "Без названия".into()).unwrap()
    }
    #[test]
    fn no_implicit_consent() {
        let mut f = form();
        f.edit.text = "F:".into();
        assert!(f.approve(true, false).is_none());
        let plan = form().draft().unwrap();
        let mut review = Form::review(plan);
        assert!(review.clone().approve(true, false).is_none());
        review.character('E' as u16);
        review.character(':' as u16);
        assert!(!review.matches());
        review.edit.select_all();
        review.character('f' as u16);
        assert!(review.matches());
        review.character(':' as u16);
        assert!(review.clone().approve(false, false).is_none());
        assert!(review.clone().approve(true, true).is_none());
        let (plan, token) = review.approve(true, false).unwrap().into_parts();
        assert_eq!(plan.volume.letter, b'F');
        assert!(!token.load(std::sync::atomic::Ordering::SeqCst));
    }
    #[test]
    fn requested_review_never_carries_consent() {
        let mut f = form();
        f.edit.replace("ФЛЕШКА", 64);
        let plan = f.draft().unwrap();
        let arg = plan.review_arg();
        let recovered = Plan::from_review_arg(&arg, &[usb()]).unwrap();
        assert_eq!(recovered.name, "ФЛЕШКА");
        assert!(!Form::review(recovered).matches());
        let mut swapped = usb();
        swapped.label = "CHANGED".into();
        assert!(Plan::from_review_arg(&arg, &[swapped]).is_none());
        assert!(Plan::from_review_arg(&(arg + "-1"), &[usb()]).is_none());
    }
    #[test]
    fn supported_formats_and_labels() {
        let mut v = usb();
        assert_eq!(formats(&v).count(), 2);
        v.partition.length = 240 * MIB;
        assert_eq!(formats(&v).count(), 3);
        v.partition.length = 0;
        assert_eq!(formats(&v).count(), 0);
        for fs in [Format::Ntfs, Format::Fat32, Format::ExFat] {
            for name in ["", "  ", "BAD?", "A/B", "A\0B", "x\u{202e}", "abc.", "ab "] {
                assert!(fs.error(name).is_some())
            }
        }
        assert!(Format::ExFat.error("Мой диск").is_none());
        assert!(Format::ExFat.error(&"😀".repeat(8)).is_some());
        assert!(Format::Ntfs.error(&"я".repeat(32)).is_none());
        assert!(Format::Ntfs.error(&"я".repeat(33)).is_some());
        assert!(Format::Fat32.error("DATA_01").is_none());
        assert!(Format::Fat32.error("123456789012").is_some());
    }
    #[test]
    fn fixed_disk_requires_fresh_review() {
        let mut disk = usb();
        disk.removable = false;
        disk.bus = windows::Win32::Storage::FileSystem::BusTypeNvme;
        disk.fs = "NTFS".into();
        disk.letter = b'G';
        let mut f = Form::new(&disk, "DATA".into()).unwrap();
        assert_eq!(f.plan.fs, Format::Ntfs);
        f.edit.replace("Файлы", 64);
        f.plan.fs = Format::ExFat;
        let p = f.draft().unwrap();
        let encoded = p.review_arg();
        let mut review = Form::review(Plan::from_review_arg(&encoded, &[disk.clone()]).unwrap());
        assert_eq!(review.plan.name, "Файлы");
        assert_eq!(review.plan.fs, Format::ExFat);
        assert!(review.draft().is_none());
        review.character('F' as u16);
        review.character(':' as u16);
        assert!(review.approve(true, false).is_none());
        disk.guard = crate::volume::Guard::Paging;
        assert!(Plan::from_review_arg(&encoded, &[disk]).is_none());
    }
    #[test]
    fn format_menu_and_invalid_labels_block_continue() {
        let mut f = form();
        f.menu = Some(Format::Ntfs);
        assert!(f.draft().is_none());
        f.menu = None;
        f.edit.replace("Тест?", 64);
        assert!(f.draft().is_none());
        f.edit.remove(false);
        assert!(f.draft().is_some());
        f.plan.fs = Format::Fat32;
        assert!(f.draft().is_none());
    }
    #[test]
    fn review_exit_status_cannot_be_confused_with_success() {
        for status in [
            Outcome::Failed,
            Outcome::Cancelled,
            Outcome::Changed,
            Outcome::Done,
            Outcome::Unsupported,
            Outcome::Protected,
            Outcome::Completed,
            Outcome::SizeDenied,
            Outcome::Busy,
            Outcome::NeedsRepair,
            Outcome::Unverified,
            Outcome::Recommended,
            Outcome::NotNeeded,
            Outcome::Clean,
            Outcome::Fixed,
            Outcome::Retry,
        ] {
            assert_eq!(Outcome::from_code(status as u32), status);
        }
        assert_eq!(Outcome::from_code(1), Outcome::Failed);
    }
    #[test]
    fn confirmation_accepts_letter_but_rejects_mistakes() {
        let mut f = Form::review(form().draft().unwrap());
        for text in ["F", "f", "F:", "f:"] {
            f.edit.text = text.into();
            assert!(f.matches())
        }
        for text in ["", ":", "А", "F::", "FO", "G", "F ", "F1"] {
            f.edit.text = text.into();
            assert!(!f.matches())
        }
    }
    #[test]
    fn windows_list_takes_precedence() {
        let mut d = usb();
        d.supported = Some(vec![Format::Fat, Format::Refs, Format::Ntfs]);
        assert_eq!(formats(&d).collect::<Vec<_>>(), [Format::Ntfs, Format::Fat, Format::Refs]);
        d.supported = Some(vec![]);
        assert!(!d.can_erase());
    }
    #[test]
    fn distinguishes_scan_outcomes() {
        for n in [0, 4] {
            assert_eq!(Outcome::repair_status(Some(n)), Outcome::Clean)
        }
        for n in [1, 2, 5, 16] {
            assert_eq!(Outcome::repair_status(Some(n)), Outcome::Fixed)
        }
        for n in [6, 7, 13, 15] {
            assert_eq!(Outcome::repair_status(Some(n)), Outcome::NeedsRepair)
        }
        assert_eq!(Outcome::repair_status(Some(3)), Outcome::Failed);
        assert_eq!(Outcome::repair_status(Some(8)), Outcome::Retry);
        assert_eq!(Outcome::repair_status(None), Outcome::Unverified);
        assert_eq!(Outcome::repair_status(Some(999)), Outcome::Unverified);
    }
    #[test]
    fn edits_are_unicode_safe() {
        let mut f = form();
        for c in "А😀Б".encode_utf16() {
            f.character(c)
        }
        assert_eq!(f.edit.text, "А😀Б");
        f.edit.step(false, false);
        f.edit.remove(false);
        assert_eq!(f.edit.text, "АБ");
        f.edit.step(false, true);
        f.edit.replace("1", 64);
        assert_eq!(f.edit.text, "1Б");
    }
}

// O UAC abre outra revisão visível, nunca um comando para formatar.
// A prova digitada e o botão final só existem na janela com os privilégios necessários.
pub fn request_review(plan: &Plan) -> Outcome {
    use comum::{pc, wz};
    use windows::Win32::{
        Foundation::{CloseHandle, ERROR_CANCELLED, WAIT_OBJECT_0},
        System::{Com::*, Threading::*},
        UI::{Shell::*, WindowsAndMessaging::SW_SHOWNORMAL},
    };
    if !plan.valid() || !plan.volume.still_mounted() {
        return Outcome::Changed;
    }
    let Ok(path) = std::env::current_exe() else { return Outcome::Failed };
    let (verb, file, args) = (wz("runas"), wz(&path.to_string_lossy()), wz(&format!("--revisar {}", plan.review_arg())));
    let mut launch = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
        lpVerb: pc(&verb),
        lpFile: pc(&file),
        lpParameters: pc(&args),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    unsafe {
        if CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_err() {
            return Outcome::Failed;
        }
        let result = ShellExecuteExW(&mut launch);
        CoUninitialize();
        if let Err(e) = result {
            return if e.code() == ERROR_CANCELLED.to_hresult() { Outcome::Cancelled } else { Outcome::Failed };
        }
        let process = launch.hProcess;
        if process.is_invalid() {
            return Outcome::Failed;
        }
        let mut code = 0;
        let done = WaitForSingleObject(process, INFINITE) == WAIT_OBJECT_0 && GetExitCodeProcess(process, &mut code).is_ok();
        let _ = CloseHandle(process);
        if done {
            Outcome::from_code(code)
        } else {
            Outcome::Failed
        }
    }
}
