use crate::admin;
use crate::archive;
use crate::catalog::{self, CloudDriver};
use crate::console;
use crate::ftp::{self, FtpConfig};
use crate::fuji_old;
use crate::ipv4;
use crate::logger;
use crate::matching::{self, CatalogItem};
use crate::paths;
use crate::prepare;
use crate::print;
use crate::scan;
use crate::smb;
use crate::snmp;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;

#[derive(Clone)]
struct MenuItem {
    group: Option<&'static str>,
    name: &'static str,
    sub: Option<Vec<MenuItem>>,
    action: Option<&'static str>,
    arg: Option<&'static str>,
}

fn item(name: &'static str, action: &'static str) -> MenuItem {
    MenuItem {
        group: None,
        name,
        sub: None,
        action: Some(action),
        arg: None,
    }
}
fn item_g(group: &'static str, name: &'static str, action: &'static str) -> MenuItem {
    MenuItem {
        group: Some(group),
        name,
        sub: None,
        action: Some(action),
        arg: None,
    }
}
fn item_arg(name: &'static str, action: &'static str, arg: &'static str) -> MenuItem {
    MenuItem {
        group: None,
        name,
        sub: None,
        action: Some(action),
        arg: Some(arg),
    }
}

fn main_items() -> Vec<MenuItem> {
    let cloud = vec![
        item_g("安裝驅動", "安裝 Ricoh 驅動（輸入 IP 自動建立）", "cloud-ricoh"),
        item("安裝 Ricoh 傳真驅動（輸入 IP 自動建立）", "fax"),
        item("安裝 FUJIFILM／全錄 驅動", "cloud-fuji"),
        item("安裝 Sharp 驅動", "cloud-sharp"),
        item("安裝 Canon 驅動", "cloud-canon"),
        item("安裝 美樂達／KONICA MINOLTA 驅動", "cloud-konica"),
        item_g("驅動程式", "Ricoh 驅動程式（本機）", "dl-ricoh"),
        item("FUJIFILM／全錄 驅動程式（本機）", "dl-fuji"),
        item("Sharp 驅動程式（本機）", "dl-sharp"),
        item("舊版 FUJI 驅動（IV／V／DocuCentre／DocuPrint）", "dl-fuji-old"),
    ];
    let counter = vec![
        item("新版（支援 HTTPS）", "counter-v2"),
        item("舊版", "counter-v1"),
        item_arg("可自動更新版", "install-tool", "RICOH使用者計數下載"),
    ];
    let tools = vec![
        item_g("掃描", "掃描到資料夾（三廠牌）", "scan2folder"),
        item("簡易 FTP 伺服器", "ftp"),
        item("快速建立 SMB 共用資料夾", "smb"),
        MenuItem {
            group: Some("計數與工具"),
            name: "RICOH使用者計數下載",
            sub: Some(counter),
            action: None,
            arg: None,
        },
        item("常用工具（本機）", "common-tools"),
    ];
    vec![
        item_g("驅動安裝", "自動驅動安裝（區網掃描／SNMP）", "auto"),
        item("安裝 Ricoh 傳真驅動（輸入 IP 自動建立）", "fax"),
        MenuItem {
            group: None,
            name: "影印機安裝／驅動程式",
            sub: Some(cloud),
            action: None,
            arg: None,
        },
        MenuItem {
            group: Some("工具與設定"),
            name: "掃描到電腦／檔案箱小工具／常用工具",
            sub: Some(tools),
            action: None,
            arg: None,
        },
        item("重灌後常用軟體（可勾選安裝）", "pc-apps"),
        item("Ricoh 事務機使用者代碼設定（試用）", "user-code"),
        item_g("離線資料", "準備／更新離線資料（需要網路）", "prepare"),
    ]
}

fn hidden_items() -> Vec<MenuItem> {
    vec![
        item("新增使用者代碼", "ab-code"),
        item("新增使用者 EMAIL", "ab-email"),
        item("RICOH使用者計數下載 新版（支援 HTTPS）", "counter-v2"),
        item("舊版", "counter-v1"),
        item_arg("PQT（影印機計數器／排程抄表）", "install-tool", "PQT"),
    ]
}

fn pick(items: &[MenuItem], title: &str, exit_text: &str, is_main: bool) -> Option<MenuItem> {
    loop {
        println!();
        if is_main {
            console::banner(title);
        } else {
            println!("\x1b[36m========== {title} ==========\x1b[0m");
        }
        let wide = items.len() >= 10;
        for (i, it) in items.iter().enumerate() {
            if let Some(g) = it.group {
                if i > 0 {
                    println!();
                }
                println!("\x1b[32m  {g}\x1b[0m");
            }
            let num = if wide {
                format!("[{:>2}]", i + 1)
            } else {
                format!("[{}]", i + 1)
            };
            print!("    \x1b[33m{num}\x1b[0m");
            println!(" \x1b[37m{}\x1b[0m", it.name);
        }
        println!();
        println!("\x1b[90m{}\x1b[0m", "-".repeat(46));
        let zero = if wide { "[ 0]" } else { "[0]" };
        println!("\x1b[90m    {zero} {exit_text}\x1b[0m");
        println!();
        let c = console::read_line("請輸入編號: ");
        if c == "0" || c.is_empty() {
            return None;
        }
        if c == "007" && is_main {
            return Some(MenuItem {
                group: None,
                name: "RICOH 通訊錄",
                sub: Some(hidden_items()),
                action: None,
                arg: None,
            });
        }
        match c.parse::<usize>() {
            Ok(n) if n >= 1 && n <= items.len() => return Some(items[n - 1].clone()),
            _ => console::warn("無效的編號。"),
        }
    }
}

