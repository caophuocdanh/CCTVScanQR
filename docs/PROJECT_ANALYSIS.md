# Tài Liệu Phân Tích Kỹ Thuật & Kiến Trúc Mục Tiêu — ScanQR (CCTV-SN-Scan)

---

# PHẦN I: PHÂN TÍCH HỆ THỐNG HIỆN TẠI (PYTHON / FLASK)

## 1. Tổng quan dự án hiện tại

**CCTV-SN-Scan** là ứng dụng web nội bộ xây dựng bằng **Python** và **Flask**, phục vụ quét mã QR / mã vạch (barcode) từ ảnh chụp tem thiết bị CCTV của 3 thương hiệu (**IMOU**, **HIKVISION**, **DAHUA**), lưu trữ dữ liệu dạng JSON và xuất báo cáo Excel (`.xlsx`).

### Thành phần công nghệ (`requirements.txt`)
| Thành phần | Công nghệ / Thư viện | Vai trò |
|---|---|---|
| Web Framework | `Flask` | Routing, render Jinja2 templates, xử lý upload/download |
| Đọc ảnh | `opencv-python-headless`, `numpy` | Decode bytes ảnh tải lên thành mảng OpenCV |
| Giải mã QR/Barcode | `pyzbar` | Giải mã mã QR (IMOU) và Barcode 1D (HIKVISION, DAHUA) |
| Xuất Excel | `pandas`, `openpyxl` | Tạo DataFrame, ghi `.xlsx` và định dạng bảng tính |
| Giao diện | HTML5 (Jinja2), CSS3 | Giao diện web tiếng Việt, hỗ trợ sắp xếp bảng |

---

## 2. Cấu trúc thư mục hiện tại

```text
ScanQR/
├── app.py                  # Toàn bộ logic backend, routes, parser và export Excel (556 dòng)
├── requirements.txt        # Danh sách thư viện phụ thuộc
├── run.bat                 # Script khởi chạy server Flask trên Windows (port 5005)
├── README.md               # Tài liệu hướng dẫn cơ bản
├── hik_data.json           # Dữ liệu JSON đã lưu của HIKVISION (phát sinh khi chạy)
├── backup/                 # Thư mục lưu file JSON sau khi Clear Data
├── docs/
│   └── PROJECT_ANALYSIS.md # Tài liệu phân tích & thiết kế hệ thống
├── static/
│   ├── style.css           # Stylesheet dùng chung
│   ├── dahua.png           # Logo thương hiệu DAHUA
│   ├── hik.png             # Logo thương hiệu HIKVISION
│   └── imou.png            # Logo thương hiệu IMOU
└── templates/
    ├── base.html           # Layout gốc (header, CSS, auto-hide flash messages 3s)
    ├── home.html           # Trang chủ chọn thương hiệu
    ├── imou.html           # Trang quét & danh sách dữ liệu IMOU
    ├── hik.html            # Trang quét & danh sách dữ liệu HIKVISION
    ├── dahua.html          # Trang quét & danh sách dữ liệu DAHUA
    ├── confirm_clear.html  # Trang xác nhận xóa dữ liệu bằng JS confirm()
    └── index.html          # Template cũ (không còn route trỏ tới trong app.py)
```

---

## 3. Luồng xử lý dữ liệu hiện tại

```mermaid
flowchart TD
    Home["GET / (home.html)"] --> Brand["GET /<brand> (imou | hik | dahua)"]
    Brand -->|"POST ảnh"| Decode["cv2.imdecode() + pyzbar.decode()"]
    Decode -->|"IMOU"| ParseQR["parse_qr_data() -> {sn, sc, pid}"]
    Decode -->|"HIK / DAHUA"| ParseBC["parse_barcode_data() -> {sn}"]
    ParseQR & ParseBC -->|"Hợp lệ"| Preview["Hiển thị temp_data + ô nhập Note"]
    ParseQR & ParseBC -->|"Lỗi"| Flash["flash(..., 'error')"]
    Preview -->|"POST /<brand>/save"| Save["write_data() -> <brand>_data.json"]
    Brand -->|"POST /<brand>/export"| Export["pandas + openpyxl -> .xlsx"]
    Brand -->|"GET /<brand>/clear"| Confirm["confirm_clear.html"]
    Confirm -->|"Xác nhận -> GET /<brand>/delete_confirmed"| Backup["os.rename() -> backup/<brand>_data_<ts>.json"]
```

