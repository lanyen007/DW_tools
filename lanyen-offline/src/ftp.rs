use crate::console;
use crate::ipv4;
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

#[derive(Clone)]
pub struct FtpConfig {
    pub root: PathBuf,
    pub user: String,
    pub pass: String,
    pub anonymous: bool,
    pub port: u16,
    pub pasv_start: u16,
    pub pasv_end: u16,
    pub advertise_ip: String,
}

pub fn resolve_ftp_path(root: &Path, cwd: &str, target: &str) -> Option<(PathBuf, String)> {
    let mut target = if target.trim().is_empty() {
        ".".to_string()
    } else {
        target.replace('\\', "/")
    };
    let rel = if target.starts_with('/') {
        target.trim_start_matches('/').to_string()
    } else {
        let base = cwd.trim_matches('/');
        if base.is_empty() {
            target.clone()
        } else {
            format!("{base}/{target}")
        }
    };
    let mut parts = Vec::new();
    for p in rel.split('/') {
        if p.is_empty() || p == "." {
            continue;
        }
        if p == ".." {
            parts.pop();
            continue;
        }
        if p.contains(['<', '>', ':', '"', '|', '?', '*']) {
            continue;
        }
        parts.push(p.to_string());
    }
    let full = if parts.is_empty() {
        root.to_path_buf()
    } else {
        let mut p = root.to_path_buf();
        for part in &parts {
            p.push(part);
        }
        p
    };
    let root_full = fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
    let resolved = if full.exists() {
        fs::canonicalize(&full).unwrap_or(full.clone())
    } else {
        full.clone()
    };
    let root_s = root_full.to_string_lossy().to_ascii_lowercase();
    let res_s = resolved.to_string_lossy().to_ascii_lowercase();
    if !res_s.starts_with(&root_s) && resolved != root_full {
        // allow not-yet-created files under root
        let parent = full.parent().unwrap_or(root);
        let parent_c = fs::canonicalize(parent).unwrap_or_else(|_| parent.to_path_buf());
        if !parent_c
            .to_string_lossy()
            .to_ascii_lowercase()
            .starts_with(&root_s)
        {
            return None;
        }
    }
    let virtual_path = if parts.is_empty() {
        "/".into()
    } else {
        format!("/{}", parts.join("/"))
    };
    Some((full, virtual_path))
}

fn reply(stream: &mut TcpStream, msg: &str) {
    let _ = write!(stream, "{msg}\r\n");
    let _ = stream.flush();
}