pub fn print_menu_text() -> String {
    let mut out = String::new();
    out.push_str("lanyen.de 工具箱\n");
    for (i, it) in main_items().iter().enumerate() {
        if let Some(g) = it.group {
            out.push_str(&format!("  {g}\n"));
        }
        out.push_str(&format!("  [{}] {}\n", i + 1, it.name));
    }
    out.push_str("  [0] 離開\n");
    out
}

pub fn run_menu() {
    paths::ensure_data_layout();
    logger::log("menu start");
    loop {
        let Some(sel) = pick(&main_items(), "lanyen.de 工具箱", "離開", true) else {
            println!("已離開。");
            break;
        };
        run_selection(sel);
    }
}

fn run_selection(sel: MenuItem) {
    if let Some(sub) = sel.sub {
        loop {
            let Some(s) = pick(&sub, sel.name, "回到上一頁", false) else {
                break;
            };
            if let Some(sub2) = s.sub.clone() {
                loop {
                    let Some(s2) = pick(&sub2, s.name, "回到上一頁", false) else {
                        break;
                    };
                    dispatch(&s2);
                }
            } else {
                dispatch(&s);
            }
        }
    } else {
        dispatch(&sel);
    }
}

fn dispatch(sel: &MenuItem) {
    let action = sel.action.unwrap_or("");
    logger::log(&format!("action {action}"));
    let result = match action {
        "auto" => action_auto(),
        "fax" => action_fax(),
        "cloud-ricoh" => action_cloud("ricoh-upd-pcl6-4.46.0.0"),
        "cloud-fuji" => action_cloud("fuji-mmd2-pcl6-2.7.24.5"),
        "cloud-sharp" => action_cloud("sharp-ud3-pcl6-3.01.01.72"),
        "cloud-canon" => action_cloud("canon-genericplus-pcl6-3.50.0.0"),
        "cloud-konica" => action_cloud("konica-upd-pcl6-3.9.0.0"),
        "dl-ricoh" => action_download_brand("Ricoh", "C3503、IM C3000"),
        "dl-fuji" => action_download_brand("FUJIFILM", "C3070、Apeos、SC2022、MMD2"),
        "dl-sharp" => action_download_brand("Sharp", "MX2600、M266、452"),
        "dl-fuji-old" => action_download_brand("舊版 FUJI", "3375、5575、C5570"),
        "scan2folder" => action_scan2folder(),
        "ftp" => action_ftp(),
        "smb" => action_smb(),
        "counter-v2" => action_launch_tool("tools/RICOH使用者計數下載_v2_HTTPS.exe"),
        "counter-v1" => action_launch_tool("tools/RICOH使用者計數下載_v1.exe"),
        "install-tool" => action_install_tool(sel.arg.unwrap_or("")),
        "common-tools" => action_common_tools(),
        "pc-apps" => action_pc_apps(),
        "user-code" => action_user_code(None),
        "ab-code" => action_ab("Add-UserCode.ps1"),
        "ab-email" => action_ab("Add-UserEmail.ps1"),
        "prepare" => action_prepare(),
        _ => Ok(()),
    };
    if let Err(e) = result {
        console::err(&e);
        logger::log(&logger::redact(&e));
    }
}

fn prompt_ip(allow_blank_scan: bool) -> Option<String> {
    loop {
        let hint = if allow_blank_scan {
            "請輸入印表機 IP（空白=掃描區網；0=回到上一頁；或輸入機型名稱）: "
        } else {
            "請輸入事務機 IP（例如 192.168.1.50；空白或 0=回到上一頁）: "
        };
        let raw = console::read_line(hint);
        if raw.is_empty() || raw == "0" {
            return None;
        }
        if ipv4::is_ipv4(&raw) {
            return Some(raw);
        }
        if allow_blank_scan {
            return Some(raw);
        }
        console::warn(&format!("IP 格式不正確：{raw}"));
    }
}

fn need_windows() -> Result<(), String> {
    if cfg!(windows) {
        Ok(())
    } else {
        Err("此功能只能在 Windows 上執行。".into())
    }
}