---

## 4. Đặc tả Routes (`app.py`)

### Trang chủ
- `GET /` (`home`): Render `home.html` hiển thị 3 thương hiệu dẫn tới `imou_index`, `hik_index`, `dahua_index`.

### Nhóm Route theo thương hiệu (`imou`, `hik`, `dahua`)
| Endpoint | Method | Hàm xử lý | Chức năng |
|---|---|---|---|
| `/imou`, `/hik`, `/dahua` | `GET`, `POST` | `imou_index`, `hik_index`, `dahua_index` | `POST`: giải mã ảnh thành `temp_data`. `GET`: đọc JSON và sắp xếp theo `sort_by` (mặc định `stt`) và `direction` (mặc định `asc`). |
| `/imou/save`, `/hik/save`, `/dahua/save` | `POST` | `imou_save_data`, `hik_save_data`, `dahua_save_data` | Tạo bản ghi mới với `stt = len(records) + 1` và `timestamp` (`%Y-%m-%d %H:%M:%S`), lưu vào JSON. |
| `/imou/export`, `/hik/export`, `/dahua/export` | `POST` | `imou_export_excel`, `hik_export_excel`, `dahua_export_excel` | Xuất file `.xlsx` (sheet `ScanData`) với tiêu đề lấy từ form `title`. |
| `/imou/clear`, `/hik/clear`, `/dahua/clear` | `GET` | `imou_clear_data`, `hik_clear_data`, `dahua_clear_data` | Render `confirm_clear.html` với URL xác nhận và URL hủy. |
| `/imou/delete_confirmed`, `/hik/delete_confirmed`, `/dahua/delete_confirmed` | `GET` | `imou_delete_confirmed`, `hik_delete_confirmed`, `dahua_delete_confirmed` | Nếu file JSON tồn tại và kích thước `> 2` bytes, đổi tên chuyển vào `backup/<brand>_data_<timestamp>.json`. |

---

## 5. Đặc tả dữ liệu & Định dạng mã hiện tại

### Cấu trúc bản ghi JSON
- **IMOU** (`imou_data.json`):
  ```json
  {
      "stt": 1,
      "sn": "...",
      "sc": "...",
      "pid": "...",
      "note": "...",
      "timestamp": "YYYY-MM-DD HH:MM:SS"
  }
  ```
- **HIKVISION** (`hik_data.json`) & **DAHUA** (`dahua_data.json`):
  ```json
  {
      "stt": 1,
      "sn": "...",
      "note": "...",
      "timestamp": "YYYY-MM-DD HH:MM:SS"
  }
  ```

### Quy tắc giải mã
- **`parse_qr_data(qr_string)` (IMOU)**: Cắt `{}` ở hai đầu, tách theo `,`, yêu cầu tối thiểu 3 cặp `key: value` và bắt buộc có đủ 3 khóa `SN`, `SC`, `PID`.
- **`parse_barcode_data(barcode_objects)` (HIKVISION / DAHUA)**: Lấy phần tử đầu tiên trong `barcode_objects`, decode UTF-8 và từ chối nếu chứa ký tự `{`, `}`, `:`, `,` (nhằm tránh nhầm với QR format của IMOU).

### Cấu trúc file Excel xuất ra
- **IMOU** (`imou_scanned_data_<timestamp>.xlsx`): Cột `['No.', 'Serial Number', 'Security Code', 'PID', 'Note', 'Timestamp']`.
- **HIKVISION** (`hik_scanned_data_<timestamp>.xlsx`): Cột `['No.', 'Serial Number', 'Note', 'Timestamp']`.
- **DAHUA** (`dahua_scanned_data_<timestamp>.xlsx`): Cột `['No.', 'Serial Number', 'Note', 'Timestamp']`.
- Các bản ghi cũ thiếu `timestamp` được tự động điền `'N/A'` khi export.

