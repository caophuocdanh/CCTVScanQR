use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub port: u16,
    pub https_enabled: bool,
    pub auth_enabled: bool,
    pub auth_token: String,
    pub autostart: bool,
    pub minimize_to_tray: bool,
    pub max_image_dim: u32,
    pub webp_quality: f32,
    pub last_firewall_port: Option<u16>,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            port: 5005,
            https_enabled: false,
            auth_enabled: false,
            auth_token: Uuid::new_v4().to_string().replace('-', ""),
            autostart: false,
            minimize_to_tray: true,
            max_image_dim: 1600,
            webp_quality: 88.0,
            last_firewall_port: None,
        }
    }
}

impl AppConfig {
    pub fn load(path: &Path) -> Self {
        if let Ok(content) = fs::read_to_string(path) {
            if let Ok(cfg) = toml::from_str::<AppConfig>(&content) {
                return cfg;
            }
        }
        let cfg = Self::default();
        let _ = cfg.save(path);
        cfg
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        let toml_str =
            toml::to_string_pretty(self).map_err(|e| format!("Lỗi serialize config: {e}"))?;
        fs::write(path, toml_str).map_err(|e| format!("Lỗi ghi config {}: {e}", path.display()))
    }
}
