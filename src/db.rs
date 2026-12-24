use chrono::Local;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;
use std::sync::{Arc, Mutex};
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Customer {
    pub id: String,
    pub name: String,
    pub phone: String,
    pub address: String,
    pub note: String,
    pub created_at: String,
    pub project_count: i64,
    pub record_count: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Project {
    pub id: String,
    pub customer_id: String,
    pub customer_name: Option<String>,
    pub name: String,
    pub location: String,
    pub status: String,
    pub note: String,
    pub created_at: String,
    pub record_count: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScanRecord {
    pub id: String,
    pub stt: i64,
    pub project_id: String,
    pub client_request_id: Option<String>,
    pub brand: String,
    pub sn: String,
    pub sc: Option<String>,
    pub pid: Option<String>,
    pub note: String,
    pub image_path: Option<String>,
    pub thumbnail_path: Option<String>,
    pub source_type: String,
    pub scanned_at: String,
}

#[derive(Debug, Deserialize)]
pub struct CreateCustomerInput {
    pub name: String,
    #[serde(default)]
    pub phone: String,
    #[serde(default)]
    pub address: String,
    #[serde(default)]
    pub note: String,
}

#[derive(Debug, Deserialize)]
pub struct UpdateCustomerInput {
    pub name: Option<String>,
    pub phone: Option<String>,
    pub address: Option<String>,
    pub note: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct CreateProjectInput {
    pub name: String,
    #[serde(default)]
    pub location: String,
    #[serde(default = "default_status")]
    pub status: String,
    #[serde(default)]
    pub note: String,
}

fn default_status() -> String {
    "active".to_string()
}

#[derive(Debug, Deserialize)]
pub struct UpdateProjectInput {
    pub name: Option<String>,
    pub location: Option<String>,
    pub status: Option<String>,
    pub note: Option<String>,
}

#[derive(Clone)]
pub struct Database {
    conn: Arc<Mutex<Connection>>,
}

#[derive(Debug)]
pub enum DbError {
    NotFound(String),
    Conflict { message: String, existing: ScanRecord },
    BadRequest(String),
    Internal(String),
}

impl std::fmt::Display for DbError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DbError::NotFound(s) | DbError::BadRequest(s) | DbError::Internal(s) => write!(f, "{s}"),
            DbError::Conflict { message, .. } => write!(f, "{message}"),
        }
    }
}

