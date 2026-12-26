#![cfg_attr(windows, windows_subsystem = "windows")]

mod gui;

use stf::config::AppConfig;
use stf::samples;
use stf::services;
use stf::smb;
use std::env;
use std::path::PathBuf;
use std::thread;
use std::time::Duration;

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    if let Some(dir) = arg_value(&args, "--data-dir") {
        env::set_var("STF_DATA_DIR", dir);
    }
    std::panic::set_hook(Box::new(|info| {
        let dir = stf::paths::data_dir();
        let _ = std::fs::create_dir_all(&dir);
        let _ = std::fs::write(dir.join("crash.log"), format!("{info}"));
    }));
    if args.iter().any(|a| a == "--help") {
        attach_console();
        println!("StF 掃描到資料夾");
        println!("  --headless          只啟動接收服務");
        println!("  --write-samples DIR 寫入範例掃描檔");
        println!("  --smb-setup         建立 SMB 共用");
        println!("  --smb-undo          復原 SMB 設定");
        println!("  --from-startup      開機時啟動並縮到系統匣");
        return;
    }
    if args.iter().any(|a| a == "--write-samples") {
        attach_console();
        let dir = arg_value(&args, "--write-samples").unwrap_or_else(|| "samples".into());
        if let Err(e) = samples::write_samples(PathBuf::from(dir).as_path()) {
            eprintln!("{}", e.message);
            std::process::exit(1);
        }
        println!("SAMPLES_OK");
        return;
    }
    if args.iter().any(|a| a == "--elevated-smb-existing" || a == "--smb-existing") {
        attach_console();
        let elevated = args.iter().any(|a| a == "--elevated-smb-existing");
        match cli_smb_existing() {
            Ok(()) => {
                if elevated {
                    finish_elevated(
                        "--elevated-smb-existing",
                        Ok("已用既有帳戶建立 SMB 共用，沒有更改這個帳戶的密碼。".into()),
                    );
                }
                println!("SMB_EXISTING_OK");
            }
            Err(e) => {
                if elevated {
                    finish_elevated("--elevated-smb-existing", Err(e));
                }
                eprintln!("{}", e.message);
                std::process::exit(1);
            }
        }
        return;
    }
    if args.iter().any(|a| a == "--elevated-smb-setup" || a == "--smb-setup") {
        attach_console();
        let elevated = args.iter().any(|a| a == "--elevated-smb-setup");
        match cli_smb_setup() {
            Ok(()) => {
                if elevated {
                    finish_elevated("--elevated-smb-setup", Ok("SMB 共用已建立。".into()));
                }
                println!("SMB_SETUP_OK");
            }
            Err(e) => {
                if elevated {
                    finish_elevated("--elevated-smb-setup", Err(e));
                }
                eprintln!("{}", e.message);
                std::process::exit(1);
            }
        }
        return;
    }
    if args.iter().any(|a| a == "--probe-password") {
        attach_console();
        let user = arg_value(&args, "--probe-password").unwrap_or_default();
        let pass = arg_value(&args, "--password").unwrap_or_default();
        let code = smb::probe_password(&user, &pass);
        println!("PROBE_STATUS {code}");
        if code != 0 {
            std::process::exit(2);
        }
        return;
    }
    if args.iter().any(|a| a == "--print-defaults") {
        attach_console();
        let cfg = AppConfig::default();
        println!("share={}", cfg.smb_share);
        println!("user={}", cfg.smb_user);
        println!("sftp_user={}", cfg.sftp_user);
        println!("ftp_user={}", cfg.ftp_user);
        println!("ftp_enabled={}", cfg.ftp_enabled);
        return;
    }
    if args.iter().any(|a| a == "--list-shares") {
        attach_console();
        for share in stf::shares::list_user_shares() {
            println!(
                "{}|{}|{}",
                share.name,
                share.path,
                share.writers.join(",")
            );
        }
        match stf::shares::choose_share(&stf::shares::list_user_shares()) {
            stf::shares::ShareChoice::Named(share) => println!("CHOICE scan {}", share.name),
            stf::shares::ShareChoice::Only(share) => println!("CHOICE only {}", share.name),
            stf::shares::ShareChoice::Several(all) => {
                println!("CHOICE several {}", all.len())
            }
            stf::shares::ShareChoice::None => println!("CHOICE none"),
        }
        return;
    }
    if args.iter().any(|a| a == "--adopt-smb") {
        attach_console();
        if let Err(e) = cli_adopt() {
            eprintln!("{}", e.message);
            std::process::exit(1);
        }
        println!("SMB_ADOPT_OK");
        return;
    }
    if args.iter().any(|a| a == "--elevated-smb-retarget" || a == "--smb-retarget") {
        attach_console();
        let elevated = args.iter().any(|a| a == "--elevated-smb-retarget");
        match cli_smb_retarget() {
            Ok(message) => {
                if elevated {
                    finish_elevated("--elevated-smb-retarget", Ok(message));
                }
            }
            Err(e) => {
                if elevated {
                    finish_elevated("--elevated-smb-retarget", Err(e));
                }
                eprintln!("{}", e.message);
                std::process::exit(1);
            }
        }
        return;
    }
    if args.iter().any(|a| a == "--list-adapters") {
        attach_console();
        for adapter in stf::netcfg::list_adapters() {
            println!(
                "{}|{}|{}|{}|{}|{}",
                adapter.name,
                if adapter.dhcp { "dhcp" } else { "static" },
                adapter.ipv4,
                adapter.mask,
                adapter.gateway,
                adapter.dns.join(",")
            );
        }
        println!("ADAPTERS_OK");
        return;
    }
    if args.iter().any(|a| a == "--smb1-status") {
        attach_console();
        match stf::smb1::query_status() {
            Ok(state) => {
                println!("SMB1_STATE {}", state.label());
                println!("SMB1_OK");
            }
            Err(e) => {
                eprintln!("{}", e.message);
                std::process::exit(1);
            }
        }
        return;
    }
    if args.iter().any(|a| a == "--elevated-smb1-on" || a == "--elevated-smb1-off") {
        attach_console();
        let enable = args.iter().any(|a| a == "--elevated-smb1-on");
        let action = if enable {
            "--elevated-smb1-on"
        } else {
            "--elevated-smb1-off"
        };
        match stf::smb1::set_enabled(enable) {
            Ok(state) => {
                let message = format!(
                    "SMB1 設定已送出。目前狀態：{}。通常需要重新開機後才會生效。",
                    state.label()
                );
                finish_elevated(action, Ok(message));
            }
            Err(e) => finish_elevated(action, Err(e)),
        }
    }
    if args.iter().any(|a| a == "--elevated-net-apply") {
        attach_console();
        let path = stf::paths::data_dir().join("net-apply.json");
        let text = std::fs::read_to_string(&path).unwrap_or_default();
        let _ = std::fs::remove_file(&path);
        let outcome = serde_json::from_str::<stf::netcfg::StaticRequest>(&text)
            .map_err(|_| stf::StfError::new("固定 IP 的確認資料不完整。"))
            .and_then(|req| stf::netcfg::apply_static(&req, true));
        finish_elevated("--elevated-net-apply", outcome);
    }
    if args.iter().any(|a| a == "--elevated-net-restore") {
        attach_console();
        finish_elevated("--elevated-net-restore", stf::netcfg::restore_previous());
    }
    if args.iter().any(|a| a == "--elevated-smb-undo" || a == "--smb-undo") {
        attach_console();
        let elevated = args.iter().any(|a| a == "--elevated-smb-undo");
        let outcome = smb::undo_share().map(|()| {
            let _ = stf::shortcut::undo_shortcut();
            "已復原 StF 建立的 SMB 共用、帳戶與防火牆規則。".to_string()
        });
        match outcome {
            Ok(message) => {
                if elevated {
                    finish_elevated("--elevated-smb-undo", Ok(message));
                }
                println!("SMB_UNDO_OK");
            }
            Err(e) => {
                if elevated {
                    finish_elevated("--elevated-smb-undo", Err(e));
                }
                eprintln!("{}", e.message);
                std::process::exit(1);
            }
        }
        return;
    }
    if args.iter().any(|a| a == "--autostart-on" || a == "--autostart-off" || a == "--autostart-sync" || a == "--autostart-status") {
        attach_console();
        if let Err(e) = cli_autostart(&args) {
            eprintln!("{}", e.message);
            std::process::exit(1);
        }
        return;
    }
    if args.iter().any(|a| a == "--write-test-config") {
        attach_console();
        if let Err(e) = cli_write_test_config() {
            eprintln!("{}", e.message);
            std::process::exit(1);
        }
        println!("CONFIG_OK");
        return;
    }
    if args.iter().any(|a| a == "--health-watch") {
        attach_console();
        if let Err(e) = stf::health::run_health_watch() {
            eprintln!("{}", e.message);
            std::process::exit(1);
        }
        return;
    }
    if args.iter().any(|a| a == "--headless") {
        attach_console();
        match services::start_headless_from_env() {
            Ok(_hub) => {
                println!("HEADLESS_READY");
                let stop = env::var("STF_STOP_FILE").unwrap_or_else(|_| {
                    env::temp_dir()
                        .join("stf-headless.stop")
                        .to_string_lossy()
                        .into_owned()
                });
                loop {
                    if PathBuf::from(&stop).exists() {
                        break;
                    }
                    thread::sleep(Duration::from_millis(200));
                }
            }
            Err(e) => {
                eprintln!("{}", e.message);
                std::process::exit(1);
            }
        }
        return;
    }

    let Some(instance) = stf::instance::InstanceGuard::acquire() else {
        eprintln!("SECOND_INSTANCE");
        return;
    };

    let mut cfg = AppConfig::load().unwrap_or_default();
    if let Ok(folder) = env::var("STF_SCAN_FOLDER") {
        cfg.scan_folder = folder.into();
    }
    let _ = std::fs::create_dir_all(&cfg.scan_folder);
    let _ = stf::autostart::sync_with_setting(cfg.start_with_windows);
    if env::var("STF_DEMO").ok().as_deref() == Some("1") {
        let _ = samples::write_samples(&cfg.scan_folder);
    }
    if env::var("STF_CI_SCREENSHOTS").is_ok() {
        thread::spawn(|| {
            thread::sleep(Duration::from_secs(100));
            eprintln!("截圖模式超過時間，StF 結束。");
            std::process::exit(3);
        });
    }
    let start_hidden = args.iter().any(|a| a == "--from-startup")
        && env::var("STF_CI_SCREENSHOTS").is_err();
    if let Err(e) = gui::run_gui(cfg, start_hidden, &instance) {
        let message = format!(
            "無法開啟 StF 視窗。這台電腦沒有可用的顯示方式，已試過硬體繪圖、軟體繪圖和舊式 OpenGL。\n\n{e}"
        );
        show_error(&message);
        drop(instance);
        attach_console();
        eprintln!("{message}");
        std::process::exit(1);
    }
}

