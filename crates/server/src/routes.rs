use axum::Json;
use axum::body::Body;
use axum::extract::{Multipart, Path, Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use edgepanel_core::{ApiResponse, AppError};
use serde::Deserialize;
use serde_json::json;
use tokio::io::AsyncWriteExt;

use crate::auth::require_auth;
use crate::state::AppState;

fn map_err(e: AppError) -> Response {
    let status = match e {
        AppError::BadRequest(_) => StatusCode::BAD_REQUEST,
        AppError::Unauthorized => StatusCode::UNAUTHORIZED,
        AppError::Forbidden(_) => StatusCode::FORBIDDEN,
        AppError::NotFound(_) => StatusCode::NOT_FOUND,
        AppError::Conflict(_) => StatusCode::CONFLICT,
        AppError::TooManyRequests(_) => StatusCode::TOO_MANY_REQUESTS,
        _ => StatusCode::INTERNAL_SERVER_ERROR,
    };
    (status, Json(ApiResponse::<()>::err(e.to_string()))).into_response()
}

// ---------- Dashboard / Monitor ----------

#[derive(Deserialize)]
pub struct IfaceQuery {
    pub iface: Option<String>,
    pub disk: Option<String>,
}

pub async fn status(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<IfaceQuery>,
) -> Response {
    if let Err(r) = require_auth(&state, &headers, false) {
        return r;
    }
    let stat_all = state.store.get_option_or("monitor_stat_all", "close") == "open";
    let snap = state.metrics.sample_full(q.iface.as_deref(), q.disk.as_deref(), stat_all);
    Json(ApiResponse::ok("ok", snap)).into_response()
}

pub async fn dashboard(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<IfaceQuery>,
) -> Response {
    if let Err(r) = require_auth(&state, &headers, false) {
        return r;
    }
    let stat_all = state.store.get_option_or("monitor_stat_all", "close") == "open";
    let snap = state.metrics.sample_full(q.iface.as_deref(), q.disk.as_deref(), stat_all);
    let (sites, crons, firewall, backups) = state.store.overview_counts().unwrap_or((0, 0, 0, 0));
    let ifaces = edgepanel_sys::metrics::list_ifaces();
    let disks = edgepanel_sys::metrics::list_disks();
    Json(ApiResponse::ok(
        "ok",
        json!({
            "system": snap,
            "ifaces": ifaces,
            "disks": disks,
            "counts": {
                "sites": sites,
                "crons": crons,
                "firewall": firewall,
                "backups": backups,
            },
            "version": env!("CARGO_PKG_VERSION"),
        }),
    ))
    .into_response()
}

pub async fn monitor_ifaces(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if let Err(r) = require_auth(&state, &headers, false) {
        return r;
    }
    Json(ApiResponse::ok("ok", edgepanel_sys::metrics::list_ifaces())).into_response()
}

pub async fn system_release_memory(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let sess = match require_auth(&state, &headers, true) {
        Ok(s) => s,
        Err(r) => return r,
    };
    let before = state.metrics.sample();
    #[cfg(unix)]
    {
        let _ = std::process::Command::new("sync").status();
        let _ = std::fs::write("/proc/sys/vm/drop_caches", "3\n");
    }
    let after = state.metrics.sample();
    let freed = before.memory[0].saturating_sub(after.memory[0]);
    let _ = state.store.write_log("系统操作", &format!("释放内存缓存 ({freed} bytes)"), sess.user_id);
    Json(ApiResponse::ok(
        "已执行内存缓存释放",
        json!({
            "before_used": before.memory[0],
            "after_used": after.memory[0],
            "freed": freed,
        }),
    ))
    .into_response()
}

#[derive(Deserialize)]
pub struct MonitorQuery {
    pub hours: Option<i64>,
    pub start: Option<i64>,
    pub end: Option<i64>,
}

#[derive(Deserialize)]
pub struct MonitorSettingsPayload {
    pub enabled: Option<bool>,
    pub days: Option<i64>,
    pub stat_all: Option<bool>,
}

pub async fn monitor_settings_get(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if let Err(r) = require_auth(&state, &headers, false) {
        return r;
    }
    let enabled = state.store.get_option_or("monitor_status", "close") == "open";
    let days = state.store.get_option_or("monitor_day", "7").parse::<i64>().unwrap_or(7);
    let stat_all = state.store.get_option_or("monitor_stat_all", "close") == "open";
    Json(ApiResponse::ok("ok", json!({"enabled": enabled, "days": days, "stat_all": stat_all}))).into_response()
}

pub async fn monitor_settings_set(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(p): Json<MonitorSettingsPayload>,
) -> Response {
    if let Err(r) = require_auth(&state, &headers, true) {
        return r;
    }
    if let Some(en) = p.enabled {
        let _ = state.store.set_option("monitor_status", if en { "open" } else { "close" }, "monitor");
    }
    if let Some(d) = p.days {
        let _ = state.store.set_option("monitor_day", &d.clamp(1, 90).to_string(), "monitor");
    }
    if let Some(sa) = p.stat_all {
        let _ = state.store.set_option("monitor_stat_all", if sa { "open" } else { "close" }, "monitor");
    }
    Json(ApiResponse::ok_msg("监控设置已更新")).into_response()
}

pub async fn monitor_clear(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let sess = match require_auth(&state, &headers, true) {
        Ok(s) => s,
        Err(r) => return r,
    };
    match state.store.clear_metrics() {
        Ok(()) => {
            let _ = state.store.write_log("系统监控", "清空历史监控数据", sess.user_id);
            Json(ApiResponse::ok_msg("历史监控记录已清空")).into_response()
        }
        Err(e) => map_err(e),
    }
}

pub async fn monitor_history(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<MonitorQuery>,
) -> Response {
    if let Err(r) = require_auth(&state, &headers, false) {
        return r;
    }
    let (since, until) = if let (Some(s), Some(e)) = (q.start, q.end) {
        (s.min(e), s.max(e))
    } else {
        let hours = q.hours.unwrap_or(24).clamp(1, 720);
        let now = edgepanel_core::now_unix();
        (now - hours * 3600, now)
    };
    match state.store.list_monitor_history_range(since, until, 1440) {
        Ok(pts) => Json(ApiResponse::ok("ok", pts)).into_response(),
        Err(e) => map_err(e),
    }
}

// ---------- Files ----------

#[derive(Deserialize)]
pub struct FilesListQuery {
    pub path: Option<String>,
    pub search: Option<String>,
    pub recursive: Option<bool>,
}

pub async fn files_list(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<FilesListQuery>,
) -> Response {
    if let Err(r) = require_auth(&state, &headers, false) {
        return r;
    }
    let path = q.path.unwrap_or_else(|| "/".into());
    let search = q.search.unwrap_or_default();
    let rec = q.recursive.unwrap_or(false);
    match edgepanel_fs::list_dir_recursive(&path, &search, rec, 500) {
        Ok((norm, items)) => Json(ApiResponse::ok("ok", json!({"path": norm, "items": items}))).into_response(),
        Err(e) => map_err(e),
    }
}

#[derive(Deserialize)]
pub struct PathPayload {
    pub path: String,
}

pub async fn files_body(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<PathPayload>,
) -> Response {
    if let Err(r) = require_auth(&state, &headers, false) {
        return r;
    }
    match edgepanel_fs::read_body(&q.path) {
        Ok(body) => Json(ApiResponse::ok("ok", body)).into_response(),
        Err(e) => map_err(e),
    }
}

#[derive(Deserialize)]
pub struct SaveBodyPayload {
    pub path: String,
    pub data: String,
    pub encoding: Option<String>,
    pub has_bom: Option<bool>,
}

pub async fn files_save(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(p): Json<SaveBodyPayload>,
) -> Response {
    let sess = match require_auth(&state, &headers, true) {
        Ok(s) => s,
        Err(r) => return r,
    };
    let enc = p.encoding.unwrap_or_else(|| "utf-8".into());
    match edgepanel_fs::save_body(&p.path, &p.data, &enc, p.has_bom.unwrap_or(false)) {
        Ok(()) => {
            let _ = state.store.write_log("文件管理", &format!("保存文件 [{}]", p.path), sess.user_id);
            Json(ApiResponse::ok_msg("文件保存成功")).into_response()
        }
        Err(e) => map_err(e),
    }
}

pub async fn files_create(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(p): Json<PathPayload>,
) -> Response {
    let sess = match require_auth(&state, &headers, true) {
        Ok(s) => s,
        Err(r) => return r,
    };
    match edgepanel_fs::create_file(&p.path) {
        Ok(()) => {
            let _ = state.store.write_log("文件管理", &format!("新建文件 [{}]", p.path), sess.user_id);
            Json(ApiResponse::ok_msg("文件创建成功")).into_response()
        }
        Err(e) => map_err(e),
    }
}

pub async fn files_mkdir(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(p): Json<PathPayload>,
) -> Response {
    let sess = match require_auth(&state, &headers, true) {
        Ok(s) => s,
        Err(r) => return r,
    };
    match edgepanel_fs::create_dir(&p.path) {
        Ok(()) => {
            let _ = state.store.write_log("文件管理", &format!("新建目录 [{}]", p.path), sess.user_id);
            Json(ApiResponse::ok_msg("目录创建成功")).into_response()
        }
        Err(e) => map_err(e),
    }
}

#[derive(Deserialize)]
pub struct PairPathPayload {
    pub from: String,
    pub to: String,
}

pub async fn files_rename(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(p): Json<PairPathPayload>,
) -> Response {
    let sess = match require_auth(&state, &headers, true) {
        Ok(s) => s,
        Err(r) => return r,
    };
    match edgepanel_fs::rename_path(&p.from, &p.to) {
        Ok(()) => {
            let _ = state
                .store
                .write_log("文件管理", &format!("重命名/移动 [{}] -> [{}]", p.from, p.to), sess.user_id);
            Json(ApiResponse::ok_msg("操作成功")).into_response()
        }
        Err(e) => map_err(e),
    }
}

pub async fn files_copy(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(p): Json<PairPathPayload>,
) -> Response {
    let sess = match require_auth(&state, &headers, true) {
        Ok(s) => s,
        Err(r) => return r,
    };
    match edgepanel_fs::copy_path(&p.from, &p.to) {
        Ok(()) => {
            let _ = state
                .store
                .write_log("文件管理", &format!("复制 [{}] -> [{}]", p.from, p.to), sess.user_id);
            Json(ApiResponse::ok_msg("复制成功")).into_response()
        }
        Err(e) => map_err(e),
    }
}

#[derive(Deserialize)]
pub struct ChmodPayload {
    pub path: String,
    pub mode: String,
    pub owner: Option<String>,
}

pub async fn files_chmod(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(p): Json<ChmodPayload>,
) -> Response {
    let sess = match require_auth(&state, &headers, true) {
        Ok(s) => s,
        Err(r) => return r,
    };
    if let Err(e) = edgepanel_fs::set_chmod(&p.path, &p.mode) {
        return map_err(e);
    }
    if let Some(owner) = p.owner.as_deref().map(str::trim).filter(|s| !s.is_empty())
        && let Err(e) = edgepanel_fs::set_chown(&p.path, owner)
    {
        return map_err(e);
    }
    let _ = state
        .store
        .write_log("文件管理", &format!("修改权限 [{}] -> {}", p.path, p.mode), sess.user_id);
    Json(ApiResponse::ok_msg("权限已更新")).into_response()
}

#[derive(Deserialize)]
pub struct BatchFilesPayload {
    pub action: String, // delete | copy | move | chmod
    pub paths: Vec<String>,
    pub dest_dir: Option<String>,
    pub mode: Option<String>,
    pub owner: Option<String>,
    pub permanent: Option<bool>,
}

pub async fn files_batch(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(p): Json<BatchFilesPayload>,
) -> Response {
    let sess = match require_auth(&state, &headers, true) {
        Ok(s) => s,
        Err(r) => return r,
    };
    let recycle_enabled = state.store.get_option_or("recycle_bin", "open") == "open";
    let use_recycle = recycle_enabled && !p.permanent.unwrap_or(false);
    let mut ok_count = 0usize;
    let mut last_err = String::new();

    for src in &p.paths {
        let res = match p.action.as_str() {
            "delete" => edgepanel_fs::delete_or_recycle(src, &state.config.recycle_dir, use_recycle),
            "chmod" => {
                let m = p.mode.as_deref().unwrap_or("0644");
                edgepanel_fs::set_chmod(src, m).and_then(|_| {
                    if let Some(o) = p.owner.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                        edgepanel_fs::set_chown(src, o)
                    } else {
                        Ok(())
                    }
                })
            }
            "copy" | "move" => {
                let Some(dest_dir) = p.dest_dir.as_deref() else {
                    return map_err(AppError::BadRequest("缺少目标目录".into()));
                };
                let name = std::path::Path::new(src)
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                let dst = format!("{}/{}", dest_dir.trim_end_matches('/'), name);
                if p.action == "copy" {
                    edgepanel_fs::copy_path(src, &dst)
                } else {
                    edgepanel_fs::rename_path(src, &dst)
                }
            }
            _ => return map_err(AppError::BadRequest("不支持的批量操作".into())),
        };
        match res {
            Ok(()) => ok_count += 1,
            Err(e) => last_err = e.to_string(),
        }
    }
    let _ = state.store.write_log(
        "文件管理",
        &format!("批量{} {} 项", p.action, ok_count),
        sess.user_id,
    );
    if ok_count == 0 && !last_err.is_empty() {
        return map_err(AppError::BadRequest(last_err));
    }
    Json(ApiResponse::ok(
        format!("已完成 {ok_count}/{} 项", p.paths.len()),
        json!({"count": ok_count}),
    ))
    .into_response()
}

