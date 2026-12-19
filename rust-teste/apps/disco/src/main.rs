//! Utilitário de Disco sobre os volumes locais do Windows.
#![windows_subsystem = "windows"]
mod erase;
mod ops;
mod storage;
mod ui;
mod volume;

use ::windows::Win32::{
    Foundation::*,
    UI::{Controls::WM_MOUSELEAVE, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};
use comum::{
    app2d::{self, *},
    *,
};
use erase::{Focus, Form, Outcome, Plan};
use ops::Op;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use volume::Volume;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Action {
    Select(usize),
    ToggleDisk(u32),
    View,
    Info,
    Manage,
    Task(Op),
    Refresh,
    Check,
    Open,
    Erase,
    Cancel,
    Continue,
    Field,
    Format,
    Choose(erase::Format),
    Commit,
    Shade,
}

#[derive(Default)]
struct App {
    volumes: Vec<Volume>,
    current: Option<usize>,
    restore_formatted: bool,
    scan: Option<Receiver<Result<Vec<Volume>, ()>>>,
    rescan: bool,
    form: Option<Form>,
    work: Option<Receiver<Outcome>>,
    cancel: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
    review_only: bool,
    review_arg: Option<String>,
    exit: Option<Outcome>,
    status: String,
    hits: Vec<(RectF, Action)>,
    hot: Option<Action>,
    pressed: Option<Action>,
    scroll: f32,
    max_scroll: f32,
    reveal: bool,

    flat: bool,
    collapsed: std::collections::BTreeSet<u32>,
    info: bool,
    manager: bool,
    initial: Option<u8>,
    diagnostic: Option<Volume>,
    badge: Option<(::windows::Win32::Graphics::Direct2D::ID2D1RenderTarget, ::windows::Win32::Graphics::Direct2D::ID2D1Bitmap)>,
    icon: Option<(::windows::Win32::Graphics::Direct2D::ID2D1RenderTarget, ::windows::Win32::Graphics::Direct2D::ID2D1Bitmap)>,
    fonts: Vec<::windows::Win32::Graphics::DirectWrite::IDWriteTextFormat>,
}

impl App {
    fn selected(&self) -> Option<&Volume> {
        self.current.and_then(|i| self.volumes.get(i))
    }
    fn finish_operation(&mut self, out: Outcome) {
        self.restore_formatted = out == Outcome::Done;
        self.status = tr(out.message());
    }
    fn replace_volumes(&mut self, volumes: Vec<Volume>) {
        let formatted = std::mem::take(&mut self.restore_formatted);
        self.current = self
            .initial
            .take()
            .and_then(|letter| volumes.iter().position(|v| v.letter == letter))
            .or_else(|| self.selected().filter(|_| formatted).and_then(|v| volume::formatted_partition(&volumes, v)))
            .or_else(|| volume::selection(&volumes, self.selected()));
        self.volumes = volumes;
    }
    fn busy(&self) -> bool {
        self.scan.is_some() || self.work.is_some()
    }
    fn hit(&self, x: f32, y: f32) -> Option<Action> {
        self.hits.iter().find(|(r, _)| in_rect(r, x, y)).map(|(_, a)| *a)
    }
    fn select(&mut self, i: usize) {
        if i < self.volumes.len() {
            if let Some(number) = self.volumes[i].disk {
                self.collapsed.remove(&number);
            }
            self.current = Some(i);
            self.reveal = true;
            self.status.clear();
        }
    }
}
static APP: Global<Option<App>> = Global::new(None);
fn app() -> &'static mut App {
    APP.get().as_mut().unwrap()
}

