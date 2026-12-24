use directories::ProjectDirs;
use std::fs;
use std::path::PathBuf;

#[derive(Debug, Clone)]
pub struct AppPaths {
    pub exe_path: PathBuf,
    pub exe_dir: PathBuf,
    pub data_dir: PathBuf,
    pub db_path: PathBuf,
    pub config_path: PathBuf,
    pub images_dir: PathBuf,
    pub logs_dir: PathBuf,
    pub backup_dir: PathBuf,
    pub certs_dir: PathBuf,
    pub is_portable: bool,
}

impl AppPaths {
    pub fn resolve() -> Result<Self, String> {
        let exe_path = std::env::current_exe()
            .map_err(|e| format!("Không xác định được đường dẫn exe: {e}"))?;
        let exe_dir = exe_path
            .parent()
            .map(PathBuf::from)
            .ok_or_else(|| "Không xác định được thư mục chứa exe".to_string())?;

        let portable_flag = exe_dir.join("portable.flag");
        let is_portable = portable_flag.exists();

        let data_dir = if is_portable {
            exe_dir.join("data")
        } else if let Some(proj_dirs) = ProjectDirs::from("", "", "ScanQR") {
            proj_dirs.data_local_dir().to_path_buf()
        } else {
            exe_dir.join("data")
        };

        let paths = Self {
            exe_path,
            exe_dir,
            db_path: data_dir.join("scanqr.db"),
            config_path: data_dir.join("config.toml"),
            images_dir: data_dir.join("storage").join("images"),
            logs_dir: data_dir.join("logs"),
            backup_dir: data_dir.join("backup"),
            certs_dir: data_dir.join("certs"),
            data_dir,
            is_portable,
        };

        paths.ensure_dirs()?;
        Ok(paths)
    }

    pub fn ensure_dirs(&self) -> Result<(), String> {
        for dir in [
            &self.data_dir,
            &self.images_dir,
            &self.logs_dir,
            &self.backup_dir,
            &self.certs_dir,
        ] {
            fs::create_dir_all(dir)
                .map_err(|e| format!("Không thể tạo thư mục {}: {e}", dir.display()))?;
        }
        Ok(())
    }
}