fn handle_client(mut stream: TcpStream, cfg: FtpConfig) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(120)));
    reply(&mut stream, "220 lanyen Simple FTP ready.");
    let mut reader = BufReader::new(stream.try_clone().unwrap());
    let mut authed = false;
    let mut user = String::new();
    let mut cwd = "/".to_string();
    let mut pasv: Option<TcpListener> = None;
    loop {
        let mut line = String::new();
        match reader.read_line(&mut line) {
            Ok(0) => break,
            Ok(_) => {}
            Err(_) => break,
        }
        let line = line.trim_end();
        if line.is_empty() {
            continue;
        }
        let (cmd, arg) = match line.split_once(' ') {
            Some((c, a)) => (c.to_ascii_uppercase(), a.to_string()),
            None => (line.to_ascii_uppercase(), String::new()),
        };
        match cmd.as_str() {
            "USER" => {
                user = arg;
                authed = false;
                reply(&mut stream, "331 User name okay, need password.");
            }
            "PASS" => {
                let ok = (cfg.anonymous && (user == "anonymous" || user == "ftp"))
                    || (user == cfg.user && arg == cfg.pass)
                    || (cfg.anonymous && user == cfg.user);
                if ok {
                    authed = true;
                    reply(&mut stream, "230 Login successful.");
                } else {
                    authed = false;
                    reply(&mut stream, "530 Login incorrect.");
                }
            }
            "QUIT" => {
                reply(&mut stream, "221 Goodbye.");
                break;
            }
            "NOOP" => reply(&mut stream, "200 NOOP ok."),
            "SYST" => reply(&mut stream, "215 UNIX Type: L8"),
            "FEAT" => {
                let _ = write!(
                    stream,
                    "211-Features:\r\n UTF8\r\n PASV\r\n EPSV\r\n SIZE\r\n MLSD\r\n211 End\r\n"
                );
            }
            "TYPE" => reply(&mut stream, "200 Type set."),
            "PWD" | "XPWD" => reply(&mut stream, &format!("257 \"{cwd}\" is current directory.")),
            "PASV" => {
                if !authed {
                    reply(&mut stream, "530 Please login.");
                    continue;
                }
                pasv = None;
                let mut opened = None;
                for p in cfg.pasv_start..=cfg.pasv_end {
                    if let Ok(l) = TcpListener::bind(("0.0.0.0", p)) {
                        opened = Some((l, p));
                        break;
                    }
                }
                if let Some((l, p)) = opened {
                    let ip = if ipv4::is_ipv4(&cfg.advertise_ip) {
                        cfg.advertise_ip.clone()
                    } else {
                        "127.0.0.1".into()
                    };
                    let parts: Vec<&str> = ip.split('.').collect();
                    reply(
                        &mut stream,
                        &format!(
                            "227 Entering Passive Mode ({},{},{},{},{},{}).",
                            parts[0],
                            parts[1],
                            parts[2],
                            parts[3],
                            p / 256,
                            p % 256
                        ),
                    );
                    pasv = Some(l);
                } else {
                    reply(&mut stream, "425 Cannot open passive connection.");
                }
            }
            "EPSV" => {
                if !authed {
                    reply(&mut stream, "530 Please login.");
                    continue;
                }
                let mut opened = None;
                for p in cfg.pasv_start..=cfg.pasv_end {
                    if let Ok(l) = TcpListener::bind(("0.0.0.0", p)) {
                        opened = Some((l, p));
                        break;
                    }
                }
                if let Some((l, p)) = opened {
                    reply(
                        &mut stream,
                        &format!("229 Entering Extended Passive Mode (|||{p}|)"),
                    );
                    pasv = Some(l);
                } else {
                    reply(&mut stream, "425 Cannot open passive connection.");
                }
            }
            "CWD" | "XCWD" => {
                if !authed {
                    reply(&mut stream, "530 Please login.");
                    continue;
                }
                if let Some((full, virt)) = resolve_ftp_path(&cfg.root, &cwd, &arg) {
                    if full.is_dir() {
                        cwd = virt;
                        reply(&mut stream, "250 Directory successfully changed.");
                    } else {
                        reply(&mut stream, "550 Failed to change directory.");
                    }
                } else {
                    reply(&mut stream, "550 Failed to change directory.");
                }
            }
            "MKD" | "XMKD" => {
                if !authed {
                    reply(&mut stream, "530 Please login.");
                    continue;
                }
                if let Some((full, virt)) = resolve_ftp_path(&cfg.root, &cwd, &arg) {
                    let _ = fs::create_dir_all(&full);
                    reply(&mut stream, &format!("257 \"{virt}\" created."));
                } else {
                    reply(&mut stream, "550 Permission denied.");
                }
            }
            "STOR" => {
                if !authed {
                    reply(&mut stream, "530 Please login.");
                    continue;
                }
                let Some((full, virt)) = resolve_ftp_path(&cfg.root, &cwd, &arg) else {
                    reply(&mut stream, "550 Permission denied.");
                    continue;
                };
                if let Some(parent) = full.parent() {
                    let _ = fs::create_dir_all(parent);
                }
                reply(&mut stream, "150 Ok to send data.");
                let data = accept_data(&mut pasv);
                match data {
                    Ok(mut ds) => {
                        if let Ok(mut f) = File::create(&full) {
                            let mut buf = [0u8; 65536];
                            loop {
                                match ds.read(&mut buf) {
                                    Ok(0) => break,
                                    Ok(n) => {
                                        let _ = f.write_all(&buf[..n]);
                                    }
                                    Err(_) => break,
                                }
                            }
                        }
                        reply(&mut stream, "226 Transfer complete.");
                        console::info(&format!("收到檔案：{virt}"));
                    }
                    Err(e) => reply(&mut stream, &format!("426 Transfer aborted: {e}")),
                }
            }
            "LIST" | "NLST" | "MLSD" => {
                if !authed {
                    reply(&mut stream, "530 Please login.");
                    continue;
                }
                reply(&mut stream, "150 Here comes the directory listing.");
                match accept_data(&mut pasv) {
                    Ok(mut ds) => {
                        if let Ok(rd) = fs::read_dir(&cfg.root) {
                            for ent in rd.flatten() {
                                let name = ent.file_name().to_string_lossy().into_owned();
                                let _ = write!(ds, "{name}\r\n");
                            }
                        }
                        reply(&mut stream, "226 Directory send OK.");
                    }
                    Err(_) => reply(&mut stream, "425 Data connection failed."),
                }
            }
            "SIZE" => {
                if let Some((full, _)) = resolve_ftp_path(&cfg.root, &cwd, &arg) {
                    if let Ok(meta) = fs::metadata(&full) {
                        reply(&mut stream, &format!("213 {}", meta.len()));
                        continue;
                    }
                }
                reply(&mut stream, "550 Could not get file size.");
            }
            _ => reply(&mut stream, "502 Command not implemented."),
        }
    }
}

