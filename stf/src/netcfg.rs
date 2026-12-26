//! Advanced static IPv4 settings. This is separate from creating the scan share.

use crate::error::{Result, StfError};
use serde::{Deserialize, Serialize};
use std::net::Ipv4Addr;
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AdapterInfo {
    pub name: String,
    pub dhcp: bool,
    pub ipv4: String,
    pub prefix: u8,
    pub mask: String,
    pub gateway: String,
    pub dns: Vec<String>,
    pub default_route: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct NetworkBackup {
    pub adapter: String,
    pub dhcp: bool,
    pub ipv4: String,
    pub prefix: u8,
    pub mask: String,
    pub gateway: String,
    pub dns: Vec<String>,
    pub dns_dhcp: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct StaticRequest {
    pub adapter: String,
    pub ipv4: String,
    pub mask: String,
    pub gateway: String,
    pub dns1: String,
    pub dns2: String,
}

pub fn parse_ipv4(text: &str) -> Result<Ipv4Addr> {
    text.trim()
        .parse::<Ipv4Addr>()
        .map_err(|_| StfError::new(format!("「{}」不是有效的 IPv4 位址。", text.trim())))
}

pub fn mask_prefix(mask: &str) -> Result<u8> {
    let addr = parse_ipv4(mask)?;
    let bits = u32::from(addr);
    if bits == 0 {
        return Err(StfError::new("子網路遮罩不可為 0.0.0.0。"));
    }
    let inverted = !bits;
    if inverted & inverted.wrapping_add(1) != 0 {
        return Err(StfError::new(
            "子網路遮罩必須是連續的 1，例如 255.255.255.0。255.0.255.0 這種中間斷開的遮罩不能使用。",
        ));
    }
    Ok(bits.count_ones() as u8)
}

pub fn prefix_mask(prefix: u8) -> String {
    let bits = if prefix == 0 {
        0
    } else if prefix >= 32 {
        u32::MAX
    } else {
        u32::MAX << (32 - prefix)
    };
    Ipv4Addr::from(bits).to_string()
}

pub fn validate_static(req: &StaticRequest) -> Result<()> {
    if req.adapter.trim().is_empty() {
        return Err(StfError::new("請先選擇網卡。"));
    }
    parse_ipv4(&req.ipv4)?;
    mask_prefix(&req.mask)?;
    if !req.gateway.trim().is_empty() {
        parse_ipv4(&req.gateway)?;
    }
    if req.dns1.trim().is_empty() {
        return Err(StfError::new("請填寫主要 DNS。"));
    }
    parse_ipv4(&req.dns1)?;
    if !req.dns2.trim().is_empty() {
        parse_ipv4(&req.dns2)?;
    }
    Ok(())
}

pub fn change_summary(before: &AdapterInfo, req: &StaticRequest) -> String {
    format!(
        "網卡：{}\n變更前：{} {}，遮罩 {}，閘道 {}，DNS {}\n變更後：固定 IP {}，遮罩 {}，閘道 {}，DNS {} {}",
        before.name,
        if before.dhcp { "DHCP" } else { "固定 IP" },
        before.ipv4,
        before.mask,
        empty_dash(&before.gateway),
        if before.dns.is_empty() {
            "（無）".into()
        } else {
            before.dns.join("、")
        },
        req.ipv4,
        req.mask,
        empty_dash(&req.gateway),
        req.dns1,
        req.dns2
    )
}

fn empty_dash(value: &str) -> &str {
    if value.trim().is_empty() {
        "（無）"
    } else {
        value
    }
}

pub fn static_commands(req: &StaticRequest) -> Result<Vec<Vec<String>>> {
    validate_static(req)?;
    let mut commands = vec![vec![
        "interface".into(),
        "ip".into(),
        "set".into(),
        "address".into(),
        format!("name={}", req.adapter),
        "static".into(),
        req.ipv4.clone(),
        req.mask.clone(),
        req.gateway.clone(),
    ]];
    commands.push(vec![
        "interface".into(),
        "ip".into(),
        "set".into(),
        "dns".into(),
        format!("name={}", req.adapter),
        "static".into(),
        req.dns1.clone(),
    ]);
    if !req.dns2.trim().is_empty() {
        commands.push(vec![
            "interface".into(),
            "ip".into(),
            "add".into(),
            "dns".into(),
            format!("name={}", req.adapter),
            req.dns2.clone(),
            "index=2".into(),
        ]);
    }
    Ok(commands)
}

pub fn restore_commands(backup: &NetworkBackup) -> Vec<Vec<String>> {
    let mut commands = Vec::new();
    if backup.dhcp {
        commands.push(vec![
            "interface".into(),
            "ip".into(),
            "set".into(),
            "address".into(),
            format!("name={}", backup.adapter),
            "dhcp".into(),
        ]);
    } else {
        commands.push(vec![
            "interface".into(),
            "ip".into(),
            "set".into(),
            "address".into(),
            format!("name={}", backup.adapter),
            "static".into(),
            backup.ipv4.clone(),
            backup.mask.clone(),
            backup.gateway.clone(),
        ]);
    }
    if backup.dns_dhcp || backup.dns.is_empty() {
        commands.push(vec![
            "interface".into(),
            "ip".into(),
            "set".into(),
            "dns".into(),
            format!("name={}", backup.adapter),
            "dhcp".into(),
        ]);
    } else {
        commands.push(vec![
            "interface".into(),
            "ip".into(),
            "set".into(),
            "dns".into(),
            format!("name={}", backup.adapter),
            "static".into(),
            backup.dns[0].clone(),
        ]);
        if let Some(second) = backup.dns.get(1) {
            commands.push(vec![
                "interface".into(),
                "ip".into(),
                "add".into(),
                "dns".into(),
                format!("name={}", backup.adapter),
                second.clone(),
                "index=2".into(),
            ]);
        }
    }
    commands
}

fn backup_path() -> PathBuf {
    crate::paths::data_dir().join("network-backup.json")
}

pub fn save_backup(backup: &NetworkBackup) -> Result<PathBuf> {
    crate::paths::ensure_data_dir()?;
    let path = backup_path();
    std::fs::write(&path, serde_json::to_string_pretty(backup)?)?;
    Ok(path)
}

pub fn load_backup() -> Option<NetworkBackup> {
    let text = std::fs::read_to_string(backup_path()).ok()?;
    serde_json::from_str(&text).ok()
}

pub fn backup_from_adapter(adapter: &AdapterInfo) -> NetworkBackup {
    NetworkBackup {
        adapter: adapter.name.clone(),
        dhcp: adapter.dhcp,
        ipv4: adapter.ipv4.clone(),
        prefix: adapter.prefix,
        mask: adapter.mask.clone(),
        gateway: adapter.gateway.clone(),
        dns: adapter.dns.clone(),
        dns_dhcp: adapter.dhcp,
    }
}

pub fn list_adapters() -> Vec<AdapterInfo> {
    #[cfg(windows)]
    {
        win::list_adapters()
    }
    #[cfg(not(windows))]
    {
        Vec::new()
    }
}

pub fn apply_static(req: &StaticRequest, confirmed: bool) -> Result<String> {
    if !confirmed {
        return Err(StfError::new("變更網路設定前，請先確認變更前後的內容。"));
    }
    validate_static(req)?;
    let adapters = list_adapters();
    let Some(current) = adapters.iter().find(|item| item.name == req.adapter) else {
        return Err(StfError::new("找不到這張網卡，沒有變更網路設定。"));
    };
    save_backup(&backup_from_adapter(current))?;
    run_netsh(&static_commands(req)?)?;
    Ok("已套用固定 IP。若要回到先前設定，請按「復原先前網路設定」。".into())
}

pub fn restore_previous() -> Result<String> {
    let Some(backup) = load_backup() else {
        return Err(StfError::new("沒有先前的網路設定可以復原。"));
    };
    run_netsh(&restore_commands(&backup))?;
    if backup.dhcp {
        Ok("已復原為自動取得 IP 與 DNS。".into())
    } else {
        Ok("已復原先前的固定 IP 與 DNS。".into())
    }
}

fn run_netsh(commands: &[Vec<String>]) -> Result<()> {
    #[cfg(windows)]
    {
        if !crate::smb::is_admin() {
            return Err(StfError::new("變更網路設定需要系統管理員權限。"));
        }
        for args in commands {
            let output = crate::hidden::hidden_command("netsh")
                .args(args)
                .output()
                .map_err(|e| StfError::new(format!("無法變更網路設定：{e}")))?;
            if !output.status.success() {
                return Err(StfError::new(
                    "網路設定沒有全部完成。請按「復原先前網路設定」，或到 Windows 網路設定檢查。",
                ));
            }
        }
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = commands;
        Err(StfError::new("網路設定只能在 Windows 上變更。"))
    }
}

#[cfg(windows)]
mod win {
    use super::{prefix_mask, AdapterInfo};
    use std::net::{Ipv4Addr, SocketAddrV4};
    use windows_sys::Win32::NetworkManagement::IpHelper::{
        GetAdaptersAddresses, GAA_FLAG_INCLUDE_GATEWAYS, IP_ADAPTER_ADDRESSES_LH,
    };
    use windows_sys::Win32::Networking::WinSock::{AF_INET, AF_UNSPEC, SOCKADDR_IN};

    const DHCP_ENABLED: u32 = 0x0004;
    const OPER_UP: i32 = 1;
    const LOOPBACK: u32 = 24;

    pub fn list_adapters() -> Vec<AdapterInfo> {
        unsafe { read_adapters() }
    }

    unsafe fn read_adapters() -> Vec<AdapterInfo> {
        let mut size = 16 * 1024u32;
        // GetAdaptersAddresses writes a linked list of structs, so the buffer must be aligned.
        let mut buf = vec![0u64; (size as usize).div_ceil(8)];
        let flags = GAA_FLAG_INCLUDE_GATEWAYS;
        let mut ret = GetAdaptersAddresses(
            AF_UNSPEC as u32,
            flags,
            std::ptr::null_mut(),
            buf.as_mut_ptr() as *mut IP_ADAPTER_ADDRESSES_LH,
            &mut size,
        );
        if ret == 111 {
            buf.resize((size as usize).div_ceil(8), 0);
            ret = GetAdaptersAddresses(
                AF_UNSPEC as u32,
                flags,
                std::ptr::null_mut(),
                buf.as_mut_ptr() as *mut IP_ADAPTER_ADDRESSES_LH,
                &mut size,
            );
        }
        if ret != 0 {
            return Vec::new();
        }
        let mut out = Vec::new();
        let mut current = buf.as_ptr() as *const IP_ADAPTER_ADDRESSES_LH;
        while !current.is_null() {
            let adapter = &*current;
            if adapter.OperStatus == OPER_UP && adapter.IfType != LOOPBACK {
                if let Some(info) = adapter_info(adapter) {
                    out.push(info);
                }
            }
            current = adapter.Next;
        }
        out
    }

    unsafe fn adapter_info(adapter: &IP_ADAPTER_ADDRESSES_LH) -> Option<AdapterInfo> {
        let mut ipv4 = None;
        let mut prefix = 0u8;
        let mut unicast = adapter.FirstUnicastAddress;
        while !unicast.is_null() {
            let item = &*unicast;
            if let Some(ip) = sockaddr_v4(item.Address.lpSockaddr as *const _) {
                ipv4 = Some(ip);
                prefix = item.OnLinkPrefixLength;
                break;
            }
            unicast = item.Next;
        }
        let ipv4 = ipv4?;
        let mut gateway = String::new();
        let mut gw = adapter.FirstGatewayAddress;
        while !gw.is_null() {
            let item = &*gw;
            if let Some(ip) = sockaddr_v4(item.Address.lpSockaddr as *const _) {
                gateway = ip.to_string();
                break;
            }
            gw = item.Next;
        }
        let mut dns = Vec::new();
        let mut server = adapter.FirstDnsServerAddress;
        while !server.is_null() {
            let item = &*server;
            if let Some(ip) = sockaddr_v4(item.Address.lpSockaddr as *const _) {
                dns.push(ip.to_string());
            }
            server = item.Next;
        }
        let name = wide_ptr(adapter.FriendlyName as *const u16);
        if name.is_empty() {
            return None;
        }
        Some(AdapterInfo {
            name,
            dhcp: adapter.Anonymous2.Flags & DHCP_ENABLED != 0,
            ipv4: ipv4.to_string(),
            prefix,
            mask: prefix_mask(prefix),
            default_route: !gateway.is_empty(),
            gateway,
            dns,
        })
    }

    unsafe fn sockaddr_v4(ptr: *const windows_sys::Win32::Networking::WinSock::SOCKADDR) -> Option<Ipv4Addr> {
        if ptr.is_null() || (*ptr).sa_family != AF_INET {
            return None;
        }
        let addr = &*(ptr as *const SOCKADDR_IN);
        let raw = addr.sin_addr.S_un.S_addr;
        Some(Ipv4Addr::from(u32::from_be(raw)))
    }

    unsafe fn wide_ptr(ptr: *const u16) -> String {
        if ptr.is_null() {
            return String::new();
        }
        let mut len = 0usize;
        while *ptr.add(len) != 0 {
            len += 1;
        }
        String::from_utf16_lossy(std::slice::from_raw_parts(ptr, len))
    }

    #[allow(dead_code)]
    fn _keep(_: SocketAddrV4) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn contiguous_masks_only() {
        assert_eq!(mask_prefix("255.255.255.0").unwrap(), 24);
        assert_eq!(mask_prefix("255.255.0.0").unwrap(), 16);
        assert_eq!(mask_prefix("255.255.255.252").unwrap(), 30);
        assert!(mask_prefix("255.0.255.0").is_err());
        assert!(mask_prefix("255.255.0.255").is_err());
        assert!(mask_prefix("0.0.0.0").is_err());
        assert!(mask_prefix("255.255.255").is_err());
    }

    #[test]
    fn rejects_bad_addresses_and_dns() {
        let mut req = StaticRequest {
            adapter: "Ethernet".into(),
            ipv4: "192.168.1.20".into(),
            mask: "255.255.255.0".into(),
            gateway: "192.168.1.1".into(),
            dns1: "192.168.1.1".into(),
            dns2: String::new(),
        };
        assert!(validate_static(&req).is_ok());
        req.dns1 = "dns.local".into();
        assert!(validate_static(&req).is_err());
        req.dns1 = "1.1.1.1".into();
        req.gateway = "999.1.1.1".into();
        assert!(validate_static(&req).is_err());
    }

    #[test]
    fn backup_roundtrip_and_restore_commands() {
        let dir = std::env::temp_dir().join(format!("stf-net-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::env::set_var("STF_DATA_DIR", &dir);
        let adapter = AdapterInfo {
            name: "LabNic".into(),
            dhcp: true,
            ipv4: "192.168.10.8".into(),
            prefix: 24,
            mask: "255.255.255.0".into(),
            gateway: "192.168.10.1".into(),
            dns: vec!["192.168.10.1".into()],
            default_route: false,
        };
        let backup = backup_from_adapter(&adapter);
        save_backup(&backup).unwrap();
        assert_eq!(load_backup().unwrap(), backup);
        let restore = restore_commands(&backup);
        assert!(restore[0].contains(&"dhcp".into()));
        assert!(restore.iter().any(|cmd| cmd.contains(&"dns".into()) && cmd.contains(&"dhcp".into())));

        let static_backup = NetworkBackup {
            adapter: "LabNic".into(),
            dhcp: false,
            ipv4: "10.0.0.8".into(),
            prefix: 24,
            mask: "255.255.255.0".into(),
            gateway: "10.0.0.1".into(),
            dns: vec!["10.0.0.1".into(), "10.0.0.2".into()],
            dns_dhcp: false,
        };
        let restore = restore_commands(&static_backup);
        assert!(restore[0].contains(&"10.0.0.8".into()));
        assert!(restore.iter().any(|cmd| cmd.contains(&"10.0.0.2".into())));
    }

    #[cfg(windows)]
    #[test]
    fn windows_adapter_list_is_read_only() {
        let adapters = list_adapters();
        for adapter in &adapters {
            assert!(!adapter.name.is_empty());
            if !adapter.ipv4.is_empty() {
                assert!(parse_ipv4(&adapter.ipv4).is_ok());
            }
        }
    }

    #[test]
    fn static_command_generation() {
        let req = StaticRequest {
            adapter: "LabNic".into(),
            ipv4: "192.168.50.20".into(),
            mask: "255.255.255.0".into(),
            gateway: "192.168.50.1".into(),
            dns1: "192.168.50.1".into(),
            dns2: "8.8.8.8".into(),
        };
        let commands = static_commands(&req).unwrap();
        assert_eq!(commands.len(), 3);
        assert!(commands[0].contains(&"static".into()));
        assert!(commands[0].iter().any(|part| part == "name=LabNic"));
        assert!(apply_static(&req, false).is_err());
    }
}
