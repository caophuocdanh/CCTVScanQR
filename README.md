# ScanQR (CCTV-SN-Scan) — Hệ Thống Quét & Quản Lý Serial CCTV (100% Rust)

Ứng dụng desktop + web server viết **100% bằng Rust**, đóng gói thành **1 file thực thi duy nhất (`scanqr.exe`)**, phục vụ quét mã QR / Barcode thiết bị CCTV (**IMOU**, **HIKVISION**, **DAHUA**), quản lý phân cấp **Khách hàng > Công trình**, lưu ảnh đối soát tối ưu dung lượng và xuất báo cáo Excel kèm hình ảnh.

---

## Tính năng chính

### 1. Quản lý phân cấp & Lưu trữ đồng bộ
- Tổ chức dữ liệu theo cây **Khách hàng → Công trình → Thiết bị** trên **SQLite** (`rusqlite` bundled).
- Lưu ảnh theo đúng cấu trúc thư mục breadcrumb: `storage/images/<Tên Khách hàng>/<Tên Công trình>/`.
- Khi xóa thiết bị, công trình hoặc khách hàng: tự động xóa đồng bộ toàn bộ ảnh gốc + thumbnail và dọn sạch thư mục rỗng.
- Hỗ trợ **Import dữ liệu cũ** từ `hik_data.json` / `imou_data.json` / `dahua_data.json` vào nhóm mặc định.
- **Clear & Backup**: Tự động sao lưu JSON + ảnh công trình vào `backup/` trước khi làm sạch dữ liệu.

### 2. WebApp Mobile-First (PC & Điện thoại)
- Giao diện tối ưu cho mọi màn hình điện thoại và desktop, hỗ trợ **SVG Icons**, chuyển đổi **List / Grid**, và **Lightbox** phóng to ảnh tem.
- **3 chế độ quét & nhập ảnh**:
  1. **Scan trực tiếp** bằng camera sau (`getUserMedia`).
  2. **Chụp ảnh trực tiếp** từ điện thoại.
  3. **Upload ảnh có sẵn** từ thư viện / máy tính.
- **Xử lý ảnh thông minh**:
  - Hỗ trợ giải mã ảnh có **nhiều QR/Barcode** cùng lúc (`GenericMultipleBarcodeReader`) và lọc đúng định dạng hãng (IMOU `{SN, SC, PID}` tự điền `Security Code` & `PID`; HIKVISION/DAHUA 1D Barcode).
  - Tự động xoay ảnh đúng chiều theo góc đọc được (`0° / 90° / 180° / 270°` + EXIF), đồng thời có công cụ **Cắt & Xoay thủ công** nếu cần khoanh vùng mã.
  - Tối ưu dung lượng bằng **WebP** + **Thumbnail 320px**, tự động fallback giữ độ phân giải gốc nếu ảnh nén làm giảm khả năng đọc mã.
  - Cảnh báo và cho phép **cập nhật (ghi đè)** nếu `Serial Number` đã tồn tại trong cùng công trình.

### 3. Xuất báo cáo Excel (`.xlsx`)
- Xuất báo cáo theo từng **Công trình** hoặc tổng hợp theo **Khách hàng** (`rust_xlsxwriter`).
- **Nhúng trực tiếp hình ảnh** vào từng dòng trong file Excel để đối soát.