const SCAN_TIMER: usize = 0xD150;
fn refresh() {
    let a = app();
    a.form = None;
    a.info = false;
    a.manager = false;
    a.pressed = None;
    a.hot = None;
    a.hits.clear();
    if a.busy() {
        a.rescan = true;

        return;
    }
    a.rescan = false;
    let (tx, rx) = mpsc::channel();
    if unsafe { SetTimer(wnd(), SCAN_TIMER, 80, None) } == 0
        || std::thread::Builder::new()
            .name("WacOS-discos".into())
            .spawn(move || {
                let _ = tx.send(volume::scan());
            })
            .is_err()
    {
        unsafe {
            let _ = KillTimer(wnd(), SCAN_TIMER);
        }

        if a.review_only {
            return close_review(Outcome::Failed);
        }
        a.status = tr("Não foi possível consultar os discos.");
    } else {
        a.scan = Some(rx);
    }
    invalidate();
}

fn close_review(out: Outcome) {
    app().exit = Some(out);
    unsafe {
        let _ = DestroyWindow(wnd());
    }
}

fn scanned(volumes: Vec<Volume>) {
    app().replace_volumes(volumes);
    if let Some(old) = app().diagnostic.as_ref() {
        if app()
            .selected()
            .is_some_and(|v| !v.guid.is_empty() && old.guid == v.guid && old.disk == v.disk && old.letter == v.letter)
        {
            app().info = true;
        } else {
            app().diagnostic = None;
            app().status = tr("O volume mudou. Selecione-o novamente.");
        }
    }
    app().collapsed.clear();
    app().reveal = true;
    app().hits.clear();
    if let Some(arg) = app().review_arg.take() {
        let Some(plan) = Plan::from_review_arg(&arg, &app().volumes) else { return close_review(Outcome::Changed) };
        app().current = app().volumes.iter().position(|v| v.disk == plan.volume.disk && v.letter == plan.volume.letter);
        app().form = Some(Form::review(plan));
    } else if modo_foto() && tem_arg("--foto-particoes") {
        app().manager = true;
    } else if modo_foto() && tem_arg("--foto-socorros") {
        app().info = true;
        app().diagnostic = app().selected().cloned();
    } else if modo_foto() && tem_arg("--foto-letra") {
        app().form = app().selected().and_then(|v| Form::task(v, Op::Letter));
    } else if modo_foto() && tem_arg("--foto-apagar") {
        // Caminho estático, sem eventos de entrada, UAC, prova digitada ou operações.
        if let Some(mut f) = app().selected().and_then(|v| Form::new(v, tr("Sem nome"))) {
            if tem_arg("--foto-formatos") {
                f.menu = Some(f.plan.fs);
                f.focus = Focus::Format
            }
            if tem_arg("--foto-revisar") {
                if let Some(plan) = f.draft() {
                    f = Form::review(plan)
                }
            }
            app().form = Some(f);
        }
    }
}

fn finish_scan() {
    let Some(rx) = app().scan.as_ref() else { return };
    let result = match rx.try_recv() {
        Ok(v) => v,
        Err(TryRecvError::Disconnected) => Err(()),
        Err(TryRecvError::Empty) => return,
    };
    unsafe {
        let _ = KillTimer(wnd(), SCAN_TIMER);
    }
    app().scan = None;
    if app().rescan {
        refresh();
        return;
    }
    match result {
        Ok(volumes) => scanned(volumes),
        Err(_) if app().review_only => return close_review(Outcome::Changed),
        Err(_) => {
            app().volumes.clear();
            app().current = None;
            app().restore_formatted = false;
            app().status = tr("Não foi possível consultar os discos.");
        }
    }
    invalidate();
}

