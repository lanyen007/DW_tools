/// system, light, or dark. Default is system.
pub fn normalize(mode: &str) -> &'static str {
    match mode {
        "light" => "light",
        "dark" => "dark",
        _ => "system",
    }
}

pub fn system_prefers_dark() -> bool {
    #[cfg(windows)]
    {
        windows_prefers_dark()
    }
    #[cfg(not(windows))]
    {
        false
    }
}

pub fn resolve_dark(mode: &str) -> bool {
    match normalize(mode) {
        "dark" => true,
        "light" => false,
        _ => system_prefers_dark(),
    }
}

#[cfg(windows)]
fn windows_prefers_dark() -> bool {
    use windows_sys::Win32::Foundation::ERROR_SUCCESS;
    use windows_sys::Win32::System::Registry::{
        RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY_CURRENT_USER, KEY_QUERY_VALUE, REG_DWORD,
    };
    let sub: Vec<u16> = "Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize\0"
        .encode_utf16()
        .collect();
    let name: Vec<u16> = "AppsUseLightTheme\0".encode_utf16().collect();
    unsafe {
        let mut key = std::ptr::null_mut();
        if RegOpenKeyExW(HKEY_CURRENT_USER, sub.as_ptr(), 0, KEY_QUERY_VALUE, &mut key) != ERROR_SUCCESS
        {
            return false;
        }
        let mut kind = 0u32;
        let mut data = 1u32;
        let mut size = 4u32;
        let rc = RegQueryValueExW(
            key,
            name.as_ptr(),
            std::ptr::null_mut(),
            &mut kind,
            &mut data as *mut u32 as *mut u8,
            &mut size,
        );
        RegCloseKey(key);
        rc == ERROR_SUCCESS && kind == REG_DWORD && data == 0
    }
}
