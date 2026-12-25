use crate::error::{Result, StfError};
use crate::jail::{self, resolve_under};
use crate::names::unique_path;
use crate::paths;
use russh::server::{Auth, Msg, Server as _, Session};
use russh::{Channel, ChannelId};
use russh_sftp::protocol::{
    File, FileAttributes, Handle, Name, OpenFlags, Status, StatusCode,
};
use std::collections::HashMap;
use std::fs::{self, File as StdFile, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tokio::sync::Mutex;

#[derive(Clone)]
pub struct SftpConfig {
    pub root: PathBuf,
    pub user: String,
    pub pass: String,
    pub port: u16,
    pub legacy_algorithms: bool,
}

pub struct SftpServer {
    shutdown: tokio::sync::watch::Sender<bool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl SftpServer {
    pub fn start(cfg: SftpConfig) -> Result<Self> {
        if cfg.user.trim().is_empty() || cfg.pass.is_empty() {
            return Err(StfError::new("SFTP 需要使用者名稱與密碼。"));
        }
        fs::create_dir_all(&cfg.root)?;
        fs::create_dir_all(cfg.root.join(".stf-incoming"))?;
        let (shutdown, rx) = tokio::sync::watch::channel(false);
        let thread = std::thread::spawn(move || {
            let rt = tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .build()
                .expect("tokio");
            rt.block_on(async move {
                if let Err(e) = run_server(cfg, rx).await {
                    log::error!("SFTP stopped: {e}");
                }
            });
        });
        Ok(Self {
            shutdown,
            thread: Some(thread),
        })
    }

    pub fn stop(mut self) {
        let _ = self.shutdown.send(true);
        if let Some(h) = self.thread.take() {
            let _ = h.join();
        }
    }

    pub fn is_alive(&self) -> bool {
        self.thread
            .as_ref()
            .map(|h| !h.is_finished())
            .unwrap_or(false)
    }
}

async fn run_server(
    cfg: SftpConfig,
    mut shutdown: tokio::sync::watch::Receiver<bool>,
) -> Result<()> {
    let key = load_or_create_host_key()?;
    let mut config = russh::server::Config {
        inactivity_timeout: Some(std::time::Duration::from_secs(300)),
        auth_rejection_time: std::time::Duration::from_secs(1),
        auth_rejection_time_initial: Some(std::time::Duration::from_secs(0)),
        keys: vec![key],
        ..Default::default()
    };
    if cfg.legacy_algorithms {
        config.preferred = legacy_preferred();
    }
    let mut server = SshServer { cfg: Arc::new(cfg) };
    let addr = SocketAddr::from(([0, 0, 0, 0], server.cfg.port));
    let running = server.run_on_address(Arc::new(config), addr);
    tokio::select! {
        res = running => {
            res.map_err(|e| StfError::new(format!("SFTP 伺服器無法啟動：{e}")))?;
        }
        _ = shutdown.changed() => {}
    }
    Ok(())
}

fn load_or_create_host_key() -> Result<russh::keys::ssh_key::PrivateKey> {
    paths::ensure_data_dir()?;
    let path = paths::host_key_path();
    if path.exists() {
        let text = fs::read_to_string(&path)?;
        return russh::keys::decode_secret_key(&text, None)
            .map_err(|e| StfError::new(format!("無法讀取 SFTP 主機金鑰：{e}")));
    }
    let key = russh::keys::ssh_key::PrivateKey::random(
        &mut rand::rngs::OsRng,
        russh::keys::ssh_key::Algorithm::Ed25519,
    )
    .map_err(|e| StfError::new(format!("無法建立 SFTP 主機金鑰：{e}")))?;
    let openssh = key
        .to_openssh(russh::keys::ssh_key::LineEnding::LF)
        .map_err(|e| StfError::new(format!("無法儲存 SFTP 主機金鑰：{e}")))?;
    fs::write(&path, openssh.as_bytes())?;
    Ok(key)
}

fn legacy_preferred() -> russh::Preferred {
    use russh::cipher;
    use russh::kex;
    use russh::mac;
    use russh::keys::ssh_key::Algorithm;
    use std::borrow::Cow;
    russh::Preferred {
        kex: Cow::Owned(vec![
            kex::CURVE25519,
            kex::DH_G14_SHA256,
            kex::DH_G14_SHA1,
            kex::EXTENSION_SUPPORT_AS_SERVER,
            kex::EXTENSION_OPENSSH_STRICT_KEX_AS_SERVER,
        ]),
        key: Cow::Owned(vec![
            Algorithm::Ed25519,
            Algorithm::Rsa { hash: Some(russh::keys::ssh_key::HashAlg::Sha256) },
            Algorithm::Rsa { hash: Some(russh::keys::ssh_key::HashAlg::Sha512) },
            Algorithm::Rsa { hash: None },
        ]),
        cipher: Cow::Owned(vec![
            cipher::AES_256_CTR,
            cipher::AES_128_CTR,
            cipher::AES_256_CBC,
            cipher::AES_128_CBC,
        ]),
        mac: Cow::Owned(vec![mac::HMAC_SHA256, mac::HMAC_SHA1]),
        compression: Cow::Borrowed(&[russh::compression::NONE]),
    }
}

#[derive(Clone)]
struct SshServer {
    cfg: Arc<SftpConfig>,
}

impl russh::server::Server for SshServer {
    type Handler = SshSession;
    fn new_client(&mut self, _: Option<SocketAddr>) -> Self::Handler {
        SshSession {
            cfg: self.cfg.clone(),
            authed: false,
            clients: Arc::new(Mutex::new(HashMap::new())),
        }
    }
}

struct SshSession {
    cfg: Arc<SftpConfig>,
    authed: bool,
    clients: Arc<Mutex<HashMap<ChannelId, Channel<Msg>>>>,
}

impl russh::server::Handler for SshSession {
    type Error = russh::Error;

    async fn auth_password(
        &mut self,
        user: &str,
        password: &str,
    ) -> std::result::Result<Auth, Self::Error> {
        if user == self.cfg.user && password == self.cfg.pass && !self.cfg.pass.is_empty() {
            self.authed = true;
            Ok(Auth::Accept)
        } else {
            Ok(Auth::reject())
        }
    }

    async fn auth_none(&mut self, _user: &str) -> std::result::Result<Auth, Self::Error> {
        Ok(Auth::reject())
    }

    async fn channel_open_session(
        &mut self,
        channel: Channel<Msg>,
        _session: &mut Session,
    ) -> std::result::Result<bool, Self::Error> {
        if !self.authed {
            return Ok(false);
        }
        self.clients.lock().await.insert(channel.id(), channel);
        Ok(true)
    }

    async fn subsystem_request(
        &mut self,
        channel_id: ChannelId,
        name: &str,
        session: &mut Session,
    ) -> std::result::Result<(), Self::Error> {
        if name != "sftp" || !self.authed {
            session.channel_failure(channel_id)?;
            return Ok(());
        }
        let channel = {
            let mut clients = self.clients.lock().await;
            clients.remove(&channel_id)
        };
        let Some(channel) = channel else {
            session.channel_failure(channel_id)?;
            return Ok(());
        };
        session.channel_success(channel_id)?;
        let handler = SftpSession::new(self.cfg.root.clone());
        russh_sftp::server::run(channel.into_stream(), handler).await;
        Ok(())
    }
}

struct OpenHandle {
    file: StdFile,
    part_path: PathBuf,
    final_desired: PathBuf,
    writing: bool,
    dirty: bool,
}

struct DirHandle {
    entries: Vec<File>,
    index: usize,
}

struct SftpSession {
    root: PathBuf,
    files: HashMap<String, OpenHandle>,
    dirs: HashMap<String, DirHandle>,
    next_id: u64,
}

impl SftpSession {
    fn new(root: PathBuf) -> Self {
        Self {
            root,
            files: HashMap::new(),
            dirs: HashMap::new(),
            next_id: 1,
        }
    }

    fn handle_id(&mut self) -> String {
        let id = self.next_id;
        self.next_id += 1;
        format!("h{id}")
    }

    fn resolve(&self, path: &str) -> std::result::Result<PathBuf, StatusCode> {
        resolve_under(&self.root, "/", path).map_err(|_| StatusCode::PermissionDenied)
    }
}

impl Drop for SftpSession {
    fn drop(&mut self) {
        for (_, handle) in self.files.drain() {
            if handle.writing {
                let _ = fs::remove_file(&handle.part_path);
            }
        }
    }
}

fn ok_status(id: u32) -> Status {
    Status {
        id,
        status_code: StatusCode::Ok,
        error_message: "Ok".into(),
        language_tag: "en-US".into(),
    }
}

fn attrs_for(path: &Path) -> FileAttributes {
    match fs::metadata(path) {
        Ok(meta) => FileAttributes::from(&meta),
        Err(_) => FileAttributes::empty(),
    }
}

impl russh_sftp::server::Handler for SftpSession {
    type Error = StatusCode;

    fn unimplemented(&self) -> Self::Error {
        StatusCode::OpUnsupported
    }

    async fn open(
        &mut self,
        id: u32,
        filename: String,
        pflags: OpenFlags,
        _attrs: FileAttributes,
    ) -> std::result::Result<Handle, Self::Error> {
        let desired = self.resolve(&filename)?;
        if desired
            .file_name()
            .map(|n| jail::is_hidden_incoming(&n.to_string_lossy()))
            .unwrap_or(false)
        {
            return Err(StatusCode::PermissionDenied);
        }
        let writing = pflags.contains(OpenFlags::WRITE) || pflags.contains(OpenFlags::CREATE);
        if writing {
            if let Some(parent) = desired.parent() {
                let _ = fs::create_dir_all(parent);
            }
            let incoming = self.root.join(".stf-incoming");
            let _ = fs::create_dir_all(&incoming);
            let part = incoming.join(format!("{}.stf-part", self.next_id));
            let file = OpenOptions::new()
                .create(true)
                .write(true)
                .read(true)
                .truncate(true)
                .open(&part)
                .map_err(|_| StatusCode::Failure)?;
            let handle = self.handle_id();
            self.files.insert(
                handle.clone(),
                OpenHandle {
                    file,
                    part_path: part,
                    final_desired: desired,
                    writing: true,
                    dirty: false,
                },
            );
            Ok(Handle { id, handle })
        } else {
            let file = StdFile::open(&desired).map_err(|_| StatusCode::NoSuchFile)?;
            let handle = self.handle_id();
            self.files.insert(
                handle.clone(),
                OpenHandle {
                    file,
                    part_path: desired.clone(),
                    final_desired: desired,
                    writing: false,
                    dirty: false,
                },
            );
            Ok(Handle { id, handle })
        }
    }

    async fn write(
        &mut self,
        id: u32,
        handle: String,
        offset: u64,
        data: Vec<u8>,
    ) -> std::result::Result<Status, Self::Error> {
        let h = self.files.get_mut(&handle).ok_or(StatusCode::Failure)?;
        if !h.writing {
            return Err(StatusCode::PermissionDenied);
        }
        h.file
            .seek(SeekFrom::Start(offset))
            .map_err(|_| StatusCode::Failure)?;
        h.file.write_all(&data).map_err(|_| StatusCode::Failure)?;
        h.dirty = true;
        Ok(ok_status(id))
    }

    async fn read(
        &mut self,
        id: u32,
        handle: String,
        offset: u64,
        len: u32,
    ) -> std::result::Result<russh_sftp::protocol::Data, Self::Error> {
        let h = self.files.get_mut(&handle).ok_or(StatusCode::Failure)?;
        h.file
            .seek(SeekFrom::Start(offset))
            .map_err(|_| StatusCode::Failure)?;
        let mut buf = vec![0u8; len as usize];
        let n = h.file.read(&mut buf).map_err(|_| StatusCode::Failure)?;
        if n == 0 {
            return Err(StatusCode::Eof);
        }
        buf.truncate(n);
        Ok(russh_sftp::protocol::Data { id, data: buf })
    }

    async fn close(&mut self, id: u32, handle: String) -> std::result::Result<Status, Self::Error> {
        if let Some(h) = self.files.remove(&handle) {
            drop(h.file);
            if h.writing {
                if h.dirty {
                    let dest = unique_path(&h.final_desired);
                    if fs::rename(&h.part_path, &dest).is_err() {
                        let _ = fs::copy(&h.part_path, &dest);
                        let _ = fs::remove_file(&h.part_path);
                    }
                } else {
                    let _ = fs::remove_file(&h.part_path);
                }
            }
            return Ok(ok_status(id));
        }
        if self.dirs.remove(&handle).is_some() {
            return Ok(ok_status(id));
        }
        Err(StatusCode::Failure)
    }

    async fn stat(&mut self, id: u32, path: String) -> std::result::Result<russh_sftp::protocol::Attrs, Self::Error> {
        let full = self.resolve(&path)?;
        if !full.exists() {
            return Err(StatusCode::NoSuchFile);
        }
        Ok(russh_sftp::protocol::Attrs {
            id,
            attrs: attrs_for(&full),
        })
    }

    async fn lstat(&mut self, id: u32, path: String) -> std::result::Result<russh_sftp::protocol::Attrs, Self::Error> {
        self.stat(id, path).await
    }

    async fn fstat(
        &mut self,
        id: u32,
        handle: String,
    ) -> std::result::Result<russh_sftp::protocol::Attrs, Self::Error> {
        if let Some(h) = self.files.get(&handle) {
            return Ok(russh_sftp::protocol::Attrs {
                id,
                attrs: attrs_for(&h.part_path),
            });
        }
        Err(StatusCode::Failure)
    }

    async fn opendir(&mut self, id: u32, path: String) -> std::result::Result<Handle, Self::Error> {
        let full = self.resolve(&path)?;
        if !full.is_dir() {
            return Err(StatusCode::NoSuchFile);
        }
        let mut entries = Vec::new();
        if let Ok(rd) = fs::read_dir(&full) {
            for ent in rd.flatten() {
                let name = ent.file_name().to_string_lossy().into_owned();
                if jail::is_hidden_incoming(&name) {
                    continue;
                }
                entries.push(File::new(name, attrs_for(&ent.path())));
            }
        }
        let handle = self.handle_id();
        self.dirs.insert(handle.clone(), DirHandle { entries, index: 0 });
        Ok(Handle { id, handle })
    }

    async fn readdir(&mut self, id: u32, handle: String) -> std::result::Result<Name, Self::Error> {
        let dir = self.dirs.get_mut(&handle).ok_or(StatusCode::Failure)?;
        if dir.index >= dir.entries.len() {
            return Err(StatusCode::Eof);
        }
        let files = dir.entries[dir.index..].to_vec();
        dir.index = dir.entries.len();
        Ok(Name { id, files })
    }

    async fn realpath(&mut self, id: u32, path: String) -> std::result::Result<Name, Self::Error> {
        let full = self.resolve(&path)?;
        let virt = jail::virtual_path(&self.root, &full).unwrap_or_else(|_| "/".into());
        Ok(Name {
            id,
            files: vec![File::dummy(virt)],
        })
    }

    async fn mkdir(
        &mut self,
        id: u32,
        path: String,
        _attrs: FileAttributes,
    ) -> std::result::Result<Status, Self::Error> {
        let full = self.resolve(&path)?;
        fs::create_dir_all(&full).map_err(|_| StatusCode::Failure)?;
        Ok(ok_status(id))
    }

    async fn setstat(
        &mut self,
        id: u32,
        _path: String,
        _attrs: FileAttributes,
    ) -> std::result::Result<Status, Self::Error> {
        Ok(ok_status(id))
    }

    async fn rename(
        &mut self,
        id: u32,
        oldpath: String,
        newpath: String,
    ) -> std::result::Result<Status, Self::Error> {
        let from = self.resolve(&oldpath)?;
        let to = self.resolve(&newpath)?;
        let dest = unique_path(&to);
        fs::rename(&from, &dest).map_err(|_| StatusCode::Failure)?;
        Ok(ok_status(id))
    }
}

// silence unused import if Status is only used in signatures
#[allow(dead_code)]
fn _keep() {}