const WORK_TIMER: usize = 0xD151;
fn start_worker(review: bool, job: impl FnOnce() -> Outcome + Send + 'static) {
    if modo_foto() || app().busy() {
        return;
    }
    app().form = None;
    app().hits.clear();
    app().status = tr(if review {
        "Aguardando confirmação na janela de administrador…"
    } else {
        "Operação em andamento. Não desconecte o disco."
    });
    let (tx, rx) = mpsc::channel();
    if unsafe { SetTimer(wnd(), WORK_TIMER, 100, None) } == 0
        || std::thread::Builder::new()
            .name("WacOS-volume".into())
            .spawn(move || {
                let _ = tx.send(job());
            })
            .is_err()
    {
        unsafe {
            let _ = KillTimer(wnd(), WORK_TIMER);
        }
        app().cancel = None;
        if app().review_only {
            return close_review(Outcome::Failed);
        }
        app().status = tr(Outcome::Failed.message());
    } else {
        app().work = Some(rx)
    }
    invalidate();
}
fn finish_worker() {
    let Some(rx) = app().work.as_ref() else { return };
    let out = match rx.try_recv() {
        Ok(r) => r,
        Err(TryRecvError::Empty) => return,
        Err(_) => Outcome::Failed,
    };
    unsafe {
        let _ = KillTimer(wnd(), WORK_TIMER);
    }
    app().work = None;
    app().cancel = None;
    if app().review_only {
        return close_review(out);
    }
    app().finish_operation(out);
    refresh();
}
fn form_action(action: Action) {
    app().hits.clear();
    let Some(f) = app().form.as_mut() else { return };
    if f.menu.is_some() {
        if let Action::Choose(fs) = action {
            if erase::formats(&f.plan.volume).any(|x| x == fs) {
                f.plan.fs = fs;
            }
        }
        f.menu = None;
        f.focus = Focus::Format;
        invalidate();
        return;
    }
    match action {
        Action::Cancel => {
            if app().review_only {
                return close_review(Outcome::Cancelled);
            }
            app().form = None;
            app().status = tr(Outcome::Cancelled.message());
        }
        Action::Format if !f.reviewing && f.plan.op == Op::Format => {
            f.focus = Focus::Format;
            f.menu = Some(f.plan.fs)
        }
        Action::Field => f.focus = Focus::Input,
        Action::Continue if !f.reviewing => {
            if let Some(plan) = f.draft() {
                if erase::is_admin() {
                    app().form = Some(Form::review(plan))
                } else {
                    start_worker(true, move || erase::request_review(&plan));
                }
            }
        }
        Action::Commit => {
            if let Some(approved) = f.clone().approve(erase::is_admin(), modo_foto()) {
                app().cancel = Some(approved.cancel_token());
                #[cfg(not(test))]
                start_worker(false, move || storage::execute(approved));
            }
        }
        _ => (),
    }
    invalidate();
}
fn form_key(k: u16) {
    let ctrl = key_down(VK_CONTROL.0);
    let shift = key_down(VK_SHIFT.0);
    let Some(f) = app().form.as_mut() else { return };
    let vk = VIRTUAL_KEY(k);
    if let Some(fs) = f.menu {
        let options: Vec<_> = erase::formats(&f.plan.volume).collect();
        let i = options.iter().position(|x| *x == fs).unwrap_or(0);
        match vk {
            VK_ESCAPE | VK_TAB => return act(Action::Cancel),
            VK_RETURN | VK_SPACE => return act(Action::Choose(fs)),
            VK_UP => f.menu = options.get(i.saturating_sub(1)).copied(),
            VK_DOWN => f.menu = options.get((i + 1).min(options.len() - 1)).copied(),
            _ => (),
        }
        app().hot = None;
        invalidate();
        return;
    }
    if vk == VK_ESCAPE {
        return act(Action::Cancel);
    }
    if vk == VK_TAB {
        let list = if !f.reviewing && !f.plan.op.needs_value() {
            &[Focus::Cancel, Focus::Continue][..]
        } else if f.reviewing || f.plan.op != Op::Format {
            &[Focus::Input, Focus::Cancel, Focus::Continue][..]
        } else {
            &[Focus::Input, Focus::Format, Focus::Cancel, Focus::Continue][..]
        };
        let pos = list.iter().position(|x| *x == f.focus).unwrap_or(0);
        f.focus = list[(pos + if shift { list.len() - 1 } else { 1 }) % list.len()];
        f.high = None;
    } else if f.focus == Focus::Format && matches!(vk, VK_RETURN | VK_SPACE | VK_DOWN | VK_UP) {
        return act(Action::Format);
    } else if f.focus == Focus::Cancel && matches!(vk, VK_RETURN | VK_SPACE) {
        return act(Action::Cancel);
    } else if f.focus == Focus::Continue && matches!(vk, VK_RETURN | VK_SPACE) {
        return act(if f.reviewing { Action::Commit } else { Action::Continue });
    } else if f.focus == Focus::Input {
        let edit = &mut f.edit;
        match vk {
            VK_LEFT => edit.step(false, shift),
            VK_RIGHT => edit.step(true, shift),
            VK_HOME => edit.place(0, shift),
            VK_END => edit.place(edit.text.len(), shift),
            VK_BACK => edit.remove(false),
            VK_DELETE => edit.remove(true),
            _ if ctrl && k == b'A' as u16 => edit.select_all(),
            _ if ctrl && !f.reviewing && k == b'V' as u16 => {
                if let Some(s) = clipboard_get_text(wnd()) {
                    edit.replace(&s, 64)
                }
            }
            _ if ctrl && (k == b'C' as u16 || k == b'X' as u16) && !edit.range().is_empty() => {
                if clipboard_set_text(wnd(), &edit.text[edit.range()]) && k == b'X' as u16 {
                    edit.replace("", 64)
                }
            }
            _ => (),
        }
    }
    invalidate();
}

