use std::io::{self, Write};

pub fn setup() {
    #[cfg(windows)]
    unsafe {
        windows_sys::Win32::System::Console::SetConsoleOutputCP(65001);
        windows_sys::Win32::System::Console::SetConsoleCP(65001);
        let handle = windows_sys::Win32::System::Console::GetStdHandle(
            windows_sys::Win32::System::Console::STD_OUTPUT_HANDLE,
        );
        let mut mode = 0u32;
        if windows_sys::Win32::System::Console::GetConsoleMode(handle, &mut mode) != 0 {
            let _ = windows_sys::Win32::System::Console::SetConsoleMode(
                handle,
                mode | windows_sys::Win32::System::Console::ENABLE_VIRTUAL_TERMINAL_PROCESSING,
            );
        }
    }
}

pub fn read_line(prompt: &str) -> String {
    print!("{prompt}");
    let _ = io::stdout().flush();
    let mut s = String::new();
    match io::stdin().read_line(&mut s) {
        Ok(0) => String::new(),
        Ok(_) => s.trim_end_matches(['\r', '\n']).trim().to_string(),
        Err(_) => String::new(),
    }
}

pub fn pause_enter(msg: &str) {
    let _ = read_line(msg);
}

pub fn display_width(s: &str) -> usize {
    let mut w = 0usize;
    for ch in s.chars() {
        let c = ch as u32;
        let wide = (0x1100..=0x115F).contains(&c)
            || (0x2E80..=0xA4CF).contains(&c)
            || (0xAC00..=0xD7A3).contains(&c)
            || (0xF900..=0xFAFF).contains(&c)
            || (0xFE30..=0xFE4F).contains(&c)
            || (0xFF00..=0xFF60).contains(&c)
            || (0xFFE0..=0xFFE6).contains(&c);
        w += if wide { 2 } else { 1 };
    }
    w
}

pub fn banner(title: &str) {
    let corner = "口";
    let inner = 44usize;
    let blank = format!(
        "{corner}{}{corner}",
        "=".repeat(46 - 2 * display_width(corner))
    );
    let side = format!("={}=", " ".repeat(inner));
    let pad = inner.saturating_sub(display_width(title));
    let left = pad / 2;
    let mid = format!("={}{}{}=", " ".repeat(left), title, " ".repeat(pad - left));
    println!("\x1b[36m{blank}\x1b[0m");
    println!("\x1b[36m{side}\x1b[0m");
    println!("\x1b[36m{side}\x1b[0m");
    println!("\x1b[36m{mid}\x1b[0m");
    println!("\x1b[36m{side}\x1b[0m");
    println!("\x1b[36m{side}\x1b[0m");
    println!("\x1b[36m{blank}\x1b[0m");
}

pub fn info(msg: &str) {
    println!("\x1b[36m{msg}\x1b[0m");
}
pub fn ok(msg: &str) {
    println!("\x1b[32m{msg}\x1b[0m");
}
pub fn warn(msg: &str) {
    println!("\x1b[33m{msg}\x1b[0m");
}
pub fn err(msg: &str) {
    println!("\x1b[31m{msg}\x1b[0m");
}
