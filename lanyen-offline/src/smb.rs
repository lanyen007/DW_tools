use crate::console;
use crate::print::ps_env;
use std::fs;
use std::path::Path;
use std::process::Command;

pub struct ShareResult {
    pub folder: String,
    pub share: String,
    pub user: String,
    pub password: String,
    pub computer: String,
}

fn computer_name() -> String {
    std::env::var("COMPUTERNAME").unwrap_or_else(|_| "PC".into())
}

pub fn default_scan_folder() -> String {
    if Path::new("D:\\").is_dir() {
        "D:\\scan".into()
    } else {
        "C:\\scan".into()
    }
}

pub fn create_share(folder: &str, share: &str, user: &str, password: &str, use_current: bool) -> Result<ShareResult, String> {
    fs::create_dir_all(folder).map_err(|e| format!("無法建立資料夾：{e}"))?;
    let pc = computer_name();
    let access = if use_current {
        std::env::var("USERNAME").unwrap_or_else(|_| user.to_string())
    } else {
        // create or update local user via net.exe argument array
        let exists = Command::new("net")
            .args(["user", user])
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false);
        let status = if exists {
            Command::new("net").args(["user", user, password]).status()
        } else {
            Command::new("net")
                .args(["user", user, password, "/add", "/passwordchg:no", "/expires:never"])
                .status()
        };
        match status {
            Ok(s) if s.success() => {}
            Ok(_) => return Err("建立或更新本機使用者失敗。".into()),
            Err(e) => return Err(e.to_string()),
        }
        let _ = Command::new("net").args(["user", user, "/active:yes"]).status();
        format!("{pc}\\{user}")
    };

    let _ = Command::new("icacls")
        .args([folder, "/grant", &format!("{access}:(OI)(CI)M")])
        .status();

    // recreate share
    let _ = Command::new("net").args(["share", share, "/delete", "/y"]).status();
    let share_arg = format!("{share}={folder}");
    let grant = format!("/GRANT:{access},FULL");
    let out = Command::new("net")
        .args(["share", &share_arg, &grant])
        .output()
        .map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(format!(
            "建立共用失敗：{}",
            String::from_utf8_lossy(&out.stderr)
        ));
    }

    let _ = Command::new("netsh")
        .args([
            "advfirewall",
            "firewall",
            "set",
            "rule",
            "group=File and Printer Sharing",
            "new",
            "enable=Yes",
        ])
        .status();

    let script = r#"
try { Set-SmbServerConfiguration -EnableSMB2Protocol $true -Force -ErrorAction SilentlyContinue } catch {}
try { Set-SmbServerConfiguration -RequireSecuritySignature $false -EnableSecuritySignature $true -Force -ErrorAction SilentlyContinue } catch {}
"#;
    let _ = ps_env(script, &[]);

    console::ok(&format!("已建立 SMB 共用：\\\\{pc}\\{share} → {folder}"));
    Ok(ShareResult {
        folder: folder.to_string(),
        share: share.to_string(),
        user: if use_current {
            std::env::var("USERNAME").unwrap_or_default()
        } else {
            user.to_string()
        },
        password: if use_current { String::new() } else { password.to_string() },
        computer: pc,
    })
}

pub fn remove_share(share: &str, user: Option<&str>) -> Result<(), String> {
    let out = Command::new("net")
        .args(["share", share, "/delete", "/y"])
        .output()
        .map_err(|e| e.to_string())?;
    if !out.status.success() {
        console::warn(&format!(
            "移除共用：{}",
            String::from_utf8_lossy(&out.stdout)
        ));
    } else {
        console::ok(&format!("已移除共用：{share}"));
    }
    if let Some(u) = user {
        let _ = Command::new("net").args(["user", u, "/delete"]).status();
        console::ok(&format!("已刪除本機使用者：{u}"));
    }
    Ok(())
}

pub fn share_exists(share: &str) -> bool {
    // `net share <name>` returns success when that share exists. Do not parse localized text.
    Command::new("net")
        .args(["share", share])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}
