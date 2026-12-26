use crate::error::{Result, StfError};
use crate::smb;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExistingShare {
    pub name: String,
    pub path: String,
    pub writers: Vec<String>,
}

#[derive(Debug, Clone)]
pub enum ShareChoice {
    Named(ExistingShare),
    Only(ExistingShare),
    Several(Vec<ExistingShare>),
    None,
}

pub fn list_user_shares() -> Vec<ExistingShare> {
    #[cfg(windows)]
    {
        win::list_user_shares()
    }
    #[cfg(not(windows))]
    {
        Vec::new()
    }
}

pub fn choose_share(shares: &[ExistingShare]) -> ShareChoice {
    if let Some(scan) = shares
        .iter()
        .find(|share| share.name.eq_ignore_ascii_case("SCAN"))
    {
        return ShareChoice::Named(scan.clone());
    }
    match shares {
        [] => ShareChoice::None,
        [only] => ShareChoice::Only(only.clone()),
        many => ShareChoice::Several(many.to_vec()),
    }
}

pub fn usable_account(name: &str) -> bool {
    let lower = name.trim().to_ascii_lowercase();
    if lower.is_empty() {
        return false;
    }
    let account = lower.rsplit('\\').next().unwrap_or(&lower);
    !matches!(
        account,
        "everyone" | "guest" | "anonymous" | "anonymous logon" | "every one"
    ) && account != "guests"
}

pub fn verify_password_once(user: &str, password: &str) -> Result<()> {
    if password.is_empty() {
        return Err(StfError::new("請輸入這個帳戶原本的密碼。Windows 無法讀出既有密碼。"));
    }
    #[cfg(windows)]
    {
        win::logon_once(user, password)
    }
    #[cfg(not(windows))]
    {
        let _ = user;
        Err(StfError::new("只能在 Windows 上驗證帳戶密碼。"))
    }
}

pub fn folder_writable(path: &str, user: &str) -> bool {
    #[cfg(windows)]
    {
        win::folder_writable(path, user)
    }
    #[cfg(not(windows))]
    {
        let _ = (path, user);
        false
    }
}

pub fn adopt_share(share: &str, user: &str, password: &str) -> Result<ExistingShare> {
    let shares = list_user_shares();
    let Some(found) = shares
        .into_iter()
        .find(|item| item.name.eq_ignore_ascii_case(share))
    else {
        return Err(StfError::new("找不到這個共用。"));
    };
    if !usable_account(user) {
        return Err(StfError::new("Everyone 或 Guest 不能當作掃描帳戶。"));
    }
    if !found
        .writers
        .iter()
        .any(|name| name.eq_ignore_ascii_case(user) || name.rsplit('\\').next() == Some(user))
    {
        return Err(StfError::new(format!(
            "帳戶「{user}」沒有這個共用的寫入權限。StF 不會更改原有權限，請改選有寫入權限的帳戶。"
        )));
    }
    if !folder_writable(&found.path, user) {
        return Err(StfError::new(format!(
            "帳戶「{user}」不能寫入資料夾 {}。StF 不會更改原有的資料夾權限。",
            found.path
        )));
    }
    verify_password_once(user, password)?;
    let state = smb::SmbState {
        folder: found.path.clone(),
        share: found.name.clone(),
        user: user.to_string(),
        created_user: false,
        created_share: false,
        created_firewall: false,
        granted_acl: false,
        reused: true,
    };
    smb::save_reused_state(&state)?;
    Ok(found)
}

#[cfg(windows)]
mod win {
    use super::{usable_account, ExistingShare};
    use crate::error::{Result, StfError};
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
    use windows_sys::Win32::NetworkManagement::NetManagement::NetApiBufferFree;
    use windows_sys::Win32::Security::Authorization::{GetNamedSecurityInfoW, SE_FILE_OBJECT};
    use windows_sys::Win32::Security::{
        GetAce, GetAclInformation, GetSecurityDescriptorDacl, LogonUserW, LookupAccountSidW,
        ACE_HEADER, ACL, ACL_SIZE_INFORMATION, AclSizeInformation, DACL_SECURITY_INFORMATION,
        LOGON32_LOGON_NETWORK, LOGON32_PROVIDER_DEFAULT, PSECURITY_DESCRIPTOR,
    };
    use windows_sys::Win32::Storage::FileSystem::{
        NetShareEnum, NetShareGetInfo, FILE_WRITE_DATA, SHARE_INFO_2, SHARE_INFO_502, STYPE_DISKTREE,
        STYPE_SPECIAL,
    };
    use windows_sys::Win32::System::SystemServices::ACCESS_ALLOWED_ACE_TYPE;