---

## 6. Cách vận hành hiện tại (`run.bat`)

File `run.bat` thực hiện tuần tự:
1. Chạy `pip install -r requirements.txt`.
2. Kích hoạt môi trường ảo `.\venv\Scripts\activate`.
3. Khởi chạy `flask run --host=0.0.0.0 --port=5005 --debug`.

Nếu chạy trực tiếp `python app.py`, ứng dụng chạy với `host='0.0.0.0'`, `debug=False` (cổng mặc định 5000 của Flask).

---

## 7. Các vấn đề kỹ thuật & Điểm tồn đọng (Technical Debt)

1. **Thiếu nút `Clear Data` trên giao diện**: Route `/<brand>/clear` đã có trong `app.py` và được mô tả trong `README.md`, nhưng `imou.html`, `hik.html`, `dahua.html` chưa có nút dẫn tới route này.
2. **Rủi ro `FileNotFoundError` khi backup**: `*_delete_confirmed()` gọi `os.rename()` vào `backup/...` mà chưa gọi `os.makedirs('backup', exist_ok=True)`.
3. **Lỗi HTML & thiếu cột ở `imou.html`**: Thiếu thẻ đóng `</section>` cho `<section class="data-section">` và chưa hiển thị cột `PID` trên bảng web (dù dữ liệu có lưu và export Excel).
4. **Trùng lặp mã nguồn lớn**: 3 cụm route `/imou/*`, `/hik/*`, `/dahua/*` lặp lại logic; `dahua_export_excel()` chưa tái sử dụng helper `_format_excel_worksheet()`.
5. **Tài nguyên dư thừa / nhầm class**: `templates/index.html` là file cũ không còn sử dụng; `hik.html` dùng class `dahua-data-grid`.
6. **Bảo mật, đồng bộ & trải nghiệm**:
   - `run.bat` bật `--debug` kèm `--host=0.0.0.0` (mở Werkzeug debugger trên mạng LAN).
   - `app.secret_key = 'supersecretkey'` đang hardcode.
   - Thao tác xóa dữ liệu (`*_delete_confirmed`) dùng `GET` thay vì `POST`.
   - Đọc/ghi file JSON chưa có cơ chế lock khi nhiều client truy cập đồng thời.
   - Chưa có bộ kiểm thử tự động (`pytest` / `unittest`).
   - Giao diện chỉ giới hạn `max-width: 500px`, chưa hỗ trợ quét camera trực tiếp và chưa lưu ảnh đối soát.

---

# PHẦN II: KIẾN TRÚC MỤC TIÊU (100% RUST SYSTEM)

Phần II mô tả toàn bộ thiết kế mục tiêu để chuyển đổi hệ thống sang **100% Rust**, loại bỏ hoàn toàn Python/Flask, đóng gói thành **1 file binary duy nhất** chạy trên Windows với **GUI Control Panel**, **WebApp Mobile-First**, **API chuẩn hóa cho Web/Mobile/PC**, và **quản lý phân cấp `Khách hàng > Công trình`**.

---

## 8. Kiến trúc tổng thể & Tech Stack 100% Rust

```mermaid
flowchart LR
    subgraph Desktop["Windows Desktop App (1 Binary Rust)"]
        Single["Single-Instance (Named Mutex + Pipe IPC)"]
        GUI["Rust GUI Control Panel (eframe/egui + tray-icon)"]
        OS["OS Integration (Autostart HKCU + Firewall UAC)"]
        Server["Axum HTTP/HTTPS Server (Tokio)"]
        ImgPipe["Image Pipeline (rxing + image + WebP)"]
        DB["SQLite (sqlx) + File Storage"]
        Excel["Excel Exporter (rust_xlsxwriter)"]
        GUI <-->|"Control / Logs"| Server
        Server --> ImgPipe --> DB
        Server --> Excel
    end

    Web["WebApp Mobile-First (Browser)"] -->|"HTTPS /api/v1 & UI"| Server
    Mob["Mobile App (iOS / Android - tương lai)"] -->|"REST JSON / Multipart /api/v1"| Server
    PC["PC Client App (tương lai)"] -->|"REST JSON / Multipart /api/v1"| Server
```

