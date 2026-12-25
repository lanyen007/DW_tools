use eframe::egui::{self, Color32, ColorImage, TextureHandle, TextureOptions};
use stf::config::{AppConfig, CopierEntry};
use stf::files::{self, ScanEntry};
use stf::health::{self, HealthMemory, HealthSnapshot, NetworkWatch};
use stf::instance::InstanceGuard;
use stf::netinfo;
use stf::preview::{self, PreviewDoc};
use stf::samples;
use stf::secrets;
use stf::services::ServiceHub;
use stf::smb;
use stf::watch::ArrivalTracker;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Main,
    Receive,
    SetupRicoh,
    SetupSharp,
    SetupFuji,
    Health,
    Help,
}

pub struct StfApp {
    cfg: AppConfig,
    hub: ServiceHub,
    page: Page,
    scans: Vec<ScanEntry>,
    selected: Option<usize>,
    query: String,
    preview: Option<PreviewDoc>,
    preview_page: usize,
    preview_tex: Option<TextureHandle>,
    thumb_tex: Vec<(PathBuf, TextureHandle)>,
    tracker: ArrivalTracker,
    last_poll: Instant,
    status: String,
    smb_password_edit: String,
    sftp_password_edit: String,
    ftp_password_edit: String,
    show_smb_password: bool,
    show_sftp_password: bool,
    show_ftp_password: bool,
    rename_edit: String,
    category_edit: String,
    preview_rx: Option<Receiver<(PathBuf, PreviewDoc)>>,
    preview_for: Option<PathBuf>,
    tray: Option<tray_icon::TrayIcon>,
    quitting: bool,
    ci_shots: Option<CiShots>,
    instance: Option<InstanceGuard>,
    _net: NetworkWatch,
    health: Option<HealthSnapshot>,
    health_rx: Option<Receiver<HealthSnapshot>>,
    health_busy: bool,
    startup_check_at: Option<Instant>,
    last_interval: Instant,
    last_watch: Instant,
    copier_name: String,
    copier_brand: String,
    copier_ip: String,
    existing_shares: Vec<stf::shares::ExistingShare>,
    share_prompt: String,
    reuse_mode: bool,
    existing_account: bool,
}

struct CiShots {
    dir: PathBuf,
    step: u8,
    frames: u32,
    waiting: bool,
}