#[derive(Deserialize)]
pub struct RemoteDownloadPayload {
    pub url: String,
    pub dest_dir: String,
    pub filename: Option<String>,
}

pub async fn files_remote_download(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(p): Json<RemoteDownloadPayload>,
) -> Response {
    let sess = match require_auth(&state, &headers, true) {
        Ok(s) => s,
        Err(r) => return r,
    };
    let url = p.url.trim();
    if !(url.starts_with("http://") || url.starts_with("https://")) {
        return map_err(AppError::BadRequest("仅支持 http:// 或 https:// 链接".into()));
    }
    let Some(dir) = edgepanel_core::validate_abs_path(&p.dest_dir) else {
        return map_err(AppError::BadRequest("无效的目标目录".into()));
    };
    let raw_name = p
        .filename
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| url.rsplit('/').next().unwrap_or("download.bin").split('?').next().unwrap_or("download.bin"));
    let file_name = std::path::Path::new(raw_name)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "download.bin".into());
    let dest = std::path::PathBuf::from(&dir).join(&file_name);
    let _ = state.store.write_log("文件管理", &format!("远程下载 [{url}] -> [{}]", dest.display()), sess.user_id);
    match state.enqueue_task(
        &format!("下载 [{file_name}]"),
        "download",
        "curl",
        vec!["-fSL".into(), "-o".into(), dest.to_string_lossy().into_owned(), url.to_string()],
    ) {
        Ok(id) => Json(ApiResponse::ok("已加入下载队列", json!({"task_id": id, "dest": dest.to_string_lossy()}))).into_response(),
        Err(e) => map_err(e),
    }
}

pub async fn files_raw(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<PathPayload>,
) -> Response {
    if let Err(r) = require_auth(&state, &headers, false) {
        return r;
    }
    let Some(clean) = edgepanel_core::validate_abs_path(&q.path) else {
        return map_err(AppError::BadRequest("无效路径".into()));
    };
    let path = std::path::PathBuf::from(&clean);
    let Ok(bytes) = tokio::fs::read(&path).await else {
        return map_err(AppError::NotFound("文件不存在".into()));
    };
    let mime = mime_guess::from_path(&path).first_or_octet_stream();
    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, mime.as_ref())
        .body(Body::from(bytes))
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}

#[derive(Deserialize)]
pub struct DeletePayload {
    pub path: String,
    pub permanent: Option<bool>,
}

pub async fn files_delete(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(p): Json<DeletePayload>,
) -> Response {
    let sess = match require_auth(&state, &headers, true) {
        Ok(s) => s,
        Err(r) => return r,
    };
    let recycle_enabled = state.store.get_option_or("recycle_bin", "open") == "open";
    let use_recycle = recycle_enabled && !p.permanent.unwrap_or(false);
    match edgepanel_fs::delete_or_recycle(&p.path, &state.config.recycle_dir, use_recycle) {
        Ok(()) => {
            let msg = if use_recycle { "已移入回收站" } else { "已删除" };
            let _ = state.store.write_log("文件管理", &format!("{msg} [{}]", p.path), sess.user_id);
            Json(ApiResponse::ok_msg(msg)).into_response()
        }
        Err(e) => map_err(e),
    }
}

#[derive(Deserialize)]
pub struct ZipPayload {
    pub sources: Vec<String>,
    pub output: String,
}

pub async fn files_zip(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(p): Json<ZipPayload>,
) -> Response {
    if let Err(r) = require_auth(&state, &headers, true) {
        return r;
    }
    match edgepanel_fs::zip_paths(&p.sources, &p.output) {
        Ok(()) => Json(ApiResponse::ok_msg("压缩完成")).into_response(),
        Err(e) => map_err(e),
    }
}

