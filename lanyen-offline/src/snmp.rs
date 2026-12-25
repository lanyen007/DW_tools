//! Minimal SNMP v1/v2c GET (BER), matching the PowerShell toolkit.

use std::net::{SocketAddr, UdpSocket};
use std::time::Duration;

pub fn ber_length(len: usize) -> Vec<u8> {
    if len < 0x80 {
        vec![len as u8]
    } else if len <= 0xff {
        vec![0x81, len as u8]
    } else {
        vec![0x82, ((len >> 8) & 0xff) as u8, (len & 0xff) as u8]
    }
}

pub fn ber_integer(value: i32) -> Vec<u8> {
    let mut content = Vec::new();
    if value == 0 {
        content.push(0);
    } else if value > 0 {
        let mut tmp = value as u32;
        let mut stack = Vec::new();
        while tmp > 0 {
            stack.push((tmp & 0xff) as u8);
            tmp >>= 8;
        }
        stack.reverse();
        if stack[0] & 0x80 != 0 {
            content.push(0);
        }
        content.extend(stack);
    } else {
        content.push((value & 0xff) as u8);
    }
    let mut out = vec![0x02];
    out.extend(ber_length(content.len()));
    out.extend(content);
    out
}

pub fn ber_octet(text: &str) -> Vec<u8> {
    let content = text.as_bytes();
    let mut out = vec![0x04];
    out.extend(ber_length(content.len()));
    out.extend(content);
    out
}

pub fn ber_null() -> Vec<u8> {
    vec![0x05, 0x00]
}

pub fn ber_oid(oid: &str) -> Result<Vec<u8>, String> {
    let parts: Result<Vec<u32>, _> = oid.trim_matches('.').split('.').map(|p| p.parse::<u32>()).collect();
    let parts = parts.map_err(|_| format!("OID 無效：{oid}"))?;
    if parts.len() < 2 {
        return Err(format!("OID 無效：{oid}"));
    }
    let mut encoded = vec![(40 * parts[0] + parts[1]) as u8];
    for n0 in &parts[2..] {
        let mut n = *n0;
        if n < 0x80 {
            encoded.push(n as u8);
        } else {
            let mut stack = vec![(n & 0x7f) as u8];
            n >>= 7;
            while n > 0 {
                stack.push(((n & 0x7f) as u8) | 0x80);
                n >>= 7;
            }
            stack.reverse();
            encoded.extend(stack);
        }
    }
    let mut out = vec![0x06];
    out.extend(ber_length(encoded.len()));
    out.extend(encoded);
    Ok(out)
}

fn ber_seq(tag: u8, content: &[u8]) -> Vec<u8> {
    let mut out = vec![tag];
    out.extend(ber_length(content.len()));
    out.extend(content);
    out
}

pub fn snmp_get_packet(community: &str, oid: &str, request_id: i32, version: i32) -> Result<Vec<u8>, String> {
    let vb_oid = ber_oid(oid)?;
    let mut vb_inner = vb_oid;
    vb_inner.extend(ber_null());
    let vb = ber_seq(0x30, &vb_inner);
    let vb_list = ber_seq(0x30, &vb);
    let mut pdu_body = ber_integer(request_id);
    pdu_body.extend(ber_integer(0));
    pdu_body.extend(ber_integer(0));
    pdu_body.extend(vb_list);
    let pdu = ber_seq(0xA0, &pdu_body);
    let mut msg = ber_integer(version);
    msg.extend(ber_octet(community));
    msg.extend(pdu);
    Ok(ber_seq(0x30, &msg))
}

pub fn ber_length_at(buf: &[u8], offset: usize) -> Option<(usize, usize)> {
    let b = *buf.get(offset)?;
    if b < 0x80 {
        Some((b as usize, 1))
    } else {
        let n = (b & 0x7f) as usize;
        if n == 0 || offset + n >= buf.len() {
            return None;
        }
        let mut len = 0usize;
        for i in 1..=n {
            len = (len << 8) | buf[offset + i] as usize;
        }
        Some((len, 1 + n))
    }
}

