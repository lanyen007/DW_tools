use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};
use stf::ftp::{FtpConfig, FtpServer};
use stf::sftp::{SftpConfig, SftpServer};

fn wait_port(port: u16, timeout: Duration) {
    let start = Instant::now();
    while start.elapsed() < timeout {
        if TcpStream::connect(("127.0.0.1", port)).is_ok() {
            return;
        }
        thread::sleep(Duration::from_millis(50));
    }
    panic!("port {port} did not open");
}

fn ftp_cmd(stream: &mut TcpStream, cmd: &str) -> String {
    write!(stream, "{cmd}\r\n").unwrap();
    ftp_read(stream)
}

fn ftp_read(stream: &mut TcpStream) -> String {
    let mut buf = Vec::new();
    let mut byte = [0u8; 1];
    loop {
        let n = stream.read(&mut byte).unwrap();
        if n == 0 {
            break;
        }
        buf.push(byte[0]);
        if buf.ends_with(b"\n") {
            break;
        }
    }
    String::from_utf8_lossy(&buf).to_string()
}

#[test]
fn ftp_independent_client_upload_and_guards() {
    let dir = tempfile::tempdir().unwrap();
    let server = FtpServer::start(FtpConfig {
        root: dir.path().to_path_buf(),
        user: "stfscan".into(),
        pass: "ScanPass9".into(),
        port: 21221,
        pasv_start: 41200,
        pasv_end: 41220,
        advertise_ip: "127.0.0.1".into(),
    })
    .unwrap();
    wait_port(21221, Duration::from_secs(5));

    let mut bad = TcpStream::connect("127.0.0.1:21221").unwrap();
    bad.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    let _ = ftp_read(&mut bad);
    let _ = ftp_cmd(&mut bad, "USER stfscan");
    let login = ftp_cmd(&mut bad, "PASS wrong-password");
    assert!(login.starts_with("530"), "{login}");

    let mut ok = TcpStream::connect("127.0.0.1:21221").unwrap();
    ok.set_read_timeout(Some(Duration::from_secs(8))).unwrap();
    let _ = ftp_read(&mut ok);
    let _ = ftp_cmd(&mut ok, "USER stfscan");
    let login = ftp_cmd(&mut ok, "PASS ScanPass9");
    assert!(login.starts_with("230"), "{login}");
    let escape = ftp_cmd(&mut ok, "STOR ../escape.txt");
    assert!(escape.starts_with("550"), "{escape}");

    let pasv = ftp_cmd(&mut ok, "PASV");
    let nums: Vec<u16> = pasv
        .split(|c| c == '(' || c == ')' || c == ',')
        .filter_map(|s| s.trim().parse().ok())
        .collect();
    assert!(nums.len() >= 6, "{pasv}");
    let data_port = nums[4] * 256 + nums[5];
    write!(ok, "STOR 掃描測試.txt\r\n").unwrap();
    let stor = ftp_read(&mut ok);
    assert!(stor.starts_with("150"), "{stor}");
    let mut data = TcpStream::connect(("127.0.0.1", data_port)).unwrap();
    data.write_all("中文內容".as_bytes()).unwrap();
    drop(data);
    let done = ftp_read(&mut ok);
    assert!(done.starts_with("226"), "{done}");
    let saved = dir.path().join("掃描測試.txt");
    assert_eq!(std::fs::read_to_string(&saved).unwrap(), "中文內容");

    // Interrupted upload must not appear as a finished scan.
    let pasv = ftp_cmd(&mut ok, "PASV");
    let nums: Vec<u16> = pasv
        .split(|c| c == '(' || c == ')' || c == ',')
        .filter_map(|s| s.trim().parse().ok())
        .collect();
    let data_port = nums[4] * 256 + nums[5];
    write!(ok, "STOR interrupted.pdf\r\n").unwrap();
    let stor = ftp_read(&mut ok);
    assert!(stor.starts_with("150"), "{stor}");
    let data = TcpStream::connect(("127.0.0.1", data_port)).unwrap();
    {
        let mut data_ref = &data;
        data_ref.write_all(b"%PDF-partial").unwrap();
    }
    // Abort the data connection so the server sees an interrupted upload.
    let sock = socket2::SockRef::from(&data);
    sock.set_linger(Some(Duration::from_secs(0))).unwrap();
    drop(data);
    drop(ok);
    thread::sleep(Duration::from_millis(300));
    assert!(!dir.path().join("interrupted.pdf").exists());

    server.stop();
}

