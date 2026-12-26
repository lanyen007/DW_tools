//! Elevated helper results. The GUI process is not elevated, so the helper
//! writes `{ ok, action, message }` here and the GUI reads it after the helper exits.
//! The file must never contain a password.

use crate::error::{Result, StfError};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};

pub const RESULT_FILE: &str = "elevated-result.json";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ElevatedResult {
    pub ok: bool,
    pub action: String,
    pub message: String,
}

pub fn result_path() -> PathBuf {
    crate::paths::data_dir().join(RESULT_FILE)
}

pub fn result_path_in(dir: &Path) -> PathBuf {
    dir.join(RESULT_FILE)
}

pub fn write_result(action: &str, outcome: &Result<String>) -> i32 {
    write_result_in(&crate::paths::data_dir(), action, outcome)
}

pub fn write_result_in(dir: &Path, action: &str, outcome: &Result<String>) -> i32 {
    let (ok, message) = match outcome {
        Ok(message) => (true, message.clone()),
        Err(err) => (false, err.message.clone()),
    };
    let payload = ElevatedResult {
        ok,
        action: action.to_string(),
        message: scrub_message(&message),
    };
    let _ = std::fs::create_dir_all(dir);
    let path = result_path_in(dir);
    let text = serde_json::to_string_pretty(&payload).unwrap_or_else(|_| {
        "{\"ok\":false,\"action\":\"\",\"message\":\"無法寫入操作結果。\"}".into()
    });
    if std::fs::write(&path, text).is_err() {
        return 1;
    }
    if ok {
        0
    } else {
        1
    }
}

/// Read and delete the result file. `None` means the helper left no result.
pub fn take_result() -> Option<ElevatedResult> {
    take_result_in(&crate::paths::data_dir())
}

pub fn take_result_in(dir: &Path) -> Option<ElevatedResult> {
    let path = result_path_in(dir);
    let text = std::fs::read_to_string(&path).ok()?;
    let _ = std::fs::remove_file(&path);
    serde_json::from_str(&text).ok()
}

pub fn clear_result() {
    let _ = std::fs::remove_file(result_path());
}

/// Turn a helper exit into a result the screen can show.
/// A missing file is always a failure, including when the helper exited with 0.
pub fn finish_wait(exit_code: u32, taken: Option<ElevatedResult>, action: &str) -> ElevatedResult {
    if let Some(result) = taken {
        return result;
    }
    let message = if exit_code == 0 {
        "系統管理員程序已結束，但沒有回報結果。請再試一次。若剛才是用另一個系統管理員帳戶同意權限，請關閉 StF，在 StF.exe 上按右鍵，選擇「以系統管理員身分執行」。".to_string()
    } else {
        "系統管理員程序沒有完成，而且沒有留下錯誤說明。請再試一次。若剛才是用另一個系統管理員帳戶同意權限，請關閉 StF，在 StF.exe 上按右鍵，選擇「以系統管理員身分執行」。".to_string()
    };
    ElevatedResult {
        ok: false,
        action: action.to_string(),
        message,
    }
}

pub fn password_unreadable_message() -> &'static str {
    "系統管理員程序讀不到原本儲存的密碼。若剛才是用另一個系統管理員帳戶同意權限，請關閉 StF，在 StF.exe 上按右鍵，選擇「以系統管理員身分執行」後再建立共用。"
}

pub fn config_missing_message() -> &'static str {
    "系統管理員程序找不到原本的設定。請關閉 StF，在 StF.exe 上按右鍵，選擇「以系統管理員身分執行」後再試一次。"
}

fn scrub_message(message: &str) -> String {
    let lower = message.to_ascii_lowercase();
    if lower.contains("password") || message.contains("密碼=") || message.contains("密碼:") {
        return "操作沒有完成。詳細原因已隱藏，因為內容可能含有密碼。".into();
    }
    message.to_string()
}

/// Ask for elevation, then wait on a background thread until the helper exits.
pub fn request_elevation(action: &str) -> Result<Receiver<ElevatedResult>> {
    let dir = crate::paths::ensure_data_dir().map_err(|err| {
        StfError::new(format!("無法準備設定資料夾，所以沒有要求系統管理員權限：{err}"))
    })?;
    clear_result();
    let action = action.to_string();
    let (tx, rx) = mpsc::channel::<ElevatedResult>();
    #[cfg(windows)]
    {
        let process = ProcessHandle(launch_elevated(&action, &dir)?);
        let wait_action = action.clone();
        std::thread::spawn(move || {
            let exit_code = wait_for_process(process);
            let taken = take_result_in(&dir);
            let result = finish_wait(exit_code, taken, &wait_action);
            let _ = tx.send(result);
        });
        Ok(rx)
    }
    #[cfg(not(windows))]
    {
        let _ = (action, dir, tx, rx);
        Err(StfError::new("只能在 Windows 上要求系統管理員權限。"))
    }
}

#[cfg(windows)]
struct ProcessHandle(windows_sys::Win32::Foundation::HANDLE);

#[cfg(windows)]
unsafe impl Send for ProcessHandle {}

