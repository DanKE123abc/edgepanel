use std::net::SocketAddr;
use std::path::PathBuf;

/// Runtime configuration loaded from environment variables.
#[derive(Debug, Clone)]
pub struct Config {
    pub bind: SocketAddr,
    pub data_dir: PathBuf,
    pub log_dir: PathBuf,
    pub site_dir: PathBuf,
    pub backup_dir: PathBuf,
    pub recycle_dir: PathBuf,
    pub static_dir: PathBuf,
    pub panel_db: PathBuf,
    pub system_db: PathBuf,
}

impl Config {
    pub fn from_env() -> Self {
        let base_dir = std::env::var("EDGEPANEL_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|_| PathBuf::from("/opt/edgepanel"));

        let data_dir = std::env::var("EDGEPANEL_DATA_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|_| base_dir.join("data"));
        let log_dir = std::env::var("EDGEPANEL_LOG_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|_| base_dir.join("logs"));
        let site_dir = std::env::var("EDGEPANEL_SITE_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|_| PathBuf::from("/opt/edgepanel/wwwroot"));
        let backup_dir = std::env::var("EDGEPANEL_BACKUP_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|_| PathBuf::from("/opt/edgepanel/backup"));
        let recycle_dir = std::env::var("EDGEPANEL_RECYCLE_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|_| PathBuf::from("/opt/edgepanel/recycle_bin"));
        let static_dir = std::env::var("EDGEPANEL_STATIC_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|_| base_dir.join("ui"));

        let bind_str =
            std::env::var("EDGEPANEL_BIND").unwrap_or_else(|_| "127.0.0.1:18888".to_string());
        let bind = bind_str
            .parse()
            .unwrap_or_else(|_| SocketAddr::from(([127, 0, 0, 1], 18888)));

        let panel_db = data_dir.join("panel.db");
        let system_db = data_dir.join("system.db");

        Self {
            bind,
            data_dir,
            log_dir,
            site_dir,
            backup_dir,
            recycle_dir,
            static_dir,
            panel_db,
            system_db,
        }
    }
}
