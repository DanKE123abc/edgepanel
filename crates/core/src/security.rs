use std::collections::{HashMap, VecDeque};
use std::sync::Mutex;

use rand::Rng;

use crate::{ct_eq, now_unix};

pub const SESSION_COOKIE: &str = "EP_SESSION";
pub const CSRF_COOKIE: &str = "csrf_token";
pub const CSRF_HEADER: &str = "x-csrf-token";
pub const CSRF_HISTORY_LIMIT: usize = 4;
pub const SLIDER_TTL_SECS: i64 = 120;
pub const SLIDER_TOLERANCE_PX: i32 = 8;

/// Generate a cryptographically random URL-safe hex token.
pub fn random_token(bytes: usize) -> String {
    let mut buf = vec![0u8; bytes];
    rand::rng().fill(&mut buf[..]);
    hex::encode(buf)
}

#[derive(Debug, Clone)]
pub struct Session {
    pub id: String,
    pub user_id: i64,
    pub username: String,
    pub single_login_token: Option<String>,
    pub csrf_tokens: VecDeque<String>,
    pub created_at: i64,
    pub expires_at: i64,
}

impl Session {
    pub fn issue_csrf(&mut self) -> String {
        let token = random_token(24);
        self.csrf_tokens.push_front(token.clone());
        while self.csrf_tokens.len() > CSRF_HISTORY_LIMIT {
            self.csrf_tokens.pop_back();
        }
        token
    }

    pub fn current_csrf(&self) -> Option<&str> {
        self.csrf_tokens.front().map(|s| s.as_str())
    }

    pub fn verify_csrf(&self, cookie_token: &str, header_token: &str) -> bool {
        if cookie_token.is_empty() || header_token.is_empty() {
            return false;
        }
        if !ct_eq(cookie_token, header_token) {
            return false;
        }
        self.csrf_tokens.iter().any(|t| ct_eq(t, cookie_token))
    }
}

pub struct SessionStore {
    sessions: Mutex<HashMap<String, Session>>,
}

impl Default for SessionStore {
    fn default() -> Self {
        Self::new()
    }
}

impl SessionStore {
    pub fn new() -> Self {
        Self {
            sessions: Mutex::new(HashMap::new()),
        }
    }

    pub fn create(
        &self,
        user_id: i64,
        username: String,
        ttl_secs: i64,
        single_login_token: Option<String>,
    ) -> Session {
        let now = now_unix();
        let id = random_token(32);
        let mut s = Session {
            id: id.clone(),
            user_id,
            username,
            single_login_token,
            csrf_tokens: VecDeque::new(),
            created_at: now,
            expires_at: now + ttl_secs.max(300),
        };
        s.issue_csrf();
        let mut map = self.sessions.lock().unwrap();
        map.retain(|_, v| v.expires_at > now);
        map.insert(id, s.clone());
        s
    }

    pub fn get(&self, id: &str, touch_ttl_secs: Option<i64>) -> Option<Session> {
        let now = now_unix();
        let mut map = self.sessions.lock().unwrap();
        map.retain(|_, v| v.expires_at > now);
        let s = map.get_mut(id)?;
        if let Some(ttl) = touch_ttl_secs {
            s.expires_at = now + ttl.max(300);
        }
        Some(s.clone())
    }

    pub fn rotate_csrf(&self, id: &str) -> Option<String> {
        let mut map = self.sessions.lock().unwrap();
        let s = map.get_mut(id)?;
        Some(s.issue_csrf())
    }

    pub fn remove(&self, id: &str) {
        self.sessions.lock().unwrap().remove(id);
    }

    pub fn invalidate_others(&self, keep_id: &str, user_id: i64) {
        let mut map = self.sessions.lock().unwrap();
        map.retain(|k, v| v.user_id != user_id || k == keep_id);
    }
}

/// Stateless helper for anonymous CSRF verification before login.
pub struct CsrfManager;

impl CsrfManager {
    pub fn check_double_submit(cookie: &str, header: &str) -> bool {
        !cookie.is_empty() && !header.is_empty() && ct_eq(cookie, header)
    }
}

/// Single-use slider challenge shown after a failed password attempt.
#[derive(Debug, Clone)]
pub struct SliderChallenge {
    pub id: String,
    pub target_x: i32,
    pub track_width: i32,
    pub expires_at: i64,
}

