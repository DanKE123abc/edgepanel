use axum::Json;
use axum::extract::{ConnectInfo, Request, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, Uri, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use edgepanel_core::security::{CSRF_COOKIE, CSRF_HEADER, SESSION_COOKIE, random_token};
use edgepanel_core::{ApiResponse, Session};
use serde::Deserialize;
use std::net::SocketAddr;

use crate::state::AppState;

pub fn get_cookie(headers: &HeaderMap, name: &str) -> Option<String> {
    let raw = headers.get(header::COOKIE)?.to_str().ok()?;
    for part in raw.split(';') {
        let trimmed = part.trim();
        if let Some((k, v)) = trimmed.split_once('=')
            && k.trim() == name
        {
            return Some(v.trim().to_string());
        }
    }
    None
}

pub fn set_cookie_header(name: &str, value: &str, max_age: i64, http_only: bool) -> HeaderValue {
    let ho = if http_only { "; HttpOnly" } else { "" };
    let val = format!("{name}={value}; Path=/; Max-Age={max_age}; SameSite=Lax{ho}");
    HeaderValue::from_str(&val).unwrap_or_else(|_| HeaderValue::from_static(""))
}

pub fn clear_cookie_header(name: &str) -> HeaderValue {
    set_cookie_header(name, "", 0, true)
}

pub fn current_session(state: &AppState, headers: &HeaderMap) -> Option<Session> {
    let sid = get_cookie(headers, SESSION_COOKIE)?;
    let ttl = state.store.login_expire_secs();
    let sess = state.sessions.get(&sid, Some(ttl))?;
    if state.store.single_login_enabled() {
        let active_token = state.store.get_option_or("single_login_token", "");
        if let Some(ref s_tok) = sess.single_login_token
            && !active_token.is_empty()
            && !edgepanel_core::ct_eq(s_tok, &active_token)
        {
            state.sessions.remove(&sid);
            return None;
        }
    }
    Some(sess)
}

pub fn require_auth(state: &AppState, headers: &HeaderMap, verify_csrf: bool) -> Result<Session, Response> {
    let Some(sess) = current_session(state, headers) else {
        return Err((StatusCode::UNAUTHORIZED, Json(ApiResponse::<()>::err("未登录或会话已过期"))).into_response());
    };
    if verify_csrf {
        let cookie_tok = get_cookie(headers, CSRF_COOKIE).unwrap_or_default();
        let header_tok = headers
            .get(CSRF_HEADER)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .to_string();
        if !sess.verify_csrf(&cookie_tok, &header_tok) {
            return Err((StatusCode::FORBIDDEN, Json(ApiResponse::<()>::err("CSRF 校验失败，请刷新页面"))).into_response());
        }
    }
    Ok(sess)
}

fn decode_base64(input: &str) -> Option<Vec<u8>> {
    fn val(b: u8) -> Option<u8> {
        match b {
            b'A'..=b'Z' => Some(b - b'A'),
            b'a'..=b'z' => Some(b - b'a' + 26),
            b'0'..=b'9' => Some(b - b'0' + 52),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    }
    let bytes: Vec<u8> = input.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    if bytes.is_empty() || !bytes.len().is_multiple_of(4) {
        return None;
    }
    let mut out = Vec::with_capacity(bytes.len() / 4 * 3);
    for chunk in bytes.chunks_exact(4) {
        let a = val(chunk[0])?;
        let b = val(chunk[1])?;
        out.push((a << 2) | (b >> 4));
        if chunk[2] != b'=' {
            let c = val(chunk[2])?;
            out.push((b << 4) | (c >> 2));
            if chunk[3] != b'=' {
                let d = val(chunk[3])?;
                out.push((c << 6) | d);
            }
        }
    }
    Some(out)
}

fn check_basic_auth(state: &AppState, headers: &HeaderMap) -> bool {
    let ba = state.store.get_option_json("basic_auth");
    if !ba.get("open").and_then(|v| v.as_bool()).unwrap_or(false) {
        return true;
    }
    let user = ba.get("user").and_then(|v| v.as_str()).unwrap_or("");
    let pass = ba.get("pass").and_then(|v| v.as_str()).unwrap_or("");
    if user.is_empty() || pass.is_empty() {
        return true;
    }
    let Some(raw) = headers.get(header::AUTHORIZATION).and_then(|v| v.to_str().ok()) else {
        return false;
    };
    let Some(b64) = raw.strip_prefix("Basic ").or_else(|| raw.strip_prefix("basic ")) else {
        return false;
    };
    let Some(decoded) = decode_base64(b64.trim()).and_then(|v| String::from_utf8(v).ok()) else {
        return false;
    };
    let Some((u, p)) = decoded.split_once(':') else {
        return false;
    };
    edgepanel_core::ct_eq(u, user) && edgepanel_core::ct_eq(p, pass)
}

/// Strip configured safe path prefix cleanly before Axum routing.
pub async fn safe_path_middleware(
    State(state): State<AppState>,
    mut req: Request,
    next: Next,
) -> Response {
    let prefix = state.store.safe_prefix();
    let stripped = if prefix.is_empty() {
        Some(req.uri().path().to_string())
    } else {
        let path = req.uri().path().to_string();
        if path == prefix {
            Some("/".to_string())
        } else if let Some(rest) = path.strip_prefix(&format!("{prefix}/")) {
            Some(format!("/{rest}"))
        } else {
            None
        }
    };

    if let Some(new_path) = stripped {
        if !prefix.is_empty() {
            let query = req.uri().query().map(|q| format!("?{q}")).unwrap_or_default();
            let new_uri_str = format!("{new_path}{query}");
            if let Ok(new_uri) = new_uri_str.parse::<Uri>() {
                *req.uri_mut() = new_uri;
            }
        }
        if !check_basic_auth(&state, req.headers()) {
            let mut resp = (StatusCode::UNAUTHORIZED, "Unauthorized").into_response();
            resp.headers_mut().insert(
                header::WWW_AUTHENTICATE,
                HeaderValue::from_static("Basic realm=\"edgepanel\""),
            );
            return resp;
        }
        return next.run(req).await;
    }

    let code = state
        .store
        .get_option_or("unauthorized_status", "404")
        .parse::<u16>()
        .ok()
        .and_then(|c| StatusCode::from_u16(c).ok())
        .filter(|s| matches!(s.as_u16(), 400 | 401 | 403 | 404 | 418 | 502 | 503))
        .unwrap_or(StatusCode::NOT_FOUND);
    (code, code.canonical_reason().unwrap_or("Not Found")).into_response()
}

pub async fn security_headers_middleware(req: Request, next: Next) -> Response {
    let mut resp = next.run(req).await;
    let h = resp.headers_mut();
    h.insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    h.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("SAMEORIGIN"));
    h.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("strict-origin-when-cross-origin"),
    );
    resp
}

