use crate::{AppError, AppResult};

/// Verify a password against an existing bcrypt hash ($2b$/$2a$/$2y$).
/// Compatible with existing Python `bcrypt` hashes in panel.db.
pub fn verify_password(plain: &str, stored_hash: &str) -> bool {
    if plain.is_empty() || stored_hash.is_empty() {
        return false;
    }
    if stored_hash.starts_with("$2") {
        // Rust `bcrypt` crate accepts $2a$, $2b$, $2y$.
        return bcrypt::verify(plain, stored_hash).unwrap_or(false);
    }
    false
}

/// Hash a new password using bcrypt ($2b$, cost 10 — fast enough on ARM64).
pub fn hash_password(plain: &str) -> AppResult<String> {
    if plain.len() < 6 {
        return Err(AppError::BadRequest("密码长度不能少于 6 位".to_string()));
    }
    bcrypt::hash(plain, 10).map_err(|e| AppError::Internal(format!("密码加密失败: {e}")))
}
