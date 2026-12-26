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
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

static MAIN_HWND: AtomicIsize = AtomicIsize::new(0);
static UI_CTX: OnceLock<egui::Context> = OnceLock::new();
static QUITTING: AtomicBool = AtomicBool::new(false);
static TRAY_READY: AtomicBool = AtomicBool::new(false);

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Main,
    Receive,
    SetupRicoh,
    SetupSharp,
    SetupFuji,
    Health,
    Pdf,
    Help,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum FitMode {
    Page,
    Width,
    Manual,
}

pub struct StfApp {
    cfg: AppConfig,
    hub: Arc<Mutex<ServiceHub>>,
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
    drives: Vec<stf::drives::DriveInfo>,
    drive_letter: char,
    proposed_folder: Option<PathBuf>,
    confirm_retarget: bool,
    fit_mode: FitMode,
    preview_zoom: f32,
    preview_edge: u32,
    last_theme_check: Instant,
    pdf_files: Vec<PathBuf>,
    pdf_range: String,
    pdf_rotate: i64,
    pdf_format: String,
    pdf_start: u32,
    pdf_position: String,
    pdf_margin: f32,
    pdf_font: f32,
    pdf_threshold: u8,
    pdf_dpi: u32,
    pdf_pure: bool,
    pdf_page_size: u8,
    pdf_compress: u8,
    pdf_export_png: bool,
    pdf_export_dpi: u32,
    pdf_order: Vec<u32>,
    pdf_mark_text: String,
    pdf_mark_image: Option<PathBuf>,
    pdf_mark_scale: f32,
    pdf_mark_opacity: f32,
    pdf_mark_angle: f32,
    pdf_stamp_path: Option<PathBuf>,
    pdf_password: String,
    pdf_password2: String,
    pdf_status: String,
    pdf_busy: bool,
    pdf_cancel: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
    pdf_rx: Option<Receiver<String>>,
    shortcut_conflict: bool,
    printer_note: String,
    ricoh_admin_user: String,
    ricoh_admin_password: String,
    ricoh_show_password: bool,
    ricoh_entries: Vec<stf::ricoh::RicohEntry>,
    ricoh_selected: Option<u32>,
    ricoh_add_new: bool,
    ricoh_new_name: String,
    ricoh_status: String,
    ricoh_busy: bool,
    ricoh_rx: Option<Receiver<Result<RicohJob, String>>>,
    adapters: Vec<stf::netcfg::AdapterInfo>,
    adapter_name: String,
    net_ip: String,
    net_mask: String,
    net_gateway: String,
    net_dns1: String,
    net_dns2: String,
    net_confirm: bool,
    net_summary: String,
    smb1_status: String,
    receive_notice: String,
    receive_notice_ok: bool,
    elevated_rx: Option<Receiver<stf::elevate::ElevatedResult>>,
}

