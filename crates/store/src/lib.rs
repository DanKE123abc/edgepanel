use std::path::Path;
use std::sync::Mutex;

use edgepanel_core::{AppError, AppResult, now_str, now_unix};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};

pub struct Store {
    conn: Mutex<Connection>,
    sys_conn: Mutex<Connection>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct User {
    pub id: i64,
    pub name: String,
    #[serde(skip_serializing)]
    pub password: String,
    pub login_ip: String,
    pub login_time: String,
    pub phone: String,
    pub email: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LogEntry {
    pub id: i64,
    #[serde(rename = "type")]
    pub log_type: String,
    pub log: String,
    pub uid: i64,
    pub add_time: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Site {
    pub id: i64,
    pub name: String,
    pub path: String,
    pub status: String,
    pub index: String,
    pub type_id: i64,
    pub ps: String,
    pub edate: String,
    pub ssl_effective_date: String,
    pub ssl_expiration_date: String,
    pub add_time: String,
    pub update_time: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SiteType {
    pub id: i64,
    pub name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Domain {
    pub id: i64,
    pub pid: i64,
    pub name: String,
    pub port: i64,
    pub main: i64,
    pub add_time: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FirewallRule {
    pub id: i64,
    pub port: String,
    pub protocol: String,
    pub ps: String,
    pub add_time: String,
    pub update_time: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CrontabJob {
    pub id: i64,
    pub name: String,
    #[serde(rename = "type")]
    pub cron_type: String,
    pub where1: String,
    pub where_hour: i64,
    pub where_minute: i64,
    pub echo: String,
    pub status: i64,
    pub save: i64,
    pub backup_to: String,
    pub sname: String,
    pub sbody: String,
    pub stype: String,
    pub url_address: String,
    pub attr: String,
    pub add_time: String,
    pub update_time: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TaskRecord {
    pub id: i64,
    pub name: String,
    #[serde(rename = "type")]
    pub task_type: String,
    pub start: i64,
    pub end: i64,
    pub cmd: String,
    pub status: i64,
    pub add_time: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackupRecord {
    pub id: i64,
    pub pid: i64,
    #[serde(rename = "type")]
    pub backup_type: i64,
    pub name: String,
    pub filename: String,
    pub size: i64,
    pub add_time: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PanelLink {
    pub id: i64,
    pub title: String,
    pub url: String,
    pub username: String,
    pub password: String,
    pub click: i64,
    pub add_time: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MetricPoint {
    pub addtime: i64,
    pub cpu: f64,
    pub mem: f64,
    pub load_one: f64,
    pub load_five: f64,
    pub load_fifteen: f64,
    pub net_up: f64,
    pub net_down: f64,
    pub disk_read_bytes: f64,
    pub disk_write_bytes: f64,
    pub disk_read_count: i64,
    pub disk_write_count: i64,
    pub disk_time_ms: i64,
}

fn db_err(e: rusqlite::Error) -> AppError {
    AppError::Db(e.to_string())
}

const PANEL_SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS `backup` (
  `id` INTEGER PRIMARY KEY AUTOINCREMENT,
  `pid` INTEGER DEFAULT 0,
  `type` INTEGER DEFAULT 0,
  `name` TEXT DEFAULT '',
  `filename` TEXT DEFAULT '',
  `size` INTEGER DEFAULT 0,
  `add_time` TEXT DEFAULT ''
);
CREATE TABLE IF NOT EXISTS `binding` (
  `id` INTEGER PRIMARY KEY AUTOINCREMENT,
  `pid` INTEGER DEFAULT 0,
  `port` INTEGER DEFAULT 80,
  `domain` TEXT DEFAULT '',
  `path` TEXT DEFAULT '',
  `add_time` TEXT DEFAULT ''
);
CREATE TABLE IF NOT EXISTS `crontab` (
  `id` INTEGER PRIMARY KEY AUTOINCREMENT,
  `name` TEXT NOT NULL,
  `type` TEXT DEFAULT 'day',
  `where1` TEXT DEFAULT '',
  `where_hour` INTEGER DEFAULT 0,
  `where_minute` INTEGER DEFAULT 0,
  `echo` TEXT DEFAULT '',
  `status` INTEGER DEFAULT 1,
  `save` INTEGER DEFAULT 3,
  `backup_to` TEXT DEFAULT 'off',
  `sname` TEXT DEFAULT '',
  `sbody` TEXT DEFAULT '',
  `stype` TEXT DEFAULT 'toShell',
  `url_address` TEXT DEFAULT '',
  `attr` TEXT DEFAULT '',
  `add_time` TEXT DEFAULT '',
  `update_time` TEXT DEFAULT ''
);
CREATE UNIQUE INDEX IF NOT EXISTS crontab_name_idx ON crontab(name);
CREATE TABLE IF NOT EXISTS `firewall` (
  `id` INTEGER PRIMARY KEY AUTOINCREMENT,
  `port` TEXT NOT NULL,
  `protocol` TEXT DEFAULT 'tcp',
  `ps` TEXT DEFAULT '',
  `add_time` TEXT DEFAULT '',
  `update_time` TEXT DEFAULT ''
);
CREATE UNIQUE INDEX IF NOT EXISTS firewall_port_idx ON firewall(port);
CREATE TABLE IF NOT EXISTS `logs` (
  `id` INTEGER PRIMARY KEY AUTOINCREMENT,
  `type` TEXT DEFAULT '',
  `log` TEXT DEFAULT '',
  `uid` INTEGER DEFAULT 1,
  `add_time` TEXT DEFAULT ''
);
CREATE TABLE IF NOT EXISTS `sites` (
  `id` INTEGER PRIMARY KEY AUTOINCREMENT,
  `name` TEXT NOT NULL,
  `path` TEXT DEFAULT '',
  `status` TEXT DEFAULT '1',
  `index` TEXT DEFAULT 'index.html,index.htm',
  `type_id` INTEGER DEFAULT 0,
  `ps` TEXT DEFAULT '',
  `edate` TEXT DEFAULT '0000-00-00',
  `ssl_effective_date` TEXT DEFAULT '',
  `ssl_expiration_date` TEXT DEFAULT '',
  `add_time` TEXT DEFAULT '',
  `update_time` TEXT DEFAULT ''
);
CREATE UNIQUE INDEX IF NOT EXISTS sites_name_idx ON sites(name);
CREATE TABLE IF NOT EXISTS `site_types` (
  `id` INTEGER PRIMARY KEY AUTOINCREMENT,
  `name` TEXT NOT NULL
);
CREATE UNIQUE INDEX IF NOT EXISTS site_types_name_idx ON site_types(name);
CREATE TABLE IF NOT EXISTS `domain` (
  `id` INTEGER PRIMARY KEY AUTOINCREMENT,
  `pid` INTEGER DEFAULT 0,
  `name` TEXT DEFAULT '',
  `port` INTEGER DEFAULT 80,
  `main` INTEGER DEFAULT 0,
  `add_time` TEXT DEFAULT ''
);
CREATE TABLE IF NOT EXISTS `users` (
  `id` INTEGER PRIMARY KEY AUTOINCREMENT,
  `name` TEXT NOT NULL,
  `password` TEXT NOT NULL,
  `login_ip` TEXT DEFAULT '',
  `login_time` TEXT DEFAULT '',
  `phone` TEXT DEFAULT '',
  `email` TEXT DEFAULT '',
  `add_time` TEXT DEFAULT '',
  `update_time` TEXT DEFAULT ''
);
CREATE TABLE IF NOT EXISTS `tasks` (
  `id` INTEGER PRIMARY KEY AUTOINCREMENT,
  `name` TEXT DEFAULT '',
  `type` TEXT DEFAULT '',
  `start` INTEGER DEFAULT 0,
  `end` INTEGER DEFAULT 0,
  `cmd` TEXT DEFAULT '',
  `status` INTEGER DEFAULT 0,
  `add_time` TEXT DEFAULT ''
);
CREATE TABLE IF NOT EXISTS `temp_login` (
  `id` INTEGER PRIMARY KEY AUTOINCREMENT,
  `token` REAL,
  `salt` REAL,
  `state` INTEGER,
  `login_time` INTEGER,
  `login_addr` REAL,
  `logout_time` INTEGER,
  `expire` INTEGER,
  `add_time` TEXT
);
CREATE TABLE IF NOT EXISTS `panel` (
  `id` INTEGER PRIMARY KEY AUTOINCREMENT,
  `title` TEXT,
  `url` TEXT,
  `username` TEXT,
  `password` TEXT,
  `click` INTEGER,
  `add_time` TEXT
);
CREATE TABLE IF NOT EXISTS `app` (
  `id` INTEGER PRIMARY KEY AUTOINCREMENT,
  `name` TEXT,
  `app_id` TEXT,
  `app_secret` TEXT,
  `white_list` TEXT,
  `status` INTEGER,
  `add_time` TEXT,
  `update_time` TEXT
);
CREATE UNIQUE INDEX IF NOT EXISTS app_name_idx ON app(name);
CREATE UNIQUE INDEX IF NOT EXISTS app_id_idx ON app(app_id);
CREATE TABLE IF NOT EXISTS `option` (
  `id` INTEGER PRIMARY KEY AUTOINCREMENT,
  `name` TEXT NOT NULL,
  `type` TEXT DEFAULT 'common',
  `value` TEXT DEFAULT ''
);
CREATE UNIQUE INDEX IF NOT EXISTS option_name_idx ON option(name);
"#;

const SYSTEM_SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS `network` (
  `id` INTEGER PRIMARY KEY AUTOINCREMENT,
  `up` TEXT,
  `down` TEXT,
  `total_up` INTEGER,
  `total_down` INTEGER,
  `down_packets` INTEGER,
  `up_packets` INTEGER,
  `addtime` INTEGER
);
CREATE INDEX IF NOT EXISTS network_addtime_idx ON network(`addtime`);
CREATE TABLE IF NOT EXISTS `cpuio` (
  `id` INTEGER PRIMARY KEY AUTOINCREMENT,
  `pro` TEXT,
  `mem` TEXT,
  `addtime` INTEGER
);
CREATE INDEX IF NOT EXISTS cpuio_addtime_idx ON cpuio(`addtime`);
CREATE TABLE IF NOT EXISTS `diskio` (
  `id` INTEGER PRIMARY KEY AUTOINCREMENT,
  `read_count` INTEGER,
  `write_count` INTEGER,
  `read_bytes` INTEGER,
  `write_bytes` INTEGER,
  `read_time` INTEGER,
  `write_time` INTEGER,
  `addtime` INTEGER
);
CREATE INDEX IF NOT EXISTS diskio_addtime_idx ON diskio(`addtime`);
CREATE TABLE IF NOT EXISTS `load_average` (
  `id` INTEGER PRIMARY KEY AUTOINCREMENT,
  `pro` REAL,
  `one` REAL,
  `five` REAL,
  `fifteen` REAL,
  `addtime` INTEGER
);
CREATE INDEX IF NOT EXISTS load_average_addtime_idx ON load_average(`addtime`);
"#;

impl Store {
    pub fn open(panel_db: &Path, system_db: &Path) -> AppResult<Self> {
        if let Some(parent) = panel_db.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let conn = Connection::open(panel_db).map_err(db_err)?;
        conn.execute_batch("PRAGMA journal_mode=WAL; PRAGMA synchronous=NORMAL; PRAGMA busy_timeout=5000;")
            .map_err(db_err)?;
        conn.execute_batch(PANEL_SCHEMA).map_err(db_err)?;

        let sys_conn = Connection::open(system_db).map_err(db_err)?;
        sys_conn
            .execute_batch("PRAGMA journal_mode=WAL; PRAGMA synchronous=NORMAL; PRAGMA busy_timeout=5000;")
            .map_err(db_err)?;
        sys_conn.execute_batch(SYSTEM_SCHEMA).map_err(db_err)?;

        let store = Self {
            conn: Mutex::new(conn),
            sys_conn: Mutex::new(sys_conn),
        };
        store.seed_defaults()?;
        Ok(store)
    }

    fn seed_defaults(&self) -> AppResult<()> {
        let now = now_str();
        let defaults = [
            ("title", "common", "edgepanel"),
            ("login_expire", "common", "604800"),
            ("force_safe_path", "common", r#"{"open":false}"#),
            ("single_login", "common", r#"{"open":false}"#),
            ("admin_close", "common", "no"),
            ("recycle_bin", "common", "open"),
            ("monitor_status", "monitor", "close"),
            ("monitor_day", "monitor", "7"),
        ];
        let conn = self.conn.lock().unwrap();
        for (name, typ, value) in defaults {
            conn.execute(
                "INSERT OR IGNORE INTO `option` (`name`, `type`, `value`) VALUES (?1, ?2, ?3)",
                params![name, typ, value],
            )
            .map_err(db_err)?;
        }
        let fw_count: i64 = conn
            .query_row("SELECT COUNT(*) FROM firewall", [], |r| r.get(0))
            .map_err(db_err)?;
        if fw_count == 0 {
            conn.execute(
                "INSERT OR IGNORE INTO firewall (port, protocol, ps, add_time, update_time) VALUES ('80','tcp','网站默认端口',?1,?1), ('443','tcp/udp','HTTPS',?1,?1)",
                params![now],
            )
            .map_err(db_err)?;
        }
        Ok(())
    }

    /// Ensure at least one admin user exists; returns Some((username, password, entry)) if freshly created.
    pub fn ensure_admin_user(&self) -> AppResult<Option<(String, String, String)>> {
        let count: i64 = self
            .conn
            .lock()
            .unwrap()
            .query_row("SELECT COUNT(*) FROM users", [], |r| r.get(0))
            .map_err(db_err)?;
        if count > 0 {
            return Ok(None);
        }
        let user = "admin".to_string();
        let pass = edgepanel_core::security::random_token(8);
        let hash = edgepanel_core::auth::hash_password(&pass)?;
        let entry = edgepanel_core::security::random_token(6);
        let now = now_str();
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO users (name, password, login_ip, login_time, phone, email, add_time, update_time) VALUES (?1,?2,'','','','',?3,?3)",
            params![user, hash, now],
        )
        .map_err(db_err)?;
        conn.execute(
            "INSERT OR REPLACE INTO `option` (name, type, value) VALUES ('admin_path','common',?1)",
            params![entry],
        )
        .map_err(db_err)?;
        conn.execute(
            "INSERT OR REPLACE INTO `option` (name, type, value) VALUES ('force_safe_path','common',?1)",
            params![r#"{"open":true}"#],
        )
        .map_err(db_err)?;
        Ok(Some((user, pass, entry)))
    }

    pub fn get_option(&self, name: &str) -> AppResult<Option<String>> {
        self.conn
            .lock()
            .unwrap()
            .query_row(
                "SELECT value FROM `option` WHERE name = ?1",
                params![name],
                |r| r.get::<_, String>(0),
            )
            .optional()
            .map_err(db_err)
    }

    pub fn get_option_or(&self, name: &str, default: &str) -> String {
        self.get_option(name)
            .ok()
            .flatten()
            .filter(|v| !v.is_empty())
            .unwrap_or_else(|| default.to_string())
    }

    pub fn get_option_json(&self, name: &str) -> serde_json::Value {
        self.get_option(name)
            .ok()
            .flatten()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or(serde_json::Value::Null)
    }

    pub fn set_option(&self, name: &str, value: &str, typ: &str) -> AppResult<()> {
        self.conn
            .lock()
            .unwrap()
            .execute(
                "INSERT INTO `option` (name, type, value) VALUES (?1, ?2, ?3) ON CONFLICT(name) DO UPDATE SET value=excluded.value, type=excluded.type",
                params![name, typ, value],
            )
            .map_err(db_err)?;
        Ok(())
    }

    pub fn safe_prefix(&self) -> String {
        let cfg = self.get_option_json("force_safe_path");
        let enabled = cfg.get("open").and_then(|v| v.as_bool()).unwrap_or(false);
        let admin_path = self.get_option_or("admin_path", "");
        edgepanel_core::normalize_safe_prefix(enabled, &admin_path)
    }

    pub fn login_expire_secs(&self) -> i64 {
        self.get_option_or("login_expire", "604800")
            .parse::<i64>()
            .unwrap_or(604800)
            .max(300)
    }

    pub fn single_login_enabled(&self) -> bool {
        self.get_option_json("single_login")
            .get("open")
            .and_then(|v| v.as_bool())
            .unwrap_or(false)
    }

    // ---- Users ----
    pub fn find_user_by_name(&self, name: &str) -> AppResult<Option<User>> {
        self.conn
            .lock()
            .unwrap()
            .query_row(
                "SELECT id, name, password, COALESCE(login_ip,''), COALESCE(login_time,''), COALESCE(phone,''), COALESCE(email,'') FROM users WHERE name = ?1 LIMIT 1",
                params![name],
                |r| {
                    Ok(User {
                        id: r.get(0)?,
                        name: r.get(1)?,
                        password: r.get(2)?,
                        login_ip: r.get(3)?,
                        login_time: r.get(4)?,
                        phone: r.get(5)?,
                        email: r.get(6)?,
                    })
                },
            )
            .optional()
            .map_err(db_err)
    }

    pub fn find_user_by_id(&self, id: i64) -> AppResult<Option<User>> {
        self.conn
            .lock()
            .unwrap()
            .query_row(
                "SELECT id, name, password, COALESCE(login_ip,''), COALESCE(login_time,''), COALESCE(phone,''), COALESCE(email,'') FROM users WHERE id = ?1 LIMIT 1",
                params![id],
                |r| {
                    Ok(User {
                        id: r.get(0)?,
                        name: r.get(1)?,
                        password: r.get(2)?,
                        login_ip: r.get(3)?,
                        login_time: r.get(4)?,
                        phone: r.get(5)?,
                        email: r.get(6)?,
                    })
                },
            )
            .optional()
            .map_err(db_err)
    }

    pub fn record_login(&self, user_id: i64, ip: &str) -> AppResult<()> {
        let now = now_str();
        self.conn
            .lock()
            .unwrap()
            .execute(
                "UPDATE users SET login_ip=?1, login_time=?2, update_time=?2 WHERE id=?3",
                params![ip, now, user_id],
            )
            .map_err(db_err)?;
        Ok(())
    }

    pub fn update_username(&self, user_id: i64, new_name: &str) -> AppResult<()> {
        let now = now_str();
        self.conn
            .lock()
            .unwrap()
            .execute(
                "UPDATE users SET name=?1, update_time=?2 WHERE id=?3",
                params![new_name, now, user_id],
            )
            .map_err(db_err)?;
        Ok(())
    }

    pub fn update_password(&self, user_id: i64, password_hash: &str) -> AppResult<()> {
        let now = now_str();
        self.conn
            .lock()
            .unwrap()
            .execute(
                "UPDATE users SET password=?1, update_time=?2 WHERE id=?3",
                params![password_hash, now, user_id],
            )
            .map_err(db_err)?;
        Ok(())
    }

    // ---- Logs ----
    pub fn write_log(&self, log_type: &str, message: &str, uid: i64) -> AppResult<()> {
        let now = now_str();
        self.conn
            .lock()
            .unwrap()
            .execute(
                "INSERT INTO logs (type, log, uid, add_time) VALUES (?1, ?2, ?3, ?4)",
                params![log_type, message, uid, now],
            )
            .map_err(db_err)?;
        Ok(())
    }

    pub fn list_logs(&self, search: &str, page: i64, limit: i64) -> AppResult<(Vec<LogEntry>, i64)> {
        self.list_logs_filtered("", search, page, limit)
    }

    pub fn list_logs_filtered(
        &self,
        log_type: &str,
        search: &str,
        page: i64,
        limit: i64,
    ) -> AppResult<(Vec<LogEntry>, i64)> {
        let conn = self.conn.lock().unwrap();
        let page = page.max(1);
        let limit = limit.clamp(1, 200);
        let offset = (page - 1) * limit;
        let ltype = log_type.trim();
        let s = search.trim();
        let like = format!("%{s}%");
        let total: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM logs WHERE (?1 = '' OR type = ?1) AND (?2 = '' OR type LIKE ?3 OR log LIKE ?3)",
                params![ltype, s, like],
                |r| r.get(0),
            )
            .map_err(db_err)?;
        let mut stmt = conn
            .prepare(
                "SELECT id, COALESCE(type,''), COALESCE(log,''), COALESCE(uid,1), COALESCE(add_time,'') FROM logs WHERE (?1 = '' OR type = ?1) AND (?2 = '' OR type LIKE ?3 OR log LIKE ?3) ORDER BY id DESC LIMIT ?4 OFFSET ?5",
            )
            .map_err(db_err)?;
        let rows = stmt
            .query_map(params![ltype, s, like, limit, offset], |r| {
                Ok(LogEntry {
                    id: r.get(0)?,
                    log_type: r.get(1)?,
                    log: r.get(2)?,
                    uid: r.get(3)?,
                    add_time: r.get(4)?,
                })
            })
            .map_err(db_err)?;
        let mut items = Vec::new();
        for row in rows {
            items.push(row.map_err(db_err)?);
        }
        Ok((items, total))
    }

    pub fn list_log_types(&self) -> AppResult<Vec<String>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn
            .prepare("SELECT DISTINCT type FROM logs WHERE type IS NOT NULL AND type != '' ORDER BY type ASC")
            .map_err(db_err)?;
        let rows = stmt.query_map([], |r| r.get(0)).map_err(db_err)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(db_err)
    }

    pub fn clear_logs(&self) -> AppResult<()> {
        self.conn
            .lock()
            .unwrap()
            .execute("DELETE FROM logs", [])
            .map_err(db_err)?;
        Ok(())
    }

    // ---- Counts for dashboard ----
    pub fn overview_counts(&self) -> AppResult<(i64, i64, i64, i64)> {
        let conn = self.conn.lock().unwrap();
        let sites: i64 = conn
            .query_row("SELECT COUNT(*) FROM sites", [], |r| r.get(0))
            .map_err(db_err)?;
        let crons: i64 = conn
            .query_row("SELECT COUNT(*) FROM crontab", [], |r| r.get(0))
            .map_err(db_err)?;
        let firewall: i64 = conn
            .query_row("SELECT COUNT(*) FROM firewall", [], |r| r.get(0))
            .map_err(db_err)?;
        let backups: i64 = conn
            .query_row("SELECT COUNT(*) FROM backup", [], |r| r.get(0))
            .map_err(db_err)?;
        Ok((sites, crons, firewall, backups))
    }

    // ---- Sites & types & domains ----
    pub fn list_sites(&self, search: &str, type_id: i64) -> AppResult<Vec<Site>> {
        let conn = self.conn.lock().unwrap();
        let like = format!("%{}%", search.trim());
        let mut stmt = conn
            .prepare(
                "SELECT id, COALESCE(name,''), COALESCE(path,''), COALESCE(status,'1'), COALESCE(\"index\",''), COALESCE(type_id,0), COALESCE(ps,''), COALESCE(edate,''), COALESCE(ssl_effective_date,''), COALESCE(ssl_expiration_date,''), COALESCE(add_time,''), COALESCE(update_time,'') FROM sites WHERE (?1 = '' OR name LIKE ?2 OR ps LIKE ?2) AND (?3 < 0 OR type_id = ?3) ORDER BY id DESC",
            )
            .map_err(db_err)?;
        let rows = stmt
            .query_map(params![search.trim(), like, type_id], |r| {
                Ok(Site {
                    id: r.get(0)?,
                    name: r.get(1)?,
                    path: r.get(2)?,
                    status: r.get(3)?,
                    index: r.get(4)?,
                    type_id: r.get(5)?,
                    ps: r.get(6)?,
                    edate: r.get(7)?,
                    ssl_effective_date: r.get(8)?,
                    ssl_expiration_date: r.get(9)?,
                    add_time: r.get(10)?,
                    update_time: r.get(11)?,
                })
            })
            .map_err(db_err)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(db_err)
    }

    pub fn add_site(&self, name: &str, path: &str, type_id: i64, ps: &str, port: i64) -> AppResult<i64> {
        let now = now_str();
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO sites (name, path, status, \"index\", type_id, ps, edate, ssl_effective_date, ssl_expiration_date, add_time, update_time) VALUES (?1,?2,'1','index.html,index.htm',?3,?4,'0000-00-00','','',?5,?5)",
            params![name, path, type_id, ps, now],
        )
        .map_err(db_err)?;
        let id = conn.last_insert_rowid();
        conn.execute(
            "INSERT INTO domain (pid, name, port, main, add_time) VALUES (?1, ?2, ?3, 1, ?4)",
            params![id, name, port, now],
        )
        .map_err(db_err)?;
        Ok(id)
    }

    pub fn set_site_status(&self, id: i64, status: &str) -> AppResult<()> {
        let now = now_str();
        self.conn
            .lock()
            .unwrap()
            .execute(
                "UPDATE sites SET status=?1, update_time=?2 WHERE id=?3",
                params![status, now, id],
            )
            .map_err(db_err)?;
        Ok(())
    }

    pub fn delete_site(&self, id: i64) -> AppResult<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute("DELETE FROM domain WHERE pid=?1", params![id])
            .map_err(db_err)?;
        conn.execute("DELETE FROM binding WHERE pid=?1", params![id])
            .map_err(db_err)?;
        conn.execute("DELETE FROM sites WHERE id=?1", params![id])
            .map_err(db_err)?;
        Ok(())
    }

    pub fn get_site(&self, id: i64) -> AppResult<Option<Site>> {
        self.conn
            .lock()
            .unwrap()
            .query_row(
                "SELECT id, COALESCE(name,''), COALESCE(path,''), COALESCE(status,'1'), COALESCE(\"index\",''), COALESCE(type_id,0), COALESCE(ps,''), COALESCE(edate,''), COALESCE(ssl_effective_date,''), COALESCE(ssl_expiration_date,''), COALESCE(add_time,''), COALESCE(update_time,'') FROM sites WHERE id=?1",
                params![id],
                |r| {
                    Ok(Site {
                        id: r.get(0)?,
                        name: r.get(1)?,
                        path: r.get(2)?,
                        status: r.get(3)?,
                        index: r.get(4)?,
                        type_id: r.get(5)?,
                        ps: r.get(6)?,
                        edate: r.get(7)?,
                        ssl_effective_date: r.get(8)?,
                        ssl_expiration_date: r.get(9)?,
                        add_time: r.get(10)?,
                        update_time: r.get(11)?,
                    })
                },
            )
            .optional()
            .map_err(db_err)
    }

    pub fn update_site(
        &self,
        id: i64,
        path: &str,
        index: &str,
        type_id: i64,
        ps: &str,
        edate: &str,
    ) -> AppResult<()> {
        let now = now_str();
        self.conn
            .lock()
            .unwrap()
            .execute(
                "UPDATE sites SET path=?1, \"index\"=?2, type_id=?3, ps=?4, edate=?5, update_time=?6 WHERE id=?7",
                params![path, index, type_id, ps, edate, now, id],
            )
            .map_err(db_err)?;
        Ok(())
    }

    pub fn move_sites_type(&self, ids: &[i64], type_id: i64) -> AppResult<()> {
        let conn = self.conn.lock().unwrap();
        for id in ids {
            conn.execute("UPDATE sites SET type_id=?1 WHERE id=?2", params![type_id, id])
                .map_err(db_err)?;
        }
        Ok(())
    }

    pub fn rename_site_type(&self, id: i64, name: &str) -> AppResult<()> {
        self.conn
            .lock()
            .unwrap()
            .execute("UPDATE site_types SET name=?1 WHERE id=?2", params![name, id])
            .map_err(db_err)?;
        Ok(())
    }

    pub fn list_site_types(&self) -> AppResult<Vec<SiteType>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn
            .prepare("SELECT id, name FROM site_types ORDER BY id ASC")
            .map_err(db_err)?;
        let rows = stmt
            .query_map([], |r| {
                Ok(SiteType {
                    id: r.get(0)?,
                    name: r.get(1)?,
                })
            })
            .map_err(db_err)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(db_err)
    }

    pub fn add_site_type(&self, name: &str) -> AppResult<i64> {
        let conn = self.conn.lock().unwrap();
        conn.execute("INSERT INTO site_types (name) VALUES (?1)", params![name])
            .map_err(db_err)?;
        Ok(conn.last_insert_rowid())
    }

    pub fn delete_site_type(&self, id: i64) -> AppResult<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute("UPDATE sites SET type_id=0 WHERE type_id=?1", params![id])
            .map_err(db_err)?;
        conn.execute("DELETE FROM site_types WHERE id=?1", params![id])
            .map_err(db_err)?;
        Ok(())
    }

    pub fn list_domains(&self, pid: i64) -> AppResult<Vec<Domain>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn
            .prepare("SELECT id, pid, name, port, COALESCE(main,0), COALESCE(add_time,'') FROM domain WHERE pid=?1 ORDER BY main DESC, id ASC")
            .map_err(db_err)?;
        let rows = stmt
            .query_map(params![pid], |r| {
                Ok(Domain {
                    id: r.get(0)?,
                    pid: r.get(1)?,
                    name: r.get(2)?,
                    port: r.get(3)?,
                    main: r.get(4)?,
                    add_time: r.get(5)?,
                })
            })
            .map_err(db_err)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(db_err)
    }

    pub fn add_domain(&self, pid: i64, name: &str, port: i64) -> AppResult<i64> {
        let now = now_str();
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO domain (pid, name, port, main, add_time) VALUES (?1,?2,?3,0,?4)",
            params![pid, name, port, now],
        )
        .map_err(db_err)?;
        Ok(conn.last_insert_rowid())
    }

    pub fn delete_domain(&self, id: i64) -> AppResult<()> {
        self.conn
            .lock()
            .unwrap()
            .execute("DELETE FROM domain WHERE id=?1", params![id])
            .map_err(db_err)?;
        Ok(())
    }

    // ---- Firewall ----
    pub fn list_firewall(&self) -> AppResult<Vec<FirewallRule>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn
            .prepare("SELECT id, port, COALESCE(protocol,'tcp'), COALESCE(ps,''), COALESCE(add_time,''), COALESCE(update_time,'') FROM firewall ORDER BY id DESC")
            .map_err(db_err)?;
        let rows = stmt
            .query_map([], |r| {
                Ok(FirewallRule {
                    id: r.get(0)?,
                    port: r.get(1)?,
                    protocol: r.get(2)?,
                    ps: r.get(3)?,
                    add_time: r.get(4)?,
                    update_time: r.get(5)?,
                })
            })
            .map_err(db_err)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(db_err)
    }

    pub fn add_firewall(&self, port: &str, protocol: &str, ps: &str) -> AppResult<i64> {
        let now = now_str();
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO firewall (port, protocol, ps, add_time, update_time) VALUES (?1,?2,?3,?4,?4)",
            params![port, protocol, ps, now],
        )
        .map_err(db_err)?;
        Ok(conn.last_insert_rowid())
    }

    pub fn delete_firewall(&self, id: i64) -> AppResult<Option<FirewallRule>> {
        let conn = self.conn.lock().unwrap();
        let existing = conn
            .query_row(
                "SELECT id, port, COALESCE(protocol,'tcp'), COALESCE(ps,''), COALESCE(add_time,''), COALESCE(update_time,'') FROM firewall WHERE id=?1",
                params![id],
                |r| {
                    Ok(FirewallRule {
                        id: r.get(0)?,
                        port: r.get(1)?,
                        protocol: r.get(2)?,
                        ps: r.get(3)?,
                        add_time: r.get(4)?,
                        update_time: r.get(5)?,
                    })
                },
            )
            .optional()
            .map_err(db_err)?;
        if existing.is_some() {
            conn.execute("DELETE FROM firewall WHERE id=?1", params![id])
                .map_err(db_err)?;
        }
        Ok(existing)
    }

    // ---- Crontab ----
    pub fn list_crontab(&self) -> AppResult<Vec<CrontabJob>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn
            .prepare("SELECT id, name, COALESCE(type,'day'), COALESCE(where1,''), COALESCE(where_hour,0), COALESCE(where_minute,0), COALESCE(echo,''), COALESCE(status,1), COALESCE(save,3), COALESCE(backup_to,'off'), COALESCE(sname,''), COALESCE(sbody,''), COALESCE(stype,'toShell'), COALESCE(url_address,''), COALESCE(attr,''), COALESCE(add_time,''), COALESCE(update_time,'') FROM crontab ORDER BY id DESC")
            .map_err(db_err)?;
        let rows = stmt
            .query_map([], |r| {
                Ok(CrontabJob {
                    id: r.get(0)?,
                    name: r.get(1)?,
                    cron_type: r.get(2)?,
                    where1: r.get(3)?,
                    where_hour: r.get(4)?,
                    where_minute: r.get(5)?,
                    echo: r.get(6)?,
                    status: r.get(7)?,
                    save: r.get(8)?,
                    backup_to: r.get(9)?,
                    sname: r.get(10)?,
                    sbody: r.get(11)?,
                    stype: r.get(12)?,
                    url_address: r.get(13)?,
                    attr: r.get(14)?,
                    add_time: r.get(15)?,
                    update_time: r.get(16)?,
                })
            })
            .map_err(db_err)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(db_err)
    }

    pub fn add_crontab(
        &self,
        name: &str,
        cron_type: &str,
        where1: &str,
        hour: i64,
        minute: i64,
        stype: &str,
        sbody: &str,
        url_address: &str,
    ) -> AppResult<i64> {
        let now = now_str();
        let echo = edgepanel_core::security::random_token(6);
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO crontab (name, type, where1, where_hour, where_minute, echo, status, stype, sbody, url_address, add_time, update_time) VALUES (?1,?2,?3,?4,?5,?6,1,?7,?8,?9,?10,?10)",
            params![name, cron_type, where1, hour, minute, echo, stype, sbody, url_address, now],
        )
        .map_err(db_err)?;
        Ok(conn.last_insert_rowid())
    }

    pub fn get_crontab(&self, id: i64) -> AppResult<Option<CrontabJob>> {
        self.conn
            .lock()
            .unwrap()
            .query_row(
                "SELECT id, name, COALESCE(type,'day'), COALESCE(where1,''), COALESCE(where_hour,0), COALESCE(where_minute,0), COALESCE(echo,''), COALESCE(status,1), COALESCE(save,3), COALESCE(backup_to,'off'), COALESCE(sname,''), COALESCE(sbody,''), COALESCE(stype,'toShell'), COALESCE(url_address,''), COALESCE(attr,''), COALESCE(add_time,''), COALESCE(update_time,'') FROM crontab WHERE id=?1",
                params![id],
                |r| {
                    Ok(CrontabJob {
                        id: r.get(0)?,
                        name: r.get(1)?,
                        cron_type: r.get(2)?,
                        where1: r.get(3)?,
                        where_hour: r.get(4)?,
                        where_minute: r.get(5)?,
                        echo: r.get(6)?,
                        status: r.get(7)?,
                        save: r.get(8)?,
                        backup_to: r.get(9)?,
                        sname: r.get(10)?,
                        sbody: r.get(11)?,
                        stype: r.get(12)?,
                        url_address: r.get(13)?,
                        attr: r.get(14)?,
                        add_time: r.get(15)?,
                        update_time: r.get(16)?,
                    })
                },
            )
            .optional()
            .map_err(db_err)
    }

    pub fn set_crontab_status(&self, id: i64, status: i64) -> AppResult<()> {
        let now = now_str();
        self.conn
            .lock()
            .unwrap()
            .execute(
                "UPDATE crontab SET status=?1, update_time=?2 WHERE id=?3",
                params![status, now, id],
            )
            .map_err(db_err)?;
        Ok(())
    }

    pub fn update_crontab(
        &self,
        id: i64,
        name: &str,
        cron_type: &str,
        where1: &str,
        hour: i64,
        minute: i64,
        stype: &str,
        sbody: &str,
        url_address: &str,
    ) -> AppResult<()> {
        let now = now_str();
        self.conn
            .lock()
            .unwrap()
            .execute(
                "UPDATE crontab SET name=?1, type=?2, where1=?3, where_hour=?4, where_minute=?5, stype=?6, sbody=?7, url_address=?8, update_time=?9 WHERE id=?10",
                params![name, cron_type, where1, hour, minute, stype, sbody, url_address, now, id],
            )
            .map_err(db_err)?;
        Ok(())
    }

    pub fn delete_crontab(&self, id: i64) -> AppResult<()> {
        self.conn
            .lock()
            .unwrap()
            .execute("DELETE FROM crontab WHERE id=?1", params![id])
            .map_err(db_err)?;
        Ok(())
    }

    pub fn delete_crontabs(&self, ids: &[i64]) -> AppResult<()> {
        let conn = self.conn.lock().unwrap();
        for id in ids {
            conn.execute("DELETE FROM crontab WHERE id=?1", params![id])
                .map_err(db_err)?;
        }
        Ok(())
    }

    pub fn update_crontab_save(&self, id: i64, save: i64) -> AppResult<()> {
        self.conn
            .lock()
            .unwrap()
            .execute("UPDATE crontab SET save=?1 WHERE id=?2", params![save.clamp(1, 365), id])
            .map_err(db_err)?;
        Ok(())
    }

    // ---- Tasks ----
    pub fn add_task(&self, name: &str, task_type: &str, cmd: &str) -> AppResult<i64> {
        let now = now_str();
        let ts = now_unix();
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO tasks (name, type, start, end, cmd, status, add_time) VALUES (?1,?2,?3,0,?4,0,?5)",
            params![name, task_type, ts, cmd, now],
        )
        .map_err(db_err)?;
        Ok(conn.last_insert_rowid())
    }

    pub fn update_task_status(&self, id: i64, status: i64) -> AppResult<()> {
        let end = if status == 1 || status == -1 { now_unix() } else { 0 };
        self.conn
            .lock()
            .unwrap()
            .execute(
                "UPDATE tasks SET status=?1, end=?2 WHERE id=?3",
                params![status, end, id],
            )
            .map_err(db_err)?;
        Ok(())
    }

    pub fn list_tasks(&self) -> AppResult<Vec<TaskRecord>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn
            .prepare("SELECT id, COALESCE(name,''), COALESCE(type,''), COALESCE(start,0), COALESCE(end,0), COALESCE(cmd,''), COALESCE(status,0), COALESCE(add_time,'') FROM tasks ORDER BY id DESC LIMIT 100")
            .map_err(db_err)?;
        let rows = stmt
            .query_map([], |r| {
                Ok(TaskRecord {
                    id: r.get(0)?,
                    name: r.get(1)?,
                    task_type: r.get(2)?,
                    start: r.get(3)?,
                    end: r.get(4)?,
                    cmd: r.get(5)?,
                    status: r.get(6)?,
                    add_time: r.get(7)?,
                })
            })
            .map_err(db_err)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(db_err)
    }

