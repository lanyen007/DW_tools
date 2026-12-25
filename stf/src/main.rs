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
    std::panic::set_hook(Box::new(|info| {
        let dir = stf::paths::data_dir();
        let _ = std::fs::create_dir_all(&dir);
        let _ = std::fs::write(dir.join("crash.log"), format!("{info}"));
    }));
    let args: Vec<String> = env::args().skip(1).collect();
    if args.iter().any(|a| a == "--help") {
        attach_console();
        println!("StF 掃描到資料夾");
        println!("  --headless          只啟動接收服務");
        println!("  --write-samples DIR 寫入範例掃描檔");
        println!("  --smb-setup         建立 SMB 共用");
        println!("  --smb-undo          復原 SMB 設定");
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
    if args.iter().any(|a| a == "--elevated-smb-setup" || a == "--smb-setup") {
        attach_console();
        if let Err(e) = cli_smb_setup() {
            eprintln!("{}", e.message);
            std::process::exit(1);
        }
        println!("SMB_SETUP_OK");
        return;
    }
    if args.iter().any(|a| a == "--elevated-smb-undo" || a == "--smb-undo") {
        attach_console();
        if let Err(e) = smb::undo_share() {
            eprintln!("{}", e.message);
            std::process::exit(1);
        }
        println!("SMB_UNDO_OK");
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

    let mut cfg = AppConfig::load().unwrap_or_default();
    if let Ok(folder) = env::var("STF_SCAN_FOLDER") {
        cfg.scan_folder = folder.into();
    }
    let _ = std::fs::create_dir_all(&cfg.scan_folder);
    if env::var("STF_DEMO").ok().as_deref() == Some("1") {
        let _ = samples::write_samples(&cfg.scan_folder);
    }
    if let Err(e) = gui::run_gui(cfg) {
        attach_console();
        eprintln!("無法開啟視窗：{e}");
        std::process::exit(1);
    }
}

fn cli_smb_setup() -> stf::Result<()> {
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
    let password = if let Ok(p) = env::var("STF_SMB_PASSWORD") {
        p
    } else {
        cfg.smb_password()?
    };
    stf::credentials::validate_username(stf::credentials::AccountKind::Smb, &cfg.smb_user)?;
    stf::credentials::validate_password(stf::credentials::AccountKind::Smb, &password)?;
    cfg.set_smb_password(&password)?;
    smb::setup_share(&cfg.scan_folder, &cfg.smb_share, &cfg.smb_user, &password)?;
    cfg.smb_ready = true;
    cfg.save()?;
    Ok(())
}

fn arg_value(args: &[String], key: &str) -> Option<String> {
    args.windows(2).find(|w| w[0] == key).map(|w| w[1].clone())
}

fn attach_console() {
    #[cfg(windows)]
    unsafe {
        let _ = windows_sys::Win32::System::Console::AttachConsole(
            windows_sys::Win32::System::Console::ATTACH_PARENT_PROCESS,
        );
    }
}