fn finish_elevated(action: &str, outcome: stf::Result<String>) -> ! {
    let code = stf::elevate::write_result(action, &outcome);
    match &outcome {
        Ok(message) => println!("{message}"),
        Err(e) => eprintln!("{}", e.message),
    }
    std::process::exit(if outcome.is_ok() { code } else { 1 });
}

fn cli_smb_existing() -> stf::Result<()> {
    let mut cfg = AppConfig::load().unwrap_or_default();
    if let Ok(folder) = env::var("STF_SCAN_FOLDER") {
        cfg.scan_folder = folder.into();
    }
    if let Ok(share) = env::var("STF_SMB_SHARE") {
        cfg.smb_share = share;
    }
    if let Ok(user) = env::var("STF_SMB_USER") {
        cfg.smb_user = user;
    }
    let password = if let Ok(password) = env::var("STF_SMB_PASSWORD") {
        password
    } else {
        match cfg.smb_password() {
            Ok(password) if !password.is_empty() => password,
            Ok(_) => {
                return Err(stf::StfError::new(
                    "請輸入這個帳戶原本的密碼。Windows 無法讀出既有密碼。",
                ))
            }
            Err(_) => {
                return Err(stf::StfError::new(
                    stf::elevate::password_unreadable_message(),
                ))
            }
        }
    };
    smb::setup_share_existing_user(&cfg.scan_folder, &cfg.smb_share, &cfg.smb_user, &password)?;
    cfg.set_smb_password(&password)?;
    cfg.smb_ready = true;
    cfg.remember_setup_address();
    cfg.save()?;
    Ok(())
}

