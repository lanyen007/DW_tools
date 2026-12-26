//! Desktop shortcut for the scan folder. Undo removes only a shortcut StF created.

use crate::error::{Result, StfError};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

const LINK_NAME: &str = "掃描.lnk";

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ShortcutState {
    pub created: bool,
    pub path: String,
    pub target: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShortcutPlan {
    Create,
    AlreadyOurs,
    ForeignExists,
}

fn state_path() -> PathBuf {
    crate::paths::data_dir().join("shortcut-state.json")
}

pub fn load_state() -> Option<ShortcutState> {
    let text = std::fs::read_to_string(state_path()).ok()?;
    serde_json::from_str(&text).ok()
}

fn save_state(state: &ShortcutState) -> Result<()> {
    crate::paths::ensure_data_dir()?;
    std::fs::write(state_path(), serde_json::to_string_pretty(state)?)?;
    Ok(())
}

pub fn desktop_dir() -> PathBuf {
    if let Ok(dir) = std::env::var("STF_DESKTOP_DIR") {
        return PathBuf::from(dir);
    }
    #[cfg(windows)]
    {
        if let Some(dir) = known_desktop() {
            return dir;
        }
    }
    if let Ok(profile) = std::env::var("USERPROFILE") {
        return PathBuf::from(profile).join("Desktop");
    }
    std::env::temp_dir().join("Desktop")
}

pub fn shortcut_path() -> PathBuf {
    desktop_dir().join(LINK_NAME)
}

pub fn plan_shortcut(target: &Path) -> ShortcutPlan {
    let path = shortcut_path();
    if !path.exists() {
        return ShortcutPlan::Create;
    }
    if let Some(state) = load_state() {
        if state.created
            && Path::new(&state.path) == path
            && Path::new(&state.target) == target
            && shortcut_contains_target(&path, target)
        {
            return ShortcutPlan::AlreadyOurs;
        }
        if state.created && Path::new(&state.path) == path {
            return ShortcutPlan::AlreadyOurs;
        }
    }
    ShortcutPlan::ForeignExists
}

/// Create `掃描.lnk`. A shortcut StF did not create is left untouched unless `overwrite` is true.
pub fn create_shortcut(target: &Path, overwrite: bool) -> Result<String> {
    if !target.is_dir() {
        return Err(StfError::new("掃描資料夾還不存在，無法建立桌面捷徑。"));
    }
    std::fs::create_dir_all(desktop_dir())?;
    let path = shortcut_path();
    match plan_shortcut(target) {
        ShortcutPlan::AlreadyOurs => {
            write_folder_shortcut(&path, target)?;
            save_state(&ShortcutState {
                created: true,
                path: path.to_string_lossy().into_owned(),
                target: target.to_string_lossy().into_owned(),
            })?;
            return Ok(format!("桌面捷徑已指向 {}。", target.display()));
        }
        ShortcutPlan::ForeignExists if !overwrite => {
            return Err(StfError::new(
                "桌面已有「掃描.lnk」，而且不是 StF 建立的。StF 不會直接覆寫。若要改用 StF 的捷徑，請確認後再建立。",
            ));
        }
        ShortcutPlan::Create | ShortcutPlan::ForeignExists => {}
    }
    write_folder_shortcut(&path, target)?;
    save_state(&ShortcutState {
        created: true,
        path: path.to_string_lossy().into_owned(),
        target: target.to_string_lossy().into_owned(),
    })?;
    Ok(format!("已在桌面建立捷徑「掃描」，指向 {}。", target.display()))
}

pub fn undo_shortcut() -> Result<bool> {
    let Some(state) = load_state() else {
        return Ok(false);
    };
    if !state.created {
        let _ = std::fs::remove_file(state_path());
        return Ok(false);
    }
    let path = PathBuf::from(&state.path);
    if path.exists() && shortcut_contains_target(&path, Path::new(&state.target)) {
        std::fs::remove_file(&path)?;
    }
    let _ = std::fs::remove_file(state_path());
    Ok(true)
}

pub fn unc_path(computer: &str, share: &str) -> String {
    format!("\\\\{}\\{}", computer.trim(), share.trim())
}

fn shortcut_contains_target(path: &Path, target: &Path) -> bool {
    let Ok(bytes) = std::fs::read(path) else {
        return false;
    };
    let wide: Vec<u8> = target
        .to_string_lossy()
        .encode_utf16()
        .flat_map(|unit| unit.to_le_bytes())
        .collect();
    bytes.windows(wide.len()).any(|window| window == wide)
}

fn write_folder_shortcut(path: &Path, target: &Path) -> Result<()> {
    let bytes = folder_shortcut_bytes(&target.to_string_lossy());
    std::fs::write(path, bytes)?;
    Ok(())
}

/// Minimal Shell Link for a local folder, with a Unicode path so Chinese folder names survive.
pub fn folder_shortcut_bytes(target: &str) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&0x4Cu32.to_le_bytes());
    out.extend_from_slice(&[
        0x01, 0x14, 0x02, 0x00, 0x00, 0x00, 0x00, 0x00, 0xC0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x46,
    ]);
    // HasLinkInfo | IsUnicode
    out.extend_from_slice(&0x0000_0082u32.to_le_bytes());
    out.extend_from_slice(&0x10u32.to_le_bytes()); // FILE_ATTRIBUTE_DIRECTORY
    out.extend_from_slice(&[0u8; 24]); // timestamps
    out.extend_from_slice(&0u32.to_le_bytes()); // size
    out.extend_from_slice(&0i32.to_le_bytes()); // icon
    out.extend_from_slice(&1u32.to_le_bytes()); // SW_SHOWNORMAL
    out.extend_from_slice(&0u16.to_le_bytes()); // hotkey
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());

    let ansi = ansi_path(target);
    let wide: Vec<u16> = target.encode_utf16().chain(std::iter::once(0)).collect();
    let suffix_ansi = [0u8];
    let suffix_wide = [0u16];
    let header_size = 0x24u32;
    let volume_offset = header_size;
    let volume_size = 0x11u32;
    let local_offset = volume_offset + volume_size;
    let suffix_offset = local_offset + ansi.len() as u32;
    let local_uni_offset = suffix_offset + suffix_ansi.len() as u32;
    let suffix_uni_offset = local_uni_offset + (wide.len() as u32) * 2;
    let link_info_size = suffix_uni_offset + (suffix_wide.len() as u32) * 2;

    let mut info = Vec::new();
    info.extend_from_slice(&link_info_size.to_le_bytes());
    info.extend_from_slice(&header_size.to_le_bytes());
    info.extend_from_slice(&1u32.to_le_bytes());
    info.extend_from_slice(&volume_offset.to_le_bytes());
    info.extend_from_slice(&local_offset.to_le_bytes());
    info.extend_from_slice(&0u32.to_le_bytes());
    info.extend_from_slice(&suffix_offset.to_le_bytes());
    info.extend_from_slice(&local_uni_offset.to_le_bytes());
    info.extend_from_slice(&suffix_uni_offset.to_le_bytes());
    info.extend_from_slice(&volume_size.to_le_bytes());
    info.extend_from_slice(&3u32.to_le_bytes()); // DRIVE_FIXED
    info.extend_from_slice(&0u32.to_le_bytes());
    info.extend_from_slice(&0x10u32.to_le_bytes());
    info.push(0);
    info.extend_from_slice(&ansi);
    info.extend_from_slice(&suffix_ansi);
    for unit in &wide {
        info.extend_from_slice(&unit.to_le_bytes());
    }
    for unit in &suffix_wide {
        info.extend_from_slice(&unit.to_le_bytes());
    }
    out.extend_from_slice(&info);
    out
}

