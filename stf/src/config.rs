use crate::error::{Result, StfError};
use crate::paths;
use crate::secrets;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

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
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            scan_folder: paths::default_scan_folder(),
            smb_share: "StFScan".into(),
            smb_user: "StFScan".into(),
            smb_password_blob: String::new(),
            smb_ready: false,
            sftp_enabled: false,
            sftp_port: 22,
            sftp_user: "stfscan".into(),
            sftp_password_blob: String::new(),
            sftp_legacy_algorithms: false,
            ftp_enabled: false,
            ftp_port: 21,
            ftp_user: "stfscan".into(),
            ftp_password_blob: String::new(),
            ftp_pasv_start: 50000,
            ftp_pasv_end: 50100,
            start_with_windows: false,
            minimize_to_tray: true,
        }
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
        if password.trim().is_empty() {
            return Err(StfError::new("請設定密碼，不可空白。"));
        }
        if password.len() < 8 {
            return Err(StfError::new("密碼至少 8 個字元。"));
        }
        Ok(())
    }
}
