use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};

pub fn extract_zip(archive: &Path, dest: &Path) -> Result<(), String> {
    fs::create_dir_all(dest).map_err(|e| e.to_string())?;
    let file = File::open(archive).map_err(|e| e.to_string())?;
    let mut zip = zip::ZipArchive::new(file).map_err(|e| e.to_string())?;
    for i in 0..zip.len() {
        let mut item = zip.by_index(i).map_err(|e| e.to_string())?;
        let name = item.name().replace('\\', "/");
        if name.contains("..") {
            continue;
        }
        let out = dest.join(&name);
        if item.is_dir() || name.ends_with('/') {
            fs::create_dir_all(&out).map_err(|e| e.to_string())?;
            continue;
        }
        if let Some(parent) = out.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let mut outfile = File::create(&out).map_err(|e| e.to_string())?;
        io::copy(&mut item, &mut outfile).map_err(|e| e.to_string())?;
    }
    Ok(())
}

fn find_eocd(bytes: &[u8]) -> Option<usize> {
    if bytes.len() < 22 {
        return None;
    }
    let min = bytes.len().saturating_sub(65557);
    let mut i = bytes.len() - 22;
    loop {
        if bytes[i] == 0x50 && bytes[i + 1] == 0x4B && bytes[i + 2] == 0x05 && bytes[i + 3] == 0x06 {
            return Some(i);
        }
        if i == min {
            break;
        }
        i -= 1;
    }
    None
}

/// Extract a ZIP or a WinRAR/ZIP self-extracting EXE by carving the ZIP payload.
pub fn extract_zip_or_sfx(archive: &Path, dest: &Path) -> Result<(), String> {
    if extract_zip(archive, dest).is_ok() {
        return Ok(());
    }
    let bytes = fs::read(archive).map_err(|e| e.to_string())?;
    let eocd = find_eocd(&bytes).ok_or_else(|| "找不到 ZIP 結尾紀錄，無法解開自解壓檔。".to_string())?;
    let comment_len = u16::from_le_bytes([bytes[eocd + 20], bytes[eocd + 21]]) as usize;
    let zip_end = eocd + 22 + comment_len;
    if zip_end == 0 || zip_end > bytes.len() {
        return Err("自解壓檔內找不到 ZIP 內容。".into());
    }
    let tmp = dest.with_extension("payload.zip");
    fs::write(&tmp, &bytes[..zip_end]).map_err(|e| e.to_string())?;
    let result = extract_zip(&tmp, dest);
    let _ = fs::remove_file(&tmp);
    result
}

pub fn find_file(root: &Path, file_name: &str) -> Option<PathBuf> {
    fn walk(dir: &Path, file_name: &str, out: &mut Option<PathBuf>) {
        if out.is_some() {
            return;
        }
        let entries = match fs::read_dir(dir) {
            Ok(e) => e,
            Err(_) => return,
        };
        for ent in entries.flatten() {
            let p = ent.path();
            if p.is_dir() {
                walk(&p, file_name, out);
            } else if p
                .file_name()
                .and_then(|n| n.to_str())
                .map(|n| n.eq_ignore_ascii_case(file_name))
                .unwrap_or(false)
            {
                *out = Some(p);
                return;
            }
        }
    }
    let mut found = None;
    walk(root, file_name, &mut found);
    found
}

pub fn read_inf_text(path: &Path) -> Result<String, String> {
    let mut f = File::open(path).map_err(|e| e.to_string())?;
    let mut bytes = Vec::new();
    f.read_to_end(&mut bytes).map_err(|e| e.to_string())?;
    if bytes.len() >= 2 && bytes[0] == 0xFF && bytes[1] == 0xFE {
        let u16s: Vec<u16> = bytes[2..]
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        return Ok(String::from_utf16_lossy(&u16s));
    }
    if bytes.len() >= 3 && bytes[0] == 0xEF && bytes[1] == 0xBB && bytes[2] == 0xBF {
        return Ok(String::from_utf8_lossy(&bytes[3..]).into_owned());
    }
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

pub fn inf_driver_name_amd64(path: &Path) -> Result<String, String> {
    let raw = read_inf_text(path)?;
    let mut in_amd64 = false;
    for line in raw.lines() {
        let trim = line.trim();
        if trim.starts_with('[') && trim.ends_with(']') {
            in_amd64 = trim.to_ascii_uppercase().contains("NTAMD64");
            continue;
        }
        if in_amd64 {
            if let Some(rest) = trim.strip_prefix('"') {
                if let Some(end) = rest.find('"') {
                    return Ok(rest[..end].to_string());
                }
            }
        }
    }
    Err("INF 內找不到 64 位元驅動名稱。".into())
}

pub fn find_inf_containing(root: &Path, driver_name: &str) -> Option<PathBuf> {
    let needle = format!("\"{driver_name}\"");
    fn walk(dir: &Path, needle: &str, hits: &mut Vec<PathBuf>) {
        let entries = match fs::read_dir(dir) {
            Ok(e) => e,
            Err(_) => return,
        };
        for ent in entries.flatten() {
            let p = ent.path();
            if p.is_dir() {
                walk(&p, needle, hits);
            } else if p.extension().and_then(|e| e.to_str()).map(|e| e.eq_ignore_ascii_case("inf")).unwrap_or(false) {
                if let Ok(text) = read_inf_text(&p) {
                    if text.contains(needle) {
                        hits.push(p);
                    }
                }
            }
        }
    }
    let mut hits = Vec::new();
    walk(root, &needle, &mut hits);
    hits.into_iter().next()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn extract_simple_zip() {
        let dir = std::env::temp_dir().join(format!("lanyen-zip-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let zip_path = dir.join("t.zip");
        {
            let f = File::create(&zip_path).unwrap();
            let mut z = zip::ZipWriter::new(f);
            let opt = zip::write::FileOptions::default();
            z.start_file("hello.txt", opt).unwrap();
            z.write_all(b"abc").unwrap();
            z.finish().unwrap();
        }
        let dest = dir.join("out");
        extract_zip(&zip_path, &dest).unwrap();
        assert_eq!(fs::read(dest.join("hello.txt")).unwrap(), b"abc");
        let _ = fs::remove_dir_all(&dir);
    }
}
