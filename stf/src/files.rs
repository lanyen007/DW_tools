use crate::error::{Result, StfError};
use crate::jail::is_hidden_incoming;
use crate::names::{sanitize_filename, unique_path};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct ScanEntry {
    pub path: PathBuf,
    pub name: String,
    pub folder: String,
    pub size: u64,
    pub modified: String,
}

pub fn list_scans(root: &Path, query: &str) -> Vec<ScanEntry> {
    let mut out = Vec::new();
    collect(root, root, query, &mut out);
    out.sort_by(|a, b| b.modified.cmp(&a.modified).then(a.name.cmp(&b.name)));
    out
}

fn collect(root: &Path, dir: &Path, query: &str, out: &mut Vec<ScanEntry>) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for ent in rd.flatten() {
        let path = ent.path();
        let name = ent.file_name().to_string_lossy().into_owned();
        if is_hidden_incoming(&name) || name.starts_with('.') {
            continue;
        }
        if path.is_dir() {
            collect(root, &path, query, out);
            continue;
        }
        if !is_scan_file(&name) {
            continue;
        }
        if !query.is_empty() && !name.to_lowercase().contains(&query.to_lowercase()) {
            continue;
        }
        let meta = ent.metadata().ok();
        let size = meta.as_ref().map(|m| m.len()).unwrap_or(0);
        let modified = meta
            .and_then(|m| m.modified().ok())
            .map(|t| {
                let dt: chrono::DateTime<chrono::Local> = t.into();
                dt.format("%Y-%m-%d %H:%M").to_string()
            })
            .unwrap_or_default();
        let folder = path
            .parent()
            .and_then(|p| p.strip_prefix(root).ok())
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default();
        out.push(ScanEntry {
            path,
            name,
            folder,
            size,
            modified,
        });
    }
}

pub fn is_scan_file(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.ends_with(".pdf")
        || lower.ends_with(".jpg")
        || lower.ends_with(".jpeg")
        || lower.ends_with(".tif")
        || lower.ends_with(".tiff")
        || lower.ends_with(".png")
}

pub fn list_categories(root: &Path) -> Vec<String> {
    let mut out = vec![String::new()];
    if let Ok(rd) = std::fs::read_dir(root) {
        for ent in rd.flatten() {
            let name = ent.file_name().to_string_lossy().into_owned();
            if ent.path().is_dir() && !name.starts_with('.') {
                out.push(name);
            }
        }
    }
    out
}

pub fn rename_scan(path: &Path, new_name: &str) -> Result<PathBuf> {
    let new_name = sanitize_filename(new_name)?;
    let dest = path
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join(&new_name);
    if dest == path {
        return Ok(dest);
    }
    if dest.exists() {
        return Err(StfError::new("已有相同檔名，沒有覆蓋。請換一個名稱。"));
    }
    std::fs::rename(path, &dest)?;
    Ok(dest)
}

pub fn move_scan(path: &Path, dest_dir: &Path) -> Result<PathBuf> {
    std::fs::create_dir_all(dest_dir)?;
    let name = path
        .file_name()
        .ok_or_else(|| StfError::new("找不到檔名。"))?;
    let desired = dest_dir.join(name);
    if desired == path {
        return Ok(desired);
    }
    let dest = if desired.exists() {
        unique_path(&desired)
    } else {
        desired
    };
    std::fs::rename(path, &dest).or_else(|_| {
        std::fs::copy(path, &dest)?;
        std::fs::remove_file(path)?;
        Ok::<(), std::io::Error>(())
    })?;
    Ok(dest)
}

pub fn create_category(root: &Path, name: &str) -> Result<PathBuf> {
    let name = sanitize_filename(name)?;
    let dir = root.join(name);
    std::fs::create_dir_all(&dir)?;
    Ok(dir)
}

pub fn open_default(path: &Path) -> Result<()> {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        let wide: Vec<u16> = path.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
        let op: Vec<u16> = "open".encode_utf16().chain(std::iter::once(0)).collect();
        let rc = unsafe {
            windows_sys::Win32::UI::Shell::ShellExecuteW(
                std::ptr::null_mut(),
                op.as_ptr(),
                wide.as_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL,
            )
        };
        if (rc as isize) <= 32 {
            return Err(StfError::new("無法用預設程式開啟這個檔案。"));
        }
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        Err(StfError::new("只能在 Windows 上開啟檔案。"))
    }
}

pub fn recycle(path: &Path) -> Result<()> {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::UI::Shell::{
            SHFileOperationW, FO_DELETE, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_SILENT,
            SHFILEOPSTRUCTW,
        };
        let mut from: Vec<u16> = path.as_os_str().encode_wide().collect();
        from.push(0);
        from.push(0);
        let mut op = SHFILEOPSTRUCTW {
            hwnd: std::ptr::null_mut(),
            wFunc: FO_DELETE,
            pFrom: from.as_ptr(),
            pTo: std::ptr::null(),
            fFlags: (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_SILENT) as u16,
            fAnyOperationsAborted: 0,
            hNameMappings: std::ptr::null_mut(),
            lpszProgressTitle: std::ptr::null(),
        };
        let rc = unsafe { SHFileOperationW(&mut op) };
        if rc != 0 || op.fAnyOperationsAborted != 0 {
            return Err(StfError::new("無法把檔案移到資源回收筒。"));
        }
        Ok(())
    }
    #[cfg(not(windows))]
    {
        std::fs::remove_file(path)?;
        Ok(())
    }
}
