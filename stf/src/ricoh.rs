//! Ricoh address-book read and write over /DH/udirectory.
//! Writes happen only when the user asks. This has not been verified on a real Ricoh machine.

use crate::error::{Result, StfError};
use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::net::{IpAddr, TcpStream, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::time::Duration;

const SOAP_NS: &str = "http://www.ricoh.co.jp/xmlns/soap/rdh/udirectory";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RicohEntry {
    pub id: u32,
    pub name: String,
    pub path: String,
    pub account: String,
}

#[derive(Debug, Clone)]
pub struct FolderWrite {
    pub host: String,
    pub admin_user: String,
    pub admin_password: String,
    pub entry_id: Option<u32>,
    pub expected_name: String,
    pub new_name: String,
    pub path: String,
    pub account: String,
    pub folder_password: String,
}

pub fn list_entries(host: &str, user: &str, password: &str) -> Result<Vec<RicohEntry>> {
    let mut session = Session::open(host, user, password, "S")?;
    let result = session.read_entries();
    session.close();
    result
}

pub fn write_folder(req: &FolderWrite) -> Result<String> {
    if req.path.trim().is_empty() || req.account.trim().is_empty() || req.new_name.trim().is_empty() {
        return Err(StfError::new("寫入前請確認名稱、路徑和帳戶。"));
    }
    let mut session = Session::open(&req.host, &req.admin_user, &req.admin_password, "X")?;
    let outcome = (|| {
        let before = session.read_raw()?;
        let backup = save_backup(&req.host, &before)?;
        if let Some(id) = req.entry_id {
            let current = before
                .iter()
                .find(|entry| entry.id == id)
                .ok_or_else(|| StfError::new("選定的通訊錄項目已經不在影印機上。沒有寫入。"))?;
            if current.summary().name != req.expected_name {
                return Err(StfError::new(
                    "選定的通訊錄名稱已經和剛才讀到的不同。為避免改錯項目，沒有寫入。",
                ));
            }
            session.put_props(id, &folder_props(req, false))?;
        } else {
            session.put_new(&folder_props(req, true))?;
        }
        let after = session.read_entries()?;
        let matched = after.iter().find(|entry| {
            if let Some(id) = req.entry_id {
                entry.id == id
            } else {
                entry.name == req.new_name
            }
        });
        let Some(found) = matched else {
            return Err(StfError::new(format!(
                "寫入後讀不回這筆資料。原始通訊錄已備份在 {}。",
                backup.display()
            )));
        };
        if found.name != req.new_name || found.path != req.path || found.account != req.account {
            return Err(StfError::new(format!(
                "寫入後讀回的名稱、路徑或帳戶不相符。原始通訊錄已備份在 {}。",
                backup.display()
            )));
        }
        Ok(format!(
            "已更新「{}」。讀回的路徑與帳戶相符。備份：{}。尚未在 Ricoh 實機驗證。",
            found.name,
            backup.display()
        ))
    })();
    session.close();
    outcome
}

fn folder_props(req: &FolderWrite, creating: bool) -> Vec<(String, String)> {
    let mut props = vec![
        ("name".into(), req.new_name.clone()),
        ("longName".into(), req.new_name.chars().take(16).collect()),
        ("isDestination".into(), "true".into()),
        ("remoteFolder:".into(), "true".into()),
        ("remoteFolder:type".into(), "smb".into()),
        ("remoteFolder:path".into(), req.path.clone()),
        ("remoteFolder:port".into(), "445".into()),
        ("remoteFolder:accountName".into(), req.account.clone()),
        ("remoteFolder:password".into(), req.folder_password.clone()),
    ];
    if creating {
        props.insert(0, ("entryType".into(), "user".into()));
        props.push(("displayedOrder".into(), "5".into()));
        props.push(("tagId".into(), "1".into()));
    }
    props
}

fn save_backup(host: &str, entries: &[RawEntry]) -> Result<PathBuf> {
    let dir = crate::paths::data_dir().join("backups");
    std::fs::create_dir_all(&dir)?;
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S");
    let safe_host: String = host
        .chars()
        .map(|ch| if ch.is_ascii_alphanumeric() || ch == '.' || ch == '-' { ch } else { '_' })
        .collect();
    let path = dir.join(format!("ricoh-{safe_host}-{stamp}.xml"));
    let mut xml = String::from("<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<ricohAddressBook>\n");
    for entry in entries {
        xml.push_str("  <entry>\n");
        for (name, value) in &entry.props {
            let shown = if is_secret_prop(name) { "" } else { value.as_str() };
            xml.push_str(&format!(
                "    <prop name=\"{}\">{}</prop>\n",
                xml_escape(name),
                xml_escape(shown)
            ));
        }
        xml.push_str("  </entry>\n");
    }
    xml.push_str("</ricohAddressBook>\n");
    std::fs::write(&path, xml)?;
    Ok(path)
}

fn is_secret_prop(name: &str) -> bool {
    name.to_ascii_lowercase().contains("password")
}

#[derive(Debug, Clone)]
struct RawEntry {
    id: u32,
    props: Vec<(String, String)>,
}

impl RawEntry {
    fn summary(&self) -> RicohEntry {
        RicohEntry {
            id: self.id,
            name: prop(&self.props, "name"),
            path: prop(&self.props, "remoteFolder:path"),
            account: prop(&self.props, "remoteFolder:accountName"),
        }
    }
}

fn prop(props: &[(String, String)], name: &str) -> String {
    props
        .iter()
        .find(|(key, _)| key == name)
        .map(|(_, value)| value.clone())
        .unwrap_or_default()
}

struct Session {
    endpoint: Endpoint,
    id: String,
}

impl Session {
    fn open(host: &str, user: &str, password: &str, lock: &str) -> Result<Self> {
        let endpoint = Endpoint::parse(host)?;
        let scheme = b64("BASIC");
        let uid = b64(user);
        let pwd = b64(password);
        let string_in = format!("SCHEME={scheme};UID:UserName={uid};PWD:Password={pwd};PES:Encoding=");
        let body = format!(
            "<u:startSession xmlns:u=\"{SOAP_NS}\"><stringIn>{}</stringIn><timeLimit>60</timeLimit><lockMode>{}</lockMode></u:startSession>",
            xml_escape(&string_in),
            xml_escape(lock)
        );
        let xml = soap_call(&endpoint, "startSession", &body)?;
        if xml.contains("NOT_AUTHENTICATED") {
            return Err(StfError::new("影印機帳號或密碼錯誤。"));
        }
        let id = xml_text(&xml, "stringOut").unwrap_or_default();
        if id.trim().is_empty() {
            return Err(StfError::new("登入失敗，影印機沒有回傳登入階段。"));
        }
        Ok(Self { endpoint, id })
    }

    fn close(&mut self) {
        if self.id.is_empty() {
            return;
        }
        let body = format!(
            "<u:terminateSession xmlns:u=\"{SOAP_NS}\"><sessionId>{}</sessionId></u:terminateSession>",
            xml_escape(&self.id)
        );
        let _ = soap_call(&self.endpoint, "terminateSession", &body);
        self.id.clear();
    }

    fn read_entries(&mut self) -> Result<Vec<RicohEntry>> {
        Ok(self.read_raw()?.iter().map(RawEntry::summary).collect())
    }

    fn read_raw(&mut self) -> Result<Vec<RawEntry>> {
        let mut ids = Vec::new();
        let mut offset = 0u32;
        loop {
            let body = format!(
                "<u:searchObjects xmlns:u=\"{SOAP_NS}\"><sessionId>{}</sessionId><selectProps><item>id</item><item>name</item></selectProps><fromClass>entry</fromClass><parentObjectId>0</parentObjectId><rowOffset>{offset}</rowOffset><rowCount>50</rowCount></u:searchObjects>",
                xml_escape(&self.id)
            );
            let xml = soap_call(&self.endpoint, "searchObjects", &body)?;
            let batch = property_rows(&xml);
            let count = batch.len() as u32;
            for row in batch {
                if let Ok(id) = prop(&row, "id").parse::<u32>() {
                    ids.push(id);
                }
            }
            let done = xml.contains(">EOD<") || count < 50;
            offset += count;
            if done || count == 0 {
                break;
            }
        }
        let mut entries = Vec::new();
        for chunk in ids.chunks(50) {
            let items: String = chunk
                .iter()
                .map(|id| format!("<item>entry:{id}</item>"))
                .collect();
            let body = format!(
                "<u:getObjectsProps xmlns:u=\"{SOAP_NS}\"><sessionId>{}</sessionId><objectIdList>{items}</objectIdList><selectProps><item>id</item><item>name</item><item>remoteFolder:path</item><item>remoteFolder:accountName</item><item>remoteFolder:password</item><item>entryType</item></selectProps></u:getObjectsProps>",
                xml_escape(&self.id)
            );
            let xml = soap_call(&self.endpoint, "getObjectsProps", &body)?;
            for row in property_rows(&xml) {
                let id = prop(&row, "id").parse::<u32>().unwrap_or(0);
                entries.push(RawEntry { id, props: row });
            }
        }
        Ok(entries)
    }

    fn put_props(&mut self, id: u32, props: &[(String, String)]) -> Result<()> {
        let body = format!(
            "<u:putObjectProps xmlns:u=\"{SOAP_NS}\"><sessionId>{}</sessionId><objectId>{id}</objectId><propList>{}</propList></u:putObjectProps>",
            xml_escape(&self.id),
            prop_xml(props)
        );
        let xml = soap_call(&self.endpoint, "putObjectProps", &body)?;
        soap_ok(&xml)
    }

    fn put_new(&mut self, props: &[(String, String)]) -> Result<()> {
        let body = format!(
            "<u:putObjects xmlns:u=\"{SOAP_NS}\"><sessionId>{}</sessionId><objectClass>entry</objectClass><propListList><item>{}</item></propListList></u:putObjects>",
            xml_escape(&self.id),
            prop_xml(props)
        );
        let xml = soap_call(&self.endpoint, "putObjects", &body)?;
        soap_ok(&xml)
    }
}

fn prop_xml(props: &[(String, String)]) -> String {
    props
        .iter()
        .map(|(name, value)| {
            format!(
                "<item><propName>{}</propName><propVal>{}</propVal></item>",
                xml_escape(name),
                xml_escape(value)
            )
        })
        .collect()
}

fn soap_ok(xml: &str) -> Result<()> {
    if xml.contains("Fault") || xml.contains("NOT_AUTHENTICATED") {
        return Err(StfError::new(fault_message(xml)));
    }
    Ok(())
}

fn fault_message(xml: &str) -> String {
    if xml.contains("NOT_AUTHENTICATED") {
        "影印機帳號或密碼錯誤。".into()
    } else if xml.contains("SYSTEM_BUSY") {
        "通訊錄使用中或被鎖定，請稍後再試。".into()
    } else {
        xml_text(xml, "faultstring")
            .or_else(|| xml_text(xml, "errorDescription"))
            .unwrap_or_else(|| "影印機沒有完成這次通訊錄操作。".into())
    }
}

#[derive(Clone)]
struct Endpoint {
    https: bool,
    host: String,
    port: u16,
    path: String,
}

impl Endpoint {
    fn parse(host: &str) -> Result<Self> {
        let host = host.trim().trim_end_matches('/');
        let (https, rest) = if let Some(rest) = host.strip_prefix("https://") {
            (true, rest)
        } else if let Some(rest) = host.strip_prefix("http://") {
            (false, rest)
        } else {
            (false, host)
        };
        let rest = rest.split('/').next().unwrap_or(rest);
        let (name, port) = if let Some((name, port)) = rest.rsplit_once(':') {
            let port = port
                .parse::<u16>()
                .map_err(|_| StfError::new("影印機連接埠不正確。"))?;
            (name.to_string(), port)
        } else {
            (rest.to_string(), if https { 443 } else { 80 })
        };
        crate::printer::validate_web_host(&name)?;
        Ok(Self {
            https,
            host: name,
            port,
            path: "/DH/udirectory".into(),
        })
    }
}

fn soap_call(endpoint: &Endpoint, method: &str, inner: &str) -> Result<String> {
    let envelope = format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?><s:Envelope xmlns:s=\"http://schemas.xmlsoap.org/soap/envelope/\"><s:Body>{inner}</s:Body></s:Envelope>"
    );
    let mut current = endpoint.clone();
    for _ in 0..3 {
        match http_post(&current, method, envelope.as_bytes())? {
            HttpResult::Body(text) => return Ok(text),
            HttpResult::Redirect(location) => {
                current = redirect_target(&current, &location)?;
            }
        }
    }
    Err(StfError::new("影印機轉址沒有完成。"))
}