### Bảng công nghệ 100% Rust đề xuất
| Thành phần | Crate / Công nghệ đề xuất | Vai trò |
|---|---|---|
| GUI Control Panel | `eframe` (`egui`) + `tray-icon` | Giao diện điều khiển desktop thuần Rust, nhẹ, chạy ngầm System Tray |
| Web Server & API | `axum` + `tokio` + `tower-http` + `axum-server` (`rustls`) | Phục vụ WebApp, REST API `/api/v1`, multipart upload, CORS và HTTPS LAN |
| WebApp UI (100% Rust) | `askama` / `maud` (SSR + Web API) hoặc `leptos` (WASM) | Giao diện Mobile-First responsive; kết hợp `getUserMedia` / Canvas trên trình duyệt |
| Tài liệu API | `utoipa` | Sinh tự động đặc tả OpenAPI 3.1 (`openapi.json`) từ Rust structs |
| Giải mã QR / Barcode | `rxing` | Giải mã QR Code (IMOU) và Barcode 1D (HIKVISION, DAHUA) |
| Xử lý & tối ưu ảnh | `image` + `kamadak-exif` + `webp` | Đọc EXIF orientation, Smart Resize giữ sắc nét, nén WebP & tạo thumbnail |
| Cơ sở dữ liệu | `sqlx` (SQLite) | Lưu quan hệ `customers` → `projects` → `scan_records`, migration & query an toàn |
| Xuất Excel | `rust_xlsxwriter` | Xuất `.xlsx` theo Công trình hoặc Khách hàng |
| Tích hợp Windows OS | `windows`, `winreg`, `directories` | Single-Instance Mutex, Named Pipe, Registry Autostart, Firewall UAC, `%LOCALAPPDATA%` |
| Logging | `tracing` + `tracing-subscriber` + `tracing-appender` | Ghi log file xoay vòng và đẩy log thời gian thực lên GUI Control Panel |

---

## 9. Mô hình dữ liệu phân cấp (`Khách hàng > Công trình > Thiết bị`)

### Sơ đồ quan hệ dữ liệu (ERD)

```mermaid
erDiagram
    CUSTOMERS ||--o{ PROJECTS : "có nhiều"
    PROJECTS ||--o{ SCAN_RECORDS : "chứa nhiều"

    CUSTOMERS {
        string id PK "UUID v4"
        string name "Tên khách hàng"
        string phone "SĐT liên hệ"
        string address "Địa chỉ"
        string note "Ghi chú"
        datetime created_at
    }
    PROJECTS {
        string id PK "UUID v4"
        string customer_id FK
        string name "Tên công trình / dự án"
        string location "Địa điểm thi công"
        string status "active | completed | archived"
        string note "Ghi chú"
        datetime created_at
    }
    SCAN_RECORDS {
        string id PK "UUID v4"
        string project_id FK
        string client_request_id UK "UUID chống trùng khi mobile sync offline"
        string brand "imou | hik | dahua"
        string sn "Serial Number"
        string sc "Security Code (nullable)"
        string pid "PID (nullable)"
        string note "Ghi chú vị trí/cam"
        string image_path "Đường dẫn ảnh đã nén WebP"
        string thumbnail_path "Đường dẫn thumbnail 320px"
        string source_type "camera_scan | camera_capture | upload"
        datetime scanned_at
    }
```

