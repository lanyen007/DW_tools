use crate::console;
use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

/// Run a command, capture output, and stop waiting after `secs`.
/// Returns exit code and combined text. A timeout is an error, never a silent wait.
fn run_capture(mut cmd: Command, secs: u64, waiting_hint: Option<&str>) -> Result<(i32, String), String> {
    cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = cmd.spawn().map_err(|e| e.to_string())?;
    let mut stdout = child.stdout.take().ok_or_else(|| "無法讀取輸出".to_string())?;
    let mut stderr = child.stderr.take().ok_or_else(|| "無法讀取錯誤輸出".to_string())?;
    let out_thread = thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = stdout.read_to_end(&mut buf);
        buf
    });
    let err_thread = thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = stderr.read_to_end(&mut buf);
        buf
    });
    let start = Instant::now();
    let mut warned = false;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                let mut text = String::from_utf8_lossy(&out_thread.join().unwrap_or_default()).into_owned();
                text.push_str(&String::from_utf8_lossy(&err_thread.join().unwrap_or_default()));
                return Ok((status.code().unwrap_or(1), text));
            }
            Ok(None) => {}
            Err(e) => return Err(e.to_string()),
        }
        let elapsed = start.elapsed().as_secs();
        if !warned && elapsed >= 15 {
            if let Some(hint) = waiting_hint {
                console::warn(hint);
            }
            warned = true;
        }
        if elapsed >= secs {
            let _ = child.kill();
            let _ = child.wait();
            let mut text = String::from_utf8_lossy(&out_thread.join().unwrap_or_default()).into_owned();
            text.push_str(&String::from_utf8_lossy(&err_thread.join().unwrap_or_default()));
            return Err(format!(
                "等待超過 {secs} 秒仍未結束。若畫面上有「Windows 安全性」視窗，請先看該視窗是否在詢問是否安裝這個發行者的驅動。\n{text}"
            ));
        }
        thread::sleep(Duration::from_millis(200));
    }
}

fn windir() -> String {
    std::env::var("windir").unwrap_or_else(|_| "C:\\Windows".into())
}

fn pnputil() -> String {
    let sysnative = format!("{}\\SysNative\\pnputil.exe", windir());
    if Path::new(&sysnative).is_file() {
        sysnative
    } else {
        format!("{}\\System32\\pnputil.exe", windir())
    }
}

fn powershell() -> String {
    let sysnative = format!("{}\\SysNative\\WindowsPowerShell\\v1.0\\powershell.exe", windir());
    if Path::new(&sysnative).is_file() {
        sysnative
    } else {
        format!("{}\\System32\\WindowsPowerShell\\v1.0\\powershell.exe", windir())
    }
}

/// Run a constant PowerShell snippet. User values go in environment variables, never into the command string.
pub fn ps_env(script: &str, vars: &[(&str, &str)]) -> Result<(i32, String), String> {
    let mut cmd = Command::new(powershell());
    cmd.args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-Command", script]);
    for (k, v) in vars {
        cmd.env(k, v);
    }
    run_capture(cmd, 90, None)
}

pub fn driver_in_store(name: &str) -> bool {
    let script = "if (Get-PrinterDriver -Name $env:LANYEN_DRV -ErrorAction SilentlyContinue) { exit 0 } else { exit 1 }";
    ps_env(script, &[("LANYEN_DRV", name)])
        .map(|(c, _)| c == 0)
        .unwrap_or(false)
}

pub fn add_driver_package(inf: &Path) -> Result<(), String> {
    let inf_s = inf.to_string_lossy().to_string();
    console::info("正在把驅動加入驅動存放區。");
    console::warn("若出現「Windows 安全性」視窗，請查看發行者後選擇是否安裝。程式會等待，不會在背景默默卡住。");
    let mut cmd = Command::new(pnputil());
    cmd.args(["/add-driver", &inf_s, "/install"]);
    let (code, text) = run_capture(
        cmd,
        300,
        Some("仍在等待驅動安裝。請檢查工作列或畫面後方是否有「Windows 安全性」確認視窗。"),
    )?;
    for line in text.lines() {
        println!("  {line}");
    }
    if code != 0 {
        return Err(format!("pnputil 結束代碼 {code}。驅動沒有加入存放區。"));
    }
    Ok(())
}

pub fn ensure_printer_driver(name: &str, alt: &str) -> Result<String, String> {
    if driver_in_store(name) {
        console::ok("驅動已存在，略過 Add-PrinterDriver");
        return Ok(name.to_string());
    }
    let script = "Add-PrinterDriver -Name $env:LANYEN_DRV -ErrorAction Stop";
    let (code, text) = ps_env(script, &[("LANYEN_DRV", name)])?;
    if code == 0 {
        return Ok(name.to_string());
    }
    if !alt.is_empty() {
        console::warn(&format!("改用備用名稱：{alt}"));
        if driver_in_store(alt) {
            return Ok(alt.to_string());
        }
        let (code2, text2) = ps_env(script, &[("LANYEN_DRV", alt)])?;
        if code2 == 0 {
            return Ok(alt.to_string());
        }
        return Err(format!("Add-PrinterDriver 失敗：{text2}"));
    }
    Err(format!("Add-PrinterDriver 失敗：{text}"))
}