impl StfApp {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        cfg: AppConfig,
        instance: Option<InstanceGuard>,
        start_hidden: bool,
    ) -> Self {
        install_fonts(&cc.egui_ctx);
        let fresh = !stf::paths::config_path().exists();
        let fill_smb = fresh && cfg.smb_password_blob.is_empty();
        let fill_sftp = fresh && cfg.sftp_password_blob.is_empty();
        let fill_ftp = fresh && cfg.ftp_password_blob.is_empty();
        let mut hub = ServiceHub::default();
        hub.apply(&cfg);
        if start_hidden {
            cc.egui_ctx
                .send_viewport_cmd(egui::ViewportCommand::Visible(false));
        }
        let page = match std::env::var("STF_UI_PAGE").ok().as_deref() {
            Some("receive") => Page::Receive,
            Some("setup-ricoh") => Page::SetupRicoh,
            Some("setup-sharp") => Page::SetupSharp,
            Some("setup-fuji") => Page::SetupFuji,
            Some("health") => Page::Health,
            Some("help") => Page::Help,
            _ => Page::Main,
        };
        let mut app = Self {
            cfg,
            hub,
            page,
            scans: Vec::new(),
            selected: None,
            query: String::new(),
            preview: None,
            preview_page: 0,
            preview_tex: None,
            thumb_tex: Vec::new(),
            tracker: ArrivalTracker::default(),
            last_poll: Instant::now() - Duration::from_secs(5),
            status: "就緒".into(),
            smb_password_edit: if fill_smb {
                stf::config::default_password().into()
            } else {
                String::new()
            },
            sftp_password_edit: if fill_sftp {
                stf::config::default_password().into()
            } else {
                String::new()
            },
            ftp_password_edit: if fill_ftp {
                stf::config::default_password().into()
            } else {
                String::new()
            },
            show_smb_password: false,
            show_sftp_password: false,
            show_ftp_password: false,
            rename_edit: String::new(),
            category_edit: String::new(),
            preview_rx: None,
            preview_for: None,
            tray: if std::env::var("STF_CI_SCREENSHOTS").is_ok() {
                None
            } else {
                create_tray()
            },
            quitting: false,
            ci_shots: std::env::var("STF_CI_SCREENSHOTS").ok().map(|dir| CiShots {
                dir: PathBuf::from(dir),
                step: 0,
                frames: 0,
                waiting: false,
            }),
            instance,
            _net: NetworkWatch::start(),
            health: health::load_status(),
            health_rx: None,
            health_busy: false,
            startup_check_at: Some(Instant::now()),
            last_interval: Instant::now(),
            last_watch: Instant::now(),
            copier_name: String::new(),
            copier_brand: "Ricoh".into(),
            copier_ip: String::new(),
            existing_shares: Vec::new(),
            share_prompt: String::new(),
            reuse_mode: false,
            existing_account: false,
        };
        app.refresh_shares();
        app.reload_scans();
        if std::env::var("STF_UI_PAGE").ok().as_deref() == Some("preview") && !app.scans.is_empty() {
            app.selected = Some(0);
            app.rename_edit = app.scans[0].name.clone();
            let path = app.scans[0].path.clone();
            app.request_preview(path);
        }
        app
    }

    fn reload_scans(&mut self) {
        self.scans = files::list_scans(&self.cfg.scan_folder, &self.query);
        if let Some(i) = self.selected {
            if i >= self.scans.len() {
                self.selected = None;
            }
        }
    }

    fn poll_arrivals(&mut self) {
        if self.last_poll.elapsed() < Duration::from_millis(700) {
            return;
        }
        self.last_poll = Instant::now();
        let ready = self.tracker.poll_ready(&self.cfg.scan_folder);
        if !ready.is_empty() {
            self.status = format!("收到 {} 個新掃描檔", ready.len());
            self.reload_scans();
        } else {
            let latest = files::list_scans(&self.cfg.scan_folder, &self.query);
            if latest.len() != self.scans.len() {
                self.scans = latest;
            }
        }
    }

    fn request_preview(&mut self, path: PathBuf) {
        if self.preview_for.as_ref() == Some(&path) {
            return;
        }
        self.preview_for = Some(path.clone());
        self.preview = None;
        self.preview_page = 0;
        self.preview_tex = None;
        let (tx, rx) = mpsc::channel();
        self.preview_rx = Some(rx);
        std::thread::spawn(move || {
            let doc = std::panic::catch_unwind(|| preview::render_file(&path, 1200)).unwrap_or(
                preview::PreviewDoc {
                    pages: Vec::new(),
                    error: Some("預覽這個檔案時發生錯誤，程式仍可繼續使用。".into()),
                },
            );
            let _ = tx.send((path, doc));
        });
    }

    fn drive_ci_screenshots(&mut self, ctx: &egui::Context) {
        let Some(shots) = self.ci_shots.as_mut() else {
            return;
        };
        shots.frames += 1;
        if std::env::var("STF_SHOT_REUSE").ok().as_deref() == Some("1") {
            self.page = Page::Receive;
        }
        if shots.waiting {
            let image = ctx.input(|i| {
                i.events.iter().find_map(|event| match event {
                    egui::Event::Screenshot { image, .. } => Some(image.clone()),
                    _ => None,
                })
            });
            if let Some(image) = image {
                let reuse_shot = std::env::var("STF_SHOT_REUSE").ok().as_deref() == Some("1");
                let name = if reuse_shot {
                    "07-receive-reuse.png"
                } else {
                    match shots.step {
                        0 => "01-main.png",
                        1 => "02-setup-ricoh.png",
                        2 => "03-preview.png",
                        3 => "05-health.png",
                        _ => "06-receive-new.png",
                    }
                };
                let path = shots.dir.join(name);
                let _ = std::fs::create_dir_all(&shots.dir);
                let mut rgba = Vec::with_capacity(image.pixels.len() * 4);
                for px in image.pixels.iter() {
                    rgba.extend_from_slice(&[px.r(), px.g(), px.b(), px.a()]);
                }
                let _ = image::save_buffer(
                    &path,
                    &rgba,
                    image.width() as u32,
                    image.height() as u32,
                    image::ColorType::Rgba8,
                );
                shots.waiting = false;
                shots.step += 1;
                shots.frames = 0;
                if shots.step == 1 {
                    self.page = Page::SetupRicoh;
                } else if shots.step == 2 {
                    self.page = Page::Main;
                    self.reload_scans();
                    if let Some(scan) = self
                        .scans
                        .iter()
                        .find(|s| s.name.to_ascii_lowercase().ends_with(".pdf") && !s.name.contains("損壞") && !s.name.contains("密碼"))
                        .cloned()
                        .or_else(|| self.scans.first().cloned())
                    {
                        self.selected = Some(0);
                        self.rename_edit = scan.name.clone();
                        self.request_preview(scan.path);
                    }
                } else if shots.step == 3 {
                    self.page = Page::Health;
                } else if shots.step == 4 && !reuse_shot {
                    self.page = Page::Receive;
                    self.refresh_shares();
                } else {
                    self.quitting = true;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
            return;
        }

        let ready = match shots.step {
            0 => shots.frames > 20,
            1 => shots.frames > 15,
            2 => self.preview.is_some() && shots.frames > 10,
            _ => shots.frames > 15,
        };
        if ready {
            shots.waiting = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot);
        } else if shots.frames > 180 {
            self.quitting = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    fn take_preview(&mut self, ctx: &egui::Context) {
        if let Some(rx) = &self.preview_rx {
            if let Ok((path, doc)) = rx.try_recv() {
                if self.preview_for.as_ref() == Some(&path) {
                    self.preview = Some(doc);
                    self.preview_tex = None;
                    ctx.request_repaint();
                }
            }
        }
    }
}

impl eframe::App for StfApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll_arrivals();
        self.take_preview(ctx);
        self.drive_ci_screenshots(ctx);
        self.poll_health(ctx);
        ctx.request_repaint_after(Duration::from_millis(400));

        if let Some(instance) = &self.instance {
            if instance.take_show_request() {
                ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            }
        }

        if ctx.input(|i| i.viewport().close_requested())
            && self.cfg.minimize_to_tray
            && !self.quitting
            && self.ci_shots.is_none()
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
            self.status = "已縮到系統匣，仍繼續接收掃描。".into();
        }

        if let Some(tray) = &self.tray {
            while let Ok(event) = tray_icon::TrayIconEvent::receiver().try_recv() {
                if matches!(event, tray_icon::TrayIconEvent::Click { .. }) {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                }
            }
            let _ = tray;
        }
        while let Ok(event) = tray_icon::menu::MenuEvent::receiver().try_recv() {
            match event.id.0.as_str() {
                "show" => {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                }
                "quit" => {
                    self.quitting = true;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
                _ => {}
            }
        }

        egui::TopBottomPanel::top("top").show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.heading("StF 掃描到資料夾");
                ui.separator();
                if ui.selectable_label(self.page == Page::Main, "掃描檔").clicked() {
                    self.page = Page::Main;
                }
                if ui.selectable_label(self.page == Page::Receive, "接收設定").clicked() {
                    self.page = Page::Receive;
                }
                if ui.selectable_label(self.page == Page::SetupRicoh, "Ricoh 設定").clicked() {
                    self.page = Page::SetupRicoh;
                }
                if ui.selectable_label(self.page == Page::SetupSharp, "Sharp 設定").clicked() {
                    self.page = Page::SetupSharp;
                }
                if ui.selectable_label(self.page == Page::SetupFuji, "Fuji 設定").clicked() {
                    self.page = Page::SetupFuji;
                }
                if ui.selectable_label(self.page == Page::Health, "連線檢查").clicked() {
                    self.page = Page::Health;
                }
                if ui.selectable_label(self.page == Page::Help, "使用說明").clicked() {
                    self.page = Page::Help;
                }
            });
        });

        egui::TopBottomPanel::bottom("status").show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label(format!(
                    "SMB：{}　SFTP：{}　FTP：{}",
                    if self.hub.smb_running() { "執行中" } else { "未啟動" },
                    if self.hub.sftp_running { "執行中" } else { "未啟動" },
                    if self.hub.ftp_running { "執行中" } else { "未啟動" }
                ));
                ui.separator();
                if self.hub.last_error.is_empty() {
                    ui.label(&self.status);
                } else {
                    ui.colored_label(Color32::from_rgb(160, 40, 40), &self.hub.last_error);
                }
            });
        });

        egui::CentralPanel::default().show(ctx, |ui| match self.page {
            Page::Main => self.ui_main(ui),
            Page::Receive => self.ui_receive(ui),
            Page::SetupRicoh => self.ui_setup(ui, Brand::Ricoh),
            Page::SetupSharp => self.ui_setup(ui, Brand::Sharp),
            Page::SetupFuji => self.ui_setup(ui, Brand::Fuji),
            Page::Health => self.ui_health(ui),
            Page::Help => self.ui_help(ui),
        });
    }
}