impl Database {
    pub fn open(db_path: &Path) -> Result<Self, String> {
        let conn =
            Connection::open(db_path).map_err(|e| format!("Không mở được SQLite: {e}"))?;
        conn.execute_batch(
            "
            PRAGMA journal_mode = WAL;
            PRAGMA foreign_keys = ON;

            CREATE TABLE IF NOT EXISTS customers (
                id TEXT PRIMARY KEY,
                name TEXT NOT NULL,
                phone TEXT NOT NULL DEFAULT '',
                address TEXT NOT NULL DEFAULT '',
                note TEXT NOT NULL DEFAULT '',
                created_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS projects (
                id TEXT PRIMARY KEY,
                customer_id TEXT NOT NULL,
                name TEXT NOT NULL,
                location TEXT NOT NULL DEFAULT '',
                status TEXT NOT NULL DEFAULT 'active',
                note TEXT NOT NULL DEFAULT '',
                created_at TEXT NOT NULL,
                FOREIGN KEY (customer_id) REFERENCES customers(id) ON DELETE CASCADE
            );

            CREATE TABLE IF NOT EXISTS scan_records (
                id TEXT PRIMARY KEY,
                project_id TEXT NOT NULL,
                client_request_id TEXT,
                brand TEXT NOT NULL,
                sn TEXT NOT NULL,
                sc TEXT,
                pid TEXT,
                note TEXT NOT NULL DEFAULT '',
                image_path TEXT,
                thumbnail_path TEXT,
                source_type TEXT NOT NULL DEFAULT 'upload',
                scanned_at TEXT NOT NULL,
                FOREIGN KEY (project_id) REFERENCES projects(id) ON DELETE CASCADE
            );

            CREATE INDEX IF NOT EXISTS idx_projects_customer ON projects(customer_id);
            CREATE INDEX IF NOT EXISTS idx_records_project ON scan_records(project_id);
            CREATE INDEX IF NOT EXISTS idx_records_sn ON scan_records(sn);
            CREATE UNIQUE INDEX IF NOT EXISTS idx_records_client_req
                ON scan_records(client_request_id) WHERE client_request_id IS NOT NULL;
            ",
        )
        .map_err(|e| format!("Lỗi khởi tạo schema SQLite: {e}"))?;

        Ok(Self {
            conn: Arc::new(Mutex::new(conn)),
        })
    }

    pub fn list_customers(&self, q: Option<&str>) -> Result<Vec<Customer>, DbError> {
        let conn = self.conn.lock().map_err(|e| DbError::Internal(e.to_string()))?;
        let pattern = q
            .map(|s| format!("%{}%", s.trim()))
            .unwrap_or_else(|| "%".to_string());
        let mut stmt = conn
            .prepare(
                "
                SELECT c.id, c.name, c.phone, c.address, c.note, c.created_at,
                       COUNT(DISTINCT p.id) AS project_count,
                       COUNT(r.id) AS record_count
                FROM customers c
                LEFT JOIN projects p ON p.customer_id = c.id
                LEFT JOIN scan_records r ON r.project_id = p.id
                WHERE c.name LIKE ?1 OR c.phone LIKE ?1 OR c.address LIKE ?1
                GROUP BY c.id
                ORDER BY c.created_at DESC
                ",
            )
            .map_err(|e| DbError::Internal(e.to_string()))?;

        let rows = stmt
            .query_map(params![pattern], |row| {
                Ok(Customer {
                    id: row.get(0)?,
                    name: row.get(1)?,
                    phone: row.get(2)?,
                    address: row.get(3)?,
                    note: row.get(4)?,
                    created_at: row.get(5)?,
                    project_count: row.get(6)?,
                    record_count: row.get(7)?,
                })
            })
            .map_err(|e| DbError::Internal(e.to_string()))?;

        let mut list = Vec::new();
        for r in rows {
            list.push(r.map_err(|e| DbError::Internal(e.to_string()))?);
        }
        Ok(list)
    }

    pub fn create_customer(&self, input: CreateCustomerInput) -> Result<Customer, DbError> {
        if input.name.trim().is_empty() {
            return Err(DbError::BadRequest("Tên khách hàng không được để trống.".into()));
        }
        let id = Uuid::new_v4().to_string();
        let now = Local::now().format("%Y-%m-%d %H:%M:%S").to_string();
        let conn = self.conn.lock().map_err(|e| DbError::Internal(e.to_string()))?;
        conn.execute(
            "INSERT INTO customers (id, name, phone, address, note, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![id, input.name.trim(), input.phone.trim(), input.address.trim(), input.note.trim(), now],
        )
        .map_err(|e| DbError::Internal(e.to_string()))?;

        Ok(Customer {
            id,
            name: input.name.trim().to_string(),
            phone: input.phone.trim().to_string(),
            address: input.address.trim().to_string(),
            note: input.note.trim().to_string(),
            created_at: now,
            project_count: 0,
            record_count: 0,
        })
    }

    pub fn get_customer(&self, id: &str) -> Result<Customer, DbError> {
        let conn = self.conn.lock().map_err(|e| DbError::Internal(e.to_string()))?;
        conn.query_row(
            "
            SELECT c.id, c.name, c.phone, c.address, c.note, c.created_at,
                   COUNT(DISTINCT p.id) AS project_count,
                   COUNT(r.id) AS record_count
            FROM customers c
            LEFT JOIN projects p ON p.customer_id = c.id
            LEFT JOIN scan_records r ON r.project_id = p.id
            WHERE c.id = ?1
            GROUP BY c.id
            ",
            params![id],
            |row| {
                Ok(Customer {
                    id: row.get(0)?,
                    name: row.get(1)?,
                    phone: row.get(2)?,
                    address: row.get(3)?,
                    note: row.get(4)?,
                    created_at: row.get(5)?,
                    project_count: row.get(6)?,
                    record_count: row.get(7)?,
                })
            },
        )
        .optional()
        .map_err(|e| DbError::Internal(e.to_string()))?
        .ok_or_else(|| DbError::NotFound("Không tìm thấy khách hàng.".into()))
    }

    pub fn update_customer(&self, id: &str, input: UpdateCustomerInput) -> Result<Customer, DbError> {
        let existing = self.get_customer(id)?;
        let name = input.name.unwrap_or(existing.name).trim().to_string();
        if name.is_empty() {
            return Err(DbError::BadRequest("Tên khách hàng không được để trống.".into()));
        }
        let phone = input.phone.unwrap_or(existing.phone).trim().to_string();
        let address = input.address.unwrap_or(existing.address).trim().to_string();
        let note = input.note.unwrap_or(existing.note).trim().to_string();

        {
            let conn = self.conn.lock().map_err(|e| DbError::Internal(e.to_string()))?;
            conn.execute(
                "UPDATE customers SET name = ?1, phone = ?2, address = ?3, note = ?4 WHERE id = ?5",
                params![name, phone, address, note, id],
            )
            .map_err(|e| DbError::Internal(e.to_string()))?;
        }
        self.get_customer(id)
    }

    pub fn delete_customer(&self, id: &str, images_root: &Path) -> Result<(), DbError> {
        let _ = self.get_customer(id)?;
        let media_paths: Vec<(Option<String>, Option<String>)> = {
            let conn = self.conn.lock().map_err(|e| DbError::Internal(e.to_string()))?;
            let mut stmt = conn
                .prepare(
                    "SELECT r.image_path, r.thumbnail_path FROM scan_records r
                     JOIN projects p ON p.id = r.project_id
                     WHERE p.customer_id = ?1",
                )
                .map_err(|e| DbError::Internal(e.to_string()))?;
            let rows = stmt
                .query_map(params![id], |row| Ok((row.get(0)?, row.get(1)?)))
                .map_err(|e| DbError::Internal(e.to_string()))?;
            let mut list = Vec::new();
            for r in rows {
                list.push(r.map_err(|e| DbError::Internal(e.to_string()))?);
            }
            conn.execute("DELETE FROM customers WHERE id = ?1", params![id])
                .map_err(|e| DbError::Internal(e.to_string()))?;
            list
        };
        for (img, thumb) in media_paths {
            remove_record_files_and_prune(images_root, img.as_deref(), thumb.as_deref());
        }
        let legacy_dir = images_root.join(id);
        if legacy_dir.exists() {
            let _ = fs::remove_dir_all(legacy_dir);
        }
        Ok(())
    }

    pub fn list_projects(&self, customer_id: &str) -> Result<Vec<Project>, DbError> {
        let _ = self.get_customer(customer_id)?;
        let conn = self.conn.lock().map_err(|e| DbError::Internal(e.to_string()))?;
        let mut stmt = conn
            .prepare(
                "
                SELECT p.id, p.customer_id, c.name, p.name, p.location, p.status, p.note, p.created_at,
                       COUNT(r.id) AS record_count
                FROM projects p
                JOIN customers c ON c.id = p.customer_id
                LEFT JOIN scan_records r ON r.project_id = p.id
                WHERE p.customer_id = ?1
                GROUP BY p.id
                ORDER BY p.created_at DESC
                ",
            )
            .map_err(|e| DbError::Internal(e.to_string()))?;

        let rows = stmt
            .query_map(params![customer_id], |row| {
                Ok(Project {
                    id: row.get(0)?,
                    customer_id: row.get(1)?,
                    customer_name: row.get(2)?,
                    name: row.get(3)?,
                    location: row.get(4)?,
                    status: row.get(5)?,
                    note: row.get(6)?,
                    created_at: row.get(7)?,
                    record_count: row.get(8)?,
                })
            })
            .map_err(|e| DbError::Internal(e.to_string()))?;

        let mut list = Vec::new();
        for r in rows {
            list.push(r.map_err(|e| DbError::Internal(e.to_string()))?);
        }
        Ok(list)
    }

    pub fn create_project(&self, customer_id: &str, input: CreateProjectInput) -> Result<Project, DbError> {
        let cust = self.get_customer(customer_id)?;
        if input.name.trim().is_empty() {
            return Err(DbError::BadRequest("Tên công trình không được để trống.".into()));
        }
        let id = Uuid::new_v4().to_string();
        let now = Local::now().format("%Y-%m-%d %H:%M:%S").to_string();
        let conn = self.conn.lock().map_err(|e| DbError::Internal(e.to_string()))?;
        conn.execute(
            "INSERT INTO projects (id, customer_id, name, location, status, note, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![id, customer_id, input.name.trim(), input.location.trim(), input.status.trim(), input.note.trim(), now],
        )
        .map_err(|e| DbError::Internal(e.to_string()))?;

        Ok(Project {
            id,
            customer_id: customer_id.to_string(),
            customer_name: Some(cust.name),
            name: input.name.trim().to_string(),
            location: input.location.trim().to_string(),
            status: input.status.trim().to_string(),
            note: input.note.trim().to_string(),
            created_at: now,
            record_count: 0,
        })
    }

    pub fn get_project(&self, id: &str) -> Result<Project, DbError> {
        let conn = self.conn.lock().map_err(|e| DbError::Internal(e.to_string()))?;
        conn.query_row(
            "
            SELECT p.id, p.customer_id, c.name, p.name, p.location, p.status, p.note, p.created_at,
                   COUNT(r.id) AS record_count
            FROM projects p
            JOIN customers c ON c.id = p.customer_id
            LEFT JOIN scan_records r ON r.project_id = p.id
            WHERE p.id = ?1
            GROUP BY p.id
            ",
            params![id],
            |row| {
                Ok(Project {
                    id: row.get(0)?,
                    customer_id: row.get(1)?,
                    customer_name: row.get(2)?,
                    name: row.get(3)?,
                    location: row.get(4)?,
                    status: row.get(5)?,
                    note: row.get(6)?,
                    created_at: row.get(7)?,
                    record_count: row.get(8)?,
                })
            },
        )
        .optional()
        .map_err(|e| DbError::Internal(e.to_string()))?
        .ok_or_else(|| DbError::NotFound("Không tìm thấy công trình.".into()))
    }

    pub fn update_project(&self, id: &str, input: UpdateProjectInput) -> Result<Project, DbError> {
        let existing = self.get_project(id)?;
        let name = input.name.unwrap_or(existing.name).trim().to_string();
        if name.is_empty() {
            return Err(DbError::BadRequest("Tên công trình không được để trống.".into()));
        }
        let location = input.location.unwrap_or(existing.location).trim().to_string();
        let status = input.status.unwrap_or(existing.status).trim().to_string();
        let note = input.note.unwrap_or(existing.note).trim().to_string();

        {
            let conn = self.conn.lock().map_err(|e| DbError::Internal(e.to_string()))?;
            conn.execute(
                "UPDATE projects SET name = ?1, location = ?2, status = ?3, note = ?4 WHERE id = ?5",
                params![name, location, status, note, id],
            )
            .map_err(|e| DbError::Internal(e.to_string()))?;
        }
        self.get_project(id)
    }

    pub fn delete_project(&self, id: &str, images_root: &Path) -> Result<(), DbError> {
        let proj = self.get_project(id)?;
        let media_paths: Vec<(Option<String>, Option<String>)> = {
            let conn = self.conn.lock().map_err(|e| DbError::Internal(e.to_string()))?;
            let mut stmt = conn
                .prepare("SELECT image_path, thumbnail_path FROM scan_records WHERE project_id = ?1")
                .map_err(|e| DbError::Internal(e.to_string()))?;
            let rows = stmt
                .query_map(params![id], |row| Ok((row.get(0)?, row.get(1)?)))
                .map_err(|e| DbError::Internal(e.to_string()))?;
            let mut list = Vec::new();
            for r in rows {
                list.push(r.map_err(|e| DbError::Internal(e.to_string()))?);
            }
            conn.execute("DELETE FROM projects WHERE id = ?1", params![id])
                .map_err(|e| DbError::Internal(e.to_string()))?;
            list
        };
        for (img, thumb) in media_paths {
            remove_record_files_and_prune(images_root, img.as_deref(), thumb.as_deref());
        }
        let legacy_dir = images_root.join(&proj.customer_id).join(id);
        if legacy_dir.exists() {
            let _ = fs::remove_dir_all(legacy_dir);
        }
        Ok(())
    }

    pub fn find_by_client_request_id(&self, req_id: &str) -> Result<Option<ScanRecord>, DbError> {
        let conn = self.conn.lock().map_err(|e| DbError::Internal(e.to_string()))?;
        conn.query_row(
            "SELECT id, project_id, client_request_id, brand, sn, sc, pid, note, image_path, thumbnail_path, source_type, scanned_at FROM scan_records WHERE client_request_id = ?1",
            params![req_id],
            |row| {
                Ok(ScanRecord {
                    id: row.get(0)?,
                    stt: 0,
                    project_id: row.get(1)?,
                    client_request_id: row.get(2)?,
                    brand: row.get(3)?,
                    sn: row.get(4)?,
                    sc: row.get(5)?,
                    pid: row.get(6)?,
                    note: row.get(7)?,
                    image_path: row.get(8)?,
                    thumbnail_path: row.get(9)?,
                    source_type: row.get(10)?,
                    scanned_at: row.get(11)?,
                })
            },
        )
        .optional()
        .map_err(|e| DbError::Internal(e.to_string()))
    }

    pub fn find_duplicate_sn(&self, project_id: &str, sn: &str) -> Result<Option<ScanRecord>, DbError> {
        let conn = self.conn.lock().map_err(|e| DbError::Internal(e.to_string()))?;
        conn.query_row(
            "SELECT id, project_id, client_request_id, brand, sn, sc, pid, note, image_path, thumbnail_path, source_type, scanned_at FROM scan_records WHERE project_id = ?1 AND sn = ?2 LIMIT 1",
            params![project_id, sn],
            |row| {
                Ok(ScanRecord {
                    id: row.get(0)?,
                    stt: 0,
                    project_id: row.get(1)?,
                    client_request_id: row.get(2)?,
                    brand: row.get(3)?,
                    sn: row.get(4)?,
                    sc: row.get(5)?,
                    pid: row.get(6)?,
                    note: row.get(7)?,
                    image_path: row.get(8)?,
                    thumbnail_path: row.get(9)?,
                    source_type: row.get(10)?,
                    scanned_at: row.get(11)?,
                })
            },
        )
        .optional()
        .map_err(|e| DbError::Internal(e.to_string()))
    }

    pub fn insert_record(&self, rec: ScanRecord) -> Result<ScanRecord, DbError> {
        let conn = self.conn.lock().map_err(|e| DbError::Internal(e.to_string()))?;
        conn.execute(
            "INSERT INTO scan_records (id, project_id, client_request_id, brand, sn, sc, pid, note, image_path, thumbnail_path, source_type, scanned_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
            params![
                rec.id,
                rec.project_id,
                rec.client_request_id,
                rec.brand,
                rec.sn,
                rec.sc,
                rec.pid,
                rec.note,
                rec.image_path,
                rec.thumbnail_path,
                rec.source_type,
                rec.scanned_at
            ],
        )
        .map_err(|e| DbError::Internal(e.to_string()))?;
        Ok(rec)
    }

    pub fn overwrite_record(
        &self,
        existing_id: &str,
        brand: &str,
        sc: Option<&str>,
        pid: Option<&str>,
        note: &str,
        image_path: Option<&str>,
        thumbnail_path: Option<&str>,
        source_type: &str,
        scanned_at: &str,
        images_root: &Path,
    ) -> Result<ScanRecord, DbError> {
        let old = self.get_record(existing_id)?;
        let final_img = image_path.map(str::to_string).or(old.image_path.clone());
        let final_thumb = thumbnail_path.map(str::to_string).or(old.thumbnail_path.clone());

        {
            let conn = self.conn.lock().map_err(|e| DbError::Internal(e.to_string()))?;
            conn.execute(
                "UPDATE scan_records
                 SET brand = ?1, sc = ?2, pid = ?3, note = ?4,
                     image_path = ?5, thumbnail_path = ?6, source_type = ?7, scanned_at = ?8
                 WHERE id = ?9",
                params![
                    brand,
                    sc,
                    pid,
                    note,
                    final_img,
                    final_thumb,
                    source_type,
                    scanned_at,
                    existing_id
                ],
            )
            .map_err(|e| DbError::Internal(e.to_string()))?;
        }

        // Clean up old image files if replaced by new ones
        if image_path.is_some() {
            if let Some(old_img) = old.image_path {
                if final_img.as_deref() != Some(old_img.as_str()) {
                    let _ = fs::remove_file(images_root.join(old_img));
                }
            }
            if let Some(old_th) = old.thumbnail_path {
                if final_thumb.as_deref() != Some(old_th.as_str()) {
                    let _ = fs::remove_file(images_root.join(old_th));
                }
            }
        }

        self.get_record(existing_id)
    }

    pub fn list_records(
        &self,
        project_id: &str,
        brand: Option<&str>,
        q: Option<&str>,
        sort_by: Option<&str>,
        direction: Option<&str>,
    ) -> Result<Vec<ScanRecord>, DbError> {
        let _ = self.get_project(project_id)?;
        let conn = self.conn.lock().map_err(|e| DbError::Internal(e.to_string()))?;

        let order_col = match sort_by.unwrap_or("scanned_at") {
            "sn" => "sn",
            "brand" => "brand",
            "note" => "note",
            "sc" => "sc",
            "pid" => "pid",
            _ => "scanned_at",
        };
        let order_dir = if direction.unwrap_or("desc").eq_ignore_ascii_case("asc") {
            "ASC"
        } else {
            "DESC"
        };

        let brand_filter = brand.map(|b| b.trim().to_lowercase()).filter(|b| !b.is_empty());
        let q_pattern = q.map(|s| format!("%{}%", s.trim())).filter(|s| s != "%%");

        let sql = format!(
            "
            SELECT id, project_id, client_request_id, brand, sn, sc, pid, note, image_path, thumbnail_path, source_type, scanned_at
            FROM scan_records
            WHERE project_id = ?1
              AND (?2 IS NULL OR brand = ?2)
              AND (?3 IS NULL OR sn LIKE ?3 OR note LIKE ?3 OR IFNULL(sc,'') LIKE ?3 OR IFNULL(pid,'') LIKE ?3)
            ORDER BY {order_col} {order_dir}
            "
        );

        let mut stmt = conn.prepare(&sql).map_err(|e| DbError::Internal(e.to_string()))?;
        let rows = stmt
            .query_map(params![project_id, brand_filter, q_pattern], |row| {
                Ok(ScanRecord {
                    id: row.get(0)?,
                    stt: 0,
                    project_id: row.get(1)?,
                    client_request_id: row.get(2)?,
                    brand: row.get(3)?,
                    sn: row.get(4)?,
                    sc: row.get(5)?,
                    pid: row.get(6)?,
                    note: row.get(7)?,
                    image_path: row.get(8)?,
                    thumbnail_path: row.get(9)?,
                    source_type: row.get(10)?,
                    scanned_at: row.get(11)?,
                })
            })
            .map_err(|e| DbError::Internal(e.to_string()))?;

        let mut list = Vec::new();
        for (idx, r) in rows.enumerate() {
            let mut rec = r.map_err(|e| DbError::Internal(e.to_string()))?;
            rec.stt = (idx + 1) as i64;
            list.push(rec);
        }
        Ok(list)
    }

    pub fn get_record(&self, id: &str) -> Result<ScanRecord, DbError> {
        let conn = self.conn.lock().map_err(|e| DbError::Internal(e.to_string()))?;
        conn.query_row(
            "SELECT id, project_id, client_request_id, brand, sn, sc, pid, note, image_path, thumbnail_path, source_type, scanned_at FROM scan_records WHERE id = ?1",
            params![id],
            |row| {
                Ok(ScanRecord {
                    id: row.get(0)?,
                    stt: 0,
                    project_id: row.get(1)?,
                    client_request_id: row.get(2)?,
                    brand: row.get(3)?,
                    sn: row.get(4)?,
                    sc: row.get(5)?,
                    pid: row.get(6)?,
                    note: row.get(7)?,
                    image_path: row.get(8)?,
                    thumbnail_path: row.get(9)?,
                    source_type: row.get(10)?,
                    scanned_at: row.get(11)?,
                })
            },
        )
        .optional()
        .map_err(|e| DbError::Internal(e.to_string()))?
        .ok_or_else(|| DbError::NotFound("Không tìm thấy bản ghi.".into()))
    }

    pub fn update_record(
        &self,
        id: &str,
        note: Option<String>,
        sn: Option<String>,
        sc: Option<String>,
    ) -> Result<ScanRecord, DbError> {
        let existing = self.get_record(id)?;
        let new_note = note.unwrap_or(existing.note);
        let new_sn = sn.unwrap_or(existing.sn).trim().to_string();
        let new_sc = match sc {
            Some(s) => {
                let t = s.trim().to_string();
                if t.is_empty() { None } else { Some(t) }
            }
            None => existing.sc,
        };
        if new_sn.is_empty() {
            return Err(DbError::BadRequest("Serial Number không được rỗng.".into()));
        }
        {
            let conn = self.conn.lock().map_err(|e| DbError::Internal(e.to_string()))?;
            conn.execute(
                "UPDATE scan_records SET note = ?1, sn = ?2, sc = ?3 WHERE id = ?4",
                params![new_note, new_sn, new_sc, id],
            )
            .map_err(|e| DbError::Internal(e.to_string()))?;
        }
        self.get_record(id)
    }

    pub fn delete_record(&self, id: &str, images_root: &Path) -> Result<(), DbError> {
        let rec = self.get_record(id)?;
        {
            let conn = self.conn.lock().map_err(|e| DbError::Internal(e.to_string()))?;
            conn.execute("DELETE FROM scan_records WHERE id = ?1", params![id])
                .map_err(|e| DbError::Internal(e.to_string()))?;
        }
        remove_record_files_and_prune(
            images_root,
            rec.image_path.as_deref(),
            rec.thumbnail_path.as_deref(),
        );
        Ok(())
    }

    pub fn clear_project_with_backup(
        &self,
        project_id: &str,
        images_root: &Path,
        backup_dir: &Path,
    ) -> Result<String, DbError> {
        let proj = self.get_project(project_id)?;
        let records = self.list_records(project_id, None, None, Some("scanned_at"), Some("asc"))?;
        if records.is_empty() {
            return Ok("Công trình chưa có dữ liệu để xóa.".to_string());
        }

        let ts = Local::now().format("%Y-%m-%d_%H%M%S").to_string();
        let backup_sub = backup_dir.join(format!("project_{}_{}", proj.id, ts));
        fs::create_dir_all(&backup_sub).map_err(|e| DbError::Internal(e.to_string()))?;

        let json_path = backup_sub.join("records.json");
        let json_str =
            serde_json::to_string_pretty(&records).map_err(|e| DbError::Internal(e.to_string()))?;
        fs::write(&json_path, json_str).map_err(|e| DbError::Internal(e.to_string()))?;

        let backup_img_dir = backup_sub.join("images");
        fs::create_dir_all(&backup_img_dir).map_err(|e| DbError::Internal(e.to_string()))?;
        for rec in &records {
            for rel_opt in [&rec.image_path, &rec.thumbnail_path] {
                if let Some(rel) = rel_opt {
                    let src = images_root.join(rel);
                    if src.exists() {
                        if let Some(fname) = src.file_name() {
                            let dst = backup_img_dir.join(fname);
                            if fs::rename(&src, &dst).is_err() {
                                let _ = fs::copy(&src, &dst);
                                let _ = fs::remove_file(&src);
                            }
                        }
                    }
                    prune_empty_parents(images_root, &src);
                }
            }
        }

        let conn = self.conn.lock().map_err(|e| DbError::Internal(e.to_string()))?;
        conn.execute("DELETE FROM scan_records WHERE project_id = ?1", params![project_id])
            .map_err(|e| DbError::Internal(e.to_string()))?;

        Ok(backup_sub.display().to_string())
    }

    pub fn list_customer_records_with_project(
        &self,
        customer_id: &str,
    ) -> Result<Vec<(String, ScanRecord)>, DbError> {
        let _ = self.get_customer(customer_id)?;
        let conn = self.conn.lock().map_err(|e| DbError::Internal(e.to_string()))?;
        let mut stmt = conn
            .prepare(
                "
                SELECT p.name, r.id, r.project_id, r.client_request_id, r.brand, r.sn, r.sc, r.pid,
                       r.note, r.image_path, r.thumbnail_path, r.source_type, r.scanned_at
                FROM scan_records r
                JOIN projects p ON p.id = r.project_id
                WHERE p.customer_id = ?1
                ORDER BY p.name ASC, r.scanned_at ASC
                ",
            )
            .map_err(|e| DbError::Internal(e.to_string()))?;

        let rows = stmt
            .query_map(params![customer_id], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    ScanRecord {
                        id: row.get(1)?,
                        stt: 0,
                        project_id: row.get(2)?,
                        client_request_id: row.get(3)?,
                        brand: row.get(4)?,
                        sn: row.get(5)?,
                        sc: row.get(6)?,
                        pid: row.get(7)?,
                        note: row.get(8)?,
                        image_path: row.get(9)?,
                        thumbnail_path: row.get(10)?,
                        source_type: row.get(11)?,
                        scanned_at: row.get(12)?,
                    },
                ))
            })
            .map_err(|e| DbError::Internal(e.to_string()))?;

        let mut out = Vec::new();
        for (idx, r) in rows.enumerate() {
            let (pname, mut rec) = r.map_err(|e| DbError::Internal(e.to_string()))?;
            rec.stt = (idx + 1) as i64;
            out.push((pname, rec));
        }
        Ok(out)
    }

    pub fn import_legacy_json_files(&self, search_dir: &Path) -> Result<usize, DbError> {
        let legacy_files = [
            ("hik", search_dir.join("hik_data.json")),
            ("imou", search_dir.join("imou_data.json")),
            ("dahua", search_dir.join("dahua_data.json")),
        ];

        #[derive(Deserialize)]
        struct LegacyItem {
            sn: Option<String>,
            sc: Option<String>,
            pid: Option<String>,
            note: Option<String>,
            timestamp: Option<String>,
        }

        let mut items_to_import: Vec<(String, LegacyItem)> = Vec::new();
        for (brand, path) in &legacy_files {
            if path.exists() {
                if let Ok(content) = fs::read_to_string(path) {
                    if let Ok(parsed) = serde_json::from_str::<Vec<LegacyItem>>(&content) {
                        for item in parsed {
                            if item.sn.as_deref().map(|s| !s.trim().is_empty()).unwrap_or(false) {
                                items_to_import.push((brand.to_string(), item));
                            }
                        }
                    }
                }
            }
        }

        if items_to_import.is_empty() {
            return Ok(0);
        }

        let customer = self.create_customer(CreateCustomerInput {
            name: "Khách hàng mặc định".to_string(),
            phone: String::new(),
            address: String::new(),
            note: "Tự động import từ dữ liệu JSON cũ".to_string(),
        })?;

        let project = self.create_project(
            &customer.id,
            CreateProjectInput {
                name: "Dữ liệu cũ (Legacy JSON)".to_string(),
                location: String::new(),
                status: "active".to_string(),
                note: "Import từ hik_data.json / imou_data.json / dahua_data.json".to_string(),
            },
        )?;

        let mut imported = 0usize;
        for (brand, item) in items_to_import {
            let rec = ScanRecord {
                id: Uuid::new_v4().to_string(),
                stt: 0,
                project_id: project.id.clone(),
                client_request_id: None,
                brand,
                sn: item.sn.unwrap_or_default(),
                sc: item.sc,
                pid: item.pid,
                note: item.note.unwrap_or_default(),
                image_path: None,
                thumbnail_path: None,
                source_type: "legacy_import".to_string(),
                scanned_at: item
                    .timestamp
                    .unwrap_or_else(|| Local::now().format("%Y-%m-%d %H:%M:%S").to_string()),
            };
            self.insert_record(rec)?;
            imported += 1;
        }
        Ok(imported)
    }
}

