use crate::error::{Result, StfError};
use crate::firewall::{self, RULE_SMB};
use crate::netinfo;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct SmbState {
    pub folder: String,
    pub share: String,
    pub user: String,
    pub created_user: bool,
    pub created_share: bool,
    pub created_firewall: bool,
    pub granted_acl: bool,
}

#[derive(Debug, Clone)]
pub struct SmbInfo {
    pub computer: String,
    pub ip: String,
    pub share: String,
    pub folder: String,
    pub user: String,
    pub unc: String,
}

fn state_path() -> PathBuf {
    crate::paths::data_dir().join("smb-state.json")
}

pub fn load_state() -> Option<SmbState> {
    let text = std::fs::read_to_string(state_path()).ok()?;
    serde_json::from_str(&text).ok()
}

fn save_state(state: &SmbState) -> Result<()> {
    crate::paths::ensure_data_dir()?;
    std::fs::write(state_path(), serde_json::to_string_pretty(state)?)?;
    Ok(())
}

pub fn is_admin() -> bool {
    #[cfg(windows)]
    {
        Command::new("fltmc")
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
    }
    #[cfg(not(windows))]
    {
        false
    }
}

pub fn setup_share(folder: &Path, share: &str, user: &str, password: &str) -> Result<SmbInfo> {
    if password.is_empty() {
        return Err(StfError::new("SMB 密碼不可空白。"));
    }
    if user.eq_ignore_ascii_case("guest") || user.eq_ignore_ascii_case("anonymous") {
        return Err(StfError::new("不可使用 Guest 或匿名帳戶。"));
    }
    #[cfg(not(windows))]
    {
        let _ = (folder, share, user);
        return Err(StfError::new("SMB 共用只能在 Windows 上建立。"));
    }
    #[cfg(windows)]
    {
        if !is_admin() {
            return Err(StfError::new("建立 SMB 共用需要系統管理員權限。"));
        }
        std::fs::create_dir_all(folder)?;
        let mut state = SmbState {
            folder: folder.to_string_lossy().into_owned(),
            share: share.to_string(),
            user: user.to_string(),
            ..Default::default()
        };

        ensure_server_service()?;
        let created_user = ensure_local_user(user, password)?;
        state.created_user = created_user;
        grant_folder(folder, user)?;
        state.granted_acl = true;
        create_share(folder, share, user)?;
        state.created_share = true;
        if !firewall::rule_exists(RULE_SMB) {
            firewall::add_tcp_rule(RULE_SMB, "445")?;
            state.created_firewall = true;
        }
        save_state(&state)?;
        Ok(info_from(folder, share, user))
    }
}

pub fn undo_share() -> Result<()> {
    #[cfg(not(windows))]
    {
        return Err(StfError::new("SMB 共用只能在 Windows 上移除。"));
    }
    #[cfg(windows)]
    {
        if !is_admin() {
            return Err(StfError::new("移除 SMB 共用需要系統管理員權限。"));
        }
        let Some(state) = load_state() else {
            return Err(StfError::new("沒有由 StF 建立的共用紀錄可以復原。"));
        };
        if state.created_share {
            let _ = Command::new("net")
                .args(["share", &state.share, "/delete", "/y"])
                .status();
        }
        if state.granted_acl {
            let _ = Command::new("icacls")
                .args([&state.folder, "/remove", &state.user])
                .status();
        }
        if state.created_user {
            let _ = Command::new("net").args(["user", &state.user, "/delete"]).status();
        }
        if state.created_firewall {
            let _ = firewall::delete_rule(RULE_SMB);
        }
        let _ = std::fs::remove_file(state_path());
        Ok(())
    }
}