fn install_from_zip(
    zip: &Path,
    inf_rel: &str,
    driver_name: &str,
    alt: &str,
    ip: &str,
    printer: &str,
    snmp_port: bool,
    replace: bool,
    set_default: bool,
    test_page: bool,
) -> Result<(), String> {
    need_windows()?;
    if !admin::ensure_admin("需要系統管理員權限才能安裝驅動。") {
        return Ok(());
    }
    let work = paths::work_dir("lanyen-drv")?;
    let extract = work.join("extract");
    archive::extract_zip_or_sfx(zip, &extract)?;
    let inf_leaf = Path::new(inf_rel)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or(inf_rel);
    let mut inf = extract.join(inf_rel);
    if !inf.is_file() {
        inf = archive::find_file(&extract, inf_leaf)
            .or_else(|| archive::find_inf_containing(&extract, driver_name))
            .ok_or_else(|| format!("找不到 INF：{inf_rel}"))?;
    }
    console::ok(&format!("INF：{}", inf.display()));
    console::info("安裝驅動套件（pnputil）…");
    print::add_driver_package(&inf)?;
    let drv = print::ensure_printer_driver(driver_name, alt)?;
    let port = print::ensure_tcp_port(ip)?;
    if snmp_port {
        let _ = print::set_port_raw_snmp(&port, ip);
        console::ok("已開啟連接埠 SNMP（public）");
    }
    print::add_or_replace_printer(printer, &drv, &port, replace)?;
    print::finish_queue(printer, set_default, test_page);
    console::ok("安裝完成。");
    println!("  驅動：{drv}");
    println!("  印表機：{printer}");
    println!("  連接埠：{port} → {ip}");
    let _ = fs::remove_dir_all(&work);
    Ok(())
}

fn install_cloud(driver: &CloudDriver, ip: &str, model: &str) -> Result<(), String> {
    let zip = prepare::cloud_zip(driver)?;
    if !driver.sha256.is_empty() {
        let got = crate::manifest::sha256_file(&zip)?;
        if got != driver.sha256.to_ascii_lowercase() {
            return Err(format!("SHA256 不符：{}", driver.zip_name));
        }
        console::ok("SHA256 正確");
    }
    let prefix = if driver.name_prefix.is_empty() {
        driver.brand.as_str()
    } else {
        driver.name_prefix.as_str()
    };
    let printer = matching::cloud_display_name(prefix, model, ip);
    install_from_zip(
        &zip,
        &driver.inf,
        &driver.driver_name,
        &driver.driver_name_alt,
        ip,
        &printer,
        false,
        true,
        true,
        true,
    )?;
    if driver.brand.eq_ignore_ascii_case("Ricoh") {
        ask_user_code_after(&printer);
    }
    Ok(())
}

fn ask_user_code_after(printer: &str) {
    println!();
    console::info(&format!("安裝完成。是否要設定「{printer}」的使用者代碼？"));
    let ans = console::read_line("是否需要設定使用者代碼？(Y/N，預設 N): ");
    if ans.eq_ignore_ascii_case("y") || ans.eq_ignore_ascii_case("yes") || ans == "是" {
        let _ = action_user_code(Some(printer.to_string()));
    } else {
        println!("已跳過使用者代碼設定。");
    }
}

