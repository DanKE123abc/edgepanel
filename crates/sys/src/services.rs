use serde::Serialize;
#[cfg(unix)]
use std::process::Command;

#[derive(Debug, Clone, Serialize)]
pub struct ServiceUnit {
    pub unit: String,
    pub load: String,
    pub active: String,
    pub sub: String,
    pub description: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct SshInfo {
    pub port: u16,
    pub active: bool,
    pub root_login: String,
    pub password_auth: String,
    pub pubkey_auth: String,
}

pub fn list_services() -> Vec<ServiceUnit> {
    #[cfg(unix)]
    {
        let out = Command::new("systemctl")
            .args([
                "list-units",
                "--type=service",
                "--all",
                "--no-pager",
                "--no-legend",
                "--plain",
            ])
            .output();
        let Ok(out) = out else {
            return Vec::new();
        };
        let txt = String::from_utf8_lossy(&out.stdout);
        let mut units = Vec::new();
        for line in txt.lines() {
            let mut it = line.splitn(5, |c: char| c.is_whitespace());
            let (Some(unit), Some(load), Some(active), Some(sub)) =
                (it.next(), it.next(), it.next(), it.next())
            else {
                continue;
            };
            let desc = it.next().unwrap_or("").trim().to_string();
            units.push(ServiceUnit {
                unit: unit.to_string(),
                load: load.to_string(),
                active: active.to_string(),
                sub: sub.to_string(),
                description: desc,
            });
        }
        units
    }
    #[cfg(not(unix))]
    {
        Vec::new()
    }
}

pub fn is_valid_unit_name(unit: &str) -> bool {
    !unit.is_empty()
        && unit.len() <= 128
        && unit
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'@'))
}

pub fn control_service(unit: &str, action: &str) -> Result<String, String> {
    if !is_valid_unit_name(unit) {
        return Err("非法的服务名".into());
    }
    let verb = match action {
        "start" | "stop" | "restart" | "reload" | "enable" | "disable" => action,
        _ => return Err("不支持的操作".into()),
    };
    #[cfg(unix)]
    {
        let out = Command::new("systemctl")
            .args([verb, unit])
            .output()
            .map_err(|e| e.to_string())?;
        if out.status.success() {
            Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
        } else {
            Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
        }
    }
    #[cfg(not(unix))]
    {
        let _ = verb;
        Err("当前平台不支持 systemctl".into())
    }
}

pub fn read_journal(unit: Option<&str>, lines: usize) -> String {
    #[cfg(unix)]
    {
        let n = lines.clamp(10, 1000).to_string();
        let mut cmd = Command::new("journalctl");
        cmd.args(["-n", &n, "--no-pager"]);
        if let Some(u) = unit.filter(|u| !u.is_empty() && is_valid_unit_name(u)) {
            cmd.args(["-u", u]);
        }
        match cmd.output() {
            Ok(o) => String::from_utf8_lossy(&o.stdout).to_string(),
            Err(e) => format!("读取 journal 失败: {e}"),
        }
    }
    #[cfg(not(unix))]
    {
        let _ = (unit, lines);
        "当前平台不支持 journalctl".to_string()
    }
}

pub fn read_ssh_info() -> SshInfo {
    let mut info = SshInfo {
        port: 22,
        active: false,
        root_login: "default".into(),
        password_auth: "default".into(),
        pubkey_auth: "default".into(),
    };
    if let Ok(conf) = std::fs::read_to_string("/etc/ssh/sshd_config") {
        for line in conf.lines() {
            let trimmed = line.trim();
            if trimmed.starts_with('#') {
                continue;
            }
            let mut it = trimmed.split_whitespace();
            let (Some(k), Some(v)) = (it.next(), it.next()) else {
                continue;
            };
            match k.to_lowercase().as_str() {
                "port" => {
                    if let Ok(p) = v.parse::<u16>() {
                        info.port = p;
                    }
                }
                "permitrootlogin" => info.root_login = v.to_string(),
                "passwordauthentication" => info.password_auth = v.to_string(),
                "pubkeyauthentication" => info.pubkey_auth = v.to_string(),
                _ => {}
            }
        }
    }
    #[cfg(unix)]
    {
        info.active = Command::new("systemctl")
            .args(["is-active", "--quiet", "ssh.socket"])
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
            || Command::new("systemctl")
                .args(["is-active", "--quiet", "ssh"])
                .status()
                .map(|s| s.success())
                .unwrap_or(false);
    }
    info
}

pub fn update_ssh_config(
    port: Option<u16>,
    root_login: Option<bool>,
    password_auth: Option<bool>,
    pubkey_auth: Option<bool>,
) -> Result<(), String> {
    #[cfg(unix)]
    {
        let conf_path = "/etc/ssh/sshd_config";
        let content = std::fs::read_to_string(conf_path).map_err(|e| e.to_string())?;
        let mut updates: Vec<(&str, String)> = Vec::new();
        if let Some(p) = port {
            if p == 0 {
                return Err("无效 SSH 端口".into());
            }
            updates.push(("Port", p.to_string()));
        }
        if let Some(v) = root_login {
            updates.push(("PermitRootLogin", if v { "yes" } else { "no" }.into()));
        }
        if let Some(v) = password_auth {
            updates.push(("PasswordAuthentication", if v { "yes" } else { "no" }.into()));
        }
        if let Some(v) = pubkey_auth {
            updates.push(("PubkeyAuthentication", if v { "yes" } else { "no" }.into()));
        }
        if updates.is_empty() {
            return Ok(());
        }

        let mut lines: Vec<String> = content.lines().map(|s| s.to_string()).collect();
        for (key, val) in &updates {
            let key_lower = key.to_lowercase();
            let mut found = false;
            for line in &mut lines {
                let t = line.trim();
                let bare = t.trim_start_matches('#').trim();
                if let Some(first) = bare.split_whitespace().next()
                    && first.to_lowercase() == key_lower
                {
                    if !t.starts_with('#') || !found {
                        *line = format!("{key} {val}");
                        found = true;
                        break;
                    }
                }
            }
            if !found {
                lines.push(format!("{key} {val}"));
            }
        }
        let next = lines.join("\n") + "\n";
        let backup = "/etc/ssh/sshd_config.ep_bak";
        let _ = std::fs::copy(conf_path, backup);
        std::fs::write(conf_path, next).map_err(|e| e.to_string())?;

        // Validate syntax before reloading sshd
        let check = Command::new("sshd").arg("-t").output().map_err(|e| e.to_string())?;
        if !check.status.success() {
            let _ = std::fs::copy(backup, conf_path);
            let _ = std::fs::remove_file(backup);
            return Err(format!(
                "sshd 配置校验失败，已回滚: {}",
                String::from_utf8_lossy(&check.stderr).trim()
            ));
        }
        let _ = std::fs::remove_file(backup);
        let _ = Command::new("systemctl").args(["reload-or-restart", "ssh"]).status();
        Ok(())
    }
    #[cfg(not(unix))]
    {
        let _ = (port, root_login, password_auth, pubkey_auth);
        Err("当前平台不支持修改 SSH 配置".into())
    }
}

pub fn set_ssh_active(active: bool) -> Result<(), String> {
    #[cfg(unix)]
    {
        let action = if active { "start" } else { "stop" };
        let _ = Command::new("systemctl").args([action, "ssh.socket"]).status();
        let _ = Command::new("systemctl").args([action, "ssh"]).status();
        Ok(())
    }
    #[cfg(not(unix))]
    {
        let _ = active;
        Err("当前平台不支持控制 SSH 服务".into())
    }
}