### Quy tắc nghiệp vụ & Migrate dữ liệu cũ
- **Chỉ mục (Index)**: Tạo index trên `projects(customer_id)`, `scan_records(project_id)`, `scan_records(sn)`, và unique index trên `scan_records(client_request_id)`.
- **Xóa đồng bộ**: Khi xóa `record`, `project`, hoặc `customer`, thực hiện trong transaction SQLite đồng thời dọn/chuyển toàn bộ thư mục ảnh tương ứng vào `backup/`.
- **Migrate dữ liệu cũ**: Cung cấp bộ import tự động/thủ công đọc `hik_data.json` (cùng `imou_data.json`, `dahua_data.json` nếu có) đưa vào một nhóm mặc định (ví dụ `Khách hàng mặc định > Dữ liệu cũ`) với `image_path = NULL` để bảo toàn 100% lịch sử.

---

## 10. Đặc tả REST API (`/api/v1`) cho WebApp, Mobile App & PC App

Tách biệt hoàn toàn JSON API (`/api/v1/...`) khỏi tầng hiển thị HTML để **WebApp**, **Mobile App (iOS/Android)** và **PC App** tương lai dùng chung một backend thống nhất.

### 10.1. Quy ước chung & Bảo mật
- **Định dạng lỗi thống nhất**:
  ```json
  {
      "error": {
          "code": "DUPLICATE_SN",
          "message": "Serial Number đã tồn tại trong công trình",
          "details": null
      }
  }
  ```
- **Xác thực & Ghép nối nhanh (LAN Pairing)**: Hỗ trợ `Authorization: Bearer <token>` (tùy chọn bật/tắt trên Control Panel). Control Panel tạo mã **QR Pairing** chứa `{ "base_url": "https://192.168.x.x:5005", "token": "..." }` để Mobile/PC App quét 1 lần là cấu hình xong.
- **Tài liệu OpenAPI 3.1**: Tự động sinh `GET /api/v1/openapi.json` (và Swagger UI `/api/docs` ở chế độ dev) qua `utoipa`.

### 10.2. Danh sách Endpoints chính

| Nhóm | Method & Endpoint | Mô tả |
|---|---|---|
| **Hệ thống** | `GET /api/v1/health` | Trạng thái server, version, kết nối DB, dung lượng trống |
| | `GET /api/v1/capabilities` | Danh sách thương hiệu (`imou`, `hik`, `dahua`), rule validate, max upload size |
| **Khách hàng** | `GET /api/v1/customers` | Danh sách khách hàng (hỗ trợ `?q=`, `limit`, `offset`), kèm số lượng công trình |
| | `POST /api/v1/customers` | Tạo khách hàng mới |
| | `GET / PATCH / DELETE /api/v1/customers/{id}` | Xem chi tiết, cập nhật, hoặc xóa khách hàng (kèm công trình & ảnh) |
| **Công trình** | `GET /api/v1/customers/{customer_id}/projects` | Danh sách công trình thuộc khách hàng |
| | `POST /api/v1/customers/{customer_id}/projects` | Tạo công trình mới cho khách hàng |
| | `GET / PATCH / DELETE /api/v1/projects/{id}` | Xem chi tiết, cập nhật, hoặc xóa công trình |
| **Quét & Bản ghi** | `POST /api/v1/scan/preview` | `multipart/form-data` (`brand`, `image`): Giải mã QR/Barcode trước khi lưu |
| | `GET /api/v1/projects/{project_id}/records` | Danh sách thiết bị đã quét (`?brand=`, `?q=`, `sort_by`, `direction`, `limit`, `offset`) |
| | `POST /api/v1/projects/{project_id}/records` | `multipart/form-data` (`brand`, `sn`, `sc`, `pid`, `note`, `source_type`, `client_request_id`, `scanned_at`, `image`, `force`): Lưu bản ghi + tối ưu & lưu ảnh; hỗ trợ idempotency cho Mobile offline sync; trả `409 Conflict` nếu trùng `SN` trong công trình (trừ khi `force=true`) |
| | `PATCH /api/v1/records/{id}` | Cập nhật `note` hoặc chỉnh sửa thông tin bản ghi |
| | `DELETE /api/v1/records/{id}` | Xóa bản ghi và file ảnh liên quan |
| **Media** | `GET /api/v1/media/{record_id}` | Tải ảnh gốc đã tối ưu (kèm `ETag`, `Cache-Control`) |
| | `GET /api/v1/media/{record_id}/thumbnail` | Tải thumbnail `320px` cho danh sách mobile |
| **Export & Backup** | `POST /api/v1/projects/{project_id}/export` | Xuất `.xlsx` cho một công trình |
| | `POST /api/v1/customers/{customer_id}/export` | Xuất `.xlsx` tổng hợp nhiều công trình của một khách hàng |
| | `POST /api/v1/projects/{project_id}/clear` | Backup dữ liệu & ảnh công trình sang `backup/` trước khi làm sạch |