fn redirect_target(current: &Endpoint, location: &str) -> Result<Endpoint> {
    let location = location.trim();
    if location.starts_with("http://") || location.starts_with("https://") {
        let next = Endpoint::parse(location)?;
        if next.host != current.host {
            return Err(StfError::new("影印機轉到其他主機，已停止連線。"));
        }
        return Ok(next);
    }
    let mut next = current.clone();
    if location.starts_with('/') {
        next.path = location.to_string();
    }
    Ok(next)
}

enum HttpResult {
    Body(String),
    Redirect(String),
}

fn http_post(endpoint: &Endpoint, method: &str, body: &[u8]) -> Result<HttpResult> {
    let addr = (endpoint.host.as_str(), endpoint.port)
        .to_socket_addrs()
        .map_err(|_| StfError::new("無法解析影印機位址。"))?
        .next()
        .ok_or_else(|| StfError::new("無法解析影印機位址。"))?;
    let stream = TcpStream::connect_timeout(&addr, Duration::from_secs(8))
        .map_err(|_| StfError::new("無法連上影印機。"))?;
    stream
        .set_read_timeout(Some(Duration::from_secs(20)))
        .ok();
    stream
        .set_write_timeout(Some(Duration::from_secs(20)))
        .ok();
    let request = format!(
        "POST {} HTTP/1.1\r\nHost: {}\r\nContent-Type: text/xml; charset=utf-8\r\nSOAPAction: \"{}#{}\"\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        endpoint.path,
        endpoint.host,
        SOAP_NS,
        method,
        body.len()
    );
    let raw = if endpoint.https {
        https_roundtrip(stream, &endpoint.host, request.as_bytes(), body)?
    } else {
        let mut stream = stream;
        stream.write_all(request.as_bytes())?;
        stream.write_all(body)?;
        read_http(&mut stream)?
    };
    parse_http(&raw)
}

