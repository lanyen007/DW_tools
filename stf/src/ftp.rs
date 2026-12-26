use crate::error::{Result, StfError};
use crate::jail::{self, resolve_under};
use crate::names::{decode_ftp_text, unique_path};
use crate::netinfo;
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
    pub port: u16,
    pub pasv_start: u16,
    pub pasv_end: u16,
    pub advertise_ip: String,
}

pub struct FtpServer {
    stop: Arc<AtomicBool>,
    handle: Option<thread::JoinHandle<()>>,
}

impl FtpServer {
    pub fn start(cfg: FtpConfig) -> Result<Self> {
        if cfg.user.trim().is_empty() || cfg.pass.is_empty() {
            return Err(StfError::new("FTP 需要使用者名稱與密碼。"));
        }
        fs::create_dir_all(&cfg.root)?;
        fs::create_dir_all(cfg.root.join(".stf-incoming"))?;
        let listener = TcpListener::bind(("0.0.0.0", cfg.port))
            .map_err(|e| StfError::new(format!("無法開啟 FTP 連接埠 {}：{e}", cfg.port)))?;
        listener.set_nonblocking(true).ok();
        let stop = Arc::new(AtomicBool::new(false));
        let stop2 = stop.clone();
        let handle = thread::spawn(move || run_loop(listener, cfg, stop2));
        Ok(Self {
            stop,
            handle: Some(handle),
        })
    }

    pub fn stop(mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }

    pub fn is_alive(&self) -> bool {
        self.handle
            .as_ref()
            .map(|h| !h.is_finished())
            .unwrap_or(false)
    }
}

