use crate::catalog::{self, CloudDriver};
use crate::console;
use crate::download;
use crate::fuji_old;
use crate::manifest::{self, Manifest, ManifestFile};
use crate::model_maps::{RICOH_PACKAGES, SHARP_PACKAGES};
use crate::paths;
use std::fs;
use std::path::{Path, PathBuf};

const FAX_URLS: &[&str] = &[
    "https://support.ricoh.com/bb/pub_e/dr_ut_e/0001346/0001346242/V15500/z07347L1f.exe",
    "https://lanyen007.github.io/DW_tools/drivers/ricoh/RICOH_MP_2555-6055_X64_LAN-Fax.exe",
    "https://raw.githubusercontent.com/lanyen007/DW_tools/main/drivers/ricoh/RICOH_MP_2555-6055_X64_LAN-Fax.exe",
];
const FAX_SHA: &str = "438f2f5f3de3fe0d52466360807cadaa9e5262cff0d681d2161a062f359a8745";

struct Item {
    rel: String,
    urls: Vec<String>,
    sha256: Option<String>,
    size: Option<u64>,
    label: String,
}

fn data_root() -> PathBuf {
    paths::data_dir()
}

fn record(man: &mut Manifest, rel: &str, url: &str, path: &Path, ok: bool) {
    let size = fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    let sha = manifest::sha256_file(path).unwrap_or_default();
    manifest::upsert(
        man,
        ManifestFile {
            rel: rel.replace('\\', "/"),
            url: url.to_string(),
            size,
            sha256: sha,
            ok,
        },
    );
}

fn fetch_item(item: &Item, man: &mut Manifest) -> Result<(), String> {
    let dest = data_root().join(&item.rel);
    console::info(&format!("準備：{}", item.label));
    let mut last = String::new();
    for url in &item.urls {
        match download::download_with_resume(
            url,
            &dest,
            item.sha256.as_deref(),
            item.size,
        ) {
            Ok(()) => {
                record(man, &item.rel, url, &dest, true);
                console::ok(&format!("完成：{}", item.rel));
                return Ok(());
            }
            Err(e) => {
                last = e;
                console::warn(&format!("此來源失敗：{last}"));
            }
        }
    }
    Err(format!("{} 失敗：{last}", item.label))
}

