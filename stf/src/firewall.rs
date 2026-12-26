use crate::error::{Result, StfError};
#[cfg(windows)]
use crate::hidden::hidden_command;

pub const RULE_SMB: &str = "StF-SMB-In";
pub const RULE_SFTP: &str = "StF-SFTP-In";
pub const RULE_FTP: &str = "StF-FTP-In";
pub const RULE_FTP_PASV: &str = "StF-FTP-PASV-In";

pub fn rule_exists(name: &str) -> bool {
    #[cfg(windows)]
    {
        hidden_command("netsh")
            .args(["advfirewall", "firewall", "show", "rule", &format!("name={name}")])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
    }
    #[cfg(not(windows))]
    {
        let _ = name;
        false
    }
}

pub fn add_tcp_rule(name: &str, ports: &str) -> Result<()> {
    #[cfg(windows)]
    {
        let _ = delete_rule(name);
        let out = hidden_command("netsh")
            .args([
                "advfirewall",
                "firewall",
                "add",
                "rule",
                &format!("name={name}"),
                "dir=in",
                "action=allow",
                "protocol=TCP",
                &format!("localport={ports}"),
                "profile=domain,private",
                "enable=yes",
            ])
            .output()
            .map_err(|e| StfError::new(format!("無法設定防火牆規則：{e}")))?;
        if !out.status.success() {
            return Err(StfError::new(
                "無法加入防火牆規則。請以系統管理員身分再試一次。Windows 防火牆本身不會被關閉。",
            ));
        }
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = (name, ports);
        Err(StfError::new("防火牆設定只能在 Windows 上執行。"))
    }
}

pub fn delete_rule(name: &str) -> Result<()> {
    #[cfg(windows)]
    {
        let _ = hidden_command("netsh")
            .args([
                "advfirewall",
                "firewall",
                "delete",
                "rule",
                &format!("name={name}"),
            ])
            .status();
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = name;
        Ok(())
    }
}