fn accept_data(pasv: &mut Option<TcpListener>) -> Result<TcpStream, String> {
    let listener = pasv.take().ok_or_else(|| "尚未設定 PASV/PORT。".to_string())?;
    listener
        .set_nonblocking(true)
        .map_err(|e| e.to_string())?;
    let start = std::time::Instant::now();
    loop {
        match listener.accept() {
            Ok((s, _)) => {
                let _ = s.set_nonblocking(false);
                return Ok(s);
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                if start.elapsed() > Duration::from_secs(30) {
                    return Err("被動資料連線逾時。".into());
                }
                thread::sleep(Duration::from_millis(50));
            }
            Err(e) => return Err(e.to_string()),
        }
    }
}

pub fn start_server(cfg: FtpConfig, stop: Arc<AtomicBool>) -> Result<(), String> {
    fs::create_dir_all(&cfg.root).map_err(|e| e.to_string())?;
    let listener = TcpListener::bind(("0.0.0.0", cfg.port)).map_err(|e| e.to_string())?;
    listener.set_nonblocking(true).ok();
    console::ok(&format!("FTP 伺服器已啟動，監聽 0.0.0.0:{}", cfg.port));
    while !stop.load(Ordering::SeqCst) {
        match listener.accept() {
            Ok((stream, _)) => {
                // The listener is non-blocking; accepted sockets must be blocking
                // or the first read can fail and drop the copier connection.
                let _ = stream.set_nonblocking(false);
                let cfg2 = cfg.clone();
                thread::spawn(move || handle_client(stream, cfg2));
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                thread::sleep(Duration::from_millis(80));
            }
            Err(_) => thread::sleep(Duration::from_millis(80)),
        }
    }
    console::ok("FTP 伺服器已停止。");
    Ok(())
}

pub fn local_ipv4s() -> Vec<String> {
    let mut out = Vec::new();
    if let Ok(sock) = std::net::UdpSocket::bind("0.0.0.0:0") {
        let _ = sock.connect("8.8.8.8:80");
        if let Ok(addr) = sock.local_addr() {
            let ip = addr.ip().to_string();
            if ipv4::is_ipv4(&ip) && !ip.starts_with("127.") {
                out.push(ip);
            }
        }
    }
    if out.is_empty() {
        out.push("127.0.0.1".into());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn path_cannot_escape_root() {
        let root = std::env::temp_dir();
        let ok = resolve_ftp_path(&root, "/", "scan.pdf");
        assert!(ok.is_some());
        let escaped = resolve_ftp_path(&root, "/", "../secret");
        // .. is stripped, so it stays at root rather than escaping
        assert!(escaped.is_some());
        assert_eq!(escaped.unwrap().1, "/secret");
    }
}
