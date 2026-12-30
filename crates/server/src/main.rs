mod auth;
mod cli;
mod routes;
mod state;
mod ws;

use std::net::SocketAddr;

use axum::extract::{DefaultBodyLimit, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::middleware;
use axum::response::{Html, IntoResponse, Response};
use axum::routing::{delete, get, post};
use axum::Router;
use edgepanel_core::Config;
use edgepanel_store::Store;
use tower_http::compression::CompressionLayer;
use tower_http::services::ServeDir;

use crate::state::AppState;

async fn serve_spa_index(State(state): State<AppState>) -> Response {
    let index_path = state.config.static_dir.join("index.html");
    let Ok(raw) = tokio::fs::read_to_string(&index_path).await else {
        return (StatusCode::NOT_FOUND, "UI index.html missing").into_response();
    };
    let prefix = state.store.safe_prefix();
    let html = raw
        .replace("href=\"assets/", &format!("href=\"{prefix}/assets/"))
        .replace("src=\"assets/", &format!("src=\"{prefix}/assets/"))
        .replace("window.__EP_PREFIX__ = ''", &format!("window.__EP_PREFIX__ = '{prefix}'"));
    let mut resp = Html(html).into_response();
    resp.headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    resp
}

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if cli::dispatch(&args)? {
        return Ok(());
    }

    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()?
        .block_on(run_server())
}