#[derive(Deserialize)]
pub struct ExtractPayload {
    pub archive: String,
    pub dest: String,
}

pub async fn files_extract(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(p): Json<ExtractPayload>,
) -> Response {
    if let Err(r) = require_auth(&state, &headers, true) {
        return r;
    }
    match edgepanel_fs::extract_archive(&p.archive, &p.dest) {
        Ok(()) => Json(ApiResponse::ok_msg("解压完成")).into_response(),
        Err(e) => map_err(e),
    }
}

pub async fn files_upload(
    State(state): State<AppState>,
    headers: HeaderMap,
    mut multipart: Multipart,
) -> Response {
    let sess = match require_auth(&state, &headers, true) {
        Ok(s) => s,
        Err(r) => return r,
    };
    let mut target_dir = String::new();
    let mut saved = 0usize;

    while let Ok(Some(mut field)) = multipart.next_field().await {
        let name = field.name().unwrap_or("").to_string();
        if name == "dir" {
            if let Ok(txt) = field.text().await {
                target_dir = txt;
            }
            continue;
        }
        if name == "file" {
            let Some(clean_dir) = edgepanel_core::validate_abs_path(&target_dir) else {
                return map_err(AppError::BadRequest("无效的目标目录".into()));
            };
            let raw_name = field.file_name().unwrap_or("upload.bin").to_string();
            let file_name = std::path::Path::new(&raw_name)
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| "upload.bin".into());
            let dest = std::path::PathBuf::from(&clean_dir).join(&file_name);
            let mut file = match tokio::fs::File::create(&dest).await {
                Ok(f) => f,
                Err(e) => return map_err(AppError::Io(e)),
            };
            while let Ok(Some(chunk)) = field.chunk().await {
                if let Err(e) = file.write_all(&chunk).await {
                    return map_err(AppError::Io(e));
                }
            }
            let _ = file.flush().await;
            saved += 1;
            let _ = state.store.write_log("文件管理", &format!("上传文件 [{}]", dest.display()), sess.user_id);
        }
    }

    Json(ApiResponse::ok("上传完成", json!({"count": saved}))).into_response()
}

pub async fn files_download(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<PathPayload>,
) -> Response {
    if let Err(r) = require_auth(&state, &headers, false) {
        return r;
    }
    let Some(clean) = edgepanel_core::validate_abs_path(&q.path) else {
        return map_err(AppError::BadRequest("无效路径".into()));
    };
    let path = std::path::PathBuf::from(&clean);
    let Ok(bytes) = tokio::fs::read(&path).await else {
        return map_err(AppError::NotFound("文件不存在".into()));
    };
    let filename = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "download".into());
    let mime = mime_guess::from_path(&path).first_or_octet_stream();
    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, mime.as_ref())
        .header(
            header::CONTENT_DISPOSITION,
            format!("attachment; filename=\"{}\"", filename.replace('"', "")),
        )
        .body(Body::from(bytes))
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}

pub async fn files_tail(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<PathPayload>,
) -> Response {
    if let Err(r) = require_auth(&state, &headers, false) {
        return r;
    }
    match edgepanel_fs::tail_file(&q.path, 65536) {
        Ok(txt) => Json(ApiResponse::ok("ok", json!({"data": txt}))).into_response(),
        Err(e) => map_err(e),
    }
}

pub async fn recycle_list(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if let Err(r) = require_auth(&state, &headers, false) {
        return r;
    }
    match edgepanel_fs::list_recycle(&state.config.recycle_dir) {
        Ok(items) => Json(ApiResponse::ok("ok", items)).into_response(),
        Err(e) => map_err(e),
    }
}

#[derive(Deserialize)]
pub struct IdStrPayload {
    pub id: String,
}

pub async fn recycle_restore(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(p): Json<IdStrPayload>,
) -> Response {
    if let Err(r) = require_auth(&state, &headers, true) {
        return r;
    }
    match edgepanel_fs::restore_recycle(&state.config.recycle_dir, &p.id) {
        Ok(()) => Json(ApiResponse::ok_msg("已还原")).into_response(),
        Err(e) => map_err(e),
    }
}

pub async fn recycle_empty(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if let Err(r) = require_auth(&state, &headers, true) {
        return r;
    }
    match edgepanel_fs::empty_recycle(&state.config.recycle_dir) {
        Ok(()) => Json(ApiResponse::ok_msg("回收站已清空")).into_response(),
        Err(e) => map_err(e),
    }
}

// ---------- Sites ----------

#[derive(Deserialize)]
pub struct SitesQuery {
    pub search: Option<String>,
    pub type_id: Option<i64>,
}

pub async fn sites_list(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<SitesQuery>,
) -> Response {
    if let Err(r) = require_auth(&state, &headers, false) {
        return r;
    }
    match state
        .store
        .list_sites(q.search.as_deref().unwrap_or(""), q.type_id.unwrap_or(-1))
    {
        Ok(items) => Json(ApiResponse::ok("ok", items)).into_response(),
        Err(e) => map_err(e),
    }
}

#[derive(Deserialize)]
pub struct AddSitePayload {
    pub name: String,
    pub path: Option<String>,
    pub type_id: Option<i64>,
    pub ps: Option<String>,
    pub port: Option<i64>,
}

pub async fn sites_add(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(p): Json<AddSitePayload>,
) -> Response {
    let sess = match require_auth(&state, &headers, true) {
        Ok(s) => s,
        Err(r) => return r,
    };
    let name = p.name.trim();
    if name.is_empty() || name.contains('/') || name.contains("..") {
        return map_err(AppError::BadRequest("无效的站点域名".into()));
    }
    let path = p
        .path
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| state.config.site_dir.join(name).to_string_lossy().into_owned());
    let _ = edgepanel_fs::create_dir(&path);
    let idx = std::path::Path::new(&path).join("index.html");
    if !idx.exists() {
        let _ = std::fs::write(&idx, format!("<h1>{name}</h1><p>Managed by edgepanel</p>"));
    }
    match state
        .store
        .add_site(name, &path, p.type_id.unwrap_or(0), p.ps.as_deref().unwrap_or(""), p.port.unwrap_or(80))
    {
        Ok(id) => {
            let _ = state.store.write_log("网站管理", &format!("创建站点 [{name}]"), sess.user_id);
            Json(ApiResponse::ok("站点已创建", json!({"id": id, "path": path}))).into_response()
        }
        Err(e) => map_err(e),
    }
}

#[derive(Deserialize)]
pub struct SiteStatusPayload {
    pub status: String,
}

pub async fn sites_status(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Json(p): Json<SiteStatusPayload>,
) -> Response {
    if let Err(r) = require_auth(&state, &headers, true) {
        return r;
    }
    let s = if p.status == "0" { "0" } else { "1" };
    match state.store.set_site_status(id, s) {
        Ok(()) => Json(ApiResponse::ok_msg("状态已更新")).into_response(),
        Err(e) => map_err(e),
    }
}

