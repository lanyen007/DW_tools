use std::path::PathBuf;

pub fn notify_log_path() -> PathBuf {
    if let Ok(path) = std::env::var("STF_NOTIFY_LOG") {
        return PathBuf::from(path);
    }
    crate::paths::data_dir().join("notify.log")
}

pub fn send(title: &str, body: &str) {
    let line = format!(
        "{} | {} | {}\n",
        chrono::Local::now().format("%Y-%m-%d %H:%M:%S"),
        title,
        body
    );
    let path = notify_log_path();
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
        .and_then(|mut f| {
            use std::io::Write;
            f.write_all(line.as_bytes())
        });
    #[cfg(windows)]
    show_windows(title, body);
}

#[cfg(windows)]
fn show_windows(title: &str, body: &str) {
    // Toast needs a registered AppUserModelID. A short PowerShell toast stays local and
    // does not contact the internet. Failure is ignored; the log still records the event.
    let script = format!(
        "[Windows.UI.Notifications.ToastNotificationManager, Windows.UI.Notifications, ContentType = WindowsRuntime] > $null; \
         $xml = [Windows.UI.Notifications.ToastNotificationManager]::GetTemplateContent([Windows.UI.Notifications.ToastTemplateType]::ToastText02); \
         $text = $xml.GetElementsByTagName('text'); \
         $text.Item(0).AppendChild($xml.CreateTextNode('{}')) > $null; \
         $text.Item(1).AppendChild($xml.CreateTextNode('{}')) > $null; \
         $toast = [Windows.UI.Notifications.ToastNotification]::new($xml); \
         [Windows.UI.Notifications.ToastNotificationManager]::CreateToastNotifier('StF.ScanToFolder').Show($toast);",
        title.replace('\'', ""),
        body.replace('\'', "")
    );
    let _ = crate::hidden::hidden_command("powershell")
        .args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", &script])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn();
}