pub struct SliderStore {
    challenges: Mutex<HashMap<String, SliderChallenge>>,
}

impl Default for SliderStore {
    fn default() -> Self {
        Self::new()
    }
}

impl SliderStore {
    pub fn new() -> Self {
        Self {
            challenges: Mutex::new(HashMap::new()),
        }
    }

    pub fn create(&self) -> SliderChallenge {
        let now = now_unix();
        let id = random_token(16);
        let track_width = 280;
        let target_x = rand::rng().random_range(90..=230);
        let challenge = SliderChallenge {
            id: id.clone(),
            target_x,
            track_width,
            expires_at: now + SLIDER_TTL_SECS,
        };
        let mut map = self.challenges.lock().unwrap();
        map.retain(|_, v| v.expires_at > now);
        map.insert(id, challenge.clone());
        challenge
    }

    /// Consume challenge once; returns true iff present, unexpired, and within tolerance.
    pub fn verify_and_consume(&self, id: &str, offset_x: i32) -> bool {
        let now = now_unix();
        let mut map = self.challenges.lock().unwrap();
        map.retain(|_, v| v.expires_at > now);
        let Some(challenge) = map.remove(id) else {
            return false;
        };
        (offset_x - challenge.target_x).abs() <= SLIDER_TOLERANCE_PX
    }
}

/// Track failed logins per client IP to trigger the single-use slider challenge.
pub struct LoginThrottle {
    failures: Mutex<HashMap<String, (u32, i64)>>,
}

impl Default for LoginThrottle {
    fn default() -> Self {
        Self::new()
    }
}

impl LoginThrottle {
    pub fn new() -> Self {
        Self {
            failures: Mutex::new(HashMap::new()),
        }
    }

    pub fn needs_slider(&self, ip: &str) -> bool {
        let now = now_unix();
        let mut map = self.failures.lock().unwrap();
        map.retain(|_, (_, exp)| *exp > now);
        map.get(ip).is_some_and(|(count, _)| *count >= 1)
    }

    pub fn record_failure(&self, ip: &str) -> u32 {
        let now = now_unix();
        let mut map = self.failures.lock().unwrap();
        let entry = map.entry(ip.to_string()).or_insert((0, now + 600));
        if entry.1 <= now {
            *entry = (0, now + 600);
        }
        entry.0 += 1;
        entry.1 = now + 600;
        entry.0
    }

    pub fn clear(&self, ip: &str) {
        self.failures.lock().unwrap().remove(ip);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slider_is_single_use_and_checks_tolerance() {
        let store = SliderStore::new();
        let c = store.create();
        assert!(store.verify_and_consume(&c.id, c.target_x + SLIDER_TOLERANCE_PX));
        // Replaying the same challenge must fail.
        assert!(!store.verify_and_consume(&c.id, c.target_x));

        let c2 = store.create();
        assert!(!store.verify_and_consume(&c2.id, c2.target_x + 40));
        assert!(!store.verify_and_consume(&c2.id, c2.target_x));
    }

    #[test]
    fn session_csrf_rotation_keeps_history() {
        let store = SessionStore::new();
        let s = store.create(1, "admin".into(), 3600, None);
        let t1 = s.current_csrf().unwrap().to_string();
        let t2 = store.rotate_csrf(&s.id).unwrap();
        let s2 = store.get(&s.id, None).unwrap();
        assert!(s2.verify_csrf(&t1, &t1));
        assert!(s2.verify_csrf(&t2, &t2));
        assert!(!s2.verify_csrf(&t1, &t2));
    }

    #[test]
    fn bcrypt_roundtrip() {
        let h = crate::auth::hash_password("EdgePanel!2026").unwrap();
        assert!(crate::auth::verify_password("EdgePanel!2026", &h));
        assert!(!crate::auth::verify_password("wrong", &h));
    }

    #[test]
    fn normalize_paths() {
        assert_eq!(crate::normalize_safe_prefix(false, "abc"), "");
        assert_eq!(crate::normalize_safe_prefix(true, "/abc/"), "/abc");
        assert_eq!(crate::validate_abs_path("//app/foo/../bar/"), Some("/app/bar".into()));
        assert_eq!(crate::validate_abs_path("relative"), None);
        assert_eq!(crate::validate_abs_path("/tmp/a\nb"), None);
    }
}