pub async fn auth_status(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let prefix = state.store.safe_prefix();
    let title = state.store.get_option_or("title", "edgepanel");
    if let Some(sess) = current_session(&state, &headers) {
        let csrf = sess.current_csrf().unwrap_or("").to_string();
        let mut resp = Json(ApiResponse::ok(
            "ok",
            serde_json::json!({
                "authenticated": true,
                "username": sess.username,
                "title": title,
                "safe_prefix": prefix,
                "csrf_token": csrf,
            }),
        ))
        .into_response();
        resp.headers_mut()
            .append(header::SET_COOKIE, set_cookie_header(CSRF_COOKIE, &csrf, 1800, false));
        return resp;
    }

    let csrf = get_cookie(&headers, CSRF_COOKIE).unwrap_or_else(|| random_token(24));
    let mut resp = Json(ApiResponse::ok(
        "unauthenticated",
        serde_json::json!({
            "authenticated": false,
            "title": title,
            "safe_prefix": prefix,
            "csrf_token": csrf,
        }),
    ))
    .into_response();
    resp.headers_mut()
        .append(header::SET_COOKIE, set_cookie_header(CSRF_COOKIE, &csrf, 1800, false));
    resp
}

pub async fn slider_challenge(State(state): State<AppState>) -> Response {
    let c = state.sliders.create();
    Json(ApiResponse::ok(
        "ok",
        serde_json::json!({
            "id": c.id,
            "target_x": c.target_x,
            "track_width": c.track_width,
            "expires_in": edgepanel_core::security::SLIDER_TTL_SECS,
        }),
    ))
    .into_response()
}