---

## 11. Thiết kế WebApp Mobile-First (Mọi màn hình điện thoại)

- **Responsive đa kích thước**: Hỗ trợ mượt mà từ màn hình nhỏ (`320px`–`375px`), màn hình lớn (`414px`–`430px+`), tablet đến desktop; áp dụng `env(safe-area-inset-top/bottom)` cho tai thỏ/Dynamic Island trên iOS & Android.
- **Điều hướng phân cấp trực quan**: Thanh breadcrumb cố định trên cùng (`Khách hàng > Công trình`) giúp thợ chuyển nhanh giữa các công trình ngoài hiện trường.
- **3 chế độ quét & nhập ảnh trên 1 màn hình**:
  1. **Scan trực tiếp (Live Camera Scan)**: Dùng WebRTC `getUserMedia({ video: { facingMode: "environment" } })` quét liên tục theo thời gian thực (dùng `BarcodeDetector` API của trình duyệt hoặc gửi frame định kỳ về endpoint `/api/v1/scan/preview` / WASM `rxing`, không phụ thuộc thư viện JS bên thứ ba).
  2. **Chụp ảnh trực tiếp**: Nút chụp snapshot từ luồng camera hoặc `<input type="file" accept="image/*" capture="environment">`.
  3. **Upload ảnh có sẵn**: Chọn ảnh từ thư viện điện thoại / kéo-thả trên máy tính.
- **Hiển thị danh sách & Đối soát ảnh**:
  - Trên mobile (`< 640px`): Dạng **Card** (thumbnail bên trái + SN, Brand, Note, Timestamp bên phải), nút thao tác chính đặt ở **Bottom Action Bar** (`>= 44x44px` dễ bấm một tay).
  - Trên tablet/desktop: Tự động chuyển sang **Table** đầy đủ cột.
  - Chạm vào thumbnail mở **Lightbox** phóng to, zoom ảnh tem thiết bị để đối chiếu.
- **HTTPS nội bộ cho Camera**: Hỗ trợ TLS (`rustls` + `axum-server`) với chứng chỉ self-signed / Local CA (cho phép tải file `.crt` trực tiếp từ Control Panel hoặc trang web) để iOS Safari và Android Chrome cấp quyền mở camera qua địa chỉ IP LAN.

---

## 12. Pipeline xử lý & Tối ưu dung lượng ảnh (Giữ nguyên chất lượng QR/Barcode)

```mermaid
flowchart LR
    Raw["Ảnh gốc (Camera / Upload)"] --> Decode["1. Decode QR/Barcode trên ảnh gốc (rxing)"]
    Raw --> EXIF["2. Xoay đúng chiều EXIF"]
    EXIF --> Resize["3. Smart Resize (cạnh dài <= 1600px, Lanczos3/CatmullRom)"]
    Resize --> WebP["4. Nén WebP (q=85-90 / Near-Lossless)"]
    Resize --> Thumb["Tạo Thumbnail 320px (WebP q=75)"]
    WebP --> Verify["5. Test decode lại bằng rxing (đảm bảo đọc được)"]
    Verify --> Save["6. Lưu storage/images/<customer_id>/<project_id>/<id>_<sn>.webp"]
```