fn act(action: Action) {
    if app().busy() || modo_foto() {
        return;
    }
    app().pressed = None;
    app().hot = None;
    if app().info || app().manager {
        if let Action::Select(i) = action {
            if app().manager && app().volumes.get(i).is_some_and(|x| Some(x.disk) == app().selected().map(|d| d.disk)) {
                app().select(i);
                app().hits.clear();
                invalidate();
            }
            return;
        }
        if let Action::Task(op) = action {
            if app().review_only {
                return;
            }
            app().form = app().selected().and_then(|v| Form::task(v, op));
        }
        app().manager = false;
        app().info = false;
        app().diagnostic = None;
        app().hits.clear();
        invalidate();
        return;
    }
    if app().form.is_some() {
        form_action(action);
        return;
    }
    if app().review_only {
        return;
    }
    match action {
        Action::Manage => {
            app().manager = app().selected().is_some();
            app().hits.clear();
            app().status.clear();
        }
        Action::Check => {
            app().status.clear();
            app().diagnostic = app().selected().cloned();
            refresh();
        }
        Action::Info => {
            app().diagnostic = None;
            app().info = app().selected().is_some();
            app().hits.clear();
        }
        Action::View => unsafe {
            if let Ok(menu) = CreatePopupMenu() {
                let flat = app().flat;
                for (id, key) in [(1, "Mostrar todos os dispositivos"), (2, "Mostrar apenas volumes")] {
                    append_menu(menu, MF_STRING | if flat == (id == 2) { MF_CHECKED } else { MF_UNCHECKED }, id, &tr(key));
                }
                append_menu(menu, MF_STRING, 3, &tr("Atualizar"));
                let x = ui::width_side(size().width) + 12.;
                let p = to_screen(wnd(), (x * sc()) as i32, (ui::TOP * sc()) as i32);
                let selected = TrackPopupMenu(menu, TPM_RETURNCMD, p.x, p.y, 0, wnd(), None).0;
                let _ = DestroyMenu(menu);
                if selected == 3 {
                    act(Action::Refresh)
                } else if selected == 1 || selected == 2 {
                    app().flat = selected == 2;
                    app().collapsed.clear();
                    app().reveal = true;
                    app().hits.clear();
                }
            }
        },
        Action::ToggleDisk(number) => {
            if !app().collapsed.remove(&number) {
                app().collapsed.insert(number);
            }
            app().hits.clear();
        }
        Action::Refresh => {
            app().status.clear();
            refresh();
        }
        Action::Select(i) => app().select(i),
        Action::Open => {
            if let Some(d) = app().selected().filter(|v| v.ready()).cloned() {
                let root = d.root();
                let finder = exe_dir().join(nomes::EXE_FINDER);
                if !(finder.is_file() && shell_open(&finder.to_string_lossy(), Some(&root))) && !shell_open(&root, None) {
                    app().status = tr("Não foi possível abrir o volume.");
                }
            }
        }
        Action::Erase => {
            app().form = app().selected().and_then(|v| Form::new(v, tr("Sem nome")));
            app().hits.clear();
        }
        _ => (),
    }
    invalidate();
}

