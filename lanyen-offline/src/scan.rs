use crate::console;
use crate::ipv4;
use crate::snmp;
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

#[derive(Clone, Debug)]
pub struct FoundPrinter {
    pub ip: String,
    pub port: u16,
    pub brand: String,
    pub model: String,
}

fn tcp_open(ip: &str, port: u16, timeout_ms: u64) -> bool {
    let addr = format!("{ip}:{port}");
    let Ok(mut addrs) = addr.to_socket_addrs() else {
        return false;
    };
    let Some(sa) = addrs.next() else {
        return false;
    };
    TcpStream::connect_timeout(&sa, Duration::from_millis(timeout_ms)).is_ok()
}

fn local_subnets() -> Vec<(String, u8, String)> {
    let mut nets = Vec::new();
    #[cfg(windows)]
    {
        let script = r#"
Get-NetIPAddress -AddressFamily IPv4 -ErrorAction SilentlyContinue |
  Where-Object { $_.IPAddress -notmatch '^(127\.|169\.254\.)' -and $_.PrefixLength -ge 8 -and $_.PrefixLength -le 30 } |
  ForEach-Object {
    $alias = [string]$_.InterfaceAlias
    if ($alias -match '(?i)Loopback|vEthernet|Hyper-V|WSL|Docker|VirtualBox|VMware|VPN|TAP|Bluetooth|Pseudo') { return }
    $gw = ''
    try {
      $r = Get-NetRoute -DestinationPrefix '0.0.0.0/0' -InterfaceAlias $alias -ErrorAction SilentlyContinue | Select-Object -First 1
      if ($r) { $gw = [string]$r.NextHop }
    } catch {}
    Write-Output ($_.IPAddress + '|' + $_.PrefixLength + '|' + $alias + '|' + $gw)
  }
"#;
        if let Ok((_, text)) = crate::print::ps_env(script, &[]) {
            for line in text.lines() {
                let p: Vec<&str> = line.trim().split('|').collect();
                if p.len() >= 2 && ipv4::is_ipv4(p[0]) {
                    let prefix = p[1].parse::<u8>().unwrap_or(24);
                    let gw = p.get(3).unwrap_or(&"").to_string();
                    nets.push((p[0].to_string(), prefix, gw));
                }
            }
        }
    }
    if nets.is_empty() {
        for ip in crate::ftp::local_ipv4s() {
            if ip != "127.0.0.1" {
                nets.push((ip, 24, String::new()));
            }
        }
    }
    nets
}

pub fn lan_scan() -> Result<Vec<FoundPrinter>, String> {
    console::info("掃描本機區網，尋找印表機（TCP 9100 + SNMP UDP 161）…");
    let subnets = local_subnets();
    if subnets.is_empty() {
        return Err("找不到可用的本機 IPv4 網段。".into());
    }
    let mut hosts = Vec::new();
    for (ip, prefix, gw) in &subnets {
        println!("  網卡 {ip}/{prefix}");
        let (segs, notes) = ipv4::scan_segments(ip, *prefix, gw)?;
        for n in notes {
            console::warn(&n);
        }
        for h in ipv4::hosts_from_segments(&segs, ip) {
            if !hosts.contains(&h) {
                hosts.push(h);
            }
        }
    }
    console::info(&format!("待探測主機：{} 台（平行掃描，逾時約 400ms）", hosts.len()));
    let found_ips = Arc::new(Mutex::new(Vec::<(String, u16)>::new()));
    let hosts = Arc::new(hosts);
    let mut handles = Vec::new();
    let workers = 64usize;
    for w in 0..workers {
        let hosts = Arc::clone(&hosts);
        let found_ips = Arc::clone(&found_ips);
        handles.push(thread::spawn(move || {
            let mut i = w;
            while i < hosts.len() {
                let ip = &hosts[i];
                if tcp_open(ip, 9100, 400) {
                    found_ips.lock().unwrap().push((ip.clone(), 9100));
                } else if snmp::snmp_get(ip, "1.3.6.1.2.1.1.2.0", 400, 1, true).is_some()
                    || snmp::snmp_get(ip, "1.3.6.1.2.1.1.2.0", 400, 0, true).is_some()
                {
                    found_ips.lock().unwrap().push((ip.clone(), 161));
                }
                i += workers;
            }
        }));
    }
    for h in handles {
        let _ = h.join();
    }
    let mut open = found_ips.lock().unwrap().clone();
    open.sort_by(|a, b| a.0.cmp(&b.0));
    open.dedup_by(|a, b| a.0 == b.0);
    if open.is_empty() {
        console::warn("沒有發現開放列印埠／SNMP 的裝置。可改手動輸入 IP。");
        return Ok(Vec::new());
    }
    console::info(&format!("發現 {} 台疑似印表機，讀取 SNMP 機型…", open.len()));
    let mut found = Vec::new();
    for (ip, port) in open {
        let probed = snmp::probe_model(&ip, true);
        let (model, brand) = if let Some(p) = probed {
            let brand = p
                .brand_hint
                .clone()
                .or_else(|| crate::matching::brand_from_model(&p.model).map(|s| s.to_string()))
                .unwrap_or_else(|| "?".into());
            (p.model, brand)
        } else {
            ("(無 SNMP／未知機型)".into(), "?".into())
        };
        found.push(FoundPrinter {
            ip,
            port,
            brand,
            model,
        });
    }
    Ok(found)
}

pub fn show_table(found: &[FoundPrinter]) {
    println!();
    println!("======== 掃描結果 ========");
    println!("  {:<3} {:<15} {:<16} {}", "No", "IP", "品牌", "機型");
    println!("  {}", "-".repeat(70));
    for (i, f) in found.iter().enumerate() {
        println!("  {:<3} {:<15} {:<16} {}", i + 1, f.ip, f.brand, f.model);
    }
    println!();
    println!("  [A] 全部安裝");
    println!("  [I] 手動輸入 IP");
    println!("  [0] 回到上一頁");
}