pub fn decode_oid_content(content: &[u8]) -> Option<String> {
    if content.is_empty() {
        return None;
    }
    let first = content[0] as u32;
    let mut parts = vec![first / 40, first % 40];
    let mut n = 0u32;
    for b in &content[1..] {
        n = (n << 7) | ((*b as u32) & 0x7f);
        if b & 0x80 == 0 {
            parts.push(n);
            n = 0;
        }
    }
    Some(parts.iter().map(|p| p.to_string()).collect::<Vec<_>>().join("."))
}

pub fn snmp_oid_value(response: &[u8]) -> Option<String> {
    let mut i = 0usize;
    let mut last = None;
    while i < response.len() {
        let tag = response[i];
        if i + 1 >= response.len() {
            break;
        }
        let (content_len, size) = ber_length_at(response, i + 1)?;
        let content_start = i + 1 + size;
        if content_start + content_len > response.len() {
            break;
        }
        if tag == 0x06 {
            let oid = decode_oid_content(&response[content_start..content_start + content_len]);
            if let Some(ref o) = oid {
                if o.starts_with("1.3.6.1.4.1.") {
                    return oid;
                }
                if o != "1.3.6.1.2.1.1.2.0" {
                    last = oid;
                }
            }
            i = content_start + content_len;
            continue;
        }
        if tag == 0x30 || tag == 0xA0 || tag == 0xA2 || (tag & 0x20) != 0 {
            i = content_start;
            continue;
        }
        i = content_start + content_len;
    }
    last
}

pub fn snmp_octet_value(response: &[u8]) -> Option<String> {
    let mut i = 0usize;
    let mut candidates = Vec::new();
    while i < response.len() {
        let tag = response[i];
        if i + 1 >= response.len() {
            break;
        }
        let (content_len, size) = match ber_length_at(response, i + 1) {
            Some(v) => v,
            None => break,
        };
        let content_start = i + 1 + size;
        if content_start + content_len > response.len() {
            break;
        }
        if tag == 0x04 || tag == 0x44 {
            let slice = &response[content_start..content_start + content_len];
            let text = String::from_utf8_lossy(slice).trim_matches('\0').trim().to_string();
            if !text.is_empty() && text != "public" && text.len() >= 2 {
                candidates.push(text);
            }
            i = content_start + content_len;
            continue;
        }
        if tag == 0x30 || tag == 0xA0 || tag == 0xA2 || (tag & 0x20) != 0 {
            i = content_start;
            continue;
        }
        i = content_start + content_len;
    }
    candidates.pop()
}

pub fn snmp_get(ip: &str, oid: &str, timeout_ms: u64, version: i32, want_oid: bool) -> Option<String> {
    let packet = snmp_get_packet("public", oid, 1, version).ok()?;
    let sock = UdpSocket::bind("0.0.0.0:0").ok()?;
    sock.set_read_timeout(Some(Duration::from_millis(timeout_ms))).ok()?;
    sock.set_write_timeout(Some(Duration::from_millis(timeout_ms))).ok()?;
    let dest: SocketAddr = format!("{ip}:161").parse().ok()?;
    sock.send_to(&packet, dest).ok()?;
    let mut buf = [0u8; 2048];
    let (n, _) = sock.recv_from(&mut buf).ok()?;
    if want_oid {
        snmp_oid_value(&buf[..n])
    } else {
        snmp_octet_value(&buf[..n])
    }
}

pub fn brand_from_sysobjectid(oid: &str) -> Option<String> {
    let o = oid.trim().trim_start_matches('.');
    let rest = o.strip_prefix("1.3.6.1.4.1.")?;
    let ent: u32 = rest.split('.').next()?.parse().ok()?;
    Some(match ent {
        367 => "Ricoh".into(),
        2385 => "Sharp".into(),
        297 => "FUJIFILM".into(),
        1602 => "Canon".into(),
        18334 => "KONICA MINOLTA".into(),
        1347 => "Kyocera".into(),
        253 => "Xerox".into(),
        11 => "HP".into(),
        1248 => "Epson".into(),
        2435 => "Brother".into(),
        other => format!("Enterprise:{other}"),
    })
}

pub struct SnmpModel {
    pub model: String,
    pub brand_hint: Option<String>,
    pub sys_object_id: Option<String>,
}