#[test]
fn sftp_russh_client_upload_and_guards() {
    let dir = tempfile::tempdir().unwrap();
    let data_dir = dir.path().join("data");
    std::fs::create_dir_all(&data_dir).unwrap();
    std::env::set_var("STF_DATA_DIR", &data_dir);
    let root = dir.path().join("scans");
    std::fs::create_dir_all(&root).unwrap();
    let server = SftpServer::start(SftpConfig {
        root: root.clone(),
        user: "stfscan".into(),
        pass: "ScanPass9".into(),
        port: 22221,
        legacy_algorithms: false,
    })
    .unwrap();
    wait_port(22221, Duration::from_secs(8));

    let rt = tokio::runtime::Runtime::new().unwrap();
    rt.block_on(async {
        let bad = sftp_connect(22221, "stfscan", "wrong").await;
        assert!(bad.is_err());

        let mut session = sftp_connect(22221, "stfscan", "ScanPass9").await.unwrap();
        let escape = session.write_file("../escape.txt", b"no").await;
        assert!(escape.is_err());

        session
            .write_file("掃描測試.pdf", b"%PDF-1.4 sample")
            .await
            .unwrap();
        let saved = root.join("掃描測試.pdf");
        let start = Instant::now();
        while !saved.exists() && start.elapsed() < Duration::from_secs(5) {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        assert_eq!(std::fs::read(&saved).unwrap(), b"%PDF-1.4 sample");
    });

    server.stop();
}

async fn sftp_connect(
    port: u16,
    user: &str,
    pass: &str,
) -> Result<SimpleSftp, String> {
    // Use russh client from the same crate family as an independent-enough protocol client.
    // CI also runs Python/OpenSSH clients on Windows.
    let config = std::sync::Arc::new(russh::client::Config::default());
    let mut handle = russh::client::connect(config, ("127.0.0.1", port), Client)
        .await
        .map_err(|e| e.to_string())?;
    let authed = handle
        .authenticate_password(user, pass)
        .await
        .map_err(|e| e.to_string())?;
    if !authed.success() {
        return Err("auth failed".into());
    }
    let channel = handle
        .channel_open_session()
        .await
        .map_err(|e| e.to_string())?;
    channel
        .request_subsystem(true, "sftp")
        .await
        .map_err(|e| e.to_string())?;
    let sftp = russh_sftp::client::SftpSession::new(channel.into_stream())
        .await
        .map_err(|e| e.to_string())?;
    Ok(SimpleSftp { sftp, _handle: handle })
}

struct Client;

impl russh::client::Handler for Client {
    type Error = russh::Error;
    async fn check_server_key(
        &mut self,
        _server_public_key: &russh::keys::ssh_key::PublicKey,
    ) -> Result<bool, Self::Error> {
        Ok(true)
    }
}

struct SimpleSftp {
    sftp: russh_sftp::client::SftpSession,
    _handle: russh::client::Handle<Client>,
}

impl SimpleSftp {
    async fn write_file(&mut self, name: &str, data: &[u8]) -> Result<(), String> {
        self.sftp
            .write(name, data)
            .await
            .map_err(|e| e.to_string())
    }
}

#[allow(dead_code)]
fn _keep_path() -> PathBuf {
    PathBuf::new()
}

#[allow(dead_code)]
fn _keep_cmd() {
    let _ = Command::new("true").stdout(Stdio::null());
}
