use std::env;
use std::process::Command;

pub fn is_admin() -> bool {
    #[cfg(windows)]
    {
        Command::new("fltmc")
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
    }
    #[cfg(not(windows))]
    {
        false
    }
}

/// Relaunch this exe elevated with the same args. Returns true if a new process was started.
pub fn request_elevation(reason: &str) -> bool {
    crate::console::warn(reason);
    crate::console::warn("即將跳出 UAC 提示…");
    #[cfg(windows)]
    {
        let exe = match env::current_exe() {
            Ok(p) => p,
            Err(e) => {
                crate::console::err(&format!("無法取得程式路徑：{e}"));
                return false;
            }
        };
        let args: Vec<String> = env::args().skip(1).collect();
        let mut params = String::new();
        for a in &args {
            if !params.is_empty() {
                params.push(' ');
            }
            params.push('"');
            params.push_str(&a.replace('"', ""));
            params.push('"');
        }
        let exe_w: Vec<u16> = exe.to_string_lossy().encode_utf16().chain(std::iter::once(0)).collect();
        let params_w: Vec<u16> = params.encode_utf16().chain(std::iter::once(0)).collect();
        let verb: Vec<u16> = "runas".encode_utf16().chain(std::iter::once(0)).collect();
        let rc = unsafe {
            windows_sys::Win32::UI::Shell::ShellExecuteW(
                std::ptr::null_mut(),
                verb.as_ptr(),
                exe_w.as_ptr(),
                if params.is_empty() {
                    std::ptr::null()
                } else {
                    params_w.as_ptr()
                },
                std::ptr::null(),
                windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL,
            )
        };
        if (rc as isize) <= 32 {
            crate::console::err("無法提權（可能已取消 UAC）。此步驟需要系統管理員權限。");
            crate::console::warn("請在檔案上按右鍵，選「以系統管理員身分執行」後再試一次。");
            return false;
        }
        crate::console::info("已啟動提權視窗，請在新視窗完成操作。");
        true
    }
    #[cfg(not(windows))]
    {
        crate::console::err("此步驟只能在 Windows 上以系統管理員執行。");
        false
    }
}

pub fn ensure_admin(reason: &str) -> bool {
    if is_admin() {
        return true;
    }
    let _ = request_elevation(reason);
    false
}
