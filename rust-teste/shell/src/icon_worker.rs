use std::io::{BufReader, BufWriter, Error, ErrorKind, Read, Result, Write};
use std::os::windows::process::CommandExt;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use comum::windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
use comum::windows::Win32::System::Threading::GetCurrentThreadId;

use crate::ui::{self, Img};

pub const FLAG: &str = "--icon-worker";
pub const BY_NAME: u8 = 1;
pub const BY_ID_LIST: u8 = 2;
const IDLE_LIMIT: Duration = Duration::from_secs(30);
const REAP_EVERY: Duration = Duration::from_secs(5);
const MAX_SIDE: u32 = 4096;
const MAX_PAYLOAD: usize = 1 << 20;
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

struct Worker {
    child: Child,
    input: BufWriter<ChildStdin>,
    output: BufReader<ChildStdout>,
    used: Instant,
}

static WORKER: Mutex<Option<Worker>> = Mutex::new(None);
static REAPING: AtomicBool = AtomicBool::new(false);
static UI_THREAD: AtomicU32 = AtomicU32::new(0);

pub fn mark_ui_thread() {
    UI_THREAD.store(unsafe { GetCurrentThreadId() }, Ordering::Relaxed);
}

pub fn usable() -> bool {
    let ui_thread = UI_THREAD.load(Ordering::Relaxed);
    ui_thread != 0 && ui_thread != unsafe { GetCurrentThreadId() } && crate::shell::setting("icon_worker", "1") != "0"
}

fn spawn() -> Result<Worker> {
    let mut child = Command::new(std::env::current_exe()?).arg(FLAG).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).creation_flags(CREATE_NO_WINDOW).spawn()?;
    let pipes = child.stdin.take().zip(child.stdout.take());
    let Some((stdin, stdout)) = pipes else {
        let _ = child.kill();
        let _ = child.wait();
        return Err(Error::new(ErrorKind::BrokenPipe, "icon worker pipes"));
    };
    Ok(Worker { child, input: BufWriter::new(stdin), output: BufReader::new(stdout), used: Instant::now() })
}

fn retire(mut worker: Worker) {
    let _ = worker.child.kill();
    let _ = worker.child.wait();
}

fn exchange(worker: &mut Worker, kind: u8, payload: &[u8], px: i32, icon_only: bool) -> Result<Option<Img>> {
    worker.input.write_all(&[kind, icon_only as u8])?;
    worker.input.write_all(&px.to_le_bytes())?;
    worker.input.write_all(&(payload.len() as u32).to_le_bytes())?;
    worker.input.write_all(payload)?;
    worker.input.flush()?;
    let mut head = [0u8; 8];
    worker.output.read_exact(&mut head)?;
    let w = u32::from_le_bytes([head[0], head[1], head[2], head[3]]);
    let h = u32::from_le_bytes([head[4], head[5], head[6], head[7]]);
    if w == 0 || h == 0 {
        return Ok(None);
    }
    if w > MAX_SIDE || h > MAX_SIDE {
        return Err(Error::new(ErrorKind::InvalidData, "icon worker size"));
    }
    let mut px = vec![0u8; (w * h * 4) as usize];
    worker.output.read_exact(&mut px)?;
    Ok(Some(Img { w, h, px }))
}

fn reap() {
    loop {
        std::thread::sleep(REAP_EVERY);
        let mut slot = WORKER.lock().unwrap_or_else(|e| e.into_inner());
        match slot.as_ref() {
            Some(worker) if worker.used.elapsed() < IDLE_LIMIT => continue,
            _ => {}
        }
        if let Some(worker) = slot.take() {
            retire(worker);
        }
        REAPING.store(false, Ordering::Relaxed);
        return;
    }
}

pub fn fetch(kind: u8, payload: &[u8], px: i32, icon_only: bool) -> Option<Option<Img>> {
    if payload.len() > MAX_PAYLOAD {
        return None;
    }
    let mut slot = WORKER.lock().unwrap_or_else(|e| e.into_inner());
    for _ in 0..2 {
        if slot.is_none() {
            *slot = Some(spawn().ok()?);
        }
        let worker = slot.as_mut()?;
        match exchange(worker, kind, payload, px, icon_only) {
            Ok(found) => {
                worker.used = Instant::now();
                if !REAPING.swap(true, Ordering::Relaxed) {
                    std::thread::spawn(reap);
                }
                return Some(found);
            }
            Err(_) => {
                if let Some(broken) = slot.take() {
                    retire(broken);
                }
            }
        }
    }
    None
}

fn serve(input: &mut impl Read, output: &mut impl Write) -> Result<()> {
    loop {
        let mut head = [0u8; 10];
        input.read_exact(&mut head)?;
        let (kind, icon_only) = (head[0], head[1] != 0);
        let px = i32::from_le_bytes([head[2], head[3], head[4], head[5]]);
        let len = u32::from_le_bytes([head[6], head[7], head[8], head[9]]) as usize;
        if len > MAX_PAYLOAD {
            return Err(Error::new(ErrorKind::InvalidData, "icon worker payload"));
        }
        let mut payload = vec![0u8; len];
        input.read_exact(&mut payload)?;
        let found = match kind {
            BY_NAME => String::from_utf8(payload).ok().and_then(|name| ui::shell_image_local(&name, px, icon_only)),
            BY_ID_LIST => ui::shell_image_id_local(&payload, px),
            _ => None,
        };
        let found = found.filter(|i| i.w > 0 && i.h > 0 && i.w <= MAX_SIDE && i.h <= MAX_SIDE && i.px.len() == (i.w * i.h * 4) as usize);
        match found {
            Some(img) => {
                output.write_all(&img.w.to_le_bytes())?;
                output.write_all(&img.h.to_le_bytes())?;
                output.write_all(&img.px)?;
            }
            None => output.write_all(&[0u8; 8])?,
        }
        output.flush()?;
    }
}

pub fn run() -> i32 {
    crate::shell::load_settings();
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }
    let mut input = BufReader::new(std::io::stdin().lock());
    let mut output = BufWriter::new(std::io::stdout().lock());
    match serve(&mut input, &mut output) {
        Err(e) if e.kind() != ErrorKind::UnexpectedEof => 1,
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(kind: u8, payload: &[u8], px: i32) -> Vec<u8> {
        let mut bytes = vec![kind, 1];
        bytes.extend_from_slice(&px.to_le_bytes());
        bytes.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        bytes.extend_from_slice(payload);
        bytes
    }

    #[test]
    fn serve_answers_unknown_requests_with_an_empty_image_and_stops_at_eof() {
        let mut input = std::io::Cursor::new([request(9, b"x", 64), request(BY_ID_LIST, b"", 64)].concat());
        let mut output = Vec::new();
        let end = serve(&mut input, &mut output).unwrap_err();
        assert_eq!(end.kind(), ErrorKind::UnexpectedEof);
        assert_eq!(output, vec![0u8; 16]);
    }

    #[test]
    fn serve_rejects_oversized_payloads() {
        let mut head = vec![BY_NAME, 0];
        head.extend_from_slice(&64i32.to_le_bytes());
        head.extend_from_slice(&((MAX_PAYLOAD as u32) + 1).to_le_bytes());
        let mut output = Vec::new();
        let end = serve(&mut std::io::Cursor::new(head), &mut output).unwrap_err();
        assert_eq!(end.kind(), ErrorKind::InvalidData);
        assert!(output.is_empty());
    }
}
