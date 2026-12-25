use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Manifest {
    pub version: u32,
    pub updated: String,
    pub files: Vec<ManifestFile>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ManifestFile {
    pub rel: String,
    pub url: String,
    pub size: u64,
    pub sha256: String,
    pub ok: bool,
}

pub fn sha256_file(path: &Path) -> Result<String, String> {
    let mut f = File::open(path).map_err(|e| e.to_string())?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = f.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex::encode(hasher.finalize()))
}

pub fn load(path: &Path) -> Manifest {
    match fs::read_to_string(path) {
        Ok(text) => serde_json::from_str(text.trim_start_matches('\u{feff}')).unwrap_or_default(),
        Err(_) => Manifest {
            version: 1,
            ..Default::default()
        },
    }
}

pub fn save(path: &Path, manifest: &Manifest) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let tmp = path.with_extension("json.partial");
    let text = serde_json::to_string_pretty(manifest).map_err(|e| e.to_string())?;
    {
        let mut f = File::create(&tmp).map_err(|e| e.to_string())?;
        f.write_all(text.as_bytes()).map_err(|e| e.to_string())?;
        f.sync_all().ok();
    }
    fs::rename(&tmp, path).map_err(|e| e.to_string())?;
    Ok(())
}

pub fn upsert(manifest: &mut Manifest, file: ManifestFile) {
    if let Some(existing) = manifest.files.iter_mut().find(|f| f.rel == file.rel) {
        *existing = file;
    } else {
        manifest.files.push(file);
    }
}

pub fn verify_recorded(root: &Path, entry: &ManifestFile) -> Result<(), String> {
    let path = root.join(&entry.rel);
    if !path.is_file() {
        return Err(format!("找不到檔案：{}", entry.rel));
    }
    let meta = fs::metadata(&path).map_err(|e| e.to_string())?;
    if entry.size > 0 && meta.len() != entry.size {
        return Err(format!(
            "大小不符：{} 期望 {} 實際 {}",
            entry.rel, entry.size, meta.len()
        ));
    }
    if !entry.sha256.is_empty() {
        let got = sha256_file(&path)?;
        if got != entry.sha256.to_ascii_lowercase() {
            return Err(format!("SHA-256 不符：{}", entry.rel));
        }
    }
    Ok(())
}

pub fn partial_path(dest: &Path) -> PathBuf {
    let mut s = dest.as_os_str().to_os_string();
    s.push(".partial");
    PathBuf::from(s)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn manifest_roundtrip_and_verify() {
        let dir = std::env::temp_dir().join(format!("lanyen-man-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let file = dir.join("a.bin");
        {
            let mut f = File::create(&file).unwrap();
            f.write_all(b"hello-lanyen").unwrap();
        }
        let hash = sha256_file(&file).unwrap();
        let mut man = Manifest {
            version: 1,
            updated: "now".into(),
            files: vec![],
        };
        upsert(
            &mut man,
            ManifestFile {
                rel: "a.bin".into(),
                url: "https://example.invalid/a.bin".into(),
                size: 12,
                sha256: hash.clone(),
                ok: true,
            },
        );
        let path = dir.join("manifest.json");
        save(&path, &man).unwrap();
        let loaded = load(&path);
        assert_eq!(loaded.files.len(), 1);
        verify_recorded(&dir, &loaded.files[0]).unwrap();
        let mut bad = loaded.files[0].clone();
        bad.sha256 = "00".repeat(32);
        assert!(verify_recorded(&dir, &bad).is_err());
        let _ = fs::remove_dir_all(&dir);
    }
}
