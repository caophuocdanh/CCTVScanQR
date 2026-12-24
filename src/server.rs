use crate::config::AppConfig;
use crate::db::{
    CreateCustomerInput, CreateProjectInput, Database, DbError, ScanRecord, UpdateCustomerInput,
    UpdateProjectInput,
};
use crate::exporter::{export_customer_excel, export_project_excel};
use crate::image_proc::{load_image_with_exif, process_and_save_image};
use crate::paths::AppPaths;
use crate::scanner::decode_and_parse;
use crate::tls::ensure_tls_certs;
use crate::version::{APP_NAME, APP_VERSION};
use axum::body::Body;
use axum::extract::{DefaultBodyLimit, Multipart, Path as AxumPath, Query, Request, State};
use axum::http::{header, HeaderMap, HeaderValue, Method, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{Html, IntoResponse, Response};
use axum::routing::{get, patch, post};
use axum::{Json, Router};
use axum_server::tls_rustls::RustlsConfig;
use chrono::Local;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::fs;
use std::net::SocketAddr;
use std::sync::{Arc, RwLock};
use std::time::Duration;
use tower_http::cors::{Any, CorsLayer};
use tracing::{error, info};
use uuid::Uuid;

const WEB_INDEX_HTML: &str = include_str!("../web/index.html");
const FAVICON_ICO: &[u8] = include_bytes!("../assets/app.ico");
const APP_ICON_PNG: &[u8] = include_bytes!("../assets/app_icon.png");
const LOGO_IMOU: &[u8] = include_bytes!("../static/imou.png");
const LOGO_HIK: &[u8] = include_bytes!("../static/hik.png");
const LOGO_DAHUA: &[u8] = include_bytes!("../static/dahua.png");

#[derive(Clone)]
pub struct AppState {
    pub db: Database,
    pub paths: AppPaths,
    pub config: Arc<RwLock<AppConfig>>,
}

#[derive(Debug, Serialize)]
struct ErrorBody {
    error: ErrorDetail,
}

#[derive(Debug, Serialize)]
struct ErrorDetail {
    code: String,
    message: String,
    details: Option<Value>,
}

fn api_error(status: StatusCode, code: &str, message: impl Into<String>, details: Option<Value>) -> Response {
    let body = ErrorBody {
        error: ErrorDetail {
            code: code.to_string(),
            message: message.into(),
            details,
        },
    };
    (status, Json(body)).into_response()
}

fn db_err_to_response(err: DbError) -> Response {
    match err {
        DbError::NotFound(msg) => api_error(StatusCode::NOT_FOUND, "NOT_FOUND", msg, None),
        DbError::BadRequest(msg) => api_error(StatusCode::BAD_REQUEST, "BAD_REQUEST", msg, None),
        DbError::Conflict { message, existing } => api_error(
            StatusCode::CONFLICT,
            "DUPLICATE_SN",
            message,
            serde_json::to_value(existing).ok(),
        ),
        DbError::Internal(msg) => api_error(StatusCode::INTERNAL_SERVER_ERROR, "INTERNAL_ERROR", msg, None),
    }
}

async fn auth_middleware(
    State(state): State<AppState>,
    req: Request,
    next: Next,
) -> Response {
    let path = req.uri().path();
    let is_public = path == "/"
        || path.starts_with("/static/")
        || path == "/api/v1/health"
        || path == "/api/v1/capabilities"
        || path == "/api/v1/openapi.json"
        || path == "/api/v1/tls/cert.crt";

    if is_public {
        return next.run(req).await;
    }

    let (auth_enabled, expected_token) = {
        let cfg = state.config.read().unwrap_or_else(|e| e.into_inner());
        (cfg.auth_enabled, cfg.auth_token.clone())
    };

    if !auth_enabled {
        return next.run(req).await;
    }

    let provided = req
        .headers()
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.strip_prefix("Bearer "))
        .map(str::trim);

    if provided == Some(expected_token.as_str()) {
        next.run(req).await
    } else {
        api_error(
            StatusCode::UNAUTHORIZED,
            "UNAUTHORIZED",
            "Thiếu hoặc sai Bearer Token.",
            None,
        )
    }
}