    pub fn list_user_shares() -> Vec<ExistingShare> {
        let mut buf: *mut u8 = std::ptr::null_mut();
        let mut read = 0u32;
        let mut total = 0u32;
        let mut resume = 0u32;
        let status = unsafe {
            NetShareEnum(
                std::ptr::null(),
                2,
                &mut buf,
                0xFFFF_FFFF,
                &mut read,
                &mut total,
                &mut resume,
            )
        };
        if status != 0 || buf.is_null() {
            if !buf.is_null() {
                unsafe {
                    NetApiBufferFree(buf as _);
                }
            }
            return Vec::new();
        }
        let mut out = Vec::new();
        let rows = unsafe { std::slice::from_raw_parts(buf as *const SHARE_INFO_2, read as usize) };
        for row in rows {
            let name = pwstr(row.shi2_netname);
            let path = pwstr(row.shi2_path);
            let kind = row.shi2_type & 0x0FFF_FFFF;
            let special = row.shi2_type & STYPE_SPECIAL != 0;
            if special || kind != STYPE_DISKTREE || hidden_or_system(&name) || path.is_empty() {
                continue;
            }
            let writers = share_writers(&name);
            out.push(ExistingShare {
                name,
                path,
                writers,
            });
        }
        unsafe {
            NetApiBufferFree(buf as _);
        }
        out
    }

    fn hidden_or_system(name: &str) -> bool {
        let upper = name.to_ascii_uppercase();
        upper.ends_with('$')
            || matches!(
                upper.as_str(),
                "PRINT$" | "IPC$" | "ADMIN$" | "C$" | "D$" | "E$"
            )
    }

    fn share_writers(name: &str) -> Vec<String> {
        let wide = wide(name);
        let mut buf: *mut u8 = std::ptr::null_mut();
        let status = unsafe { NetShareGetInfo(std::ptr::null(), wide.as_ptr(), 502, &mut buf) };
        if status != 0 || buf.is_null() {
            return Vec::new();
        }
        let info = unsafe { &*(buf as *const SHARE_INFO_502) };
        let mut writers = acl_writers(info.shi502_security_descriptor);
        unsafe {
            NetApiBufferFree(buf as _);
        }
        writers.retain(|name| usable_account(name));
        writers.sort();
        writers.dedup();
        writers
    }

    pub fn folder_writable(path: &str, user: &str) -> bool {
        let wide_path = wide(path);
        let mut sd: PSECURITY_DESCRIPTOR = std::ptr::null_mut();
        let mut dacl: *mut ACL = std::ptr::null_mut();
        let rc = unsafe {
            GetNamedSecurityInfoW(
                wide_path.as_ptr(),
                SE_FILE_OBJECT,
                DACL_SECURITY_INFORMATION,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                &mut dacl,
                std::ptr::null_mut(),
                &mut sd,
            )
        };
        if rc != 0 || sd.is_null() {
            return false;
        }
        let writers = acl_writers(sd);
        unsafe {
            let _ = windows_sys::Win32::Foundation::LocalFree(sd as _);
        }
        writers.iter().any(|name| {
            usable_account(name)
                && (name.eq_ignore_ascii_case(user) || name.rsplit('\\').next() == Some(user))
        })
    }

    fn acl_writers(sd: PSECURITY_DESCRIPTOR) -> Vec<String> {
        if sd.is_null() {
            return Vec::new();
        }
        let mut present = 0;
        let mut defaulted = 0;
        let mut dacl: *mut ACL = std::ptr::null_mut();
        let ok = unsafe { GetSecurityDescriptorDacl(sd, &mut present, &mut dacl, &mut defaulted) };
        if ok == 0 || present == 0 || dacl.is_null() {
            return Vec::new();
        }
        let mut info = ACL_SIZE_INFORMATION {
            AceCount: 0,
            AclBytesInUse: 0,
            AclBytesFree: 0,
        };
        let ok = unsafe {
            GetAclInformation(
                dacl,
                &mut info as *mut ACL_SIZE_INFORMATION as *mut _,
                std::mem::size_of::<ACL_SIZE_INFORMATION>() as u32,
                AclSizeInformation,
            )
        };
        if ok == 0 {
            return Vec::new();
        }
        let mut writers = Vec::new();
        for index in 0..info.AceCount {
            let mut ace: *mut core::ffi::c_void = std::ptr::null_mut();
            if unsafe { GetAce(dacl, index, &mut ace) } == 0 || ace.is_null() {
                continue;
            }
            let header = unsafe { &*(ace as *const ACE_HEADER) };
            if header.AceType != ACCESS_ALLOWED_ACE_TYPE as u8 {
                continue;
            }
            let mask = unsafe { *((ace as *const u8).add(4) as *const u32) };
            if !can_write(mask) {
                continue;
            }
            let sid = unsafe { (ace as *const u8).add(8) as *mut core::ffi::c_void };
            if let Some(name) = sid_name(sid) {
                writers.push(name);
            }
        }
        writers
    }