fn cli_smb_setup() -> stf::Result<()> {
    let config_exists = stf::paths::config_path().exists();
    let ci_override = env::var("STF_SMB_PASSWORD").is_ok()
        || env::var("STF_SMB_SHARE").is_ok()
        || env::var("STF_SCAN_FOLDER").is_ok();
    if !config_exists && !ci_override {
        return Err(stf::StfError::new(stf::elevate::config_missing_message()));
    }
    let mut cfg = if config_exists {
        AppConfig::load()?
    } else {
        AppConfig::default()
    };
    if let Ok(folder) = env::var("STF_SCAN_FOLDER") {
        cfg.scan_folder = folder.into();
    }
    if let Ok(share) = env::var("STF_SMB_SHARE") {
        cfg.smb_share = share;
    }
    if let Ok(user) = env::var("STF_SMB_USER") {
        cfg.smb_user = user;
    }
    let password = if let Ok(p) = env::var("STF_SMB_PASSWORD") {
        p
    } else {
        match cfg.smb_password() {
            Ok(password) if !password.is_empty() => password,
            Ok(_) => {
                return Err(stf::StfError::new(
                    "還沒有儲存 SMB 密碼。請回到 StF 畫面輸入密碼後再建立共用。",
                ))
            }
            Err(_) => {
                return Err(stf::StfError::new(
                    stf::elevate::password_unreadable_message(),
                ))
            }
        }
    };
    stf::credentials::validate_username(stf::credentials::AccountKind::Smb, &cfg.smb_user)?;
    stf::credentials::validate_password(stf::credentials::AccountKind::Smb, &password)?;
    cfg.set_smb_password(&password)?;
    smb::setup_share(&cfg.scan_folder, &cfg.smb_share, &cfg.smb_user, &password)?;
    cfg.smb_ready = true;
    cfg.remember_setup_address();
    cfg.save()?;
    Ok(())
}