fn process_printer(ip: &str, model_hint: &str) -> Result<(), String> {
    let probed = if model_hint.is_empty() || model_hint.contains("無 SNMP") {
        snmp::probe_model(ip, false)
    } else {
        None
    };
    let mut model = if !model_hint.is_empty() && !model_hint.contains("無 SNMP") {
        model_hint.to_string()
    } else if let Some(p) = &probed {
        p.model.clone()
    } else {
        console::read_line("請手動輸入機型名稱（例如 IM C3000、Apeos C3570）: ")
    };
    if model.is_empty() {
        return Err("未提供機型，已取消。".into());
    }
    let brand_hint = probed
        .as_ref()
        .and_then(|p| p.brand_hint.clone())
        .or_else(|| matching::brand_from_model(&model).map(|s| s.to_string()));
    if let Some(b) = &brand_hint {
        if !matching::brand_supported(b) && !b.starts_with("Enterprise:") {
            console::warn(&format!("偵測到 {b}，目前工具箱無此廠牌雲端驅動。"));
            let cont = console::read_line("仍要繼續嘗試？(Y/N，預設 N): ");
            if !(cont.eq_ignore_ascii_case("y") || cont == "是") {
                return Err(format!("已跳過不支援廠牌：{b}"));
            }
        }
    }

    if let Some(hit) = matching::find_ricoh_model(&model) {
        console::ok(&format!("對應 Ricoh 機型驅動：{}", hit.driver_name));
        let zip = prepare::require_package(hit.package.file)?;
        let got = crate::manifest::sha256_file(&zip)?;
        if got != hit.package.sha256 {
            return Err(format!("SHA256 不符：{}", hit.package.file));
        }
        let printer = matching::printer_display_name("RICOH", &model, ip);
        need_windows()?;
        if !admin::ensure_admin("需要系統管理員權限才能安裝驅動。") {
            return Ok(());
        }
        let work = paths::work_dir("lanyen-ricoh")?;
        archive::extract_zip_or_sfx(&zip, &work)?;
        let inf = archive::find_inf_containing(&work, &hit.driver_name)
            .ok_or_else(|| format!("安裝檔裡找不到驅動：{}", hit.driver_name))?;
        print::add_driver_package(&inf)?;
        let drv = print::ensure_printer_driver(&hit.driver_name, "")?;
        let port = print::ensure_tcp_port(ip)?;
        print::add_or_replace_printer(&printer, &drv, &port, true)?;
        print::finish_queue(&printer, true, true);
        let _ = fs::remove_dir_all(&work);
        ask_user_code_after(&printer);
        return Ok(());
    }
    if let Some(hit) = matching::find_sharp_model(&model) {
        console::ok(&format!("對應 Sharp 機型驅動：{}", hit.driver_name));
        let zip = prepare::require_package(hit.package.file)?;
        let printer = matching::printer_display_name("SHARP", &model, ip);
        return install_from_zip(
            &zip,
            "",
            &hit.driver_name,
            "",
            ip,
            &printer,
            true,
            true,
            true,
            true,
        );
    }
    if let Some(hit) = fuji_old::find_fuji_old(&model, true, true) {
        console::ok(&format!("對應舊版 FUJI：{}", hit.driver_name));
        let exe = prepare::require_rel(&format!("drivers/packages/fuji-old/{}", hit.filename))?;
        let printer = matching::printer_display_name("FUJI", &model, ip);
        need_windows()?;
        if !admin::ensure_admin("需要系統管理員權限才能安裝驅動。") {
            return Ok(());
        }
        let work = paths::work_dir("lanyen-fuji")?;
        archive::extract_zip_or_sfx(&exe, &work)?;
        let inf = archive::find_inf_containing(&work, &hit.driver_name)
            .ok_or_else(|| format!("安裝檔裡找不到驅動：{}", hit.driver_name))?;
        print::add_driver_package(&inf)?;
        let drv = print::ensure_printer_driver(&hit.driver_name, "")?;
        let port = print::ensure_tcp_port(ip)?;
        print::add_or_replace_printer(&printer, &drv, &port, true)?;
        print::finish_queue(&printer, true, true);
        let _ = fs::remove_dir_all(&work);
        return Ok(());
    }

    let brand = matching::brand_from_model(&model).ok_or_else(|| format!("無法辨識品牌：{model}"))?;
    let cloud = catalog::load_cloud()?;
    let driver = catalog::find_cloud_by_brand(&cloud, brand)
        .ok_or_else(|| format!("找不到 {brand} 的通用驅動。"))?;
    if let Ok(cat) = catalog::load_brand(brand) {
        let matches = matching::find_catalog_matches(&cat, &model, 8);
        if matches.is_empty() || matches[0].score < 750 {
            console::warn(&format!("清單中找不到「{model}」的專用驅動，將使用通用版。"));
        } else {
            console::info(&format!("清單最接近：{}", matches[0].item.title));
        }
    }
    install_cloud(driver, ip, &model)
}

fn action_auto() -> Result<(), String> {
    println!();
    println!("======== lanyen 工具箱 自動驅動安裝 ========");
    println!("區網掃描（9100／SNMP）→ 對照表內的 Ricoh／Sharp 機型裝該型驅動；舊版 FUJI 裝舊版驅動；其餘用通用驅動");
    let raw = {
        let ip = prompt_ip(true);
        match ip {
            None => {
                // blank means scan
                String::new()
            }
            Some(v) => v,
        }
    };
    if raw == "0" {
        return Ok(());
    }
    if raw.is_empty() {
        return run_scan_install();
    }
    if ipv4::is_ipv4(&raw) {
        return process_printer(&raw, "");
    }
    console::warn("未提供 IP，只準備驅動、不安裝印表機。");
    copy_driver_for_model(&raw)
}

fn run_scan_install() -> Result<(), String> {
    let found = scan::lan_scan()?;
    if found.is_empty() {
        let mip = console::read_line("請輸入印表機 IP（空白或 0 = 回到上一頁）: ");
        if mip.is_empty() || mip == "0" {
            return Ok(());
        }
        if !ipv4::is_ipv4(&mip) {
            return Err(format!("IP 無效：{mip}"));
        }
        return process_printer(&mip, "");
    }
    loop {
        scan::show_table(&found);
        let choice = console::read_line("請選擇編號: ");
        if choice == "0" || choice.is_empty() {
            break;
        }
        if choice.eq_ignore_ascii_case("i") {
            let mip = console::read_line("印表機 IP: ");
            if !ipv4::is_ipv4(&mip) {
                console::warn("IP 無效");
                continue;
            }
            process_printer(&mip, "")?;
            break;
        }
        if choice.eq_ignore_ascii_case("a") {
            for f in &found {
                println!();
                console::info(&format!("==== 安裝 {} / {} ====", f.ip, f.model));
                if let Err(e) = process_printer(&f.ip, &f.model) {
                    console::err(&format!("{} 失敗：{e}", f.ip));
                }
            }
            console::ok("全部處理完畢。");
            break;
        }
        match choice.parse::<usize>() {
            Ok(n) if n >= 1 && n <= found.len() => {
                let f = &found[n - 1];
                process_printer(&f.ip, &f.model)?;
                break;
            }
            _ => console::warn("無效的編號。"),
        }
    }
    Ok(())
}