fn https_roundtrip(stream: TcpStream, host: &str, head: &[u8], body: &[u8]) -> Result<Vec<u8>> {
    let mut builder = native_tls::TlsConnector::builder();
    if private_host(host) {
        builder.danger_accept_invalid_certs(true);
    }
    let connector = builder
        .build()
        .map_err(|_| StfError::new("無法建立 HTTPS 連線。"))?;
    let mut tls = connector
        .connect(host, stream)
        .map_err(|_| StfError::new("無法連上影印機的 HTTPS。若憑證不受信任，請確認位址是區網 IP。"))?;
    tls.write_all(head)?;
    tls.write_all(body)?;
    read_http(&mut tls)
}

fn private_host(host: &str) -> bool {
    match host.parse::<IpAddr>() {
        Ok(IpAddr::V4(ip)) => ip.is_private() || ip.is_loopback(),
        _ => false,
    }
}

fn read_http(stream: &mut impl Read) -> Result<Vec<u8>> {
    let mut buf = Vec::new();
    stream
        .read_to_end(&mut buf)
        .map_err(|_| StfError::new("讀取影印機回應時中斷。"))?;
    Ok(buf)
}

fn parse_http(raw: &[u8]) -> Result<HttpResult> {
    let text = String::from_utf8_lossy(raw);
    let (head, body) = text
        .split_once("\r\n\r\n")
        .ok_or_else(|| StfError::new("影印機回應格式不正確。"))?;
    let status = head.lines().next().unwrap_or("");
    if status.contains(" 301 ") || status.contains(" 302 ") || status.contains(" 307 ") {
        let location = head
            .lines()
            .find_map(|line| line.strip_prefix("Location:").or_else(|| line.strip_prefix("location:")))
            .unwrap_or("")
            .trim()
            .to_string();
        return Ok(HttpResult::Redirect(location));
    }
    if !(status.contains(" 200 ") || status.contains(" 500 ")) {
        return Err(StfError::new(format!("影印機回應 {status}")));
    }
    Ok(HttpResult::Body(body.to_string()))
}