pub fn build_router(state: AppState) -> Router {
    let cors = CorsLayer::new()
        .allow_origin(Any)
        .allow_methods([Method::GET, Method::POST, Method::PATCH, Method::DELETE, Method::OPTIONS])
        .allow_headers(Any);

    Router::new()
        .route("/", get(serve_webapp))
        .route("/favicon.ico", get(serve_favicon))
        .route("/static/app_icon.png", get(|| serve_static_png(APP_ICON_PNG)))
        .route("/static/imou.png", get(|| serve_static_png(LOGO_IMOU)))
        .route("/static/hik.png", get(|| serve_static_png(LOGO_HIK)))
        .route("/static/dahua.png", get(|| serve_static_png(LOGO_DAHUA)))
        .route("/api/v1/health", get(health_handler))
        .route("/api/v1/capabilities", get(capabilities_handler))
        .route("/api/v1/openapi.json", get(openapi_handler))
        .route("/api/v1/tls/cert.crt", get(download_cert_handler))
        .route("/api/v1/customers", get(list_customers).post(create_customer))
        .route(
            "/api/v1/customers/:id",
            get(get_customer).patch(update_customer).delete(delete_customer),
        )
        .route(
            "/api/v1/customers/:customer_id/projects",
            get(list_projects).post(create_project),
        )
        .route(
            "/api/v1/customers/:customer_id/export",
            post(export_customer_handler),
        )
        .route(
            "/api/v1/projects/:id",
            get(get_project).patch(update_project).delete(delete_project),
        )
        .route(
            "/api/v1/projects/:project_id/records",
            get(list_records).post(create_record),
        )
        .route("/api/v1/projects/:project_id/export", post(export_project_handler))
        .route("/api/v1/projects/:project_id/clear", post(clear_project_handler))
        .route("/api/v1/scan/preview", post(scan_preview_handler))
        .route("/api/v1/records/:id", patch(update_record).delete(delete_record))
        .route("/api/v1/media/:record_id", get(get_media_main))
        .route("/api/v1/media/:record_id/thumbnail", get(get_media_thumb))
        .layer(DefaultBodyLimit::max(25 * 1024 * 1024))
        .layer(middleware::from_fn_with_state(state.clone(), auth_middleware))
        .layer(cors)
        .with_state(state)
}

pub async fn run_server(
    state: AppState,
    port: u16,
    https_enabled: bool,
    handle: axum_server::Handle,
) -> Result<(), String> {
    let app = build_router(state.clone());
    let addr = SocketAddr::from(([0, 0, 0, 0], port));

    if https_enabled {
        let (cert_path, key_path) = ensure_tls_certs(&state.paths.certs_dir)?;
        let tls_cfg = RustlsConfig::from_pem_file(cert_path, key_path)
            .await
            .map_err(|e| format!("Lỗi cấu hình TLS: {e}"))?;
        info!("Web Server (HTTPS) đang chạy tại https://0.0.0.0:{port}");
        axum_server::bind_rustls(addr, tls_cfg)
            .handle(handle)
            .serve(app.into_make_service())
            .await
            .map_err(|e| format!("Lỗi HTTPS server: {e}"))
    } else {
        info!("Web Server (HTTP) đang chạy tại http://0.0.0.0:{port}");
        axum_server::bind(addr)
            .handle(handle)
            .serve(app.into_make_service())
            .await
            .map_err(|e| format!("Lỗi HTTP server: {e}"))
    }
}

pub fn shutdown_handle(handle: &axum_server::Handle) {
    handle.graceful_shutdown(Some(Duration::from_secs(2)));
}

async fn serve_webapp() -> Html<&'static str> {
    Html(WEB_INDEX_HTML)
}

async fn serve_favicon() -> Response {
    (
        [
            (header::CONTENT_TYPE, "image/x-icon"),
            (header::CACHE_CONTROL, "public, max-age=86400"),
        ],
        FAVICON_ICO,
    )
        .into_response()
}