- **Decode trước, nén sau**: Đảm bảo tỷ lệ giải mã cao nhất trên ảnh độ phân giải gốc trước khi tối ưu dung lượng.
- **Tránh nhòe vạch Barcode 1D**: Không dùng JPEG `4:2:0` (chroma subsampling làm bệt/nhòe cạnh vạch mảnh của HIKVISION/DAHUA); sử dụng **WebP chất lượng cao (`q = 85–90`)** hoặc **Near-Lossless** kết hợp filter resize sắc nét (`Lanczos3` / `CatmullRom`) chỉ khi cạnh dài vượt `1600px`.
- **Dual-tier tối ưu băng thông**: Ảnh chính giảm từ ~4–8MB xuống còn ~150–400KB nhưng vẫn sắc nét; Thumbnail `320px` chỉ ~15–30KB giúp cuộn danh sách hàng trăm thiết bị trên điện thoại mượt mà.

---

## 13. Rust GUI Control Panel (`eframe`/`egui` + `tray-icon`)

1. **Dashboard Trạng thái**:
   - Hiển thị `Running` / `Stopped`, thời gian uptime, địa chỉ LAN (`https://<LAN_IP>:<PORT>`), nút copy URL và **mã QR truy cập nhanh** ngay trên cửa sổ để điện thoại quét mở WebApp.
2. **Điều khiển Server & Đổi Port**:
   - Nút `Start`, `Stop`, `Restart`.
   - Ô cấu hình **Port** + tùy chọn **HTTPS**: kiểm tra `TcpListener::bind` trước khi áp dụng, nếu port bận thì cảnh báo ngay trên GUI thay vì crash.
3. **Log Viewer thời gian thực**:
   - Nhận sự kiện từ `tracing` qua ring-buffer hiển thị trực tiếp trên GUI; hỗ trợ lọc mức log (`INFO`, `WARN`, `ERROR`), tự cuộn, nút `Clear` và `Mở thư mục Log`.
4. **Chạy ngầm khi tắt cửa sổ (System Tray)**:
   - Bấm nút `X` đóng cửa sổ sẽ ẩn GUI xuống khay hệ thống (`tray-icon`) trong khi web server vẫn chạy bình thường.
   - Menu chuột phải trên Tray Icon: `Mở Control Panel`, `Start / Stop Server`, `Thoát hoàn toàn` (thực hiện graceful shutdown).
5. **Autostart cùng Windows**:
   - Bật/tắt ghi khóa Registry `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` (qua `winreg`, không cần quyền Admin), kèm cờ `--minimized` để khi Windows khởi động app mở thẳng vào System Tray.
6. **Mở / Đóng Port Windows Firewall**:
   - Kiểm tra trạng thái rule inbound TCP trên Windows Defender Firewall (tên rule cố định `ScanQR-TCP-<PORT>`).
   - Khi người dùng bấm bật/tắt Firewall, app chạy ở quyền User bình thường và chỉ kích hoạt hộp thoại UAC (`runas`) riêng cho lệnh `netsh advfirewall firewall` để thêm/xóa rule an toàn; khi đổi sang port mới, tự động đề xuất/dọn rule của port cũ để tránh rule thừa.

---

## 14. Xử lý mở app 2 lần & mở app ở 2 thư mục khác nhau

