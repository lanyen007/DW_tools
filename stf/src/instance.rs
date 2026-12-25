/// Keep only one StF window. A second start asks the first copy to show itself.

#[cfg(windows)]
mod win {
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0};
    use windows_sys::Win32::System::Threading::{
        CreateEventW, CreateMutexW, OpenEventW, OpenMutexW, SetEvent, WaitForSingleObject,
        EVENT_MODIFY_STATE, SYNCHRONIZATION_SYNCHRONIZE,
    };

    pub struct InstanceGuard {
        mutex: HANDLE,
        event: HANDLE,
        _lock: std::fs::File,
    }

    impl InstanceGuard {
        pub fn acquire() -> Option<Self> {
            let mutex_name: Vec<u16> = "Local\\StF-ScanToFolder\0".encode_utf16().collect();
            let event_name: Vec<u16> = "Local\\StF-ShowWindow\0".encode_utf16().collect();
            let dir = crate::paths::data_dir();
            let _ = std::fs::create_dir_all(&dir);
            let lock_path = dir.join("instance.lock");
            let lock = {
                use std::os::windows::fs::OpenOptionsExt;
                std::fs::OpenOptions::new()
                    .write(true)
                    .create(true)
                    .share_mode(0)
                    .open(&lock_path)
            };
            let lock = match lock {
                Ok(file) => file,
                Err(_) => {
                    let event_name: Vec<u16> = "Local\\StF-ShowWindow\0".encode_utf16().collect();
                    unsafe {
                        let event = OpenEventW(EVENT_MODIFY_STATE, 0, event_name.as_ptr());
                        if !event.is_null() {
                            let _ = SetEvent(event);
                            CloseHandle(event);
                        }
                    }
                    let _ = std::fs::write(dir.join("instance.txt"), "second");
                    return None;
                }
            };
            unsafe {
                let existing = OpenMutexW(SYNCHRONIZATION_SYNCHRONIZE, 0, mutex_name.as_ptr());
                let opened = !existing.is_null();
                if opened {
                    CloseHandle(existing);
                }
                let mutex = CreateMutexW(std::ptr::null(), 1, mutex_name.as_ptr());
                if mutex.is_null() {
                    return None;
                }
                let already = opened
                    || windows_sys::Win32::Foundation::GetLastError()
                        == windows_sys::Win32::Foundation::ERROR_ALREADY_EXISTS;
                if let Ok(dir) = std::env::var("STF_DATA_DIR") {
                    let _ = std::fs::write(
                        std::path::Path::new(&dir).join("instance.txt"),
                        if already { "second" } else { "first" },
                    );
                }
                if already {
                    let event = OpenEventW(EVENT_MODIFY_STATE, 0, event_name.as_ptr());
                    if !event.is_null() {
                        let _ = SetEvent(event);
                        CloseHandle(event);
                    }
                    CloseHandle(mutex);
                    return None;
                }
                let event = CreateEventW(std::ptr::null(), 0, 0, event_name.as_ptr());
                Some(Self {
                    mutex,
                    event,
                    _lock: lock,
                })
            }
        }

        pub fn take_show_request(&self) -> bool {
            if self.event.is_null() {
                return false;
            }
            unsafe { WaitForSingleObject(self.event, 0) == WAIT_OBJECT_0 }
        }

        pub fn show_event(&self) -> HANDLE {
            self.event
        }
    }

    impl Drop for InstanceGuard {
        fn drop(&mut self) {
            unsafe {
                if !self.event.is_null() {
                    CloseHandle(self.event);
                }
                if !self.mutex.is_null() {
                    CloseHandle(self.mutex);
                }
            }
        }
    }
}

#[cfg(windows)]
pub use win::InstanceGuard;

#[cfg(not(windows))]
pub struct InstanceGuard;

#[cfg(not(windows))]
impl InstanceGuard {
    pub fn acquire() -> Option<Self> {
        Some(Self)
    }
    pub fn take_show_request(&self) -> bool {
        false
    }
    pub fn show_event(&self) -> isize {
        0
    }
}