async fn serve_static_png(bytes: &'static [u8]) -> Response {
    (
        [(header::CONTENT_TYPE, "image/png"), (header::CACHE_CONTROL, "public, max-age=86400")],
        bytes,
    )
        .into_response()
}

async fn health_handler(State(state): State<AppState>) -> impl IntoResponse {
    let cfg = state.config.read().unwrap_or_else(|e| e.into_inner()).clone();
    Json(json!({
        "status": "ok",
        "app": APP_NAME,
        "version": APP_VERSION,
        "api_version": "v1",
        "https": cfg.https_enabled,
        "auth_required": cfg.auth_enabled,
        "portable": state.paths.is_portable,
    }))
}

async fn capabilities_handler(State(state): State<AppState>) -> impl IntoResponse {
    let cfg = state.config.read().unwrap_or_else(|e| e.into_inner()).clone();
    Json(json!({
        "brands": [
            { "id": "imou", "name": "IMOU", "type": "qr", "fields": ["sn", "sc", "pid"] },
            { "id": "hik", "name": "HIKVISION", "type": "barcode", "fields": ["sn"] },
            { "id": "dahua", "name": "DAHUA", "type": "barcode", "fields": ["sn"] }
        ],
        "max_upload_bytes": 25 * 1024 * 1024,
        "max_image_dim": cfg.max_image_dim,
        "image_format": "webp"
    }))
}

async fn download_cert_handler(State(state): State<AppState>) -> Response {
    let cert_path = state.paths.certs_dir.join("cert.pem");
    match fs::read(&cert_path) {
        Ok(bytes) => (
            [
                (header::CONTENT_TYPE, "application/x-x509-ca-cert"),
                (header::CONTENT_DISPOSITION, "attachment; filename=\"scanqr-local-cert.crt\""),
            ],
            bytes,
        )
            .into_response(),
        Err(_) => api_error(StatusCode::NOT_FOUND, "CERT_NOT_FOUND", "Chưa có chứng chỉ TLS.", None),
    }
}

#[derive(Deserialize)]
struct SearchQuery {
    q: Option<String>,
}

async fn list_customers(
    State(state): State<AppState>,
    Query(query): Query<SearchQuery>,
) -> Response {
    match state.db.list_customers(query.q.as_deref()) {
        Ok(list) => Json(json!({ "items": list })).into_response(),
        Err(e) => db_err_to_response(e),
    }
}

async fn create_customer(
    State(state): State<AppState>,
    Json(input): Json<CreateCustomerInput>,
) -> Response {
    match state.db.create_customer(input) {
        Ok(c) => (StatusCode::CREATED, Json(c)).into_response(),
        Err(e) => db_err_to_response(e),
    }
}

async fn get_customer(State(state): State<AppState>, AxumPath(id): AxumPath<String>) -> Response {
    match state.db.get_customer(&id) {
        Ok(c) => Json(c).into_response(),
        Err(e) => db_err_to_response(e),
    }
}

async fn update_customer(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
    Json(input): Json<UpdateCustomerInput>,
) -> Response {
    match state.db.update_customer(&id, input) {
        Ok(c) => Json(c).into_response(),
        Err(e) => db_err_to_response(e),
    }
}

async fn delete_customer(State(state): State<AppState>, AxumPath(id): AxumPath<String>) -> Response {
    match state.db.delete_customer(&id, &state.paths.images_dir) {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => db_err_to_response(e),
    }
}

async fn list_projects(
    State(state): State<AppState>,
    AxumPath(customer_id): AxumPath<String>,
) -> Response {
    match state.db.list_projects(&customer_id) {
        Ok(list) => Json(json!({ "items": list })).into_response(),
        Err(e) => db_err_to_response(e),
    }
}

async fn create_project(
    State(state): State<AppState>,
    AxumPath(customer_id): AxumPath<String>,
    Json(input): Json<CreateProjectInput>,
) -> Response {
    match state.db.create_project(&customer_id, input) {
        Ok(p) => (StatusCode::CREATED, Json(p)).into_response(),
        Err(e) => db_err_to_response(e),
    }
}

async fn get_project(State(state): State<AppState>, AxumPath(id): AxumPath<String>) -> Response {
    match state.db.get_project(&id) {
        Ok(p) => Json(p).into_response(),
        Err(e) => db_err_to_response(e),
    }
}

