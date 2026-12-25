/// IPv4 helpers used by menus, scan, and printer ports.

pub fn is_ipv4(text: &str) -> bool {
    let s = text.trim();
    let parts: Vec<&str> = s.split('.').collect();
    if parts.len() != 4 {
        return false;
    }
    for p in parts {
        if p.is_empty() || p.len() > 3 || !p.chars().all(|c| c.is_ascii_digit()) {
            return false;
        }
        if p.len() > 1 && p.starts_with('0') {
            return false;
        }
        match p.parse::<u16>() {
            Ok(n) if n <= 255 => {}
            _ => return false,
        }
    }
    true
}

pub fn ipv4_to_u32(ip: &str) -> Option<u32> {
    if !is_ipv4(ip) {
        return None;
    }
    let mut v = 0u32;
    for p in ip.trim().split('.') {
        v = (v << 8) | p.parse::<u32>().ok()?;
    }
    Some(v)
}

pub fn u32_to_ipv4(v: u32) -> String {
    format!(
        "{}.{}.{}.{}",
        (v >> 24) & 0xff,
        (v >> 16) & 0xff,
        (v >> 8) & 0xff,
        v & 0xff
    )
}

pub fn slash24(ip: u32) -> u32 {
    ip & 0xFFFF_FF00
}

pub fn prefix_mask(prefix: u8) -> u32 {
    if prefix == 0 {
        0
    } else if prefix >= 32 {
        0xFFFF_FFFF
    } else {
        !((1u32 << (32 - prefix)) - 1)
    }
}

/// Expand scan /24 segments the same way as auto-driver-main.ps1.
pub fn scan_segments(host_ip: &str, prefix: u8, gateway: &str) -> Result<(Vec<u32>, Vec<String>), String> {
    if !is_ipv4(host_ip) {
        return Err(format!("IP 無效：{host_ip}"));
    }
    if prefix > 32 {
        return Err(format!("Prefix 無效：{prefix}"));
    }
    let mut notes = Vec::new();
    let mut segs: Vec<u32> = Vec::new();
    let host = ipv4_to_u32(host_ip).unwrap();
    let host24 = slash24(host);
    if prefix >= 24 {
        segs.push(host24);
    } else if prefix >= 20 {
        let mask = prefix_mask(prefix);
        let network = host & mask;
        let num24 = 1u32 << (24 - prefix);
        for i in 0..num24 {
            let seg = network + i * 256;
            if !segs.contains(&seg) {
                segs.push(seg);
            }
        }
    } else {
        notes.push(format!(
            "介面遮罩 /{prefix} 大於 /20（超過 16 個 /24），為避免掃描過久，只掃本機與閘道所在 /24。"
        ));
        segs.push(host24);
    }
    if is_ipv4(gateway) {
        let gw = ipv4_to_u32(gateway).unwrap();
        let mask = prefix_mask(prefix);
        let same = (host & mask) == (gw & mask);
        if !same && prefix >= 20 {
            notes.push(format!(
                "閘道 {gateway} 不在本機子網 /{prefix} 內，仍一併掃描其所在 /24。"
            ));
        }
        let gw24 = slash24(gw);
        if !segs.contains(&gw24) {
            segs.push(gw24);
        }
    }
    segs.sort_unstable();
    Ok((segs, notes))
}

pub fn hosts_from_segments(segments: &[u32], skip_ip: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for seg in segments {
        for i in 1..=254u32 {
            let ip = u32_to_ipv4(seg + i);
            if !skip_ip.is_empty() && ip == skip_ip {
                continue;
            }
            if seen.insert(ip.clone()) {
                out.push(ip);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ipv4_accepts_and_rejects() {
        assert!(is_ipv4("192.168.1.50"));
        assert!(is_ipv4(" 10.0.0.1 "));
        assert!(!is_ipv4(""));
        assert!(!is_ipv4("192.168.1"));
        assert!(!is_ipv4("192.168.1.256"));
        assert!(!is_ipv4("192.168.01.1"));
        assert!(!is_ipv4("abc"));
        assert!(!is_ipv4("1.2.3.4.5"));
    }

    #[test]
    fn scan_slash24_and_wide_prefix() {
        let (segs, notes) = scan_segments("192.168.10.20", 24, "192.168.10.1").unwrap();
        assert!(segs.contains(&ipv4_to_u32("192.168.10.0").unwrap()));
        assert_eq!(segs.len(), 1);
        assert!(notes.is_empty());
        let hosts = hosts_from_segments(&segs, "192.168.10.20");
        assert_eq!(hosts.len(), 253);
        assert!(!hosts.contains(&"192.168.10.20".to_string()));

        let (segs, notes) = scan_segments("10.1.2.3", 16, "10.1.0.1").unwrap();
        assert_eq!(segs.len(), 2);
        assert!(!notes.is_empty());
        let _ = segs;
    }
}