    fn can_write(mask: u32) -> bool {
        const GENERIC_WRITE: u32 = 0x4000_0000;
        const GENERIC_ALL: u32 = 0x1000_0000;
        const FILE_ALL_ACCESS: u32 = 0x001F_01FF;
        mask & (FILE_WRITE_DATA | GENERIC_WRITE | GENERIC_ALL | FILE_ALL_ACCESS) != 0
            || mask & 0x0002 != 0
    }

    fn sid_name(sid: *mut core::ffi::c_void) -> Option<String> {
        let mut name = [0u16; 256];
        let mut domain = [0u16; 256];
        let mut name_len = name.len() as u32;
        let mut domain_len = domain.len() as u32;
        let mut kind = 0i32;
        let ok = unsafe {
            LookupAccountSidW(
                std::ptr::null(),
                sid,
                name.as_mut_ptr(),
                &mut name_len,
                domain.as_mut_ptr(),
                &mut domain_len,
                &mut kind,
            )
        };
        if ok == 0 {
            return None;
        }
        let account = String::from_utf16_lossy(&name[..name_len as usize]);
        let domain = String::from_utf16_lossy(&domain[..domain_len as usize]);
        if domain.is_empty() {
            Some(account)
        } else {
            Some(format!("{domain}\\{account}"))
        }
    }

    pub fn logon_once(user: &str, password: &str) -> Result<()> {
        let user_w = wide(user);
        let domain = wide(".");
        let pass_w = wide(password);
        let mut token: HANDLE = std::ptr::null_mut();
        let ok = unsafe {
            LogonUserW(
                user_w.as_ptr(),
                domain.as_ptr(),
                pass_w.as_ptr(),
                LOGON32_LOGON_NETWORK,
                LOGON32_PROVIDER_DEFAULT,
                &mut token,
            )
        };
        if !token.is_null() {
            unsafe {
                CloseHandle(token);
            }
        }
        if ok == 0 {
            Err(StfError::new(
                "密碼不正確，或這個帳戶目前不能登入。請確認後再試一次，不要連續猜密碼，以免帳戶被鎖住。",
            ))
        } else {
            Ok(())
        }
    }

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn pwstr(ptr: *const u16) -> String {
        if ptr.is_null() {
            return String::new();
        }
        let mut len = 0usize;
        unsafe {
            while *ptr.add(len) != 0 {
                len += 1;
            }
            String::from_utf16_lossy(std::slice::from_raw_parts(ptr, len))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn share(name: &str) -> ExistingShare {
        ExistingShare {
            name: name.into(),
            path: "C:\\data".into(),
            writers: vec!["PC\\scanner".into()],
        }
    }

    #[test]
    fn scan_wins_over_other_shares() {
        let choice = choose_share(&[share("Docs"), share("scan")]);
        match choice {
            ShareChoice::Named(found) => assert_eq!(found.name, "scan"),
            _ => panic!("expected SCAN"),
        }
    }

    #[test]
    fn one_other_share_is_selected() {
        match choose_share(&[share("Office")]) {
            ShareChoice::Only(found) => assert_eq!(found.name, "Office"),
            _ => panic!("expected the only share"),
        }
    }

    #[test]
    fn several_shares_are_not_guessed() {
        match choose_share(&[share("A"), share("B")]) {
            ShareChoice::Several(all) => assert_eq!(all.len(), 2),
            _ => panic!("expected a choice"),
        }
    }

    #[test]
    fn everyone_and_guest_are_not_usable() {
        assert!(!usable_account("Everyone"));
        assert!(!usable_account("BUILTIN\\Guests"));
        assert!(!usable_account("Guest"));
        assert!(usable_account("PC\\scanner"));
    }
}