    // ---- Backups ----
    pub fn list_backups(&self) -> AppResult<Vec<BackupRecord>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn
            .prepare("SELECT id, COALESCE(pid,0), COALESCE(type,0), COALESCE(name,''), COALESCE(filename,''), COALESCE(size,0), COALESCE(add_time,'') FROM backup ORDER BY id DESC")
            .map_err(db_err)?;
        let rows = stmt
            .query_map([], |r| {
                Ok(BackupRecord {
                    id: r.get(0)?,
                    pid: r.get(1)?,
                    backup_type: r.get(2)?,
                    name: r.get(3)?,
                    filename: r.get(4)?,
                    size: r.get(5)?,
                    add_time: r.get(6)?,
                })
            })
            .map_err(db_err)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(db_err)
    }

    pub fn get_backup(&self, id: i64) -> AppResult<Option<BackupRecord>> {
        self.conn
            .lock()
            .unwrap()
            .query_row(
                "SELECT id, COALESCE(pid,0), COALESCE(type,0), COALESCE(name,''), COALESCE(filename,''), COALESCE(size,0), COALESCE(add_time,'') FROM backup WHERE id=?1",
                params![id],
                |r| {
                    Ok(BackupRecord {
                        id: r.get(0)?,
                        pid: r.get(1)?,
                        backup_type: r.get(2)?,
                        name: r.get(3)?,
                        filename: r.get(4)?,
                        size: r.get(5)?,
                        add_time: r.get(6)?,
                    })
                },
            )
            .optional()
            .map_err(db_err)
    }

    pub fn add_backup(&self, name: &str, filename: &str, size: i64) -> AppResult<i64> {
        let now = now_str();
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO backup (pid, type, name, filename, size, add_time) VALUES (0,0,?1,?2,?3,?4)",
            params![name, filename, size, now],
        )
        .map_err(db_err)?;
        Ok(conn.last_insert_rowid())
    }

    pub fn delete_backup(&self, id: i64) -> AppResult<Option<String>> {
        let conn = self.conn.lock().unwrap();
        let fname: Option<String> = conn
            .query_row("SELECT filename FROM backup WHERE id=?1", params![id], |r| r.get(0))
            .optional()
            .map_err(db_err)?;
        if fname.is_some() {
            conn.execute("DELETE FROM backup WHERE id=?1", params![id])
                .map_err(db_err)?;
        }
        Ok(fname)
    }

    // ---- Sidebar custom panels / pages ----
    pub fn list_panels(&self) -> AppResult<Vec<PanelLink>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn
            .prepare("SELECT id, COALESCE(title,''), COALESCE(url,''), COALESCE(username,''), COALESCE(password,''), COALESCE(click,0), COALESCE(add_time,'') FROM panel ORDER BY id ASC")
            .map_err(db_err)?;
        let rows = stmt
            .query_map([], |r| {
                Ok(PanelLink {
                    id: r.get(0)?,
                    title: r.get(1)?,
                    url: r.get(2)?,
                    username: r.get(3)?,
                    password: r.get(4)?,
                    click: r.get(5)?,
                    add_time: r.get(6)?,
                })
            })
            .map_err(db_err)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(db_err)
    }

    pub fn add_panel(&self, title: &str, url: &str, username: &str, password: &str) -> AppResult<i64> {
        let now = now_str();
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO panel (title, url, username, password, click, add_time) VALUES (?1,?2,?3,?4,0,?5)",
            params![title, url, username, password, now],
        )
        .map_err(db_err)?;
        Ok(conn.last_insert_rowid())
    }

    pub fn update_panel(&self, id: i64, title: &str, url: &str, username: &str, password: &str) -> AppResult<()> {
        self.conn
            .lock()
            .unwrap()
            .execute(
                "UPDATE panel SET title=?1, url=?2, username=?3, password=?4 WHERE id=?5",
                params![title, url, username, password, id],
            )
            .map_err(db_err)?;
        Ok(())
    }

    pub fn delete_panel(&self, id: i64) -> AppResult<()> {
        self.conn
            .lock()
            .unwrap()
            .execute("DELETE FROM panel WHERE id=?1", params![id])
            .map_err(db_err)?;
        Ok(())
    }

    pub fn click_panel(&self, id: i64) -> AppResult<()> {
        self.conn
            .lock()
            .unwrap()
            .execute("UPDATE panel SET click=COALESCE(click,0)+1 WHERE id=?1", params![id])
            .map_err(db_err)?;
        Ok(())
    }

    // ---- Monitor history ----
    pub fn list_monitor_history(&self, since_ts: i64, limit: i64) -> AppResult<Vec<MetricPoint>> {
        self.list_monitor_history_range(since_ts, i64::MAX, limit)
    }

    pub fn list_monitor_history_range(
        &self,
        since_ts: i64,
        until_ts: i64,
        limit: i64,
    ) -> AppResult<Vec<MetricPoint>> {
        let conn = self.sys_conn.lock().unwrap();
        let mut stmt = conn
            .prepare(
                "SELECT c.addtime, COALESCE(CAST(c.pro AS REAL),0), COALESCE(CAST(c.mem AS REAL),0),
                        COALESCE(l.one,0), COALESCE(l.five,0), COALESCE(l.fifteen,0),
                        COALESCE(CAST(n.up AS REAL),0), COALESCE(CAST(n.down AS REAL),0),
                        COALESCE(d.read_bytes,0), COALESCE(d.write_bytes,0),
                        COALESCE(d.read_count,0), COALESCE(d.write_count,0), COALESCE(d.read_time,0)
                 FROM cpuio c
                 LEFT JOIN load_average l ON l.addtime = c.addtime
                 LEFT JOIN network n ON n.addtime = c.addtime
                 LEFT JOIN diskio d ON d.addtime = c.addtime
                 WHERE c.addtime >= ?1 AND c.addtime <= ?2
                 ORDER BY c.addtime DESC LIMIT ?3",
            )
            .map_err(db_err)?;
        let rows = stmt
            .query_map(params![since_ts, until_ts, limit.clamp(10, 1440)], |r| {
                Ok(MetricPoint {
                    addtime: r.get(0)?,
                    cpu: r.get(1)?,
                    mem: r.get(2)?,
                    load_one: r.get(3)?,
                    load_five: r.get(4)?,
                    load_fifteen: r.get(5)?,
                    net_up: r.get(6)?,
                    net_down: r.get(7)?,
                    disk_read_bytes: r.get::<_, f64>(8)?,
                    disk_write_bytes: r.get::<_, f64>(9)?,
                    disk_read_count: r.get(10)?,
                    disk_write_count: r.get(11)?,
                    disk_time_ms: r.get(12)?,
                })
            })
            .map_err(db_err)?;
        let mut pts: Vec<MetricPoint> = rows.collect::<Result<Vec<_>, _>>().map_err(db_err)?;
        pts.reverse();
        Ok(pts)
    }

    pub fn record_metric(&self, p: &MetricPoint) -> AppResult<()> {
        let conn = self.sys_conn.lock().unwrap();
        conn.execute(
            "INSERT INTO cpuio (pro, mem, addtime) VALUES (?1, ?2, ?3)",
            params![format!("{:.1}", p.cpu), format!("{:.1}", p.mem), p.addtime],
        )
        .map_err(db_err)?;
        conn.execute(
            "INSERT INTO load_average (pro, one, five, fifteen, addtime) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![p.load_one, p.load_one, p.load_five, p.load_fifteen, p.addtime],
        )
        .map_err(db_err)?;
        conn.execute(
            "INSERT INTO network (up, down, total_up, total_down, down_packets, up_packets, addtime) VALUES (?1, ?2, 0, 0, 0, 0, ?3)",
            params![format!("{:.0}", p.net_up), format!("{:.0}", p.net_down), p.addtime],
        )
        .map_err(db_err)?;
        conn.execute(
            "INSERT INTO diskio (read_count, write_count, read_bytes, write_bytes, read_time, write_time, addtime) VALUES (?1, ?2, ?3, ?4, ?5, 0, ?6)",
            params![
                p.disk_read_count,
                p.disk_write_count,
                p.disk_read_bytes.round() as i64,
                p.disk_write_bytes.round() as i64,
                p.disk_time_ms,
                p.addtime
            ],
        )
        .map_err(db_err)?;
        Ok(())
    }

    pub fn prune_metrics(&self, before_ts: i64) -> AppResult<()> {
        let conn = self.sys_conn.lock().unwrap();
        conn.execute("DELETE FROM cpuio WHERE addtime < ?1", params![before_ts])
            .map_err(db_err)?;
        conn.execute("DELETE FROM load_average WHERE addtime < ?1", params![before_ts])
            .map_err(db_err)?;
        conn.execute("DELETE FROM network WHERE addtime < ?1", params![before_ts])
            .map_err(db_err)?;
        conn.execute("DELETE FROM diskio WHERE addtime < ?1", params![before_ts])
            .map_err(db_err)?;
        Ok(())
    }

    pub fn clear_metrics(&self) -> AppResult<()> {
        let conn = self.sys_conn.lock().unwrap();
        conn.execute_batch("DELETE FROM cpuio; DELETE FROM load_average; DELETE FROM network; DELETE FROM diskio;")
            .map_err(db_err)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn store_roundtrip_and_bcrypt_admin() {
        let dir = std::env::temp_dir().join(format!("ep_store_test_{}", edgepanel_core::security::random_token(4)));
        let store = Store::open(&dir.join("panel.db"), &dir.join("system.db")).unwrap();
        let created = store.ensure_admin_user().unwrap().unwrap();
        assert!(store.ensure_admin_user().unwrap().is_none());
        let user = store.find_user_by_name(&created.0).unwrap().unwrap();
        assert!(edgepanel_core::auth::verify_password(&created.1, &user.password));

        let sid = store.add_site("example.local", "/tmp/site", 0, "demo", 80).unwrap();
        assert_eq!(store.list_sites("", -1).unwrap().len(), 1);
        assert_eq!(store.list_domains(sid).unwrap().len(), 1);
        store.delete_site(sid).unwrap();
        assert_eq!(store.list_sites("", -1).unwrap().len(), 0);

        store.write_log("测试", "hello", user.id).unwrap();
        let (logs, total) = store.list_logs("hello", 1, 20).unwrap();
        assert_eq!(total, 1);
        assert_eq!(logs[0].log, "hello");

        let _ = std::fs::remove_dir_all(&dir);
    }
}