async fn run_server() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "edgepanel=info".into()),
        )
        .init();

    let config = Config::from_env();
    std::fs::create_dir_all(&config.data_dir)?;
    std::fs::create_dir_all(&config.log_dir)?;

    let store = Store::open(&config.panel_db, &config.system_db)?;
    if let Some((user, pass, entry)) = store.ensure_admin_user()? {
        let cred_file = config.data_dir.join("initial-login");
        let content = format!("{user}\n{pass}\n{entry}\n");
        std::fs::write(&cred_file, content)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&cred_file, std::fs::Permissions::from_mode(0o600));
        }
        tracing::info!("initialized admin account; credentials saved to {}", cred_file.display());
    }

    let bind = config.bind;
    let static_dir = config.static_dir.clone();
    let state = AppState::new(config, store);

    let api = Router::new()
        // Auth
        .route("/auth/status", get(auth::auth_status))
        .route("/auth/slider", get(auth::slider_challenge))
        .route("/auth/login", post(auth::login))
        .route("/auth/logout", post(auth::logout))
        // Dashboard / Monitor
        .route("/status", get(routes::status))
        .route("/dashboard", get(routes::dashboard))
        .route("/system/release_memory", post(routes::system_release_memory))
        .route("/monitor/ifaces", get(routes::monitor_ifaces))
        .route("/monitor/history", get(routes::monitor_history))
        .route("/monitor/settings", get(routes::monitor_settings_get).post(routes::monitor_settings_set))
        .route("/monitor/clear", post(routes::monitor_clear))
        // Files & Recycle
        .route("/files/list", get(routes::files_list))
        .route("/files/body", get(routes::files_body))
        .route("/files/save", post(routes::files_save))
        .route("/files/create", post(routes::files_create))
        .route("/files/mkdir", post(routes::files_mkdir))
        .route("/files/rename", post(routes::files_rename))
        .route("/files/copy", post(routes::files_copy))
        .route("/files/chmod", post(routes::files_chmod))
        .route("/files/batch", post(routes::files_batch))
        .route("/files/remote_download", post(routes::files_remote_download))
        .route("/files/raw", get(routes::files_raw))
        .route("/files/delete", post(routes::files_delete))
        .route("/files/zip", post(routes::files_zip))
        .route("/files/extract", post(routes::files_extract))
        .route(
            "/files/upload",
            post(routes::files_upload).layer(DefaultBodyLimit::max(512 * 1024 * 1024)),
        )
        .route("/files/download", get(routes::files_download))
        .route("/files/tail", get(routes::files_tail))
        .route("/files/recycle", get(routes::recycle_list))
        .route("/files/recycle/restore", post(routes::recycle_restore))
        .route("/files/recycle/empty", post(routes::recycle_empty))
        // Sites
        .route("/sites", get(routes::sites_list).post(routes::sites_add))
        .route("/sites/default", get(routes::sites_default_get).post(routes::sites_default_set))
        .route("/sites/move", post(routes::sites_move))
        .route("/sites/batch_delete", post(routes::sites_batch_delete))
        .route("/sites/{id}/status", post(routes::sites_status))
        .route("/sites/{id}", delete(routes::sites_delete).post(routes::sites_update))
        .route("/sites/{id}/config", get(routes::site_config_get).post(routes::site_config_save))
        .route("/sites/types", get(routes::site_types_list).post(routes::site_types_add))
        .route("/sites/types/{id}", delete(routes::site_types_delete).post(routes::site_types_rename))
        .route("/sites/{id}/domains", get(routes::domains_list).post(routes::domains_add))
        .route("/domains/{id}", delete(routes::domains_delete))
        // Firewall & SSH
        .route("/firewall", get(routes::firewall_list).post(routes::firewall_add))
        .route("/firewall/ping", post(routes::firewall_ping))
        .route("/firewall/status", post(routes::firewall_status_set))
        .route("/firewall/{id}", delete(routes::firewall_delete))
        .route("/ssh", post(routes::ssh_update))
        // Logs & Services
        .route("/logs", get(routes::logs_list))
        .route("/logs/clear", post(routes::logs_clear))
        .route("/journal", get(routes::journal_read))
        .route("/services", get(routes::services_list))
        .route("/services/control", post(routes::services_control))
        // Crontab
        .route("/crontab", get(routes::crontab_list).post(routes::crontab_add))
        .route("/crontab/batch_delete", post(routes::crontab_batch_delete))
        .route("/crontab/{id}/toggle", post(routes::crontab_toggle))
        .route("/crontab/{id}/run", post(routes::crontab_run))
        .route("/crontab/{id}/log", get(routes::crontab_log))
        .route("/crontab/{id}", delete(routes::crontab_delete).post(routes::crontab_update))
        // Software (APT) & Tasks
        .route("/software/installed", get(routes::software_installed))
        .route("/software/search", get(routes::software_search))
        .route("/software/apt/update", post(routes::apt_update))
        .route("/software/apt/install", post(routes::apt_install))
        .route("/software/apt/remove", post(routes::apt_remove))
        .route("/tasks", get(routes::tasks_list))
        // Settings / Backups / Power
        .route("/settings", get(routes::settings_get).post(routes::settings_update))
        .route("/settings/timezone", get(routes::settings_timezone_get).post(routes::settings_timezone_set))
        .route("/settings/password", post(routes::settings_password))
        .route("/settings/username", post(routes::settings_username))
        .route("/backups", get(routes::backups_list))
        .route("/backups/create", post(routes::backups_create))
        .route("/backups/{id}/download", get(routes::backups_download))
        .route("/backups/{id}/restore", post(routes::backups_restore))
        .route("/backups/{id}", delete(routes::backups_delete))
        .route("/panels", get(routes::panels_list).post(routes::panels_add))
        .route("/panels/{id}", delete(routes::panels_delete).post(routes::panels_update))
        .route("/panels/{id}/click", post(routes::panels_click))
        .route("/power/reboot", post(routes::power_reboot));

    let assets_dir = static_dir.join("assets");
    let assets_svc = ServeDir::new(&assets_dir)
        .precompressed_br()
        .precompressed_gzip();

    let router = Router::new()
        .nest("/api/v1", api)
        .route("/ws", get(ws::ws_handler))
        .nest_service("/assets", assets_svc)
        .fallback(get(serve_spa_index))
        .layer(CompressionLayer::new())
        .layer(middleware::from_fn(auth::security_headers_middleware))
        .with_state(state.clone());

    // Apply safe_path_middleware OUTSIDE Router so URI prefix stripping happens before routing.
    let layer = axum::middleware::from_fn_with_state(state, auth::safe_path_middleware);
    let app = tower::Layer::layer(&layer, router);

    tracing::info!("edgepanel listening on http://{bind}");
    let listener = tokio::net::TcpListener::bind(bind).await?;
    axum::serve(
        listener,
        axum::ServiceExt::<axum::extract::Request>::into_make_service_with_connect_info::<SocketAddr>(app),
    )
    .with_graceful_shutdown(shutdown_signal())
    .await?;
    Ok(())
}

async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    let terminate = async {
        let _ = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
            .expect("SIGTERM handler")
            .recv()
            .await;
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => {},
        _ = terminate => {},
    }
    tracing::info!("graceful shutdown complete");
}
