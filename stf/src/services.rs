use crate::config::AppConfig;
use crate::error::{Result, StfError};
use crate::firewall::{self, RULE_FTP, RULE_FTP_PASV, RULE_SFTP};
use crate::ftp::{FtpConfig, FtpServer};
use crate::netinfo;
use crate::sftp::{SftpConfig, SftpServer};
use crate::smb;

#[derive(Default)]
pub struct ServiceHub {
    ftp: Option<FtpServer>,
    sftp: Option<SftpServer>,
    pub last_error: String,
    pub ftp_running: bool,
    pub sftp_running: bool,
    sftp_restarts: u32,
    ftp_restarts: u32,
}

impl ServiceHub {
    pub fn apply(&mut self, cfg: &AppConfig) {
        self.stop_ftp();
        self.stop_sftp();
        self.last_error.clear();
        if cfg.sftp_enabled {
            match self.start_sftp(cfg) {
                Ok(()) => self.sftp_running = true,
                Err(e) => {
                    self.sftp_running = false;
                    self.last_error = e.message;
                }
            }
        }
        if cfg.ftp_enabled {
            match self.start_ftp(cfg) {
                Ok(()) => self.ftp_running = true,
                Err(e) => {
                    self.ftp_running = false;
                    if self.last_error.is_empty() {
                        self.last_error = e.message;
                    }
                }
            }
        }
    }

    fn start_sftp(&mut self, cfg: &AppConfig) -> Result<()> {
        crate::credentials::validate_username(crate::credentials::AccountKind::Sftp, &cfg.sftp_user)?;
        let pass = cfg.sftp_password()?;
        crate::credentials::validate_password(crate::credentials::AccountKind::Sftp, &pass)?;
        let server = SftpServer::start(SftpConfig {
            root: cfg.scan_folder.clone(),
            user: cfg.sftp_user.clone(),
            pass,
            port: cfg.sftp_port,
            legacy_algorithms: cfg.sftp_legacy_algorithms,
        })?;
        self.sftp = Some(server);
        if smb::is_admin() {
            let _ = firewall::add_tcp_rule(RULE_SFTP, &cfg.sftp_port.to_string());
        }
        Ok(())
    }

    fn start_ftp(&mut self, cfg: &AppConfig) -> Result<()> {
        crate::credentials::validate_username(crate::credentials::AccountKind::Ftp, &cfg.ftp_user)?;
        let pass = cfg.ftp_password()?;
        crate::credentials::validate_password(crate::credentials::AccountKind::Ftp, &pass)?;
        let server = FtpServer::start(FtpConfig {
            root: cfg.scan_folder.clone(),
            user: cfg.ftp_user.clone(),
            pass,
            port: cfg.ftp_port,
            pasv_start: cfg.ftp_pasv_start,
            pasv_end: cfg.ftp_pasv_end,
            advertise_ip: netinfo::primary_ipv4(),
        })?;
        self.ftp = Some(server);
        if smb::is_admin() {
            let _ = firewall::add_tcp_rule(RULE_FTP, &cfg.ftp_port.to_string());
            let _ = firewall::add_tcp_rule(
                RULE_FTP_PASV,
                &format!("{}-{}", cfg.ftp_pasv_start, cfg.ftp_pasv_end),
            );
        }
        Ok(())
    }

    pub fn stop_ftp(&mut self) {
        if let Some(s) = self.ftp.take() {
            s.stop();
        }
        self.ftp_running = false;
    }

    pub fn stop_sftp(&mut self) {
        if let Some(s) = self.sftp.take() {
            s.stop();
        }
        self.sftp_running = false;
    }

    pub fn stop_all(&mut self) {
        self.stop_ftp();
        self.stop_sftp();
    }

    /// Restart StF's own SFTP or FTP listener if it stopped. Does not touch Windows shares.
    pub fn watch_servers(&mut self, cfg: &AppConfig) {
        if cfg.sftp_enabled {
            let alive = self
                .sftp
                .as_ref()
                .map(|s| s.is_alive())
                .unwrap_or(false)
                && netinfo::port_accepting(cfg.sftp_port);
            if alive {
                self.sftp_running = true;
                self.sftp_restarts = 0;
            } else if self.sftp_restarts >= 3 {
                self.sftp_running = false;
                self.last_error = "SFTP 已停止，自動重新啟動已達上限。".into();
            } else {
                self.stop_sftp();
                self.sftp_restarts += 1;
                match self.start_sftp(cfg) {
                    Ok(()) => {
                        self.sftp_running = true;
                        if self.last_error.starts_with("SFTP") {
                            self.last_error.clear();
                        }
                    }
                    Err(e) => {
                        self.sftp_running = false;
                        self.last_error = e.message;
                    }
                }
            }
        }
        if cfg.ftp_enabled {
            let alive = self.ftp.as_ref().map(|s| s.is_alive()).unwrap_or(false)
                && netinfo::port_accepting(cfg.ftp_port);
            if alive {
                self.ftp_running = true;
                self.ftp_restarts = 0;
            } else if self.ftp_restarts >= 3 {
                self.ftp_running = false;
                if self.last_error.is_empty() {
                    self.last_error = "FTP 已停止，自動重新啟動已達上限。".into();
                }
            } else {
                self.stop_ftp();
                self.ftp_restarts += 1;
                match self.start_ftp(cfg) {
                    Ok(()) => self.ftp_running = true,
                    Err(e) => {
                        self.ftp_running = false;
                        if self.last_error.is_empty() {
                            self.last_error = e.message;
                        }
                    }
                }
            }
        }
    }

    pub fn smb_running(&self) -> bool {
        smb::load_state()
            .map(|s| smb::share_exists(&s.share))
            .unwrap_or(false)
    }
}

impl Drop for ServiceHub {
    fn drop(&mut self) {
        self.stop_all();
    }
}

pub fn start_headless_from_env() -> Result<ServiceHub> {
    let mut cfg = AppConfig::load().unwrap_or_default();
    if let Ok(folder) = std::env::var("STF_SCAN_FOLDER") {
        cfg.scan_folder = folder.into();
    }
    if let Ok(port) = std::env::var("STF_SFTP_PORT") {
        cfg.sftp_port = port.parse().unwrap_or(cfg.sftp_port);
    }
    if let Ok(port) = std::env::var("STF_FTP_PORT") {
        cfg.ftp_port = port.parse().unwrap_or(cfg.ftp_port);
    }
    if let Ok(user) = std::env::var("STF_USER") {
        cfg.sftp_user = user.clone();
        cfg.ftp_user = user;
    }
    if let Ok(pass) = std::env::var("STF_PASSWORD") {
        cfg.set_sftp_password(&pass)?;
        cfg.set_ftp_password(&pass)?;
    }
    cfg.sftp_enabled = std::env::var("STF_ENABLE_SFTP").ok().as_deref() == Some("1");
    cfg.ftp_enabled = std::env::var("STF_ENABLE_FTP").ok().as_deref() == Some("1");
    if !cfg.sftp_enabled && !cfg.ftp_enabled {
        return Err(StfError::new("沒有啟用任何接收方式。"));
    }
    std::fs::create_dir_all(&cfg.scan_folder)?;
    let mut hub = ServiceHub::default();
    hub.apply(&cfg);
    if !hub.last_error.is_empty() {
        return Err(StfError::new(hub.last_error.clone()));
    }
    Ok(hub)
}