1. **Chuẩn hóa thư mục dữ liệu (tách khỏi Working Directory)**:
   - Không dùng đường dẫn tương đối (`./`) theo CWD (vì Windows Autostart hay chạy với CWD là `C:\Windows\System32` hoặc người dùng có thể chạy `.exe` từ nhiều thư mục).
   - Mặc định lưu toàn bộ `config.toml`, `scanqr.db`, `storage/images/`, `logs/`, `backup/` tại **`%LOCALAPPDATA%\ScanQR\`** (qua crate `directories`), hiển thị rõ trên GUI kèm nút `Mở thư mục dữ liệu`.
   - Hỗ trợ **Portable Mode** (chỉ kích hoạt khi có file `portable.flag` cùng thư mục `.exe`) để lưu dữ liệu ngay cạnh file thực thi nếu cần chép USB.
2. **Single-Instance với Windows Named Mutex + Named Pipe IPC**:
   - Khi khởi động, tạo Named Mutex `Local\ScanQR-SingleInstance` (hoặc `Local\ScanQR-<hash(data_dir)>` ở chế độ Portable). OS tự giải phóng Mutex nếu tiến trình crash.
   - Nếu Mutex đã tồn tại, instance mới gửi tín hiệu `SHOW_WINDOW` + đường dẫn `current_exe()` qua **Windows Named Pipe** (`\\.\pipe\scanqr-control`, timeout `500ms`) tới instance đang chạy để bật cửa sổ Control Panel từ System Tray lên foreground, rồi instance mới thoát ngay (`exit(0)`).
3. **Xử lý khi mở `.exe` ở thư mục khác**:
   - Nếu instance mới gửi đường dẫn khác với `current_exe()` của instance đang chạy, instance cũ hiển thị thông báo rõ trên GUI (*"Ứng dụng đang chạy từ `<đường_dẫn_cũ>`"*) để tránh nhầm lẫn.
   - Khi khởi động, nếu phát hiện `Autostart` trong Registry đang trỏ tới đường dẫn `.exe` cũ không còn khớp `current_exe()`, hiển thị cảnh báo/nút đồng bộ lại đường dẫn mới trên GUI.

---

## 15. Lộ trình triển khai & Ma trận kiểm thử

### Lộ trình triển khai đề xuất
1. **Giai đoạn 1 — Nền tảng Core Rust & Database**: Dựng workspace Cargo, chuẩn hóa `AppPaths` (`%LOCALAPPDATA%\ScanQR\` / `portable.flag`), SQLite schema + migration (`customers`, `projects`, `scan_records`), bộ import dữ liệu cũ từ `hik_data.json`.
2. **Giai đoạn 2 — Image Pipeline & QR/Barcode Engine**: Cài đặt `rxing` parser cho IMOU/HIK/DAHUA, pipeline xử lý ảnh (EXIF + Smart Resize + WebP + Thumbnail + verify decode lại) và `rust_xlsxwriter`.
3. **Giai đoạn 3 — REST API `/api/v1` & OpenAPI**: Xây dựng toàn bộ endpoints `axum` + `utoipa` OpenAPI 3.1, TLS (`rustls`), và kiểm thử tích hợp API.
4. **Giai đoạn 4 — WebApp Mobile-First**: Xây dựng giao diện responsive cho mọi màn hình điện thoại, điều hướng `Khách hàng > Công trình`, 3 chế độ scan/chụp/upload, Card/Table view và Lightbox.
5. **Giai đoạn 5 — Rust GUI Control Panel & Windows Integration**: Xây dựng `eframe`/`egui` Control Panel, `tray-icon`, Log Viewer, `Single-Instance` (Mutex + Named Pipe), `Autostart` Registry, và `Firewall` UAC.

### Ma trận kiểm thử (Verification)
| Hạng mục | Tiêu chí đạt (Definition of Done) |
|---|---|
| **Image Optimization** | Ảnh gốc 4–8MB nén xuống còn vài trăm KB; `rxing` giải mã lại thành công 100% các mẫu QR IMOU & Barcode HIK/DAHUA sau nén |
| **API `/api/v1`** | Integration tests pass toàn bộ luồng `Customer -> Project -> Scan Preview -> Save Record (kèm idempotency) -> Media/Thumbnail -> Export Excel -> Clear`; `openapi.json` hợp lệ |
| **Mobile-First UI** | Hiển thị chuẩn không vỡ layout ở `320px`, `375px`, `430px` và desktop; chạy được cả 3 chế độ Live Scan, Chụp ảnh, Upload trên điện thoại qua HTTPS LAN |
| **GUI & System Tray** | `Start`/`Stop`/đổi Port hoạt động không kẹt socket; bấm `X` ẩn xuống Tray mà server vẫn chạy; `Thoát hoàn toàn` đóng sạch sẽ |
| **Single-Instance & OS** | Mở app lần 2 hoặc từ thư mục khác tự đánh thức cửa sổ cũ, không xung đột Port/DB; bật/tắt `Autostart` và `Firewall` hoạt động đúng trên Windows |