async fn update_project(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
    Json(input): Json<UpdateProjectInput>,
) -> Response {
    match state.db.update_project(&id, input) {
        Ok(p) => Json(p).into_response(),
        Err(e) => db_err_to_response(e),
    }
}

async fn delete_project(State(state): State<AppState>, AxumPath(id): AxumPath<String>) -> Response {
    match state.db.delete_project(&id, &state.paths.images_dir) {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => db_err_to_response(e),
    }
}

async fn scan_preview_handler(mut multipart: Multipart) -> Response {
    let mut brand = String::from("imou");
    let mut image_bytes: Option<Vec<u8>> = None;

    while let Ok(Some(field)) = multipart.next_field().await {
        let name = field.name().unwrap_or("").to_string();
        match name.as_str() {
            "brand" => {
                if let Ok(text) = field.text().await {
                    brand = text.trim().to_lowercase();
                }
            }
            "image" | "file" => {
                if let Ok(bytes) = field.bytes().await {
                    image_bytes = Some(bytes.to_vec());
                }
            }
            _ => {}
        }
    }

    let Some(bytes) = image_bytes else {
        return api_error(StatusCode::BAD_REQUEST, "MISSING_IMAGE", "Chưa gửi file ảnh.", None);
    };

    let img = match load_image_with_exif(&bytes) {
        Ok(i) => i,
        Err(e) => return api_error(StatusCode::BAD_REQUEST, "INVALID_IMAGE", e, None),
    };

    match decode_and_parse(&img, &brand) {
        Ok(parsed) => Json(parsed).into_response(),
        Err(e) => api_error(StatusCode::UNPROCESSABLE_ENTITY, "DECODE_FAILED", e, None),
    }
}

#[derive(Deserialize)]
struct RecordListQuery {
    brand: Option<String>,
    q: Option<String>,
    sort_by: Option<String>,
    direction: Option<String>,
}

async fn list_records(
    State(state): State<AppState>,
    AxumPath(project_id): AxumPath<String>,
    Query(query): Query<RecordListQuery>,
) -> Response {
    match state.db.list_records(
        &project_id,
        query.brand.as_deref(),
        query.q.as_deref(),
        query.sort_by.as_deref(),
        query.direction.as_deref(),
    ) {
        Ok(items) => Json(json!({ "items": items })).into_response(),
        Err(e) => db_err_to_response(e),
    }
}

