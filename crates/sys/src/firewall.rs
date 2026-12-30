use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
pub struct FirewallStatus {
    pub backend: String,
    pub active: bool,
    pub raw: String,
}

pub fn validate_port_spec(spec: &str) -> Option<String> {
    let s = spec.trim();
    if s.is_empty() {
        return None;
    }
    if let Some((a, b)) = s.split_once(':') {
        let p1: u16 = a.parse().ok()?;
        let p2: u16 = b.parse().ok()?;
        if p1 > 0 && p2 >= p1 {
            return Some(format!("{p1}:{p2}"));
        }
        return None;
    }
    let p: u16 = s.parse().ok()?;
    if p > 0 { Some(p.to_string()) } else { None }
}

pub fn validate_protocol(proto: &str) -> &'static str {
    match proto.trim().to_lowercase().as_str() {
        "udp" => "udp",
        "tcp/udp" | "both" => "tcp/udp",
        _ => "tcp",
    }
}

pub fn status() -> FirewallStatus {
    #[cfg(unix)]
    {
        if let Ok(o) = std::process::Command::new("ufw").arg("status").output()
            && o.status.success()
        {
            let txt = String::from_utf8_lossy(&o.stdout).to_string();
            let active = txt.contains("Status: active");
            return FirewallStatus {
                backend: "ufw".into(),
                active,
                raw: txt,
            };
        }
        if let Ok(o) = std::process::Command::new("nft")
            .args(["list", "ruleset"])
            .output()
            && o.status.success()
        {
            let txt = String::from_utf8_lossy(&o.stdout).to_string();
            return FirewallStatus {
                backend: "nftables".into(),
                active: !txt.trim().is_empty(),
                raw: txt,
            };
        }
    }
    FirewallStatus {
        backend: "none".into(),
        active: false,
        raw: "未检测到活跃防火墙（ufw/nftables）".into(),
    }
}

pub fn ping_blocked() -> bool {
    std::fs::read_to_string("/proc/sys/net/ipv4/icmp_echo_ignore_all")
        .ok()
        .map(|s| s.trim() == "1")
        .unwrap_or(false)
}

pub fn set_ping_blocked(block: bool) -> Result<(), String> {
    #[cfg(unix)]
    {
        std::fs::write(
            "/proc/sys/net/ipv4/icmp_echo_ignore_all",
            if block { "1\n" } else { "0\n" },
        )
        .map_err(|e| format!("设置禁 Ping 失败: {e}"))?;
    }
    #[cfg(not(unix))]
    {
        let _ = block;
    }
    Ok(())
}

pub fn set_firewall_active(enable: bool) -> Result<(), String> {
    #[cfg(unix)]
    {
        let args: &[&str] = if enable { &["--force", "enable"] } else { &["disable"] };
        let out = std::process::Command::new("ufw")
            .args(args)
            .output()
            .map_err(|e| format!("无法执行 ufw: {e}"))?;
        if !out.status.success() {
            return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
        }
    }
    #[cfg(not(unix))]
    {
        let _ = enable;
    }
    Ok(())
}

pub fn apply_ufw_rule(port: &str, protocol: &str, allow: bool) -> Result<(), String> {
    #[cfg(unix)]
    {
        let Ok(check) = std::process::Command::new("which").arg("ufw").output() else {
            return Ok(());
        };
        if !check.status.success() {
            return Ok(());
        }
        let protos: &[&str] = match protocol {
            "udp" => &["udp"],
            "tcp/udp" => &["tcp", "udp"],
            _ => &["tcp"],
        };
        for p in protos {
            let spec = format!("{port}/{p}");
            let args = if allow {
                vec!["allow", &spec]
            } else {
                vec!["delete", "allow", &spec]
            };
            let out = std::process::Command::new("ufw")
                .args(args)
                .output()
                .map_err(|e| e.to_string())?;
            if !out.status.success() {
                return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
            }
        }
    }
    #[cfg(not(unix))]
    {
        let _ = (port, protocol, allow);
    }
    Ok(())
}