#[derive(Clone, Copy)]
enum Brand {
    Ricoh,
    Sharp,
    Fuji,
}

impl StfApp {
    fn ui_main(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.label("掃描資料夾：");
            ui.label(self.cfg.scan_folder.display().to_string());
            if ui.button("選擇資料夾").clicked() {
                if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                    self.cfg.scan_folder = dir;
                    let _ = self.cfg.save();
                    self.reload_scans();
                }
            }
            if ui.button("放入範例掃描").clicked() {
                let _ = samples::write_samples(&self.cfg.scan_folder);
                self.reload_scans();
            }
        });
        ui.horizontal(|ui| {
            ui.label("搜尋檔名：");
            if ui.text_edit_singleline(&mut self.query).changed() {
                self.reload_scans();
            }
        });
        ui.separator();
        let ctx = ui.ctx().clone();
        ui.columns(2, |cols| {
            cols[0].label("掃描檔");
            egui::ScrollArea::vertical()
                .id_salt("scan-list")
                .max_height(520.0)
                .show(&mut cols[0], |ui| {
                    let mut clicked = None;
                    for (i, scan) in self.scans.iter().enumerate() {
                        let label = if scan.folder.is_empty() {
                            format!("{}    {}", scan.name, scan.modified)
                        } else {
                            format!("{} / {}    {}", scan.folder, scan.name, scan.modified)
                        };
                        if ui.selectable_label(self.selected == Some(i), label).clicked() {
                            clicked = Some(i);
                        }
                    }
                    if let Some(i) = clicked {
                        self.selected = Some(i);
                        self.rename_edit = self.scans[i].name.clone();
                        let path = self.scans[i].path.clone();
                        self.request_preview(path);
                    }
                });

            cols[1].label("預覽");
            if let Some(i) = self.selected {
                if let Some(scan) = self.scans.get(i).cloned() {
                    cols[1].horizontal(|ui| {
                        if ui.button("開啟").clicked() {
                            if let Err(e) = files::open_default(&scan.path) {
                                self.status = e.message;
                            }
                        }
                        if ui.button("刪除到資源回收筒").clicked() {
                            match files::recycle(&scan.path) {
                                Ok(()) => {
                                    self.selected = None;
                                    self.preview = None;
                                    self.reload_scans();
                                }
                                Err(e) => self.status = e.message,
                            }
                        }
                    });
                    cols[1].horizontal(|ui| {
                        ui.label("重新命名：");
                        ui.text_edit_singleline(&mut self.rename_edit);
                        if ui.button("套用").clicked() {
                            match files::rename_scan(&scan.path, &self.rename_edit) {
                                Ok(_) => self.reload_scans(),
                                Err(e) => self.status = e.message,
                            }
                        }
                    });
                    cols[1].horizontal(|ui| {
                        ui.label("分類資料夾：");
                        ui.text_edit_singleline(&mut self.category_edit);
                        if ui.button("移入分類").clicked() {
                            match files::create_category(&self.cfg.scan_folder, &self.category_edit)
                            {
                                Ok(dir) => match files::move_scan(&scan.path, &dir) {
                                    Ok(_) => self.reload_scans(),
                                    Err(e) => self.status = e.message,
                                },
                                Err(e) => self.status = e.message,
                            }
                        }
                    });
                    let cats = files::list_categories(&self.cfg.scan_folder);
                    cols[1].horizontal_wrapped(|ui| {
                        for cat in cats {
                            if cat.is_empty() {
                                continue;
                            }
                            if ui.button(format!("移到 {cat}")).clicked() {
                                let dir = self.cfg.scan_folder.join(&cat);
                                if let Err(e) = files::move_scan(&scan.path, &dir) {
                                    self.status = e.message;
                                } else {
                                    self.reload_scans();
                                }
                            }
                        }
                    });
                }
            }
            match &self.preview {
                Some(doc) if doc.error.is_some() => {
                    cols[1].colored_label(
                        Color32::from_rgb(160, 40, 40),
                        doc.error.clone().unwrap_or_default(),
                    );
                }
                Some(doc) if !doc.pages.is_empty() => {
                    let page_count = doc.pages.len();
                    cols[1].horizontal(|ui| {
                        if ui.button("上一頁").clicked() && self.preview_page > 0 {
                            self.preview_page -= 1;
                            self.preview_tex = None;
                        }
                        ui.label(format!("第 {} / {} 頁", self.preview_page + 1, page_count));
                        if ui.button("下一頁").clicked() && self.preview_page + 1 < page_count {
                            self.preview_page += 1;
                            self.preview_tex = None;
                        }
                    });
                    if self.preview_tex.is_none() {
                        if let Some(page) = doc.pages.get(self.preview_page) {
                            let image = ColorImage::from_rgba_unmultiplied(
                                [page.width as usize, page.height as usize],
                                &page.rgba,
                            );
                            self.preview_tex = Some(ctx.load_texture(
                                "preview",
                                image,
                                TextureOptions::LINEAR,
                            ));
                        }
                    }
                    if let Some(tex) = &self.preview_tex {
                        cols[1].image((tex.id(), tex.size_vec2()));
                    }
                }
                Some(_) => {
                    cols[1].label("沒有可顯示的預覽。");
                }
                None if self.selected.is_some() => {
                    cols[1].label("正在產生預覽…");
                }
                None => {
                    cols[1].label("請選擇一個掃描檔。");
                }
            }
        });
    }

    fn ui_receive(&mut self, ui: &mut egui::Ui) {
        ui.heading("接收設定");
        ui.label("SMB 是主要方式，使用 Windows 內建檔案共用。建立或復原共用時才需要系統管理員權限。");
        ui.label("使用者名稱和密碼都可以自己輸入。也可以按「產生密碼」，再按「顯示密碼」核對剛才輸入的內容。");
        ui.label("第一次使用時，共用名稱預設 SCAN，帳戶預設 scanner，密碼已先填好。三種接收方式先用同一組，之後可以各自修改。也可以按「產生密碼」。");
        ui.label("若 scanner 已經是這台電腦上的帳戶，StF 不會更改它的密碼。可以改名，或選擇使用這個帳戶並輸入原本的密碼。");
        ui.separator();
        if self.reuse_mode {
            ui.colored_label(
                Color32::from_rgb(20, 90, 40),
                "使用電腦原有的共用。StF 不會更改這個共用、資料夾權限、帳戶或密碼。",
            );
        }
        if !self.share_prompt.is_empty() {
            ui.label(&self.share_prompt);
        }
        if matches!(
            stf::shares::choose_share(&self.existing_shares),
            stf::shares::ShareChoice::Several(_)
        ) && !self.cfg.smb_ready
        {
            ui.label("這台電腦有多個共用，請選擇要沿用的一個：");
            let shares = self.existing_shares.clone();
            for share in shares {
                if ui
                    .button(format!("{}  {}", share.name, share.path))
                    .clicked()
                {
                    self.apply_existing_share(&share);
                }
            }
        }
        ui.separator();
        ui.label("SMB");
        ui.horizontal(|ui| {
            ui.label("共用名稱");
            ui.text_edit_singleline(&mut self.cfg.smb_share);
            ui.label("專用帳戶");
            ui.text_edit_singleline(&mut self.cfg.smb_user);
        });
        password_row(
            ui,
            "密碼",
            &mut self.smb_password_edit,
            &mut self.show_smb_password,
            "產生密碼",
        );
        if self.existing_account {
            ui.label("這個帳戶已經存在。請輸入它原本的密碼，或改用另一個名稱。");
            if ui.button("使用這個帳戶並輸入原密碼").clicked() {
                self.adopt_existing();
            }
        }
        ui.horizontal(|ui| {
            if self.reuse_mode {
                if ui.button("沿用原有共用").clicked() {
                    self.adopt_existing();
                }
            } else if ui.button("建立 SMB 共用").clicked() {
                self.setup_smb();
            }
            if ui.button("復原 SMB 設定").clicked() {
                self.undo_smb();
            }
            if ui.button("重新讀取共用").clicked() {
                self.refresh_shares();
            }
        });

        ui.separator();
        ui.checkbox(&mut self.cfg.sftp_enabled, "啟用 SFTP（較新的 Fuji 機型可用）");
        ui.horizontal(|ui| {
            ui.label("連接埠");
            ui.add(egui::DragValue::new(&mut self.cfg.sftp_port).range(1..=65535));
            ui.label("使用者");
            ui.text_edit_singleline(&mut self.cfg.sftp_user);
        });
        password_row(
            ui,
            "密碼",
            &mut self.sftp_password_edit,
            &mut self.show_sftp_password,
            "產生 SFTP 密碼",
        );
        ui.checkbox(
            &mut self.cfg.sftp_legacy_algorithms,
            "允許舊型 SSH 演算法（預設關閉。只在舊影印機無法連線時才開啟）",
        );
        if self.cfg.sftp_legacy_algorithms {
            ui.colored_label(
                Color32::from_rgb(140, 80, 20),
                "舊演算法比較不安全，確認舊機需要後再使用。",
            );
        }

        ui.separator();
        ui.checkbox(
            &mut self.cfg.ftp_enabled,
            "啟用 FTP（預設關閉。FTP 沒有加密，只作為舊影印機的備援）",
        );
        ui.horizontal(|ui| {
            ui.label("連接埠");
            ui.add(egui::DragValue::new(&mut self.cfg.ftp_port).range(1..=65535));
            ui.label("使用者");
            ui.text_edit_singleline(&mut self.cfg.ftp_user);
        });
        password_row(
            ui,
            "密碼",
            &mut self.ftp_password_edit,
            &mut self.show_ftp_password,
            "產生 FTP 密碼",
        );
        ui.label(format!(
            "FTP 被動模式連接埠：{} 到 {}",
            self.cfg.ftp_pasv_start, self.cfg.ftp_pasv_end
        ));

        ui.separator();
        ui.heading("開機與連線檢查");
        ui.checkbox(
            &mut self.cfg.start_with_windows,
            "開機時自動啟動（啟動後直接縮到系統匣，並用已儲存的設定開始接收，不會跳出系統管理員詢問）",
        );
        ui.label("若這個資料夾被移動，下次開啟 StF 時會自動改正開機啟動的位置。取消勾選並儲存後，開機啟動會移除。");
        ui.checkbox(&mut self.cfg.minimize_to_tray, "關閉視窗時縮到系統匣並繼續接收");
        ui.checkbox(
            &mut self.cfg.interval_check_enabled,
            "另外每隔一段時間再檢查一次（預設關閉）",
        );
        if self.cfg.interval_check_enabled {
            ui.horizontal(|ui| {
                ui.label("間隔（分鐘）");
                ui.add(egui::DragValue::new(&mut self.cfg.interval_check_minutes).range(1..=120));
            });
        }
        ui.label("平常會在啟動時檢查一次，並在網路接上、拔掉、IP 改變或電腦從睡眠醒來時再檢查。也可以到「連線檢查」按「立即檢查」。");
        if ui.button("儲存並套用").clicked() {
            self.save_and_apply();
        }
    }

    fn refresh_shares(&mut self) {
        self.existing_shares = stf::shares::list_user_shares();
        self.existing_account = stf::smb::user_exists(&self.cfg.smb_user)
            && !stf::smb::load_state()
                .map(|state| state.created_user && state.user.eq_ignore_ascii_case(&self.cfg.smb_user))
                .unwrap_or(false);
        if self.cfg.smb_ready {
            self.reuse_mode = stf::smb::load_state().map(|s| s.reused).unwrap_or(false);
            return;
        }
        match stf::shares::choose_share(&self.existing_shares) {
            stf::shares::ShareChoice::Named(share) => {
                self.share_prompt = format!("找到原有的共用 {}。", share.name);
                self.apply_existing_share(&share);
            }
            stf::shares::ShareChoice::Only(share) => {
                self.share_prompt = format!("找到一個原有的共用 {}。", share.name);
                self.apply_existing_share(&share);
            }
            stf::shares::ShareChoice::Several(_) => {
                self.reuse_mode = false;
                self.share_prompt = "有多個共用，請先選擇，程式不會自行猜測。".into();
            }
            stf::shares::ShareChoice::None => {
                self.reuse_mode = false;
                self.share_prompt = "沒有可沿用的共用，將使用預設值新建。".into();
            }
        }
    }

    fn apply_existing_share(&mut self, share: &stf::shares::ExistingShare) {
        self.reuse_mode = true;
        self.cfg.smb_share = share.name.clone();
        self.cfg.scan_folder = share.path.clone().into();
        if let Some(account) = share.writers.first() {
            let short = account.rsplit('\\').next().unwrap_or(account);
            self.cfg.smb_user = short.to_string();
        }
        // The default password is not treated as the existing account's password.
        self.smb_password_edit.clear();
        self.existing_account = true;
        self.reload_scans();
    }

    fn adopt_existing(&mut self) {
        match stf::shares::adopt_share(
            &self.cfg.smb_share,
            &self.cfg.smb_user,
            &self.smb_password_edit,
        ) {
            Ok(share) => {
                self.cfg.scan_folder = share.path.into();
                let _ = self.cfg.set_smb_password(&self.smb_password_edit);
                self.cfg.smb_ready = true;
                self.cfg.remember_setup_address();
                let _ = self.cfg.save();
                self.status = "已沿用電腦原有的共用。".into();
                self.hub.last_error.clear();
                self.reuse_mode = true;
            }
            Err(e) => self.hub.last_error = e.message,
        }
    }

    fn setup_smb(&mut self) {
        if stf::smb::user_exists(&self.cfg.smb_user)
            && !stf::smb::load_state()
                .map(|state| {
                    state.created_user && state.user.eq_ignore_ascii_case(&self.cfg.smb_user)
                })
                .unwrap_or(false)
        {
            self.existing_account = true;
            self.hub.last_error = format!(
                "「{}」已經是這台電腦上的帳戶。StF 不會更改既有帳戶的密碼。請改名，或按「使用這個帳戶並輸入原密碼」。",
                self.cfg.smb_user
            );
            return;
        }
        if let Err(e) = stf::credentials::validate_username(
            stf::credentials::AccountKind::Smb,
            &self.cfg.smb_user,
        ) {
            self.hub.last_error = e.message;
            return;
        }
        if let Err(e) = stf::credentials::validate_password(
            stf::credentials::AccountKind::Smb,
            &self.smb_password_edit,
        ) {
            self.hub.last_error = e.message;
            return;
        }
        if let Err(e) = self.cfg.set_smb_password(&self.smb_password_edit) {
            self.hub.last_error = e.message;
            return;
        }
        let _ = self.cfg.save();
        if !smb::is_admin() {
            let args = vec!["--elevated-smb-setup".into()];
            match smb::request_elevation(&args) {
                Ok(()) => self.status = "已開啟系統管理員視窗，請在該視窗完成 SMB 設定。".into(),
                Err(e) => self.hub.last_error = e.message,
            }
            return;
        }
        match smb::setup_share(
            &self.cfg.scan_folder,
            &self.cfg.smb_share,
            &self.cfg.smb_user,
            &self.smb_password_edit,
        ) {
            Ok(_) => {
                self.cfg.smb_ready = true;
                self.cfg.remember_setup_address();
                let _ = self.cfg.save();
                self.status = "SMB 共用已建立。".into();
                self.hub.last_error.clear();
            }
            Err(e) => self.hub.last_error = e.message,
        }
    }

    fn undo_smb(&mut self) {
        if !smb::is_admin() {
            let args = vec!["--elevated-smb-undo".into()];
            match smb::request_elevation(&args) {
                Ok(()) => self.status = "已開啟系統管理員視窗，請在該視窗完成復原。".into(),
                Err(e) => self.hub.last_error = e.message,
            }
            return;
        }
        match smb::undo_share() {
            Ok(()) => {
                self.cfg.smb_ready = false;
                let _ = self.cfg.save();
                self.status = "已復原 StF 建立的 SMB 共用、帳戶與防火牆規則。".into();
            }
            Err(e) => self.hub.last_error = e.message,
        }
    }

    fn save_and_apply(&mut self) {
        if self.cfg.sftp_enabled {
            if let Err(e) = stf::credentials::validate_username(
                stf::credentials::AccountKind::Sftp,
                &self.cfg.sftp_user,
            ) {
                self.hub.last_error = e.message;
                return;
            }
        }
        if self.cfg.ftp_enabled {
            if let Err(e) = stf::credentials::validate_username(
                stf::credentials::AccountKind::Ftp,
                &self.cfg.ftp_user,
            ) {
                self.hub.last_error = e.message;
                return;
            }
        }
        if !self.sftp_password_edit.is_empty() {
            if let Err(e) = stf::credentials::validate_password(
                stf::credentials::AccountKind::Sftp,
                &self.sftp_password_edit,
            ) {
                self.hub.last_error = e.message;
                return;
            }
            let _ = self.cfg.set_sftp_password(&self.sftp_password_edit);
        }
        if !self.ftp_password_edit.is_empty() {
            if let Err(e) = stf::credentials::validate_password(
                stf::credentials::AccountKind::Ftp,
                &self.ftp_password_edit,
            ) {
                self.hub.last_error = e.message;
                return;
            }
            let _ = self.cfg.set_ftp_password(&self.ftp_password_edit);
        }
        if self.cfg.sftp_enabled && self.cfg.sftp_password().unwrap_or_default().is_empty() {
            self.hub.last_error = "啟用 SFTP 前請先設定密碼。".into();
            return;
        }
        if self.cfg.ftp_enabled && self.cfg.ftp_password().unwrap_or_default().is_empty() {
            self.hub.last_error = "啟用 FTP 前請先設定密碼。".into();
            return;
        }
        let _ = stf::autostart::sync_with_setting(self.cfg.start_with_windows);
        if self.cfg.setup_ip.is_empty() {
            self.cfg.remember_setup_address();
        }
        let _ = self.cfg.save();
        self.hub.apply(&self.cfg);
        if self.hub.last_error.is_empty() {
            self.status = "設定已套用。".into();
        }
    }

    fn ui_setup(&mut self, ui: &mut egui::Ui, brand: Brand) {
        let pc = netinfo::computer_name();
        let ip = netinfo::primary_ipv4();
        let hide = std::env::var("STF_CI_SCREENSHOTS").is_ok();
        let smb_pass = if hide {
            String::new()
        } else if self.smb_password_edit.is_empty() {
            self.cfg.smb_password().unwrap_or_default()
        } else {
            self.smb_password_edit.clone()
        };
        let sftp_pass = if hide {
            String::new()
        } else if self.sftp_password_edit.is_empty() {
            self.cfg.sftp_password().unwrap_or_default()
        } else {
            self.sftp_password_edit.clone()
        };
        let ftp_pass = if hide {
            String::new()
        } else if self.ftp_password_edit.is_empty() {
            self.cfg.ftp_password().unwrap_or_default()
        } else {
            self.ftp_password_edit.clone()
        };
        if self.reuse_mode || stf::smb::load_state().map(|s| s.reused).unwrap_or(false) {
            ui.colored_label(
                Color32::from_rgb(20, 90, 40),
                "使用電腦原有的共用。",
            );
        }
        match brand {
            Brand::Ricoh => {
                ui.heading("Ricoh 影印機要填的資料");
                ui.label("依據 Ricoh IM C 系列使用說明：Scan to Folder 可使用 SMB 與 FTP。請把下面資料填進影印機。若電腦名稱或 IP 改變，連線檢查會顯示新的路徑與使用者名稱。");
                ui.label("說明中的欄位名稱：Path、Login User Name、Login Password；FTP 另有 Server Name、Port Number。");
                copy_row(ui, "電腦名稱", &pc);
                copy_row(ui, "電腦 IP", &ip);
                copy_row(ui, "SMB Path", &format!("\\\\{}\\{}", pc, self.cfg.smb_share));
                copy_row(ui, "SMB Path（用 IP）", &format!("\\\\{}\\{}", ip, self.cfg.smb_share));
                copy_row(ui, "SMB 使用者", &format!("{}\\{}", pc, self.cfg.smb_user));
                copy_row(ui, "SMB 密碼", &password_for_display(&smb_pass, hide));
                copy_row(ui, "FTP Server Name", &ip);
                copy_row(ui, "FTP Port Number", &self.cfg.ftp_port.to_string());
                copy_row(ui, "FTP Path", "/");
                copy_row(ui, "FTP 使用者", &self.cfg.ftp_user);
                copy_row(ui, "FTP 密碼", &password_for_display(&ftp_pass, hide));
            }
            Brand::Sharp => {
                ui.heading("Sharp 影印機要填的資料");
                ui.label("依據 Sharp BP 系列網頁說明：Network Folder 與 FTP。未找到 SFTP 的原廠說明，因此不列出 SFTP。");
                ui.label("說明中的欄位名稱：Network Folder Path、Hostname or IP Address、Port Number、Directory、User Name、Password。");
                copy_row(ui, "電腦名稱", &pc);
                copy_row(ui, "電腦 IP", &ip);
                copy_row(
                    ui,
                    "Network Folder Path",
                    &format!("\\\\{}\\{}\\", pc, self.cfg.smb_share),
                );
                copy_row(ui, "SMB User Name", &self.cfg.smb_user);
                copy_row(ui, "SMB Password", &password_for_display(&smb_pass, hide));
                copy_row(ui, "FTP Hostname or IP Address", &ip);
                copy_row(ui, "FTP Port Number", &self.cfg.ftp_port.to_string());
                copy_row(ui, "FTP Directory", "/");
                copy_row(ui, "FTP User Name", &self.cfg.ftp_user);
                copy_row(ui, "FTP Password", &password_for_display(&ftp_pass, hide));
                ui.label("若使用 FTP，請在影印機開啟被動模式（說明中的 Use PASV mode）。");
            }
            Brand::Fuji => {
                ui.heading("Fuji 影印機要填的資料");
                ui.label("依據 FUJIFILM Apeos 使用說明：SMB、FTP，以及支援的機型可使用 SFTP。ApeosPort-V 僅 SMB 與 FTP。");
                ui.label("說明中的欄位名稱：Server、Share Name、Port Number、Save Location、User Name、Password。");
                copy_row(ui, "電腦名稱", &pc);
                copy_row(ui, "電腦 IP / Server", &ip);
                copy_row(ui, "SMB Share Name", &self.cfg.smb_share);
                copy_row(ui, "SMB Port Number", "445");
                copy_row(ui, "SMB User Name", &format!("{}\\{}", pc, self.cfg.smb_user));
                copy_row(ui, "SMB Password", &password_for_display(&smb_pass, hide));
                copy_row(ui, "SFTP Port Number", &self.cfg.sftp_port.to_string());
                copy_row(ui, "SFTP Save Location", "/");
                copy_row(ui, "SFTP User Name", &self.cfg.sftp_user);
                copy_row(ui, "SFTP Password", &password_for_display(&sftp_pass, hide));
                copy_row(ui, "FTP Port Number", &self.cfg.ftp_port.to_string());
                copy_row(ui, "FTP Save Location", "/");
                copy_row(ui, "FTP User Name", &self.cfg.ftp_user);
                copy_row(ui, "FTP Password", &password_for_display(&ftp_pass, hide));
            }
        }
        if smb_pass.is_empty() {
            ui.colored_label(
                Color32::from_rgb(140, 80, 20),
                "尚未設定 SMB 密碼。請先到「接收設定」建立共用。",
            );
        }
    }

    fn poll_health(&mut self, ctx: &egui::Context) {
        if self.last_watch.elapsed() >= Duration::from_secs(2) {
            self.hub.watch_servers(&self.cfg);
            self.last_watch = Instant::now();
        }
        if let Some(rx) = &self.health_rx {
            if let Ok(snap) = rx.try_recv() {
                self.health = Some(snap);
                self.health_busy = false;
                self.health_rx = None;
                ctx.request_repaint();
            }
        }
        if let Some(started) = self.startup_check_at {
            if !self.health_busy && started.elapsed() >= Duration::from_millis(300) {
                self.startup_check_at = None;
                self.begin_check("startup", true);
            }
        }
        if !self.health_busy && health::take_coalesced_change(Duration::from_secs(2)) {
            self.begin_check("network", false);
        }
        if let Some(period) = health::interval_period(&self.cfg) {
            if !self.health_busy && self.last_interval.elapsed() >= period {
                self.begin_check("interval", false);
                self.last_interval = Instant::now();
            }
        }
        if let Ok(path) = std::env::var("STF_CHECK_NOW_FILE") {
            let path = PathBuf::from(path);
            if path.exists() && !self.health_busy {
                let _ = std::fs::remove_file(&path);
                self.begin_check("manual", false);
            }
        }
    }

    fn begin_check(&mut self, reason: &str, wait_for_network: bool) {
        if self.health_busy {
            return;
        }
        self.health_busy = true;
        let cfg = self.cfg.clone();
        let reason = reason.to_string();
        let (tx, rx) = mpsc::channel();
        self.health_rx = Some(rx);
        // The check itself runs here only to read current service flags, then the slow probes run off the UI thread.
        let sftp_running = self.hub.sftp_running;
        let ftp_running = self.hub.ftp_running;
        std::thread::spawn(move || {
            if wait_for_network {
                health::wait_for_network(health::startup_wait());
            }
            let mut hub = ServiceHub::default();
            hub.sftp_running = sftp_running;
            hub.ftp_running = ftp_running;
            let mut memory = HealthMemory::default();
            // Notifications are decided from the saved status file so a background thread can compare with the last result.
            if let Some(prev) = health::load_status() {
                memory.primed = true;
                if !prev.local_network {
                    memory.offline.insert("pc-network".into());
                }
                for copier in prev.copiers {
                    if !copier.online {
                        memory.offline.insert(format!("copier:{}", copier.id));
                    }
                    if !copier.last_seen.is_empty() {
                        memory.last_seen.push((copier.id, copier.last_seen));
                    }
                }
            }
            let snap = health::run_check(&cfg, &hub, &reason, &mut memory);
            let _ = tx.send(snap);
        });
    }

    fn ui_health(&mut self, ui: &mut egui::Ui) {
        ui.heading("連線檢查");
        ui.label("啟動時會檢查一次。網路接上、拔掉、IP 改變，或電腦從睡眠醒來時，會再檢查一次。");
        ui.label("定期檢查預設關閉。檢查只在區域網路內進行，不會連到網際網路。");
        if ui.button("立即檢查").clicked() {
            self.begin_check("manual", false);
        }
        if self.health_busy {
            ui.label("正在檢查…");
        }
        if let Some(snap) = self.health.clone() {
            ui.separator();
            ui.label(format!("上次檢查：{}（{}）", snap.checked_at, reason_label(&snap.reason)));
            ui.label(&snap.summary);
            ui.label(format!(
                "區域網路：{}",
                if snap.local_network { "正常" } else { "沒有可用連線" }
            ));
            ui.label(format!("目前 IP：{}", snap.current_ip));
            ui.label(format!("目前電腦名稱：{}", snap.current_computer));
            if snap.ip_changed || snap.computer_changed {
                ui.colored_label(
                    Color32::from_rgb(140, 80, 20),
                    "電腦名稱或 IP 已改變。請把下面的新資料填回影印機通訊錄。",
                );
                let pc = snap.current_computer.clone();
                let ip = snap.current_ip.clone();
                copy_row(ui, "新的 SMB 路徑", &format!("\\\\{}\\{}", pc, self.cfg.smb_share));
                copy_row(ui, "新的 SMB 路徑（用 IP）", &format!("\\\\{}\\{}", ip, self.cfg.smb_share));
                copy_row(ui, "新的 SMB 使用者", &format!("{}\\{}", pc, self.cfg.smb_user));
                copy_row(ui, "新的電腦 IP", &ip);
            }
            if let Some(ok) = snap.smb_share_ok {
                ui.label(format!("SMB 共用：{}", if ok { "存在" } else { "不存在" }));
            }
            ui.label(format!(
                "檔案共用服務：{}",
                if snap.lanman_running { "執行中" } else { "未執行" }
            ));
            if snap.smb_share_ok == Some(false) || (self.cfg.smb_ready && !snap.lanman_running) {
                if ui.button("到接收設定處理 SMB").clicked() {
                    self.page = Page::Receive;
                }
            }
            if let Some(ok) = snap.sftp_ok {
                ui.label(format!("SFTP：{}", if ok { "接受連線中" } else { "沒有接受連線" }));
            }
            if let Some(ok) = snap.ftp_ok {
                ui.label(format!("FTP：{}", if ok { "接受連線中" } else { "沒有接受連線" }));
            }
            ui.separator();
            ui.label("影印機");
            for copier in &snap.copiers {
                let state = if copier.online { "連線中" } else { "離線" };
                let seen = if copier.last_seen.is_empty() {
                    "尚未看到".to_string()
                } else {
                    format!("上次看到 {}", copier.last_seen)
                };
                ui.label(format!(
                    "{}（{}，{}）{}，{}",
                    copier.name, copier.brand, copier.ip, state, seen
                ));
            }
        } else {
            ui.label("尚未完成第一次檢查。");
        }

        ui.separator();
        ui.label("加入要監看的影印機。檢查只會連到網頁或列印佇列常用連接埠，不會送出列印資料。");
        ui.horizontal(|ui| {
            ui.label("名稱");
            ui.text_edit_singleline(&mut self.copier_name);
            ui.label("廠牌");
            egui::ComboBox::from_id_salt("copier-brand")
                .selected_text(&self.copier_brand)
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.copier_brand, "Ricoh".into(), "Ricoh");
                    ui.selectable_value(&mut self.copier_brand, "Sharp".into(), "Sharp");
                    ui.selectable_value(&mut self.copier_brand, "Fuji".into(), "Fuji");
                });
            ui.label("IP");
            ui.text_edit_singleline(&mut self.copier_ip);
            if ui.button("加入").clicked() {
                let ip = self.copier_ip.trim().to_string();
                let name = self.copier_name.trim().to_string();
                if name.is_empty() || ip.parse::<std::net::Ipv4Addr>().is_err() {
                    self.hub.last_error = "請輸入影印機名稱與正確的 IP。".into();
                } else {
                    self.cfg.copiers.push(CopierEntry {
                        id: health::new_copier_id(),
                        name,
                        brand: self.copier_brand.clone(),
                        ip,
                    });
                    let _ = self.cfg.save();
                    self.copier_name.clear();
                    self.copier_ip.clear();
                }
            }
        });
        let mut remove = None;
        for (i, copier) in self.cfg.copiers.iter().enumerate() {
            ui.horizontal(|ui| {
                ui.label(format!("{}  {}  {}", copier.name, copier.brand, copier.ip));
                if ui.button("移除").clicked() {
                    remove = Some(i);
                }
            });
        }
        if let Some(i) = remove {
            self.cfg.copiers.remove(i);
            let _ = self.cfg.save();
        }
    }

    fn ui_help(&mut self, ui: &mut egui::Ui) {
        ui.heading("使用說明");
        ui.label("1. 選擇掃描資料夾。");
        ui.label("2. 在「接收設定」建立 SMB 共用。這是主要方式。");
        ui.label("3. 到各廠牌設定頁，把資料填進影印機通訊錄。");
        ui.label("4. 掃描完成且檔案傳完後，清單會自動出現新檔。");
        ui.label("5. FTP 預設關閉，因為沒有加密。");
        ui.label("6. 刪除的檔案會進入資源回收筒。");
        ui.label("詳細步驟請看壓縮檔裡的「使用說明.txt」。");
    }
}