fn prune_empty_parents(images_root: &Path, file_path: &Path) {
    let mut cur = file_path.parent();
    while let Some(dir) = cur {
        if dir == images_root {
            break;
        }
        if fs::remove_dir(dir).is_err() {
            break;
        }
        cur = dir.parent();
    }
}

fn remove_record_files_and_prune(
    images_root: &Path,
    image_path: Option<&str>,
    thumbnail_path: Option<&str>,
) {
    for rel_opt in [image_path, thumbnail_path] {
        if let Some(rel) = rel_opt {
            let p = images_root.join(rel);
            let _ = fs::remove_file(&p);
            prune_empty_parents(images_root, &p);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_customer_project_record_lifecycle_and_legacy_import() {
        let tmp = std::env::temp_dir().join(format!("scanqr_db_test_{}", Uuid::new_v4()));
        fs::create_dir_all(&tmp).unwrap();
        let db = Database::open(&tmp.join("test.db")).unwrap();

        let cust = db
            .create_customer(CreateCustomerInput {
                name: "Công ty ABC".into(),
                phone: "0909123456".into(),
                address: "HCM".into(),
                note: "".into(),
            })
            .unwrap();
        let proj = db
            .create_project(
                &cust.id,
                CreateProjectInput {
                    name: "Kho Thủ Đức".into(),
                    location: "Thủ Đức".into(),
                    status: "active".into(),
                    note: "".into(),
                },
            )
            .unwrap();

        let rec = ScanRecord {
            id: Uuid::new_v4().to_string(),
            stt: 0,
            project_id: proj.id.clone(),
            client_request_id: Some("req-1".into()),
            brand: "hik".into(),
            sn: "GD8397879".into(),
            sc: None,
            pid: None,
            note: "CAM01".into(),
            image_path: None,
            thumbnail_path: None,
            source_type: "upload".into(),
            scanned_at: "2026-12-24 23:00:00".into(),
        };
        db.insert_record(rec).unwrap();

        assert!(db.find_by_client_request_id("req-1").unwrap().is_some());
        let dup = db.find_duplicate_sn(&proj.id, "GD8397879").unwrap().unwrap();

        // Test overwrite duplicate SN
        let overwritten = db
            .overwrite_record(
                &dup.id,
                "hik",
                None,
                None,
                "CAM01-UPDATED",
                None,
                None,
                "upload",
                "2026-12-25 04:10:00",
                &tmp,
            )
            .unwrap();
        assert_eq!(overwritten.note, "CAM01-UPDATED");

        let list = db.list_records(&proj.id, None, None, None, None).unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].sn, "GD8397879");
        assert_eq!(list[0].note, "CAM01-UPDATED");

        // Test export excel bytes
        let xlsx = crate::exporter::export_project_excel("Kho Thủ Đức", &list, &tmp).unwrap();
        assert!(xlsx.len() > 500);

        // Test breadcrumb image folder cleanup on delete_record
        let img_rel = "Công ty ABC/Kho Thủ Đức/test.webp";
        let thumb_rel = "Công ty ABC/Kho Thủ Đức/test_thumb.webp";
        let img_abs = tmp.join(img_rel);
        let thumb_abs = tmp.join(thumb_rel);
        fs::create_dir_all(img_abs.parent().unwrap()).unwrap();
        fs::write(&img_abs, b"img").unwrap();
        fs::write(&thumb_abs, b"thumb").unwrap();
        let rec2 = ScanRecord {
            id: Uuid::new_v4().to_string(),
            stt: 0,
            project_id: proj.id.clone(),
            client_request_id: None,
            brand: "dahua".into(),
            sn: "DH999".into(),
            sc: None,
            pid: None,
            note: "".into(),
            image_path: Some(img_rel.into()),
            thumbnail_path: Some(thumb_rel.into()),
            source_type: "upload".into(),
            scanned_at: "2026-12-25 05:36:00".into(),
        };
        let rec2_id = rec2.id.clone();
        db.insert_record(rec2).unwrap();
        db.delete_record(&rec2_id, &tmp).unwrap();
        assert!(!img_abs.exists());
        assert!(!thumb_abs.exists());
        assert!(!tmp.join("Công ty ABC").exists());

        let _ = fs::remove_dir_all(&tmp);
    }
}