pub fn ensure_tcp_port(ip: &str) -> Result<String, String> {
    if !crate::ipv4::is_ipv4(ip) {
        return Err(format!("IP 無效：{ip}"));
    }
    let port = format!("IP_{ip}");
    let script = r#"
if (-not (Get-PrinterPort -Name $env:LANYEN_PORT -ErrorAction SilentlyContinue)) {
  Add-PrinterPort -Name $env:LANYEN_PORT -PrinterHostAddress $env:LANYEN_IP -ErrorAction Stop
}
"#;
    let (code, text) = ps_env(script, &[("LANYEN_PORT", &port), ("LANYEN_IP", ip)])?;
    if code != 0 {
        return Err(format!("建立連接埠失敗：{text}"));
    }
    Ok(port)
}

pub fn set_port_raw_snmp(port: &str, ip: &str) -> Result<(), String> {
    let script = r#"
$cim = Get-CimInstance -Namespace root/StandardCimv2 -ClassName MSFT_PrinterPort -Filter ("Name='" + $env:LANYEN_PORT.Replace("'","''") + "'") -ErrorAction SilentlyContinue
if ($cim) {
  $props = @{ Protocol = 1; PortNumber = 9100; SNMPEnabled = $true }
  if ([string]::IsNullOrWhiteSpace([string]$cim.SNMPCommunity)) { $props['SNMPCommunity'] = 'public' }
  Set-CimInstance -InputObject $cim -Property $props -ErrorAction SilentlyContinue
} else {
  $w = Get-WmiObject -Class Win32_TCPIPPrinterPort -Filter ("Name='" + $env:LANYEN_PORT.Replace("'","''") + "'") -ErrorAction SilentlyContinue
  if ($w) {
    $w.Protocol = 1
    $w.PortNumber = 9100
    $w.SNMPEnabled = $true
    if ([string]::IsNullOrWhiteSpace([string]$w.SNMPCommunity)) { $w.SNMPCommunity = 'public' }
    $null = $w.Put()
  }
}
"#;
    let _ = ps_env(script, &[("LANYEN_PORT", port), ("LANYEN_IP", ip)])?;
    Ok(())
}

pub fn add_or_replace_printer(name: &str, driver: &str, port: &str, replace: bool) -> Result<(), String> {
    let script = if replace {
        r#"
$prev = Get-Printer -Name $env:LANYEN_PRN -ErrorAction SilentlyContinue
if ($prev) { Remove-Printer -Name $env:LANYEN_PRN -ErrorAction Stop }
Add-Printer -Name $env:LANYEN_PRN -DriverName $env:LANYEN_DRV -PortName $env:LANYEN_PORT -ErrorAction Stop
"#
    } else {
        r#"
$prev = Get-Printer -Name $env:LANYEN_PRN -ErrorAction SilentlyContinue
if ($prev) {
  if ($prev.DriverName -eq $env:LANYEN_DRV -and $prev.PortName -eq $env:LANYEN_PORT) { exit 0 }
}
Add-Printer -Name $env:LANYEN_PRN -DriverName $env:LANYEN_DRV -PortName $env:LANYEN_PORT -ErrorAction Stop
"#
    };
    let (code, text) = ps_env(
        script,
        &[
            ("LANYEN_PRN", name),
            ("LANYEN_DRV", driver),
            ("LANYEN_PORT", port),
        ],
    )?;
    if code != 0 {
        return Err(format!("新增印表機失敗：{text}"));
    }
    Ok(())
}