fn catalog_items() -> Vec<Item> {
    let mut items = Vec::new();
    if let Ok(drivers) = catalog::load_cloud() {
        for d in drivers {
            items.push(Item {
                rel: format!("drivers/packages/{}", d.zip_name),
                urls: vec![d.url],
                sha256: Some(d.sha256),
                size: if d.size > 0 { Some(d.size) } else { None },
                label: d.title,
            });
        }
    }
    for p in RICOH_PACKAGES {
        items.push(Item {
            rel: format!("drivers/packages/{}", p.file),
            urls: vec![p.url.to_string()],
            sha256: Some(p.sha256.to_string()),
            size: None,
            label: format!("Ricoh 機型包 {}", p.file),
        });
    }
    for p in SHARP_PACKAGES {
        items.push(Item {
            rel: format!("drivers/packages/{}", p.file),
            urls: vec![p.url.to_string()],
            sha256: Some(p.sha256.to_string()),
            size: None,
            label: format!("Sharp 機型包 {}", p.file),
        });
    }
    items.push(Item {
        rel: "drivers/packages/z07347L1f.exe".into(),
        urls: FAX_URLS.iter().map(|s| s.to_string()).collect(),
        sha256: Some(FAX_SHA.into()),
        size: None,
        label: "Ricoh LAN-Fax v15.5.0.0".into(),
    });
    for (file, url) in fuji_old::all_fuji_old_files() {
        items.push(Item {
            rel: format!("drivers/packages/fuji-old/{file}"),
            urls: vec![url],
            sha256: None,
            size: None,
            label: format!("舊版 FUJI {file}"),
        });
    }
    // DW_tools hosted Ricoh replacements
    for (file, url) in [
        (
            "RICOH_MP_2555-6055_X64_PCL6.exe",
            "https://raw.githubusercontent.com/lanyen007/DW_tools/main/drivers/ricoh/RICOH_MP_2555-6055_X64_PCL6.exe",
        ),
        (
            "RICOH_MP_C4500PCL6.exe",
            "https://raw.githubusercontent.com/lanyen007/DW_tools/main/drivers/ricoh/RICOH_MP_C4500PCL6.exe",
        ),
        (
            "RICOH_MPC_4500_X64_RPCS.exe",
            "https://raw.githubusercontent.com/lanyen007/DW_tools/main/drivers/ricoh/RICOH_MPC_4500_X64_RPCS.exe",
        ),
        (
            "RICOH_MPC_3300_PCL6.exe",
            "https://raw.githubusercontent.com/lanyen007/DW_tools/main/drivers/ricoh/RICOH_MPC_3300_PCL6.exe",
        ),
    ] {
        items.push(Item {
            rel: format!("drivers/packages/{file}"),
            urls: vec![url.into()],
            sha256: None,
            size: None,
            label: file.into(),
        });
    }
    // tools
    for (file, url) in [
        (
            "PQT.exe",
            "https://raw.githubusercontent.com/lanyen007/DW_tools/main/PQT.exe",
        ),
        (
            "UserCounterDownload.exe",
            "https://raw.githubusercontent.com/lanyen007/DW_tools/main/UserCounterDownload.exe",
        ),
        (
            "RICOH使用者計數下載.exe",
            "https://raw.githubusercontent.com/lanyen007/DW_tools/main/RICOH使用者計數下載.exe",
        ),
        (
            "Ricoh_UserCounter.exe",
            "https://raw.githubusercontent.com/lanyen007/DW_tools/main/Ricoh_UserCounter.exe",
        ),
        (
            "RicohMfpTool.exe",
            "https://raw.githubusercontent.com/lanyen007/DW_tools/main/RicohMfpTool.exe",
        ),
        (
            "FLGPQT_Download.exe",
            "https://raw.githubusercontent.com/lanyen007/DW_tools/main/FLGPQT_Download.exe",
        ),
    ] {
        items.push(Item {
            rel: format!("tools/{file}"),
            urls: vec![url.into()],
            sha256: None,
            size: None,
            label: file.into(),
        });
    }
    items.push(Item {
        rel: "tools/RICOH使用者計數下載_v2_HTTPS.exe".into(),
        urls: vec!["https://lanyen.de/counter/ricoh/v2/RICOH使用者計數下載_v2_HTTPS.exe".into()],
        sha256: None,
        size: None,
        label: "RICOH 使用者計數下載 新版".into(),
    });
    items.push(Item {
        rel: "tools/RICOH使用者計數下載_v1.exe".into(),
        urls: vec!["https://lanyen.de/counter/ricoh/v1/RICOH使用者計數下載.exe".into()],
        sha256: None,
        size: None,
        label: "RICOH 使用者計數下載 舊版".into(),
    });
    // common tools
    let tools = [
        ("QServerTOctoIP_V4.exe", 638847u64, "0a852b25be3f812ecc3a9e806d94841e0bcafb79c5caa582d6cd6fa12a784b04"),
        ("w10sharp.exe", 26189544, "68893270ece06b0f14e2ad2b94b0b5c3301ab96a97f781f7e05d727fae082539"),
        ("win7NST-Lite_v2.0.10.27.exe", 25945912, "6178b65797120b73adf0c705c7dae53a9d7607f865122a62a0d34b8e42708cf4"),
        ("sharpdesk3.3.exe", 615683982, "5a460b19ff3a37439bb5312b90dd92b9f35e539e4d2dcf1255b35fde712f2a32"),
        ("Sharpdesk3.2.exe", 367449989, "4f28afd30636f46f47efd3587d6e0ff5c426755ce6c4896b0dd81f228710b9c1"),
        ("sharpdesk_3.0.exe", 251805133, "f19410f98ed9ed1ce6b9829cc9626be8f894fe333fc38a9add02a50c4e766288"),
    ];
    for (file, size, sha) in tools {
        items.push(Item {
            rel: format!("tools/{file}"),
            urls: vec![format!(
                "https://github.com/lanyen007/FLGPQT/releases/download/tools-mediafire-20261101/{file}"
            )],
            sha256: Some(sha.into()),
            size: Some(size),
            label: file.into(),
        });
    }
    items
}