#[cfg(windows)]
fn launch_elevated(action: &str, dir: &Path) -> Result<windows_sys::Win32::Foundation::HANDLE> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Foundation::{GetLastError, ERROR_CANCELLED};
    use windows_sys::Win32::UI::Shell::{
        ShellExecuteExW, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_HIDE;

    let exe = std::env::current_exe().map_err(|err| StfError::new(format!("找不到 StF.exe：{err}")))?;
    let exe_w: Vec<u16> = exe.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
    let dir_text = dir.to_string_lossy();
    let params = format!(
        "\"{}\" \"--data-dir\" \"{}\"",
        action.replace('"', ""),
        dir_text.replace('"', "")
    );
    let params_w: Vec<u16> = params.encode_utf16().chain(std::iter::once(0)).collect();
    let verb: Vec<u16> = "runas".encode_utf16().chain(std::iter::once(0)).collect();
    let work_dir = exe
        .parent()
        .map(|parent| parent.as_os_str().encode_wide().chain(std::iter::once(0)).collect::<Vec<u16>>())
        .unwrap_or_else(|| vec![0]);

    let mut info = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS,
        hwnd: std::ptr::null_mut(),
        lpVerb: verb.as_ptr(),
        lpFile: exe_w.as_ptr(),
        lpParameters: params_w.as_ptr(),
        lpDirectory: work_dir.as_ptr(),
        nShow: SW_HIDE,
        hInstApp: std::ptr::null_mut(),
        lpIDList: std::ptr::null_mut(),
        lpClass: std::ptr::null(),
        hkeyClass: std::ptr::null_mut(),
        dwHotKey: 0,
        Anonymous: unsafe { std::mem::zeroed() },
        hProcess: std::ptr::null_mut(),
    };
    let launched = unsafe { ShellExecuteExW(&mut info) };
    if launched == 0 {
        let code = unsafe { GetLastError() };
        if code == ERROR_CANCELLED {
            return Err(StfError::new("已取消系統管理員權限要求，這次沒有變更。"));
        }
        return Err(StfError::new(
            "無法開啟系統管理員程序。請在 StF.exe 上按右鍵，選擇「以系統管理員身分執行」後再試一次。",
        ));
    }
    if info.hProcess.is_null() {
        return Err(StfError::new(
            "系統管理員程序已啟動，但無法等待它結束。請查看接收設定裡的結果，或再試一次。",
        ));
    }
    Ok(info.hProcess)
}

#[cfg(windows)]
fn wait_for_process(process: ProcessHandle) -> u32 {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{GetExitCodeProcess, WaitForSingleObject, INFINITE};
    let handle = process.0;
    unsafe {
        WaitForSingleObject(handle, INFINITE);
        let mut code = 1u32;
        if GetExitCodeProcess(handle, &mut code) == 0 {
            code = 1;
        }
        CloseHandle(handle);
        code
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir() -> tempfile::TempDir {
        tempfile::tempdir().unwrap()
    }

    #[test]
    fn success_result_is_written_read_and_removed() {
        let dir = temp_dir();
        let code = write_result_in(dir.path(), "--elevated-smb-setup", &Ok("SMB 共用已建立。".into()));
        assert_eq!(code, 0);
        let path = result_path_in(dir.path());
        assert!(path.is_file());
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(!text.contains("stfscan"));
        assert!(!text.to_ascii_lowercase().contains("password"));
        let taken = take_result_in(dir.path()).expect("result");
        assert!(taken.ok);
        assert_eq!(taken.action, "--elevated-smb-setup");
        assert_eq!(taken.message, "SMB 共用已建立。");
        assert!(!path.exists());
        assert!(take_result_in(dir.path()).is_none());
    }

    #[test]
    fn failure_result_is_written_read_and_removed() {
        let dir = temp_dir();
        let err = StfError::new("這台電腦的 Windows 密碼原則不接受這組密碼。");
        let code = write_result_in(dir.path(), "--elevated-smb-setup", &Err(err));
        assert_eq!(code, 1);
        let taken = take_result_in(dir.path()).expect("result");
        assert!(!taken.ok);
        assert!(taken.message.contains("密碼原則"));
        assert!(!result_path_in(dir.path()).exists());
    }

    #[test]
    fn missing_result_file_is_a_failure() {
        let dir = temp_dir();
        assert!(take_result_in(dir.path()).is_none());
        let failed = finish_wait(1, None, "--elevated-smb-setup");
        assert!(!failed.ok);
        assert!(failed.message.contains("沒有留下錯誤說明"));
        let silent = finish_wait(0, None, "--elevated-smb-undo");
        assert!(!silent.ok);
        assert!(silent.message.contains("沒有回報結果"));
        assert!(!result_path_in(dir.path()).exists());
    }

    #[test]
    fn result_file_drops_messages_that_look_like_passwords() {
        let dir = temp_dir();
        let err = StfError::new("password=stfscan");
        write_result_in(dir.path(), "--elevated-smb-setup", &Err(err));
        let text = std::fs::read_to_string(result_path_in(dir.path())).unwrap();
        assert!(!text.contains("stfscan"));
        let taken = take_result_in(dir.path()).unwrap();
        assert!(!taken.ok);
        assert!(!taken.message.contains("stfscan"));
    }
}