enum RicohJob {
    Listed(Vec<stf::ricoh::RicohEntry>),
    Wrote(String),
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
        if let Ok(scale) = std::env::var("STF_UI_SCALE") {
            if let Ok(scale) = scale.parse::<f32>() {
                cc.egui_ctx.set_pixels_per_point(scale.clamp(1.0, 2.0));
            }
        }
        let fresh = !stf::paths::config_path().exists();
        let fill_smb = fresh && cfg.smb_password_blob.is_empty();
        let fill_sftp = fresh && cfg.sftp_password_blob.is_empty();
        let fill_ftp = fresh && cfg.ftp_password_blob.is_empty();
        let mut hub = ServiceHub::default();
        hub.apply(&cfg);
        let hub = Arc::new(Mutex::new(hub));
        start_hidden_workers(hub.clone());
        let _ = UI_CTX.set(cc.egui_ctx.clone());
        let tray = if std::env::var("STF_CI_SCREENSHOTS").is_ok() || std::env::var("STF_SHOT_HOLD").is_ok() {
            None
        } else {
            create_tray()
        };
        TRAY_READY.store(tray.is_some(), Ordering::SeqCst);
        install_tray_handlers();
        if start_hidden && tray.is_some() {
            cc.egui_ctx
                .send_viewport_cmd(egui::ViewportCommand::Visible(false));
        } else if start_hidden {
            cc.egui_ctx
                .send_viewport_cmd(egui::ViewportCommand::Minimized(true));
        }
        let page = match std::env::var("STF_UI_PAGE").ok().as_deref() {
            Some("receive") => Page::Receive,
            Some("setup-ricoh") => Page::SetupRicoh,
            Some("setup-sharp") => Page::SetupSharp,
            Some("setup-fuji") => Page::SetupFuji,
            Some("health") => Page::Health,
            Some("pdf") => Page::Pdf,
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
            tray,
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
            drives: stf::drives::list_fixed_drives(),
            drive_letter: stf::drives::default_letter(
                &stf::drives::list_drives(),
                stf::drives::system_letter(),
            )
            .unwrap_or('C'),
            proposed_folder: None,
            confirm_retarget: false,
            fit_mode: FitMode::Page,
            preview_zoom: 1.0,
            preview_edge: 1200,
            last_theme_check: Instant::now() - Duration::from_secs(2),
            pdf_files: Vec::new(),
            pdf_range: String::new(),
            pdf_rotate: 90,
            pdf_format: "第{n}頁".into(),
            pdf_start: 1,
            pdf_position: "bottom-center".into(),
            pdf_margin: 24.0,
            pdf_font: 14.0,
            pdf_threshold: 128,
            pdf_dpi: 200,
            pdf_pure: true,
            pdf_page_size: 0,
            pdf_compress: 1,
            pdf_export_png: true,
            pdf_export_dpi: 200,
            pdf_order: Vec::new(),
            pdf_mark_text: "內部文件".into(),
            pdf_mark_image: None,
            pdf_mark_scale: 1.0,
            pdf_mark_opacity: 0.35,
            pdf_mark_angle: 30.0,
            pdf_stamp_path: None,
            pdf_password: String::new(),
            pdf_password2: String::new(),
            pdf_status: String::new(),
            pdf_busy: false,
            pdf_cancel: None,
            pdf_rx: None,
            shortcut_conflict: false,
            printer_note: String::new(),
            ricoh_admin_user: "admin".into(),
            ricoh_admin_password: String::new(),
            ricoh_show_password: false,
            ricoh_entries: Vec::new(),
            ricoh_selected: None,
            ricoh_add_new: false,
            ricoh_new_name: "掃描到資料夾".into(),
            ricoh_status: String::new(),
            ricoh_busy: false,
            ricoh_rx: None,
            adapters: Vec::new(),
            adapter_name: String::new(),
            net_ip: String::new(),
            net_mask: String::new(),
            net_gateway: String::new(),
            net_dns1: String::new(),
            net_dns2: String::new(),
            net_confirm: false,
            net_summary: String::new(),
            smb1_status: "尚未檢查".into(),
            receive_notice: String::new(),
            receive_notice_ok: true,
            elevated_rx: None,
        };
        app.refresh_shares();
        app.reload_scans();
        if std::env::var("STF_UI_PAGE").ok().as_deref() == Some("preview") {
            if let Some(index) = app.scans.iter().position(|scan| scan.name == "範例掃描-合約.pdf") {
                app.selected = Some(index);
                app.rename_edit = app.scans[index].name.clone();
                let path = app.scans[index].path.clone();
                app.request_preview(path);
            }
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
            if let Ok(dir) = std::env::var("STF_DATA_DIR") {
                let _ = std::fs::write(
                    PathBuf::from(dir).join("hidden-arrival.txt"),
                    format!("{}", ready.len()),
                );
            }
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
        let edge = self.preview_edge;
        std::thread::spawn(move || {
            let render_path = path.clone();
            let doc = std::panic::catch_unwind(move || preview::render_file(&render_path, edge)).unwrap_or(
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
        if shots.waiting && shots.frames > 90 {
            eprintln!("截圖沒有完成：視窗沒有交出畫面。");
            self.quitting = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }
        if std::env::var("STF_SHOT_REUSE").ok().as_deref() == Some("1") {
            self.page = Page::Receive;
        }
        if let Ok(one) = std::env::var("STF_SHOT_ONE") {
            self.page = match std::env::var("STF_UI_PAGE").ok().as_deref() {
                Some("receive") => Page::Receive,
                Some("pdf") => Page::Pdf,
                _ => Page::Main,
            };
            if shots.frames > 18 && !shots.waiting {
                shots.waiting = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot);
            }
            if shots.waiting {
                let image = ctx.input(|i| {
                    i.events.iter().find_map(|event| match event {
                        egui::Event::Screenshot { image, .. } => Some(image.clone()),
                        _ => None,
                    })
                });
                if let Some(image) = image {
                    let path = shots.dir.join(&one);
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
                    self.quitting = true;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
            return;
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
        if let Ok(dir) = std::env::var("STF_DATA_DIR") {
            let dir = PathBuf::from(dir);
            let ready = dir.join("gui-ready.txt");
            if !ready.exists() {
                let _ = std::fs::write(&ready, "ready");
            }
            let frames = dir.join("gui-frame.txt");
            let next = std::fs::read_to_string(&frames)
                .ok()
                .and_then(|text| text.trim().parse::<u64>().ok())
                .unwrap_or(0)
                + 1;
            let _ = std::fs::write(frames, next.to_string());
            let page = match self.page {
                Page::Main => "main",
                Page::Receive => "receive",
                Page::SetupRicoh => "setup-ricoh",
                Page::SetupSharp => "setup-sharp",
                Page::SetupFuji => "setup-fuji",
                Page::Health => "health",
                Page::Pdf => "pdf",
                Page::Help => "help",
            };
            let _ = std::fs::write(dir.join("gui-page.txt"), page);
        }
        self.apply_theme(ctx);
        self.poll_arrivals();
        self.take_preview(ctx);
        self.poll_pdf();
        if std::env::var("STF_SHOT_HOLD").is_err() {
            self.drive_ci_screenshots(ctx);
        } else if let Ok(page) = std::env::var("STF_UI_PAGE") {
            self.page = match page.as_str() {
                "receive" => Page::Receive,
                "pdf" => Page::Pdf,
                "setup-ricoh" => Page::SetupRicoh,
                "setup-sharp" => Page::SetupSharp,
                "setup-fuji" => Page::SetupFuji,
                "health" => Page::Health,
                "help" => Page::Help,
                "preview" => {
                    self.reload_scans();
                    if let Some(index) = self.scans.iter().position(|scan| scan.name == "範例掃描-合約.pdf") {
                        self.selected = Some(index);
                        self.rename_edit = self.scans[index].name.clone();
                        let path = self.scans[index].path.clone();
                        self.request_preview(path);
                    }
                    Page::Main
                }
                _ => Page::Main,
            };
        }
        self.poll_health(ctx);
        self.poll_elevation();
        ctx.request_repaint_after(Duration::from_millis(400));
        remember_main_window();

        if QUITTING.load(Ordering::SeqCst) {
            self.quitting = true;
        }

        if ctx.input(|i| i.viewport().close_requested())
            && self.cfg.minimize_to_tray
            && !self.quitting
            && self.ci_shots.is_none()
            && std::env::var("STF_SHOT_HOLD").is_err()
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            if self.tray.is_some() {
                ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
                self.status = "已縮到系統匣，仍繼續接收掃描。".into();
            } else {
                ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
                self.status = "系統匣圖示無法建立，視窗已最小化。".into();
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
                if ui.selectable_label(self.page == Page::Pdf, "PDF 工具").clicked() {
                    self.page = Page::Pdf;
                }
                if ui.selectable_label(self.page == Page::Help, "使用說明").clicked() {
                    self.page = Page::Help;
                }
            });
        });

        egui::TopBottomPanel::bottom("status").show(ctx, |ui| {
            ui.horizontal(|ui| {
                let hub = self.hub.lock().unwrap_or_else(|e| e.into_inner());
                ui.label(format!(
                    "SMB：{}　SFTP：{}　FTP：{}",
                    if hub.smb_running() { "執行中" } else { "未啟動" },
                    if hub.sftp_running { "執行中" } else { "未啟動" },
                    if hub.ftp_running { "執行中" } else { "未啟動" }
                ));
                ui.separator();
                if hub.last_error.is_empty() {
                    ui.label(&self.status);
                } else {
                    ui.colored_label(Color32::from_rgb(160, 40, 40), &hub.last_error);
                }
            });
        });

        egui::CentralPanel::default().show(ctx, |ui| match self.page {
            Page::Main => self.ui_main(ui),
            Page::Receive => {
                scroll_page(ui, "receive-page", |ui| self.ui_receive(ui));
            }
            Page::SetupRicoh => scroll_page(ui, "setup-ricoh", |ui| self.ui_setup(ui, Brand::Ricoh)),
            Page::SetupSharp => scroll_page(ui, "setup-sharp", |ui| self.ui_setup(ui, Brand::Sharp)),
            Page::SetupFuji => scroll_page(ui, "setup-fuji", |ui| self.ui_setup(ui, Brand::Fuji)),
            Page::Health => scroll_page(ui, "health-page", |ui| self.ui_health(ui)),
            Page::Pdf => self.ui_pdf(ui),
            Page::Help => scroll_page(ui, "help-page", |ui| self.ui_help(ui)),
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
                    self.choose_folder(dir);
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
        let total = ui.available_width();
        let pane_h = ui.available_height();
        let split = (total * self.cfg.list_split).clamp(180.0, (total - 280.0).max(180.0));
        ui.horizontal(|ui| {
            ui.set_min_height(pane_h);
            ui.allocate_ui_with_layout(
                egui::vec2(split, pane_h),
                egui::Layout::top_down(egui::Align::Min),
                |ui| self.ui_scan_list(ui),
            );
            let drag = ui.allocate_response(egui::vec2(8.0, pane_h), egui::Sense::drag());
            ui.painter().vline(
                drag.rect.center().x,
                egui::Rangef::new(drag.rect.top(), drag.rect.top() + pane_h),
                egui::Stroke::new(1.0_f32, ui.visuals().widgets.noninteractive.bg_stroke.color),
            );
            if drag.dragged() {
                let delta = drag.drag_delta().x / total.max(1.0);
                self.cfg.list_split = (self.cfg.list_split + delta).clamp(0.22, 0.72);
            }
            if drag.drag_stopped() {
                let _ = self.cfg.save();
            }
            ui.allocate_ui_with_layout(
                egui::vec2(ui.available_width(), pane_h),
                egui::Layout::top_down(egui::Align::Min),
                |ui| self.ui_preview_pane(ui, &ctx),
            );
        });
    }

    fn ui_scan_list(&mut self, ui: &mut egui::Ui) {
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.add_space(12.0);
            ui.label("掃描檔");
        });
        let width = ui.available_width();
        let date_w = 112.0;
        let size_w = 58.0;
        let folder_w = 72.0;
        let left_pad = 12.0;
        let gap = 8.0;
        let min_name = 120.0;
        let base = left_pad + gap + min_name;
        let show_date = width >= base + date_w + gap;
        let show_size = show_date && width >= base + date_w + gap + size_w;
        let show_folder = show_size && width >= base + date_w + gap + size_w + folder_w + gap;
        let mut reserved = left_pad + gap;
        if show_date {
            reserved += date_w + gap;
        }
        if show_size {
            reserved += size_w;
        }
        if show_folder {
            reserved += folder_w + gap;
        }
        let name_cap = (width - reserved).max(48.0);
        let font = egui::TextStyle::Body.resolve(ui.style());
        let mut longest = 48.0_f32;
        for scan in &self.scans {
            let w = ui.fonts(|f| f.layout_no_wrap(scan.name.clone(), font.clone(), Color32::WHITE).size().x);
            longest = longest.max(w + 8.0);
        }
        let name_w = longest.min(name_cap);
        egui::ScrollArea::vertical()
            .id_salt("scan-list")
            .auto_shrink([false, false])
            .max_height(ui.available_height())
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded)
            .show(ui, |ui| {
                ui.set_max_width(width);
                let mut clicked = None;
                for (i, scan) in self.scans.iter().enumerate() {
                    ui.horizontal(|ui| {
                        ui.add_space(left_pad);
                        let shown = ellipsize_name(&scan.name, name_w - 8.0, ui);
                        let (name_rect, response) =
                            ui.allocate_exact_size(egui::vec2(name_w, 22.0), egui::Sense::click());
                        if self.selected == Some(i) {
                            ui.painter().rect_filled(name_rect, 2.0, ui.visuals().selection.bg_fill);
                        } else if response.hovered() {
                            ui.painter().rect_filled(name_rect, 2.0, ui.visuals().widgets.hovered.bg_fill);
                        }
                        let name_color = if self.selected == Some(i) {
                            ui.visuals().selection.stroke.color
                        } else {
                            ui.visuals().text_color()
                        };
                        ui.painter().text(
                            name_rect.left_center() + egui::vec2(4.0, 0.0),
                            egui::Align2::LEFT_CENTER,
                            shown,
                            egui::TextStyle::Body.resolve(ui.style()),
                            name_color,
                        );
                        if response.clicked() {
                            clicked = Some(i);
                        }
                        response.on_hover_text(&scan.name);
                        if show_folder {
                            ui.add_space(gap);
                            ui.add_sized([folder_w, 22.0], egui::Label::new(&scan.folder).truncate());
                        }
                        if show_date {
                            ui.add_space(gap);
                            let (date_rect, _) =
                                ui.allocate_exact_size(egui::vec2(date_w, 22.0), egui::Sense::hover());
                            ui.painter().text(
                                date_rect.left_center(),
                                egui::Align2::LEFT_CENTER,
                                &scan.modified,
                                egui::TextStyle::Body.resolve(ui.style()),
                                ui.visuals().text_color(),
                            );
                        }
                        if show_size {
                            let (size_rect, _) =
                                ui.allocate_exact_size(egui::vec2(size_w, 22.0), egui::Sense::hover());
                            ui.painter().text(
                                size_rect.right_center(),
                                egui::Align2::RIGHT_CENTER,
                                format_size(scan.size),
                                egui::TextStyle::Body.resolve(ui.style()),
                                ui.visuals().text_color(),
                            );
                        }
                    });
                }
                if let Some(i) = clicked {
                    self.selected = Some(i);
                    self.rename_edit = self.scans[i].name.clone();
                    let path = self.scans[i].path.clone();
                    self.request_preview(path);
                }
            });
    }

    fn ui_preview_pane(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        ui.label("預覽");
        if let Some(i) = self.selected {
            if let Some(scan) = self.scans.get(i).cloned() {
                ui.horizontal_wrapped(|ui| {
                    if ui.button("開啟").clicked() {
                        if let Err(e) = files::open_default(&scan.path) {
                            self.status = e.message;
                        }
                    }
                    if ui.button("送到 PDF 工具").clicked() {
                        if !self.pdf_files.iter().any(|p| p == &scan.path) {
                            self.pdf_files.push(scan.path.clone());
                        }
                        self.page = Page::Pdf;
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
                ui.horizontal_wrapped(|ui| {
                    ui.label("重新命名：");
                    ui.text_edit_singleline(&mut self.rename_edit);
                    if ui.button("套用").clicked() {
                        match files::rename_scan(&scan.path, &self.rename_edit) {
                            Ok(_) => self.reload_scans(),
                            Err(e) => self.status = e.message,
                        }
                    }
                });
                ui.horizontal_wrapped(|ui| {
                    ui.label("分類資料夾：");
                    ui.text_edit_singleline(&mut self.category_edit);
                    if ui.button("移入分類").clicked() {
                        match files::create_category(&self.cfg.scan_folder, &self.category_edit) {
                            Ok(dir) => match files::move_scan(&scan.path, &dir) {
                                Ok(_) => self.reload_scans(),
                                Err(e) => self.status = e.message,
                            },
                            Err(e) => self.status = e.message,
                        }
                    }
                });
            }
        }
        ui.horizontal_wrapped(|ui| {
            if ui.button("整頁").clicked() {
                self.fit_mode = FitMode::Page;
            }
            if ui.button("符合寬度").clicked() {
                self.fit_mode = FitMode::Width;
            }
            if ui.button("放大").clicked() {
                self.fit_mode = FitMode::Manual;
                self.preview_zoom = (self.preview_zoom * 1.25).min(6.0);
                self.rerender_preview();
            }
            if ui.button("縮小").clicked() {
                self.fit_mode = FitMode::Manual;
                self.preview_zoom = (self.preview_zoom / 1.25).max(0.25);
                self.rerender_preview();
            }
        });
        let ctrl_scroll = ui.input(|i| {
            if i.modifiers.ctrl {
                Some(i.raw_scroll_delta.y)
            } else {
                None
            }
        });
        if let Some(delta) = ctrl_scroll {
            if delta.abs() > 0.0 {
                self.fit_mode = FitMode::Manual;
                if delta > 0.0 {
                    self.preview_zoom = (self.preview_zoom * 1.1).min(6.0);
                } else {
                    self.preview_zoom = (self.preview_zoom / 1.1).max(0.25);
                }
                self.rerender_preview();
            }
        }
        match &self.preview {
            Some(doc) if doc.error.is_some() => {
                ui.colored_label(
                    Color32::from_rgb(160, 40, 40),
                    doc.error.clone().unwrap_or_default(),
                );
            }
            Some(doc) if !doc.pages.is_empty() => {
                let page_count = doc.pages.len();
                ui.horizontal(|ui| {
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
                        self.preview_tex =
                            Some(ctx.load_texture("preview", image, TextureOptions::LINEAR));
                    }
                }
                if let Some(tex) = &self.preview_tex {
                    let avail = ui.available_size();
                    let native = tex.size_vec2();
                    let scale = match self.fit_mode {
                        FitMode::Page => (avail.x / native.x).min(avail.y / native.y),
                        FitMode::Width => avail.x / native.x,
                        FitMode::Manual => self.preview_zoom,
                    }
                    .max(0.05);
                    let size = native * scale;
                    let pane = ui.available_size();
                    egui::ScrollArea::both()
                        .id_salt("preview-scroll")
                        .auto_shrink([false, false])
                        .max_height(pane.y)
                        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded)
                        .show(ui, |ui| {
                            let backdrop = if ui.visuals().dark_mode {
                                Color32::from_rgb(36, 36, 36)
                            } else {
                                Color32::from_rgb(228, 228, 228)
                            };
                            let frame = egui::vec2(pane.x.max(size.x), pane.y.max(size.y));
                            let (area, _) = ui.allocate_exact_size(frame, egui::Sense::hover());
                            ui.painter().rect_filled(area, 0.0, backdrop);
                            let pad_x = ((frame.x - size.x) / 2.0).max(0.0);
                            let pad_y = ((frame.y - size.y) / 2.0).max(0.0);
                            let image_rect = egui::Rect::from_min_size(
                                area.min + egui::vec2(pad_x, pad_y),
                                size,
                            );
                            ui.painter().image(
                                tex.id(),
                                image_rect,
                                egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                                Color32::WHITE,
                            );
                            ui.painter().rect_stroke(
                                image_rect,
                                0.0,
                                egui::Stroke::new(1.0_f32, Color32::from_rgb(120, 120, 120)),
                            );
                        });
                }
            }
            Some(_) => {
                ui.label("沒有可顯示的預覽。");
            }
            None if self.selected.is_some() => {
                ui.label("正在產生預覽…");
            }
            None => {
                ui.label("請選擇一個掃描檔。");
            }
        }
    }

    fn rerender_preview(&mut self) {
        let ppp = 1.0;
        let edge = ((1400.0 * self.preview_zoom * ppp) as u32).clamp(600, 3600);
        if edge.abs_diff(self.preview_edge) < 80 {
            return;
        }
        self.preview_edge = edge;
        if let Some(i) = self.selected {
            if let Some(scan) = self.scans.get(i) {
                let path = scan.path.clone();
                self.preview_for = None;
                self.request_preview(path);
            }
        }
    }

    fn apply_theme(&mut self, ctx: &egui::Context) {
        if let Ok(mode) = std::env::var("STF_THEME") {
            self.cfg.theme = mode;
        }
        if self.last_theme_check.elapsed() < Duration::from_millis(700) {
            return;
        }
        self.last_theme_check = Instant::now();
        let dark = stf::theme::resolve_dark(&self.cfg.theme);
        let mut visuals = if dark {
            egui::Visuals::dark()
        } else {
            egui::Visuals::light()
        };
        if dark {
            visuals.window_fill = Color32::from_rgb(18, 18, 18);
            visuals.panel_fill = Color32::from_rgb(18, 18, 18);
            visuals.override_text_color = Some(Color32::from_rgb(240, 240, 240));
            visuals.widgets.inactive.bg_fill = Color32::from_rgb(42, 42, 42);
            visuals.widgets.hovered.bg_fill = Color32::from_rgb(64, 64, 64);
            visuals.widgets.active.bg_fill = Color32::from_rgb(80, 80, 80);
            visuals.extreme_bg_color = Color32::from_rgb(28, 28, 28);
            visuals.widgets.inactive.bg_stroke = egui::Stroke::new(1.0_f32, Color32::from_rgb(170, 170, 170));
        } else {
            visuals.window_fill = Color32::WHITE;
            visuals.panel_fill = Color32::WHITE;
            visuals.override_text_color = Some(Color32::from_rgb(20, 20, 20));
            visuals.widgets.inactive.bg_fill = Color32::from_rgb(235, 235, 235);
            visuals.widgets.hovered.bg_fill = Color32::from_rgb(220, 220, 220);
            visuals.widgets.active.bg_fill = Color32::from_rgb(200, 200, 200);
            visuals.extreme_bg_color = Color32::WHITE;
            visuals.widgets.inactive.bg_stroke = egui::Stroke::new(1.0_f32, Color32::from_rgb(70, 70, 70));
        }
        ctx.set_visuals(visuals);
        ctx.style_mut(|style| {
            style.spacing.scroll = egui::style::ScrollStyle::solid();
            style.spacing.scroll.bar_width = 10.0;
        });
    }

    fn poll_pdf(&mut self) {
        if let Some(rx) = &self.pdf_rx {
            if let Ok(msg) = rx.try_recv() {
                self.pdf_status = msg;
                self.pdf_busy = false;
                self.pdf_rx = None;
                self.pdf_cancel = None;
            }
        }
    }

    fn start_pdf<F>(&mut self, job: F)
    where
        F: FnOnce(&std::sync::atomic::AtomicBool) -> String + Send + 'static,
    {
        if self.pdf_busy {
            return;
        }
        let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        self.pdf_cancel = Some(cancel.clone());
        self.pdf_busy = true;
        self.pdf_status = "正在處理…".into();
        let (tx, rx) = mpsc::channel();
        self.pdf_rx = Some(rx);
        std::thread::spawn(move || {
            let msg = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| job(&cancel)))
                .unwrap_or_else(|_| "處理 PDF 時發生錯誤，程式仍可繼續使用。".into());
            let _ = tx.send(msg);
        });
    }

    fn ui_pdf(&mut self, ui: &mut egui::Ui) {
        scroll_page(ui, "pdf-page", |ui| self.ui_pdf_body(ui));
    }

    fn pdf_source_signed(&self) -> bool {
        self.pdf_files
            .first()
            .map(|path| stf::pdfextra::has_signature(path))
            .unwrap_or(false)
    }

    fn ui_pdf_body(&mut self, ui: &mut egui::Ui) {
        ui.heading("PDF 工具");
        ui.label("全部在這台電腦處理，不會連上網路。結果一律另存新檔，不會覆蓋原檔。");
        ui.horizontal_wrapped(|ui| {
            if ui.button("加入選取的掃描檔").clicked() {
                if let Some(i) = self.selected {
                    if let Some(scan) = self.scans.get(i) {
                        if !self.pdf_files.iter().any(|p| p == &scan.path) {
                            self.pdf_files.push(scan.path.clone());
                        }
                    }
                }
            }
            if ui.button("加入檔案").clicked() {
                if let Some(files) = rfd::FileDialog::new().pick_files() {
                    for file in files {
                        if !self.pdf_files.iter().any(|p| p == &file) {
                            self.pdf_files.push(file);
                        }
                    }
                }
            }
            if ui.button("清空清單").clicked() {
                self.pdf_files.clear();
            }
        });
        let mut remove = None;
        let mut swap = None;
        for (i, path) in self.pdf_files.iter().enumerate() {
            ui.horizontal(|ui| {
                ui.label(path.file_name().and_then(|s| s.to_str()).unwrap_or(""));
                if ui.button("上移").clicked() && i > 0 {
                    swap = Some(i);
                }
                if ui.button("移除").clicked() {
                    remove = Some(i);
                }
            });
        }
        if let Some(i) = swap {
            self.pdf_files.swap(i, i - 1);
        }
        if let Some(i) = remove {
            self.pdf_files.remove(i);
        }
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            ui.label("頁碼範圍");
            ui.text_edit_singleline(&mut self.pdf_range);
            ui.label("例如 1-3,5,8-10");
        });
        ui.horizontal_wrapped(|ui| {
            if ui.button("合併").clicked() {
                let files = self.pdf_files.clone();
                let out = self.cfg.scan_folder.join("合併.pdf");
                self.start_pdf(move |cancel| match stf::pdftools::merge(&files, &out, cancel) {
                    Ok(path) => format!("已另存 {}", path.display()),
                    Err(e) => e.message,
                });
            }
            if ui.button("擷取頁面").clicked() {
                if let Some(src) = self.pdf_files.first().cloned() {
                    let range = self.pdf_range.clone();
                    let out = self.cfg.scan_folder.join("擷取.pdf");
                    self.start_pdf(move |cancel| {
                        match stf::pdftools::extract(&src, &range, &out, cancel) {
                            Ok(path) => format!("已另存 {}", path.display()),
                            Err(e) => e.message,
                        }
                    });
                }
            }
            if ui.button("每頁各存一檔").clicked() {
                if let Some(src) = self.pdf_files.first().cloned() {
                    let range = self.pdf_range.clone();
                    let dir = self.cfg.scan_folder.clone();
                    self.start_pdf(move |cancel| {
                        match stf::pdftools::split_each(&src, &range, &dir, cancel) {
                            Ok(paths) => format!("已另存 {} 個檔案", paths.len()),
                            Err(e) => e.message,
                        }
                    });
                }
            }
            if ui.button("刪除頁面").clicked() {
                if let Some(src) = self.pdf_files.first().cloned() {
                    let range = self.pdf_range.clone();
                    let out = self.cfg.scan_folder.join("刪頁.pdf");
                    self.start_pdf(move |cancel| {
                        match stf::pdftools::delete_pages(&src, &range, &out, cancel) {
                            Ok(path) => format!("已另存 {}", path.display()),
                            Err(e) => e.message,
                        }
                    });
                }
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.label("旋轉");
            ui.radio_value(&mut self.pdf_rotate, 90, "90 度");
            ui.radio_value(&mut self.pdf_rotate, 180, "180 度");
            ui.radio_value(&mut self.pdf_rotate, 270, "270 度");
            if ui.button("旋轉頁面").clicked() {
                if let Some(src) = self.pdf_files.first().cloned() {
                    let range = self.pdf_range.clone();
                    let degrees = self.pdf_rotate;
                    let out = self.cfg.scan_folder.join("旋轉.pdf");
                    self.start_pdf(move |cancel| {
                        match stf::pdftools::rotate(&src, &range, degrees, &out, cancel) {
                            Ok(path) => format!("已另存 {}", path.display()),
                            Err(e) => e.message,
                        }
                    });
                }
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.label("圖片轉 PDF");
            ui.radio_value(&mut self.pdf_page_size, 0, "依圖片");
            ui.radio_value(&mut self.pdf_page_size, 1, "A4 直向");
            ui.radio_value(&mut self.pdf_page_size, 2, "A4 橫向");
            if ui.button("轉成 PDF").clicked() {
                let files = self.pdf_files.clone();
                let size = match self.pdf_page_size {
                    1 => stf::pdftools::PageSize::A4Portrait,
                    2 => stf::pdftools::PageSize::A4Landscape,
                    _ => stf::pdftools::PageSize::Image,
                };
                let out = self.cfg.scan_folder.join("圖片.pdf");
                self.start_pdf(move |cancel| {
                    match stf::pdftools::images_to_pdf(&files, size, &out, cancel) {
                        Ok(path) => format!("已另存 {}", path.display()),
                        Err(e) => e.message,
                    }
                });
            }
        });
        ui.separator();
        ui.label("加頁碼");
        ui.horizontal_wrapped(|ui| {
            ui.label("格式");
            ui.text_edit_singleline(&mut self.pdf_format);
            ui.label("起始號碼");
            ui.add(egui::DragValue::new(&mut self.pdf_start).range(1..=9999));
            ui.label("邊距");
            ui.add(egui::DragValue::new(&mut self.pdf_margin).range(0.0..=120.0));
            ui.label("字級");
            ui.add(egui::DragValue::new(&mut self.pdf_font).range(8.0..=72.0));
        });
        ui.horizontal_wrapped(|ui| {
            for (id, label) in [
                ("top-left", "上左"),
                ("top-center", "上中"),
                ("top-right", "上右"),
                ("bottom-left", "下左"),
                ("bottom-center", "下中"),
                ("bottom-right", "下右"),
            ] {
                ui.radio_value(&mut self.pdf_position, id.to_string(), label);
            }
            if ui.button("加上頁碼").clicked() {
                if let Some(src) = self.pdf_files.first().cloned() {
                    let range = self.pdf_range.clone();
                    let start = self.pdf_start;
                    let format = self.pdf_format.clone();
                    let position = self.pdf_position.clone();
                    let margin = self.pdf_margin;
                    let font = self.pdf_font;
                    let out = self.cfg.scan_folder.join("頁碼.pdf");
                    self.start_pdf(move |cancel| {
                        match stf::pdftools::add_page_numbers(
                            &src, &range, start, &format, &position, margin, font, &out, cancel,
                        ) {
                            Ok(path) => format!("已另存 {}", path.display()),
                            Err(e) => e.message,
                        }
                    });
                }
            }
        });
        ui.separator();
        ui.label("轉黑白。轉換後文字不能再選取。");
        ui.horizontal_wrapped(|ui| {
            ui.radio_value(&mut self.pdf_pure, false, "灰階");
            ui.radio_value(&mut self.pdf_pure, true, "純黑白");
            ui.label("門檻");
            ui.add(egui::DragValue::new(&mut self.pdf_threshold).range(0..=255));
            ui.radio_value(&mut self.pdf_dpi, 150, "150 DPI");
            ui.radio_value(&mut self.pdf_dpi, 200, "200 DPI");
            ui.radio_value(&mut self.pdf_dpi, 300, "300 DPI");
            if ui.button("轉成黑白").clicked() {
                if let Some(src) = self.pdf_files.first().cloned() {
                    let pure = self.pdf_pure;
                    let threshold = self.pdf_threshold;
                    let dpi = self.pdf_dpi;
                    let out = self.cfg.scan_folder.join("黑白.pdf");
                    self.start_pdf(move |cancel| {
                        match stf::pdftools::to_black_white(&src, pure, threshold, dpi, &out, cancel)
                        {
                            Ok(path) => format!("已另存 {}", path.display()),
                            Err(e) => e.message,
                        }
                    });
                }
            }
        });
        ui.separator();
        ui.label("壓縮掃描檔。只降低內嵌圖片，文字和線條會保留。黑白點陣圖不會轉成 JPEG。");
        ui.horizontal_wrapped(|ui| {
            ui.radio_value(&mut self.pdf_compress, 0, "高品質");
            ui.radio_value(&mut self.pdf_compress, 1, "一般");
            ui.radio_value(&mut self.pdf_compress, 2, "最小");
            if ui.button("壓縮").clicked() {
                if let Some(src) = self.pdf_files.first().cloned() {
                    if self.pdf_source_signed() {
                        self.pdf_status = "這份 PDF 有數位簽章。修改後簽章會失效。請確認後再按一次。".into();
                    }
                    let level = match self.pdf_compress {
                        0 => stf::pdfextra::CompressLevel::High,
                        2 => stf::pdfextra::CompressLevel::Small,
                        _ => stf::pdfextra::CompressLevel::Normal,
                    };
                    let out = self.cfg.scan_folder.join("壓縮.pdf");
                    self.start_pdf(move |cancel| match stf::pdfextra::compress(&src, level, &out, cancel) {
                        Ok((path, before, after)) => {
                            format!("已另存 {}。原本 {} 位元組，現在 {} 位元組。", path.display(), before, after)
                        }
                        Err(e) => e.message,
                    });
                }
            }
        });
        ui.separator();
        ui.label("PDF 轉圖片");
        ui.horizontal_wrapped(|ui| {
            ui.radio_value(&mut self.pdf_export_png, false, "JPG");
            ui.radio_value(&mut self.pdf_export_png, true, "PNG");
            ui.radio_value(&mut self.pdf_export_dpi, 150, "150 DPI");
            ui.radio_value(&mut self.pdf_export_dpi, 200, "200 DPI");
            ui.radio_value(&mut self.pdf_export_dpi, 300, "300 DPI");
            if ui.button("轉成圖片").clicked() {
                if let Some(src) = self.pdf_files.first().cloned() {
                    let range = self.pdf_range.clone();
                    let dpi = self.pdf_export_dpi;
                    let png = self.pdf_export_png;
                    let dir = self.cfg.scan_folder.clone();
                    self.start_pdf(move |cancel| {
                        match stf::pdfextra::pdf_to_images(&src, &range, dpi, png, &dir, cancel) {
                            Ok(paths) => format!("已另存 {} 張圖片", paths.len()),
                            Err(e) => e.message,
                        }
                    });
                }
            }
        });
        ui.separator();
        ui.label("調整頁面順序。可用上移、下移，或拖曳頁碼。");
        if let Some(src) = self.pdf_files.first().cloned() {
            if self.pdf_order.is_empty() {
                if let Ok(count) = stf::pdftools::page_count(&src) {
                    self.pdf_order = (1..=count).collect();
                }
            }
        }
        let mut move_up = None;
        let mut move_down = None;
        let mut drag_from = None;
        let mut drag_to = None;
        for (i, page) in self.pdf_order.clone().into_iter().enumerate() {
            ui.horizontal(|ui| {
                let label = ui.add(egui::Label::new(format!("第 {page} 頁")).sense(egui::Sense::drag()));
                if label.drag_started() {
                    ui.memory_mut(|mem| mem.data.insert_temp(egui::Id::new("pdf-order-drag"), i));
                }
                if label.hovered() && ui.input(|input| input.pointer.any_released()) {
                    if let Some(from) = ui.memory(|mem| mem.data.get_temp::<usize>(egui::Id::new("pdf-order-drag"))) {
                        drag_from = Some(from);
                        drag_to = Some(i);
                    }
                }
                if ui.button("上移").clicked() && i > 0 {
                    move_up = Some(i);
                }
                if ui.button("下移").clicked() && i + 1 < self.pdf_order.len() {
                    move_down = Some(i);
                }
            });
        }
        if let (Some(from), Some(to)) = (drag_from, drag_to) {
            if from != to && from < self.pdf_order.len() && to < self.pdf_order.len() {
                let page = self.pdf_order.remove(from);
                self.pdf_order.insert(to, page);
            }
            ui.memory_mut(|mem| mem.data.remove::<usize>(egui::Id::new("pdf-order-drag")));
        }
        if let Some(i) = move_up {
            self.pdf_order.swap(i, i - 1);
        }
        if let Some(i) = move_down {
            self.pdf_order.swap(i, i + 1);
        }
        if ui.button("依這個順序另存").clicked() {
            if let Some(src) = self.pdf_files.first().cloned() {
                let order = self.pdf_order.clone();
                let out = self.cfg.scan_folder.join("順序.pdf");
                self.start_pdf(move |cancel| match stf::pdfextra::reorder(&src, &order, &out, cancel) {
                    Ok(path) => format!("已另存 {}", path.display()),
                    Err(e) => e.message,
                });
            }
        }
        ui.separator();
        ui.label("浮水印。中文可以正常顯示。");
        ui.horizontal_wrapped(|ui| {
            ui.label("文字");
            ui.text_edit_singleline(&mut self.pdf_mark_text);
            if ui.button("選擇浮水印圖片").clicked() {
                self.pdf_mark_image = rfd::FileDialog::new()
                    .add_filter("圖片", &["png", "jpg", "jpeg"])
                    .pick_file();
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.label("大小");
            ui.add(egui::DragValue::new(&mut self.pdf_mark_scale).range(0.4..=3.0).speed(0.05));
            ui.label("透明度");
            ui.add(egui::DragValue::new(&mut self.pdf_mark_opacity).range(0.05..=1.0).speed(0.05));
            ui.label("角度");
            ui.add(egui::DragValue::new(&mut self.pdf_mark_angle).range(-180.0..=180.0));
            if ui.button("加上文字浮水印").clicked() {
                if let Some(src) = self.pdf_files.first().cloned() {
                    let range = self.pdf_range.clone();
                    let text = self.pdf_mark_text.clone();
                    let scale = self.pdf_mark_scale;
                    let opacity = self.pdf_mark_opacity;
                    let angle = self.pdf_mark_angle;
                    let out = self.cfg.scan_folder.join("浮水印.pdf");
                    self.start_pdf(move |cancel| {
                        match stf::pdfextra::watermark_text(
                            &src, &range, &text, scale, opacity, angle, "center", &out, cancel,
                        ) {
                            Ok(path) => format!("已另存 {}", path.display()),
                            Err(e) => e.message,
                        }
                    });
                }
            }
            if ui.button("加上圖片浮水印").clicked() {
                if let (Some(src), Some(img)) = (self.pdf_files.first().cloned(), self.pdf_mark_image.clone()) {
                    let range = self.pdf_range.clone();
                    let scale = self.pdf_mark_scale;
                    let opacity = self.pdf_mark_opacity;
                    let angle = self.pdf_mark_angle;
                    let out = self.cfg.scan_folder.join("浮水印.pdf");
                    self.start_pdf(move |cancel| {
                        match stf::pdfextra::watermark_image(
                            &src, &range, &img, scale, opacity, angle, "center", &out, cancel,
                        ) {
                            Ok(path) => format!("已另存 {}", path.display()),
                            Err(e) => e.message,
                        }
                    });
                }
            }
        });
        ui.separator();
        ui.label("蓋章或簽名圖片。這只是圖片，不是有憑證的數位簽章。");
        ui.horizontal_wrapped(|ui| {
            if ui.button("選擇蓋章圖片").clicked() {
                self.pdf_stamp_path = rfd::FileDialog::new()
                    .add_filter("圖片", &["png", "jpg", "jpeg"])
                    .pick_file();
            }
            if ui.button("蓋上圖片").clicked() {
                if let (Some(src), Some(img)) = (self.pdf_files.first().cloned(), self.pdf_stamp_path.clone()) {
                    let range = self.pdf_range.clone();
                    let out = self.cfg.scan_folder.join("蓋章.pdf");
                    self.start_pdf(move |cancel| {
                        match stf::pdfextra::stamp(&src, &range, &img, 0.62, 0.72, 0.22, 0.12, &out, cancel) {
                            Ok(path) => format!("已另存 {}", path.display()),
                            Err(e) => e.message,
                        }
                    });
                }
            }
        });
        ui.separator();
        ui.label("加密使用 AES-256。密碼要輸入兩次。忘記密碼無法救回。");
        ui.horizontal_wrapped(|ui| {
            ui.label("密碼");
            ui.add(egui::TextEdit::singleline(&mut self.pdf_password).password(true));
            ui.label("再輸入一次");
            ui.add(egui::TextEdit::singleline(&mut self.pdf_password2).password(true));
        });
        ui.horizontal_wrapped(|ui| {
            if ui.button("加密").clicked() {
                if let Some(src) = self.pdf_files.first().cloned() {
                    let password = self.pdf_password.clone();
                    let confirm = self.pdf_password2.clone();
                    let out = self.cfg.scan_folder.join("加密.pdf");
                    self.start_pdf(move |cancel| {
                        match stf::pdfextra::encrypt(&src, &password, &confirm, &out, cancel) {
                            Ok(path) => format!("已另存 {}", path.display()),
                            Err(e) => e.message,
                        }
                    });
                }
            }
            if ui.button("解除密碼").clicked() {
                if let Some(src) = self.pdf_files.first().cloned() {
                    let password = self.pdf_password.clone();
                    let out = self.cfg.scan_folder.join("解密.pdf");
                    self.start_pdf(move |cancel| match stf::pdfextra::decrypt(&src, &password, &out, cancel) {
                        Ok(path) => format!("已另存 {}", path.display()),
                        Err(e) => e.message,
                    });
                }
            }
        });
        if self.pdf_busy {
            ui.label("正在背景處理，收件仍繼續。");
            if ui.button("取消").clicked() {
                if let Some(flag) = &self.pdf_cancel {
                    flag.store(true, std::sync::atomic::Ordering::SeqCst);
                }
            }
        }
        if !self.pdf_status.is_empty() {
            ui.label(&self.pdf_status);
        }
    }

    fn ui_receive(&mut self, ui: &mut egui::Ui) {
        ui.heading("接收設定");
        ui.label("SMB 是主要方式，使用 Windows 內建檔案共用。建立或復原共用時才需要系統管理員權限。");
        ui.label("使用者名稱和密碼都可以自己輸入。也可以按「產生密碼」，再按「顯示密碼」核對剛才輸入的內容。");
        ui.label("第一次使用時，共用名稱預設 SCAN，帳戶預設 scanner，密碼已先填好。三種接收方式先用同一組，之後可以各自修改。也可以按「產生密碼」。");
        ui.label("若這台電腦的 Windows 密碼原則不接受這組密碼，建立時會說明原因，請換一組。StF 不會更改密碼原則，也不會自動改用別的密碼。");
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
        self.ui_drive_picker(ui);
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
            if self.reuse_mode {
                if ui.button("使用這個帳戶並輸入原密碼").clicked() {
                    self.adopt_existing();
                }
            } else if ui.button("使用既有帳戶建立共用（不改密碼）").clicked() {
                self.setup_existing_account();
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
        self.show_receive_notice(ui);
        ui.checkbox(
            &mut self.cfg.create_scan_shortcut,
            "建立共用完成後，在桌面建立「掃描」捷徑，並把 \\\\電腦名稱\\共用名稱 複製到剪貼簿",
        );
        if self.shortcut_conflict {
            ui.colored_label(
                Color32::from_rgb(140, 80, 20),
                "桌面已有不是 StF 建立的「掃描.lnk」。StF 不會直接覆寫。",
            );
            ui.horizontal(|ui| {
                if ui.button("覆寫成 StF 的掃描捷徑").clicked() {
                    self.finish_shortcut(true);
                }
                if ui.button("保留原有捷徑").clicked() {
                    self.shortcut_conflict = false;
                    self.status = "已保留桌面上原有的「掃描.lnk」。".into();
                }
            });
        }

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
        ui.heading("畫面配色");
        ui.horizontal(|ui| {
            ui.radio_value(&mut self.cfg.theme, "system".into(), "跟隨系統");
            ui.radio_value(&mut self.cfg.theme, "light".into(), "淺色");
            ui.radio_value(&mut self.cfg.theme, "dark".into(), "深色");
        });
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

        ui.separator();
        self.ui_static_ip(ui);
        ui.separator();
        self.ui_smb1(ui);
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
                self.note_receive_ok("已沿用電腦原有的共用。");
                self.after_share_ready();
                self.reuse_mode = true;
            }
            Err(e) => self.note_receive_error(e.message),
        }
    }

    fn choose_folder(&mut self, dir: PathBuf) {
        if self.cfg.smb_ready {
            self.proposed_folder = Some(dir);
            self.confirm_retarget = true;
            return;
        }
        self.cfg.scan_folder = dir;
        let _ = self.cfg.save();
        self.reload_scans();
    }

    fn ui_drive_picker(&mut self, ui: &mut egui::Ui) {
        let reused = self.reuse_mode || stf::smb::load_state().map(|state| state.reused).unwrap_or(false);
        ui.horizontal(|ui| {
            ui.label("建立在哪個磁碟");
            ui.add_enabled_ui(!reused, |ui| {
                let current = self
                    .drives
                    .iter()
                    .find(|drive| drive.letter == self.drive_letter)
                    .map(|drive| drive.menu_label())
                    .unwrap_or_else(|| "沒有可用的固定磁碟".into());
                egui::ComboBox::from_id_salt("scan-drive")
                    .selected_text(current)
                    .show_ui(ui, |ui| {
                        for drive in self.drives.clone() {
                            if ui
                                .selectable_label(self.drive_letter == drive.letter, drive.menu_label())
                                .clicked()
                            {
                                self.drive_letter = drive.letter;
                                self.choose_folder(PathBuf::from(drive.scans_path()));
                            }
                        }
                    });
            });
        });
        let shown = self
            .proposed_folder
            .clone()
            .unwrap_or_else(|| self.cfg.scan_folder.clone());
        ui.label(format!("掃描資料夾：{}", shown.display()));
        if ui.button("選擇資料夾").clicked() {
            if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                self.choose_folder(dir);
            }
        }
        if reused {
            ui.label("正在沿用電腦原有的共用，路徑以原共用為準。磁碟選單已停用，StF 不會搬動原共用。");
        }
        if self.confirm_retarget {
            let next = shown.display().to_string();
            ui.label(format!(
                "共用目前仍指向舊資料夾。要改到 {next} 嗎？舊的掃描檔會留在原處，不會刪除或搬移。"
            ));
            if ui.button("確認更新共用").clicked() {
                self.apply_retarget();
            }
            if ui.button("取消").clicked() {
                self.proposed_folder = None;
                self.confirm_retarget = false;
            }
        }
    }

