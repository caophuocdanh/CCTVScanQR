use crate::config::AppConfig;
use crate::db::Database;
use crate::logging::LogBuffer;
use crate::os_win::{
    check_firewall_rule, get_autostart_status, get_lan_ips, is_port_available, open_folder,
    open_url, set_autostart, set_firewall_rule, AutostartStatus,
};
use crate::paths::AppPaths;
use crate::server::{run_server, shutdown_handle, AppState};
use crate::single_instance::WakeupEvent;
use crate::version::{APP_NAME, APP_VERSION};
use eframe::egui;
use qrcode::{Color as QrColor, QrCode};
use std::fs;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Receiver;
use std::sync::{Arc, Mutex, RwLock};
use std::time::Instant;
use tokio::runtime::Runtime;
use tracing::{error, info, warn};
use tray_icon::menu::{Menu, MenuEvent, MenuItem};
use tray_icon::{
    Icon as TrayIconData, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent,
};
use uuid::Uuid;

// Windows 10 Fluent Light Palette
const WIN10_BG: egui::Color32 = egui::Color32::from_rgb(243, 243, 243); // #F3F3F3
const WIN10_SURFACE: egui::Color32 = egui::Color32::from_rgb(255, 255, 255); // #FFFFFF
const WIN10_BORDER: egui::Color32 = egui::Color32::from_rgb(225, 223, 221); // #E1DFDD
const WIN10_CTRL_BORDER: egui::Color32 = egui::Color32::from_rgb(138, 136, 134); // #8A8886
const WIN10_ACCENT: egui::Color32 = egui::Color32::from_rgb(0, 120, 212); // #0078D4
const WIN10_GREEN: egui::Color32 = egui::Color32::from_rgb(16, 124, 16); // #107C10
const WIN10_RED: egui::Color32 = egui::Color32::from_rgb(209, 52, 56); // #D13438
const WIN10_AMBER: egui::Color32 = egui::Color32::from_rgb(202, 80, 16); // #CA5010
const WIN10_TEXT: egui::Color32 = egui::Color32::from_rgb(32, 31, 30); // #201F1E
const WIN10_MUTED: egui::Color32 = egui::Color32::from_rgb(96, 94, 92); // #605E5C
const WIN10_BTN_SEC: egui::Color32 = egui::Color32::from_rgb(255, 255, 255);

pub struct ServerRuntime {
    pub running: bool,
    pub started_at: Option<Instant>,
    pub handle: Option<axum_server::Handle>,
    pub last_error: Option<String>,
}

pub struct ControlPanelApp {
    paths: AppPaths,
    db: Database,
    config: Arc<RwLock<AppConfig>>,
    log_buffer: LogBuffer,
    rt: Arc<Runtime>,
    server_state: Arc<Mutex<ServerRuntime>>,
    wakeup_rx: Receiver<WakeupEvent>,

    port_input: String,
    log_filter: String,
    auto_scroll: bool,
    status_banner: Option<(bool, String)>,
    firewall_open: bool,
    autostart_status: AutostartStatus,
    lan_ip: String,
    qr_texture: Option<(String, egui::TextureHandle)>,

    _tray_icon: Option<TrayIcon>,
    force_exit: Arc<AtomicBool>,
    start_minimized: bool,
    applied_initial_minimize: bool,
}

