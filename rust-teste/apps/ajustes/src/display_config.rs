use comum::windows::core::*;
use comum::windows::Win32::Devices::Display::*;
use comum::windows::Win32::Foundation::*;
use comum::windows::Win32::System::Com::CoCreateGuid;
use comum::windows::Win32::System::Threading::*;
use comum::from_w;
use std::os::windows::process::CommandExt;
use std::os::windows::io::AsRawHandle;

pub type Key = (u32, i32, u32);
fn key(adapter: LUID, id: u32) -> Key { (adapter.LowPart, adapter.HighPart, id) }
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect { pub x: i32, pub y: i32, pub w: i32, pub h: i32 }
impl Rect {
    pub fn right(self) -> i32 { self.x + self.w }
    pub fn bottom(self) -> i32 { self.y + self.h }
    pub fn overlaps(self, b: Self) -> bool { self.x < b.right() && b.x < self.right() && self.y < b.bottom() && b.y < self.bottom() }
    pub fn touches(self, b: Self) -> bool {
        ((self.right() == b.x || b.right() == self.x) && self.y < b.bottom() && b.y < self.bottom()) ||
        ((self.bottom() == b.y || b.bottom() == self.y) && self.x < b.right() && b.x < self.right())
    }
}
#[derive(Clone, Debug, PartialEq)]
pub struct Screen { pub target: Key, pub source: Key, pub name: String, pub rect: Rect }
#[derive(Clone)]
pub struct Config { paths: Vec<DISPLAYCONFIG_PATH_INFO>, modes: Vec<DISPLAYCONFIG_MODE_INFO> }
fn checked(code: i32) -> Result<()> {
    if code == 0 { Ok(()) } else { Err(Error::from_hresult(HRESULT::from_win32(code as u32))) }
}
impl Config {
    pub fn read() -> Result<Self> {
        for _ in 0..4 {
            let (mut np, mut nm) = (0, 0);
            unsafe { GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut np, &mut nm).ok()?; }
            if np == 0 || np > 4096 || nm > 8192 { return Err(Error::from_hresult(E_FAIL)); }
            let (mut paths, mut modes) = (vec![DISPLAYCONFIG_PATH_INFO::default(); np as usize], vec![DISPLAYCONFIG_MODE_INFO::default(); nm as usize]);
            let result = unsafe { QueryDisplayConfig(QDC_ONLY_ACTIVE_PATHS, &mut np, paths.as_mut_ptr(), &mut nm, modes.as_mut_ptr(), None) };
            if result == ERROR_INSUFFICIENT_BUFFER { continue; }
            result.ok()?;
            paths.truncate(np as usize); modes.truncate(nm as usize);
            return Ok(Self { paths, modes });
        }
        Err(Error::from_hresult(HRESULT::from_win32(ERROR_RETRY.0)))
    }
    pub fn screens(&self) -> Result<Vec<Screen>> {
        let mut screens = Vec::new();
        for path in &self.paths {
            let mode = self.modes.get(unsafe { path.sourceInfo.Anonymous.modeInfoIdx } as usize).ok_or_else(|| Error::from_hresult(E_FAIL))?;
            if mode.infoType != DISPLAYCONFIG_MODE_INFO_TYPE_SOURCE { return Err(Error::from_hresult(E_FAIL)); }
            let source = unsafe { mode.Anonymous.sourceMode };
            let mut name = DISPLAYCONFIG_TARGET_DEVICE_NAME { header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
                r#type: DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME, size: std::mem::size_of::<DISPLAYCONFIG_TARGET_DEVICE_NAME>() as u32,
                adapterId: path.targetInfo.adapterId, id: path.targetInfo.id,
            }, ..Default::default() };
            let _ = unsafe { DisplayConfigGetDeviceInfo(&mut name.header) };
            let label = from_w(&name.monitorFriendlyDeviceName);
            screens.push(Screen { target: key(path.targetInfo.adapterId, path.targetInfo.id), source: key(path.sourceInfo.adapterId, path.sourceInfo.id),
                name: if label.is_empty() { format!("Display {}", screens.len() + 1) } else { label },
                rect: Rect { x: source.position.x, y: source.position.y, w: source.width as i32, h: source.height as i32 } });
        }
        Ok(screens)
    }
    pub fn arranged(&self, screens: &[Screen], only: Option<Key>) -> Result<Self> {
        let mut next = self.clone();
        if let Some(target) = only { next.paths.retain(|p| key(p.targetInfo.adapterId, p.targetInfo.id) == target); }
        if next.paths.is_empty() { return Err(Error::from_hresult(E_INVALIDARG)); }
        for mode in &mut next.modes {
            if mode.infoType != DISPLAYCONFIG_MODE_INFO_TYPE_SOURCE { continue; }
            if let Some(screen) = screens.iter().find(|s| s.source == key(mode.adapterId, mode.id)) {
                mode.Anonymous.sourceMode.position = if only.is_some() { POINTL::default() } else { POINTL { x: screen.rect.x, y: screen.rect.y } };
            }
        }
        next.paths.sort_by_key(|path| screens.iter().find(|s|s.source == key(path.sourceInfo.adapterId,path.sourceInfo.id)).is_none_or(|s|s.rect.x != 0 || s.rect.y != 0));
        Ok(next)
    }
    pub fn validate(&self) -> Result<()> { checked(unsafe { SetDisplayConfig(Some(&self.paths), Some(&self.modes), SDC_VALIDATE | SDC_USE_SUPPLIED_DISPLAY_CONFIG) }) }
    pub fn apply(&self, save: bool) -> Result<()> {
        checked(unsafe { SetDisplayConfig(Some(&self.paths), Some(&self.modes), SDC_APPLY | SDC_USE_SUPPLIED_DISPLAY_CONFIG | if save { SDC_SAVE_TO_DATABASE } else { SET_DISPLAY_CONFIG_FLAGS(0) }) })
    }
}
pub fn topology(mirror: bool, validate: bool) -> Result<()> {
    checked(unsafe { SetDisplayConfig(None, None, (if validate { SDC_VALIDATE } else { SDC_APPLY }) | if mirror { SDC_TOPOLOGY_CLONE } else { SDC_TOPOLOGY_EXTEND }) })
}
pub fn make_primary(screens: &mut [Screen], selected: usize) {
    let origin = screens[selected].rect;
    for screen in screens { screen.rect.x -= origin.x; screen.rect.y -= origin.y; }
}
fn connected(rects: &[Rect]) -> bool {
    if rects.is_empty() { return false; }
    let mut found = vec![false; rects.len()]; found[0] = true;
    for _ in 0..rects.len() {
        for i in 0..rects.len() { if found[i] { for j in 0..rects.len() { found[j] |= rects[i].touches(rects[j]); } } }
    }
    found.iter().all(|v| *v)
}
pub fn snap(rects: &[Rect], selected: usize, x: i32, y: i32) -> Rect {
    let moving = rects[selected];
    let mut best = (i64::MAX, moving);
    for (i, other) in rects.iter().copied().enumerate() {
        if i == selected { continue; }
        let yy = y.clamp(other.y - moving.h + 1, other.bottom() - 1);
        let xx = x.clamp(other.x - moving.w + 1, other.right() - 1);
        for (xx, yy) in [(other.right(), yy), (other.x - moving.w, yy), (xx, other.bottom()), (xx, other.y - moving.h)] {
            let candidate = Rect { x: xx, y: yy, ..moving };
            if rects.iter().enumerate().any(|(j, r)| j != selected && candidate.overlaps(*r)) { continue; }
            let mut all = rects.to_vec(); all[selected] = candidate;
            if !connected(&all) { continue; }
            let cost = (xx as i64 - x as i64).pow(2) + (yy as i64 - y as i64).pow(2);
            if cost < best.0 { best = (cost, candidate); }
        }
    }
    best.1
}
struct Event(HANDLE);
impl Drop for Event { fn drop(&mut self) { unsafe { let _ = CloseHandle(self.0); } } }
fn event_name(id: &str, part: &str) -> HSTRING { HSTRING::from(format!("Local\\WacOSDisplays-{id}-{part}")) }
pub struct Guard { events: Vec<Event>, child: std::process::Child, started: std::time::Instant }
impl Guard {
    pub fn start() -> Result<Self> {
        let id = format!("{:?}", unsafe { CoCreateGuid()? });
        let mut events = Vec::new();
        for part in ["ready", "keep", "revert", "done"] {
            events.push(Event(unsafe { CreateEventW(None, true, false, &event_name(&id, part))? }));
        }
        let child = std::process::Command::new(std::env::current_exe().map_err(|_| Error::from_hresult(E_FAIL))?)
            .arg(format!("--display-watchdog={id}:{}", std::process::id())).creation_flags(CREATE_NO_WINDOW.0).spawn().map_err(|_| Error::from_hresult(E_FAIL))?;
        let mut guard = Self { events, child, started: std::time::Instant::now() };
        if unsafe { WaitForSingleObject(guard.events[0].0, 5000) } != WAIT_OBJECT_0 { return Err(Error::from_hresult(E_FAIL)); }
        guard.started = std::time::Instant::now();
        Ok(guard)
    }
    pub fn remaining(&self) -> u64 { 20u64.saturating_sub(self.started.elapsed().as_secs()) }
    pub fn finish(&self, keep: bool) { unsafe { let _ = SetEvent(self.events[if keep { 1 } else { 2 }].0); } }
    pub fn done(&self) -> bool { unsafe { WaitForSingleObject(self.events[3].0, 0) == WAIT_OBJECT_0 || WaitForSingleObject(HANDLE(self.child.as_raw_handle() as _),0) == WAIT_OBJECT_0 } }
}
impl Drop for Guard { fn drop(&mut self) { self.finish(false); } }
pub fn guard_test() -> i32 {
    let Ok(guard) = Guard::start() else { return 1 };
    guard.finish(true);
    for _ in 0..100 {
        if unsafe { WaitForSingleObject(guard.events[3].0,0) } == WAIT_OBJECT_0 { return 0; }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    1
}
pub fn watchdog(arg: &str) -> i32 {
    let run = || -> Result<()> {
        let (id, owner) = arg.rsplit_once(':').ok_or_else(|| Error::from_hresult(E_INVALIDARG))?;
        if id.len() > 64 || !id.chars().all(|c| c.is_ascii_hexdigit() || ['-', '{', '}'].contains(&c)) { return Err(Error::from_hresult(E_INVALIDARG)); }
        let owner: u32 = owner.parse().map_err(|_| Error::from_hresult(E_INVALIDARG))?;
        let mut events = Vec::new();
        for part in ["ready", "keep", "revert", "done"] {
            events.push(Event(unsafe { OpenEventW(SYNCHRONIZATION_SYNCHRONIZE | EVENT_MODIFY_STATE, false, &event_name(id, part))? }));
        }
        let process = Event(unsafe { OpenProcess(PROCESS_SYNCHRONIZE, false, owner)? });
        let original = Config::read()?;
        unsafe { SetEvent(events[0].0)?; }
        let result = unsafe { WaitForMultipleObjects(&[events[1].0, events[2].0, process.0], false, 20000) };
        if result != WAIT_OBJECT_0 {
            if original.apply(true).is_err() { let _ = topology(false, false); }
        }
        unsafe { SetEvent(events[3].0)?; }
        Ok(())
    };
    if run().is_ok() { 0 } else { 1 }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn r(x: i32, y: i32, w: i32, h: i32) -> Rect { Rect { x, y, w, h } }
    #[test] fn snap_preserves_negative_coordinates_and_edge_contact() {
        let screens = [r(0, 0, 1920, 1080), r(1920, 0, 1080, 1920)];
        let moved = snap(&screens, 1, -1100, -300);
        assert_eq!(moved, r(-1080, -300, 1080, 1920));
        assert!(moved.touches(screens[0])); assert!(!moved.overlaps(screens[0]));
    }
    #[test] fn snap_rejects_overlaps_with_a_third_screen() {
        let screens = [r(0, 0, 100, 100), r(100, 0, 100, 100), r(0, 100, 100, 100)];
        let moved = snap(&screens, 1, 30, 80);
        assert!(!moved.overlaps(screens[0])); assert!(!moved.overlaps(screens[2]));
        assert!(connected(&[screens[0], moved, screens[2]]));
    }
    #[test] fn corner_only_contact_is_not_a_connected_layout() { assert!(!connected(&[r(0,0,100,100),r(100,100,100,100)])); }
    #[test] fn primary_rebases_all_screens_without_changing_sizes() {
        let mut screens = vec![
            Screen { target:(0,0,1),source:(0,0,1),name:"A".into(),rect:r(0,0,1920,1080) },
            Screen { target:(0,0,2),source:(0,0,2),name:"B".into(),rect:r(1920,-200,2560,1440) },
        ];
        make_primary(&mut screens,1);
        assert_eq!(screens[1].rect,r(0,0,2560,1440));
        assert_eq!(screens[0].rect,r(-1920,200,1920,1080));
        assert!(screens[0].rect.touches(screens[1].rect));
    }
    #[test] #[ignore = "reads current display hardware"] fn reads_and_validates_current_configuration() {
        let config = Config::read().unwrap(); let screens = config.screens().unwrap();
        assert!(!screens.is_empty()); println!("Active displays: {}", screens.len()); config.validate().unwrap();
    }
}
