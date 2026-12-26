use crate::error::{Result, StfError};
use crate::firewall::{self, RULE_SMB};
use crate::netinfo;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use crate::hidden::hidden_command;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct SmbState {
    pub folder: String,
    pub share: String,
    pub user: String,
    pub created_user: bool,
    pub created_share: bool,
    pub created_firewall: bool,
    pub granted_acl: bool,
    #[serde(default)]
    pub reused: bool,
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

pub fn save_reused_state(state: &SmbState) -> Result<()> {
    save_state(state)
}

pub fn is_admin() -> bool {
    #[cfg(windows)]
    {
        hidden_command("fltmc")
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
    crate::credentials::validate_username(crate::credentials::AccountKind::Smb, user)?;
    crate::credentials::validate_password(crate::credentials::AccountKind::Smb, password)?;
    if share.trim().is_empty() || share.chars().any(|c| "\\/:*?\"<>|".contains(c)) {
        return Err(StfError::new("共用名稱不可空白，也不可包含 \\ / : * ? \" < > |。"));
    }
    #[cfg(not(windows))]
    {
        let _ = (folder, share, user, password);
        return Err(StfError::new("SMB 共用只能在 Windows 上建立。"));
    }
    #[cfg(windows)]
    {
        if !is_admin() {
            return Err(StfError::new("建立 SMB 共用需要系統管理員權限。"));
        }
        let previous = load_state();
        if let Some(prev) = &previous {
            if prev.created_user && !prev.user.eq_ignore_ascii_case(user) {
                return Err(StfError::new(
                    "目前已有 StF 建立的掃描帳戶。若要改用別的名稱，請先按「復原 SMB 設定」。",
                ));
            }
        }
        let owned = previous
            .as_ref()
            .map(|s| s.created_user && s.user.eq_ignore_ascii_case(user))
            .unwrap_or(false);
        if user_exists(user) && !owned {
            return Err(StfError::new(format!(
                "「{user}」已經是這台電腦上的帳戶。StF 不會更改既有帳戶的密碼。請改用另一個尚未使用的名稱。"
            )));
        }

        check_share_folder(folder)?;
        std::fs::create_dir_all(folder)?;
        let mut state = previous.unwrap_or_default();
        state.folder = folder.to_string_lossy().into_owned();
        state.share = share.to_string();
        state.user = user.to_string();

        ensure_server_service()?;
        let created_now = ensure_local_user(user, password, owned)?;
        if created_now {
            state.created_user = true;
        }
        // Record ownership immediately so a later failure can still be undone.
        save_state(&state)?;
        grant_folder(folder, user)?;
        state.granted_acl = true;
        save_state(&state)?;
        create_share_access(folder, share, user, "FULL", state.created_share && !state.reused)?;
        state.created_share = true;
        save_state(&state)?;
        if !state.created_firewall && !firewall::rule_exists(RULE_SMB) {
            firewall::add_tcp_rule(RULE_SMB, "445")?;
            state.created_firewall = true;
        }
        save_state(&state)?;
        Ok(info_from(folder, share, user))
    }
}

/// Create a share for an account that already exists. The password is checked once
/// and the account password is never changed.
pub fn setup_share_existing_user(folder: &Path, share: &str, user: &str, password: &str) -> Result<SmbInfo> {
    crate::credentials::validate_username(crate::credentials::AccountKind::Smb, user)?;
    if share.trim().is_empty() || share.chars().any(|c| "\\/:*?\"<>|".contains(c)) {
        return Err(StfError::new("共用名稱不可空白，也不可包含 \\ / : * ? \" < > |。"));
    }
    if !crate::shares::usable_account(user) {
        return Err(StfError::new("Everyone 或 Guest 不能當作掃描帳戶。"));
    }
    #[cfg(not(windows))]
    {
        let _ = (folder, share, user, password);
        return Err(StfError::new("SMB 共用只能在 Windows 上建立。"));
    }
    #[cfg(windows)]
    {
        if !is_admin() {
            return Err(StfError::new("建立 SMB 共用需要系統管理員權限。"));
        }
        if !user_exists(user) {
            return Err(StfError::new(format!(
                "找不到帳戶「{user}」。請改用「建立 SMB 共用」，由 StF 建立新帳戶。"
            )));
        }
        let owned = load_state()
            .map(|state| state.created_user && state.user.eq_ignore_ascii_case(user))
            .unwrap_or(false);
        if owned {
            return Err(StfError::new(
                "這個帳戶是 StF 建立的。請用「建立 SMB 共用」，不要走既有帳戶流程。",
            ));
        }
        crate::shares::verify_password_once(user, password)?;
        check_share_folder(folder)?;
        std::fs::create_dir_all(folder)?;
        let mut state = load_state().unwrap_or_default();
        state.folder = folder.to_string_lossy().into_owned();
        state.share = share.to_string();
        state.user = user.to_string();
        state.created_user = false;
        state.reused = false;
        ensure_server_service()?;
        save_state(&state)?;
        grant_folder(folder, user)?;
        state.granted_acl = true;
        save_state(&state)?;
        create_share_access(folder, share, user, "CHANGE", state.created_share)?;
        state.created_share = true;
        save_state(&state)?;
        if !state.created_firewall && !firewall::rule_exists(RULE_SMB) {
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
        // A share or account that was already on the computer is left untouched.
        if state.created_share && !state.reused {
            let _ = hidden_command("net")
                .args(["share", &state.share, "/delete", "/y"])
                .status();
        }
        if state.granted_acl && !state.reused {
            let _ = hidden_command("icacls")
                .args([&state.folder, "/remove", &state.user])
                .status();
        }
        if state.created_user && !state.reused {
            // A deleted account can leave an SMB session for the old SID. Recreating the same
            // name makes a new SID, and localhost may reuse that old session and deny access.
            close_sessions_for_user(&state.user);
            delete_local_user(&state.user);
            close_sessions_for_user(&state.user);
        }
        if state.created_firewall {
            let _ = firewall::delete_rule(RULE_SMB);
        }
        let _ = std::fs::remove_file(state_path());
        Ok(())
    }
}

/// Create a temporary local account with the given password and report the Windows status.
/// The account is deleted before returning. Used by CI to compare password-policy cases.
pub fn probe_password(user: &str, password: &str) -> u32 {
    #[cfg(windows)]
    {
        delete_local_user(user);
        let added = add_user_raw(user, password);
        if added == 0 {
            delete_local_user(user);
            return 0;
        }
        // Also try the long-password path: create with a short password, then set the real one.
        let short = "Aa1#probe9";
        let created = add_user_raw(user, short);
        if created != 0 {
            return added;
        }
        let set = set_password_raw(user, password);
        delete_local_user(user);
        if set == 0 { 0 } else { set }
    }
    #[cfg(not(windows))]
    {
        let _ = (user, password);
        1
    }
}

#[cfg(windows)]
fn add_user_raw(user: &str, password: &str) -> u32 {
    use windows_sys::Win32::NetworkManagement::NetManagement::{
        NetUserAdd, UF_DONT_EXPIRE_PASSWD, UF_NORMAL_ACCOUNT, UF_SCRIPT, USER_INFO_1, USER_PRIV_USER,
    };
    let mut name = wide(user);
    let mut pass = wide(password);
    let mut comment = wide("StF probe");
    let info = USER_INFO_1 {
        usri1_name: name.as_mut_ptr(),
        usri1_password: pass.as_mut_ptr(),
        usri1_password_age: 0,
        usri1_priv: USER_PRIV_USER,
        usri1_home_dir: std::ptr::null_mut(),
        usri1_comment: comment.as_mut_ptr(),
        usri1_flags: UF_SCRIPT | UF_DONT_EXPIRE_PASSWD | UF_NORMAL_ACCOUNT,
        usri1_script_path: std::ptr::null_mut(),
    };
    let mut parm = 0u32;
    unsafe { NetUserAdd(std::ptr::null(), 1, &info as *const USER_INFO_1 as *const u8, &mut parm) }
}

#[cfg(windows)]
fn set_password_raw(user: &str, password: &str) -> u32 {
    use windows_sys::Win32::NetworkManagement::NetManagement::{NetUserSetInfo, USER_INFO_1003};
    let name = wide(user);
    let mut pass = wide(password);
    let info = USER_INFO_1003 {
        usri1003_password: pass.as_mut_ptr(),
    };
    let mut parm = 0u32;
    unsafe {
        NetUserSetInfo(
            std::ptr::null(),
            name.as_ptr(),
            1003,
            &info as *const USER_INFO_1003 as *const u8,
            &mut parm,
        )
    }
}

pub fn lanman_running() -> bool {
    let query = hidden_command("sc").args(["query", "LanmanServer"]).output();
    match query {
        Ok(q) => String::from_utf8_lossy(&q.stdout).contains("RUNNING"),
        Err(_) => false,
    }
}

pub fn share_exists(share: &str) -> bool {
    hidden_command("net")
        .args(["share", share])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

pub fn user_exists(user: &str) -> bool {
    #[cfg(windows)]
    {
        user_exists_api(user)
    }
    #[cfg(not(windows))]
    {
        let _ = user;
        false
    }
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
    let _ = hidden_command("sc").args(["config", "LanmanServer", "start=", "auto"]).status();
    let out = hidden_command("net").args(["start", "LanmanServer"]).output();
    match out {
        Ok(o) if o.status.success() => Ok(()),
        Ok(o) => {
            let text = String::from_utf8_lossy(&o.stdout).to_string()
                + &String::from_utf8_lossy(&o.stderr);
            if text.contains("already") || text.contains("已經啟動") || text.contains("已經開始") {
                Ok(())
            } else {
                // Service may already be running; `net start` then returns a non-zero code.
                let query = hidden_command("sc").args(["query", "LanmanServer"]).output();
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
fn ensure_local_user(user: &str, password: &str, owned: bool) -> Result<bool> {
    if owned {
        set_local_password(user, password)?;
        Ok(false)
    } else {
        create_local_user(user, password)?;
        Ok(true)
    }
}

#[cfg(windows)]
fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

#[cfg(windows)]
fn user_exists_api(user: &str) -> bool {
    use windows_sys::Win32::NetworkManagement::NetManagement::{
        NetApiBufferFree, NetUserGetInfo,
    };
    let name = wide(user);
    let mut buf: *mut u8 = std::ptr::null_mut();
    let status = unsafe { NetUserGetInfo(std::ptr::null(), name.as_ptr(), 1, &mut buf) };
    if !buf.is_null() {
        unsafe {
            NetApiBufferFree(buf as _);
        }
    }
    status == 0
}

#[cfg(windows)]
fn create_local_user(user: &str, password: &str) -> Result<()> {
    use windows_sys::Win32::NetworkManagement::NetManagement::{
        NetUserAdd, UF_DONT_EXPIRE_PASSWD, UF_NORMAL_ACCOUNT, UF_SCRIPT, USER_INFO_1, USER_PRIV_USER,
    };
    // The runner accepted an unrelated password longer than 14 characters through
    // NetUserAdd. A temporary password is unnecessary, and the earlier failure was
    // the complexity rule against a password that contained the account name.
    let mut name = wide(user);
    let mut pass = wide(password);
    let mut comment = wide("StF Scan to Folder dedicated account");
    let info = USER_INFO_1 {
        usri1_name: name.as_mut_ptr(),
        usri1_password: pass.as_mut_ptr(),
        usri1_password_age: 0,
        usri1_priv: USER_PRIV_USER,
        usri1_home_dir: std::ptr::null_mut(),
        usri1_comment: comment.as_mut_ptr(),
        usri1_flags: UF_SCRIPT | UF_DONT_EXPIRE_PASSWD | UF_NORMAL_ACCOUNT,
        usri1_script_path: std::ptr::null_mut(),
    };
    let mut parm = 0u32;
    let status = unsafe {
        NetUserAdd(
            std::ptr::null(),
            1,
            &info as *const USER_INFO_1 as *const u8,
            &mut parm,
        )
    };
    if status != 0 {
        return Err(account_error(status, "建立掃描專用帳戶失敗", user, password));
    }
    Ok(())
}

#[cfg(windows)]
fn set_local_password(user: &str, password: &str) -> Result<()> {
    use windows_sys::Win32::NetworkManagement::NetManagement::{NetUserSetInfo, USER_INFO_1003};
    let name = wide(user);
    let mut pass = wide(password);
    let info = USER_INFO_1003 {
        usri1003_password: pass.as_mut_ptr(),
    };
    let mut parm = 0u32;
    let status = unsafe {
        NetUserSetInfo(
            std::ptr::null(),
            name.as_ptr(),
            1003,
            &info as *const USER_INFO_1003 as *const u8,
            &mut parm,
        )
    };
    if status == 0 {
        Ok(())
    } else {
        Err(account_error(status, "更新掃描專用帳戶密碼失敗", user, password))
    }
}

#[cfg(windows)]
fn delete_local_user(user: &str) {
    use windows_sys::Win32::NetworkManagement::NetManagement::NetUserDel;
    let name = wide(user);
    unsafe {
        NetUserDel(std::ptr::null(), name.as_ptr());
    }
}

/// Close SMB sessions for one local account. Other accounts' sessions are left alone.
#[cfg(windows)]
fn close_sessions_for_user(user: &str) {
    use windows_sys::Win32::NetworkManagement::NetManagement::{
        NetApiBufferFree, MAX_PREFERRED_LENGTH,
    };
    use windows_sys::Win32::Storage::FileSystem::{NetSessionDel, NetSessionEnum, SESSION_INFO_502};
    let want = user.to_lowercase();
    let mut resume = 0u32;
    loop {
        let mut buf: *mut u8 = std::ptr::null_mut();
        let mut read = 0u32;
        let mut total = 0u32;
        let status = unsafe {
            NetSessionEnum(
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null(),
                502,
                &mut buf,
                MAX_PREFERRED_LENGTH,
                &mut read,
                &mut total,
                &mut resume,
            )
        };
        if buf.is_null() {
            break;
        }
        let rows = unsafe { std::slice::from_raw_parts(buf as *const SESSION_INFO_502, read as usize) };
        let mut victims = Vec::new();
        for row in rows {
            let name = unsafe { pwstr_to_string(row.sesi502_username) };
            let short = name.rsplit(['\\', '/']).next().unwrap_or(&name).to_lowercase();
            if short == want {
                victims.push((
                    unsafe { pwstr_to_string(row.sesi502_cname) },
                    name,
                ));
            }
        }
        unsafe {
            NetApiBufferFree(buf as _);
        }
        for (client, name) in victims {
            // NetSessionDel expects the client name to start with \\.
            let client_unc = if client.starts_with("\\\\") {
                client.clone()
            } else {
                format!("\\\\{client}")
            };
            let short = name.rsplit(['\\', '/']).next().unwrap_or(&name).to_string();
            for client_name in [client.as_str(), client_unc.as_str()] {
                let client_w = wide(client_name);
                for user_name in [name.as_str(), short.as_str()] {
                    let name_w = wide(user_name);
                    unsafe {
                        NetSessionDel(std::ptr::null(), client_w.as_ptr(), name_w.as_ptr());
                    }
                }
            }
        }
        // Also drop every session for this account, regardless of client-name format.
        for user_name in [user, &format!(".\\{user}")] {
            let name_w = wide(user_name);
            unsafe {
                NetSessionDel(std::ptr::null(), std::ptr::null(), name_w.as_ptr());
            }
        }
        if status != 234 || read == 0 {
            break;
        }
    }
}

#[cfg(windows)]
unsafe fn pwstr_to_string(ptr: *const u16) -> String {
    if ptr.is_null() {
        return String::new();
    }
    let mut len = 0usize;
    while *ptr.add(len) != 0 {
        len += 1;
    }
    String::from_utf16_lossy(std::slice::from_raw_parts(ptr, len))
}

#[cfg(windows)]
fn account_error(status: u32, prefix: &str, user: &str, password: &str) -> StfError {
    use windows_sys::Win32::NetworkManagement::NetManagement::{
        NERR_BadUsername, NERR_PasswordFilterError, NERR_PasswordHistConflict, NERR_PasswordTooLong,
        NERR_PasswordTooShort, NERR_UserExists,
    };
    let detail = if status == NERR_BadUsername {
        "使用者名稱不符合 Windows 規則。"
    } else if status == NERR_UserExists {
        "這個名稱已經有帳戶。請改用另一個名稱。"
    } else if status == NERR_PasswordTooShort || status == NERR_PasswordTooLong || status == 86 || status == 1325 {
        if crate::credentials::password_contains_account(user, password) {
            "Windows 拒絕了這組密碼。密碼包含帳戶名稱或其中一段，不符合這台電腦的密碼原則。請換一組不含帳戶名稱的密碼。StF 不會更改電腦的密碼原則。"
        } else {
            "這台電腦的 Windows 密碼原則不接受這組密碼。可能是長度不夠，或缺少大寫、小寫、數字、符號其中幾類。請換一組密碼。StF 不會更改電腦的密碼原則，也不會自動改用別的密碼。"
        }
    } else if status == NERR_PasswordHistConflict {
        "這個密碼最近用過，Windows 不接受。請換一個密碼。"
    } else if status == NERR_PasswordFilterError {
        "密碼不符合這台電腦的 Windows 密碼原則。請改用較長、並包含大小寫或數字的密碼。"
    } else if status == 5 {
        "沒有權限建立或修改帳戶。請以系統管理員身分再試一次。"
    } else {
        "Windows 拒絕了這組帳戶設定。"
    };
    StfError::new(format!("{prefix}：{detail}（Windows 代碼 {status}）"))
}

pub fn check_share_folder(folder: &Path) -> Result<()> {
    let text = folder.to_string_lossy();
    if text.len() >= 2 && text.as_bytes()[1] == b':' {
        let root = format!("{}\\", &text[..2]);
        if !Path::new(&root).is_dir() {
            return Err(StfError::new(format!("找不到磁碟 {}。請改選這台電腦上的固定磁碟。", &text[..2])));
        }
        let probe_dir = if folder.is_dir() {
            folder.to_path_buf()
        } else {
            PathBuf::from(&root)
        };
        let probe = probe_dir.join(".stf-write-test");
        if std::fs::write(&probe, b"x").is_err() {
            return Err(StfError::new(format!(
                "磁碟 {} 不能寫入，可能是唯讀或沒有權限。請改選其他磁碟。",
                &text[..2]
            )));
        }
        let _ = std::fs::remove_file(&probe);
    }
    if let Some(fs) = crate::drives::volume_file_system(folder) {
        let upper = fs.to_ascii_uppercase();
        if upper != "NTFS" {
            return Err(StfError::new(format!(
                "這個磁碟的格式是 {fs}，不是 NTFS。Windows 無法在這種磁碟上設定帳戶權限，所以不能當作掃描共用。請改選 NTFS 磁碟。"
            )));
        }
    }
    Ok(())
}

/// Point an StF-created share at a new folder. On failure the old share stays usable.
pub fn retarget_share(new_folder: &Path) -> Result<String> {
    #[cfg(not(windows))]
    {
        let _ = new_folder;
        return Err(StfError::new("SMB 共用只能在 Windows 上更新。"));
    }
    #[cfg(windows)]
    {
        if !is_admin() {
            return Err(StfError::new("更新 SMB 共用需要系統管理員權限。"));
        }
        let Some(mut state) = load_state() else {
            return Err(StfError::new("沒有由 StF 建立的共用可以更新。"));
        };
        if state.reused || !state.created_share {
            return Err(StfError::new("這是電腦原有的共用。StF 不會搬動它，也不會改它的路徑。"));
        }
        check_share_folder(new_folder)?;
        std::fs::create_dir_all(new_folder)?;
        grant_folder(new_folder, &state.user)?;
        let old_folder = state.folder.clone();
        let share = state.share.clone();
        let user = state.user.clone();
        let _ = hidden_command("net").args(["share", &share, "/delete", "/y"]).status();
        if let Err(err) = create_share_access(new_folder, &share, &user, "FULL", false) {
            let _ = create_share_access(Path::new(&old_folder), &share, &user, "FULL", false);
            let _ = hidden_command("icacls")
                .args([new_folder.to_string_lossy().as_ref(), "/remove", &user])
                .status();
            return Err(StfError::new(format!(
                "無法把共用改到新資料夾，已維持原本的共用。{}",
                err.message
            )));
        }
        if state.granted_acl {
            let _ = hidden_command("icacls")
                .args([old_folder.as_str(), "/remove", &user])
                .status();
        }
        state.folder = new_folder.to_string_lossy().into_owned();
        state.granted_acl = true;
        save_state(&state)?;
        Ok(old_folder)
    }
}

#[cfg(windows)]
fn grant_folder(folder: &Path, user: &str) -> Result<()> {
    let folder_s = folder.to_string_lossy();
    let grant = format!("{user}:(OI)(CI)M");
    let out = hidden_command("icacls")
        .args([folder_s.as_ref(), "/grant", &grant])
        .output()
        .map_err(|e| StfError::new(format!("無法設定資料夾權限：{e}")))?;
    if !out.status.success() {
        return Err(StfError::new("無法設定掃描資料夾權限。"));
    }
    Ok(())
}

#[cfg(windows)]
fn create_share_access(folder: &Path, share: &str, user: &str, access: &str, already_ours: bool) -> Result<()> {
    if share_exists(share) {
        if already_ours {
            return Ok(());
        }
        return Err(StfError::new(format!(
            "共用「{share}」已經存在。StF 不會刪除或改寫原有的共用。若要沿用，請在接收設定選擇它。"
        )));
    }
    let share_arg = format!("{share}={}", folder.display());
    let grant = format!("/GRANT:{user},{access}");
    let out = hidden_command("net")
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

pub fn request_elevation(args: &[String]) -> Result<std::sync::mpsc::Receiver<crate::elevate::ElevatedResult>> {
    let action = args
        .first()
        .map(String::as_str)
        .ok_or_else(|| StfError::new("沒有指定要執行的系統管理員操作。"))?;
    crate::elevate::request_elevation(action)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn existing_user_share_state_does_not_own_the_account() {
        let state = SmbState {
            folder: "C:\\SCAN".into(),
            share: "SCAN".into(),
            user: "scanner".into(),
            created_user: false,
            created_share: true,
            created_firewall: true,
            granted_acl: true,
            reused: false,
        };
        assert!(!state.created_user);
        assert!(state.created_share);
        assert!(state.granted_acl);
        assert!(!state.reused);
        let text = serde_json::to_string(&state).unwrap();
        let parsed: SmbState = serde_json::from_str(&text).unwrap();
        assert!(!parsed.created_user);
        assert!(parsed.created_share);
        assert!(parsed.granted_acl);
        assert!(!parsed.reused);
    }
}