pub async fn sites_delete(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Response {
    let sess = match require_auth(&state, &headers, true) {
        Ok(s) => s,
        Err(r) => return r,
    };
    match state.store.delete_site(id) {
        Ok(()) => {
            let _ = state.store.write_log("网站管理", &format!("删除站点 ID={id}"), sess.user_id);
            Json(ApiResponse::ok_msg("站点已删除")).into_response()
        }
        Err(e) => map_err(e),
    }
}

#[derive(Deserialize)]
pub struct UpdateSitePayload {
    pub path: String,
    pub index: Option<String>,
    pub type_id: Option<i64>,
    pub ps: Option<String>,
    pub edate: Option<String>,
}

pub async fn sites_update(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Json(p): Json<UpdateSitePayload>,
) -> Response {
    if let Err(r) = require_auth(&state, &headers, true) {
        return r;
    }
    match state.store.update_site(
        id,
        p.path.trim(),
        p.index.as_deref().unwrap_or("index.html,index.htm"),
        p.type_id.unwrap_or(0),
        p.ps.as_deref().unwrap_or(""),
        p.edate.as_deref().unwrap_or("0000-00-00"),
    ) {
        Ok(()) => Json(ApiResponse::ok_msg("站点设置已保存")).into_response(),
        Err(e) => map_err(e),
    }
}

#[derive(Deserialize)]
pub struct MoveSitesPayload {
    pub ids: Vec<i64>,
    pub type_id: i64,
}

pub async fn sites_move(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(p): Json<MoveSitesPayload>,
) -> Response {
    if let Err(r) = require_auth(&state, &headers, true) {
        return r;
    }
    match state.store.move_sites_type(&p.ids, p.type_id) {
        Ok(()) => Json(ApiResponse::ok_msg("已移动分类")).into_response(),
        Err(e) => map_err(e),
    }
}

#[derive(Deserialize)]
pub struct BatchIdsPayload {
    pub ids: Vec<i64>,
}

pub async fn sites_batch_delete(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(p): Json<BatchIdsPayload>,
) -> Response {
    let sess = match require_auth(&state, &headers, true) {
        Ok(s) => s,
        Err(r) => return r,
    };
    for id in &p.ids {
        let _ = state.store.delete_site(*id);
    }
    let _ = state.store.write_log("网站管理", &format!("批量删除 {} 个站点", p.ids.len()), sess.user_id);
    Json(ApiResponse::ok_msg("已删除选中站点")).into_response()
}

pub async fn sites_default_get(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if let Err(r) = require_auth(&state, &headers, false) {
        return r;
    }
    let site = state.store.get_option_or("default_site", "");
    let page_path = state.config.site_dir.join("default.html");
    let page = std::fs::read_to_string(&page_path).unwrap_or_default();
    Json(ApiResponse::ok("ok", json!({"default_site": site, "page_path": page_path.to_string_lossy(), "page": page}))).into_response()
}

#[derive(Deserialize)]
pub struct DefaultSitePayload {
    pub default_site: Option<String>,
    pub page: Option<String>,
}

pub async fn sites_default_set(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(p): Json<DefaultSitePayload>,
) -> Response {
    if let Err(r) = require_auth(&state, &headers, true) {
        return r;
    }
    if let Some(ds) = p.default_site {
        let _ = state.store.set_option("default_site", ds.trim(), "common");
    }
    if let Some(page) = p.page {
        let _ = std::fs::create_dir_all(&state.config.site_dir);
        let _ = std::fs::write(state.config.site_dir.join("default.html"), page);
    }
    Json(ApiResponse::ok_msg("默认站点设置已保存")).into_response()
}

#[derive(Deserialize)]
pub struct SiteConfQuery {
    pub kind: Option<String>, // conf | rewrite
}

fn site_conf_path(state: &AppState, name: &str, kind: &str) -> std::path::PathBuf {
    let dir = state.config.data_dir.join("vhost");
    let _ = std::fs::create_dir_all(&dir);
    let safe_name: String = name.chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_')).collect();
    if kind == "rewrite" {
        dir.join(format!("{safe_name}.rewrite.conf"))
    } else {
        dir.join(format!("{safe_name}.conf"))
    }
}

pub async fn site_config_get(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Query(q): Query<SiteConfQuery>,
) -> Response {
    if let Err(r) = require_auth(&state, &headers, false) {
        return r;
    }
    let Some(site) = state.store.get_site(id).ok().flatten() else {
        return map_err(AppError::NotFound("站点不存在".into()));
    };
    let kind = q.kind.as_deref().unwrap_or("conf");
    let path = site_conf_path(&state, &site.name, kind);
    let content = std::fs::read_to_string(&path).unwrap_or_else(|_| {
        if kind == "rewrite" {
            "# 伪静态规则\n".to_string()
        } else {
            format!(
                "server {{\n    listen 80;\n    server_name {};\n    root {};\n    index {};\n}}\n",
                site.name, site.path, site.index
            )
        }
    });
    Json(ApiResponse::ok("ok", json!({"path": path.to_string_lossy(), "data": content}))).into_response()
}

#[derive(Deserialize)]
pub struct SiteConfSavePayload {
    pub kind: Option<String>,
    pub data: String,
}

pub async fn site_config_save(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Json(p): Json<SiteConfSavePayload>,
) -> Response {
    let sess = match require_auth(&state, &headers, true) {
        Ok(s) => s,
        Err(r) => return r,
    };
    let Some(site) = state.store.get_site(id).ok().flatten() else {
        return map_err(AppError::NotFound("站点不存在".into()));
    };
    let kind = p.kind.as_deref().unwrap_or("conf");
    let path = site_conf_path(&state, &site.name, kind);
    match std::fs::write(&path, p.data) {
        Ok(()) => {
            let _ = state.store.write_log("网站管理", &format!("保存站点配置 [{} / {kind}]", site.name), sess.user_id);
            Json(ApiResponse::ok_msg("配置已保存")).into_response()
        }
        Err(e) => map_err(AppError::Io(e)),
    }
}

pub async fn site_types_rename(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Json(p): Json<NamePayload>,
) -> Response {
    if let Err(r) = require_auth(&state, &headers, true) {
        return r;
    }
    match state.store.rename_site_type(id, p.name.trim()) {
        Ok(()) => Json(ApiResponse::ok_msg("分类已重命名")).into_response(),
        Err(e) => map_err(e),
    }
}

pub async fn site_types_list(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if let Err(r) = require_auth(&state, &headers, false) {
        return r;
    }
    match state.store.list_site_types() {
        Ok(items) => Json(ApiResponse::ok("ok", items)).into_response(),
        Err(e) => map_err(e),
    }
}

#[derive(Deserialize)]
pub struct NamePayload {
    pub name: String,
}

pub async fn site_types_add(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(p): Json<NamePayload>,
) -> Response {
    if let Err(r) = require_auth(&state, &headers, true) {
        return r;
    }
    match state.store.add_site_type(p.name.trim()) {
        Ok(id) => Json(ApiResponse::ok("分类已添加", json!({"id": id}))).into_response(),
        Err(e) => map_err(e),
    }
}

pub async fn site_types_delete(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Response {
    if let Err(r) = require_auth(&state, &headers, true) {
        return r;
    }
    match state.store.delete_site_type(id) {
        Ok(()) => Json(ApiResponse::ok_msg("分类已删除")).into_response(),
        Err(e) => map_err(e),
    }
}

pub async fn domains_list(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(pid): Path<i64>,
) -> Response {
    if let Err(r) = require_auth(&state, &headers, false) {
        return r;
    }
    match state.store.list_domains(pid) {
        Ok(items) => Json(ApiResponse::ok("ok", items)).into_response(),
        Err(e) => map_err(e),
    }
}

#[derive(Deserialize)]
pub struct AddDomainPayload {
    pub name: String,
    pub port: Option<i64>,
}

pub async fn domains_add(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(pid): Path<i64>,
    Json(p): Json<AddDomainPayload>,
) -> Response {
    if let Err(r) = require_auth(&state, &headers, true) {
        return r;
    }
    match state.store.add_domain(pid, p.name.trim(), p.port.unwrap_or(80)) {
        Ok(id) => Json(ApiResponse::ok("域名已绑定", json!({"id": id}))).into_response(),
        Err(e) => map_err(e),
    }
}

pub async fn domains_delete(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Response {
    if let Err(r) = require_auth(&state, &headers, true) {
        return r;
    }
    match state.store.delete_domain(id) {
        Ok(()) => Json(ApiResponse::ok_msg("域名已移除")).into_response(),
        Err(e) => map_err(e),
    }
}

// ---------- Firewall & SSH ----------

pub async fn firewall_list(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if let Err(r) = require_auth(&state, &headers, false) {
        return r;
    }
    let rules = state.store.list_firewall().unwrap_or_default();
    let sys_status = edgepanel_sys::firewall::status();
    let ssh = edgepanel_sys::read_ssh_info();
    let ping_blocked = edgepanel_sys::firewall::ping_blocked();
    Json(ApiResponse::ok(
        "ok",
        json!({
            "rules": rules,
            "system": sys_status,
            "ssh": ssh,
            "ping_blocked": ping_blocked,
        }),
    ))
    .into_response()
}

#[derive(Deserialize)]
pub struct BoolPayload {
    pub enabled: bool,
}

pub async fn firewall_ping(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(p): Json<BoolPayload>,
) -> Response {
    let sess = match require_auth(&state, &headers, true) {
        Ok(s) => s,
        Err(r) => return r,
    };
    match edgepanel_sys::firewall::set_ping_blocked(p.enabled) {
        Ok(()) => {
            let msg = if p.enabled { "已开启禁 Ping" } else { "已允许 Ping" };
            let _ = state.store.write_log("防火墙", msg, sess.user_id);
            Json(ApiResponse::ok_msg(msg)).into_response()
        }
        Err(e) => map_err(AppError::BadRequest(e)),
    }
}

pub async fn firewall_status_set(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(p): Json<BoolPayload>,
) -> Response {
    let sess = match require_auth(&state, &headers, true) {
        Ok(s) => s,
        Err(r) => return r,
    };
    match edgepanel_sys::firewall::set_firewall_active(p.enabled) {
        Ok(()) => {
            let msg = if p.enabled { "防火墙已启用" } else { "防火墙已停用" };
            let _ = state.store.write_log("防火墙", msg, sess.user_id);
            Json(ApiResponse::ok_msg(msg)).into_response()
        }
        Err(e) => map_err(AppError::BadRequest(e)),
    }
}

#[derive(Deserialize)]
pub struct FirewallAddPayload {
    pub port: String,
    pub protocol: Option<String>,
    pub ps: Option<String>,
}

pub async fn firewall_add(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(p): Json<FirewallAddPayload>,
) -> Response {
    let sess = match require_auth(&state, &headers, true) {
        Ok(s) => s,
        Err(r) => return r,
    };
    let Some(port) = edgepanel_sys::firewall::validate_port_spec(&p.port) else {
        return map_err(AppError::BadRequest("无效端口或端口范围".into()));
    };
    let proto = edgepanel_sys::firewall::validate_protocol(p.protocol.as_deref().unwrap_or("tcp"));
    if let Err(e) = edgepanel_sys::firewall::apply_ufw_rule(&port, proto, true) {
        return map_err(AppError::Internal(format!("防火墙放行失败: {e}")));
    }
    match state.store.add_firewall(&port, proto, p.ps.as_deref().unwrap_or("")) {
        Ok(id) => {
            let _ = state
                .store
                .write_log("防火墙", &format!("放行端口 {port}/{proto}"), sess.user_id);
            Json(ApiResponse::ok("端口已放行", json!({"id": id}))).into_response()
        }
        Err(e) => map_err(e),
    }
}

#[derive(Deserialize)]
pub struct SshUpdatePayload {
    pub port: Option<u16>,
    pub active: Option<bool>,
    pub root_login: Option<bool>,
    pub password_auth: Option<bool>,
    pub pubkey_auth: Option<bool>,
}

pub async fn ssh_update(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(p): Json<SshUpdatePayload>,
) -> Response {
    let sess = match require_auth(&state, &headers, true) {
        Ok(s) => s,
        Err(r) => return r,
    };
    if (p.port.is_some() || p.root_login.is_some() || p.password_auth.is_some() || p.pubkey_auth.is_some())
        && let Err(e) = edgepanel_sys::services::update_ssh_config(p.port, p.root_login, p.password_auth, p.pubkey_auth)
    {
        return map_err(AppError::BadRequest(e));
    }
    if let Some(active) = p.active
        && let Err(e) = edgepanel_sys::services::set_ssh_active(active)
    {
        return map_err(AppError::BadRequest(e));
    }
    let _ = state.store.write_log("安全管理", "更新 SSH 配置", sess.user_id);
    Json(ApiResponse::ok_msg("SSH 配置已更新")).into_response()
}

pub async fn firewall_delete(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Response {
    let sess = match require_auth(&state, &headers, true) {
        Ok(s) => s,
        Err(r) => return r,
    };
    match state.store.delete_firewall(id) {
        Ok(Some(rule)) => {
            let _ = edgepanel_sys::firewall::apply_ufw_rule(&rule.port, &rule.protocol, false);
            let _ = state
                .store
                .write_log("防火墙", &format!("删除规则 {}/{}", rule.port, rule.protocol), sess.user_id);
            Json(ApiResponse::ok_msg("规则已删除")).into_response()
        }
        Ok(None) => map_err(AppError::NotFound("规则不存在".into())),
        Err(e) => map_err(e),
    }
}

// ---------- Logs & Services ----------

#[derive(Deserialize)]
pub struct LogsQuery {
    pub search: Option<String>,
    #[serde(rename = "type")]
    pub log_type: Option<String>,
    pub page: Option<i64>,
    pub limit: Option<i64>,
}

pub async fn logs_list(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<LogsQuery>,
) -> Response {
    if let Err(r) = require_auth(&state, &headers, false) {
        return r;
    }
    let page = q.page.unwrap_or(1).max(1);
    let limit = q.limit.unwrap_or(50).clamp(1, 200);
    let types = state.store.list_log_types().unwrap_or_default();
    match state.store.list_logs_filtered(
        q.log_type.as_deref().unwrap_or(""),
        q.search.as_deref().unwrap_or(""),
        page,
        limit,
    ) {
        Ok((items, total)) => Json(ApiResponse::ok(
            "ok",
            json!({"items": items, "total": total, "page": page, "limit": limit, "types": types}),
        ))
        .into_response(),
        Err(e) => map_err(e),
    }
}

pub async fn logs_clear(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if let Err(r) = require_auth(&state, &headers, true) {
        return r;
    }
    match state.store.clear_logs() {
        Ok(()) => Json(ApiResponse::ok_msg("日志已清空")).into_response(),
        Err(e) => map_err(e),
    }
}

#[derive(Deserialize)]
pub struct JournalQuery {
    pub unit: Option<String>,
    pub lines: Option<usize>,
}

pub async fn journal_read(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<JournalQuery>,
) -> Response {
    if let Err(r) = require_auth(&state, &headers, false) {
        return r;
    }
    let data = edgepanel_sys::read_journal(q.unit.as_deref(), q.lines.unwrap_or(200));
    Json(ApiResponse::ok("ok", json!({"data": data}))).into_response()
}

pub async fn services_list(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if let Err(r) = require_auth(&state, &headers, false) {
        return r;
    }
    Json(ApiResponse::ok("ok", edgepanel_sys::list_services())).into_response()
}

#[derive(Deserialize)]
pub struct ServiceControlPayload {
    pub unit: String,
    pub action: String,
}

pub async fn services_control(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(p): Json<ServiceControlPayload>,
) -> Response {
    let sess = match require_auth(&state, &headers, true) {
        Ok(s) => s,
        Err(r) => return r,
    };
    match edgepanel_sys::services::control_service(&p.unit, &p.action) {
        Ok(msg) => {
            let _ = state
                .store
                .write_log("系统服务", &format!("{} {}", p.action, p.unit), sess.user_id);
            Json(ApiResponse::ok("操作成功", json!({"output": msg}))).into_response()
        }
        Err(e) => map_err(AppError::BadRequest(e)),
    }
}

// ---------- Crontab ----------

pub async fn crontab_list(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if let Err(r) = require_auth(&state, &headers, false) {
        return r;
    }
    match state.store.list_crontab() {
        Ok(items) => Json(ApiResponse::ok("ok", items)).into_response(),
        Err(e) => map_err(e),
    }
}

#[derive(Deserialize)]
pub struct CrontabAddPayload {
    pub name: String,
    #[serde(rename = "type")]
    pub cron_type: String,
    pub where1: Option<String>,
    pub hour: Option<i64>,
    pub minute: Option<i64>,
    pub stype: Option<String>,
    pub sbody: Option<String>,
    pub url_address: Option<String>,
    pub save: Option<i64>,
}

pub async fn crontab_add(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(p): Json<CrontabAddPayload>,
) -> Response {
    let sess = match require_auth(&state, &headers, true) {
        Ok(s) => s,
        Err(r) => return r,
    };
    let name = p.name.trim();
    if name.is_empty() {
        return map_err(AppError::BadRequest("任务名称不能为空".into()));
    }
    match state.store.add_crontab(
        name,
        &p.cron_type,
        p.where1.as_deref().unwrap_or(""),
        p.hour.unwrap_or(0),
        p.minute.unwrap_or(0),
        p.stype.as_deref().unwrap_or("toShell"),
        p.sbody.as_deref().unwrap_or(""),
        p.url_address.as_deref().unwrap_or(""),
    ) {
        Ok(id) => {
            if let Some(save) = p.save {
                let _ = state.store.update_crontab_save(id, save);
            }
            if let Ok(jobs) = state.store.list_crontab() {
                let _ = edgepanel_sys::sync_crontab(&jobs, &state.config.log_dir);
            }
            let _ = state.store.write_log("计划任务", &format!("添加任务 [{name}]"), sess.user_id);
            Json(ApiResponse::ok("计划任务已添加", json!({"id": id}))).into_response()
        }
        Err(e) => map_err(e),
    }
}

pub async fn crontab_update(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Json(p): Json<CrontabAddPayload>,
) -> Response {
    let sess = match require_auth(&state, &headers, true) {
        Ok(s) => s,
        Err(r) => return r,
    };
    let name = p.name.trim();
    if name.is_empty() {
        return map_err(AppError::BadRequest("任务名称不能为空".into()));
    }
    match state.store.update_crontab(
        id,
        name,
        &p.cron_type,
        p.where1.as_deref().unwrap_or(""),
        p.hour.unwrap_or(0),
        p.minute.unwrap_or(0),
        p.stype.as_deref().unwrap_or("toShell"),
        p.sbody.as_deref().unwrap_or(""),
        p.url_address.as_deref().unwrap_or(""),
    ) {
        Ok(()) => {
            if let Some(save) = p.save {
                let _ = state.store.update_crontab_save(id, save);
            }
            if let Ok(jobs) = state.store.list_crontab() {
                let _ = edgepanel_sys::sync_crontab(&jobs, &state.config.log_dir);
            }
            let _ = state.store.write_log("计划任务", &format!("编辑任务 [{name}]"), sess.user_id);
            Json(ApiResponse::ok_msg("计划任务已更新")).into_response()
        }
        Err(e) => map_err(e),
    }
}

pub async fn crontab_batch_delete(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(p): Json<BatchIdsPayload>,
) -> Response {
    let sess = match require_auth(&state, &headers, true) {
        Ok(s) => s,
        Err(r) => return r,
    };
    if p.ids.is_empty() {
        return map_err(AppError::BadRequest("请选择任务".into()));
    }
    match state.store.delete_crontabs(&p.ids) {
        Ok(()) => {
            if let Ok(jobs) = state.store.list_crontab() {
                let _ = edgepanel_sys::sync_crontab(&jobs, &state.config.log_dir);
            }
            let _ = state.store.write_log("计划任务", &format!("批量删除 {} 个任务", p.ids.len()), sess.user_id);
            Json(ApiResponse::ok_msg("已删除选中任务")).into_response()
        }
        Err(e) => map_err(e),
    }
}

pub async fn crontab_log(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Response {
    if let Err(r) = require_auth(&state, &headers, false) {
        return r;
    }
    let Some(job) = state.store.get_crontab(id).ok().flatten() else {
        return map_err(AppError::NotFound("任务不存在".into()));
    };
    let safe = edgepanel_sys::cron::safe_echo(&job);
    let log_path = state.config.log_dir.join("cron").join(format!("{safe}.log"));
    let data = if safe.is_empty() {
        String::new()
    } else {
        match std::fs::read_to_string(&log_path) {
            Ok(txt) => {
                let lines: Vec<&str> = txt.lines().collect();
                let start = lines.len().saturating_sub(500);
                lines[start..].join("\n")
            }
            Err(_) => String::from("暂无执行日志"),
        }
    };
    Json(ApiResponse::ok("ok", json!({"path": log_path.to_string_lossy(), "data": data}))).into_response()
}

#[derive(Deserialize)]
pub struct TogglePayload {
    pub status: i64,
}

pub async fn crontab_toggle(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Json(p): Json<TogglePayload>,
) -> Response {
    if let Err(r) = require_auth(&state, &headers, true) {
        return r;
    }
    let st = if p.status == 0 { 0 } else { 1 };
    match state.store.set_crontab_status(id, st) {
        Ok(()) => {
            if let Ok(jobs) = state.store.list_crontab() {
                let _ = edgepanel_sys::sync_crontab(&jobs, &state.config.log_dir);
            }
            Json(ApiResponse::ok_msg("状态已更新")).into_response()
        }
        Err(e) => map_err(e),
    }
}

pub async fn crontab_run(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Response {
    if let Err(r) = require_auth(&state, &headers, true) {
        return r;
    }
    let Some(job) = state.store.get_crontab(id).ok().flatten() else {
        return map_err(AppError::NotFound("任务不存在".into()));
    };
    let body = edgepanel_sys::cron::job_script_body(&job);
    let safe = edgepanel_sys::cron::safe_echo(&job);
    let cmd = if !safe.is_empty() {
        let dir = state.config.log_dir.join("cron");
        let _ = std::fs::create_dir_all(&dir);
        let log_path = dir.join(format!("{safe}.log"));
        let log_q = log_path.to_string_lossy().replace('\'', "'\\''");
        format!("{{ {body}\n}} 2>&1 | tee -a '{log_q}'")
    } else {
        body
    };
    match state.enqueue_task(
        &format!("执行计划任务 [{}]", job.name),
        "cron",
        "sh".into(),
        vec!["-c".into(), cmd],
    ) {
        Ok(tid) => Json(ApiResponse::ok("已加入执行队列", json!({"task_id": tid}))).into_response(),
        Err(e) => map_err(e),
    }
}

pub async fn crontab_delete(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Response {
    if let Err(r) = require_auth(&state, &headers, true) {
        return r;
    }
    match state.store.delete_crontab(id) {
        Ok(()) => {
            if let Ok(jobs) = state.store.list_crontab() {
                let _ = edgepanel_sys::sync_crontab(&jobs, &state.config.log_dir);
            }
            Json(ApiResponse::ok_msg("任务已删除")).into_response()
        }
        Err(e) => map_err(e),
    }
}

// ---------- Software Management (APT) ----------

#[derive(Deserialize)]
pub struct SearchQuery {
    pub q: Option<String>,
}

pub async fn software_installed(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<SearchQuery>,
) -> Response {
    if let Err(r) = require_auth(&state, &headers, false) {
        return r;
    }
    Json(ApiResponse::ok(
        "ok",
        edgepanel_sys::list_installed_apt(q.q.as_deref().unwrap_or(""), 200),
    ))
    .into_response()
}

pub async fn software_search(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<SearchQuery>,
) -> Response {
    if let Err(r) = require_auth(&state, &headers, false) {
        return r;
    }
    Json(ApiResponse::ok(
        "ok",
        edgepanel_sys::search_apt(q.q.as_deref().unwrap_or(""), 80),
    ))
    .into_response()
}

#[derive(Deserialize)]
pub struct AptPkgPayload {
    pub package: String,
}

pub async fn apt_update(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if let Err(r) = require_auth(&state, &headers, true) {
        return r;
    }
    match state.enqueue_task("刷新 APT 索引", "apt", "apt-get", vec!["update".into()]) {
        Ok(id) => Json(ApiResponse::ok("已开始刷新 APT 索引", json!({"task_id": id}))).into_response(),
        Err(e) => map_err(e),
    }
}

pub async fn apt_install(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(p): Json<AptPkgPayload>,
) -> Response {
    let sess = match require_auth(&state, &headers, true) {
        Ok(s) => s,
        Err(r) => return r,
    };
    let pkg = p.package.trim();
    if !edgepanel_sys::apt::is_valid_pkg_name(pkg) {
        return map_err(AppError::BadRequest("无效的软件包名".into()));
    }
    let _ = state.store.write_log("软件管理", &format!("安装软件包 [{pkg}]"), sess.user_id);
    match state.enqueue_task(
        &format!("安装 [{pkg}]"),
        "apt",
        "apt-get",
        vec!["install".into(), "-y".into(), pkg.into()],
    ) {
        Ok(id) => Json(ApiResponse::ok("已加入安装队列", json!({"task_id": id}))).into_response(),
        Err(e) => map_err(e),
    }
}

pub async fn apt_remove(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(p): Json<AptPkgPayload>,
) -> Response {
    let sess = match require_auth(&state, &headers, true) {
        Ok(s) => s,
        Err(r) => return r,
    };
    let pkg = p.package.trim();
    if !edgepanel_sys::apt::is_valid_pkg_name(pkg) {
        return map_err(AppError::BadRequest("无效的软件包名".into()));
    }
    let _ = state.store.write_log("软件管理", &format!("卸载软件包 [{pkg}]"), sess.user_id);
    match state.enqueue_task(
        &format!("卸载 [{pkg}]"),
        "apt",
        "apt-get",
        vec!["remove".into(), "-y".into(), pkg.into()],
    ) {
        Ok(id) => Json(ApiResponse::ok("已加入卸载队列", json!({"task_id": id}))).into_response(),
        Err(e) => map_err(e),
    }
}

pub async fn tasks_list(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if let Err(r) = require_auth(&state, &headers, false) {
        return r;
    }
    match state.store.list_tasks() {
        Ok(items) => Json(ApiResponse::ok("ok", items)).into_response(),
        Err(e) => map_err(e),
    }
}

// ---------- Settings / Backups / Power ----------

pub async fn settings_get(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let sess = match require_auth(&state, &headers, false) {
        Ok(s) => s,
        Err(r) => return r,
    };
    let ba = state.store.get_option_json("basic_auth");
    Json(ApiResponse::ok(
        "ok",
        json!({
            "title": state.store.get_option_or("title", "edgepanel"),
            "username": sess.username,
            "admin_path": state.store.get_option_or("admin_path", ""),
            "force_safe_path": state.store.get_option_json("force_safe_path").get("open").and_then(|v| v.as_bool()).unwrap_or(false),
            "single_login": state.store.single_login_enabled(),
            "login_expire": state.store.login_expire_secs(),
            "recycle_bin": state.store.get_option_or("recycle_bin", "open") == "open",
            "server_ip": state.store.get_option_or("server_ip", ""),
            "site_path": state.store.get_option_or("site_path", "/opt/edgepanel/wwwroot"),
            "backup_path": state.store.get_option_or("backup_path", "/opt/edgepanel/backup"),
            "admin_close": state.store.get_option_or("admin_close", "close") == "open",
            "debug": state.store.get_option_or("debug", "close") == "open",
            "unauthorized_status": state.store.get_option_or("unauthorized_status", "404"),
            "basic_auth": {
                "open": ba.get("open").and_then(|v| v.as_bool()).unwrap_or(false),
                "user": ba.get("user").and_then(|v| v.as_str()).unwrap_or(""),
                "has_pass": ba.get("pass").and_then(|v| v.as_str()).is_some_and(|s| !s.is_empty()),
            },
            "bind": state.config.bind.to_string(),
            "version": env!("CARGO_PKG_VERSION"),
        }),
    ))
    .into_response()
}

#[derive(Deserialize)]
pub struct BasicAuthPayload {
    pub open: bool,
    pub user: Option<String>,
    pub pass: Option<String>,
}

#[derive(Deserialize)]
pub struct SettingsUpdatePayload {
    pub title: Option<String>,
    pub admin_path: Option<String>,
    pub force_safe_path: Option<bool>,
    pub single_login: Option<bool>,
    pub login_expire: Option<i64>,
    pub recycle_bin: Option<bool>,
    pub server_ip: Option<String>,
    pub site_path: Option<String>,
    pub backup_path: Option<String>,
    pub admin_close: Option<bool>,
    pub debug: Option<bool>,
    pub unauthorized_status: Option<String>,
    pub basic_auth: Option<BasicAuthPayload>,
}

pub async fn settings_update(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(p): Json<SettingsUpdatePayload>,
) -> Response {
    let sess = match require_auth(&state, &headers, true) {
        Ok(s) => s,
        Err(r) => return r,
    };
    if let Some(t) = p.title {
        let _ = state.store.set_option("title", t.trim(), "common");
    }
    if let Some(ap) = p.admin_path {
        let clean = ap.trim().trim_matches('/');
        if !clean.is_empty() && !clean.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_') {
            return map_err(AppError::BadRequest("安全入口仅支持字母、数字、- 和 _".into()));
        }
        let _ = state.store.set_option("admin_path", clean, "common");
    }
    if let Some(fsp) = p.force_safe_path {
        let _ = state
            .store
            .set_option("force_safe_path", &json!({"open": fsp}).to_string(), "common");
    }
    if let Some(sl) = p.single_login {
        let _ = state
            .store
            .set_option("single_login", &json!({"open": sl}).to_string(), "common");
    }
    if let Some(exp) = p.login_expire {
        let _ = state
            .store
            .set_option("login_expire", &exp.clamp(300, 30 * 86400).to_string(), "common");
    }
    if let Some(rb) = p.recycle_bin {
        let _ = state
            .store
            .set_option("recycle_bin", if rb { "open" } else { "close" }, "common");
    }
    if let Some(ip) = p.server_ip {
        let _ = state.store.set_option("server_ip", ip.trim(), "common");
    }
    if let Some(sp) = p.site_path {
        let _ = state.store.set_option("site_path", sp.trim(), "common");
    }
    if let Some(bp) = p.backup_path {
        let _ = state.store.set_option("backup_path", bp.trim(), "common");
    }
    if let Some(ac) = p.admin_close {
        let _ = state
            .store
            .set_option("admin_close", if ac { "open" } else { "close" }, "common");
    }
    if let Some(dg) = p.debug {
        let _ = state
            .store
            .set_option("debug", if dg { "open" } else { "close" }, "common");
    }
    if let Some(us) = p.unauthorized_status {
        let clean = us.trim();
        if matches!(clean, "400" | "401" | "403" | "404" | "418" | "502" | "503") {
            let _ = state.store.set_option("unauthorized_status", clean, "common");
        }
    }
    if let Some(ba) = p.basic_auth {
        let existing = state.store.get_option_json("basic_auth");
        let old_pass = existing.get("pass").and_then(|v| v.as_str()).unwrap_or("");
        let new_user = ba.user.as_deref().unwrap_or("").trim();
        let new_pass = match ba.pass.as_deref().map(str::trim) {
            Some(s) if !s.is_empty() => s,
            _ => old_pass,
        };
        if ba.open && (new_user.is_empty() || new_pass.is_empty()) {
            return map_err(AppError::BadRequest("启用 BasicAuth 时用户名与密码不能为空".into()));
        }
        let _ = state.store.set_option(
            "basic_auth",
            &json!({"open": ba.open, "user": new_user, "pass": new_pass}).to_string(),
            "common",
        );
    }
    let _ = state.store.write_log("面板设置", "更新面板设置", sess.user_id);
    Json(ApiResponse::ok_msg("设置已保存")).into_response()
}

pub async fn settings_timezone_get(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if let Err(r) = require_auth(&state, &headers, false) {
        return r;
    }
    let tz = read_system_timezone();
    let list = list_system_timezones();
    Json(ApiResponse::ok("ok", json!({"timezone": tz, "list": list}))).into_response()
}

#[derive(Deserialize)]
pub struct TimezonePayload {
    pub timezone: String,
}

pub async fn settings_timezone_set(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(p): Json<TimezonePayload>,
) -> Response {
    let sess = match require_auth(&state, &headers, true) {
        Ok(s) => s,
        Err(r) => return r,
    };
    let tz = p.timezone.trim();
    if tz.is_empty()
        || !tz
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'/' | b'_' | b'-' | b'+'))
    {
        return map_err(AppError::BadRequest("无效时区名称".into()));
    }
    #[cfg(unix)]
    {
        let out = std::process::Command::new("timedatectl")
            .args(["set-timezone", tz])
            .output();
        match out {
            Ok(o) if o.status.success() => {}
            Ok(o) => {
                let msg = String::from_utf8_lossy(&o.stderr).trim().to_string();
                return map_err(AppError::BadRequest(format!("设置时区失败: {msg}")));
            }
            Err(e) => return map_err(AppError::Internal(format!("无法执行 timedatectl: {e}"))),
        }
    }
    let _ = state.store.write_log("面板设置", &format!("修改系统时区为 [{tz}]"), sess.user_id);
    Json(ApiResponse::ok_msg("时区已更新")).into_response()
}

fn read_system_timezone() -> String {
    if let Ok(s) = std::fs::read_to_string("/etc/timezone") {
        let t = s.trim();
        if !t.is_empty() {
            return t.to_string();
        }
    }
    #[cfg(unix)]
    if let Ok(o) = std::process::Command::new("timedatectl")
        .args(["show", "-p", "Timezone", "--value"])
        .output()
        && o.status.success()
    {
        let t = String::from_utf8_lossy(&o.stdout).trim().to_string();
        if !t.is_empty() {
            return t;
        }
    }
    "UTC".to_string()
}

fn list_system_timezones() -> Vec<String> {
    #[cfg(unix)]
    if let Ok(o) = std::process::Command::new("timedatectl")
        .arg("list-timezones")
        .output()
        && o.status.success()
    {
        let list: Vec<String> = String::from_utf8_lossy(&o.stdout)
            .lines()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string)
            .collect();
        if !list.is_empty() {
            return list;
        }
    }
    vec![
        "UTC",
        "Asia/Shanghai",
        "Asia/Hong_Kong",
        "Asia/Tokyo",
        "Asia/Singapore",
        "Europe/London",
        "Europe/Berlin",
        "America/New_York",
        "America/Los_Angeles",
    ]
    .into_iter()
    .map(ToString::to_string)
    .collect()
}

#[derive(Deserialize)]
pub struct PasswordPayload {
    pub old_password: String,
    pub new_password: String,
}

pub async fn settings_password(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(p): Json<PasswordPayload>,
) -> Response {
    let sess = match require_auth(&state, &headers, true) {
        Ok(s) => s,
        Err(r) => return r,
    };
    let Some(user) = state.store.find_user_by_id(sess.user_id).ok().flatten() else {
        return map_err(AppError::Unauthorized);
    };
    if !edgepanel_core::auth::verify_password(&p.old_password, &user.password) {
        return map_err(AppError::BadRequest("原密码不正确".into()));
    }
    let hash = match edgepanel_core::auth::hash_password(&p.new_password) {
        Ok(h) => h,
        Err(e) => return map_err(e),
    };
    match state.store.update_password(user.id, &hash) {
        Ok(()) => {
            let _ = state.store.write_log("面板设置", "修改登录密码", user.id);
            Json(ApiResponse::ok_msg("密码修改成功")).into_response()
        }
        Err(e) => map_err(e),
    }
}

#[derive(Deserialize)]
pub struct UsernamePayload {
    pub username: String,
}

pub async fn settings_username(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(p): Json<UsernamePayload>,
) -> Response {
    let sess = match require_auth(&state, &headers, true) {
        Ok(s) => s,
        Err(r) => return r,
    };
    let u = p.username.trim();
    if u.len() < 3 {
        return map_err(AppError::BadRequest("用户名至少 3 个字符".into()));
    }
    match state.store.update_username(sess.user_id, u) {
        Ok(()) => {
            let _ = state.store.write_log("面板设置", &format!("修改用户名为 [{u}]"), sess.user_id);
            Json(ApiResponse::ok_msg("用户名已更新，请重新登录")).into_response()
        }
        Err(e) => map_err(e),
    }
}

pub async fn backups_list(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if let Err(r) = require_auth(&state, &headers, false) {
        return r;
    }
    match state.store.list_backups() {
        Ok(items) => Json(ApiResponse::ok("ok", items)).into_response(),
        Err(e) => map_err(e),
    }
}

pub async fn backups_create(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let sess = match require_auth(&state, &headers, true) {
        Ok(s) => s,
        Err(r) => return r,
    };
    let _ = std::fs::create_dir_all(&state.config.backup_dir);
    let ts = chrono::Local::now().format("%Y%m%d-%H%M%S").to_string();
    let name = format!("panel-data-{ts}.zip");
    let dest = state.config.backup_dir.join(&name);
    let srcs = vec![state.config.panel_db.to_string_lossy().into_owned()];
    match edgepanel_fs::zip_paths(&srcs, &dest.to_string_lossy()) {
        Ok(()) => {
            let size = std::fs::metadata(&dest).map(|m| m.len() as i64).unwrap_or(0);
            let _ = state.store.add_backup(&name, &dest.to_string_lossy(), size);
            let _ = state.store.write_log("面板备份", &format!("创建备份 [{name}]"), sess.user_id);
            Json(ApiResponse::ok("备份创建成功", json!({"name": name, "size": size}))).into_response()
        }
        Err(e) => map_err(e),
    }
}

pub async fn backups_download(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Response {
    if let Err(r) = require_auth(&state, &headers, false) {
        return r;
    }
    let Some(bk) = state.store.get_backup(id).ok().flatten() else {
        return map_err(AppError::NotFound("备份记录不存在".into()));
    };
    let path = std::path::Path::new(&bk.filename);
    let Ok(bytes) = tokio::fs::read(path).await else {
        return map_err(AppError::NotFound("备份文件不存在".into()));
    };
    let disp = format!("attachment; filename=\"{}\"", bk.name.replace('"', ""));
    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "application/zip")
        .header(header::CONTENT_DISPOSITION, disp)
        .body(Body::from(bytes))
        .unwrap()
}

pub async fn backups_restore(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Response {
    let sess = match require_auth(&state, &headers, true) {
        Ok(s) => s,
        Err(r) => return r,
    };
    let Some(bk) = state.store.get_backup(id).ok().flatten() else {
        return map_err(AppError::NotFound("备份记录不存在".into()));
    };
    let zip_path = std::path::Path::new(&bk.filename);
    if !zip_path.is_file() {
        return map_err(AppError::NotFound("备份文件不存在".into()));
    }
    let tmp_dir = state
        .config
        .data_dir
        .join(format!(".restore_{}", edgepanel_core::security::random_token(4)));
    let _ = std::fs::create_dir_all(&tmp_dir);
    let res = (|| -> Result<(), AppError> {
        edgepanel_fs::extract_archive(&bk.filename, &tmp_dir.to_string_lossy())?;
        let candidate = find_panel_db(&tmp_dir)
            .ok_or_else(|| AppError::BadRequest("备份包中未找到 panel.db".into()))?;
        // Verify SQLite integrity by opening with Store (or reading magic header)
        let hdr = std::fs::read(&candidate)
            .map_err(AppError::Io)?;
        if hdr.len() < 16 || &hdr[..16] != b"SQLite format 3\0" {
            return Err(AppError::BadRequest("备份中的 panel.db 不是有效的 SQLite 数据库".into()));
        }
        let pre = state.config.panel_db.with_extension("db.pre-restore");
        let _ = std::fs::copy(&state.config.panel_db, &pre);
        std::fs::copy(&candidate, &state.config.panel_db).map_err(AppError::Io)?;
        let _ = std::fs::remove_file(state.config.panel_db.with_extension("db-wal"));
        let _ = std::fs::remove_file(state.config.panel_db.with_extension("db-shm"));
        Ok(())
    })();
    let _ = std::fs::remove_dir_all(&tmp_dir);
    match res {
        Ok(()) => {
            let _ = state
                .store
                .write_log("面板备份", &format!("恢复备份 [{}]", bk.name), sess.user_id);
            Json(ApiResponse::ok_msg("备份已恢复，请重启 edgepanel 服务使数据库完全生效")).into_response()
        }
        Err(e) => map_err(e),
    }
}

fn find_panel_db(dir: &std::path::Path) -> Option<std::path::PathBuf> {
    let entries = std::fs::read_dir(dir).ok()?;
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_file() && p.file_name().and_then(|n| n.to_str()) == Some("panel.db") {
            return Some(p);
        }
        if p.is_dir()
            && let Some(found) = find_panel_db(&p)
        {
            return Some(found);
        }
    }
    None
}

pub async fn backups_delete(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Response {
    if let Err(r) = require_auth(&state, &headers, true) {
        return r;
    }
    match state.store.delete_backup(id) {
        Ok(Some(fname)) => {
            let _ = std::fs::remove_file(fname);
            Json(ApiResponse::ok_msg("备份已删除")).into_response()
        }
        Ok(None) => map_err(AppError::NotFound("备份记录不存在".into())),
        Err(e) => map_err(e),
    }
}

// ---------- Sidebar custom panels / pages ----------

pub async fn panels_list(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if let Err(r) = require_auth(&state, &headers, false) {
        return r;
    }
    match state.store.list_panels() {
        Ok(items) => Json(ApiResponse::ok("ok", items)).into_response(),
        Err(e) => map_err(e),
    }
}

#[derive(Deserialize)]
pub struct PanelPayload {
    pub title: String,
    pub url: String,
    pub username: Option<String>,
    pub password: Option<String>,
}

fn is_valid_panel_url(url: &str) -> bool {
    let u = url.trim();
    u.starts_with("http://") || u.starts_with("https://") || u.starts_with('/')
}

pub async fn panels_add(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(p): Json<PanelPayload>,
) -> Response {
    let sess = match require_auth(&state, &headers, true) {
        Ok(s) => s,
        Err(r) => return r,
    };
    let title = p.title.trim();
    let url = p.url.trim();
    if title.is_empty() || !is_valid_panel_url(url) {
        return map_err(AppError::BadRequest("名称不能为空，地址需以 http://、https:// 或 / 开头".into()));
    }
    match state.store.add_panel(
        title,
        url,
        p.username.as_deref().unwrap_or("").trim(),
        p.password.as_deref().unwrap_or(""),
    ) {
        Ok(id) => {
            let _ = state.store.write_log("面板设置", &format!("添加侧边栏页面 [{title}]"), sess.user_id);
            Json(ApiResponse::ok("添加成功", json!({"id": id}))).into_response()
        }
        Err(e) => map_err(e),
    }
}

pub async fn panels_update(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Json(p): Json<PanelPayload>,
) -> Response {
    if let Err(r) = require_auth(&state, &headers, true) {
        return r;
    }
    let title = p.title.trim();
    let url = p.url.trim();
    if title.is_empty() || !is_valid_panel_url(url) {
        return map_err(AppError::BadRequest("名称不能为空，地址需以 http://、https:// 或 / 开头".into()));
    }
    match state.store.update_panel(
        id,
        title,
        url,
        p.username.as_deref().unwrap_or("").trim(),
        p.password.as_deref().unwrap_or(""),
    ) {
        Ok(()) => Json(ApiResponse::ok_msg("已更新")).into_response(),
        Err(e) => map_err(e),
    }
}

pub async fn panels_delete(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Response {
    if let Err(r) = require_auth(&state, &headers, true) {
        return r;
    }
    match state.store.delete_panel(id) {
        Ok(()) => Json(ApiResponse::ok_msg("已删除")).into_response(),
        Err(e) => map_err(e),
    }
}

pub async fn panels_click(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Response {
    if let Err(r) = require_auth(&state, &headers, false) {
        return r;
    }
    let _ = state.store.click_panel(id);
    Json(ApiResponse::ok_msg("ok")).into_response()
}

pub async fn power_reboot(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let sess = match require_auth(&state, &headers, true) {
        Ok(s) => s,
        Err(r) => return r,
    };
    let _ = state.store.write_log("系统操作", "触发设备重启", sess.user_id);
    tokio::spawn(async {
        tokio::time::sleep(std::time::Duration::from_secs(1)).await;
        let _ = tokio::process::Command::new("systemctl").arg("reboot").status().await;
    });
    Json(ApiResponse::ok_msg("设备正在重启…")).into_response()
}