fn run_loop(listener: TcpListener, cfg: FtpConfig, stop: Arc<AtomicBool>) {
    while !stop.load(Ordering::SeqCst) {
        match listener.accept() {
            Ok((stream, _)) => {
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
}

fn reply(stream: &mut TcpStream, msg: &str) {
    let _ = write!(stream, "{msg}\r\n");
    let _ = stream.flush();
}

fn handle_client(mut stream: TcpStream, cfg: FtpConfig) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(180)));
    reply(&mut stream, "220 StF FTP ready.");
    let mut reader = BufReader::new(match stream.try_clone() {
        Ok(s) => s,
        Err(_) => return,
    });
    let mut authed = false;
    let mut user = String::new();
    let mut cwd = "/".to_string();
    let mut pasv: Option<TcpListener> = None;
    let mut utf8 = true;
    loop {
        let mut raw = Vec::new();
        match reader.read_until(b'\n', &mut raw) {
            Ok(0) => break,
            Ok(_) => {}
            Err(_) => break,
        }
        while raw.ends_with(&[b'\n']) || raw.ends_with(&[b'\r']) {
            raw.pop();
        }
        if raw.is_empty() {
            continue;
        }
        let line = if utf8 {
            decode_ftp_text(&raw)
        } else {
            decode_ftp_text(&raw)
        };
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
                if user == cfg.user && arg == cfg.pass && !cfg.pass.is_empty() {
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
                    "211-Features:\r\n UTF8\r\n PASV\r\n EPSV\r\n SIZE\r\n211 End\r\n"
                );
                let _ = stream.flush();
            }
            "OPTS" => {
                if arg.to_ascii_uppercase().starts_with("UTF8") {
                    utf8 = true;
                    reply(&mut stream, "200 UTF8 enabled.");
                } else {
                    reply(&mut stream, "501 Option not supported.");
                }
            }
            "TYPE" => reply(&mut stream, "200 Type set."),
            "PWD" | "XPWD" => {
                if !authed {
                    reply(&mut stream, "530 Please login.");
                    continue;
                }
                reply(&mut stream, &format!("257 \"{cwd}\" is current directory."));
            }
            "PASV" => {
                if !authed {
                    reply(&mut stream, "530 Please login.");
                    continue;
                }
                pasv = None;
                match open_pasv(&cfg) {
                    Some((listener, port)) => {
                        let ip = if cfg.advertise_ip.is_empty() {
                            netinfo::primary_ipv4()
                        } else {
                            cfg.advertise_ip.clone()
                        };
                        let parts: Vec<&str> = ip.split('.').collect();
                        if parts.len() != 4 {
                            reply(&mut stream, "425 Cannot open passive connection.");
                            continue;
                        }
                        reply(
                            &mut stream,
                            &format!(
                                "227 Entering Passive Mode ({},{},{},{},{},{}).",
                                parts[0],
                                parts[1],
                                parts[2],
                                parts[3],
                                port / 256,
                                port % 256
                            ),
                        );
                        pasv = Some(listener);
                    }
                    None => reply(&mut stream, "425 Cannot open passive connection."),
                }
            }
            "EPSV" => {
                if !authed {
                    reply(&mut stream, "530 Please login.");
                    continue;
                }
                pasv = None;
                match open_pasv(&cfg) {
                    Some((listener, port)) => {
                        reply(
                            &mut stream,
                            &format!("229 Entering Extended Passive Mode (|||{port}|)"),
                        );
                        pasv = Some(listener);
                    }
                    None => reply(&mut stream, "425 Cannot open passive connection."),
                }
            }
            "CWD" | "XCWD" => {
                if !authed {
                    reply(&mut stream, "530 Please login.");
                    continue;
                }
                match resolve_under(&cfg.root, &cwd, &arg) {
                    Ok(full) if full.is_dir() => {
                        cwd = jail::virtual_path(&cfg.root, &full).unwrap_or_else(|_| "/".into());
                        reply(&mut stream, "250 Directory successfully changed.");
                    }
                    Ok(_) => reply(&mut stream, "550 Failed to change directory."),
                    Err(_) => reply(&mut stream, "550 Permission denied."),
                }
            }
            "CDUP" => {
                if !authed {
                    reply(&mut stream, "530 Please login.");
                    continue;
                }
                if cwd == "/" {
                    reply(&mut stream, "250 Directory successfully changed.");
                } else {
                    match resolve_under(&cfg.root, &cwd, "..") {
                        Ok(_) => reply(&mut stream, "550 Permission denied."),
                        Err(_) => {
                            // Going up from a subfolder is allowed; leaving root is not.
                            let parent = Path::new(&cwd)
                                .parent()
                                .map(|p| p.to_string_lossy().replace('\\', "/"))
                                .unwrap_or_else(|| "/".into());
                            cwd = if parent.is_empty() { "/".into() } else { parent };
                            reply(&mut stream, "250 Directory successfully changed.");
                        }
                    }
                }
            }
            "MKD" | "XMKD" => {
                if !authed {
                    reply(&mut stream, "530 Please login.");
                    continue;
                }
                match resolve_under(&cfg.root, &cwd, &arg) {
                    Ok(full) => {
                        let _ = fs::create_dir_all(&full);
                        let virt = jail::virtual_path(&cfg.root, &full).unwrap_or(arg.clone());
                        reply(&mut stream, &format!("257 \"{virt}\" created."));
                    }
                    Err(_) => reply(&mut stream, "550 Permission denied."),
                }
            }
            "STOR" => {
                if !authed {
                    reply(&mut stream, "530 Please login.");
                    continue;
                }
                match store_file(&mut stream, &cfg, &cwd, &arg, &mut pasv) {
                    Ok(()) => {}
                    Err(msg) => reply(&mut stream, &msg),
                }
            }
            "LIST" | "NLST" => {
                if !authed {
                    reply(&mut stream, "530 Please login.");
                    continue;
                }
                reply(&mut stream, "150 Here comes the directory listing.");
                match accept_data(&mut pasv) {
                    Ok(mut ds) => {
                        if let Ok(dir) = resolve_under(&cfg.root, &cwd, ".") {
                            if let Ok(rd) = fs::read_dir(&dir) {
                                for ent in rd.flatten() {
                                    let name = ent.file_name().to_string_lossy().into_owned();
                                    if jail::is_hidden_incoming(&name) {
                                        continue;
                                    }
                                    let _ = write!(ds, "{name}\r\n");
                                }
                            }
                        }
                        reply(&mut stream, "226 Directory send OK.");
                    }
                    Err(_) => reply(&mut stream, "425 Data connection failed."),
                }
            }
            "SIZE" => {
                if !authed {
                    reply(&mut stream, "530 Please login.");
                    continue;
                }
                if let Ok(full) = resolve_under(&cfg.root, &cwd, &arg) {
                    if let Ok(meta) = fs::metadata(&full) {
                        reply(&mut stream, &format!("213 {}", meta.len()));
                        continue;
                    }
                }
                reply(&mut stream, "550 Could not get file size.");
            }
            "PORT" | "EPRT" | "RETR" | "DELE" | "RNFR" | "RNTO" | "APPE" | "STOU" => {
                reply(&mut stream, "502 Command not implemented.");
            }
            _ => reply(&mut stream, "502 Command not implemented."),
        }
    }
}

