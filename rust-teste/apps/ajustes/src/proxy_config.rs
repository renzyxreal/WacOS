use std::{ffi::c_void, mem::size_of, ptr::null_mut};

pub const MANUAL: u32 = 2;
pub const SCRIPT: u32 = 4;
pub const DISCOVER: u32 = 8;

#[repr(C)]
union Value { number: u32, text: *mut u16, time: [u32; 2] }
#[repr(C)]
struct OptionValue { kind: u32, value: Value }
#[repr(C)]
struct Options { size: u32, connection: *mut u16, count: u32, error: u32, options: *mut OptionValue }

#[link(name = "wininet")]
extern "system" {
    fn InternetQueryOptionW(handle: *mut c_void, option: u32, buffer: *mut c_void, size: *mut u32) -> i32;
    fn InternetSetOptionW(handle: *mut c_void, option: u32, buffer: *mut c_void, size: u32) -> i32;
}
#[link(name = "kernel32")]
extern "system" { fn GlobalFree(memory: *mut c_void) -> *mut c_void; }

#[derive(Clone, Default, Debug, PartialEq)]
pub struct Config { pub flags: u32, pub server: String, pub bypass: String, pub script: String }

fn list(options: &mut [OptionValue]) -> Options {
    Options { size: size_of::<Options>() as u32, connection: null_mut(), count: options.len() as u32, error: 0, options: options.as_mut_ptr() }
}
unsafe fn take_string(p: *mut u16) -> String {
    if p.is_null() { return String::new(); }
    let mut n = 0;
    while *p.add(n) != 0 { n += 1; }
    let text = String::from_utf16_lossy(std::slice::from_raw_parts(p, n));
    GlobalFree(p.cast());
    text
}
impl Config {
    pub fn read() -> Result<Self, std::io::Error> {
        unsafe {
            let mut options = [10, 2, 3, 4].map(|kind| OptionValue { kind, value: Value { time: [0; 2] } });
            let mut data = list(&mut options);
            let mut size = data.size;
            if InternetQueryOptionW(null_mut(), 75, (&mut data as *mut Options).cast(), &mut size) == 0 {
                let error = std::io::Error::last_os_error();
                for option in &options[1..] { take_string(option.value.text); }
                return Err(error);
            }
            Ok(Self { flags: options[0].value.number, server: take_string(options[1].value.text), bypass: take_string(options[2].value.text), script: take_string(options[3].value.text) })
        }
    }
    pub fn enabled(&self, flag: u32) -> bool { self.flags & flag != 0 }
    pub fn enable(&mut self, flag: u32, on: bool) {
        self.flags = (self.flags & !flag) | if on { flag } else { 0 } | 1;
    }
    pub fn valid(&self) -> bool {
        ![&self.server, &self.bypass, &self.script].iter().any(|s| s.chars().any(char::is_control))
            && (!self.enabled(MANUAL) || !self.server.trim().is_empty())
            && (!self.enabled(SCRIPT) || valid_url(&self.script))
    }
    pub fn save(&self) -> Result<(), std::io::Error> {
        if !self.valid() { return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, "Invalid proxy configuration")); }
        unsafe {
            let text = [&self.server, &self.bypass, &self.script].map(|s| s.encode_utf16().chain(Some(0)).collect::<Vec<_>>());
            let mut options = [
                OptionValue { kind: 1, value: Value { number: self.flags } },
                OptionValue { kind: 2, value: Value { text: text[0].as_ptr() as *mut u16 } },
                OptionValue { kind: 3, value: Value { text: text[1].as_ptr() as *mut u16 } },
                OptionValue { kind: 4, value: Value { text: text[2].as_ptr() as *mut u16 } },
            ];
            let mut data = list(&mut options);
            if InternetSetOptionW(null_mut(), 75, (&mut data as *mut Options).cast(), data.size) == 0 { return Err(std::io::Error::last_os_error()); }
            InternetSetOptionW(null_mut(), 39, null_mut(), 0);
            InternetSetOptionW(null_mut(), 37, null_mut(), 0);
            Ok(())
        }
    }
}
fn valid_url(text: &str) -> bool {
    let Some(host) = text.strip_prefix("https://").or_else(|| text.strip_prefix("http://")) else { return false };
    !host.split('/').next().unwrap_or_default().is_empty() && !text.chars().any(char::is_whitespace)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn independent_proxy_modes() {
        let mut c = Config { flags: 1 | DISCOVER | SCRIPT, script: "https://example.org/proxy.pac".into(), ..Default::default() };
        c.enable(MANUAL, true);
        assert!(!c.valid());
        c.server = "127.0.0.1:8080".into();
        assert!(c.valid());
        c.enable(MANUAL, false);
        assert!(c.enabled(SCRIPT) && c.enabled(DISCOVER));
        c.script = "file:///tmp/proxy.pac".into();
        assert!(!c.valid());
    }
    #[test]
    #[ignore = "reads the current user's proxy configuration without changing it"]
    fn read_system_proxy() { assert!(Config::read().is_ok()); }
}