fn property_rows(xml: &str) -> Vec<Vec<(String, String)>> {
    let mut rows = Vec::new();
    let mut rest = xml;
    while let Some(start) = rest.find("<item>") {
        let after = &rest[start + 6..];
        let Some(end) = find_item_end(after) else {
            break;
        };
        let block = &after[..end];
        if block.contains("<propName>") {
            let mut props = Vec::new();
            let mut cursor = block;
            while let Some(name) = xml_text(cursor, "propName") {
                let value = xml_text(cursor, "propVal").unwrap_or_default();
                props.push((name, value));
                if let Some(pos) = cursor.find("</propVal>") {
                    cursor = &cursor[pos + 10..];
                } else {
                    break;
                }
            }
            if !props.is_empty() {
                rows.push(props);
            }
        } else if block.contains("<item>") {
            rows.extend(property_rows(block));
        }
        rest = &after[end..];
    }
    rows
}

fn find_item_end(text: &str) -> Option<usize> {
    let mut depth = 1;
    let mut index = 0;
    while index < text.len() {
        let next_open = text[index..].find("<item>").map(|pos| index + pos);
        let next_close = text[index..].find("</item>").map(|pos| index + pos);
        match (next_open, next_close) {
            (_, None) => return None,
            (Some(open), Some(close)) if open < close => {
                depth += 1;
                index = open + 6;
            }
            (_, Some(close)) => {
                depth -= 1;
                if depth == 0 {
                    return Some(close);
                }
                index = close + 7;
            }
        }
    }
    None
}