fn copy_driver_for_model(model: &str) -> Result<(), String> {
    if let Some(hit) = matching::find_ricoh_model(model) {
        let src = prepare::require_package(hit.package.file)?;
        console::ok(&format!("機型驅動：{} → {}", hit.driver_name, src.display()));
        return Ok(());
    }
    if let Some(hit) = matching::find_sharp_model(model) {
        let src = prepare::require_package(hit.package.file)?;
        console::ok(&format!("機型驅動：{} → {}", hit.driver_name, src.display()));
        return Ok(());
    }
    let brand = matching::brand_from_model(model).unwrap_or("Ricoh");
    let cloud = catalog::load_cloud()?;
    if let Some(d) = catalog::find_cloud_by_brand(&cloud, brand) {
        let src = prepare::cloud_zip(d)?;
        console::ok(&format!("通用驅動：{}", src.display()));
        Ok(())
    } else {
        Err(format!("找不到可用驅動：{model}"))
    }
}

fn action_cloud(id: &str) -> Result<(), String> {
    let cloud = catalog::load_cloud()?;
    let mut driver = catalog::find_cloud_by_id(&cloud, id)
        .cloned()
        .ok_or_else(|| format!("找不到驅動 id：{id}"))?;
    let Some(ip) = prompt_ip(false) else {
        console::info("已回到上一頁。");
        return Ok(());
    };
    console::info(&format!("檢查連線 {ip} …"));
    if snmp::snmp_get(&ip, "1.3.6.1.2.1.1.1.0", 1500, 1, false).is_some() {
        console::ok("SNMP 有回應");
    }
    let model = snmp::probe_model(&ip, false)
        .map(|p| p.model)
        .unwrap_or_default();
    if !model.is_empty() {
        if let Some(other) = cloud.iter().find(|d| catalog::cloud_matches_model(d, &model)) {
            if other.id != driver.id {
                console::warn(&format!(
                    "SNMP 機型對應到其他品牌驅動：從「{}」改為「{}」→ {}",
                    driver.brand, other.brand, other.title
                ));
                driver = other.clone();
            }
        }
        // model-specific first
        if matching::find_ricoh_model(&model).is_some()
            || matching::find_sharp_model(&model).is_some()
            || fuji_old::find_fuji_old(&model, true, true).is_some()
        {
            return process_printer(&ip, &model);
        }
    }
    install_cloud(&driver, &ip, &model)
}

fn action_fax() -> Result<(), String> {
    println!();
    println!("======== lanyen.de Ricoh 傳真驅動安裝（LAN-Fax） ========");
    println!("輸入事務機 IP｜使用本機 LAN-Fax v15.5.0.0｜建立標準 TCP/IP 連接埠與傳真佇列");
    let Some(ip) = prompt_ip(false) else {
        console::info("已回到上一頁。");
        return Ok(());
    };
    let zip = prepare::fax_package()?;
    let got = crate::manifest::sha256_file(&zip)?;
    if got != "438f2f5f3de3fe0d52466360807cadaa9e5262cff0d681d2161a062f359a8745" {
        return Err("LAN-Fax 驅動 SHA256 不符。".into());
    }
    need_windows()?;
    if !admin::ensure_admin("需要系統管理員權限才能安裝傳真驅動。") {
        return Ok(());
    }
    let work = paths::work_dir("lanyen-fax")?;
    let extract = work.join("extract");
    console::info("解開驅動自解壓檔（只取 ZIP 內容，不執行 RV_SETUP.exe）…");
    archive::extract_zip_or_sfx(&zip, &extract)?;
    let inf = extract.join("z07347L1f").join("DISK1").join("oemsetup.inf");
    let inf = if inf.is_file() {
        inf
    } else {
        archive::find_file(&extract, "oemsetup.inf").ok_or_else(|| "找不到 INF：z07347L1f\\DISK1\\oemsetup.inf".to_string())?
    };
    let drv_inf = archive::inf_driver_name_amd64(&inf).unwrap_or_else(|_| "LAN-Fax Generic".into());
    print::add_driver_package(&inf)?;
    let drv = print::ensure_printer_driver(&drv_inf, "LAN-Fax Generic")?;
    let port = print::fax_port_for_ip(&ip)?;
    let base = format!("RICOH LAN-Fax Generic ({ip})");
    let (final_name, reuse) = print::unique_fax_queue(&base, &drv, &port)?;
    if reuse {
        console::ok(&format!("相同傳真佇列已存在，略過重建：{final_name}"));
    } else {
        print::add_or_replace_printer(&final_name, &drv, &port, false)?;
        console::ok("傳真佇列已新增");
    }
    console::ok("Ricoh 傳真驅動安裝完成。");
    println!("  驅動：{drv} v15.5.0.0");
    println!("  佇列：{final_name}");
    println!("  連接埠：{port} -> {ip}");
    println!("請在應用程式中選擇此傳真佇列傳送 LAN-Fax。此佇列不會設成預設印表機，也不會送出測試頁。");
    let _ = fs::remove_dir_all(&work);
    Ok(())
}

