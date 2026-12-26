use crate::config::{AppConfig, CopierEntry};
use crate::error::Result;
use crate::netinfo;
use crate::notify;
use crate::paths;
use crate::services::ServiceHub;
use crate::smb;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

static NET_DIRTY: AtomicBool = AtomicBool::new(false);
static NET_LAST_MS: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct CopierStatus {
    pub id: String,
    pub name: String,
    pub brand: String,
    pub ip: String,
    pub online: bool,
    pub last_seen: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct HealthSnapshot {
    pub checked_at: String,
    pub reason: String,
    pub local_network: bool,
    pub current_ip: String,
    pub setup_ip: String,
    pub current_computer: String,
    pub setup_computer: String,
    pub ip_changed: bool,
    pub computer_changed: bool,
    pub smb_share_ok: Option<bool>,
    pub lanman_running: bool,
    pub sftp_ok: Option<bool>,
    pub ftp_ok: Option<bool>,
    pub copiers: Vec<CopierStatus>,
    pub summary: String,
    pub problems: Vec<String>,
}

#[derive(Debug, Default)]
pub struct HealthMemory {
    pub offline: BTreeSet<String>,
    pub primed: bool,
    pub last_seen: Vec<(String, String)>,
}

pub fn check_log_path() -> PathBuf {
    if let Ok(path) = std::env::var("STF_CHECK_LOG") {
        return PathBuf::from(path);
    }
    paths::data_dir().join("health-checks.log")
}

pub fn status_path() -> PathBuf {
    paths::data_dir().join("health-status.json")
}

pub fn mark_network_change() {
    NET_DIRTY.store(true, Ordering::SeqCst);
    NET_LAST_MS.store(now_ms(), Ordering::SeqCst);
}

pub fn take_coalesced_change(quiet: Duration) -> bool {
    if !NET_DIRTY.load(Ordering::SeqCst) {
        return false;
    }
    let last = NET_LAST_MS.load(Ordering::SeqCst);
    if now_ms().saturating_sub(last) < quiet.as_millis() as u64 {
        return false;
    }
    NET_DIRTY.store(false, Ordering::SeqCst);
    true
}

pub fn startup_wait() -> Duration {
    if let Ok(ms) = std::env::var("STF_START_WAIT_MS") {
        if let Ok(ms) = ms.parse::<u64>() {
            return Duration::from_millis(ms);
        }
    }
    Duration::from_secs(20)
}

pub fn wait_for_network(limit: Duration) {
    let start = Instant::now();
    while start.elapsed() < limit {
        if netinfo::has_local_network() {
            return;
        }
        std::thread::sleep(Duration::from_millis(400));
    }
}

pub fn interval_period(cfg: &AppConfig) -> Option<Duration> {
    if !cfg.interval_check_enabled {
        return None;
    }
    let minutes = cfg.interval_check_minutes.max(1);
    if let Ok(ms) = std::env::var("STF_TEST_INTERVAL_MS") {
        if let Ok(ms) = ms.parse::<u64>() {
            return Some(Duration::from_millis(ms.max(200)));
        }
    }
    Some(Duration::from_secs(minutes as u64 * 60))
}

pub fn run_check(cfg: &AppConfig, hub: &ServiceHub, reason: &str, memory: &mut HealthMemory) -> HealthSnapshot {
    let current_ip = stable_ipv4();
    let current_computer = netinfo::computer_name();
    let local_network = netinfo::has_local_network();
    let ip_changed = !cfg.setup_ip.is_empty()
        && !current_ip.is_empty()
        && current_ip != "127.0.0.1"
        && cfg.setup_ip != current_ip;
    let computer_changed = !cfg.setup_computer.is_empty() && cfg.setup_computer != current_computer;

    let smb_share_ok = if cfg.smb_ready {
        Some(smb::share_exists(&cfg.smb_share))
    } else {
        None
    };
    let lanman_running = smb::lanman_running();
    let sftp_ok = if cfg.sftp_enabled {
        Some(hub.sftp_running && netinfo::port_accepting(cfg.sftp_port))
    } else {
        None
    };
    let ftp_ok = if cfg.ftp_enabled {
        Some(hub.ftp_running && netinfo::port_accepting(cfg.ftp_port))
    } else {
        None
    };

    let mut copiers = Vec::new();
    for copier in &cfg.copiers {
        let online = probe_copier(&copier.ip);
        let mut last_seen = memory
            .last_seen
            .iter()
            .find(|(id, _)| id == &copier.id)
            .map(|(_, seen)| seen.clone())
            .unwrap_or_default();
        if online {
            last_seen = now_text();
            memory.last_seen.retain(|(id, _)| id != &copier.id);
            memory.last_seen.push((copier.id.clone(), last_seen.clone()));
        }
        copiers.push(CopierStatus {
            id: copier.id.clone(),
            name: copier.name.clone(),
            brand: copier.brand.clone(),
            ip: copier.ip.clone(),
            online,
            last_seen,
        });
    }

    let mut problems = Vec::new();
    if !local_network {
        problems.push("這台電腦目前沒有可用的區域網路。".into());
    }
    if ip_changed {
        problems.push(format!(
            "電腦 IP 已從 {} 變成 {}。請更新影印機通訊錄。",
            cfg.setup_ip, current_ip
        ));
    }
    if computer_changed {
        problems.push(format!(
            "電腦名稱已從 {} 變成 {}。請更新影印機通訊錄。",
            cfg.setup_computer, current_computer
        ));
    }
    if cfg.smb_ready && !lanman_running {
        problems.push("Windows 檔案共用服務沒有在執行。".into());
    }
    if smb_share_ok == Some(false) {
        problems.push("SMB 共用目前不存在。請到接收設定重新建立。".into());
    }
    if sftp_ok == Some(false) {
        problems.push("SFTP 沒有在接受連線。".into());
    }
    if ftp_ok == Some(false) {
        problems.push("FTP 沒有在接受連線。".into());
    }
    for copier in &copiers {
        if !copier.online {
            problems.push(format!("影印機「{}」離線。", copier.name));
        }
    }

    let summary = if problems.is_empty() {
        "連線檢查正常。".into()
    } else {
        problems.join(" ")
    };

    let snap = HealthSnapshot {
        checked_at: now_text(),
        reason: reason.to_string(),
        local_network,
        current_ip,
        setup_ip: cfg.setup_ip.clone(),
        current_computer,
        setup_computer: cfg.setup_computer.clone(),
        ip_changed,
        computer_changed,
        smb_share_ok,
        lanman_running,
        sftp_ok,
        ftp_ok,
        copiers,
        summary,
        problems,
    };
    note_transitions(memory, &snap);
    append_check_log(&snap);
    let _ = std::fs::write(status_path(), serde_json::to_string_pretty(&snap).unwrap_or_default());
    snap
}

fn note_transitions(memory: &mut HealthMemory, snap: &HealthSnapshot) {
    let mut now = BTreeSet::new();
    if !snap.local_network {
        now.insert("pc-network".into());
    }
    if snap.ip_changed {
        now.insert("pc-ip".into());
    }
    if snap.computer_changed {
        now.insert("pc-name".into());
    }
    if snap.smb_share_ok == Some(false) || (snap.smb_share_ok.is_some() && !snap.lanman_running) {
        now.insert("pc-smb".into());
    }
    if snap.sftp_ok == Some(false) {
        now.insert("pc-sftp".into());
    }
    if snap.ftp_ok == Some(false) {
        now.insert("pc-ftp".into());
    }
    for copier in &snap.copiers {
        if !copier.online {
            now.insert(format!("copier:{}", copier.id));
        }
    }

    if !memory.primed {
        memory.offline = now;
        memory.primed = true;
        if !memory.offline.is_empty() {
            notify::send("StF 連線檢查", &snap.summary);
        }
        return;
    }

    let newly_offline: Vec<_> = now.difference(&memory.offline).cloned().collect();
    let newly_online: Vec<_> = memory.offline.difference(&now).cloned().collect();
    if !newly_offline.is_empty() {
        notify::send("StF 連線中斷", &snap.summary);
    }
    if !newly_online.is_empty() {
        notify::send("StF 連線已恢復", "先前中斷的項目已恢復。");
    }
    memory.offline = now;
}

fn probe_copier(ip: &str) -> bool {
    let ports = copier_ports();
    for _ in 0..3 {
        for port in &ports {
            if *port == 9100 {
                continue;
            }
            if netinfo::tcp_open(ip, *port, 400) {
                return true;
            }
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    false
}

fn copier_ports() -> Vec<u16> {
    if let Ok(text) = std::env::var("STF_COPIER_PORTS") {
        let ports: Vec<u16> = text
            .split(',')
            .filter_map(|p| p.trim().parse().ok())
            .filter(|p| *p != 9100)
            .collect();
        if !ports.is_empty() {
            return ports;
        }
    }
    vec![80, 443, 515]
}

fn stable_ipv4() -> String {
    let first = netinfo::primary_ipv4();
    std::thread::sleep(Duration::from_millis(200));
    let second = netinfo::primary_ipv4();
    if first == second {
        second
    } else {
        std::thread::sleep(Duration::from_millis(400));
        netinfo::primary_ipv4()
    }
}

fn append_check_log(snap: &HealthSnapshot) {
    let path = check_log_path();
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let line = format!("{} reason={}\n", snap.checked_at, snap.reason);
    let _ = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .and_then(|mut f| {
            use std::io::Write;
            f.write_all(line.as_bytes())
        });
}

fn now_text() -> String {
    chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string()
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

pub fn new_copier_id() -> String {
    format!("c{}", now_ms())
}

pub struct NetworkWatch {
    #[cfg(windows)]
    iface: windows_sys::Win32::Foundation::HANDLE,
    #[cfg(windows)]
    addr: windows_sys::Win32::Foundation::HANDLE,
    #[cfg(windows)]
    power: isize,
}

impl NetworkWatch {
    pub fn start() -> Self {
        #[cfg(windows)]
        {
            win_watch::start()
        }
        #[cfg(not(windows))]
        {
            Self {}
        }
    }
}

#[cfg(windows)]
mod win_watch {
    use super::{mark_network_change, NetworkWatch};
    use windows_sys::Win32::Foundation::HANDLE;
    use windows_sys::Win32::NetworkManagement::IpHelper::{
        CancelMibChangeNotify2, NotifyIpInterfaceChange, NotifyUnicastIpAddressChange,
        MIB_IPINTERFACE_ROW, MIB_NOTIFICATION_TYPE, MIB_UNICASTIPADDRESS_ROW,
    };
    use windows_sys::Win32::Networking::WinSock::AF_UNSPEC;
    use windows_sys::Win32::System::Power::{
        RegisterSuspendResumeNotification, DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        DEVICE_NOTIFY_CALLBACK, PBT_APMRESUMEAUTOMATIC, PBT_APMRESUMESUSPEND,
    };

    unsafe extern "system" fn on_iface(
        _ctx: *const core::ffi::c_void,
        _row: *const MIB_IPINTERFACE_ROW,
        _kind: MIB_NOTIFICATION_TYPE,
    ) {
        mark_network_change();
    }

    unsafe extern "system" fn on_addr(
        _ctx: *const core::ffi::c_void,
        _row: *const MIB_UNICASTIPADDRESS_ROW,
        _kind: MIB_NOTIFICATION_TYPE,
    ) {
        mark_network_change();
    }

    unsafe extern "system" fn on_power(
        _ctx: *const core::ffi::c_void,
        kind: u32,
        _setting: *const core::ffi::c_void,
    ) -> u32 {
        if kind == PBT_APMRESUMEAUTOMATIC || kind == PBT_APMRESUMESUSPEND {
            mark_network_change();
        }
        0
    }

    pub fn start() -> NetworkWatch {
        let mut iface: HANDLE = std::ptr::null_mut();
        let mut addr: HANDLE = std::ptr::null_mut();
        unsafe {
            let _ = NotifyIpInterfaceChange(AF_UNSPEC, Some(on_iface), std::ptr::null(), 0, &mut iface);
            let _ = NotifyUnicastIpAddressChange(AF_UNSPEC, Some(on_addr), std::ptr::null(), 0, &mut addr);
        }
        let params = Box::leak(Box::new(DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS {
            Callback: Some(on_power),
            Context: std::ptr::null_mut(),
        }));
        let power = unsafe {
            RegisterSuspendResumeNotification(
                params as *mut DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS as HANDLE,
                DEVICE_NOTIFY_CALLBACK,
            )
        };
        NetworkWatch { iface, addr, power }
    }

    impl Drop for NetworkWatch {
        fn drop(&mut self) {
            unsafe {
                if !self.iface.is_null() {
                    let _ = CancelMibChangeNotify2(self.iface);
                }
                if !self.addr.is_null() {
                    let _ = CancelMibChangeNotify2(self.addr);
                }
                if self.power != 0 {
                    let _ = windows_sys::Win32::System::Power::UnregisterSuspendResumeNotification(
                        self.power,
                    );
                }
            }
        }
    }
}

pub fn run_health_watch() -> Result<()> {
    let mut cfg = AppConfig::load().unwrap_or_default();
    if let Ok(folder) = std::env::var("STF_SCAN_FOLDER") {
        cfg.scan_folder = folder.into();
    }
    let mut hub = ServiceHub::default();
    hub.apply(&cfg);
    let _watch = NetworkWatch::start();
    wait_for_network(startup_wait());
    let mut memory = HealthMemory::default();
    let mut last = run_check(&cfg, &hub, "startup", &mut memory);
    let mut last_interval = Instant::now();
    let mut last_watch = Instant::now();
    let stop = std::env::var("STF_STOP_FILE").unwrap_or_default();
    loop {
        if !stop.is_empty() && PathBuf::from(&stop).exists() {
            break;
        }
        if last_watch.elapsed() >= Duration::from_secs(2) {
            hub.watch_servers(&cfg);
            last_watch = Instant::now();
        }
        if let Ok(path) = std::env::var("STF_DROP_SFTP_FILE") {
            let path = PathBuf::from(path);
            if path.exists() {
                hub.stop_sftp();
                let _ = std::fs::remove_file(path);
            }
        }
        if take_coalesced_change(Duration::from_secs(6)) {
            last = run_check(&cfg, &hub, "network", &mut memory);
        }
        if let Some(period) = interval_period(&cfg) {
            if last_interval.elapsed() >= period {
                last = run_check(&cfg, &hub, "interval", &mut memory);
                last_interval = Instant::now();
            }
        }
        if let Ok(path) = std::env::var("STF_CHECK_NOW_FILE") {
            let path = PathBuf::from(path);
            if path.exists() {
                last = run_check(&cfg, &hub, "manual", &mut memory);
                let _ = std::fs::remove_file(path);
            }
        }
        let _ = &last;
        std::thread::sleep(Duration::from_millis(200));
    }
    hub.stop_all();
    Ok(())
}

pub fn load_status() -> Option<HealthSnapshot> {
    let text = std::fs::read_to_string(status_path()).ok()?;
    serde_json::from_str(&text).ok()
}

#[allow(dead_code)]
fn _keep_copier_type(_: &CopierEntry) {}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::AppConfig;

    #[test]
    fn interval_is_off_by_default() {
        let cfg = AppConfig::default();
        assert!(!cfg.interval_check_enabled);
        assert!(interval_period(&cfg).is_none());
    }

    #[test]
    fn coalesced_change_waits_for_quiet() {
        NET_DIRTY.store(false, Ordering::SeqCst);
        mark_network_change();
        assert!(!take_coalesced_change(Duration::from_secs(6)));
        NET_LAST_MS.store(now_ms().saturating_sub(6500), Ordering::SeqCst);
        assert!(take_coalesced_change(Duration::from_secs(6)));
        assert!(!take_coalesced_change(Duration::from_secs(6)));
    }

    #[test]
    fn copier_ports_never_include_raw_print() {
        std::env::set_var("STF_COPIER_PORTS", "9100,18080");
        let ports = copier_ports();
        std::env::remove_var("STF_COPIER_PORTS");
        assert!(!ports.contains(&9100));
        assert!(ports.contains(&18080));
    }
}
