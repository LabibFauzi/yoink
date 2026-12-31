use std::io::{IsTerminal, Write};
use std::sync::OnceLock;

static COLOR: OnceLock<bool> = OnceLock::new();

pub fn init() {
    let tty = std::io::stdout().is_terminal() && enable_ansi();
    let _ = COLOR.set(tty && std::env::var_os("NO_COLOR").is_none());
}

/// Konsol Windows lama harus diminta dulu agar mengerti kode ANSI.
#[cfg(windows)]
fn enable_ansi() -> bool {
    use std::os::windows::io::AsRawHandle;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetConsoleMode(handle: *mut std::ffi::c_void, mode: *mut u32) -> i32;
        fn SetConsoleMode(handle: *mut std::ffi::c_void, mode: u32) -> i32;
    }
    const VIRTUAL_TERMINAL: u32 = 0x0004;
    let handle = std::io::stdout().as_raw_handle();
    let mut mode = 0;
    // SAFETY: handle milik stdout proses ini dan `mode` adalah penunjuk yang sah.
    unsafe {
        GetConsoleMode(handle, &mut mode) != 0
            && SetConsoleMode(handle, mode | VIRTUAL_TERMINAL) != 0
    }
}

#[cfg(not(windows))]
fn enable_ansi() -> bool {
    true
}

fn paint(code: &str, s: &str) -> String {
    if *COLOR.get().unwrap_or(&false) {
        format!("\x1b[{code}m{s}\x1b[0m")
    } else {
        s.to_string()
    }
}

pub fn bold(s: &str) -> String {
    paint("1", s)
}

pub fn dim(s: &str) -> String {
    paint("2", s)
}

pub fn success(s: &str) {
    println!("{} {s}", paint("32", "✓"));
}

pub fn warn(s: &str) {
    eprintln!("{} {s}", paint("33", "!"));
}

pub fn error(s: &str) {
    eprintln!("{} {s}", paint("31", "✗"));
}

/// Satu baris status yang ditimpa terus; diam bila output bukan terminal.
#[derive(Default)]
pub struct Status {
    width: usize,
}

impl Status {
    pub fn show(&mut self, line: &str) {
        if !std::io::stdout().is_terminal() {
            return;
        }
        let len = line.chars().count();
        print!("\r{line}{}", " ".repeat(self.width.saturating_sub(len)));
        let _ = std::io::stdout().flush();
        self.width = len;
    }

    pub fn clear(&mut self) {
        if self.width > 0 {
            print!("\r{}\r", " ".repeat(self.width));
            let _ = std::io::stdout().flush();
            self.width = 0;
        }
    }
}

pub fn size(bytes: f64) -> String {
    let mut value = bytes;
    for unit in ["B", "KB", "MB"] {
        if value < 1024.0 {
            return if unit == "B" { format!("{value:.0} B") } else { format!("{value:.1} {unit}") };
        }
        value /= 1024.0;
    }
    format!("{value:.2} GB")
}

pub fn bar(done: f64, total: f64) -> String {
    const WIDTH: usize = 24;
    let ratio = (done / total).clamp(0.0, 1.0);
    let filled = (ratio * WIDTH as f64) as usize;
    format!("{}{} {:>3.0}%", "█".repeat(filled), "░".repeat(WIDTH - filled), (ratio * 100.0).floor())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_sizes() {
        assert_eq!(size(512.0), "512 B");
        assert_eq!(size(1536.0), "1.5 KB");
        assert_eq!(size(3.0 * 1024.0 * 1024.0 * 1024.0), "3.00 GB");
    }

    #[test]
    fn bar_stays_in_range() {
        assert!(bar(5.0, 10.0).ends_with(" 50%"));
        assert!(bar(20.0, 10.0).ends_with("100%"));
    }
}