fn action_download_brand(brand: &str, hint: &str) -> Result<(), String> {
    let list = catalog::load_brand(brand)?;
    println!();
    println!("======== {brand} 驅動程式（本機） ========");
    let q = console::read_line(&format!("請輸入機型關鍵字（例如 {hint}；0=回到上一頁）: "));
    if q == "0" || q.is_empty() {
        return Ok(());
    }
    let matches = matching::find_catalog_matches(&list, &q, 12);
    let show: Vec<&CatalogItem> = if matches.is_empty() {
        list.iter()
            .filter(|d| d.model.to_ascii_lowercase().contains(&q.to_ascii_lowercase()) || d.title.to_ascii_lowercase().contains(&q.to_ascii_lowercase()))
            .take(12)
            .collect()
    } else {
        matches.iter().map(|m| &m.item).collect()
    };
    if show.is_empty() {
        console::warn("找不到符合的項目。");
        return Ok(());
    }
    for (i, d) in show.iter().enumerate() {
        println!("  [{}] {}  ({})", i + 1, d.title, d.filename);
    }
    println!("  [0] 回到上一頁");
    let c = console::read_line("請輸入編號: ");
    let n: usize = c.parse().unwrap_or(0);
    if n == 0 || n > show.len() {
        return Ok(());
    }
    let item = show[n - 1];
    let candidates = [
        paths::data_dir().join("drivers/catalog").join(brand).join(&item.filename),
        paths::data_dir().join("drivers/packages").join(&item.filename),
        paths::data_dir().join("drivers/packages/fuji-old").join(&item.filename),
    ];
    if let Some(found) = candidates.iter().find(|p| p.is_file()) {
        console::ok(&format!("本機檔案：{}", found.display()));
        let open = console::read_line("要開啟所在資料夾嗎？(Y/N): ");
        if open.eq_ignore_ascii_case("y") || open == "是" {
            let _ = Command::new("explorer.exe").arg(found.parent().unwrap()).spawn();
        }
        return Ok(());
    }
    Err(paths::missing_file_message(&format!(
        "drivers\\catalog\\{brand}\\{}",
        item.filename
    )))
}

fn action_ftp() -> Result<(), String> {
    println!();
    println!("======== lanyen 工具箱 簡易 FTP 伺服器 ========");
    println!("給影印機「掃描到 FTP／資料夾」用：把檔案存到這台電腦");
    println!("預設：帳號 scanner　密碼 scanner1234　埠 21");
    println!("  [1] 啟動 FTP 伺服器");
    println!("  [0] 回到上一頁");
    let c = console::read_line("請輸入編號: ");
    if c != "1" && !c.is_empty() {
        return Ok(());
    }
    if c.is_empty() || c == "0" {
        return Ok(());
    }
    let mut port = 21u16;
    if cfg!(windows) && !admin::is_admin() {
        console::warn("目前不是系統管理員，改用埠 2121（請在影印機填 2121）。");
        port = 2121;
    }
    let root = smb::default_scan_folder();
    fs::create_dir_all(&root).ok();
    let ips = ftp::local_ipv4s();
    println!();
    println!("======== 請把下列資料填到影印機 ========");
    println!("  伺服器／主機：{}", ips.join("  或  "));
    println!("  埠（Port）：  {port}");
    println!("  帳號：        scanner");
    println!("  密碼：        scanner1234");
    println!("  路徑／資料夾：/  （實際存到 {root}）");
    println!("按 Enter 停止伺服器並回到上一頁。");
    let stop = Arc::new(AtomicBool::new(false));
    let stop2 = Arc::clone(&stop);
    let cfg = FtpConfig {
        root: PathBuf::from(&root),
        user: "scanner".into(),
        pass: "scanner1234".into(),
        anonymous: false,
        port,
        pasv_start: 50000,
        pasv_end: 50010,
        advertise_ip: ips[0].clone(),
    };
    let handle = thread::spawn(move || ftp::start_server(cfg, stop2));
    let _ = console::read_line("");
    stop.store(true, Ordering::SeqCst);
    let _ = handle.join();
    Ok(())
}

fn action_smb() -> Result<(), String> {
    println!();
    println!("======== lanyen 工具箱 快速建立 SMB 共用 ========");
    need_windows()?;
    if !admin::ensure_admin("需要系統管理員權限才能建立 SMB 共用。") {
        return Ok(());
    }
    println!("  [1] 建立／更新掃描共用");
    println!("  [2] 移除掃描共用");
    println!("  [0] 回到上一頁");
    let c = console::read_line("請輸入編號: ");
    if c == "2" {
        smb::remove_share("scan", None)?;
        return Ok(());
    }
    if c != "1" {
        return Ok(());
    }
    let folder = smb::default_scan_folder();
    let result = smb::create_share(&folder, "scan", "scanner", "scanner1234", false)?;
    println!();
    println!("======== SMB 設定 ========");
    println!("  主機名稱  {}", result.computer);
    println!("  共用名稱  {}", result.share);
    println!("  使用者名稱 {}\\{}", result.computer, result.user);
    println!("  密碼      {}", result.password);
    println!("  本機資料夾 {}", result.folder);
    for ip in ftp::local_ipv4s() {
        println!("  路徑（IP） \\\\{}\\{}", ip, result.share);
    }
    println!("各品牌提示：");
    println!("  Ricoh：掃描到資料夾 → SMB／FTP 選 SMB；路徑 \\\\IP\\scan");
    println!("  Sharp：位址目錄 → 增加 → 網路資料夾；用戶名稱 scanner");
    println!("  FUJIFILM／全錄：SMB 傳輸；共用名稱 scan");
    console::ok("完成。可用檔案總管測試：\\\\localhost\\scan");
    console::pause_enter("按 Enter 回到上一頁");
    Ok(())
}

