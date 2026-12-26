use std::fmt;

#[derive(Debug, Clone)]
pub struct StfError {
    pub message: String,
}

impl StfError {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

impl fmt::Display for StfError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for StfError {}

impl From<std::io::Error> for StfError {
    fn from(value: std::io::Error) -> Self {
        Self::new(format!("檔案或網路發生錯誤：{value}"))
    }
}

impl From<serde_json::Error> for StfError {
    fn from(value: serde_json::Error) -> Self {
        Self::new(format!("設定檔格式不正確：{value}"))
    }
}

pub type Result<T> = std::result::Result<T, StfError>;
