use std::path::PathBuf;

pub fn data_dir() -> PathBuf {
    if let Ok(dir) = std::env::var("STF_DATA_DIR") {
        return PathBuf::from(dir);
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(parent) = exe.parent() {
            let portable = parent.join("StF-data");
            if portable.is_dir() || parent.join("portable.txt").is_file() {
                return portable;
            }
        }
    }
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        return PathBuf::from(local).join("StF");
    }
    std::env::temp_dir().join("StF")
}

pub fn config_path() -> PathBuf {
    data_dir().join("config.json")
}

pub fn host_key_path() -> PathBuf {
    data_dir().join("sftp_host_ed25519")
}

pub fn log_path() -> PathBuf {
    data_dir().join("stf.log")
}

pub fn default_scan_folder() -> PathBuf {
    let drives = crate::drives::list_drives();
    if let Some(folder) = crate::drives::default_scans_folder(&drives, crate::drives::system_letter()) {
        return PathBuf::from(folder);
    }
    if let Ok(user) = std::env::var("USERPROFILE") {
        PathBuf::from(user).join("Documents").join("Scans")
    } else {
        PathBuf::from("C:\\Scans")
    }
}

pub fn ensure_data_dir() -> std::io::Result<PathBuf> {
    let dir = data_dir();
    std::fs::create_dir_all(&dir)?;
    Ok(dir)
}