fn action_scan2folder() -> Result<(), String> {
    println!();
    println!("======== 掃描到資料夾（三廠牌） ========");
    println!("原線上版是視窗程式。離線版改用主控台完成同樣的 SMB／FTP 準備。");
    println!("  [1] 建立 SMB 共用（scan / scanner）");
    println!("  [2] 啟動簡易 FTP");
    println!("  [0] 回到上一頁");
    let c = console::read_line("請輸入編號: ");
    match c.as_str() {
        "1" => action_smb(),
        "2" => action_ftp(),
        _ => Ok(()),
    }
}

fn action_launch_tool(rel: &str) -> Result<(), String> {
    let path = prepare::require_rel(rel)?;
    console::info(&format!("啟動 {}", path.display()));
    Command::new(&path)
        .current_dir(path.parent().unwrap())
        .spawn()
        .map_err(|e| e.to_string())?;
    Ok(())
}

fn action_install_tool(key: &str) -> Result<(), String> {
    let file = if key == "PQT" {
        "PQT.exe"
    } else {
        "RICOH使用者計數下載.exe"
    };
    let src = prepare::require_rel(&format!("tools/{file}"))?;
    let dest_dir = PathBuf::from(std::env::var("LOCALAPPDATA").unwrap_or_else(|_| ".".into()))
        .join("FLG")
        .join(if key == "PQT" { "PQT" } else { "RICOH使用者計數下載" });
    fs::create_dir_all(&dest_dir).map_err(|e| e.to_string())?;
    let dest = dest_dir.join(file);
    fs::copy(&src, &dest).map_err(|e| e.to_string())?;
    console::ok(&format!("已安裝 {key} → {}", dest.display()));
    let ans = console::read_line("要現在啟動嗎？(Y/N): ");
    if ans.eq_ignore_ascii_case("y") || ans == "是" {
        let _ = Command::new(&dest).current_dir(&dest_dir).spawn();
    }
    Ok(())
}

fn action_common_tools() -> Result<(), String> {
    let tools = [
        ("QServerTOctoIP_V4.exe", "QServer（掃描到 FTP 懶人包）"),
        ("w10sharp.exe", "Sharp Network Scanner Tool（Win10／較新）"),
        ("win7NST-Lite_v2.0.10.27.exe", "Sharp NST Lite（Win7）"),
        ("sharpdesk3.3.exe", "Sharpdesk 3.3"),
        ("Sharpdesk3.2.exe", "Sharpdesk 3.2"),
        ("sharpdesk_3.0.exe", "Sharpdesk 3.0"),
    ];
    loop {
        println!();
        println!("======== 常用工具（本機） ========");
        for (i, t) in tools.iter().enumerate() {
            println!("  [{}] {}", i + 1, t.1);
        }
        println!("  [0] 回到上一頁");
        let c = console::read_line("請輸入編號: ");
        if c == "0" || c.is_empty() {
            return Ok(());
        }
        let n: usize = c.parse().unwrap_or(0);
        if n == 0 || n > tools.len() {
            console::warn("無效的編號。");
            continue;
        }
        let path = prepare::require_rel(&format!("tools/{}", tools[n - 1].0))?;
        let ans = console::read_line("現在執行這個安裝程式？(Y/N): ");
        if ans.eq_ignore_ascii_case("y") || ans == "是" {
            let _ = Command::new(&path).current_dir(path.parent().unwrap()).spawn();
        }
    }
}

fn action_pc_apps() -> Result<(), String> {
    println!();
    println!("======== 重灌後常用軟體 ========");
    console::warn("這一項需要網路：線上版用 winget 或官方網站下載安裝檔。");
    console::warn("離線時無法安裝這些軟體。請連上網路後使用原本的 irm lanyen.de | iex，或先自行準備安裝檔。");
    console::warn("此項目無法完全離線。");
    Ok(())
}

fn powershell_path() -> PathBuf {
    let windir = std::env::var("windir").unwrap_or_else(|_| "C:\\Windows".into());
    PathBuf::from(windir).join("System32\\WindowsPowerShell\\v1.0\\powershell.exe")
}

fn action_user_code(printer: Option<String>) -> Result<(), String> {
    console::info("使用者代碼設定沿用已調好的腳本，以 Windows PowerShell 5.1 執行（未改寫成 Rust，避免動到廠商對話框流程）。");
    let script = prepare::require_rel("scripts/set-ricoh-user-code.ps1")?;
    need_windows()?;
    if !admin::ensure_admin("列印喜好設定需要系統管理員權限。") {
        return Ok(());
    }
    let mut cmd = Command::new(powershell_path());
    cmd.args([
        "-NoProfile",
        "-Sta",
        "-ExecutionPolicy",
        "Bypass",
        "-File",
    ]);
    cmd.arg(&script);
    cmd.arg("-FlgRelaunched");
    if let Some(name) = printer {
        cmd.arg("-PrinterName");
        cmd.arg(name);
    }
    let status = cmd.status().map_err(|e| e.to_string())?;
    if !status.success() {
        console::warn("使用者代碼設定沒有完成。");
    }
    Ok(())
}