fn cli_smb_retarget() -> stf::Result<String> {
    let mut cfg = AppConfig::load().unwrap_or_default();
    let folder = if let Ok(folder) = env::var("STF_SCAN_FOLDER") {
        PathBuf::from(folder)
    } else {
        let request = stf::paths::data_dir().join("retarget.txt");
        let text = std::fs::read_to_string(&request).unwrap_or_default();
        let _ = std::fs::remove_file(&request);
        if text.trim().is_empty() {
            cfg.scan_folder.clone()
        } else {
            PathBuf::from(text.trim())
        }
    };
    let old = smb::retarget_share(&folder)?;
    cfg.scan_folder = folder.clone();
    cfg.save()?;
    println!("SMB_RETARGET_OK");
    println!("OLD_FOLDER {old}");
    Ok(format!(
        "共用已改到 {}。舊掃描檔仍在 {old}，沒有刪除或搬移。",
        folder.display()
    ))
}

fn cli_adopt() -> stf::Result<()> {
    let mut cfg = AppConfig::load().unwrap_or_default();
    if let Ok(share) = env::var("STF_SMB_SHARE") {
        cfg.smb_share = share;
    }
    if let Ok(user) = env::var("STF_SMB_USER") {
        cfg.smb_user = user;
    }
    let password = env::var("STF_SMB_PASSWORD").unwrap_or_default();
    let adopted = stf::shares::adopt_share(&cfg.smb_share, &cfg.smb_user, &password)?;
    cfg.scan_folder = adopted.path.into();
    cfg.smb_share = adopted.name;
    cfg.set_smb_password(&password)?;
    cfg.smb_ready = true;
    cfg.remember_setup_address();
    cfg.save()?;
    Ok(())
}

