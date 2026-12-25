use std::env;
use std::fs;
use std::path::{Path, PathBuf};

pub fn exe_dir() -> PathBuf {
    env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()))
        .unwrap_or_else(|| env::current_dir().unwrap_or_else(|_| PathBuf::from(".")))
}

pub fn data_dir() -> PathBuf {
    exe_dir().join("data")
}

pub fn ensure_data_layout() {
    let root = data_dir();
    for sub in [
        "drivers",
        "drivers/packages",
        "drivers/packages/fuji-old",
        "drivers/catalogs",
        "tools",
        "scripts",
        "apps",
    ] {
        let _ = fs::create_dir_all(root.join(sub));
    }
}

pub fn find_data_file(rel: &str) -> Option<PathBuf> {
    let p = data_dir().join(rel);
    if p.is_file() {
        Some(p)
    } else {
        None
    }
}

pub fn missing_file_message(rel: &str) -> String {
    format!(
        "找不到檔案：data\\{rel}\n請在有網路的電腦上執行本程式，選 [7] 準備／更新離線資料，完成後再把整個資料夾（含 data）複製到隨身碟。"
    )
}

pub fn log_path() -> PathBuf {
    let beside = exe_dir().join("lanyen-offline.log");
    if can_write_beside(&beside) {
        beside
    } else {
        env::temp_dir().join("lanyen-offline.log")
    }
}

fn can_write_beside(path: &Path) -> bool {
    let probe = path.with_file_name(".lanyen-write-test");
    match fs::write(&probe, b"ok") {
        Ok(_) => {
            let _ = fs::remove_file(&probe);
            true
        }
        Err(_) => false,
    }
}

pub fn work_dir(prefix: &str) -> Result<PathBuf, String> {
    let dir = env::temp_dir().join(format!(
        "{prefix}-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    ));
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(dir)
}
