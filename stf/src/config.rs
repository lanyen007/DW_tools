use crate::error::Result;
use crate::paths;
use crate::secrets;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CopierEntry {
    pub id: String,
    pub name: String,
    pub brand: String,
    pub ip: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppConfig {
    pub scan_folder: PathBuf,
    pub smb_share: String,
    pub smb_user: String,
    pub smb_password_blob: String,
    pub smb_ready: bool,
    pub sftp_enabled: bool,
    pub sftp_port: u16,
    pub sftp_user: String,
    pub sftp_password_blob: String,
    pub sftp_legacy_algorithms: bool,
    pub ftp_enabled: bool,
    pub ftp_port: u16,
    pub ftp_user: String,
    pub ftp_password_blob: String,
    pub ftp_pasv_start: u16,
    pub ftp_pasv_end: u16,
    pub start_with_windows: bool,
    pub minimize_to_tray: bool,
    #[serde(default)]
    pub setup_ip: String,
    #[serde(default)]
    pub setup_computer: String,
    #[serde(default)]
    pub copiers: Vec<CopierEntry>,
    #[serde(default)]
    pub interval_check_enabled: bool,
    #[serde(default = "default_interval_minutes")]
    pub interval_check_minutes: u32,
    #[serde(default = "default_theme")]
    pub theme: String,
    #[serde(default = "default_split")]
    pub list_split: f32,
    #[serde(default = "default_true")]
    pub create_scan_shortcut: bool,
    #[serde(default)]
    pub copier_web_host: String,
}

fn default_true() -> bool {
    true
}

fn default_theme() -> String {
    "system".into()
}

fn default_split() -> f32 {
    0.38
}

fn default_interval_minutes() -> u32 {
    5
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            scan_folder: paths::default_scan_folder(),
            smb_share: "SCAN".into(),
            smb_user: "scanner".into(),
            smb_password_blob: String::new(),
            smb_ready: false,
            sftp_enabled: false,
            sftp_port: 22,
            sftp_user: "scanner".into(),
            sftp_password_blob: String::new(),
            sftp_legacy_algorithms: false,
            ftp_enabled: false,
            ftp_port: 21,
            ftp_user: "scanner".into(),
            ftp_password_blob: String::new(),
            ftp_pasv_start: 50000,
            ftp_pasv_end: 50100,
            start_with_windows: false,
            minimize_to_tray: true,
            setup_ip: String::new(),
            setup_computer: String::new(),
            copiers: Vec::new(),
            interval_check_enabled: false,
            interval_check_minutes: 5,
            theme: "system".into(),
            list_split: 0.38,
            create_scan_shortcut: true,
            copier_web_host: String::new(),
        }
    }
}

/// First-use password. It is filled into the form only when no settings file exists.
/// It is never written to the settings file in plain text.
pub fn default_password() -> &'static str {
    "stfscan"
}

impl AppConfig {
    pub fn remember_setup_address(&mut self) {
        let ip = crate::netinfo::primary_ipv4();
        if !ip.is_empty() && ip != "127.0.0.1" && !ip.starts_with("169.254.") {
            self.setup_ip = ip;
        }
        self.setup_computer = crate::netinfo::computer_name();
    }
}

impl AppConfig {
    pub fn load() -> Result<Self> {
        let path = paths::config_path();
        if !path.exists() {
            return Ok(Self::default());
        }
        let text = std::fs::read_to_string(&path)?;
        let cfg: Self = serde_json::from_str(&text)?;
        Ok(cfg)
    }

    pub fn save(&self) -> Result<()> {
        paths::ensure_data_dir()?;
        let path = paths::config_path();
        let text = serde_json::to_string_pretty(self)?;
        std::fs::write(&path, text)?;
        Ok(())
    }

    pub fn smb_password(&self) -> Result<String> {
        secrets::unprotect(&self.smb_password_blob)
    }

    pub fn sftp_password(&self) -> Result<String> {
        secrets::unprotect(&self.sftp_password_blob)
    }

    pub fn ftp_password(&self) -> Result<String> {
        secrets::unprotect(&self.ftp_password_blob)
    }

    pub fn set_smb_password(&mut self, password: &str) -> Result<()> {
        self.smb_password_blob = secrets::protect(password)?;
        Ok(())
    }

    pub fn set_sftp_password(&mut self, password: &str) -> Result<()> {
        self.sftp_password_blob = secrets::protect(password)?;
        Ok(())
    }

    pub fn set_ftp_password(&mut self, password: &str) -> Result<()> {
        self.ftp_password_blob = secrets::protect(password)?;
        Ok(())
    }

    pub fn require_password(password: &str) -> Result<()> {
        crate::credentials::validate_password(crate::credentials::AccountKind::Smb, password)
    }
}