pub fn probe_model(ip: &str, quiet: bool) -> Option<SnmpModel> {
    if !quiet {
        println!("SNMP 偵測機型 {ip} （community public，UDP 161）…");
    }
    let mut sys_object_id = None;
    for ver in [1, 0] {
        sys_object_id = snmp_get(ip, "1.3.6.1.2.1.1.2.0", 1500, ver, true);
        if sys_object_id.is_some() {
            break;
        }
    }
    let brand_from_oid = sys_object_id.as_deref().and_then(brand_from_sysobjectid);
    if !quiet {
        if let Some(ref oid) = sys_object_id {
            println!(
                "  sysObjectID {oid} => {}",
                brand_from_oid.as_deref().unwrap_or("?")
            );
        }
    }
    let oids = [
        "1.3.6.1.2.1.1.1.0",
        "1.3.6.1.2.1.25.3.2.1.3.1",
        "1.3.6.1.2.1.43.5.1.1.16.1",
    ];
    let mut hits = Vec::new();
    for ver in [1, 0] {
        for oid in oids {
            if let Some(val) = snmp_get(ip, oid, 1500, ver, false) {
                if !quiet {
                    println!("  OID {oid} => {val}");
                }
                hits.push(val);
            }
        }
        if !hits.is_empty() {
            break;
        }
    }
    let mut model = hits.last().cloned();
    for h in &hits {
        let s = h.to_ascii_uppercase();
        if s.contains("RICOH")
            || s.contains("SHARP")
            || s.contains("FUJIFILM")
            || s.contains("XEROX")
            || s.contains("APEOS")
            || s.contains("DOCUCENTRE")
            || s.contains("DOCUPRINT")
            || s.contains("CANON")
            || s.contains("IMAGERUNNER")
            || s.contains("IMAGEFORCE")
            || s.contains("KONICA")
            || s.contains("MINOLTA")
            || s.contains("BIZHUB")
            || s.contains("IM C")
            || s.contains("MP C")
            || s.contains("MX-")
            || s.contains("BP-")
            || s.contains("AFICIO")
        {
            model = Some(h.clone());
        }
    }
    if let Some(ref mut m) = model {
        if let Some(line) = m.lines().next() {
            *m = line.trim().to_string();
        }
    }
    if model.is_none() {
        model = brand_from_oid.clone();
    }
    let model = model?;
    if !quiet {
        println!("偵測到機型：{model}");
    }
    Some(SnmpModel {
        model,
        brand_hint: brand_from_oid,
        sys_object_id,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn oid_roundtrip_sysobjectid() {
        let enc = ber_oid("1.3.6.1.2.1.1.2.0").unwrap();
        assert_eq!(enc[0], 0x06);
        let decoded = decode_oid_content(&enc[2..]).unwrap();
        assert_eq!(decoded, "1.3.6.1.2.1.1.2.0");
    }

    #[test]
    fn packet_starts_with_sequence() {
        let pkt = snmp_get_packet("public", "1.3.6.1.2.1.1.1.0", 7, 1).unwrap();
        assert_eq!(pkt[0], 0x30);
        assert!(pkt.len() > 20);
    }

    #[test]
    fn parse_octet_response() {
        // Build a tiny fake GetResponse containing community public and value RICOH IM C3000
        let mut vb_inner = ber_oid("1.3.6.1.2.1.1.1.0").unwrap();
        vb_inner.extend(ber_octet("RICOH IM C3000"));
        let vb = ber_seq(0x30, &vb_inner);
        let vb_list = ber_seq(0x30, &vb);
        let mut pdu_body = ber_integer(1);
        pdu_body.extend(ber_integer(0));
        pdu_body.extend(ber_integer(0));
        pdu_body.extend(vb_list);
        let pdu = ber_seq(0xA2, &pdu_body);
        let mut msg = ber_integer(1);
        msg.extend(ber_octet("public"));
        msg.extend(pdu);
        let resp = ber_seq(0x30, &msg);
        assert_eq!(snmp_octet_value(&resp).as_deref(), Some("RICOH IM C3000"));
    }

    #[test]
    fn brand_from_ricoh_oid() {
        assert_eq!(
            brand_from_sysobjectid("1.3.6.1.4.1.367.1.1").as_deref(),
            Some("Ricoh")
        );
        assert_eq!(
            brand_from_sysobjectid(".1.3.6.1.4.1.1602.1").as_deref(),
            Some("Canon")
        );
    }
}
