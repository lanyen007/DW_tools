include!("src/icon.rs");

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=src/icon.rs");
    println!("cargo:rerun-if-changed=build.rs");
    let out = PathBuf::from(env::var("OUT_DIR").unwrap());
    let ico = out.join("stf.ico");
    fs::write(&ico, ico_bytes()).expect("write stf.ico");
    if env::var("CARGO_CFG_TARGET_OS").unwrap_or_default() != "windows" {
        return;
    }
    let rc = out.join("stf.rc");
    let ico_rc = ico.display().to_string().replace('\\', "/");
    fs::write(&rc, format!("1 ICON \"{ico_rc}\"\n")).expect("write stf.rc");
    let res = out.join("stf.res");
    let gnu = env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default() == "gnu";
    let status = if gnu {
        Command::new("x86_64-w64-mingw32-windres")
            .args([
                rc.to_str().unwrap(),
                "-O",
                "coff",
                "-o",
                res.to_str().unwrap(),
            ])
            .status()
    } else {
        let compiler = find_rc().expect("找不到 rc.exe，無法把圖示嵌進 StF.exe");
        Command::new(&compiler)
            .args([
                "/nologo",
                &format!("/fo{}", res.display()),
                rc.to_str().unwrap(),
            ])
            .status()
    }
    .unwrap_or_else(|err| panic!("無法編譯圖示資源：{err}"));
    if !status.success() {
        panic!("圖示資源編譯失敗");
    }
    println!("cargo:rustc-link-arg-bins={}", res.display());
}

fn find_rc() -> Option<PathBuf> {
    if let Ok(path) = env::var("RC") {
        let path = PathBuf::from(path);
        if path.is_file() {
            return Some(path);
        }
    }
    if Command::new("rc.exe").arg("/?").output().is_ok() {
        return Some(PathBuf::from("rc.exe"));
    }
    let kits = Path::new(r"C:\Program Files (x86)\Windows Kits\10\bin");
    let mut found = Vec::new();
    if let Ok(entries) = fs::read_dir(kits) {
        for entry in entries.flatten() {
            let candidate = entry.path().join("x64").join("rc.exe");
            if candidate.is_file() {
                found.push(candidate);
            }
        }
    }
    found.sort();
    found.pop()
}
