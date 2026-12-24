use crate::os_win::get_lan_ips;
use rcgen::{generate_simple_self_signed, CertifiedKey};
use std::fs;
use std::path::{Path, PathBuf};

pub fn ensure_tls_certs(certs_dir: &Path) -> Result<(PathBuf, PathBuf), String> {
    let cert_path = certs_dir.join("cert.pem");
    let key_path = certs_dir.join("key.pem");

    if cert_path.exists() && key_path.exists() {
        return Ok((cert_path, key_path));
    }

    regenerate_tls_certs(certs_dir)
}

pub fn regenerate_tls_certs(certs_dir: &Path) -> Result<(PathBuf, PathBuf), String> {
    fs::create_dir_all(certs_dir).map_err(|e| format!("Lỗi tạo thư mục certs: {e}"))?;

    let mut sans = vec!["localhost".to_string(), "127.0.0.1".to_string()];
    for ip in get_lan_ips() {
        if !sans.contains(&ip) {
            sans.push(ip);
        }
    }

    let CertifiedKey { cert, key_pair } = generate_simple_self_signed(sans)
        .map_err(|e| format!("Lỗi tạo chứng chỉ TLS self-signed: {e}"))?;

    let cert_path = certs_dir.join("cert.pem");
    let key_path = certs_dir.join("key.pem");

    fs::write(&cert_path, cert.pem()).map_err(|e| format!("Lỗi ghi cert.pem: {e}"))?;
    fs::write(&key_path, key_pair.serialize_pem())
        .map_err(|e| format!("Lỗi ghi key.pem: {e}"))?;

    Ok((cert_path, key_path))
}