fn setup_win10_fonts_and_style(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();

    let proportional_candidates = [
        r"C:\Windows\Fonts\segoeui.ttf",
        r"C:\Windows\Fonts\arial.ttf",
        r"C:\Windows\Fonts\tahoma.ttf",
    ];
    for path in proportional_candidates {
        if let Ok(bytes) = fs::read(path) {
            fonts
                .font_data
                .insert("win_ui".to_owned(), egui::FontData::from_owned(bytes));
            fonts
                .families
                .entry(egui::FontFamily::Proportional)
                .or_default()
                .insert(0, "win_ui".to_owned());
            break;
        }
    }

    let mono_candidates = [
        r"C:\Windows\Fonts\consola.ttf",
        r"C:\Windows\Fonts\lucon.ttf",
    ];
    for path in mono_candidates {
        if let Ok(bytes) = fs::read(path) {
            fonts
                .font_data
                .insert("win_mono".to_owned(), egui::FontData::from_owned(bytes));
            fonts
                .families
                .entry(egui::FontFamily::Monospace)
                .or_default()
                .insert(0, "win_mono".to_owned());
            break;
        }
    }

    ctx.set_fonts(fonts);

    let mut visuals = egui::Visuals::light();
    let win_round = egui::Rounding::same(3.0);
    visuals.window_rounding = win_round;
    visuals.menu_rounding = win_round;
    visuals.panel_fill = WIN10_BG;
    visuals.extreme_bg_color = WIN10_SURFACE;
    visuals.faint_bg_color = egui::Color32::from_rgb(250, 249, 248);
    visuals.selection.bg_fill = WIN10_ACCENT;
    visuals.selection.stroke = egui::Stroke::new(1.5_f32, egui::Color32::WHITE);

    visuals.widgets.noninteractive.bg_fill = WIN10_SURFACE;
    visuals.widgets.noninteractive.bg_stroke = egui::Stroke::new(1.0_f32, WIN10_BORDER);
    visuals.widgets.noninteractive.fg_stroke = egui::Stroke::new(1.0_f32, WIN10_TEXT);
    visuals.widgets.noninteractive.rounding = win_round;

    visuals.widgets.inactive.bg_fill = WIN10_BTN_SEC;
    visuals.widgets.inactive.bg_stroke = egui::Stroke::new(1.0_f32, WIN10_CTRL_BORDER);
    visuals.widgets.inactive.fg_stroke = egui::Stroke::new(1.0_f32, WIN10_TEXT);
    visuals.widgets.inactive.rounding = win_round;

    visuals.widgets.hovered.bg_fill = egui::Color32::from_rgb(237, 235, 233);
    visuals.widgets.hovered.bg_stroke = egui::Stroke::new(1.0_f32, WIN10_TEXT);
    visuals.widgets.hovered.fg_stroke = egui::Stroke::new(1.0_f32, WIN10_TEXT);
    visuals.widgets.hovered.rounding = win_round;

    visuals.widgets.active.bg_fill = egui::Color32::from_rgb(225, 223, 221);
    visuals.widgets.active.bg_stroke = egui::Stroke::new(1.5_f32, WIN10_ACCENT);
    visuals.widgets.active.fg_stroke = egui::Stroke::new(1.0_f32, WIN10_TEXT);
    visuals.widgets.active.rounding = win_round;

    ctx.set_visuals(visuals);

    let mut style = (*ctx.style()).clone();
    style.spacing.item_spacing = egui::vec2(8.0, 8.0);
    style.spacing.button_padding = egui::vec2(14.0, 7.0);
    style.spacing.interact_size = egui::vec2(40.0, 32.0);
    style.text_styles.insert(
        egui::TextStyle::Heading,
        egui::FontId::new(19.0, egui::FontFamily::Proportional),
    );
    style.text_styles.insert(
        egui::TextStyle::Body,
        egui::FontId::new(14.0, egui::FontFamily::Proportional),
    );
    style.text_styles.insert(
        egui::TextStyle::Button,
        egui::FontId::new(13.5, egui::FontFamily::Proportional),
    );
    style.text_styles.insert(
        egui::TextStyle::Small,
        egui::FontId::new(12.5, egui::FontFamily::Proportional),
    );
    style.text_styles.insert(
        egui::TextStyle::Monospace,
        egui::FontId::new(13.0, egui::FontFamily::Monospace),
    );
    ctx.set_style(style);
}

fn win10_card() -> egui::Frame {
    egui::Frame::none()
        .fill(WIN10_SURFACE)
        .stroke(egui::Stroke::new(1.0_f32, WIN10_BORDER))
        .rounding(egui::Rounding::same(4.0))
        .inner_margin(egui::Margin::same(14.0))
}

fn win10_primary_btn(ui: &mut egui::Ui, label: &str, fill: egui::Color32) -> egui::Response {
    ui.add(
        egui::Button::new(
            egui::RichText::new(label)
                .size(13.5)
                .strong()
                .color(egui::Color32::WHITE),
        )
        .fill(fill)
        .stroke(egui::Stroke::NONE)
        .rounding(egui::Rounding::same(3.0))
        .min_size(egui::vec2(0.0, 32.0)),
    )
}

fn win10_secondary_btn(ui: &mut egui::Ui, label: &str) -> egui::Response {
    ui.add(
        egui::Button::new(egui::RichText::new(label).size(13.5).color(WIN10_TEXT))
            .fill(WIN10_BTN_SEC)
            .stroke(egui::Stroke::new(1.0_f32, WIN10_CTRL_BORDER))
            .rounding(egui::Rounding::same(3.0))
            .min_size(egui::vec2(0.0, 32.0)),
    )
}

/// Windows 10 Settings pill toggle switch
fn win10_toggle(ui: &mut egui::Ui, value: &mut bool, label: &str) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        let w = 44.0_f32;
        let h = 22.0_f32;
        let (rect, resp) = ui.allocate_exact_size(egui::vec2(w, h), egui::Sense::click());
        if resp.clicked() {
            *value = !*value;
            changed = true;
        }
        let painter = ui.painter();
        let pill_round = egui::Rounding::same(11.0);
        if *value {
            painter.rect_filled(rect, pill_round, WIN10_ACCENT);
            let center = egui::pos2(rect.max.x - 11.0, rect.center().y);
            painter.circle_filled(center, 6.5, egui::Color32::WHITE);
        } else {
            painter.rect_filled(rect, pill_round, egui::Color32::WHITE);
            painter.rect_stroke(
                rect,
                pill_round,
                egui::Stroke::new(1.5_f32, WIN10_MUTED),
            );
            let center = egui::pos2(rect.min.x + 11.0, rect.center().y);
            painter.circle_filled(center, 5.5, WIN10_MUTED);
        }

        let state_txt = if *value { "Bật" } else { "Tắt" };
        let state_col = if *value { WIN10_ACCENT } else { WIN10_MUTED };
        ui.label(egui::RichText::new(state_txt).size(13.0).strong().color(state_col));

        if ui
            .add(
                egui::Label::new(egui::RichText::new(label).size(13.5).color(WIN10_TEXT))
                    .sense(egui::Sense::click()),
            )
            .clicked()
        {
            *value = !*value;
            changed = true;
        }
    });
    changed
}