fn password_row(
    ui: &mut egui::Ui,
    label: &str,
    password: &mut String,
    show: &mut bool,
    generate_label: &str,
) {
    ui.horizontal(|ui| {
        ui.label(label);
        ui.add(egui::TextEdit::singleline(password).password(!*show));
        ui.checkbox(show, "顯示密碼");
        if ui.button(generate_label).clicked() {
            *password = secrets::generate_password();
            *show = true;
        }
    });
}

fn password_for_display(password: &str, hide: bool) -> String {
    if hide {
        "（畫面截圖不顯示密碼）".into()
    } else if password.is_empty() {
        String::new()
    } else {
        password.to_string()
    }
}

fn reason_label(reason: &str) -> &'static str {
    match reason {
        "startup" => "啟動時",
        "network" => "網路變更",
        "manual" => "立即檢查",
        "interval" => "定期檢查",
        _ => "檢查",
    }
}

fn copy_row(ui: &mut egui::Ui, label: &str, value: &str) {
    ui.horizontal(|ui| {
        ui.label(format!("{label}："));
        ui.monospace(if value.is_empty() { "（尚未設定）" } else { value });
        if ui.button("複製").clicked() {
            ui.output_mut(|o| o.copied_text = value.to_string());
            if let Ok(mut clip) = arboard::Clipboard::new() {
                let _ = clip.set_text(value.to_string());
            }
        }
    });
}

