use crate::error::{Result, StfError};

const RUN_VALUE: &str = "StF";

pub fn startup_command() -> Result<String> {
    let exe = std::env::current_exe()?;
    Ok(format!("\"{}\" --from-startup", exe.display()))
}

pub fn set_enabled(enabled: bool) -> Result<()> {
    #[cfg(windows)]
    {
        if enabled {
            write_run_value(&startup_command()?)
        } else {
            delete_run_value()
        }
    }
    #[cfg(not(windows))]
    {
        let _ = enabled;
        Ok(())
    }
}

/// If start-up is on, rewrite the entry to the current exe path.
/// If it is off, remove any leftover entry.
pub fn sync_with_setting(enabled: bool) -> Result<()> {
    set_enabled(enabled)
}

pub fn current_entry() -> Option<String> {
    #[cfg(windows)]
    {
        read_run_value()
    }
    #[cfg(not(windows))]
    {
        None
    }
}

#[cfg(windows)]
fn open_run_key(write: bool) -> Result<windows_sys::Win32::System::Registry::HKEY> {
    use windows_sys::Win32::Foundation::ERROR_SUCCESS;
    use windows_sys::Win32::System::Registry::{
        RegOpenKeyExW, HKEY_CURRENT_USER, KEY_QUERY_VALUE, KEY_SET_VALUE,
    };
    let sub: Vec<u16> = "Software\\Microsoft\\Windows\\CurrentVersion\\Run\0"
        .encode_utf16()
        .collect();
    let access = if write {
        KEY_SET_VALUE | KEY_QUERY_VALUE
    } else {
        KEY_QUERY_VALUE
    };
    unsafe {
        let mut key = std::ptr::null_mut();
        let rc = RegOpenKeyExW(HKEY_CURRENT_USER, sub.as_ptr(), 0, access, &mut key);
        if rc != ERROR_SUCCESS {
            return Err(StfError::new("無法開啟開機啟動設定。"));
        }
        Ok(key)
    }
}

#[cfg(windows)]
fn write_run_value(command: &str) -> Result<()> {
    use windows_sys::Win32::Foundation::ERROR_SUCCESS;
    use windows_sys::Win32::System::Registry::{RegCloseKey, RegSetValueExW, REG_SZ};
    let name: Vec<u16> = "StF\0".encode_utf16().collect();
    let mut value: Vec<u16> = command.encode_utf16().chain(std::iter::once(0)).collect();
    let key = open_run_key(true)?;
    let rc = unsafe {
        RegSetValueExW(
            key,
            name.as_ptr(),
            0,
            REG_SZ,
            value.as_mut_ptr() as *const u8,
            (value.len() * 2) as u32,
        )
    };
    unsafe {
        RegCloseKey(key);
    }
    if rc != ERROR_SUCCESS {
        return Err(StfError::new("無法設定開機自動啟動。"));
    }
    Ok(())
}

#[cfg(windows)]
fn delete_run_value() -> Result<()> {
    use windows_sys::Win32::System::Registry::{RegCloseKey, RegDeleteValueW};
    let name: Vec<u16> = "StF\0".encode_utf16().collect();
    let key = open_run_key(true)?;
    unsafe {
        let _ = RegDeleteValueW(key, name.as_ptr());
        RegCloseKey(key);
    }
    let _ = RUN_VALUE;
    Ok(())
}

#[cfg(windows)]
fn read_run_value() -> Option<String> {
    use windows_sys::Win32::Foundation::ERROR_SUCCESS;
    use windows_sys::Win32::System::Registry::{RegCloseKey, RegQueryValueExW, REG_SZ};
    let name: Vec<u16> = "StF\0".encode_utf16().collect();
    let key = open_run_key(false).ok()?;
    unsafe {
        let mut kind = 0u32;
        let mut size = 0u32;
        let rc = RegQueryValueExW(
            key,
            name.as_ptr(),
            std::ptr::null_mut(),
            &mut kind,
            std::ptr::null_mut(),
            &mut size,
        );
        if rc != ERROR_SUCCESS || kind != REG_SZ || size < 2 {
            RegCloseKey(key);
            return None;
        }
        let mut buf = vec![0u8; size as usize];
        let rc = RegQueryValueExW(
            key,
            name.as_ptr(),
            std::ptr::null_mut(),
            &mut kind,
            buf.as_mut_ptr(),
            &mut size,
        );
        RegCloseKey(key);
        if rc != ERROR_SUCCESS {
            return None;
        }
        let wide: Vec<u16> = buf
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .take_while(|c| *c != 0)
            .collect();
        Some(String::from_utf16_lossy(&wide))
    }
}