    fn apply_retarget(&mut self) {
        let Some(next) = self.proposed_folder.clone() else {
            return;
        };
        if !smb::is_admin() {
            let request = stf::paths::data_dir().join("retarget.txt");
            let _ = std::fs::write(&request, next.to_string_lossy().as_bytes());
            self.start_elevation("--elevated-smb-retarget");
            return;
        }
        match smb::retarget_share(&next) {
            Ok(old) => {
                self.cfg.scan_folder = next;
                let _ = self.cfg.save();
                self.proposed_folder = None;
                self.confirm_retarget = false;
                self.reload_scans();
                self.note_receive_ok(&format!(
                    "共用已改到新資料夾。舊掃描檔仍在 {old}，沒有刪除或搬移。"
                ));
                self.hub.lock().unwrap_or_else(|e| e.into_inner()).apply(&self.cfg);
            }
            Err(e) => self.note_receive_error(e.message),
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
            self.note_receive_error(format!(
                "「{}」已經是這台電腦上的帳戶。StF 不會更改既有帳戶的密碼。請改名，或按「使用既有帳戶建立共用（不改密碼）」。",
                self.cfg.smb_user
            ));
            return;
        }
        if let Err(e) = stf::credentials::validate_username(
            stf::credentials::AccountKind::Smb,
            &self.cfg.smb_user,
        ) {
            self.note_receive_error(e.message);
            return;
        }
        if let Err(e) = stf::credentials::validate_password(
            stf::credentials::AccountKind::Smb,
            &self.smb_password_edit,
        ) {
            self.note_receive_error(e.message);
            return;
        }
        if let Err(e) = self.cfg.set_smb_password(&self.smb_password_edit) {
            self.note_receive_error(e.message);
            return;
        }
        if let Err(e) = smb::check_share_folder(&self.cfg.scan_folder) {
            self.note_receive_error(e.message);
            return;
        }
        let _ = self.cfg.save();
        if !smb::is_admin() {
            self.start_elevation("--elevated-smb-setup");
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
                self.note_receive_ok("SMB 共用已建立。");
                self.hub.lock().unwrap_or_else(|e| e.into_inner()).last_error.clear();
                self.after_share_ready();
            }
            Err(e) => self.note_receive_error(e.message),
        }
    }

    fn setup_existing_account(&mut self) {
        if let Err(e) = stf::credentials::validate_username(
            stf::credentials::AccountKind::Smb,
            &self.cfg.smb_user,
        ) {
            self.note_receive_error(e.message);
            return;
        }
        if self.smb_password_edit.is_empty() {
            self.note_receive_error("請輸入這個帳戶原本的密碼。Windows 無法讀出既有密碼。".into());
            return;
        }
        if let Err(e) = self.cfg.set_smb_password(&self.smb_password_edit) {
            self.note_receive_error(e.message);
            return;
        }
        if let Err(e) = smb::check_share_folder(&self.cfg.scan_folder) {
            self.note_receive_error(e.message);
            return;
        }
        let _ = self.cfg.save();
        if !smb::is_admin() {
            self.start_elevation("--elevated-smb-existing");
            return;
        }
        match smb::setup_share_existing_user(
            &self.cfg.scan_folder,
            &self.cfg.smb_share,
            &self.cfg.smb_user,
            &self.smb_password_edit,
        ) {
            Ok(_) => {
                self.cfg.smb_ready = true;
                self.cfg.remember_setup_address();
                let _ = self.cfg.save();
                self.note_receive_ok("已用既有帳戶建立 SMB 共用，沒有更改這個帳戶的密碼。");
                self.after_share_ready();
            }
            Err(e) => self.note_receive_error(e.message),
        }
    }

    fn undo_smb(&mut self) {
        if !smb::is_admin() {
            self.start_elevation("--elevated-smb-undo");
            return;
        }
        match smb::undo_share() {
            Ok(()) => {
                self.cfg.smb_ready = false;
                let _ = self.cfg.save();
                let _ = stf::shortcut::undo_shortcut();
                self.note_receive_ok("已復原 StF 建立的 SMB 共用、帳戶與防火牆規則。");
            }
            Err(e) => self.note_receive_error(e.message),
        }
    }

    fn save_and_apply(&mut self) {
        if self.cfg.sftp_enabled {
            if let Err(e) = stf::credentials::validate_username(
                stf::credentials::AccountKind::Sftp,
                &self.cfg.sftp_user,
            ) {
                self.hub.lock().unwrap_or_else(|e| e.into_inner()).last_error = e.message;
                return;
            }
        }
        if self.cfg.ftp_enabled {
            if let Err(e) = stf::credentials::validate_username(
                stf::credentials::AccountKind::Ftp,
                &self.cfg.ftp_user,
            ) {
                self.hub.lock().unwrap_or_else(|e| e.into_inner()).last_error = e.message;
                return;
            }
        }
        if !self.sftp_password_edit.is_empty() {
            if let Err(e) = stf::credentials::validate_password(
                stf::credentials::AccountKind::Sftp,
                &self.sftp_password_edit,
            ) {
                self.hub.lock().unwrap_or_else(|e| e.into_inner()).last_error = e.message;
                return;
            }
            let _ = self.cfg.set_sftp_password(&self.sftp_password_edit);
        }
        if !self.ftp_password_edit.is_empty() {
            if let Err(e) = stf::credentials::validate_password(
                stf::credentials::AccountKind::Ftp,
                &self.ftp_password_edit,
            ) {
                self.hub.lock().unwrap_or_else(|e| e.into_inner()).last_error = e.message;
                return;
            }
            let _ = self.cfg.set_ftp_password(&self.ftp_password_edit);
        }
        if self.cfg.sftp_enabled && self.cfg.sftp_password().unwrap_or_default().is_empty() {
            self.hub.lock().unwrap_or_else(|e| e.into_inner()).last_error = "啟用 SFTP 前請先設定密碼。".into();
            return;
        }
        if self.cfg.ftp_enabled && self.cfg.ftp_password().unwrap_or_default().is_empty() {
            self.hub.lock().unwrap_or_else(|e| e.into_inner()).last_error = "啟用 FTP 前請先設定密碼。".into();
            return;
        }
        let _ = stf::autostart::sync_with_setting(self.cfg.start_with_windows);
        if self.cfg.setup_ip.is_empty() {
            self.cfg.remember_setup_address();
        }
        let _ = self.cfg.save();
        self.hub.lock().unwrap_or_else(|e| e.into_inner()).apply(&self.cfg);
        if self.hub.lock().unwrap_or_else(|e| e.into_inner()).last_error.is_empty() {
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
        ui.separator();
        self.ui_printer_tools(ui);
        if matches!(brand, Brand::Ricoh) {
            ui.separator();
            self.ui_ricoh_book(ui);
        } else {
            ui.label("這一版不會寫入這台影印機的通訊錄。請複製上面的資料，或開啟影印機網頁後自行填寫。");
        }
    }

    fn poll_health(&mut self, ctx: &egui::Context) {
        if self.last_watch.elapsed() >= Duration::from_secs(2) {
            self.hub.lock().unwrap_or_else(|e| e.into_inner()).watch_servers(&self.cfg);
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
        if !self.health_busy && health::take_coalesced_change(Duration::from_secs(6)) {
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
        let (sftp_running, ftp_running) = {
            let hub = self.hub.lock().unwrap_or_else(|e| e.into_inner());
            (hub.sftp_running, hub.ftp_running)
        };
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
                    self.hub.lock().unwrap_or_else(|e| e.into_inner()).last_error = "請輸入影印機名稱與正確的 IP。".into();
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
        ui.label("7. 建立共用後，可在桌面建立「掃描」捷徑，並複製共用路徑。");
        ui.label("8. 各廠牌設定頁可偵測預設印表機 IP，並開啟影印機網頁。");
        ui.label("9. Ricoh 設定頁可手動讀取與寫入通訊錄。這項尚未在 Ricoh 實機驗證。");
        ui.label("10. 固定 IP 與 SMB1 是接收設定頁裡的獨立進階項目，不會在建立共用時自動變更。");
        ui.label("詳細步驟請看壓縮檔裡的「使用說明.txt」。");
    }

    fn note_receive_ok(&mut self, message: &str) {
        self.receive_notice_ok = true;
        self.receive_notice = message.to_string();
        self.status = message.to_string();
        self.hub
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .last_error
            .clear();
    }

    fn note_receive_error(&mut self, message: String) {
        self.receive_notice_ok = false;
        self.receive_notice = message.clone();
        self.hub.lock().unwrap_or_else(|e| e.into_inner()).last_error = message;
    }

    fn show_receive_notice(&self, ui: &mut egui::Ui) {
        if self.receive_notice.is_empty() {
            return;
        }
        ui.add_space(6.0);
        if self.receive_notice_ok {
            ui.add(
                egui::Label::new(
                    egui::RichText::new(&self.receive_notice)
                        .color(Color32::from_rgb(20, 110, 50))
                        .size(15.0),
                )
                .wrap(),
            );
        } else {
            egui::Frame::none()
                .stroke(egui::Stroke::new(1.5_f32, Color32::from_rgb(170, 40, 40)))
                .inner_margin(8.0)
                .show(ui, |ui| {
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(&self.receive_notice)
                                .color(Color32::from_rgb(170, 40, 40))
                                .size(15.0),
                        )
                        .wrap(),
                    );
                });
        }
    }

    fn start_elevation(&mut self, action: &str) {
        if self.elevated_rx.is_some() {
            self.note_receive_error("上一個系統管理員操作還沒結束。".into());
            return;
        }
        match smb::request_elevation(&[action.to_string()]) {
            Ok(rx) => {
                self.elevated_rx = Some(rx);
                self.note_receive_ok("正在等待系統管理員確認。完成後，這裡會顯示成功或失敗原因。");
            }
            Err(err) => self.note_receive_error(err.message),
        }
    }

    fn poll_elevation(&mut self) {
        let Some(rx) = self.elevated_rx.as_ref() else {
            return;
        };
        let result = match rx.try_recv() {
            Ok(result) => result,
            Err(std::sync::mpsc::TryRecvError::Empty) => return,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => stf::elevate::finish_wait(
                1,
                None,
                "--elevated-smb-setup",
            ),
        };
        self.elevated_rx = None;
        self.apply_elevated_result(result);
    }

    fn apply_elevated_result(&mut self, result: stf::elevate::ElevatedResult) {
        let smb_password = self.smb_password_edit.clone();
        let sftp_password = self.sftp_password_edit.clone();
        let ftp_password = self.ftp_password_edit.clone();
        if let Ok(cfg) = AppConfig::load() {
            self.cfg = cfg;
        }
        self.smb_password_edit = smb_password;
        self.sftp_password_edit = sftp_password;
        self.ftp_password_edit = ftp_password;
        self.refresh_shares();
        self.reload_scans();
        if result.action.contains("smb1") {
            match stf::smb1::query_status() {
                Ok(state) => self.smb1_status = state.label().into(),
                Err(err) => self.smb1_status = err.message,
            }
        }
        if result.action.contains("net-") {
            self.adapters = stf::netcfg::list_adapters();
            self.net_confirm = false;
        }
        if result.action == "--elevated-smb-retarget" && result.ok {
            self.proposed_folder = None;
            self.confirm_retarget = false;
        }
        self.hub.lock().unwrap_or_else(|e| e.into_inner()).apply(&self.cfg);
        if result.ok {
            self.note_receive_ok(&result.message);
            if result.action == "--elevated-smb-setup" || result.action == "--elevated-smb-existing" {
                self.after_share_ready();
            }
        } else {
            self.note_receive_error(result.message);
        }
    }

    fn after_share_ready(&mut self) {
        let unc = stf::shortcut::unc_path(&netinfo::computer_name(), &self.cfg.smb_share);
        if let Ok(mut clip) = arboard::Clipboard::new() {
            let _ = clip.set_text(unc.clone());
        }
        let copied = format!("已複製 {unc}");
        self.status = copied.clone();
        if self.receive_notice_ok {
            if self.receive_notice.is_empty() {
                self.receive_notice = copied;
            } else if !self.receive_notice.contains("已複製") {
                self.receive_notice = format!("{} {copied}", self.receive_notice);
            }
        }
        if self.cfg.create_scan_shortcut {
            self.finish_shortcut(false);
        }
        let _ = self.cfg.save();
    }

    fn finish_shortcut(&mut self, overwrite: bool) {
        match stf::shortcut::create_shortcut(&self.cfg.scan_folder, overwrite) {
            Ok(message) => {
                self.shortcut_conflict = false;
                let unc = stf::shortcut::unc_path(&netinfo::computer_name(), &self.cfg.smb_share);
                self.status = format!("{message} 已複製 {unc}");
                if self.receive_notice_ok {
                    self.receive_notice = self.status.clone();
                }
            }
            Err(err) => {
                if err.message.contains("不會直接覆寫") {
                    self.shortcut_conflict = true;
                }
                self.note_receive_error(err.message);
            }
        }
    }

    fn ui_printer_tools(&mut self, ui: &mut egui::Ui) {
        ui.heading("影印機網頁");
        ui.label("可偵測 Windows 預設印表機的 IP。若連接埠是 WSD 或 USB，讀不到 IP，請手動輸入。");
        ui.horizontal(|ui| {
            if ui.button("偵測預設印表機 IP").clicked() {
                let found = stf::printer::detect_default_printer();
                self.printer_note = found.note;
                if let Some(host) = found.host {
                    self.cfg.copier_web_host = host;
                }
            }
            if ui.button("開啟影印機網頁").clicked() {
                match stf::printer::open_copier_page(&self.cfg.copier_web_host) {
                    Ok(message) => self.status = message,
                    Err(err) => {
                        self.hub.lock().unwrap_or_else(|e| e.into_inner()).last_error = err.message
                    }
                }
            }
        });
        ui.horizontal(|ui| {
            ui.label("影印機 IP");
            ui.text_edit_singleline(&mut self.cfg.copier_web_host);
        });
        if !self.printer_note.is_empty() {
            ui.label(&self.printer_note);
        }
    }

    fn poll_ricoh(&mut self) {
        if let Some(rx) = &self.ricoh_rx {
            if let Ok(result) = rx.try_recv() {
                self.ricoh_busy = false;
                self.ricoh_rx = None;
                match result {
                    Ok(RicohJob::Listed(entries)) => {
                        self.ricoh_status = format!("已讀取 {} 筆通訊錄。請選擇要更新的一筆，或選擇新增。", entries.len());
                        self.ricoh_entries = entries;
                    }
                    Ok(RicohJob::Wrote(message)) => self.ricoh_status = message,
                    Err(message) => self.ricoh_status = message,
                }
            }
        }
    }

    fn ui_ricoh_book(&mut self, ui: &mut egui::Ui) {
        self.poll_ricoh();
        ui.heading("寫入 Ricoh 通訊錄");
        ui.colored_label(
            Color32::from_rgb(140, 80, 20),
            "尚未在 Ricoh 實機驗證。只有您按下按鈕時才會連線，開機或背景檢查都不會寫入。",
        );
        ui.label("請先讀取通訊錄，再選擇要更新的一筆，或明確選擇新增一筆。寫入前會先備份，而且只改選定的那一筆。");
        if self.cfg.copier_web_host.trim().is_empty() {
            ui.label("請先在上面填寫影印機 IP。");
        }
        ui.horizontal(|ui| {
            ui.label("管理員帳號");
            ui.text_edit_singleline(&mut self.ricoh_admin_user);
        });
        let hide = std::env::var("STF_CI_SCREENSHOTS").is_ok();
        ui.horizontal(|ui| {
            ui.label("管理員密碼");
            if hide {
                ui.label("（畫面截圖不顯示密碼）");
            } else {
                ui.add(egui::TextEdit::singleline(&mut self.ricoh_admin_password).password(!self.ricoh_show_password));
                ui.checkbox(&mut self.ricoh_show_password, "顯示密碼");
            }
        });
        if ui.button("讀取通訊錄").clicked() && !self.ricoh_busy {
            self.start_ricoh_list();
        }
        if self.ricoh_busy {
            ui.label("正在連線影印機…");
        }
        for entry in self.ricoh_entries.clone() {
            let label = format!("{}  {}  {}", entry.id, entry.name, entry.path);
            if ui
                .selectable_label(self.ricoh_selected == Some(entry.id) && !self.ricoh_add_new, label)
                .clicked()
            {
                self.ricoh_selected = Some(entry.id);
                self.ricoh_add_new = false;
            }
        }
        if ui
            .selectable_label(self.ricoh_add_new, "新增一筆掃描目的地")
            .clicked()
        {
            self.ricoh_add_new = true;
            self.ricoh_selected = None;
        }
        if self.ricoh_add_new {
            ui.horizontal(|ui| {
                ui.label("新項目名稱");
                ui.text_edit_singleline(&mut self.ricoh_new_name);
            });
        }
        if ui.button("寫入選定的通訊錄項目").clicked() && !self.ricoh_busy {
            self.start_ricoh_write();
        }
        if !self.ricoh_status.is_empty() {
            ui.label(&self.ricoh_status);
        }
    }

    fn start_ricoh_list(&mut self) {
        let host = self.cfg.copier_web_host.clone();
        let user = self.ricoh_admin_user.clone();
        let password = self.ricoh_admin_password.clone();
        let (tx, rx) = mpsc::channel();
        self.ricoh_rx = Some(rx);
        self.ricoh_busy = true;
        self.ricoh_status = "正在讀取通訊錄…".into();
        std::thread::spawn(move || {
            let result = stf::ricoh::list_entries(&host, &user, &password)
                .map(RicohJob::Listed)
                .map_err(|err| err.message);
            let _ = tx.send(result);
        });
    }

    fn start_ricoh_write(&mut self) {
        if !self.ricoh_add_new && self.ricoh_selected.is_none() {
            self.ricoh_status = "請先選擇要更新的通訊錄項目，或選擇新增一筆。".into();
            return;
        }
        let selected = self
            .ricoh_selected
            .and_then(|id| self.ricoh_entries.iter().find(|entry| entry.id == id).cloned());
        let name = if self.ricoh_add_new {
            self.ricoh_new_name.clone()
        } else {
            selected.as_ref().map(|entry| entry.name.clone()).unwrap_or_default()
        };
        let folder_password = if self.smb_password_edit.is_empty() {
            self.cfg.smb_password().unwrap_or_default()
        } else {
            self.smb_password_edit.clone()
        };
        let req = stf::ricoh::FolderWrite {
            host: self.cfg.copier_web_host.clone(),
            admin_user: self.ricoh_admin_user.clone(),
            admin_password: self.ricoh_admin_password.clone(),
            entry_id: if self.ricoh_add_new { None } else { self.ricoh_selected },
            expected_name: selected.map(|entry| entry.name).unwrap_or_default(),
            new_name: name,
            path: format!("\\\\{}\\{}", netinfo::computer_name(), self.cfg.smb_share),
            account: format!("{}\\{}", netinfo::computer_name(), self.cfg.smb_user),
            folder_password,
        };
        let (tx, rx) = mpsc::channel();
        self.ricoh_rx = Some(rx);
        self.ricoh_busy = true;
        self.ricoh_status = "正在備份並寫入選定的項目…".into();
        std::thread::spawn(move || {
            let result = stf::ricoh::write_folder(&req)
                .map(RicohJob::Wrote)
                .map_err(|err| err.message);
            let _ = tx.send(result);
        });
    }

    fn ui_static_ip(&mut self, ui: &mut egui::Ui) {
        ui.heading("固定 IP（進階）");
        ui.label("這一段和建立共用分開。變更前會先備份目前的 IP、DHCP 與 DNS，並顯示變更前後內容。");
        if ui.button("讀取網卡").clicked() {
            self.adapters = stf::netcfg::list_adapters();
            if self.adapter_name.is_empty() {
                if let Some(first) = self.adapters.first() {
                    self.fill_adapter(first.clone());
                }
            }
        }
        if self.adapters.is_empty() {
            ui.label("尚未讀取網卡，或這台電腦沒有已連線的一般網卡。");
        }
        for adapter in self.adapters.clone() {
            let label = format!(
                "{}  {}  {}  遮罩 {}  閘道 {}  DNS {}",
                adapter.name,
                if adapter.dhcp { "DHCP" } else { "固定 IP" },
                adapter.ipv4,
                adapter.mask,
                adapter.gateway,
                adapter.dns.join("、")
            );
            if ui.selectable_label(self.adapter_name == adapter.name, label).clicked() {
                self.fill_adapter(adapter);
            }
        }
        ui.horizontal(|ui| {
            ui.label("IPv4");
            ui.text_edit_singleline(&mut self.net_ip);
            ui.label("遮罩");
            ui.text_edit_singleline(&mut self.net_mask);
        });
        ui.horizontal(|ui| {
            ui.label("閘道");
            ui.text_edit_singleline(&mut self.net_gateway);
            ui.label("主要 DNS");
            ui.text_edit_singleline(&mut self.net_dns1);
            ui.label("次要 DNS");
            ui.text_edit_singleline(&mut self.net_dns2);
        });
        if ui.button("顯示變更摘要").clicked() {
            let req = self.net_request();
            match stf::netcfg::validate_static(&req) {
                Ok(()) => {
                    if let Some(adapter) = self.adapters.iter().find(|item| item.name == self.adapter_name) {
                        self.net_summary = stf::netcfg::change_summary(adapter, &req);
                        self.net_confirm = true;
                    } else {
                        self.net_summary = "請先選擇網卡。".into();
                    }
                }
                Err(err) => self.net_summary = err.message,
            }
        }
        if !self.net_summary.is_empty() {
            ui.label(&self.net_summary);
        }
        if self.net_confirm && ui.button("確認套用固定 IP").clicked() {
            let req = self.net_request();
            if !smb::is_admin() {
                let _ = std::fs::create_dir_all(stf::paths::data_dir());
                let _ = std::fs::write(
                    stf::paths::data_dir().join("net-apply.json"),
                    serde_json::to_string(&req).unwrap_or_default(),
                );
                self.start_elevation("--elevated-net-apply");
            } else {
                match stf::netcfg::apply_static(&req, true) {
                    Ok(message) => {
                        self.status = message;
                        self.net_confirm = false;
                    }
                    Err(err) => self.hub.lock().unwrap_or_else(|e| e.into_inner()).last_error = err.message,
                }
            }
        }
        if ui.button("復原先前網路設定").clicked() {
            if !smb::is_admin() {
                self.start_elevation("--elevated-net-restore");
            } else {
                match stf::netcfg::restore_previous() {
                    Ok(message) => self.status = message,
                    Err(err) => self.hub.lock().unwrap_or_else(|e| e.into_inner()).last_error = err.message,
                }
            }
        }
    }

    fn fill_adapter(&mut self, adapter: stf::netcfg::AdapterInfo) {
        self.adapter_name = adapter.name;
        self.net_ip = adapter.ipv4;
        self.net_mask = adapter.mask;
        self.net_gateway = adapter.gateway;
        self.net_dns1 = adapter.dns.first().cloned().unwrap_or_default();
        self.net_dns2 = adapter.dns.get(1).cloned().unwrap_or_default();
        self.net_confirm = false;
    }

    fn net_request(&self) -> stf::netcfg::StaticRequest {
        stf::netcfg::StaticRequest {
            adapter: self.adapter_name.clone(),
            ipv4: self.net_ip.clone(),
            mask: self.net_mask.clone(),
            gateway: self.net_gateway.clone(),
            dns1: self.net_dns1.clone(),
            dns2: self.net_dns2.clone(),
        }
    }

    fn ui_smb1(&mut self, ui: &mut egui::Ui) {
        ui.heading("SMB1（進階）");
        ui.colored_label(
            Color32::from_rgb(140, 80, 20),
            "SMB1 是過時協定，有安全風險。只有無法改用 FTP 的舊機型才考慮開啟。變更後通常需要重新開機才會生效。StF 不會自動重新開機。",
        );
        ui.label(format!("目前狀態：{}", self.smb1_status));
        ui.horizontal(|ui| {
            if ui.button("檢查 SMB1 狀態").clicked() {
                match stf::smb1::query_status() {
                    Ok(state) => self.smb1_status = state.label().into(),
                    Err(err) => self.smb1_status = err.message,
                }
            }
            if ui.button("開啟 SMB1").clicked() {
                self.change_smb1(true);
            }
            if ui.button("關閉 SMB1").clicked() {
                self.change_smb1(false);
            }
        });
    }

    fn change_smb1(&mut self, enable: bool) {
        if !smb::is_admin() {
            let arg = if enable { "--elevated-smb1-on" } else { "--elevated-smb1-off" };
            self.start_elevation(arg);
            return;
        }
        match stf::smb1::set_enabled(enable) {
            Ok(state) => {
                self.smb1_status = state.label().into();
                self.status = "SMB1 設定已送出。通常需要重新開機後才會生效。".into();
            }
            Err(err) => self.hub.lock().unwrap_or_else(|e| e.into_inner()).last_error = err.message,
        }
    }
}