fn xml_text(xml: &str, tag: &str) -> Option<String> {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let start = xml.find(&open)? + open.len();
    let end = xml[start..].find(&close)? + start;
    Some(xml_unescape(&xml[start..end]))
}

fn xml_escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn xml_unescape(text: &str) -> String {
    text.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&amp;", "&")
}

fn b64(text: &str) -> String {
    const TABLE: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let bytes = text.as_bytes();
    let mut out = String::new();
    let mut i = 0;
    while i < bytes.len() {
        let b0 = bytes[i];
        let b1 = if i + 1 < bytes.len() { bytes[i + 1] } else { 0 };
        let b2 = if i + 2 < bytes.len() { bytes[i + 2] } else { 0 };
        out.push(TABLE[(b0 >> 2) as usize] as char);
        out.push(TABLE[(((b0 & 0x03) << 4) | (b1 >> 4)) as usize] as char);
        if i + 1 < bytes.len() {
            out.push(TABLE[(((b1 & 0x0f) << 2) | (b2 >> 6)) as usize] as char);
        } else {
            out.push('=');
        }
        if i + 2 < bytes.len() {
            out.push(TABLE[(b2 & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
        i += 3;
    }
    out
}

/// Local mock of the Ricoh uDirectory SOAP service, used by tests.
pub mod mock {
    use super::*;
    use std::net::TcpListener;
    use std::sync::{Arc, Mutex};

    #[derive(Clone)]
    pub struct MockEntry {
        pub id: u32,
        pub props: BTreeMap<String, String>,
    }

    pub struct MockHandle {
        pub port: u16,
        pub entries: Arc<Mutex<Vec<MockEntry>>>,
        pub fail_writes: Arc<Mutex<bool>>,
        stop: Arc<Mutex<bool>>,
    }

    impl Drop for MockHandle {
        fn drop(&mut self) {
            *self.stop.lock().unwrap() = true;
            let _ = TcpStream::connect(("127.0.0.1", self.port));
        }
    }

    pub fn start(entries: Vec<MockEntry>) -> MockHandle {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let store = Arc::new(Mutex::new(entries));
        let fail_writes = Arc::new(Mutex::new(false));
        let stop = Arc::new(Mutex::new(false));
        let thread_store = store.clone();
        let thread_fail = fail_writes.clone();
        let thread_stop = stop.clone();
        std::thread::spawn(move || {
            listener.set_nonblocking(true).ok();
            while !*thread_stop.lock().unwrap() {
                match listener.accept() {
                    Ok((stream, _)) => handle(stream, &thread_store, &thread_fail),
                    Err(_) => std::thread::sleep(Duration::from_millis(20)),
                }
            }
        });
        MockHandle {
            port,
            entries: store,
            fail_writes,
            stop,
        }
    }

    fn handle(mut stream: TcpStream, store: &Arc<Mutex<Vec<MockEntry>>>, fail: &Arc<Mutex<bool>>) {
        let _ = stream.set_nonblocking(false);
        let mut buf = Vec::new();
        let mut tmp = [0u8; 1024];
        let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
        loop {
            match stream.read(&mut tmp) {
                Ok(0) => break,
                Ok(n) => {
                    buf.extend_from_slice(&tmp[..n]);
                    if let Some(header_end) = find_bytes(&buf, b"\r\n\r\n") {
                        let head = String::from_utf8_lossy(&buf[..header_end]);
                        let len = head
                            .lines()
                            .find_map(|line| line.to_ascii_lowercase().strip_prefix("content-length:").map(|v| v.trim().parse::<usize>().unwrap_or(0)))
                            .unwrap_or(0);
                        if buf.len() >= header_end + 4 + len {
                            break;
                        }
                    }
                }
                Err(_) => break,
            }
        }
        let text = String::from_utf8_lossy(&buf);
        let body = text.split("\r\n\r\n").nth(1).unwrap_or("");
        let response = respond(body, store, fail);
        let reply = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/xml; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{response}",
            response.len()
        );
        let _ = stream.write_all(reply.as_bytes());
    }

    fn respond(body: &str, store: &Arc<Mutex<Vec<MockEntry>>>, fail: &Arc<Mutex<bool>>) -> String {
        if body.contains("startSession") {
            if body.contains(&b64("bad-admin")) {
                return fault("NOT_AUTHENTICATED");
            }
            return envelope("<u:startSessionResponse xmlns:u=\"http://www.ricoh.co.jp/xmlns/soap/rdh/udirectory\"><returnValue>OK</returnValue><stringOut>SESSION1</stringOut></u:startSessionResponse>");
        }
        if body.contains("terminateSession") {
            return envelope("<u:terminateSessionResponse xmlns:u=\"http://www.ricoh.co.jp/xmlns/soap/rdh/udirectory\"><returnValue>OK</returnValue></u:terminateSessionResponse>");
        }
        if body.contains("searchObjects") {
            let entries = store.lock().unwrap();
            let rows: String = entries
                .iter()
                .map(|entry| {
                    format!(
                        "<item><item><propName>id</propName><propVal>{}</propVal></item><item><propName>name</propName><propVal>{}</propVal></item></item>",
                        entry.id,
                        xml_escape(entry.props.get("name").map(String::as_str).unwrap_or(""))
                    )
                })
                .collect();
            return envelope(&format!(
                "<u:searchObjectsResponse xmlns:u=\"http://www.ricoh.co.jp/xmlns/soap/rdh/udirectory\"><returnValue>EOD</returnValue><numOfResults>{}</numOfResults><rowList>{rows}</rowList></u:searchObjectsResponse>",
                entries.len()
            ));
        }
        if body.contains("getObjectsProps") {
            let entries = store.lock().unwrap();
            let rows: String = entries
                .iter()
                .map(|entry| {
                    let props: String = entry
                        .props
                        .iter()
                        .map(|(name, value)| {
                            format!(
                                "<item><propName>{}</propName><propVal>{}</propVal></item>",
                                xml_escape(name),
                                xml_escape(value)
                            )
                        })
                        .collect();
                    format!("<item>{props}</item>")
                })
                .collect();
            return envelope(&format!(
                "<u:getObjectsPropsResponse xmlns:u=\"http://www.ricoh.co.jp/xmlns/soap/rdh/udirectory\"><returnValue>{rows}</returnValue></u:getObjectsPropsResponse>"
            ));
        }
        if body.contains("putObjectProps") || body.contains("putObjects") {
            if *fail.lock().unwrap() {
                return fault("SYSTEM_BUSY");
            }
            let props = read_props(body);
            let mut entries = store.lock().unwrap();
            if body.contains("putObjectProps") {
                let id = xml_text(body, "objectId").and_then(|v| v.parse::<u32>().ok()).unwrap_or(0);
                if let Some(entry) = entries.iter_mut().find(|entry| entry.id == id) {
                    for (name, value) in props {
                        entry.props.insert(name, value);
                    }
                }
            } else {
                let id = entries.iter().map(|entry| entry.id).max().unwrap_or(0) + 1;
                let mut map = BTreeMap::new();
                map.insert("id".into(), id.to_string());
                for (name, value) in props {
                    map.insert(name, value);
                }
                entries.push(MockEntry { id, props: map });
            }
            return envelope("<u:putObjectPropsResponse xmlns:u=\"http://www.ricoh.co.jp/xmlns/soap/rdh/udirectory\"><returnValue>OK</returnValue></u:putObjectPropsResponse>");
        }
        fault("UNKNOWN")
    }

    fn read_props(body: &str) -> Vec<(String, String)> {
        property_rows(body)
            .into_iter()
            .flatten()
            .collect()
    }

    fn envelope(inner: &str) -> String {
        format!("<?xml version=\"1.0\"?><s:Envelope xmlns:s=\"http://schemas.xmlsoap.org/soap/envelope/\"><s:Body>{inner}</s:Body></s:Envelope>")
    }

    fn fault(code: &str) -> String {
        envelope(&format!(
            "<s:Fault><faultstring>{code}</faultstring></s:Fault>"
        ))
    }

    fn find_bytes(hay: &[u8], needle: &[u8]) -> Option<usize> {
        hay.windows(needle.len()).position(|window| window == needle)
    }

    pub fn sample_entry(id: u32, name: &str, path: &str, account: &str, password: &str) -> MockEntry {
        let mut props = BTreeMap::new();
        props.insert("id".into(), id.to_string());
        props.insert("name".into(), name.into());
        props.insert("entryType".into(), "user".into());
        props.insert("remoteFolder:path".into(), path.into());
        props.insert("remoteFolder:accountName".into(), account.into());
        props.insert("remoteFolder:password".into(), password.into());
        MockEntry { id, props }
    }
}

pub fn backup_dir() -> PathBuf {
    crate::paths::data_dir().join("backups")
}

pub fn backup_has_secret(path: &Path, secret: &str) -> bool {
    std::fs::read_to_string(path)
        .map(|text| !secret.is_empty() && text.contains(secret))
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ricoh::mock::{sample_entry, start};

    fn with_data() -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "stf-ricoh-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        std::env::set_var("STF_DATA_DIR", &dir);
        dir
    }

    #[test]
    fn lists_updates_adds_and_checks_readback() {
        let dir = with_data();
        let mock = start(vec![sample_entry(
            7,
            "掃描到辦公室",
            "\\\\OLDPC\\SCAN",
            "OLDPC\\scanner",
            "folder-secret",
        )]);
        let host = format!("127.0.0.1:{}", mock.port);
        let listed = list_entries(&host, "admin", "admin-secret").unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].name, "掃描到辦公室");

        let updated = write_folder(&FolderWrite {
            host: host.clone(),
            admin_user: "admin".into(),
            admin_password: "admin-secret".into(),
            entry_id: Some(7),
            expected_name: "掃描到辦公室".into(),
            new_name: "掃描到辦公室".into(),
            path: "\\\\NEWPC\\SCAN".into(),
            account: "NEWPC\\scanner".into(),
            folder_password: "folder-secret".into(),
        })
        .unwrap();
        assert!(updated.contains("讀回"));
        let listed = list_entries(&host, "admin", "admin-secret").unwrap();
        assert_eq!(listed[0].path, "\\\\NEWPC\\SCAN");
        assert_eq!(listed[0].account, "NEWPC\\scanner");

        write_folder(&FolderWrite {
            host: host.clone(),
            admin_user: "admin".into(),
            admin_password: "admin-secret".into(),
            entry_id: None,
            expected_name: String::new(),
            new_name: "新掃描".into(),
            path: "\\\\NEWPC\\SCAN".into(),
            account: "NEWPC\\scanner".into(),
            folder_password: "folder-secret".into(),
        })
        .unwrap();
        let listed = list_entries(&host, "admin", "admin-secret").unwrap();
        assert_eq!(listed.len(), 2);

        let backups: Vec<_> = std::fs::read_dir(dir.join("backups")).unwrap().collect();
        assert!(!backups.is_empty());
        for backup in backups {
            let path = backup.unwrap().path();
            let text = std::fs::read_to_string(&path).unwrap();
            assert!(!text.contains("folder-secret"));
            assert!(!text.contains("admin-secret"));
        }
    }

    #[test]
    fn failed_write_keeps_original_entry() {
        let _dir = with_data();
        let mock = start(vec![sample_entry(
            3,
            "原名稱",
            "\\\\PC\\SCAN",
            "PC\\scanner",
            "folder-secret",
        )]);
        *mock.fail_writes.lock().unwrap() = true;
        let host = format!("127.0.0.1:{}", mock.port);
        let err = write_folder(&FolderWrite {
            host,
            admin_user: "admin".into(),
            admin_password: "admin-secret".into(),
            entry_id: Some(3),
            expected_name: "原名稱".into(),
            new_name: "原名稱".into(),
            path: "\\\\NEW\\SCAN".into(),
            account: "NEW\\scanner".into(),
            folder_password: "folder-secret".into(),
        })
        .unwrap_err();
        assert!(err.message.contains("使用中") || err.message.contains("沒有完成"));
        let entries = mock.entries.lock().unwrap();
        assert_eq!(entries[0].props.get("remoteFolder:path").unwrap(), "\\\\PC\\SCAN");
        assert_eq!(entries[0].props.get("name").unwrap(), "原名稱");
    }

    #[test]
    fn wrong_login_is_rejected() {
        let _dir = with_data();
        let mock = start(vec![sample_entry(1, "A", "\\\\PC\\SCAN", "PC\\scanner", "x")]);
        let host = format!("127.0.0.1:{}", mock.port);
        let err = list_entries(&host, "admin", "bad-admin").unwrap_err();
        assert!(err.message.contains("帳號或密碼錯誤"));
    }
}