### 4. Windows 10 GUI Control Panel & Tích hợp hệ thống
- Giao diện **Windows 10 Fluent Light** hiển thị trạng thái `Đang chạy / Đã dừng`, uptime, URL truy cập PC & LAN kèm **mã QR** để điện thoại quét mở nhanh.
- Điều khiển `Khởi động / Dừng / Khởi động lại`, đổi Port, bật/tắt **HTTPS** (self-signed TLS cho camera LAN), **Bearer Token**, **Tự khởi động cùng Windows** (khởi động ẩn dưới khay hệ thống với `--minimized`), **Mở / Đóng Firewall** (UAC), và **Log Viewer** nạp sẵn lịch sử.
- **Chạy ngầm System Tray**: Thu gọn xuống khay hệ thống khi bấm `X`, hỗ trợ `Mở Control Panel`, `Bật / Tắt Server`, `Thoát hoàn toàn`.
- **Single-Instance & Portable Mode**: Chống mở trùng tiến trình (tự đánh thức cửa sổ đang ẩn qua Named Pipe); mặc định lưu dữ liệu tại `%LOCALAPPDATA%\ScanQR\` và tự động chuyển sang `./data` khi có file `portable.flag`.

### 5. REST API `/api/v1` cho Web, Mobile & PC Client
- API chuẩn hóa dưới tiền tố `/api/v1` kèm đặc tả OpenAPI 3.1 tại `/api/v1/openapi.json` (chi tiết xem [PROJECT_ANALYSIS.md](docs/PROJECT_ANALYSIS.md)).

---

## Cấu trúc thư mục

```text
ScanQR/
├── Cargo.toml              # Cấu hình crate & dependencies Rust
├── build.rs                # Tự động sinh version v[yy].[mm].[dd] build [hh][MM] & nhúng app.ico
├── build_portable.bat      # Script tự động test, build release & đóng gói Portable ZIP
├── assets/
│   ├── app.ico             # Icon ứng dụng Windows (EXE, Taskbar, Favicon)
│   └── app_icon.png        # Icon PNG (Window, System Tray, Open Graph)
├── static/                 # Logo thương hiệu (imou.png, hik.png, dahua.png) nhúng vào binary
├── web/
│   └── index.html          # WebApp Mobile-First (nhúng trực tiếp vào binary)
├── src/
│   ├── main.rs             # Điểm khởi chạy, Single-Instance, Viewport & GUI
│   ├── gui.rs              # Windows 10 GUI Control Panel & System Tray
│   ├── server.rs           # Axum REST API /api/v1 & TLS server
│   ├── db.rs               # SQLite schema, CRUD Khách hàng/Công trình/Thiết bị & Backup
│   ├── scanner.rs          # Giải mã QR/Barcode (rxing) & bộ lọc đa mã
│   ├── image_proc.rs       # EXIF, Smart Resize, nén WebP & phân thư mục breadcrumb
│   ├── exporter.rs         # Xuất Excel .xlsx kèm nhúng ảnh
│   ├── os_win.rs           # Windows Autostart Registry, Firewall UAC, LAN IP
│   ├── single_instance.rs  # Named Mutex & Named Pipe IPC
│   ├── paths.rs            # Chuẩn hóa đường dẫn LOCALAPPDATA / Portable
│   ├── config.rs           # Đọc/ghi config.toml
│   ├── tls.rs              # Tạo chứng chỉ TLS self-signed cho LAN
│   ├── logging.rs          # Tracing log file & ring-buffer cho GUI
│   └── version.rs          # Thông tin tên & phiên bản app
└── docs/
    └── PROJECT_ANALYSIS.md # Tài liệu phân tích kỹ thuật & kiến trúc hệ thống
```

---

## Yêu cầu & Build

### Yêu cầu
- [Rust Toolchain](https://rustup.rs/) (`rustc` / `cargo` phiên bản ổn định mới nhất, hỗ trợ MSVC trên Windows).

### Chạy kiểm thử & Build nhanh
```bat
:: Chạy toàn bộ unit tests
cargo test --release

:: Build bản Release (target\release\scanqr.exe)
cargo build --release
```

### Build & Đóng gói Portable tự động
Chạy tệp `build_portable.bat`:
- Tự động đóng tiến trình `scanqr.exe` đang chạy (nếu có).
- Sinh phiên bản theo thời gian build `v[yy].[mm].[dd] build [hh][MM]`.
- Chạy `cargo test --release` và `cargo build --release`.
- Đóng gói thư mục `dist\ScanQR_Portable\` (kèm `portable.flag`, `version.txt`) và nén thành `dist\ScanQR_Portable_<timestamp>.zip`.

---

## Hướng dẫn sử dụng nhanh

1. Chạy `scanqr.exe` (từ `target\release\scanqr.exe` hoặc `dist\ScanQR_Portable\scanqr.exe`).
2. Trên **GUI Control Panel**:
   - Nếu cần truy cập từ điện thoại trong cùng Wi-Fi, bấm **Mở Firewall** cho Port hiện tại (mặc định `5005`).
   - Nếu cần mở **Camera trực tiếp** trên trình duyệt điện thoại, bật tùy chọn **Bật HTTPS** và tải chứng chỉ tại nút `Cert` trên WebApp.
   - Bấm **Mở WebApp** trên máy tính hoặc quét **mã QR** trên Control Panel bằng điện thoại.
3. Trên **WebApp**:
   - Tạo hoặc chọn **Khách hàng** → tạo hoặc chọn **Công trình**.
   - Chọn logo hãng (**IMOU**, **HIKVISION**, **DAHUA**) → chọn **Scan**, **Chụp**, hoặc **Upload**.
   - Nhập ghi chú (`Note`) và bấm **Lưu kèm hình ảnh**.
   - Dùng **Export Excel** để tải báo cáo `.xlsx` (có sẵn hình ảnh đối soát) hoặc **Clear & Backup** để sao lưu và làm sạch công trình.
