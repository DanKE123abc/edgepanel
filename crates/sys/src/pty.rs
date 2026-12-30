use std::collections::HashMap;
use std::io::{Read, Write};
use std::sync::{Arc, Mutex};

use edgepanel_core::{AppError, AppResult, validate_abs_path};
use portable_pty::{CommandBuilder, MasterPty, PtySize, native_pty_system};
use tokio::sync::mpsc;

pub const MAX_PTY_SESSIONS: usize = 6;

pub struct PtyHandle {
    pub id: String,
    writer: Mutex<Box<dyn Write + Send>>,
    master: Mutex<Box<dyn MasterPty + Send>>,
    child: Mutex<Box<dyn portable_pty::Child + Send + Sync>>,
}

impl PtyHandle {
    pub fn write(&self, data: &[u8]) -> AppResult<()> {
        let mut w = self.writer.lock().unwrap();
        w.write_all(data)?;
        w.flush()?;
        Ok(())
    }

    pub fn resize(&self, cols: u16, rows: u16) -> AppResult<()> {
        let m = self.master.lock().unwrap();
        m.resize(PtySize {
            rows: rows.clamp(8, 200),
            cols: cols.clamp(20, 400),
            pixel_width: 0,
            pixel_height: 0,
        })
        .map_err(|e| AppError::Internal(format!("PTY 调整尺寸失败: {e}")))
    }

    pub fn kill(&self) {
        let _ = self.child.lock().unwrap().kill();
    }
}

pub struct PtyManager {
    sessions: Mutex<HashMap<String, Arc<PtyHandle>>>,
}

impl Default for PtyManager {
    fn default() -> Self {
        Self::new()
    }
}

impl PtyManager {
    pub fn new() -> Self {
        Self {
            sessions: Mutex::new(HashMap::new()),
        }
    }

    pub fn spawn(
        &self,
        cols: u16,
        rows: u16,
        cwd: Option<&str>,
    ) -> AppResult<(Arc<PtyHandle>, mpsc::UnboundedReceiver<String>)> {
        {
            let map = self.sessions.lock().unwrap();
            if map.len() >= MAX_PTY_SESSIONS {
                return Err(AppError::TooManyRequests(format!(
                    "终端会话已达上限 ({MAX_PTY_SESSIONS})"
                )));
            }
        }

        let pty_system = native_pty_system();
        let pair = pty_system
            .openpty(PtySize {
                rows: rows.clamp(8, 200),
                cols: cols.clamp(20, 400),
                pixel_width: 0,
                pixel_height: 0,
            })
            .map_err(|e| AppError::Internal(format!("创建 PTY 失败: {e}")))?;

        let shell = detect_shell();
        let mut cmd = CommandBuilder::new(shell);
        #[cfg(unix)]
        cmd.arg("-i");
        cmd.env("TERM", "xterm-256color");
        cmd.env("COLORTERM", "truecolor");
        if std::env::var("LANG").is_err() {
            cmd.env("LANG", "C.UTF-8");
        }
        cmd.env_remove("PYTHONPATH");

        if let Some(dir) = pick_cwd(cwd) {
            cmd.cwd(dir);
        }

        let child = pair
            .slave
            .spawn_command(cmd)
            .map_err(|e| AppError::Internal(format!("启动 Shell 失败: {e}")))?;
        drop(pair.slave);

        let mut reader = pair
            .master
            .try_clone_reader()
            .map_err(|e| AppError::Internal(format!("读取 PTY 失败: {e}")))?;
        let writer = pair
            .master
            .take_writer()
            .map_err(|e| AppError::Internal(format!("写入 PTY 失败: {e}")))?;

        let id = edgepanel_core::security::random_token(12);
        let handle = Arc::new(PtyHandle {
            id: id.clone(),
            writer: Mutex::new(writer),
            master: Mutex::new(pair.master),
            child: Mutex::new(child),
        });

        self.sessions.lock().unwrap().insert(id, handle.clone());

        let (tx, rx) = mpsc::unbounded_channel::<String>();
        // Dedicated blocking reader thread per active PTY session (max 6).
        std::thread::spawn(move || {
            let mut buf = [0u8; 4096];
            let mut carry: Vec<u8> = Vec::new();
            loop {
                match reader.read(&mut buf) {
                    Ok(0) => break,
                    Ok(n) => {
                        carry.extend_from_slice(&buf[..n]);
                        let valid_len = match std::str::from_utf8(&carry) {
                            Ok(_) => carry.len(),
                            Err(e) => e.valid_up_to(),
                        };
                        if valid_len > 0 {
                            let s = String::from_utf8_lossy(&carry[..valid_len]).into_owned();
                            if tx.send(s).is_err() {
                                break;
                            }
                            carry.drain(..valid_len);
                        } else if carry.len() >= 4 {
                            // Flush invalid byte sequence to avoid stalling.
                            let s = String::from_utf8_lossy(&carry).into_owned();
                            if tx.send(s).is_err() {
                                break;
                            }
                            carry.clear();
                        }
                    }
                    Err(_) => break,
                }
            }
            if !carry.is_empty() {
                let _ = tx.send(String::from_utf8_lossy(&carry).into_owned());
            }
        });

        Ok((handle, rx))
    }

    pub fn get(&self, id: &str) -> Option<Arc<PtyHandle>> {
        self.sessions.lock().unwrap().get(id).cloned()
    }

    pub fn close(&self, id: &str) {
        if let Some(h) = self.sessions.lock().unwrap().remove(id) {
            h.kill();
        }
    }
}

fn detect_shell() -> String {
    #[cfg(unix)]
    {
        for p in ["/usr/bin/bash", "/bin/bash", "/bin/sh"] {
            if std::path::Path::new(p).exists() {
                return p.to_string();
            }
        }
        "/bin/sh".to_string()
    }
    #[cfg(not(unix))]
    {
        std::env::var("COMSPEC").unwrap_or_else(|_| "cmd.exe".to_string())
    }
}

fn pick_cwd(requested: Option<&str>) -> Option<String> {
    if let Some(raw) = requested
        && let Some(clean) = validate_abs_path(raw)
        && std::path::Path::new(&clean).is_dir()
    {
        return Some(clean);
    }
    for cand in ["/opt/edgepanel/wwwroot", "/root", "/"] {
        if std::path::Path::new(cand).is_dir() {
            return Some(cand.to_string());
        }
    }
    None
}