impl ControlPanelApp {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        ctx: &egui::Context,
        paths: AppPaths,
        db: Database,
        config: Arc<RwLock<AppConfig>>,
        log_buffer: LogBuffer,
        rt: Arc<Runtime>,
        wakeup_rx: Receiver<WakeupEvent>,
        start_minimized: bool,
    ) -> Self {
        setup_win10_fonts_and_style(ctx);

        let cfg_snap = config.read().unwrap_or_else(|e| e.into_inner()).clone();
        let firewall_open = check_firewall_rule(cfg_snap.port);
        let autostart_status = get_autostart_status(&paths.exe_path);
        let lan_ip = get_lan_ips()
            .into_iter()
            .next()
            .unwrap_or_else(|| "127.0.0.1".to_string());

        let tray_show = MenuItem::new("Mở Control Panel", true, None);
        let tray_toggle = MenuItem::new("Bật / Tắt Server", true, None);
        let tray_exit = MenuItem::new("Thoát hoàn toàn", true, None);

        let tray_show_id = tray_show.id().clone();
        let tray_toggle_id = tray_toggle.id().clone();
        let tray_exit_id = tray_exit.id().clone();

        let menu = Menu::new();
        let _ = menu.append(&tray_show);
        let _ = menu.append(&tray_toggle);
        let _ = menu.append(&tray_exit);

        let tray_icon = build_tray_icon().and_then(|icon| {
            TrayIconBuilder::new()
                .with_menu(Box::new(menu))
                .with_tooltip(format!("{APP_NAME} ({APP_VERSION})"))
                .with_icon(icon)
                .build()
                .ok()
        });

        let server_state = Arc::new(Mutex::new(ServerRuntime {
            running: false,
            started_at: None,
            handle: None,
            last_error: None,
        }));
        let force_exit = Arc::new(AtomicBool::new(false));

        // Register immediate event handlers so Tray works even when window is hidden in background
        {
            let ctx_show = ctx.clone();
            let ctx_toggle = ctx.clone();
            let ctx_exit = ctx.clone();
            let srv_toggle = server_state.clone();
            let srv_exit = server_state.clone();
            let force_exit_flag = force_exit.clone();
            let paths_toggle = paths.clone();
            let db_toggle = db.clone();
            let cfg_toggle = config.clone();
            let rt_toggle = rt.clone();

            MenuEvent::set_event_handler(Some(move |event: MenuEvent| {
                if event.id == tray_show_id {
                    restore_window(&ctx_show);
                } else if event.id == tray_toggle_id {
                    let handle = {
                        let mut st = srv_toggle.lock().unwrap_or_else(|e| e.into_inner());
                        if st.running {
                            st.running = false;
                            st.started_at = None;
                            st.handle.take()
                        } else {
                            None
                        }
                    };
                    if let Some(h) = handle {
                        shutdown_handle(&h);
                        info!("Đã dừng Web Server từ System Tray.");
                    } else {
                        spawn_server_bg(
                            &rt_toggle,
                            &srv_toggle,
                            &db_toggle,
                            &paths_toggle,
                            &cfg_toggle,
                        );
                    }
                    ctx_toggle.request_repaint();
                } else if event.id == tray_exit_id {
                    force_exit_flag.store(true, Ordering::SeqCst);
                    let handle = {
                        let mut st = srv_exit.lock().unwrap_or_else(|e| e.into_inner());
                        st.running = false;
                        st.started_at = None;
                        st.handle.take()
                    };
                    if let Some(h) = handle {
                        shutdown_handle(&h);
                    }
                    ctx_exit.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                    ctx_exit.send_viewport_cmd(egui::ViewportCommand::Close);
                    ctx_exit.request_repaint();
                    std::thread::spawn(|| {
                        std::thread::sleep(std::time::Duration::from_millis(450));
                        std::process::exit(0);
                    });
                }
            }));

            let ctx_tray = ctx.clone();
            TrayIconEvent::set_event_handler(Some(move |event: TrayIconEvent| {
                let should_show = matches!(
                    event,
                    TrayIconEvent::DoubleClick {
                        button: MouseButton::Left,
                        ..
                    } | TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    }
                );
                if should_show {
                    restore_window(&ctx_tray);
                }
            }));
        }

        let (ui_wakeup_tx, ui_wakeup_rx) = std::sync::mpsc::channel();
        {
            let ctx_wake = ctx.clone();
            std::thread::spawn(move || {
                while let Ok(ev) = wakeup_rx.recv() {
                    let _ = ui_wakeup_tx.send(ev);
                    restore_window(&ctx_wake);
                }
            });
        }

        let mut app = Self {
            paths,
            db,
            config,
            log_buffer,
            rt,
            server_state,
            wakeup_rx: ui_wakeup_rx,
            port_input: cfg_snap.port.to_string(),
            log_filter: "ALL".to_string(),
            auto_scroll: true,
            status_banner: None,
            firewall_open,
            autostart_status,
            lan_ip,
            qr_texture: None,
            _tray_icon: tray_icon,
            force_exit,
            start_minimized,
            applied_initial_minimize: false,
        };

        app.start_server();
        app
    }

    fn urls(&self) -> (String, String) {
        let cfg = self.config.read().unwrap_or_else(|e| e.into_inner());
        let scheme = if cfg.https_enabled { "https" } else { "http" };
        let token_q = if cfg.auth_enabled {
            format!("?token={}", cfg.auth_token)
        } else {
            String::new()
        };
        let local_url = format!("{scheme}://127.0.0.1:{}/{token_q}", cfg.port);
        let lan_url = format!("{scheme}://{}:{}/{token_q}", self.lan_ip, cfg.port);
        (local_url, lan_url)
    }

    fn start_server(&mut self) {
        {
            let st = self.server_state.lock().unwrap_or_else(|e| e.into_inner());
            if st.running {
                return;
            }
        }
        let cfg = self.config.read().unwrap_or_else(|e| e.into_inner()).clone();
        if !is_port_available(cfg.port) {
            let msg = format!(
                "Port {} đang bị chương trình khác sử dụng! Hãy đổi sang port khác (ví dụ 5006).",
                cfg.port
            );
            error!("{msg}");
            self.status_banner = Some((true, msg.clone()));
            let mut st = self.server_state.lock().unwrap_or_else(|e| e.into_inner());
            st.last_error = Some(msg);
            return;
        }

        let handle = axum_server::Handle::new();
        {
            let mut st = self.server_state.lock().unwrap_or_else(|e| e.into_inner());
            st.running = true;
            st.started_at = Some(Instant::now());
            st.handle = Some(handle.clone());
            st.last_error = None;
        }

        let app_state = AppState {
            db: self.db.clone(),
            paths: self.paths.clone(),
            config: self.config.clone(),
        };
        let srv_state_arc = self.server_state.clone();
        let port = cfg.port;
        let https = cfg.https_enabled;

        self.rt.spawn(async move {
            if let Err(e) = run_server(app_state, port, https, handle).await {
                error!("Server dừng với lỗi: {e}");
                let mut st = srv_state_arc.lock().unwrap_or_else(|e| e.into_inner());
                st.last_error = Some(e);
            }
            let mut st = srv_state_arc.lock().unwrap_or_else(|e| e.into_inner());
            st.running = false;
            st.started_at = None;
            st.handle = None;
        });

        self.status_banner = None;
    }

    fn stop_server(&mut self) {
        let handle = {
            let mut st = self.server_state.lock().unwrap_or_else(|e| e.into_inner());
            st.running = false;
            st.started_at = None;
            st.handle.take()
        };
        if let Some(h) = handle {
            shutdown_handle(&h);
            info!("Đã gửi lệnh dừng Web Server.");
        }
    }

    fn restart_server(&mut self) {
        self.stop_server();
        std::thread::sleep(std::time::Duration::from_millis(350));
        self.start_server();
    }

    fn apply_port(&mut self) {
        let Ok(new_port) = self.port_input.trim().parse::<u16>() else {
            self.status_banner = Some((true, "Port không hợp lệ (1024 - 65535).".to_string()));
            return;
        };
        if new_port < 1024 {
            self.status_banner = Some((true, "Vui lòng chọn Port >= 1024.".to_string()));
            return;
        }
        let was_running = self
            .server_state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .running;
        if was_running {
            self.stop_server();
            std::thread::sleep(std::time::Duration::from_millis(350));
        }
        if !is_port_available(new_port) {
            self.status_banner = Some((
                true,
                format!("Port {new_port} đang bận, không thể chuyển."),
            ));
            if was_running {
                self.start_server();
            }
            return;
        }
        {
            let mut cfg = self.config.write().unwrap_or_else(|e| e.into_inner());
            if cfg.port != new_port {
                cfg.last_firewall_port = Some(cfg.port);
                cfg.port = new_port;
            }
            let _ = cfg.save(&self.paths.config_path);
        }
        self.firewall_open = check_firewall_rule(new_port);
        info!("Đã đổi Port sang {new_port}");
        self.status_banner = Some((false, format!("Đã đổi Port sang {new_port}.")));
        if was_running {
            self.start_server();
        }
    }

    fn ensure_qr_texture(&mut self, ctx: &egui::Context, url: &str) {
        if let Some((cached_url, _)) = &self.qr_texture {
            if cached_url == url {
                return;
            }
        }
        if let Ok(code) = QrCode::new(url.as_bytes()) {
            let w = code.width();
            let scale = 4usize;
            let quiet = 2usize;
            let img_size = (w + quiet * 2) * scale;
            let mut pixels = vec![egui::Color32::WHITE; img_size * img_size];
            for y in 0..w {
                for x in 0..w {
                    if code[(x, y)] == QrColor::Dark {
                        for dy in 0..scale {
                            for dx in 0..scale {
                                let px = (x + quiet) * scale + dx;
                                let py = (y + quiet) * scale + dy;
                                pixels[py * img_size + px] = egui::Color32::BLACK;
                            }
                        }
                    }
                }
            }
            let color_img = egui::ColorImage {
                size: [img_size, img_size],
                pixels,
            };
            let tex = ctx.load_texture("lan_qr", color_img, egui::TextureOptions::NEAREST);
            self.qr_texture = Some((url.to_string(), tex));
        }
    }
}