fn cli_autostart(args: &[String]) -> stf::Result<()> {
    if args.iter().any(|a| a == "--autostart-status") {
        match stf::autostart::current_entry() {
            Some(entry) => println!("{entry}"),
            None => println!("AUTOSTART_OFF"),
        }
        return Ok(());
    }
    let mut cfg = AppConfig::load().unwrap_or_default();
    if args.iter().any(|a| a == "--autostart-on") {
        cfg.start_with_windows = true;
    } else if args.iter().any(|a| a == "--autostart-off") {
        cfg.start_with_windows = false;
    }
    stf::autostart::sync_with_setting(cfg.start_with_windows)?;
    cfg.save()?;
    match stf::autostart::current_entry() {
        Some(entry) => println!("{entry}"),
        None => println!("AUTOSTART_OFF"),
    }
    Ok(())
}

fn cli_write_test_config() -> stf::Result<()> {
    let mut cfg = AppConfig::load().unwrap_or_default();
    if let Ok(folder) = env::var("STF_SCAN_FOLDER") {
        cfg.scan_folder = folder.into();
    }
    if let Ok(port) = env::var("STF_SFTP_PORT") {
        cfg.sftp_port = port.parse().unwrap_or(cfg.sftp_port);
    }
    if let Ok(port) = env::var("STF_FTP_PORT") {
        cfg.ftp_port = port.parse().unwrap_or(cfg.ftp_port);
    }
    if let Ok(user) = env::var("STF_USER") {
        cfg.sftp_user = user.clone();
        cfg.ftp_user = user;
    }
    if let Ok(pass) = env::var("STF_PASSWORD") {
        cfg.set_sftp_password(&pass)?;
        cfg.set_ftp_password(&pass)?;
    }
    cfg.sftp_enabled = env::var("STF_ENABLE_SFTP").ok().as_deref() == Some("1");
    cfg.ftp_enabled = env::var("STF_ENABLE_FTP").ok().as_deref() == Some("1");
    if let Ok(ip) = env::var("STF_SETUP_IP") {
        cfg.setup_ip = ip;
    }
    if env::var("STF_INTERVAL_CHECK").ok().as_deref() == Some("1") {
        cfg.interval_check_enabled = true;
    }
    if let Ok(name) = env::var("STF_COPIER_NAME") {
        let ip = env::var("STF_COPIER_IP").unwrap_or_else(|_| "127.0.0.1".into());
        cfg.copiers = vec![stf::config::CopierEntry {
            id: "ci-copier".into(),
            name,
            brand: "Sharp".into(),
            ip,
        }];
    }
    cfg.save()?;
    Ok(())
}

fn arg_value(args: &[String], key: &str) -> Option<String> {
    args.windows(2).find(|w| w[0] == key).map(|w| w[1].clone())
}

fn show_error(message: &str) {
    #[cfg(windows)]
    unsafe {
        let text: Vec<u16> = message.encode_utf16().chain(std::iter::once(0)).collect();
        let title: Vec<u16> = "StF 掃描到資料夾\0".encode_utf16().collect();
        windows_sys::Win32::UI::WindowsAndMessaging::MessageBoxW(
            std::ptr::null_mut(),
            text.as_ptr(),
            title.as_ptr(),
            windows_sys::Win32::UI::WindowsAndMessaging::MB_OK
                | windows_sys::Win32::UI::WindowsAndMessaging::MB_ICONERROR,
        );
    }
    #[cfg(not(windows))]
    {
        let _ = message;
    }
}

fn attach_console() {
    #[cfg(windows)]
    unsafe {
        let _ = windows_sys::Win32::System::Console::AttachConsole(
            windows_sys::Win32::System::Console::ATTACH_PARENT_PROCESS,
        );
    }
}
