use crate::error::{Result, StfError};

#[derive(Clone, Copy)]
pub enum AccountKind {
    Smb,
    Sftp,
    Ftp,
}

pub fn validate_username(kind: AccountKind, user: &str) -> Result<()> {
    let user = user.trim();
    if user.is_empty() {
        return Err(StfError::new("請輸入使用者名稱。"));
    }
    if user.chars().any(|c| c.is_control()) {
        return Err(StfError::new("使用者名稱不可包含看不見的控制字元。"));
    }
    match kind {
        AccountKind::Smb => validate_smb_username(user),
        AccountKind::Sftp | AccountKind::Ftp => validate_transfer_username(user),
    }
}

pub fn validate_password(kind: AccountKind, password: &str) -> Result<()> {
    if password.is_empty() {
        return Err(StfError::new("請設定密碼，不可空白。"));
    }
    if password.chars().any(|c| c.is_control()) {
        return Err(StfError::new("密碼不可包含看不見的控制字元。"));
    }
    let max = match kind {
        AccountKind::Smb => 127,
        AccountKind::Sftp | AccountKind::Ftp => 64,
    };
    if password.chars().count() > max {
        return Err(StfError::new(format!(
            "密碼最長 {max} 個字元，這個長度 Windows 或影印機無法接受。"
        )));
    }
    Ok(())
}

/// Windows complexity rejects a password that contains the account name,
/// or any part of it longer than two characters.
pub fn password_contains_account(user: &str, password: &str) -> bool {
    let password = password.to_lowercase();
    let user = user.to_lowercase();
    if user.chars().count() > 2 && password.contains(&user) {
        return true;
    }
    user.split(|c: char| !c.is_alphanumeric())
        .filter(|part| part.chars().count() > 2)
        .any(|part| password.contains(part))
}

pub fn reject_password_with_account(user: &str, password: &str) -> Result<()> {
    if password_contains_account(user, password) {
        return Err(StfError::new(
            "這組密碼包含帳戶名稱或其中一段。Windows 密碼原則不接受這種密碼。請換一組不含帳戶名稱的密碼。",
        ));
    }
    Ok(())
}

fn validate_smb_username(user: &str) -> Result<()> {
    if user.chars().count() > 20 {
        return Err(StfError::new("SMB 使用者名稱最長 20 個字元，這是 Windows 本機帳戶的限制。"));
    }
    if user.starts_with(' ') || user.ends_with(' ') || user.chars().all(|c| c == '.' || c == ' ') {
        return Err(StfError::new("SMB 使用者名稱不可只有句點或空白，也不可用空白開頭或結尾。"));
    }
    const BAD: &[char] = &['"', '/', '\\', '[', ']', ':', ';', '|', '=', ',', '+', '*', '?', '<', '>'];
    if user.chars().any(|c| BAD.contains(&c)) {
        return Err(StfError::new(
            "SMB 使用者名稱不可包含 \" / \\ [ ] : ; | = , + * ? < > 這些字元。",
        ));
    }
    let lower = user.to_ascii_lowercase();
    if matches!(
        lower.as_str(),
        "guest" | "anonymous" | "defaultaccount" | "wdagutilityaccount"
    ) {
        return Err(StfError::new("不可使用 Guest、匿名或其他系統內建帳戶。"));
    }
    Ok(())
}

fn validate_transfer_username(user: &str) -> Result<()> {
    if user.chars().count() > 32 {
        return Err(StfError::new("使用者名稱最長 32 個字元，較長的名稱影印機可能無法接受。"));
    }
    if user.chars().any(|c| c.is_whitespace() || c == ':' || c == '/' || c == '\\') {
        return Err(StfError::new("使用者名稱不可包含空白、冒號或斜線。"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_bad_smb_names_and_blank_passwords() {
        assert!(validate_username(AccountKind::Smb, "bad:name").is_err());
        assert!(validate_username(AccountKind::Smb, "Guest").is_err());
        assert!(validate_username(AccountKind::Smb, "掃描帳號").is_ok());
        assert!(validate_password(AccountKind::Smb, "").is_err());
        assert!(validate_password(AccountKind::Smb, "stfscan").is_ok());
        assert!(validate_password(AccountKind::Sftp, "stfscan").is_ok());
        assert!(validate_password(AccountKind::Ftp, "stfscan").is_ok());
        assert!(validate_password(AccountKind::Ftp, "LongEnough1").is_ok());
        assert!(validate_password(AccountKind::Smb, &"a".repeat(15)).is_ok());
    }
}