fn ansi_path(target: &str) -> Vec<u8> {
    let mut bytes: Vec<u8> = target
        .chars()
        .map(|ch| if ch.is_ascii() { ch as u8 } else { b'?' })
        .collect();
    bytes.push(0);
    bytes
}

#[cfg(windows)]
fn known_desktop() -> Option<PathBuf> {
    use windows_sys::Win32::UI::Shell::{FOLDERID_Desktop, SHGetKnownFolderPath, KF_FLAG_DEFAULT};
    unsafe {
        let mut raw = std::ptr::null_mut();
        let hr = SHGetKnownFolderPath(&FOLDERID_Desktop, KF_FLAG_DEFAULT as u32, std::ptr::null_mut(), &mut raw);
        if hr != 0 || raw.is_null() {
            return None;
        }
        let mut len = 0usize;
        while *raw.add(len) != 0 {
            len += 1;
        }
        let text = String::from_utf16_lossy(std::slice::from_raw_parts(raw, len));
        windows_sys::Win32::System::Com::CoTaskMemFree(raw as _);
        Some(PathBuf::from(text))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unicode_target_is_stored_in_the_shortcut() {
        let bytes = folder_shortcut_bytes("D:\\掃描資料");
        let wide: Vec<u8> = "D:\\掃描資料"
            .encode_utf16()
            .flat_map(|unit| unit.to_le_bytes())
            .collect();
        assert!(bytes.windows(wide.len()).any(|window| window == wide));
        assert_eq!(&bytes[0..4], &0x4Cu32.to_le_bytes());
    }

    #[test]
    fn foreign_shortcut_is_not_overwritten() {
        let root = tempfile_dir();
        std::env::set_var("STF_DATA_DIR", root.join("data"));
        std::env::set_var("STF_DESKTOP_DIR", root.join("desktop"));
        let target = root.join("scans");
        std::fs::create_dir_all(&target).unwrap();
        std::fs::create_dir_all(root.join("desktop")).unwrap();
        std::fs::write(shortcut_path(), b"not-stf").unwrap();
        let err = create_shortcut(&target, false).unwrap_err();
        assert!(err.message.contains("不會直接覆寫"));
        assert_eq!(std::fs::read(shortcut_path()).unwrap(), b"not-stf");
        create_shortcut(&target, true).unwrap();
        assert!(shortcut_contains_target(&shortcut_path(), &target));
        assert!(undo_shortcut().unwrap());
        assert!(!shortcut_path().exists());
    }

    #[test]
    fn undo_leaves_a_foreign_shortcut() {
        let root = tempfile_dir();
        std::env::set_var("STF_DATA_DIR", root.join("data2"));
        std::env::set_var("STF_DESKTOP_DIR", root.join("desktop2"));
        std::fs::create_dir_all(root.join("desktop2")).unwrap();
        std::fs::write(shortcut_path(), b"keep-me").unwrap();
        assert!(!undo_shortcut().unwrap());
        assert_eq!(std::fs::read(shortcut_path()).unwrap(), b"keep-me");
    }

    fn tempfile_dir() -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "stf-shortcut-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }
}