pub fn finish_queue(name: &str, set_default: bool, test_page: bool) {
    let script = r#"
try { Set-PrintConfiguration -PrinterName $env:LANYEN_PRN -Color $false -DuplexingMode OneSided -ErrorAction Stop; Write-Output 'BW' } catch { Write-Output ('BWFAIL ' + $_.Exception.Message) }
if ($env:LANYEN_DEFAULT -eq '1') {
  try { Set-ItemProperty -Path 'HKCU:\Software\Microsoft\Windows NT\CurrentVersion\Windows' -Name 'LegacyDefaultPrinterMode' -Value 1 -Type DWord -ErrorAction SilentlyContinue } catch {}
  try {
    $printer = Get-CimInstance -ClassName Win32_Printer -Filter ("Name='" + $env:LANYEN_PRN.Replace("'","''") + "'")
    Invoke-CimMethod -InputObject $printer -MethodName SetDefaultPrinter | Out-Null
    Write-Output 'DEFAULT'
  } catch { Write-Output ('DEFAULTFAIL ' + $_.Exception.Message) }
}
if ($env:LANYEN_TESTPAGE -eq '1') {
  Start-Sleep -Seconds 2
  try {
    $printer = Get-CimInstance -ClassName Win32_Printer -Filter ("Name='" + $env:LANYEN_PRN.Replace("'","''") + "'")
    $null = Invoke-CimMethod -InputObject $printer -MethodName PrintTestPage
    Write-Output 'TEST'
  } catch { Write-Output ('TESTFAIL ' + $_.Exception.Message) }
}
"#;
    match ps_env(
        script,
        &[
            ("LANYEN_PRN", name),
            ("LANYEN_DEFAULT", if set_default { "1" } else { "0" }),
            ("LANYEN_TESTPAGE", if test_page { "1" } else { "0" }),
        ],
    ) {
        Ok((_, text)) => {
            if text.contains("BW") && !text.contains("BWFAIL") {
                console::ok("已設定預設：黑白、單面");
            }
            if set_default {
                if text.contains("DEFAULT") && !text.contains("DEFAULTFAIL") {
                    console::ok("已設為預設印表機");
                } else {
                    console::warn("設預設失敗");
                }
            }
            if test_page {
                if text.contains("TEST") && !text.contains("TESTFAIL") {
                    console::ok("已送出測試頁");
                } else {
                    console::warn("測試頁失敗");
                }
            }
        }
        Err(e) => console::warn(&e),
    }
}

pub fn unique_fax_queue(base: &str, driver: &str, port: &str) -> Result<(String, bool), String> {
    let script = r#"
$existing = Get-Printer -Name $env:LANYEN_PRN -ErrorAction SilentlyContinue
if (-not $existing) { Write-Output ('NEW|' + $env:LANYEN_PRN); exit 0 }
if ($existing.DriverName -eq $env:LANYEN_DRV -and $existing.PortName -eq $env:LANYEN_PORT) { Write-Output ('REUSE|' + $env:LANYEN_PRN); exit 0 }
for ($n=2; $n -le 50; $n++) {
  $c = $env:LANYEN_PRN + ' (' + $n + ')'
  if (-not (Get-Printer -Name $c -ErrorAction SilentlyContinue)) { Write-Output ('NEW|' + $c); exit 0 }
}
exit 2
"#;
    let (code, text) = ps_env(
        script,
        &[
            ("LANYEN_PRN", base),
            ("LANYEN_DRV", driver),
            ("LANYEN_PORT", port),
        ],
    )?;
    if code != 0 {
        return Err("無法產生不衝突的傳真佇列名稱。".into());
    }
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("REUSE|") {
            return Ok((rest.trim().to_string(), true));
        }
        if let Some(rest) = line.strip_prefix("NEW|") {
            return Ok((rest.trim().to_string(), false));
        }
    }
    Ok((base.to_string(), false))
}

pub fn fax_port_for_ip(ip: &str) -> Result<String, String> {
    let script = r#"
$preferred = 'IP_' + $env:LANYEN_IP
$existing = Get-PrinterPort -Name $preferred -ErrorAction SilentlyContinue
if ($existing) {
  $hostAddr = [string]$existing.PrinterHostAddress
  if ([string]::IsNullOrWhiteSpace($hostAddr) -or $hostAddr -eq $env:LANYEN_IP) { Write-Output $preferred; exit 0 }
  $preferred = 'IP_' + $env:LANYEN_IP + '_LAN-Fax'
}
$same = @(Get-PrinterPort -ErrorAction SilentlyContinue | Where-Object {
  ([string]$_.PrinterHostAddress -eq $env:LANYEN_IP) -and (
    ([string]$_.Description -match '(?i)TCP/IP') -or ([string]$_.Name -like 'IP_*')
  )
})
if ($same.Count -gt 0) { Write-Output ([string]$same[0].Name); exit 0 }
if (-not (Get-PrinterPort -Name $preferred -ErrorAction SilentlyContinue)) {
  Add-PrinterPort -Name $preferred -PrinterHostAddress $env:LANYEN_IP -ErrorAction Stop
}
Write-Output $preferred
"#;
    let (code, text) = ps_env(script, &[("LANYEN_IP", ip)])?;
    if code != 0 {
        return Err(format!("建立傳真連接埠失敗：{text}"));
    }
    let name = text
        .lines()
        .map(|l| l.trim())
        .filter(|l| !l.is_empty())
        .last()
        .unwrap_or("")
        .to_string();
    if name.is_empty() {
        return Err("建立傳真連接埠失敗。".into());
    }
    set_port_raw_snmp(&name, ip)?;
    Ok(name)
}

pub fn list_printers() -> Vec<String> {
    let script = "Get-Printer -ErrorAction SilentlyContinue | ForEach-Object { $_.Name }";
    match ps_env(script, &[]) {
        Ok((_, text)) => text
            .lines()
            .map(|l| l.trim().to_string())
            .filter(|l| !l.is_empty())
            .collect(),
        Err(_) => Vec::new(),
    }
}