fn write_bundled_scripts() -> Result<(), String> {
    let dir = data_root().join("scripts");
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let files: &[(&str, &str)] = &[
        (
            "set-ricoh-user-code.ps1",
            include_str!("../bundled/set-ricoh-user-code.ps1"),
        ),
        (
            "RicohAddressBookSoap.ps1",
            include_str!("../bundled/RicohAddressBookSoap.ps1"),
        ),
        (
            "Add-UserCode.ps1",
            include_str!("../bundled/Add-UserCode.ps1"),
        ),
        (
            "Add-UserEmail.ps1",
            include_str!("../bundled/Add-UserEmail.ps1"),
        ),
    ];
    for (name, text) in files {
        fs::write(dir.join(name), text.as_bytes()).map_err(|e| e.to_string())?;
    }
    Ok(())
}

pub fn prepare(include_vendor_catalog: bool, include_large_tools: bool) -> Result<(), String> {
    paths::ensure_data_layout();
    catalog::write_embedded_catalogs(&data_root().join("drivers/catalogs"))?;
    write_bundled_scripts()?;
    let man_path = data_root().join("manifest.json");
    let mut man = manifest::load(&man_path);
    man.version = 1;
    man.updated = chrono::Local::now().to_rfc3339();

    let mut items = catalog_items();
    if !include_large_tools {
        items.retain(|i| {
            !i.rel.contains("sharpdesk")
        });
    }
    if include_vendor_catalog {
        for brand in ["Ricoh", "FUJIFILM", "Sharp"] {
            if let Ok(list) = catalog::load_brand(brand) {
                for d in list {
                    if d.kind == "backup" || d.kind == "guide" {
                        continue;
                    }
                    if d.url.is_empty() || d.filename.is_empty() {
                        continue;
                    }
                    if !download::host_allowed(&d.url) {
                        continue;
                    }
                    items.push(Item {
                        rel: format!("drivers/catalog/{brand}/{}", d.filename),
                        urls: vec![d.url],
                        sha256: None,
                        size: None,
                        label: d.title,
                    });
                }
            }
        }
    }

    let total = items.len();
    let mut ok_n = 0usize;
    let mut fail = Vec::new();
    for (i, item) in items.iter().enumerate() {
        println!("[{}/{}] {}", i + 1, total, item.label);
        match fetch_item(item, &mut man) {
            Ok(()) => ok_n += 1,
            Err(e) => {
                console::err(&e);
                fail.push(item.rel.clone());
            }
        }
        let _ = manifest::save(&man_path, &man);
    }
    console::ok(&format!("準備完成：成功 {ok_n} / {total}"));
    if !fail.is_empty() {
        console::warn("下列檔案沒有完成，離線時對應功能會提示缺少檔案：");
        for f in fail {
            println!("  - data/{f}");
        }
    }
    let size = dir_size(&data_root());
    console::info(&format!("data 資料夾目前約 {:.1} MB", size as f64 / 1024.0 / 1024.0));
    Ok(())
}

pub fn dir_size(path: &Path) -> u64 {
    let mut total = 0u64;
    let rd = match fs::read_dir(path) {
        Ok(r) => r,
        Err(_) => return 0,
    };
    for ent in rd.flatten() {
        let p = ent.path();
        if p.is_dir() {
            total += dir_size(&p);
        } else if let Ok(m) = fs::metadata(&p) {
            total += m.len();
        }
    }
    total
}

pub fn require_package(zip_name: &str) -> Result<PathBuf, String> {
    let p = data_root().join("drivers/packages").join(zip_name);
    if p.is_file() {
        Ok(p)
    } else {
        Err(paths::missing_file_message(&format!(
            "drivers\\packages\\{zip_name}"
        )))
    }
}

pub fn require_rel(rel: &str) -> Result<PathBuf, String> {
    let p = data_root().join(rel);
    if p.is_file() {
        Ok(p)
    } else {
        Err(paths::missing_file_message(&rel.replace('/', "\\")))
    }
}

pub fn fax_package() -> Result<PathBuf, String> {
    require_package("z07347L1f.exe")
}

pub fn cloud_zip(d: &CloudDriver) -> Result<PathBuf, String> {
    require_package(&d.zip_name)
}