#[derive(Deserialize)]
pub struct LoginPayload {
    pub username: String,
    pub password: String,
    pub slider_id: Option<String>,
    pub slider_x: Option<i32>,
}

pub async fn login(
    State(state): State<AppState>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(payload): Json<LoginPayload>,
) -> Response {
    let ip = addr.ip().to_string();
    let needs_slider = state.throttle.needs_slider(&ip);
    if needs_slider {
        let ok = match (&payload.slider_id, payload.slider_x) {
            (Some(id), Some(x)) => state.sliders.verify_and_consume(id, x),
            _ => false,
        };
        if !ok {
            let next = state.sliders.create();
            return (
                StatusCode::BAD_REQUEST,
                Json(serde_json::json!({
                    "status": false,
                    "msg": "请拖动滑块完成验证",
                    "need_slider": true,
                    "slider": {
                        "id": next.id,
                        "target_x": next.target_x,
                        "track_width": next.track_width,
                    }
                })),
            )
                .into_response();
        }
    }

    let user = state
        .store
        .find_user_by_name(payload.username.trim())
        .ok()
        .flatten();
    let valid = user
        .as_ref()
        .is_some_and(|u| edgepanel_core::auth::verify_password(&payload.password, &u.password));

    let Some(user) = user.filter(|_| valid) else {
        state.throttle.record_failure(&ip);
        let _ = state
            .store
            .write_log("用户登录", &format!("登录失败 [{}]", payload.username.trim()), 0);
        let next = state.sliders.create();
        return (
            StatusCode::UNAUTHORIZED,
            Json(serde_json::json!({
                "status": false,
                "msg": "用户名或密码错误",
                "need_slider": true,
                "slider": {
                    "id": next.id,
                    "target_x": next.target_x,
                    "track_width": next.track_width,
                }
            })),
        )
            .into_response();
    };

    state.throttle.clear(&ip);
    let _ = state.store.record_login(user.id, &ip);
    let _ = state
        .store
        .write_log("用户登录", &format!("用户 [{}] 登录成功 ({ip})", user.name), user.id);

    let single_tok = if state.store.single_login_enabled() {
        let tok = random_token(16);
        let _ = state.store.set_option("single_login_token", &tok, "common");
        Some(tok)
    } else {
        None
    };

    let ttl = state.store.login_expire_secs();
    let sess = state
        .sessions
        .create(user.id, user.name.clone(), ttl, single_tok);
    if state.store.single_login_enabled() {
        state.sessions.invalidate_others(&sess.id, user.id);
    }
    let csrf = sess.current_csrf().unwrap_or("").to_string();
    let _ = headers;

    let mut resp = Json(ApiResponse::ok(
        "登录成功",
        serde_json::json!({
            "username": user.name,
            "csrf_token": csrf,
        }),
    ))
    .into_response();
    resp.headers_mut()
        .append(header::SET_COOKIE, set_cookie_header(SESSION_COOKIE, &sess.id, ttl, true));
    resp.headers_mut()
        .append(header::SET_COOKIE, set_cookie_header(CSRF_COOKIE, &csrf, ttl, false));
    resp
}

pub async fn logout(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if let Some(sid) = get_cookie(&headers, SESSION_COOKIE) {
        state.sessions.remove(&sid);
    }
    let mut resp = Json(ApiResponse::ok_msg("已退出登录")).into_response();
    resp.headers_mut()
        .append(header::SET_COOKIE, clear_cookie_header(SESSION_COOKIE));
    resp
}
