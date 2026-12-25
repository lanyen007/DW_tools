use crate::console;
use crate::manifest::{self, sha256_file};
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::Path;
use std::time::Duration;

const ALLOWED_HOST_SUFFIXES: &[&str] = &[
    "github.com",
    "githubusercontent.com",
    "github.io",
    "lanyen.de",
    "ricoh.com",
    "fujifilm.com",
    "mediafire.com",
    "google.com",
    "googleusercontent.com",
    "gvt1.com",
    "dropbox.com",
    "dropboxusercontent.com",
    "mega.nz",
    "blogspot.com",
];

pub fn host_allowed(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://").or_else(|| url.strip_prefix("http://")) else {
        return false;
    };
    let host = rest.split('/').next().unwrap_or("").split(':').next().unwrap_or("");
    let host = host.to_ascii_lowercase();
    ALLOWED_HOST_SUFFIXES
        .iter()
        .any(|suf| host == *suf || host.ends_with(&format!(".{suf}")))
}

fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(20))
        .timeout_read(Duration::from_secs(120))
        .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) lanyen-offline")
        .redirects(8)
        .build()
}

pub fn download_with_resume(
    url: &str,
    dest: &Path,
    expect_sha: Option<&str>,
    expect_size: Option<u64>,
) -> Result<(), String> {
    if !host_allowed(url) {
        return Err(format!("下載來源不在允許清單：{url}"));
    }
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    if dest.is_file() {
        if let (Some(sz), Ok(meta)) = (expect_size, fs::metadata(dest)) {
            if meta.len() == sz {
                if let Some(h) = expect_sha {
                    if sha256_file(dest)? == h.to_ascii_lowercase() {
                        return Ok(());
                    }
                } else {
                    return Ok(());
                }
            }
        } else if expect_sha.is_some() {
            if let Some(h) = expect_sha {
                if sha256_file(dest)? == h.to_ascii_lowercase() {
                    return Ok(());
                }
            }
        }
    }

    let partial = manifest::partial_path(dest);
    let mut attempt = 0;
    let mut last_err = String::new();
    while attempt < 4 {
        attempt += 1;
        match download_once(url, &partial, dest, expect_sha, expect_size) {
            Ok(()) => return Ok(()),
            Err(e) => {
                last_err = e;
                console::warn(&format!("下載失敗（第 {attempt} 次）：{last_err}"));
                std::thread::sleep(Duration::from_secs(attempt as u64));
            }
        }
    }
    let _ = fs::remove_file(&partial);
    Err(last_err)
}

fn download_once(
    url: &str,
    partial: &Path,
    dest: &Path,
    expect_sha: Option<&str>,
    expect_size: Option<u64>,
) -> Result<(), String> {
    let existing = fs::metadata(partial).map(|m| m.len()).unwrap_or(0);
    let mut req = agent().get(url);
    if existing > 0 {
        req = req.set("Range", &format!("bytes={existing}-"));
    }
    let resp = req.call().map_err(|e| e.to_string())?;
    let status = resp.status();
    let resume = status == 206 && existing > 0;
    if status != 200 && status != 206 {
        return Err(format!("HTTP {status}"));
    }
    let total = resp
        .header("Content-Length")
        .and_then(|s| s.parse::<u64>().ok())
        .map(|n| if resume { n + existing } else { n });
    let mut reader = resp.into_reader();
    let mut file = if resume {
        OpenOptions::new().append(true).open(partial).map_err(|e| e.to_string())?
    } else {
        File::create(partial).map_err(|e| e.to_string())?
    };
    let mut buf = [0u8; 64 * 1024];
    let mut written = if resume { existing } else { 0 };
    loop {
        let n = reader.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        file.write_all(&buf[..n]).map_err(|e| e.to_string())?;
        written += n as u64;
        if let Some(t) = total {
            if t > 0 {
                print!("\r  進度 {written}/{t} ({:.0}%)   ", (written as f64) * 100.0 / t as f64);
                let _ = std::io::stdout().flush();
            }
        } else if written % (1024 * 1024) < 65536 {
            print!("\r  已下載 {written} bytes   ");
            let _ = std::io::stdout().flush();
        }
    }
    println!();
    file.sync_all().ok();
    drop(file);
    if let Some(sz) = expect_size {
        let got = fs::metadata(partial).map_err(|e| e.to_string())?.len();
        if got != sz {
            return Err(format!("大小不符：期望 {sz} 實際 {got}"));
        }
    }
    if let Some(h) = expect_sha {
        let got = sha256_file(partial)?;
        if got != h.to_ascii_lowercase() {
            let _ = fs::remove_file(partial);
            return Err(format!("SHA-256 不符：期望 {h} 實際 {got}"));
        }
    }
    if dest.exists() {
        fs::remove_file(dest).ok();
    }
    fs::rename(partial, dest).map_err(|e| e.to_string())?;
    Ok(())
}

pub fn fetch_text(url: &str) -> Result<String, String> {
    if !host_allowed(url) {
        return Err(format!("下載來源不在允許清單：{url}"));
    }
    agent()
        .get(url)
        .call()
        .map_err(|e| e.to_string())?
        .into_string()
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allow_known_sources_only() {
        assert!(host_allowed("https://github.com/lanyen007/FLGPQT/releases/download/x/a.zip"));
        assert!(host_allowed("https://support.ricoh.com/foo.exe"));
        assert!(host_allowed("https://lanyen.de/counter/ricoh/v2/a.exe"));
        assert!(!host_allowed("https://evil.example/a.exe"));
        assert!(!host_allowed("ftp://github.com/a"));
    }
}