fn key(k: u16) {
    if app().busy() || modo_foto() {
        return;
    }
    if app().info || app().manager {
        if matches!(VIRTUAL_KEY(k), VK_ESCAPE | VK_RETURN | VK_SPACE) {
            act(Action::Cancel);
        }
        return;
    }
    if app().form.is_some() {
        form_key(k);
        return;
    }
    if app().review_only {
        return;
    }
    let ctrl = key_down(VK_CONTROL.0);
    let i = app().current.unwrap_or(0);
    match VIRTUAL_KEY(k) {
        VK_UP => act(Action::Select(i.saturating_sub(1))),
        VK_DOWN => act(Action::Select(i + 1)),
        VK_HOME => act(Action::Select(0)),
        VK_END => act(Action::Select(app().volumes.len().saturating_sub(1))),
        VK_F5 => act(Action::Refresh),
        _ if ctrl && k == b'P' as u16 => act(Action::Manage),
        VK_RETURN => act(Action::Open),
        VK_DELETE => act(Action::Erase),
        _ if ctrl && k == b'I' as u16 => act(Action::Info),
        _ if ctrl && k == b'R' as u16 => act(Action::Refresh),
        _ if ctrl && k == b'W' as u16 => unsafe {
            let _ = DestroyWindow(wnd());
        },
        _ => (),
    }
}