pub fn share_exists(share: &str) -> bool {
    Command::new("net")
        .args(["share", share])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

pub fn user_exists(user: &str) -> bool {
    Command::new("net")
        .args(["user", user])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

fn info_from(folder: &Path, share: &str, user: &str) -> SmbInfo {
    let computer = netinfo::computer_name();
    SmbInfo {
        ip: netinfo::primary_ipv4(),
        unc: format!("\\\\{computer}\\{share}"),
        computer,
        share: share.to_string(),
        folder: folder.to_string_lossy().into_owned(),
        user: user.to_string(),
    }
}

#[cfg(windows)]
fn ensure_server_service() -> Result<()> {
    let _ = Command::new("sc").args(["config", "LanmanServer", "start=", "auto"]).status();
    let out = Command::new("net").args(["start", "LanmanServer"]).output();
    match out {
        Ok(o) if o.status.success() => Ok(()),
        Ok(o) => {
            let text = String::from_utf8_lossy(&o.stdout).to_string()
                + &String::from_utf8_lossy(&o.stderr);
            if text.contains("already") || text.contains("已經啟動") || text.contains("已經開始") {
                Ok(())
            } else {
                // Service may already be running; `net start` then returns a non-zero code.
                let query = Command::new("sc").args(["query", "LanmanServer"]).output();
                if let Ok(q) = query {
                    let qtext = String::from_utf8_lossy(&q.stdout);
                    if qtext.contains("RUNNING") {
                        return Ok(());
                    }
                }
                Err(StfError::new("無法啟動 Windows 檔案共用服務。"))
            }
        }
        Err(e) => Err(StfError::new(format!("無法啟動 Windows 檔案共用服務：{e}"))),
    }
}

#[cfg(windows)]
fn ensure_local_user(user: &str, password: &str) -> Result<bool> {
    let existed = user_exists(user);
    let status = if existed {
        Command::new("net").args(["user", user, password]).status()
    } else {
        Command::new("net")
            .args([
                "user",
                user,
                password,
                "/add",
                "/passwordchg:no",
                "/expires:never",
                "/active:yes",
                "/comment:StF Scan to Folder dedicated account",
            ])
            .status()
    };
    match status {
        Ok(s) if s.success() => Ok(!existed),
        Ok(_) => Err(StfError::new("建立或更新掃描專用帳戶失敗。")),
        Err(e) => Err(StfError::new(format!("建立掃描專用帳戶失敗：{e}"))),
    }
}

#[cfg(windows)]
fn grant_folder(folder: &Path, user: &str) -> Result<()> {
    let folder_s = folder.to_string_lossy();
    let grant = format!("{user}:(OI)(CI)M");
    let out = Command::new("icacls")
        .args([folder_s.as_ref(), "/grant", &grant])
        .output()
        .map_err(|e| StfError::new(format!("無法設定資料夾權限：{e}")))?;
    if !out.status.success() {
        return Err(StfError::new("無法設定掃描資料夾權限。"));
    }
    Ok(())
}

#[cfg(windows)]
fn create_share(folder: &Path, share: &str, user: &str) -> Result<()> {
    if share_exists(share) {
        let _ = Command::new("net").args(["share", share, "/delete", "/y"]).status();
    }
    let share_arg = format!("{share}={}", folder.display());
    let grant = format!("/GRANT:{user},FULL");
    let out = Command::new("net")
        .args(["share", &share_arg, &grant])
        .output()
        .map_err(|e| StfError::new(format!("建立共用失敗：{e}")))?;
    if !out.status.success() {
        return Err(StfError::new(format!(
            "建立共用失敗：{}",
            String::from_utf8_lossy(&out.stderr)
        )));
    }
    Ok(())
}

pub fn request_elevation(args: &[String]) -> Result<()> {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        let exe = std::env::current_exe()?;
        let exe_w: Vec<u16> = exe.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
        let params = args
            .iter()
            .map(|a| format!("\"{}\"", a.replace('"', "")))
            .collect::<Vec<_>>()
            .join(" ");
        let params_w: Vec<u16> = params.encode_utf16().chain(std::iter::once(0)).collect();
        let verb: Vec<u16> = "runas".encode_utf16().chain(std::iter::once(0)).collect();
        let rc = unsafe {
            windows_sys::Win32::UI::Shell::ShellExecuteW(
                std::ptr::null_mut(),
                verb.as_ptr(),
                exe_w.as_ptr(),
                params_w.as_ptr(),
                std::ptr::null(),
                windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL,
            )
        };
        if (rc as isize) <= 32 {
            return Err(StfError::new("已取消系統管理員權限要求，SMB 共用沒有變更。"));
        }
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = args;
        Err(StfError::new("只能在 Windows 上要求系統管理員權限。"))
    }
}