fn install_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    fonts.font_data.insert(
        "noto_tc".into(),
        egui::FontData::from_static(include_bytes!("../assets/NotoSansTC-Regular.otf")).into(),
    );
    fonts
        .families
        .entry(egui::FontFamily::Proportional)
        .or_default()
        .insert(0, "noto_tc".into());
    fonts
        .families
        .entry(egui::FontFamily::Monospace)
        .or_default()
        .insert(0, "noto_tc".into());
    ctx.set_fonts(fonts);
}

fn create_tray() -> Option<tray_icon::TrayIcon> {
    let menu = tray_icon::menu::Menu::new();
    let show = tray_icon::menu::MenuItem::with_id("show", "顯示 StF", true, None);
    let quit = tray_icon::menu::MenuItem::with_id("quit", "結束", true, None);
    let _ = menu.append(&show);
    let _ = menu.append(&quit);
    let icon = tray_icon::Icon::from_rgba(icon_rgba(), 16, 16).ok()?;
    tray_icon::TrayIconBuilder::new()
        .with_menu(Box::new(menu))
        .with_tooltip("StF 掃描到資料夾")
        .with_icon(icon)
        .build()
        .ok()
}

fn icon_rgba() -> Vec<u8> {
    let mut px = vec![0u8; 16 * 16 * 4];
    for y in 0..16 {
        for x in 0..16 {
            let i = (y * 16 + x) * 4;
            px[i] = 30;
            px[i + 1] = 90;
            px[i + 2] = 150;
            px[i + 3] = 255;
        }
    }
    px
}

pub fn run_gui(cfg: AppConfig, start_hidden: bool, instance: InstanceGuard) -> eframe::Result<()> {
    let mut viewport = egui::ViewportBuilder::default()
        .with_inner_size([1180.0, 760.0])
        .with_title("StF 掃描到資料夾");
    if start_hidden {
        viewport = viewport.with_visible(false);
    }
    let options = eframe::NativeOptions {
        viewport,
        renderer: eframe::Renderer::Wgpu,
        hardware_acceleration: eframe::HardwareAcceleration::Preferred,
        ..Default::default()
    };
    eframe::run_native(
        "StF 掃描到資料夾",
        options,
        Box::new(move |cc| Ok(Box::new(StfApp::new(cc, cfg, Some(instance), start_hidden)))),
    )
}
