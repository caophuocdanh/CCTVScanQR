#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod config;
mod db;
mod exporter;
mod gui;
mod image_proc;
mod logging;
mod os_win;
mod paths;
mod scanner;
mod server;
mod single_instance;
mod tls;
mod version;

use crate::config::AppConfig;
use crate::db::Database;
use crate::gui::ControlPanelApp;
use crate::logging::init_logging;
use crate::paths::AppPaths;
use crate::single_instance::{acquire_or_notify, show_alert_already_running, AcquireResult};
use crate::version::{APP_NAME, APP_VERSION};
use std::sync::{mpsc, Arc, RwLock};
use tracing::info;

fn load_window_icon() -> Option<std::sync::Arc<eframe::egui::IconData>> {
    let bytes = include_bytes!("../assets/app_icon.png");
    let img = image::load_from_memory(bytes).ok()?.to_rgba8();
    let (width, height) = img.dimensions();
    Some(std::sync::Arc::new(eframe::egui::IconData {
        rgba: img.into_raw(),
        width,
        height,
    }))
}

fn main() {
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    let start_minimized = std::env::args().any(|a| a == "--minimized");

    let paths = match AppPaths::resolve() {
        Ok(p) => p,
        Err(e) => {
            eprintln!("Lỗi khởi tạo thư mục: {e}");
            return;
        }
    };

    let (wakeup_tx, wakeup_rx) = mpsc::channel();
    let _instance_guard = match acquire_or_notify(&paths, wakeup_tx) {
        AcquireResult::Primary(guard) => guard,
        AcquireResult::AlreadyRunning { notified } => {
            if !notified {
                show_alert_already_running();
            }
            return;
        }
    };

    let (log_buffer, _log_guard) = init_logging(&paths.logs_dir);
    info!("Khởi động {APP_NAME} {APP_VERSION} (Portable={})", paths.is_portable);

    let cfg = Arc::new(RwLock::new(AppConfig::load(&paths.config_path)));
    let db = match Database::open(&paths.db_path) {
        Ok(d) => d,
        Err(e) => {
            eprintln!("Lỗi mở SQLite: {e}");
            return;
        }
    };

    // Auto-import legacy JSON on very first run if DB has no customers
    if let Ok(custs) = db.list_customers(None) {
        if custs.is_empty() {
            if let Ok(n) = db.import_legacy_json_files(&paths.exe_dir) {
                if n > 0 {
                    info!("Đã tự động import {n} bản ghi từ JSON cũ.");
                }
            }
        }
    }

    let rt = Arc::new(
        tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .expect("Không khởi tạo được Tokio runtime"),
    );

    let mut viewport = eframe::egui::ViewportBuilder::default()
        .with_inner_size([980.0, 720.0])
        .with_min_inner_size([820.0, 600.0])
        .with_visible(!start_minimized)
        .with_title(format!("{APP_NAME} {APP_VERSION}"));
    if let Some(icon) = load_window_icon() {
        viewport = viewport.with_icon(icon);
    }

    let native_options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };

    let app_title = format!("{APP_NAME} {APP_VERSION}");
    let _ = eframe::run_native(
        &app_title,
        native_options,
        Box::new(move |cc| {
            Ok(Box::new(ControlPanelApp::new(
                &cc.egui_ctx,
                paths,
                db,
                cfg,
                log_buffer,
                rt,
                wakeup_rx,
                start_minimized,
            )))
        }),
    );
}