async fn create_record(
    State(state): State<AppState>,
    AxumPath(project_id): AxumPath<String>,
    mut multipart: Multipart,
) -> Response {
    let proj = match state.db.get_project(&project_id) {
        Ok(p) => p,
        Err(e) => return db_err_to_response(e),
    };

    let mut brand = String::new();
    let mut sn = String::new();
    let mut sc: Option<String> = None;
    let mut pid: Option<String> = None;
    let mut note = String::new();
    let mut source_type = String::from("upload");
    let mut client_request_id: Option<String> = None;
    let mut scanned_at: Option<String> = None;
    let mut force = false;
    let mut image_bytes: Option<Vec<u8>> = None;

    while let Ok(Some(field)) = multipart.next_field().await {
        let name = field.name().unwrap_or("").to_string();
        if name == "image" || name == "file" {
            if let Ok(bytes) = field.bytes().await {
                if !bytes.is_empty() {
                    image_bytes = Some(bytes.to_vec());
                }
            }
            continue;
        }
        let Ok(val) = field.text().await else { continue };
        match name.as_str() {
            "brand" => brand = val.trim().to_lowercase(),
            "sn" => sn = val.trim().to_string(),
            "sc" => {
                let t = val.trim();
                if !t.is_empty() {
                    sc = Some(t.to_string());
                }
            }
            "pid" => {
                let t = val.trim();
                if !t.is_empty() {
                    pid = Some(t.to_string());
                }
            }
            "note" => note = val.trim().to_string(),
            "source_type" => {
                if !val.trim().is_empty() {
                    source_type = val.trim().to_string();
                }
            }
            "client_request_id" => {
                let t = val.trim();
                if !t.is_empty() {
                    client_request_id = Some(t.to_string());
                }
            }
            "scanned_at" => {
                let t = val.trim();
                if !t.is_empty() {
                    scanned_at = Some(t.to_string());
                }
            }
            "force" => force = val.trim().eq_ignore_ascii_case("true") || val.trim() == "1",
            _ => {}
        }
    }

    if let Some(ref req_id) = client_request_id {
        if let Ok(Some(existing)) = state.db.find_by_client_request_id(req_id) {
            return (StatusCode::OK, Json(existing)).into_response();
        }
    }

    if !["imou", "hik", "dahua"].contains(&brand.as_str()) {
        return api_error(StatusCode::BAD_REQUEST, "INVALID_BRAND", "Thương hiệu phải là imou, hik hoặc dahua.", None);
    }
    if sn.is_empty() {
        return api_error(StatusCode::BAD_REQUEST, "MISSING_SN", "Thiếu Serial Number (SN).", None);
    }
    if brand == "imou" && (sc.is_none() || pid.is_none()) {
        return api_error(StatusCode::BAD_REQUEST, "MISSING_IMOU_FIELDS", "IMOU yêu cầu đầy đủ SN, SC và PID.", None);
    }

    let existing_opt = state.db.find_duplicate_sn(&project_id, &sn).ok().flatten();
    if !force {
        if let Some(existing) = existing_opt {
            return db_err_to_response(DbError::Conflict {
                message: format!("Serial Number '{sn}' đã tồn tại trong công trình."),
                existing,
            });
        }
    }

    let record_id = existing_opt
        .as_ref()
        .map(|e| e.id.clone())
        .unwrap_or_else(|| Uuid::new_v4().to_string());
    let max_dim = state.config.read().unwrap_or_else(|e| e.into_inner()).max_image_dim;

    let (image_path, thumbnail_path) = if let Some(bytes) = image_bytes {
        let cust_name = proj.customer_name.as_deref().unwrap_or(&proj.customer_id);
        match process_and_save_image(
            &bytes,
            &state.paths.images_dir,
            cust_name,
            &proj.name,
            &record_id,
            &sn,
            &brand,
            max_dim,
        ) {
            Ok(res) => {
                info!(
                    "Đã lưu ảnh {} ({} KB -> {} KB WebP)",
                    res.main_rel_path,
                    res.original_size / 1024,
                    res.compressed_size / 1024
                );
                (Some(res.main_rel_path), Some(res.thumb_rel_path))
            }
            Err(e) => {
                error!("Lỗi xử lý ảnh khi lưu record: {e}");
                return api_error(StatusCode::BAD_REQUEST, "IMAGE_PROCESS_ERROR", e, None);
            }
        }
    } else {
        (None, None)
    };

    let final_ts = scanned_at.unwrap_or_else(|| Local::now().format("%Y-%m-%d %H:%M:%S").to_string());

    if let Some(existing) = existing_opt {
        return match state.db.overwrite_record(
            &existing.id,
            &brand,
            sc.as_deref(),
            pid.as_deref(),
            &note,
            image_path.as_deref(),
            thumbnail_path.as_deref(),
            &source_type,
            &final_ts,
            &state.paths.images_dir,
        ) {
            Ok(updated) => (StatusCode::OK, Json(updated)).into_response(),
            Err(e) => db_err_to_response(e),
        };
    }

    let rec = ScanRecord {
        id: record_id,
        stt: 0,
        project_id,
        client_request_id,
        brand,
        sn,
        sc,
        pid,
        note,
        image_path,
        thumbnail_path,
        source_type,
        scanned_at: final_ts,
    };

    match state.db.insert_record(rec) {
        Ok(saved) => (StatusCode::CREATED, Json(saved)).into_response(),
        Err(e) => db_err_to_response(e),
    }
}

#[derive(Deserialize)]
struct UpdateRecordInput {
    note: Option<String>,
    sn: Option<String>,
    sc: Option<String>,
}