fn action_ab(script_name: &str) -> Result<(), String> {
    let script = prepare::require_rel(&format!("scripts/{script_name}"))?;
    let soap = prepare::require_rel("scripts/RicohAddressBookSoap.ps1")?;
    let _ = soap;
    need_windows()?;
    let status = Command::new(powershell_path())
        .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-File"])
        .arg(&script)
        .status()
        .map_err(|e| e.to_string())?;
    if !status.success() {
        console::warn("通訊錄操作沒有完成。");
    }
    Ok(())
}

fn action_prepare() -> Result<(), String> {
    println!();
    println!("======== 準備／更新離線資料 ========");
    println!("會從原本工具箱使用的來源下載驅動與工具到 data 資料夾。");
    println!("  [1] 標準準備（通用驅動、機型包、傳真、工具、舊版 FUJI）");
    println!("  [2] 完整準備（另外下載清單中的原廠驅動，檔案很多、時間較長）");
    println!("  [3] 標準準備並包含 Sharpdesk 大型檔");
    println!("  [0] 回到上一頁");
    let c = console::read_line("請輸入編號: ");
    match c.as_str() {
        "1" => prepare::prepare(false, false),
        "2" => prepare::prepare(true, true),
        "3" => prepare::prepare(false, true),
        _ => Ok(()),
    }
}

pub fn self_test() -> Result<(), String> {
    assert!(ipv4::is_ipv4("192.168.0.1"));
    assert!(!ipv4::is_ipv4("999.1.1.1"));
    assert!(matching::find_ricoh_model("IM C3000").is_some());
    assert!(matching::find_sharp_model("MX-M5070").is_some());
    let cloud = catalog::load_cloud()?;
    if cloud.len() != 5 {
        return Err("cloud.json 應有 5 套通用驅動".into());
    }
    let pkt = crate::snmp::snmp_get_packet("public", "1.3.6.1.2.1.1.2.0", 1, 1)?;
    if pkt[0] != 0x30 {
        return Err("SNMP 封包錯誤".into());
    }
    println!("SELFTEST_OK");
    println!("{}", print_menu_text());
    Ok(())
}

pub fn ftp_ci() -> Result<(), String> {
    let root = std::env::var("LANYEN_FTP_ROOT").unwrap_or_else(|_| {
        std::env::temp_dir().join("lanyen-ftp-ci").to_string_lossy().into_owned()
    });
    fs::create_dir_all(&root).map_err(|e| e.to_string())?;
    let port: u16 = std::env::var("LANYEN_FTP_PORT")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(2121);
    let stop_file = std::env::temp_dir().join("lanyen-ftp-ci.stop");
    let _ = fs::remove_file(&stop_file);
    let stop = Arc::new(AtomicBool::new(false));
    let stop2 = Arc::clone(&stop);
    let stop_file2 = stop_file.clone();
    thread::spawn(move || {
        while !stop_file2.exists() {
            thread::sleep(std::time::Duration::from_millis(100));
        }
        stop2.store(true, Ordering::SeqCst);
    });
    let cfg = FtpConfig {
        root: PathBuf::from(root),
        user: "scanner".into(),
        pass: "scanner1234".into(),
        anonymous: false,
        port,
        pasv_start: 50000,
        pasv_end: 50010,
        advertise_ip: "127.0.0.1".into(),
    };
    println!("FTP_CI_READY {port}");
    ftp::start_server(cfg, stop)
}

pub fn smb_ci() -> Result<(), String> {
    need_windows()?;
    if !admin::is_admin() {
        return Err("SMB CI 需要系統管理員。".into());
    }
    let folder = std::env::var("LANYEN_SMB_ROOT").unwrap_or_else(|_| {
        std::env::temp_dir().join("lanyen-smb-ci").to_string_lossy().into_owned()
    });
    let share = std::env::var("LANYEN_SMB_SHARE").unwrap_or_else(|_| "lanyenci".into());
    // GitHub runners enforce a password policy that rejects the product default.
    // The share itself is still created by the same function the menu uses.
    smb::create_share(&folder, &share, "scanner", "scanner1234", true)?;
    if !smb::share_exists(&share) {
        return Err(format!("共用 {share} 建立後查不到。"));
    }
    println!("SMB_CI_OK {share}");
    Ok(())
}

pub fn ci_missing_check() -> Result<(), String> {
    match prepare::require_package("RICOH_PCL6_UPD_x64_4.46.0.0.zip") {
        Ok(_) => {
            println!("PACKAGE_PRESENT");
            Ok(())
        }
        Err(e) => {
            println!("{e}");
            if e.contains("找不到檔案") && e.contains("準備／更新離線資料") {
                println!("MISSING_OK");
                Ok(())
            } else {
                Err(e)
            }
        }
    }
}