fn store_file(
    stream: &mut TcpStream,
    cfg: &FtpConfig,
    cwd: &str,
    arg: &str,
    pasv: &mut Option<TcpListener>,
) -> std::result::Result<(), String> {
    let desired = resolve_under(&cfg.root, cwd, arg).map_err(|_| "550 Permission denied.".to_string())?;
    if desired
        .file_name()
        .map(|n| jail::is_hidden_incoming(&n.to_string_lossy()))
        .unwrap_or(false)
    {
        return Err("550 Permission denied.".into());
    }
    if let Some(parent) = desired.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let incoming = cfg.root.join(".stf-incoming");
    let _ = fs::create_dir_all(&incoming);
    let part = incoming.join(format!(
        "{}.stf-part",
        chrono::Local::now().timestamp_nanos_opt().unwrap_or(0)
    ));
    reply(stream, "150 Ok to send data.");
    let mut data = accept_data(pasv).map_err(|e| format!("426 Transfer aborted: {e}"))?;
    let mut file = File::create(&part).map_err(|e| format!("451 {e}"))?;
    let mut buf = [0u8; 65536];
    let mut failed = false;
    loop {
        match data.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                if file.write_all(&buf[..n]).is_err() {
                    failed = true;
                    break;
                }
            }
            Err(_) => {
                failed = true;
                break;
            }
        }
    }
    drop(file);
    if failed {
        let _ = fs::remove_file(&part);
        return Err("426 Transfer aborted.".into());
    }
    let final_path = unique_path(&desired);
    if fs::rename(&part, &final_path).is_err() {
        let _ = fs::copy(&part, &final_path);
        let _ = fs::remove_file(&part);
    }
    reply(stream, "226 Transfer complete.");
    Ok(())
}

fn open_pasv(cfg: &FtpConfig) -> Option<(TcpListener, u16)> {
    for p in cfg.pasv_start..=cfg.pasv_end {
        if let Ok(l) = TcpListener::bind(("0.0.0.0", p)) {
            return Some((l, p));
        }
    }
    None
}

fn accept_data(pasv: &mut Option<TcpListener>) -> Result<TcpStream> {
    let listener = pasv
        .take()
        .ok_or_else(|| StfError::new("尚未設定被動模式。"))?;
    listener.set_nonblocking(true).ok();
    let start = std::time::Instant::now();
    loop {
        match listener.accept() {
            Ok((s, _)) => {
                let _ = s.set_nonblocking(false);
                return Ok(s);
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                if start.elapsed() > Duration::from_secs(30) {
                    return Err(StfError::new("被動資料連線逾時。"));
                }
                thread::sleep(Duration::from_millis(40));
            }
            Err(e) => return Err(e.into()),
        }
    }
}
