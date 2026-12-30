use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use futures_util::{SinkExt, StreamExt};
use serde::Deserialize;
use serde_json::json;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command;

use crate::auth::current_session;
use crate::state::AppState;

#[derive(Deserialize)]
pub struct WsQuery {
    pub channel: String,
    pub cols: Option<u16>,
    pub rows: Option<u16>,
    pub cwd: Option<String>,
    pub unit: Option<String>,
    pub iface: Option<String>,
    pub disk: Option<String>,
}

pub async fn ws_handler(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<WsQuery>,
    ws: WebSocketUpgrade,
) -> Response {
    if current_session(&state, &headers).is_none() {
        return (StatusCode::UNAUTHORIZED, "Unauthorized").into_response();
    }
    ws.on_upgrade(move |socket| async move {
        match query.channel.as_str() {
            "terminal" => handle_terminal(state, socket, query.cols, query.rows, query.cwd).await,
            "metrics" => handle_metrics(state, socket, query.iface, query.disk).await,
            "logs" => handle_logs(socket, query.unit).await,
            "tasks" => handle_tasks(state, socket).await,
            _ => {}
        }
    })
}

async fn handle_terminal(
    state: AppState,
    socket: WebSocket,
    cols: Option<u16>,
    rows: Option<u16>,
    cwd: Option<String>,
) {
    let (mut sender, mut receiver) = socket.split();
    let cols = cols.unwrap_or(80).clamp(20, 400);
    let rows = rows.unwrap_or(24).clamp(8, 200);

    let (pty, mut pty_rx) = match state.ptys.spawn(cols, rows, cwd.as_deref()) {
        Ok(res) => res,
        Err(e) => {
            let _ = sender
                .send(Message::Text(
                    json!({"type": "error", "msg": e.to_string()}).to_string().into(),
                ))
                .await;
            return;
        }
    };

    let pty_id = pty.id.clone();
    let _ = sender
        .send(Message::Text(
            json!({"type": "ready", "id": pty_id}).to_string().into(),
        ))
        .await;

    let send_task = tokio::spawn(async move {
        while let Some(chunk) = pty_rx.recv().await {
            if sender
                .send(Message::Text(
                    json!({"type": "output", "data": chunk}).to_string().into(),
                ))
                .await
                .is_err()
            {
                break;
            }
        }
        let _ = sender
            .send(Message::Text(json!({"type": "exit"}).to_string().into()))
            .await;
    });

    while let Some(Ok(msg)) = receiver.next().await {
        match msg {
            Message::Text(txt) => {
                if let Ok(val) = serde_json::from_str::<serde_json::Value>(&txt) {
                    match val.get("type").and_then(|v| v.as_str()) {
                        Some("input") => {
                            if let Some(d) = val.get("data").and_then(|v| v.as_str()) {
                                let _ = pty.write(d.as_bytes());
                            }
                        }
                        Some("resize") => {
                            let c = val.get("cols").and_then(|v| v.as_u64()).unwrap_or(80) as u16;
                            let r = val.get("rows").and_then(|v| v.as_u64()).unwrap_or(24) as u16;
                            let _ = pty.resize(c, r);
                        }
                        Some("close") => break,
                        _ => {}
                    }
                }
            }
            Message::Binary(bin) => {
                let _ = pty.write(&bin);
            }
            Message::Close(_) => break,
            _ => {}
        }
    }

    send_task.abort();
    state.ptys.close(&pty_id);
}

async fn handle_metrics(
    state: AppState,
    mut socket: WebSocket,
    iface: Option<String>,
    disk: Option<String>,
) {
    let mut ticker = tokio::time::interval(std::time::Duration::from_secs(1));
    loop {
        tokio::select! {
            _ = ticker.tick() => {
                let stat_all = state.store.get_option_or("monitor_stat_all", "close") == "open";
                let snap = state.metrics.sample_full(iface.as_deref(), disk.as_deref(), stat_all);
                let Ok(txt) = serde_json::to_string(&snap) else { continue };
                if socket.send(Message::Text(txt.into())).await.is_err() {
                    break;
                }
            }
            msg = socket.recv() => {
                match msg {
                    Some(Ok(Message::Close(_))) | None => break,
                    _ => {}
                }
            }
        }
    }
}

async fn handle_logs(mut socket: WebSocket, unit: Option<String>) {
    let mut cmd = Command::new("journalctl");
    cmd.args(["-f", "-n", "120", "--no-pager"]);
    if let Some(u) = unit.filter(|u| !u.is_empty() && edgepanel_sys::services::is_valid_unit_name(u)) {
        cmd.args(["-u", &u]);
    }
    cmd.stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null());

    let Ok(mut child) = cmd.spawn() else {
        let _ = socket
            .send(Message::Text("当前系统不支持 journalctl 实时流\n".into()))
            .await;
        return;
    };
    let Some(stdout) = child.stdout.take() else {
        return;
    };
    let mut lines = BufReader::new(stdout).lines();

    loop {
        tokio::select! {
            res = lines.next_line() => {
                match res {
                    Ok(Some(line)) => {
                        if socket.send(Message::Text(line.into())).await.is_err() {
                            break;
                        }
                    }
                    _ => break,
                }
            }
            msg = socket.recv() => {
                match msg {
                    Some(Ok(Message::Close(_))) | None => break,
                    _ => {}
                }
            }
        }
    }
    let _ = child.kill().await;
}

async fn handle_tasks(state: AppState, mut socket: WebSocket) {
    let mut rx = state.task_events.subscribe();
    loop {
        tokio::select! {
            res = rx.recv() => {
                match res {
                    Ok(ev) => {
                        if let Ok(txt) = serde_json::to_string(&ev)
                            && socket.send(Message::Text(txt.into())).await.is_err()
                        {
                            break;
                        }
                    }
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(_) => break,
                }
            }
            msg = socket.recv() => {
                match msg {
                    Some(Ok(Message::Close(_))) | None => break,
                    _ => {}
                }
            }
        }
    }
}