extern "system" fn proc_(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        match m {
            WM_PAINT => return wm_paint(h, ui::paint),
            WM_ERASEBKGND => return LRESULT(1),
            WM_SIZE => {
                on_size(l);
                app().hits.clear();
                if !wnd().0.is_null() {
                    invalidate();
                }
            }
            WM_DPICHANGED => on_dpi(w, l),
            WM_GETMINMAXINFO => {
                let k = ::windows::Win32::UI::HiDpi::GetDpiForWindow(h).max(96) as f32 / 96.;
                let info = &mut *(l.0 as *mut MINMAXINFO);
                info.ptMinTrackSize = POINT { x: (730. * k) as i32, y: (478. * k) as i32 };
            }
            WM_SETTINGCHANGE => invalidate(),
            WM_KILLFOCUS => {
                if let Some(f) = app().form.as_mut() {
                    f.menu = None;
                    if f.reviewing {
                        f.edit = erase::Edit::default();
                        f.focus = Focus::Input;
                    }
                    app().hits.clear();
                    invalidate();
                }
            }
            WM_DEVICECHANGE if matches!(w.0 as u32, DBT_DEVICEARRIVAL | DBT_DEVICEREMOVECOMPLETE) => {
                app().diagnostic = None;
                if let Some(c) = &app().cancel {
                    c.store(true, std::sync::atomic::Ordering::SeqCst);
                }
                if app().work.is_some() {
                    return LRESULT(1);
                }
                if app().review_only {
                    close_review(Outcome::Changed);
                    return LRESULT(1);
                }
                if app().form.is_some() {
                    app().status = tr("O volume mudou. Selecione-o novamente.");
                }
                refresh();
                return LRESULT(1);
            }
            WM_TIMER if w.0 == WORK_TIMER => finish_worker(),
            WM_CHAR if !modo_foto() && !app().busy() && !key_down(VK_CONTROL.0) => {
                if let Some(f) = app().form.as_mut() {
                    f.character(w.0 as u16);
                    invalidate();
                }
            }
            WM_TIMER if w.0 == SCAN_TIMER => finish_scan(),
            WM_MOUSEWHEEL if app().form.is_none() && !app().info && !app().manager => {
                app().scroll = (app().scroll - wheel_delta(w) * 42. / 120.).clamp(0., app().max_scroll);
                app().hits.clear();
                invalidate();
            }
            WM_MOUSEMOVE | WM_LBUTTONDOWN | WM_LBUTTONUP => {
                let hit = app().hit(get_x_lparam(l) as f32 / sc(), get_y_lparam(l) as f32 / sc());
                if hit == Some(Action::Field) || app().pressed == Some(Action::Field) {
                    let _ = SetCursor(LoadCursorW(None, IDC_IBEAM).unwrap_or_default());
                    if !modo_foto() && (m == WM_LBUTTONDOWN || m == WM_MOUSEMOVE && app().pressed == Some(Action::Field)) {
                        ui::place_cursor(get_x_lparam(l) as f32 / sc(), m == WM_MOUSEMOVE || key_down(VK_SHIFT.0));
                        invalidate();
                    }
                }
                if m == WM_MOUSEMOVE && app().hot != hit {
                    let mut track = TRACKMOUSEEVENT {
                        cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: h,
                        ..Default::default()
                    };
                    let _ = TrackMouseEvent(&mut track);
                    app().hot = hit;
                    invalidate();
                } else if m == WM_LBUTTONDOWN && hit.is_some() {
                    SetCapture(h);
                    app().pressed = hit;
                    invalidate();
                } else if m == WM_LBUTTONUP {
                    let pressed = app().pressed.take();
                    if pressed.is_some() {
                        let _ = ReleaseCapture();
                    }
                    if let Some(action) = hit.filter(|a| Some(*a) == pressed) {
                        act(action);
                    }
                    invalidate();
                }
            }
            WM_CAPTURECHANGED => {
                app().pressed = None;
                invalidate();
            }
            WM_MOUSELEAVE => {
                app().hot = None;
                invalidate();
            }
            WM_KEYDOWN
                if l.0 & (1 << 30) == 0
                    || matches!(VIRTUAL_KEY(w.0 as u16), VK_UP | VK_DOWN | VK_LEFT | VK_RIGHT | VK_BACK | VK_DELETE) =>
            {
                key(w.0 as u16)
            }
            WM_CLOSE if app().work.is_some() => (),
            WM_DESTROY => {
                let _ = KillTimer(h, SCAN_TIMER);
                let _ = KillTimer(h, WORK_TIMER);
                PostQuitMessage(app().exit.unwrap_or(Outcome::Cancelled) as i32);
            }
            _ => return DefWindowProcW(h, m, w, l),
        }
        LRESULT(0)
    }
}

fn main() {
    if !app2d::init() {
        std::process::exit(1);
    }
    // Aceitar apenas uma letra. O argumento seleciona um volume, nunca executa ações.
    let initial = arg_valor("--volume").and_then(|v| {
        let b = v.as_bytes();
        (b.len() == 1 && b[0].is_ascii_alphabetic()).then(|| b[0].to_ascii_uppercase())
    });
    let review_arg = arg_valor("--revisar");
    let review_only = review_arg.is_some();
    if review_only && (!erase::is_admin() || modo_foto()) {
        std::process::exit(Outcome::Protected as i32);
    }
    *APP.get() = Some(App { initial, review_only, review_arg, ..Default::default() });
    ui::fonts();
    ao_trocar_tema(ui::fonts);
    set_bar_sempre();
    set_bar_wanted(ui::TOP);
    let Some(h) = create_main("WacOSDiskUtilityWindow", &tr("Utilitário de Disco"), proc_, 1110, 675) else {
        std::process::exit(1)
    };
    refresh();
    foto_aguardar(|| app().busy());
    show(h, SW_SHOWNORMAL);
    // O loop comum devolve zero inclusive quando WM_QUIT tem outro código.
    let code = run();
    std::process::exit(app().exit.map_or(code, |result| result as i32));
}