impl eframe::App for ControlPanelApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        ctx.request_repaint_after(std::time::Duration::from_millis(300));

        if self.start_minimized && !self.applied_initial_minimize {
            self.applied_initial_minimize = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
        }

        if ctx.input(|i| i.viewport().close_requested()) && !self.force_exit.load(Ordering::SeqCst)
        {
            let min_tray = self
                .config
                .read()
                .unwrap_or_else(|e| e.into_inner())
                .minimize_to_tray;
            if min_tray {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
                info!("Đã thu gọn xuống System Tray (server vẫn chạy ngầm).");
            }
        }

        while let Ok(ev) = self.wakeup_rx.try_recv() {
            restore_window(ctx);
            let current = self.paths.exe_path.to_string_lossy().to_string();
            if !ev.caller_exe.eq_ignore_ascii_case(&current) {
                let msg = format!(
                    "Phát hiện mở app từ thư mục khác ({}). Đang hiển thị bản chính tại: {}",
                    ev.caller_exe, current
                );
                warn!("{msg}");
                self.status_banner = Some((true, msg));
            } else {
                info!("Đã khôi phục cửa sổ từ yêu cầu mở lại ứng dụng.");
            }
        }

        {
            let st = self.server_state.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(ref err) = st.last_error {
                if self.status_banner.as_ref().map(|(_, m)| m) != Some(err) {
                    self.status_banner = Some((true, err.clone()));
                }
            }
        }

        let (local_url, lan_url) = self.urls();
        self.ensure_qr_texture(ctx, &lan_url);

        egui::CentralPanel::default()
            .frame(
                egui::Frame::none()
                    .fill(WIN10_BG)
                    .inner_margin(egui::Margin::same(14.0)),
            )
            .show(ctx, |ui| {
                // WINDOWS 10 CLEAN HEADER CARD
                win10_card().show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new(APP_NAME)
                                .size(19.0)
                                .strong()
                                .color(WIN10_TEXT),
                        );
                        egui::Frame::none()
                            .fill(WIN10_BG)
                            .stroke(egui::Stroke::new(1.0_f32, WIN10_BORDER))
                            .rounding(egui::Rounding::same(3.0))
                            .inner_margin(egui::Margin::symmetric(8.0, 3.0))
                            .show(ui, |ui| {
                                ui.label(
                                    egui::RichText::new(APP_VERSION)
                                        .size(12.0)
                                        .color(WIN10_MUTED),
                                );
                            });

                        ui.with_layout(
                            egui::Layout::right_to_left(egui::Align::Center),
                            |ui| {
                                if win10_primary_btn(ui, "Thoát hẳn", WIN10_RED).clicked() {
                                    self.force_exit.store(true, Ordering::SeqCst);
                                    self.stop_server();
                                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                                }

                                let st = self
                                    .server_state
                                    .lock()
                                    .unwrap_or_else(|e| e.into_inner());
                                let (bg, fg, label) = if st.running {
                                    let secs = st
                                        .started_at
                                        .map(|t| t.elapsed().as_secs())
                                        .unwrap_or(0);
                                    (
                                        egui::Color32::from_rgb(223, 246, 221),
                                        WIN10_GREEN,
                                        format!("Đang chạy ({secs}s)"),
                                    )
                                } else {
                                    (
                                        egui::Color32::from_rgb(253, 231, 233),
                                        WIN10_RED,
                                        "Đã dừng".to_string(),
                                    )
                                };
                                egui::Frame::none()
                                    .fill(bg)
                                    .rounding(egui::Rounding::same(3.0))
                                    .inner_margin(egui::Margin::symmetric(12.0, 5.0))
                                    .show(ui, |ui| {
                                        ui.label(
                                            egui::RichText::new(label)
                                                .size(13.0)
                                                .strong()
                                                .color(fg),
                                        );
                                    });
                            },
                        );
                    });
                });

                if let Some((is_err, banner)) = &self.status_banner {
                    ui.add_space(6.0);
                    let (bg, fg) = if *is_err {
                        (egui::Color32::from_rgb(253, 231, 233), WIN10_RED)
                    } else {
                        (egui::Color32::from_rgb(222, 236, 249), WIN10_ACCENT)
                    };
                    egui::Frame::none()
                        .fill(bg)
                        .stroke(egui::Stroke::new(1.0_f32, fg))
                        .inner_margin(egui::Margin::symmetric(12.0, 8.0))
                        .rounding(egui::Rounding::same(3.0))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.label(egui::RichText::new(banner).strong().color(fg));
                            });
                        });
                }

                ui.add_space(8.0);

                // TWO COLUMNS: SERVER SETTINGS | WEBAPP ACCESS
                ui.columns(2, |cols| {
                    win10_card().show(&mut cols[0], |ui| {
                        ui.set_min_height(265.0);
                        ui.label(
                            egui::RichText::new("Điều khiển Server & Cấu hình")
                                .size(15.5)
                                .strong()
                                .color(WIN10_TEXT),
                        );
                        ui.add_space(6.0);

                        let running = self
                            .server_state
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .running;

                        ui.horizontal(|ui| {
                            if running {
                                if win10_primary_btn(ui, "Dừng Server", WIN10_RED).clicked() {
                                    self.stop_server();
                                }
                                if win10_secondary_btn(ui, "Khởi động lại").clicked() {
                                    self.restart_server();
                                }
                            } else if win10_primary_btn(ui, "Khởi động Server", WIN10_GREEN).clicked()
                            {
                                self.start_server();
                            }
                        });

                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            ui.label(egui::RichText::new("Cổng (Port):").color(WIN10_TEXT));
                            egui::Frame::none()
                                .fill(WIN10_SURFACE)
                                .stroke(egui::Stroke::new(1.0_f32, WIN10_CTRL_BORDER))
                                .rounding(egui::Rounding::same(3.0))
                                .inner_margin(egui::Margin::symmetric(8.0, 5.0))
                                .show(ui, |ui| {
                                    ui.add(
                                        egui::TextEdit::singleline(&mut self.port_input)
                                            .desired_width(86.0)
                                            .frame(false),
                                    );
                                });
                            if win10_primary_btn(ui, "Áp dụng Port", WIN10_ACCENT).clicked() {
                                self.apply_port();
                            }
                        });

                        ui.add_space(6.0);
                        let mut cfg_changed = false;
                        let mut need_restart = false;
                        {
                            let mut cfg = self.config.write().unwrap_or_else(|e| e.into_inner());
                            if win10_toggle(
                                ui,
                                &mut cfg.https_enabled,
                                "Bật HTTPS (cần cho Camera LAN)",
                            ) {
                                cfg_changed = true;
                                need_restart = true;
                            }
                            if win10_toggle(
                                ui,
                                &mut cfg.auth_enabled,
                                "Yêu cầu Bearer Token",
                            ) {
                                cfg_changed = true;
                            }
                            if win10_toggle(
                                ui,
                                &mut cfg.minimize_to_tray,
                                "Thu gọn xuống System Tray khi bấm X",
                            ) {
                                cfg_changed = true;
                            }
                            if cfg_changed {
                                let _ = cfg.save(&self.paths.config_path);
                            }
                        }
                        if need_restart && running {
                            self.restart_server();
                        }

                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            if win10_secondary_btn(ui, "Tạo lại Token").clicked() {
                                let mut cfg =
                                    self.config.write().unwrap_or_else(|e| e.into_inner());
                                cfg.auth_token = Uuid::new_v4().to_string().replace('-', "");
                                let _ = cfg.save(&self.paths.config_path);
                                info!("Đã tạo Bearer Token mới.");
                                self.status_banner =
                                    Some((false, "Đã tạo Bearer Token mới.".to_string()));
                            }
                            if win10_secondary_btn(ui, "Import JSON cũ").clicked() {
                                match self.db.import_legacy_json_files(&self.paths.exe_dir) {
                                    Ok(n) => {
                                        let msg = format!("Đã import {n} bản ghi từ JSON cũ.");
                                        info!("{msg}");
                                        self.status_banner = Some((false, msg));
                                    }
                                    Err(e) => {
                                        self.status_banner = Some((true, e.to_string()));
                                    }
                                }
                            }
                        });
                    });

                    win10_card().show(&mut cols[1], |ui| {
                        ui.set_min_height(265.0);
                        ui.label(
                            egui::RichText::new("Truy cập WebApp (PC & Điện thoại)")
                                .size(15.5)
                                .strong()
                                .color(WIN10_TEXT),
                        );
                        ui.add_space(6.0);

                        ui.horizontal(|ui| {
                            ui.vertical(|ui| {
                                ui.set_max_width(275.0);
                                ui.label(
                                    egui::RichText::new("Trên máy tính này:")
                                        .size(12.5)
                                        .color(WIN10_MUTED),
                                );
                                ui.label(
                                    egui::RichText::new(&local_url)
                                        .size(13.5)
                                        .monospace()
                                        .color(WIN10_ACCENT),
                                );
                                ui.add_space(8.0);
                                ui.label(
                                    egui::RichText::new("Trên điện thoại (cùng Wi-Fi):")
                                        .size(12.5)
                                        .color(WIN10_MUTED),
                                );
                                ui.label(
                                    egui::RichText::new(&lan_url)
                                        .size(13.5)
                                        .monospace()
                                        .color(WIN10_ACCENT),
                                );
                                ui.add_space(12.0);
                                ui.horizontal(|ui| {
                                    if win10_primary_btn(ui, "Mở WebApp", WIN10_ACCENT).clicked()
                                    {
                                        open_url(&local_url);
                                    }
                                    if win10_secondary_btn(ui, "Copy LAN URL").clicked() {
                                        ctx.copy_text(lan_url.clone());
                                        self.status_banner = Some((
                                            false,
                                            "Đã copy địa chỉ LAN vào clipboard.".to_string(),
                                        ));
                                    }
                                });
                            });

                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if let Some((_, tex)) = &self.qr_texture {
                                        egui::Frame::none()
                                            .fill(WIN10_SURFACE)
                                            .stroke(egui::Stroke::new(1.0_f32, WIN10_BORDER))
                                            .rounding(egui::Rounding::same(3.0))
                                            .inner_margin(6.0)
                                            .show(ui, |ui| {
                                                ui.image((tex.id(), egui::vec2(142.0, 142.0)));
                                            });
                                    }
                                },
                            );
                        });
                    });
                });

                ui.add_space(8.0);

                // WINDOWS OS & STORAGE CARD
                win10_card().show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        let mut auto_checked = matches!(
                            self.autostart_status,
                            AutostartStatus::EnabledMatching
                                | AutostartStatus::EnabledDifferentPath(_)
                        );
                        if win10_toggle(ui, &mut auto_checked, "Tự khởi động cùng Windows") {
                            match set_autostart(auto_checked, &self.paths.exe_path) {
                                Ok(()) => {
                                    self.autostart_status =
                                        get_autostart_status(&self.paths.exe_path);
                                    info!("Đã cập nhật Autostart = {auto_checked}");
                                }
                                Err(e) => {
                                    self.status_banner = Some((true, e));
                                }
                            }
                        }

                        if let AutostartStatus::EnabledDifferentPath(_) = &self.autostart_status {
                            if win10_primary_btn(ui, "Đồng bộ Autostart", WIN10_AMBER).clicked()
                            {
                                let _ = set_autostart(true, &self.paths.exe_path);
                                self.autostart_status = get_autostart_status(&self.paths.exe_path);
                            }
                        }

                        ui.separator();

                        let port = self
                            .config
                            .read()
                            .unwrap_or_else(|e| e.into_inner())
                            .port;
                        let (fw_text, fw_col) = if self.firewall_open {
                            (format!("Firewall Port {port}: Đang mở"), WIN10_GREEN)
                        } else {
                            (format!("Firewall Port {port}: Chưa mở"), WIN10_AMBER)
                        };
                        ui.label(egui::RichText::new(fw_text).strong().color(fw_col));

                        let (btn_text, btn_col) = if self.firewall_open {
                            ("Đóng Firewall", WIN10_RED)
                        } else {
                            ("Mở Firewall", WIN10_GREEN)
                        };
                        if win10_primary_btn(ui, btn_text, btn_col).clicked() {
                            let old_port = self
                                .config
                                .read()
                                .unwrap_or_else(|e| e.into_inner())
                                .last_firewall_port;
                            let target = !self.firewall_open;
                            match set_firewall_rule(port, target, old_port) {
                                Ok(()) => {
                                    if target {
                                        let mut cfg = self
                                            .config
                                            .write()
                                            .unwrap_or_else(|e| e.into_inner());
                                        cfg.last_firewall_port = None;
                                        let _ = cfg.save(&self.paths.config_path);
                                    }
                                    std::thread::sleep(std::time::Duration::from_millis(600));
                                    self.firewall_open = check_firewall_rule(port);
                                    info!("Đã cập nhật Firewall ({target}) cho port {port}");
                                }
                                Err(e) => self.status_banner = Some((true, e)),
                            }
                        }
                        if win10_secondary_btn(ui, "Kiểm tra lại").clicked() {
                            self.firewall_open = check_firewall_rule(port);
                        }
                    });

                    ui.add_space(6.0);
                    ui.horizontal_wrapped(|ui| {
                        let mode_tag = if self.paths.is_portable {
                            "PORTABLE"
                        } else {
                            "LOCALAPPDATA"
                        };
                        ui.label(
                            egui::RichText::new(format!(
                                "Dữ liệu [{mode_tag}]: {}",
                                self.paths.data_dir.display()
                            ))
                            .size(13.0)
                            .color(WIN10_MUTED),
                        );
                        if win10_secondary_btn(ui, "Mở thư mục dữ liệu").clicked() {
                            open_folder(&self.paths.data_dir);
                        }
                        if win10_secondary_btn(ui, "Mở thư mục Log").clicked() {
                            open_folder(&self.paths.logs_dir);
                        }
                    });
                });

                ui.add_space(8.0);

                // LOG VIEWER CARD
                win10_card().show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new("Nhật ký hoạt động (Logs)")
                                .size(15.0)
                                .strong()
                                .color(WIN10_TEXT),
                        );
                        ui.separator();
                        for lvl in ["ALL", "INFO", "WARN", "ERROR"] {
                            let active = self.log_filter == lvl;
                            let clicked = if active {
                                win10_primary_btn(ui, lvl, WIN10_ACCENT).clicked()
                            } else {
                                win10_secondary_btn(ui, lvl).clicked()
                            };
                            if clicked {
                                self.log_filter = lvl.to_string();
                            }
                        }
                        ui.with_layout(
                            egui::Layout::right_to_left(egui::Align::Center),
                            |ui| {
                                if win10_secondary_btn(ui, "Xóa Log").clicked() {
                                    self.log_buffer.clear();
                                }
                                win10_toggle(ui, &mut self.auto_scroll, "Tự cuộn");
                            },
                        );
                    });
                    ui.separator();
                    let logs = self.log_buffer.snapshot();
                    let avail_h = (ui.available_height() - 8.0).max(160.0);
                    egui::Frame::none()
                        .fill(egui::Color32::from_rgb(250, 249, 248))
                        .stroke(egui::Stroke::new(1.0_f32, WIN10_BORDER))
                        .rounding(egui::Rounding::same(3.0))
                        .inner_margin(egui::Margin::same(8.0))
                        .show(ui, |ui| {
                            ui.set_min_size(egui::vec2(ui.available_width(), avail_h - 16.0));
                            egui::ScrollArea::vertical()
                                .auto_shrink([false, false])
                                .min_scrolled_height(avail_h - 16.0)
                                .max_height(avail_h - 16.0)
                                .stick_to_bottom(self.auto_scroll)
                                .show(ui, |ui| {
                                    let mut shown = 0usize;
                                    for entry in &logs {
                                        if self.log_filter != "ALL"
                                            && entry.level != self.log_filter
                                        {
                                            continue;
                                        }
                                        shown += 1;
                                        let color = match entry.level.as_str() {
                                            "ERROR" => WIN10_RED,
                                            "WARN" => WIN10_AMBER,
                                            _ => WIN10_TEXT,
                                        };
                                        ui.add(
                                            egui::Label::new(
                                                egui::RichText::new(format!(
                                                    "[{}] {}",
                                                    entry.timestamp, entry.message
                                                ))
                                                .monospace()
                                                .color(color),
                                            )
                                            .wrap(),
                                        );
                                    }
                                    if shown == 0 {
                                        ui.label(
                                            egui::RichText::new("Chưa có log nào phù hợp bộ lọc.")
                                                .color(WIN10_MUTED),
                                        );
                                    }
                                });
                        });
                });
            });
    }
}

