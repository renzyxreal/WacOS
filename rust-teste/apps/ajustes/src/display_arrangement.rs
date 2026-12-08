use comum::*;
use comum::windows::Win32::UI::Input::KeyboardAndMouse::{SetCapture, ReleaseCapture};
use crate::display_config::{self as native, Config, Guard, Key, Rect, Screen};
use crate::modelo::*;
use crate::paginas::*;
use crate::{redraw, rebuild, text, window};

#[derive(Clone, Copy, PartialEq)]
enum Mode { Arrange, Extend, Mirror, Only }
#[derive(Clone, Copy)]
struct View { scale: f32, x: f32, y: f32 }
struct Drag { index: usize, start: Ponto, original: Vec<Screen>, view: View }
struct Pending { guard: Guard, reverting: bool }
struct Editor {
    config: Config, original: Vec<Screen>, screens: Vec<Screen>, selected: usize, primary: Key,
    mode: Mode, dirty: bool, drag: Option<Drag>, pending: Option<Pending>, error: String,
}
static STATE: Global<Option<Editor>> = Global::new(None);
fn state() -> &'static mut Editor { STATE.get().as_mut().unwrap() }
fn load() -> Result<(), ()> {
    let config = Config::read().map_err(|_| ())?;
    let mut screens = config.screens().map_err(|_| ())?;
    if crate::modo_foto() {
        screens = vec![
            Screen { target: (0,0,1), source: (0,0,1), name: "Built-in Retina Display".into(), rect: Rect { x:0,y:0,w:2304,h:1440 } },
            Screen { target: (0,0,2), source: (0,0,2), name: "DELL U2720Q".into(), rect: Rect { x:2304,y:0,w:2560,h:1440 } },
        ];
    }
    let primary = screens.iter().find(|s| s.rect.x == 0 && s.rect.y == 0).or(screens.first()).ok_or(())?.source;
    let previous = STATE.get().as_ref().and_then(|s| s.screens.get(s.selected).map(|s| s.target));
    let selected = previous.and_then(|target| screens.iter().position(|s| s.target == target)).unwrap_or(0);
    *STATE.get() = Some(Editor { config, original: screens.clone(), screens, selected, primary, mode: Mode::Arrange,
        dirty: false, drag: None, pending: None, error: String::new() });
    Ok(())
}
fn mirrored(screens: &[Screen]) -> bool {
    screens.iter().enumerate().any(|(i, s)| screens[..i].iter().any(|other| other.source == s.source))
}
fn view(screens: &[Screen], area: RectF) -> View {
    let left = screens.iter().map(|s| s.rect.x).min().unwrap_or(0);
    let top = screens.iter().map(|s| s.rect.y).min().unwrap_or(0);
    let right = screens.iter().map(|s| s.rect.right()).max().unwrap_or(1);
    let bottom = screens.iter().map(|s| s.rect.bottom()).max().unwrap_or(1);
    let scale = ((area.right-area.left-56.0) / (right-left).max(1) as f32).min((area.bottom-area.top-72.0) / (bottom-top).max(1) as f32).max(0.001);
    View { scale, x: (area.left+area.right-(right-left) as f32*scale)/2.0-left as f32*scale,
        y: (area.top+area.bottom-20.0-(bottom-top) as f32*scale)/2.0-top as f32*scale }
}
fn screen_rect(r: Rect, v: View) -> RectF { rf(v.x+r.x as f32*v.scale, v.y+r.y as f32*v.scale, v.x+r.right() as f32*v.scale, v.y+r.bottom() as f32*v.scale) }
fn begin(p: Ponto, area: RectF) {
    let s = state();
    if s.pending.is_some() { return; }
    let v = view(&s.screens, area);
    if let Some(index) = s.screens.iter().enumerate().rev().find_map(|(i, screen)| {
        let r = screen_rect(screen.rect, v);
        (p.x >= r.left && p.x <= r.right && p.y >= r.top && p.y <= r.bottom).then_some(i)
    }) {
        s.selected = index;
        if !mirrored(&s.screens) && s.screens.len() > 1 && s.mode == Mode::Arrange {
            s.drag = Some(Drag { index, start:p, original:s.screens.clone(), view:v });
            unsafe { SetCapture(window()); }
        }
        if s.drag.is_none() { rebuild(); } else { redraw(); }
    }
}
pub fn moving(p: Ponto, pressed: bool) -> bool {
    let Some(s) = STATE.get().as_mut() else { return false };
    let Some(drag) = &s.drag else { return false };
    if !pressed { release(false); return true; }
    let mut r = drag.original[drag.index].rect;
    r.x += ((p.x-drag.start.x)/drag.view.scale).round().clamp(-100000.0,100000.0) as i32;
    r.y += ((p.y-drag.start.y)/drag.view.scale).round().clamp(-100000.0,100000.0) as i32;
    s.screens[drag.index].rect = r;
    redraw(); true
}
pub fn release(commit: bool) -> bool {
    let Some(s) = STATE.get().as_mut() else { return false };
    let Some(drag) = s.drag.take() else { return false };
    if commit {
        let target = s.screens[drag.index].rect;
        let originals: Vec<Rect> = drag.original.iter().map(|s|s.rect).collect();
        s.screens[drag.index].rect = native::snap(&originals,drag.index,target.x,target.y);
        if let Some(primary) = s.screens.iter().position(|screen|screen.source == s.primary) {
            native::make_primary(&mut s.screens,primary);
        }
    } else { s.screens = drag.original; }
    s.dirty = s.screens != s.original;
    unsafe { let _ = ReleaseCapture(); }
    rebuild(); true
}
fn primary() {
    let s = state();
    native::make_primary(&mut s.screens,s.selected);
    s.primary = s.screens[s.selected].source;
    s.dirty = s.screens != s.original;
    rebuild();
}
fn fail() {
    state().error = tr("Não foi possível aplicar esta configuração. A configuração anterior será restaurada.");
    rebuild();
}
fn apply() {
    if crate::modo_foto() || state().pending.is_some() { return; }
    let (mode, target) = (state().mode, state().screens[state().selected].target);
    let result = (|| -> comum::windows::core::Result<Guard> {
        let next = state().config.arranged(&state().screens, (mode == Mode::Only).then_some(target))?;
        if matches!(mode,Mode::Extend|Mode::Mirror) { native::topology(mode == Mode::Mirror,true)?; } else { next.validate()?; }
        let guard = Guard::start()?;
        if matches!(mode,Mode::Extend|Mode::Mirror) { native::topology(mode == Mode::Mirror,false)?; } else { next.apply(false)?; }
        Ok(guard)
    })();
    match result {
        Ok(guard) => {
            unsafe {
                use comum::windows::Win32::Graphics::Gdi::*;
                use comum::windows::Win32::UI::WindowsAndMessaging::*;
                let mut work = MONITORINFO { cbSize:std::mem::size_of::<MONITORINFO>() as u32,..Default::default() };
                let mut bounds = comum::windows::Win32::Foundation::RECT::default();
                if GetMonitorInfoW(MonitorFromWindow(window(),MONITOR_DEFAULTTONEAREST),&mut work).as_bool() && GetWindowRect(window(),&mut bounds).is_ok() {
                    let x=bounds.left.clamp(work.rcWork.left,(work.rcWork.right-(bounds.right-bounds.left)).max(work.rcWork.left));
                    let y=bounds.top.clamp(work.rcWork.top,(work.rcWork.bottom-(bounds.bottom-bounds.top)).max(work.rcWork.top));
                    let _=SetWindowPos(window(),None,x,y,0,0,SWP_NOSIZE|SWP_NOZORDER|SWP_NOACTIVATE);
                }
            }
            state().pending = Some(Pending { guard, reverting:false }); state().error.clear(); rebuild(); },
        Err(_) => fail(),
    }
}
fn keep() {
    let Some(pending) = state().pending.take() else { return };
    pending.guard.finish(true);
    if Config::read().and_then(|config|config.apply(true)).is_err() { let _ = state().config.apply(true); }
    let _ = load(); rebuild();
}
fn revert() {
    if let Some(pending) = &mut state().pending { pending.reverting = true; pending.guard.finish(false); }
    rebuild();
}
pub fn cancel() {
    if let Some(s) = STATE.get().as_mut() {
        if let Some(pending) = s.pending.take() { pending.guard.finish(false); }
        s.drag = None;
    }
}
pub fn refresh() -> bool {
    let Some(s) = STATE.get().as_mut() else { return false };
    if s.drag.is_some() { return false; }
    if let Some(pending) = &s.pending {
        if pending.guard.done() {
            s.pending.take(); let _ = load(); return true;
        }
        return true;
    }
    if let Ok(config) = Config::read() {
        if config.screens().ok().as_ref() != Some(&s.original) { let _ = load(); return true; }
    }
    false
}
pub fn groups() -> Vec<Group> {
    if STATE.get().is_none() && load().is_err() { return vec![g0(vec![note("Não foi possível ler os monitores.")])]; }
    let canvas = on_click_at(custom(240.0, |c, area| unsafe {
        let s = state();
        let v = s.drag.as_ref().map(|d|d.view).unwrap_or_else(||view(&s.screens,area));
        for (i, screen) in s.screens.iter().enumerate() {
            let r = screen_rect(screen.rect,v);
            fill_rr(c,r,7.0,if c.dark { col(0.08,0.09,0.13,1.0) } else { col(0.83,0.88,0.96,1.0) });
            let inside = rf(r.left+4.0,r.top+4.0,r.right-4.0,r.bottom-4.0);
            fill_rr(c,inside,4.0,col(c.accent.r,c.accent.g,c.accent.b,0.25));
            if screen.source == s.primary { fill_rr(c,rf(inside.left,inside.top,inside.right,inside.top+7.0),2.0,col(0.96,0.96,0.98,0.94)); }
            stroke_rr(c,r,7.0,if i == s.selected { c.accent } else { c.line },if i == s.selected { 3.0 } else { 1.0 });
            text(c,&(i+1).to_string(),r,&c.center,if c.dark { col(1.0,1.0,1.0,1.0) } else { c.text });
            text(c,&screen.name,rf(r.left-14.0,r.bottom+7.0,r.right+14.0,r.bottom+28.0),&c.note_center,c.text2);
        }
    }),begin);
    let mut rows = vec![canvas];
    if let Some(pending) = &state().pending {
        rows.push(note(&tr("Manter esta configuração? Revertendo em {} s.").replace("{}",&pending.guard.remaining().to_string())));
        let mut keep_button = button("", "Manter",keep,""); keep_button.enabled = !pending.reverting;
        let mut revert_button = button("", "Reverter",revert,""); revert_button.enabled = !pending.reverting;
        rows.push(keep_button); rows.push(revert_button);
    } else {
        rows.push(note("Arraste os monitores para combinar com a posição na sua mesa."));
        let mut main = button("Tela principal", "Usar como Principal",primary,&state().screens[state().selected].name);
        main.enabled = state().screens[state().selected].source != state().primary && !mirrored(&state().screens);
        rows.push(main);
        rows.push(popup_v("Usar como", vec![tr("Estender telas"),tr("Espelhar telas"),tr("Somente esta tela")], ||match state().mode { Mode::Mirror=>1,Mode::Only=>2,_=>if mirrored(&state().screens) {1}else{0} }, |index| {
            let s = state();
            s.mode = match index { 1=>Mode::Mirror,2=>Mode::Only,_=>if !mirrored(&s.screens) && s.screens.len()>1 {Mode::Arrange}else{Mode::Extend} };
            s.dirty = s.mode != Mode::Arrange || s.screens != s.original;
            rebuild();
        }));
        let mut apply_row = button("", "Aplicar",apply,""); apply_row.enabled = state().dirty; rows.push(apply_row);
        if state().dirty { rows.push(button("", "Redefinir",|| { let _=load(); rebuild(); },"")); }
        if !state().error.is_empty() { rows.push(note(&state().error)); }
    }
    vec![g(rows,"Organização","As alterações só são aplicadas ao escolher Aplicar.")]
}
