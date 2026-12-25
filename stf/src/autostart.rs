use crate::error::{Result, StfError};

pub fn set_enabled(enabled: bool) -> Result<()> {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::Foundation::ERROR_SUCCESS;
        use windows_sys::Win32::System::Registry::{
            RegCloseKey, RegDeleteValueW, RegOpenKeyExW, RegSetValueExW, HKEY_CURRENT_USER,
            KEY_SET_VALUE, REG_SZ,
        };
        let sub: Vec<u16> = "Software\\Microsoft\\Windows\\CurrentVersion\\Run\0"
            .encode_utf16()
            .collect();
        let name: Vec<u16> = "StF\0".encode_utf16().collect();
        unsafe {
            let mut key = std::ptr::null_mut();
            let rc = RegOpenKeyExW(HKEY_CURRENT_USER, sub.as_ptr(), 0, KEY_SET_VALUE, &mut key);
            if rc != ERROR_SUCCESS {
                return Err(StfError::new("無法寫入開機啟動設定。"));
            }
            let result = if enabled {
                let exe = std::env::current_exe()?;
                let mut value: Vec<u16> = format!("\"{}\"", exe.display())
                    .encode_utf16()
                    .chain(std::iter::once(0))
                    .collect();
                let bytes = (value.len() * 2) as u32;
                let rc = RegSetValueExW(
                    key,
                    name.as_ptr(),
                    0,
                    REG_SZ,
                    value.as_mut_ptr() as *const u8,
                    bytes,
                );
                if rc != ERROR_SUCCESS {
                    Err(StfError::new("無法設定開機自動啟動。"))
                } else {
                    Ok(())
                }
            } else {
                let _ = RegDeleteValueW(key, name.as_ptr());
                Ok(())
            };
            RegCloseKey(key);
            result
        }
    }
    #[cfg(not(windows))]
    {
        let _ = enabled;
        Ok(())
    }
}
