use crate::error::{Result, StfError};
use std::path::{Path, PathBuf};

/// Pick a destination that does not already exist. Never overwrite silently.
pub fn unique_path(desired: &Path) -> PathBuf {
    if !desired.exists() {
        return desired.to_path_buf();
    }
    let parent = desired.parent().unwrap_or_else(|| Path::new("."));
    let stem = desired
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "scan".into());
    let ext = desired
        .extension()
        .map(|s| format!(".{}", s.to_string_lossy()))
        .unwrap_or_default();
    for n in 2..10_000 {
        let candidate = parent.join(format!("{stem} ({n}){ext}"));
        if !candidate.exists() {
            return candidate;
        }
    }
    parent.join(format!(
        "{stem} ({}){ext}",
        chrono::Local::now().format("%Y%m%d-%H%M%S")
    ))
}

pub fn sanitize_filename(name: &str) -> Result<String> {
    let name = name.trim().trim_matches(['/', '\\']);
    if name.is_empty() {
        return Err(StfError::new("檔名不可空白。"));
    }
    if name == "." || name == ".." {
        return Err(StfError::new("檔名不正確。"));
    }
    if name.contains(['/', '\\', '\0']) {
        return Err(StfError::new("檔名不可包含路徑。"));
    }
    Ok(name.to_string())
}

pub fn decode_ftp_text(bytes: &[u8]) -> String {
    if let Ok(s) = std::str::from_utf8(bytes) {
        return s.to_string();
    }
    let (cow, _, _) = encoding_rs::BIG5.decode(bytes);
    cow.into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn unique_path_does_not_overwrite() {
        let dir = tempfile::tempdir().unwrap();
        let first = dir.path().join("掃描.pdf");
        fs::write(&first, b"a").unwrap();
        let second = unique_path(&first);
        assert_eq!(second.file_name().unwrap(), "掃描 (2).pdf");
        fs::write(&second, b"b").unwrap();
        let third = unique_path(&first);
        assert_eq!(third.file_name().unwrap(), "掃描 (3).pdf");
    }
}
