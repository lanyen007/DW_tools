use crate::paths;
use std::fs::OpenOptions;
use std::io::Write;

pub fn log(msg: &str) {
    let path = paths::log_path();
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(path) {
        let ts = chrono::Local::now().format("%Y-%m-%d %H:%M:%S");
        let _ = writeln!(f, "{ts} {msg}");
    }
}

pub fn redact(msg: &str) -> String {
    let mut out = msg.to_string();
    for key in ["password", "passwd", "pass=", "密碼"] {
        if out.to_ascii_lowercase().contains(key) || out.contains("密碼") {
            // Keep the key, drop the rest of that line fragment.
            if let Some(idx) = out.to_ascii_lowercase().find("pass") {
                out.replace_range(idx.., "pass=***");
                break;
            }
        }
    }
    out
}