async fn update_record(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
    Json(input): Json<UpdateRecordInput>,
) -> Response {
    match state.db.update_record(&id, input.note, input.sn, input.sc) {
        Ok(rec) => Json(rec).into_response(),
        Err(e) => db_err_to_response(e),
    }
}

async fn delete_record(State(state): State<AppState>, AxumPath(id): AxumPath<String>) -> Response {
    match state.db.delete_record(&id, &state.paths.images_dir) {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => db_err_to_response(e),
    }
}

async fn get_media_main(State(state): State<AppState>, AxumPath(record_id): AxumPath<String>) -> Response {
    serve_media(state, record_id, false).await
}

async fn get_media_thumb(State(state): State<AppState>, AxumPath(record_id): AxumPath<String>) -> Response {
    serve_media(state, record_id, true).await
}

async fn serve_media(state: AppState, record_id: String, thumb: bool) -> Response {
    let rec = match state.db.get_record(&record_id) {
        Ok(r) => r,
        Err(e) => return db_err_to_response(e),
    };
    let rel = if thumb {
        rec.thumbnail_path.or(rec.image_path)
    } else {
        rec.image_path
    };
    let Some(rel_path) = rel else {
        return api_error(StatusCode::NOT_FOUND, "NO_IMAGE", "Bản ghi này không có ảnh đính kèm.", None);
    };
    let abs_path = state.paths.images_dir.join(rel_path);
    match fs::read(&abs_path) {
        Ok(bytes) => {
            let mut headers = HeaderMap::new();
            headers.insert(header::CONTENT_TYPE, HeaderValue::from_static("image/webp"));
            headers.insert(
                header::CACHE_CONTROL,
                HeaderValue::from_static("public, max-age=604800"),
            );
            if let Ok(etag) = HeaderValue::from_str(&format!("\"{record_id}-{thumb}\"")) {
                headers.insert(header::ETAG, etag);
            }
            (headers, Body::from(bytes)).into_response()
        }
        Err(_) => api_error(StatusCode::NOT_FOUND, "IMAGE_FILE_MISSING", "File ảnh không tồn tại trên đĩa.", None),
    }
}

#[derive(Deserialize, Default)]
struct ExportInput {
    title: Option<String>,
}

async fn export_project_handler(
    State(state): State<AppState>,
    AxumPath(project_id): AxumPath<String>,
    body: Option<Json<ExportInput>>,
) -> Response {
    let proj = match state.db.get_project(&project_id) {
        Ok(p) => p,
        Err(e) => return db_err_to_response(e),
    };
    let records = match state
        .db
        .list_records(&project_id, None, None, Some("scanned_at"), Some("asc"))
    {
        Ok(r) => r,
        Err(e) => return db_err_to_response(e),
    };
    let default_title = format!(
        "{} - {}",
        proj.customer_name.as_deref().unwrap_or("Khách hàng"),
        proj.name
    );
    let title = body
        .and_then(|b| b.0.title)
        .filter(|t| !t.trim().is_empty())
        .unwrap_or(default_title);

    match export_project_excel(&title, &records, &state.paths.images_dir) {
        Ok(bytes) => {
            let ts = Local::now().format("%Y-%m-%d_%H%M%S");
            let filename = format!("scanqr_project_{ts}.xlsx");
            (
                [
                    (
                        header::CONTENT_TYPE,
                        "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet".to_string(),
                    ),
                    (
                        header::CONTENT_DISPOSITION,
                        format!("attachment; filename=\"{filename}\""),
                    ),
                ],
                bytes,
            )
                .into_response()
        }
        Err(e) => api_error(StatusCode::INTERNAL_SERVER_ERROR, "EXPORT_ERROR", e, None),
    }
}