fn spawn_server_bg(
    rt: &Arc<Runtime>,
    server_state: &Arc<Mutex<ServerRuntime>>,
    db: &Database,
    paths: &AppPaths,
    config: &Arc<RwLock<AppConfig>>,
) {
    {
        let st = server_state.lock().unwrap_or_else(|e| e.into_inner());
        if st.running {
            return;
        }
    }
    let cfg = config.read().unwrap_or_else(|e| e.into_inner()).clone();
    if !is_port_available(cfg.port) {
        let msg = format!(
            "Port {} đang bị chương trình khác sử dụng! Hãy đổi sang port khác.",
            cfg.port
        );
        error!("{msg}");
        let mut st = server_state.lock().unwrap_or_else(|e| e.into_inner());
        st.last_error = Some(msg);
        return;
    }

    let handle = axum_server::Handle::new();
    {
        let mut st = server_state.lock().unwrap_or_else(|e| e.into_inner());
        st.running = true;
        st.started_at = Some(Instant::now());
        st.handle = Some(handle.clone());
        st.last_error = None;
    }

    let app_state = AppState {
        db: db.clone(),
        paths: paths.clone(),
        config: config.clone(),
    };
    let srv_state_arc = server_state.clone();
    let port = cfg.port;
    let https = cfg.https_enabled;

    rt.spawn(async move {
        if let Err(e) = run_server(app_state, port, https, handle).await {
            error!("Server dừng với lỗi: {e}");
            let mut st = srv_state_arc.lock().unwrap_or_else(|e| e.into_inner());
            st.last_error = Some(e);
        }
        let mut st = srv_state_arc.lock().unwrap_or_else(|e| e.into_inner());
        st.running = false;
        st.started_at = None;
        st.handle = None;
    });
}

fn restore_window(ctx: &egui::Context) {
    #[cfg(windows)]
    {
        use std::ffi::OsStr;
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            FindWindowW, SetForegroundWindow, ShowWindow, SW_RESTORE, SW_SHOW,
        };
        let title = format!("{APP_NAME} {APP_VERSION}");
        let wide: Vec<u16> = OsStr::new(&title).encode_wide().chain(Some(0)).collect();
        unsafe {
            let hwnd = FindWindowW(std::ptr::null(), wide.as_ptr());
            if !hwnd.is_null() {
                ShowWindow(hwnd, SW_SHOW);
                ShowWindow(hwnd, SW_RESTORE);
                SetForegroundWindow(hwnd);
            }
        }
    }
    ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
    ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
    ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
    ctx.request_repaint();
}

fn build_tray_icon() -> Option<TrayIconData> {
    let bytes = include_bytes!("../assets/app_icon.png");
    let img = image::load_from_memory(bytes).ok()?.to_rgba8();
    let (width, height) = img.dimensions();
    TrayIconData::from_rgba(img.into_raw(), width, height).ok()
}
