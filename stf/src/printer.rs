//! Default printer address and opening the copier web page.

use crate::error::{Result, StfError};
use std::net::Ipv4Addr;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrinterDetect {
    pub printer_name: String,
    pub port_name: String,
    pub host: Option<String>,
    pub note: String,
}

pub fn validate_web_host(host: &str) -> Result<String> {
    let host = host.trim().trim_end_matches('.').to_string();
    if host.is_empty() {
        return Err(StfError::new("請先輸入影印機 IP 或主機名稱。"));
    }
    if host.len() > 253 {
        return Err(StfError::new("影印機位址太長。"));
    }
    if host.parse::<Ipv4Addr>().is_ok() {
        return Ok(host);
    }
    let valid = host.split('.').all(|label| {
        !label.is_empty()
            && label.len() <= 63
            && label
                .chars()
                .all(|ch| ch.is_ascii_alphanumeric() || ch == '-')
            && !label.starts_with('-')
            && !label.ends_with('-')
    });
    if !valid || host.contains("..") {
        return Err(StfError::new(
            "影印機位址只能是 IPv4 或主機名稱，不能包含空白、斜線或其他符號。",
        ));
    }
    Ok(host)
}

pub fn web_url(host: &str) -> Result<String> {
    let host = validate_web_host(host)?;
    Ok(format!("http://{host}/"))
}

pub fn open_copier_page(host: &str) -> Result<String> {
    let url = web_url(host)?;
    #[cfg(windows)]
    {
        shell_open(&url)?;
        Ok(format!("已開啟 {url}"))
    }
    #[cfg(not(windows))]
    {
        let _ = url;
        Err(StfError::new("開啟影印機網頁只能在 Windows 上使用。"))
    }
}

pub fn detect_default_printer() -> PrinterDetect {
    #[cfg(windows)]
    {
        detect_windows()
    }
    #[cfg(not(windows))]
    {
        PrinterDetect {
            printer_name: String::new(),
            port_name: String::new(),
            host: None,
            note: "偵測預設印表機只能在 Windows 上使用。請手動輸入影印機 IP。".into(),
        }
    }
}

#[cfg(windows)]
fn detect_windows() -> PrinterDetect {
    let script = r#"
$printer = Get-CimInstance -ClassName Win32_Printer -Filter "Default = True" | Select-Object -First 1
if (-not $printer) { Write-Output "NONE"; exit 0 }
$portName = [string]$printer.PortName
$hostAddress = ''
$port = Get-CimInstance -ClassName Win32_TCPIPPrinterPort -Filter ("Name = '" + ($portName -replace "'","''") + "'") | Select-Object -First 1
if ($port) { $hostAddress = [string]$port.HostAddress }
Write-Output ("NAME=" + $printer.Name)
Write-Output ("PORT=" + $portName)
Write-Output ("HOST=" + $hostAddress)
"#;
    let output = crate::hidden::hidden_command("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", script])
        .output();
    let Ok(output) = output else {
        return PrinterDetect {
            printer_name: String::new(),
            port_name: String::new(),
            host: None,
            note: "無法查詢預設印表機。請手動輸入影印機 IP。".into(),
        };
    };
    let text = String::from_utf8_lossy(&output.stdout);
    if text.lines().any(|line| line.trim() == "NONE") {
        return PrinterDetect {
            printer_name: String::new(),
            port_name: String::new(),
            host: None,
            note: "這台電腦沒有預設印表機。請手動輸入影印機 IP。".into(),
        };
    }
    let mut name = String::new();
    let mut port = String::new();
    let mut host = String::new();
    for line in text.lines() {
        if let Some(value) = line.strip_prefix("NAME=") {
            name = value.trim().to_string();
        } else if let Some(value) = line.strip_prefix("PORT=") {
            port = value.trim().to_string();
        } else if let Some(value) = line.strip_prefix("HOST=") {
            host = value.trim().to_string();
        }
    }
    if let Ok(valid) = validate_web_host(&host) {
        return PrinterDetect {
            printer_name: name.clone(),
            port_name: port,
            host: Some(valid.clone()),
            note: format!("預設印表機「{name}」的位址是 {valid}。"),
        };
    }
    let kind = if port.to_ascii_uppercase().starts_with("WSD") {
        "WSD"
    } else if port.to_ascii_uppercase().starts_with("USB") || port.to_ascii_uppercase().contains("DOT4") {
        "USB"
    } else if port.is_empty() {
        "不明"
    } else {
        "非標準 TCP/IP"
    };
    PrinterDetect {
        printer_name: name.clone(),
        port_name: port.clone(),
        host: None,
        note: format!(
            "預設印表機「{name}」使用 {kind} 連接埠（{port}），讀不到 IP。請手動輸入影印機 IP。"
        ),
    }
}

#[cfg(windows)]
fn shell_open(url: &str) -> Result<()> {
    use std::os::windows::ffi::OsStrExt;
    let operation: Vec<u16> = std::ffi::OsStr::new("open")
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let target: Vec<u16> = std::ffi::OsStr::new(url)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let rc = unsafe {
        windows_sys::Win32::UI::Shell::ShellExecuteW(
            std::ptr::null_mut(),
            operation.as_ptr(),
            target.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL,
        )
    };
    if rc as isize <= 32 {
        return Err(StfError::new("無法開啟影印機網頁。"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_ipv4_and_hostname() {
        assert_eq!(validate_web_host("192.168.1.20").unwrap(), "192.168.1.20");
        assert_eq!(validate_web_host("ricoh-imc.local").unwrap(), "ricoh-imc.local");
        assert_eq!(web_url("10.0.0.8").unwrap(), "http://10.0.0.8/");
    }

    #[test]
    fn rejects_command_injection() {
        for bad in [
            "192.168.1.1 & calc",
            "http://192.168.1.1",
            "192.168.1.1/path",
            "192.168.1.1\"",
            "a b",
            "",
            "192.168.1.1;whoami",
        ] {
            assert!(validate_web_host(bad).is_err(), "{bad}");
        }
    }
}
