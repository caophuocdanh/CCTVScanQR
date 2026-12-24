use chrono::Local;

fn main() {
    println!("cargo:rerun-if-env-changed=SCANQR_BUILD_VERSION");
    println!("cargo:rerun-if-changed=build.rs");

    let version_str = if let Ok(v) = std::env::var("SCANQR_BUILD_VERSION") {
        if !v.trim().is_empty() {
            v
        } else {
            Local::now().format("v%y.%m.%d build %H%M").to_string()
        }
    } else {
        Local::now().format("v%y.%m.%d build %H%M").to_string()
    };

    println!("cargo:rustc-env=SCANQR_APP_VERSION={}", version_str);

    if std::env::var_os("CARGO_CFG_WINDOWS").is_some() {
        println!("cargo:rerun-if-changed=assets/app.ico");
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/app.ico");
        res.set("ProductName", "ScanQR - CCTV SN Manager");
        res.set("FileDescription", "ScanQR - Công cụ quét và quản lý Serial CCTV");
        res.set("ProductVersion", &version_str);
        if let Err(e) = res.compile() {
            println!("cargo:warning=Không nhúng được icon Windows: {e}");
        }
    }
}
