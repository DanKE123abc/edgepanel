pub mod auth;
pub mod config;
pub mod error;
pub mod security;

pub use config::Config;
pub use error::{AppError, AppResult};
pub use security::{
    CsrfManager, LoginThrottle, Session, SessionStore, SliderChallenge, SliderStore,
};

/// Standard JSON envelope compatible with the panel UI.
#[derive(Debug, Clone, serde::Serialize)]
pub struct ApiResponse<T: serde::Serialize> {
    pub status: bool,
    pub msg: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<T>,
}

impl<T: serde::Serialize> ApiResponse<T> {
    pub fn ok(msg: impl Into<String>, data: T) -> Self {
        Self {
            status: true,
            msg: msg.into(),
            data: Some(data),
        }
    }

    pub fn err(msg: impl Into<String>) -> ApiResponse<()> {
        ApiResponse {
            status: false,
            msg: msg.into(),
            data: None,
        }
    }
}

impl ApiResponse<()> {
    pub fn ok_msg(msg: impl Into<String>) -> Self {
        Self {
            status: true,
            msg: msg.into(),
            data: None,
        }
    }
}

/// Normalize safe path prefix into "" or "/<segment>".
pub fn normalize_safe_prefix(enabled: bool, raw_admin_path: &str) -> String {
    if !enabled {
        return String::new();
    }
    let trimmed = raw_admin_path.trim().trim_matches('/');
    if trimmed.is_empty() {
        String::new()
    } else {
        format!("/{trimmed}")
    }
}

/// Validate a POSIX absolute path with no control characters.
pub fn validate_abs_path(input: &str) -> Option<String> {
    if input.is_empty() || input.chars().any(|c| (c as u32) < 32 || c as u32 == 127) {
        return None;
    }
    let trimmed = input.trim();
    if !trimmed.starts_with('/') {
        return None;
    }
    let mut parts: Vec<&str> = Vec::new();
    for seg in trimmed.split('/') {
        if seg.is_empty() || seg == "." {
            continue;
        }
        if seg == ".." {
            parts.pop();
        } else {
            parts.push(seg);
        }
    }
    if parts.is_empty() {
        Some("/".to_string())
    } else {
        Some(format!("/{}", parts.join("/")))
    }
}

/// Constant-time string comparison.
pub fn ct_eq(a: &str, b: &str) -> bool {
    use subtle::ConstantTimeEq;
    if a.len() != b.len() {
        return false;
    }
    a.as_bytes().ct_eq(b.as_bytes()).into()
}

pub fn now_str() -> String {
    chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string()
}

pub fn now_unix() -> i64 {
    chrono::Utc::now().timestamp()
}
