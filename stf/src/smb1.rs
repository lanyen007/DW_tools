//! Optional SMB1 feature switch. Creating a share never turns SMB1 on.

use crate::error::{Result, StfError};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Smb1State {
    Enabled,
    Disabled,
    DisabledWithPayloadRemoved,
    EnablePending,
    DisablePending,
    Unknown,
}

impl Smb1State {
    pub fn label(self) -> &'static str {
        match self {
            Self::Enabled => "已開啟",
            Self::Disabled => "已關閉",
            Self::DisabledWithPayloadRemoved => "已關閉，而且系統已移除 SMB1 元件",
            Self::EnablePending => "已要求開啟，重新開機後才會生效",
            Self::DisablePending => "已要求關閉，重新開機後才會生效",
            Self::Unknown => "無法判斷",
        }
    }

    pub fn is_enabled(self) -> bool {
        matches!(self, Self::Enabled)
    }
}

pub fn parse_state(text: &str) -> Smb1State {
    let mut found = Smb1State::Unknown;
    for raw in text.lines() {
        let line = raw.trim();
        let value = line
            .strip_prefix("State")
            .or_else(|| line.strip_prefix("狀態"))
            .map(|rest| rest.trim_start_matches([':', ' ', '\t']).trim())
            .unwrap_or(line);
        let state = match value {
            "Enabled" | "已啟用" => Smb1State::Enabled,
            "Disabled" | "已停用" => Smb1State::Disabled,
            "DisabledWithPayloadRemoved" | "Disabled with Payload Removed" => {
                Smb1State::DisabledWithPayloadRemoved
            }
            "EnablePending" | "Enable Pending" => Smb1State::EnablePending,
            "DisablePending" | "Disable Pending" => Smb1State::DisablePending,
            _ => continue,
        };
        found = state;
    }
    if found == Smb1State::Unknown {
        let compact = text.replace([' ', '\r', '\n', '\t'], "");
        found = match compact.as_str() {
            "Enabled" => Smb1State::Enabled,
            "Disabled" => Smb1State::Disabled,
            "DisabledWithPayloadRemoved" => Smb1State::DisabledWithPayloadRemoved,
            "EnablePending" => Smb1State::EnablePending,
            "DisablePending" => Smb1State::DisablePending,
            _ => Smb1State::Unknown,
        };
    }
    found
}

pub fn query_status() -> Result<Smb1State> {
    #[cfg(windows)]
    {
        let output = crate::hidden::hidden_command("powershell")
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                "(Get-WindowsOptionalFeature -Online -FeatureName SMB1Protocol).State.ToString()",
            ])
            .output()
            .map_err(|e| StfError::new(format!("無法查詢 SMB1 狀態：{e}")))?;
        let text = format!(
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        if !output.status.success() && parse_state(&text) == Smb1State::Unknown {
            return Err(StfError::new(
                "無法查詢 SMB1 狀態。請以系統管理員身分再試，或稍後再檢查。",
            ));
        }
        Ok(parse_state(&text))
    }
    #[cfg(not(windows))]
    {
        Err(StfError::new("SMB1 狀態只能在 Windows 上查詢。"))
    }
}

pub fn set_enabled(enable: bool) -> Result<Smb1State> {
    #[cfg(windows)]
    {
        if !crate::smb::is_admin() {
            return Err(StfError::new("變更 SMB1 需要系統管理員權限。"));
        }
        let command = if enable {
            "Enable-WindowsOptionalFeature -Online -FeatureName SMB1Protocol -NoRestart | Out-Null"
        } else {
            "Disable-WindowsOptionalFeature -Online -FeatureName SMB1Protocol -NoRestart | Out-Null"
        };
        let output = crate::hidden::hidden_command("powershell")
            .args(["-NoProfile", "-NonInteractive", "-Command", command])
            .output()
            .map_err(|e| StfError::new(format!("無法變更 SMB1：{e}")))?;
        if !output.status.success() {
            return Err(StfError::new(
                "無法變更 SMB1。StF 不會自動重新開機，也不會關閉防火牆。",
            ));
        }
        query_status()
    }
    #[cfg(not(windows))]
    {
        let _ = enable;
        Err(StfError::new("SMB1 只能在 Windows 上變更。"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_every_known_state() {
        assert_eq!(parse_state("Enabled"), Smb1State::Enabled);
        assert_eq!(parse_state("Disabled\r\n"), Smb1State::Disabled);
        assert_eq!(
            parse_state("State : DisabledWithPayloadRemoved"),
            Smb1State::DisabledWithPayloadRemoved
        );
        assert_eq!(parse_state("EnablePending"), Smb1State::EnablePending);
        assert_eq!(parse_state("Disable Pending"), Smb1State::DisablePending);
        assert_eq!(
            parse_state("Feature Name : SMB1Protocol\nState : Disabled with Payload Removed\n"),
            Smb1State::DisabledWithPayloadRemoved
        );
    }

    #[test]
    #[cfg(windows)]
    #[test]
    fn windows_smb1_query_is_read_only() {
        let state = query_status().expect("SMB1 status query");
        assert_ne!(state.label(), "");
        if state != Smb1State::Enabled {
            assert!(!state.is_enabled());
        }
    }

    #[test]
    fn unknown_text_is_not_reported_as_enabled() {
        assert_eq!(parse_state(""), Smb1State::Unknown);
        assert_eq!(parse_state("EnablePendingSomething"), Smb1State::Unknown);
        assert!(!parse_state("Disabled").is_enabled());
        assert!(!parse_state("EnablePending").is_enabled());
        assert!(!parse_state("not a state").is_enabled());
        assert!(parse_state("Enabled").is_enabled());
    }
}
