use std::net::{IpAddr, SocketAddr, UdpSocket};

pub fn computer_name() -> String {
    std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .unwrap_or_else(|_| "PC".into())
}

/// Pick a local IPv4 address without contacting the internet.
/// UDP connect only selects a route; it does not send a packet.
pub fn local_ipv4s() -> Vec<String> {
    let mut out = Vec::new();
    for dest in ["192.168.0.1:9", "10.0.0.1:9", "172.16.0.1:9"] {
        if let Ok(sock) = UdpSocket::bind("0.0.0.0:0") {
            if sock.connect(dest).is_ok() {
                if let Ok(addr) = sock.local_addr() {
                    if let IpAddr::V4(ip) = addr.ip() {
                        let text = ip.to_string();
                        if !ip.is_loopback() && !ip.is_unspecified() && !out.contains(&text) {
                            out.push(text);
                        }
                    }
                }
            }
        }
    }
    out
}

pub fn primary_ipv4() -> String {
    local_ipv4s()
        .into_iter()
        .next()
        .unwrap_or_else(|| "127.0.0.1".into())
}

pub fn has_local_network() -> bool {
    local_ipv4s()
        .iter()
        .any(|ip| ip != "127.0.0.1" && !ip.starts_with("169.254."))
}

pub fn port_accepting(port: u16) -> bool {
    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    std::net::TcpStream::connect_timeout(&addr, std::time::Duration::from_millis(400)).is_ok()
}

pub fn tcp_open(ip: &str, port: u16, timeout_ms: u64) -> bool {
    let Ok(addr) = format!("{ip}:{port}").parse::<SocketAddr>() else {
        return false;
    };
    std::net::TcpStream::connect_timeout(&addr, std::time::Duration::from_millis(timeout_ms)).is_ok()
}