fn scroll_page(ui: &mut egui::Ui, id: &str, add: impl FnOnce(&mut egui::Ui)) {
    // The status bar sits directly under the central panel. Leave a gap so the last row
    // can scroll fully into view instead of being covered.
    let max_h = (ui.available_height() - 28.0).max(48.0);
    egui::ScrollArea::vertical()
        .id_salt(id)
        .auto_shrink([false, false])
        .max_height(max_h)
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded)
        .show(ui, |ui| {
            add(ui);
            ui.add_space(12.0);
        });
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

fn format_size(size: u64) -> String {
    if size >= 1024 * 1024 {
        format!("{:.1} MB", size as f64 / (1024.0 * 1024.0))
    } else if size >= 1024 {
        format!("{:.0} KB", size as f64 / 1024.0)
    } else {
        format!("{size} B")
    }
}

fn ellipsize_name(name: &str, width: f32, ui: &egui::Ui) -> String {
    let font = egui::TextStyle::Body.resolve(ui.style());
    let full = ui.fonts(|f| f.layout_no_wrap(name.to_string(), font.clone(), Color32::WHITE).size().x);
    if full <= width {
        return name.to_string();
    }
    let ext = std::path::Path::new(name)
        .extension()
        .map(|s| format!(".{}", s.to_string_lossy()))
        .unwrap_or_default();
    let stem = name.strip_suffix(&ext).unwrap_or(name);
    let mut chars: Vec<char> = stem.chars().collect();
    while !chars.is_empty() {
        chars.pop();
        let candidate = format!("{}…{}", chars.iter().collect::<String>(), ext);
        let w = ui.fonts(|f| {
            f.layout_no_wrap(candidate.clone(), font.clone(), Color32::WHITE)
                .size()
                .x
        });
        if w <= width {
            return candidate;
        }
    }
    format!("…{ext}")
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

fn remember_main_window() {
    #[cfg(windows)]
    unsafe {
        let title: Vec<u16> = "StF 掃描到資料夾\0".encode_utf16().collect();
        let hwnd = windows_sys::Win32::UI::WindowsAndMessaging::FindWindowW(std::ptr::null(), title.as_ptr());
        if !hwnd.is_null() {
            MAIN_HWND.store(hwnd as isize, Ordering::SeqCst);
        }
    }
}

fn show_main_window() {
    remember_main_window();
    #[cfg(windows)]
    unsafe {
        let hwnd = MAIN_HWND.load(Ordering::SeqCst) as windows_sys::Win32::Foundation::HWND;
        if !hwnd.is_null() {
            use windows_sys::Win32::UI::WindowsAndMessaging::{
                BringWindowToTop, SetForegroundWindow, ShowWindow, SW_RESTORE, SW_SHOW,
            };
            ShowWindow(hwnd, SW_SHOW);
            ShowWindow(hwnd, SW_RESTORE);
            BringWindowToTop(hwnd);
            SetForegroundWindow(hwnd);
        }
    }
    if let Some(ctx) = UI_CTX.get() {
        ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
        ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        ctx.request_repaint();
    }
}

fn quit_from_tray() {
    QUITTING.store(true, Ordering::SeqCst);
    remember_main_window();
    #[cfg(windows)]
    unsafe {
        let hwnd = MAIN_HWND.load(Ordering::SeqCst) as windows_sys::Win32::Foundation::HWND;
        if !hwnd.is_null() {
            windows_sys::Win32::UI::WindowsAndMessaging::PostMessageW(
                hwnd,
                windows_sys::Win32::UI::WindowsAndMessaging::WM_CLOSE,
                0,
                0,
            );
        }
    }
    if let Some(ctx) = UI_CTX.get() {
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        ctx.request_repaint();
    }
    std::thread::spawn(|| {
        std::thread::sleep(Duration::from_secs(2));
        std::process::exit(0);
    });
}

fn install_tray_handlers() {
    tray_icon::TrayIconEvent::set_event_handler(Some(|event| {
        let left_up = matches!(
            event,
            tray_icon::TrayIconEvent::Click {
                button: tray_icon::MouseButton::Left,
                button_state: tray_icon::MouseButtonState::Up,
                ..
            }
        );
        let left_double = matches!(
            event,
            tray_icon::TrayIconEvent::DoubleClick {
                button: tray_icon::MouseButton::Left,
                ..
            }
        );
        if left_up || left_double {
            show_main_window();
        }
    }));
    tray_icon::menu::MenuEvent::set_event_handler(Some(|event: tray_icon::menu::MenuEvent| {
        match event.id.0.as_str() {
            "show" => show_main_window(),
            "quit" => quit_from_tray(),
            _ => {}
        }
    }));
}

fn scan_folder_for_watch() -> PathBuf {
    if let Ok(folder) = std::env::var("STF_SCAN_FOLDER") {
        return PathBuf::from(folder);
    }
    AppConfig::load()
        .map(|cfg| PathBuf::from(cfg.scan_folder))
        .unwrap_or_else(|_| PathBuf::from("."))
}

fn start_hidden_workers(hub: Arc<Mutex<ServiceHub>>) {
    std::thread::spawn(|| {
        let mut tracker = ArrivalTracker::default();
        loop {
            if QUITTING.load(Ordering::SeqCst) {
                break;
            }
            let folder = scan_folder_for_watch();
            let ready = tracker.poll_ready(&folder);
            if !ready.is_empty() {
                if let Ok(dir) = std::env::var("STF_DATA_DIR") {
                    let _ = std::fs::write(
                        PathBuf::from(dir).join("hidden-arrival.txt"),
                        ready.len().to_string(),
                    );
                }
                if let Some(ctx) = UI_CTX.get() {
                    ctx.request_repaint();
                }
            }
            std::thread::sleep(Duration::from_millis(700));
        }
    });
    let watch_hub = hub.clone();
    std::thread::spawn(move || loop {
        if QUITTING.load(Ordering::SeqCst) {
            break;
        }
        let mut cfg = AppConfig::load().unwrap_or_default();
        if let Ok(folder) = std::env::var("STF_SCAN_FOLDER") {
            cfg.scan_folder = folder.into();
        }
        if let Ok(mut guard) = watch_hub.lock() {
            guard.watch_servers(&cfg);
        }
        std::thread::sleep(Duration::from_secs(2));
    });
    let health_hub = hub;
    std::thread::spawn(move || {
        health::wait_for_network(health::startup_wait());
        run_hidden_check("startup", &health_hub);
        loop {
            if QUITTING.load(Ordering::SeqCst) {
                break;
            }
            if health::take_coalesced_change(Duration::from_secs(6)) {
                run_hidden_check("network", &health_hub);
            }
            std::thread::sleep(Duration::from_millis(200));
        }
    });
}

fn run_hidden_check(reason: &str, hub: &Arc<Mutex<ServiceHub>>) {
    let cfg = AppConfig::load().unwrap_or_default();
    let mut hub_view = ServiceHub::default();
    if let Ok(guard) = hub.lock() {
        hub_view.sftp_running = guard.sftp_running;
        hub_view.ftp_running = guard.ftp_running;
    }
    let hub = hub_view;
    let mut memory = HealthMemory::default();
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
    let _ = health::run_check(&cfg, &hub, reason, &mut memory);
    if let Some(ctx) = UI_CTX.get() {
        ctx.request_repaint();
    }
}

pub fn start_background_wake(instance: &InstanceGuard, ctx_ready: bool) {
    let _ = ctx_ready;
    #[cfg(windows)]
    {
        let event = instance.show_event() as isize;
        if event != 0 {
            std::thread::spawn(move || loop {
                let signaled = unsafe {
                    windows_sys::Win32::System::Threading::WaitForSingleObject(
                        event as windows_sys::Win32::Foundation::HANDLE,
                        1000,
                    ) == windows_sys::Win32::Foundation::WAIT_OBJECT_0
                };
                if signaled {
                    show_main_window();
                }
                if let Some(ctx) = UI_CTX.get() {
                    ctx.request_repaint();
                }
            });
        }
    }
    #[cfg(not(windows))]
    {
        let _ = instance;
    }
    if std::env::var("STF_CI_TRAY_EVENTS").ok().as_deref() == Some("1") {
        std::thread::spawn(|| listen_ci_tray_events());
    }
}

#[cfg(windows)]
fn listen_ci_tray_events() {
    use windows_sys::Win32::Foundation::{CloseHandle, WAIT_OBJECT_0};
    use windows_sys::Win32::System::Threading::{CreateEventW, WaitForSingleObject};
    let names = [
        ("Local\\StF-TestTray\0", 1u8),
        ("Local\\StF-TestMenuShow\0", 2u8),
        ("Local\\StF-TestMenuQuit\0", 3u8),
    ];
    let mut handles = Vec::new();
    for (name, _) in names {
        let wide: Vec<u16> = name.encode_utf16().collect();
        let handle = unsafe { CreateEventW(std::ptr::null(), 0, 0, wide.as_ptr()) };
        handles.push(handle);
    }
    loop {
        for (index, handle) in handles.iter().enumerate() {
            if handle.is_null() {
                continue;
            }
            let signaled = unsafe { WaitForSingleObject(*handle, 0) == WAIT_OBJECT_0 };
            if signaled {
                match index {
                    0 | 1 => show_main_window(),
                    _ => quit_from_tray(),
                }
            }
        }
        std::thread::sleep(Duration::from_millis(100));
        if QUITTING.load(Ordering::SeqCst) {
            break;
        }
    }
    for handle in handles {
        if !handle.is_null() {
            unsafe { CloseHandle(handle) };
        }
    }
}

#[cfg(not(windows))]
fn listen_ci_tray_events() {}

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

pub fn run_gui(cfg: AppConfig, start_hidden: bool, instance: &InstanceGuard) -> eframe::Result<()> {
    start_background_wake(instance, true);
    let mut viewport = egui::ViewportBuilder::default()
        .with_inner_size([1180.0, 760.0])
        .with_min_inner_size([760.0, 520.0])
        .with_title("StF 掃描到資料夾");
    if let Ok(scale) = std::env::var("STF_WINDOW") {
        if scale == "narrow" {
            viewport = viewport.with_inner_size([760.0, 520.0]);
        }
    }
    if start_hidden {
        viewport = viewport.with_visible(false);
    }
    // HardwareAcceleration only affects glow. wgpu does not treat Off as "use WARP".
    // DX12 is enabled separately so a machine without a GPU can use the WARP adapter.
    // LowPower lets wgpu accept that software adapter when no faster adapter exists.
    let mut wgpu_options = eframe::egui_wgpu::WgpuConfiguration::default();
    wgpu_options.power_preference = wgpu::PowerPreference::LowPower;
    let attempts = [
        (eframe::Renderer::Wgpu, eframe::HardwareAcceleration::Preferred),
        (eframe::Renderer::Glow, eframe::HardwareAcceleration::Preferred),
        (eframe::Renderer::Glow, eframe::HardwareAcceleration::Off),
    ];
    let mut last = String::new();
    for (renderer, accel) in attempts {
        // eframe keeps the winit event loop in thread-local storage and reuses it,
        // so a later renderer attempt does not create a second event loop.
        let options = eframe::NativeOptions {
            viewport: viewport.clone(),
            renderer,
            hardware_acceleration: accel,
            wgpu_options: wgpu_options.clone(),
            ..Default::default()
        };
        let cfg2 = cfg.clone();
        match eframe::run_native(
            "StF 掃描到資料夾",
            options,
            Box::new(move |cc| Ok(Box::new(StfApp::new(cc, cfg2, None, start_hidden)))),
        ) {
            Ok(()) => return Ok(()),
            Err(e) => {
                let text = e.to_string();
                if text.contains("RecreationAttempt") {
                    last = format!("{text}；這個程序不能再建立第二個視窗迴圈。");
                    break;
                }
                last = text;
            }
        }
    }
    Err(eframe::Error::AppCreation(last.into()))
}