async fn export_customer_handler(
    State(state): State<AppState>,
    AxumPath(customer_id): AxumPath<String>,
    body: Option<Json<ExportInput>>,
) -> Response {
    let cust = match state.db.get_customer(&customer_id) {
        Ok(c) => c,
        Err(e) => return db_err_to_response(e),
    };
    let records = match state.db.list_customer_records_with_project(&customer_id) {
        Ok(r) => r,
        Err(e) => return db_err_to_response(e),
    };
    let title = body
        .and_then(|b| b.0.title)
        .filter(|t| !t.trim().is_empty())
        .unwrap_or_else(|| format!("Tổng hợp - {}", cust.name));

    match export_customer_excel(&title, &records, &state.paths.images_dir) {
        Ok(bytes) => {
            let ts = Local::now().format("%Y-%m-%d_%H%M%S");
            let filename = format!("scanqr_customer_{ts}.xlsx");
            (
                [
                    (
                        header::CONTENT_TYPE,
                        "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet".to_string(),
                    ),
                    (
                        header::CONTENT_DISPOSITION,
                        format!("attachment; filename=\"{filename}\""),
                    ),
                ],
                bytes,
            )
                .into_response()
        }
        Err(e) => api_error(StatusCode::INTERNAL_SERVER_ERROR, "EXPORT_ERROR", e, None),
    }
}

async fn clear_project_handler(
    State(state): State<AppState>,
    AxumPath(project_id): AxumPath<String>,
) -> Response {
    match state.db.clear_project_with_backup(
        &project_id,
        &state.paths.images_dir,
        &state.paths.backup_dir,
    ) {
        Ok(backup_path) => Json(json!({ "status": "cleared", "backup_path": backup_path })).into_response(),
        Err(e) => db_err_to_response(e),
    }
}

async fn openapi_handler() -> impl IntoResponse {
    Json(json!({
        "openapi": "3.1.0",
        "info": {
            "title": APP_NAME,
            "version": APP_VERSION,
            "description": "REST API v1 cho WebApp Mobile-First, Mobile App (iOS/Android) và PC App"
        },
        "paths": {
            "/api/v1/health": { "get": { "summary": "Kiểm tra trạng thái server" } },
            "/api/v1/capabilities": { "get": { "summary": "Danh sách thương hiệu và cấu hình upload" } },
            "/api/v1/tls/cert.crt": { "get": { "summary": "Tải chứng chỉ TLS để tin cậy trên iOS/Android" } },
            "/api/v1/customers": {
                "get": { "summary": "Danh sách khách hàng" },
                "post": { "summary": "Tạo khách hàng mới" }
            },
            "/api/v1/customers/{id}": {
                "get": { "summary": "Chi tiết khách hàng" },
                "patch": { "summary": "Cập nhật khách hàng" },
                "delete": { "summary": "Xóa khách hàng và dữ liệu liên quan" }
            },
            "/api/v1/customers/{customer_id}/projects": {
                "get": { "summary": "Danh sách công trình của khách hàng" },
                "post": { "summary": "Tạo công trình mới" }
            },
            "/api/v1/customers/{customer_id}/export": {
                "post": { "summary": "Xuất Excel tổng hợp theo khách hàng" }
            },
            "/api/v1/projects/{id}": {
                "get": { "summary": "Chi tiết công trình" },
                "patch": { "summary": "Cập nhật công trình" },
                "delete": { "summary": "Xóa công trình" }
            },
            "/api/v1/projects/{project_id}/records": {
                "get": { "summary": "Danh sách thiết bị đã quét trong công trình" },
                "post": { "summary": "Lưu bản ghi QR/Barcode kèm hình ảnh (multipart/form-data)" }
            },
            "/api/v1/projects/{project_id}/export": {
                "post": { "summary": "Xuất Excel theo công trình" }
            },
            "/api/v1/projects/{project_id}/clear": {
                "post": { "summary": "Backup và làm sạch dữ liệu công trình" }
            },
            "/api/v1/scan/preview": {
                "post": { "summary": "Giải mã QR/Barcode từ ảnh trước khi lưu" }
            },
            "/api/v1/records/{id}": {
                "patch": { "summary": "Cập nhật Note hoặc SN bản ghi" },
                "delete": { "summary": "Xóa bản ghi và ảnh đính kèm" }
            },
            "/api/v1/media/{record_id}": {
                "get": { "summary": "Tải ảnh gốc đã tối ưu WebP" }
            },
            "/api/v1/media/{record_id}/thumbnail": {
                "get": { "summary": "Tải thumbnail 320px" }
            }
        }
    }))
}
