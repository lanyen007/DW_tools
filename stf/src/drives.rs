//! Fixed local disks that can hold the scan share.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DriveKind {
    Fixed,
    Removable,
    Optical,
    Remote,
    Other,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DriveInfo {
    pub letter: char,
    pub label: String,
    pub free_bytes: u64,
    pub kind: DriveKind,
    pub file_system: String,
}

impl DriveInfo {
    pub fn menu_label(&self) -> String {
        let name = if self.label.trim().is_empty() {
            "本機磁碟".to_string()
        } else {
            self.label.clone()
        };
        format!("{}: {} (可用 {})", self.letter, name, format_gb(self.free_bytes))
    }

    pub fn scans_path(&self) -> String {
        format!("{}:\\SCAN", self.letter)
    }
}

pub fn format_gb(bytes: u64) -> String {
    let gb = bytes as f64 / (1024.0 * 1024.0 * 1024.0);
    if gb >= 10.0 {
        format!("{gb:.0} GB")
    } else {
        format!("{gb:.1} GB")
    }
}

pub fn fixed_only(drives: &[DriveInfo]) -> Vec<DriveInfo> {
    drives
        .iter()
        .filter(|drive| drive.kind == DriveKind::Fixed)
        .cloned()
        .collect()
}

/// Prefer D only when D itself is a fixed disk. Otherwise use the Windows system disk.
pub fn default_letter(drives: &[DriveInfo], system: char) -> Option<char> {
    let fixed = fixed_only(drives);
    if fixed.iter().any(|drive| drive.letter == 'D') {
        return Some('D');
    }
    let system = system.to_ascii_uppercase();
    if fixed.iter().any(|drive| drive.letter == system) {
        return Some(system);
    }
    fixed.first().map(|drive| drive.letter)
}

pub fn default_scans_folder(drives: &[DriveInfo], system: char) -> Option<String> {
    default_letter(drives, system).map(|letter| format!("{letter}:\\SCAN"))
}

pub fn list_fixed_drives() -> Vec<DriveInfo> {
    fixed_only(&list_drives())
}

pub fn system_letter() -> char {
    std::env::var("SystemDrive")
        .ok()
        .and_then(|value| value.chars().next())
        .unwrap_or('C')
        .to_ascii_uppercase()
}

pub fn list_drives() -> Vec<DriveInfo> {
    #[cfg(windows)]
    {
        win::list_drives()
    }
    #[cfg(not(windows))]
    {
        Vec::new()
    }
}

pub fn volume_file_system(path: &std::path::Path) -> Option<String> {
    #[cfg(windows)]
    {
        win::volume_file_system(path)
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        None
    }
}

#[cfg(windows)]
mod win {
    use super::{DriveInfo, DriveKind};
    use std::path::Path;

    pub fn list_drives() -> Vec<DriveInfo> {
        let mask = unsafe { windows_sys::Win32::Storage::FileSystem::GetLogicalDrives() };
        let mut drives = Vec::new();
        for index in 0..26 {
            if mask & (1 << index) == 0 {
                continue;
            }
            let letter = (b'A' + index as u8) as char;
            let root = format!("{letter}:\\");
            let wide = wide(&root);
            let kind = match unsafe { windows_sys::Win32::Storage::FileSystem::GetDriveTypeW(wide.as_ptr()) } {
                2 => DriveKind::Removable,
                3 => DriveKind::Fixed,
                4 => DriveKind::Remote,
                5 => DriveKind::Optical,
                _ => DriveKind::Other,
            };
            // Volume queries on an empty optical drive or a disconnected disk can hang.
            let (label, file_system, free_bytes) = if kind == DriveKind::Fixed {
                let (label, file_system) = volume_info(&wide);
                (label, file_system, free_space(&wide))
            } else {
                (String::new(), String::new(), 0)
            };
            drives.push(DriveInfo {
                letter,
                label,
                free_bytes,
                kind,
                file_system,
            });
        }
        drives
    }

    pub fn volume_file_system(path: &Path) -> Option<String> {
        let text = path.to_string_lossy();
        let root = if text.len() >= 2 && text.as_bytes()[1] == b':' {
            format!("{}\\", &text[..2])
        } else {
            return None;
        };
        let wide = wide(&root);
        let (_, fs) = volume_info(&wide);
        if fs.is_empty() {
            None
        } else {
            Some(fs)
        }
    }

    fn volume_info(root: &[u16]) -> (String, String) {
        let mut label = [0u16; 64];
        let mut fs = [0u16; 32];
        let ok = unsafe {
            windows_sys::Win32::Storage::FileSystem::GetVolumeInformationW(
                root.as_ptr(),
                label.as_mut_ptr(),
                label.len() as u32,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                fs.as_mut_ptr(),
                fs.len() as u32,
            )
        };
        if ok == 0 {
            return (String::new(), String::new());
        }
        (from_wide(&label), from_wide(&fs))
    }

    fn free_space(root: &[u16]) -> u64 {
        let mut free = 0u64;
        let ok = unsafe {
            windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW(
                root.as_ptr(),
                &mut free,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            )
        };
        if ok == 0 {
            0
        } else {
            free
        }
    }

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn from_wide(buf: &[u16]) -> String {
        let len = buf.iter().position(|c| *c == 0).unwrap_or(buf.len());
        String::from_utf16_lossy(&buf[..len])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn drive(letter: char, kind: DriveKind) -> DriveInfo {
        DriveInfo {
            letter,
            label: "資料".into(),
            free_bytes: 320 * 1024 * 1024 * 1024,
            kind,
            file_system: "NTFS".into(),
        }
    }

    #[test]
    fn optical_d_is_not_the_default() {
        let drives = vec![drive('C', DriveKind::Fixed), drive('D', DriveKind::Optical)];
        assert_eq!(default_letter(&drives, 'C'), Some('C'));
        assert_eq!(fixed_only(&drives).len(), 1);
    }

    #[test]
    fn missing_d_uses_system_disk() {
        let drives = vec![drive('C', DriveKind::Fixed)];
        assert_eq!(default_scans_folder(&drives, 'C').as_deref(), Some("C:\\SCAN"));
        assert_eq!(drive('D', DriveKind::Fixed).scans_path(), "D:\\SCAN");
    }

    #[test]
    fn only_c() {
        let drives = vec![drive('C', DriveKind::Fixed), drive('E', DriveKind::Removable)];
        assert_eq!(default_letter(&drives, 'C'), Some('C'));
        assert!(fixed_only(&drives).iter().all(|drive| drive.letter == 'C'));
    }

    #[test]
    fn fixed_d_wins_and_e_f_are_listed() {
        let drives = vec![
            drive('C', DriveKind::Fixed),
            drive('D', DriveKind::Fixed),
            drive('E', DriveKind::Fixed),
            drive('F', DriveKind::Fixed),
            drive('G', DriveKind::Remote),
        ];
        assert_eq!(default_letter(&drives, 'C'), Some('D'));
        let letters: Vec<char> = fixed_only(&drives).iter().map(|drive| drive.letter).collect();
        assert_eq!(letters, vec!['C', 'D', 'E', 'F']);
        assert!(drives[1].menu_label().contains("D: 資料"));
    }
}
