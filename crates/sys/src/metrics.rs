use std::sync::Mutex;
use std::time::Instant;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiskMount {
    pub mount: String,
    pub fs_type: String,
    pub used: u64,
    pub total: u64,
    pub avail: u64,
    pub inodes_total: u64,
    pub inodes_used: u64,
    pub inodes_avail: u64,
    pub inode_pct: u8,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SystemSnapshot {
    pub host: String,
    pub os: String,
    pub arch: String,
    pub ip: Option<String>,
    pub uptime: u64,
    pub cpu: Option<f64>,
    pub cpu_model: String,
    pub cpu_per_core: Vec<f64>,
    pub cores: usize,
    pub temperature: Option<f64>,
    pub memory: [u64; 2],
    pub swap: [u64; 2],
    pub disk: [u64; 2],
    pub mounts: Vec<DiskMount>,
    pub down: Option<u64>,
    pub up: Option<u64>,
    pub total_down: u64,
    pub total_up: u64,
    pub load: [f64; 3],
    pub disk_name: String,
    pub disk_read_bps: Option<u64>,
    pub disk_write_bps: Option<u64>,
    pub disk_iops: Option<u64>,
    pub disk_read_count_delta: u64,
    pub disk_write_count_delta: u64,
    pub disk_time_ms: Option<u64>,
    pub iface: String,
    pub timestamp: i64,
}

#[derive(Default)]
struct PrevCounters {
    at: Option<Instant>,
    cpu_total: u64,
    cpu_idle: u64,
    core_stats: Vec<(u64, u64)>,
    last_iface: String,
    net_rx: u64,
    net_tx: u64,
    last_disk: String,
    disk_r: u64,
    disk_w: u64,
    disk_rc: u64,
    disk_wc: u64,
    disk_ms: u64,
}

pub struct MetricsSampler {
    prev: Mutex<PrevCounters>,
}

impl Default for MetricsSampler {
    fn default() -> Self {
        Self::new()
    }
}

impl MetricsSampler {
    pub fn new() -> Self {
        Self {
            prev: Mutex::new(PrevCounters::default()),
        }
    }

    pub fn sample(&self) -> SystemSnapshot {
        self.sample_full(None, None, false)
    }

    pub fn sample_iface(&self, preferred: Option<&str>) -> SystemSnapshot {
        self.sample_full(preferred, None, false)
    }

    pub fn sample_full(
        &self,
        preferred_iface: Option<&str>,
        preferred_disk: Option<&str>,
        exclude_virtual_net: bool,
    ) -> SystemSnapshot {
        let now = Instant::now();
        let ((cpu_total, cpu_idle), core_stats) = read_cpu_stat_all();
        let (iface, net_rx, net_tx) = read_net_dev(preferred_iface, exclude_virtual_net);
        let (disk_name, disk_r, disk_w, disk_rc, disk_wc, disk_ms) = read_disk_stats(preferred_disk);
        let memory = read_meminfo();
        let mounts = read_mounts();
        let disk = mounts
            .iter()
            .find(|m| m.mount == "/")
            .map(|m| [m.used, m.total])
            .unwrap_or_else(read_root_disk);
        let load = read_loadavg();
        let uptime = read_uptime();
        let temperature = read_temp();
        let host = read_hostname();
        let os = read_os_name();
        let cpu_model = read_cpu_model();
        let cores = std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(1)
            .max(core_stats.len().max(1));
        let ip = read_primary_ip(&iface);

        let mut prev = self.prev.lock().unwrap();
        let same_iface = prev.last_iface == iface;
        let same_disk = prev.last_disk == disk_name;
        let (cpu, cpu_per_core, down, up, dr, dw, iops, rc_d, wc_d, dt_ms) = if let Some(then) = prev.at {
            let dt = now.duration_since(then).as_secs_f64().max(0.05);
            let d_total = cpu_total.saturating_sub(prev.cpu_total);
            let d_idle = cpu_idle.saturating_sub(prev.cpu_idle);
            let cpu = if d_total > 0 {
                let pct = 100.0 * (1.0 - (d_idle as f64 / d_total as f64));
                Some((pct.clamp(0.0, 100.0) * 10.0).round() / 10.0)
            } else {
                None
            };
            let per_core: Vec<f64> = core_stats
                .iter()
                .enumerate()
                .map(|(i, &(ct, ci))| {
                    if let Some(&(pt, pi)) = prev.core_stats.get(i) {
                        let dtt = ct.saturating_sub(pt);
                        let dii = ci.saturating_sub(pi);
                        if dtt > 0 {
                            let pct = 100.0 * (1.0 - (dii as f64 / dtt as f64));
                            return (pct.clamp(0.0, 100.0) * 10.0).round() / 10.0;
                        }
                    }
                    0.0
                })
                .collect();
            let (down, up) = if same_iface {
                (
                    Some((net_rx.saturating_sub(prev.net_rx) as f64 / dt).round() as u64),
                    Some((net_tx.saturating_sub(prev.net_tx) as f64 / dt).round() as u64),
                )
            } else {
                (None, None)
            };
            let (dr, dw, iops, rc_d, wc_d, dt_ms) = if same_disk {
                let drc = disk_rc.saturating_sub(prev.disk_rc);
                let dwc = disk_wc.saturating_sub(prev.disk_wc);
                let dms = disk_ms.saturating_sub(prev.disk_ms);
                (
                    Some((disk_r.saturating_sub(prev.disk_r) as f64 / dt).round() as u64),
                    Some((disk_w.saturating_sub(prev.disk_w) as f64 / dt).round() as u64),
                    Some(((drc + dwc) as f64 / dt).round() as u64),
                    drc,
                    dwc,
                    Some((dms as f64 / dt).round() as u64),
                )
            } else {
                (None, None, None, 0, 0, None)
            };
            (cpu, per_core, down, up, dr, dw, iops, rc_d, wc_d, dt_ms)
        } else {
            (None, vec![0.0; core_stats.len()], None, None, None, None, None, 0, 0, None)
        };

        prev.at = Some(now);
        prev.cpu_total = cpu_total;
        prev.cpu_idle = cpu_idle;
        prev.core_stats = core_stats;
        prev.last_iface = iface.clone();
        prev.net_rx = net_rx;
        prev.net_tx = net_tx;
        prev.last_disk = disk_name.clone();
        prev.disk_r = disk_r;
        prev.disk_w = disk_w;
        prev.disk_rc = disk_rc;
        prev.disk_wc = disk_wc;
        prev.disk_ms = disk_ms;

        SystemSnapshot {
            host,
            os,
            arch: std::env::consts::ARCH.to_string(),
            ip,
            uptime,
            cpu,
            cpu_model,
            cpu_per_core,
            cores,
            temperature,
            memory: [memory.0, memory.1],
            swap: [memory.2, memory.3],
            disk,
            mounts,
            down,
            up,
            total_down: net_rx,
            total_up: net_tx,
            load,
            disk_name,
            disk_read_bps: dr,
            disk_write_bps: dw,
            disk_iops: iops,
            disk_read_count_delta: rc_d,
            disk_write_count_delta: wc_d,
            disk_time_ms: dt_ms,
            iface,
            timestamp: edgepanel_core::now_unix(),
        }
    }
}

fn read_cpu_stat_all() -> ((u64, u64), Vec<(u64, u64)>) {
    let Ok(s) = std::fs::read_to_string("/proc/stat") else {
        return ((0, 0), Vec::new());
    };
    let mut total = (0u64, 0u64);
    let mut cores = Vec::new();
    for line in s.lines() {
        let mut it = line.split_whitespace();
        let Some(key) = it.next() else { continue };
        let vals: Vec<u64> = it.filter_map(|v| v.parse().ok()).collect();
        if vals.len() < 4 {
            continue;
        }
        let sum: u64 = vals.iter().take(8).sum();
        let idle = vals[3] + vals.get(4).copied().unwrap_or(0);
        if key == "cpu" {
            total = (sum, idle);
        } else if let Some(rest) = key.strip_prefix("cpu")
            && !rest.is_empty()
            && rest.bytes().all(|b| b.is_ascii_digit())
        {
            cores.push((sum, idle));
        } else if !cores.is_empty() {
            break;
        }
    }
    (total, cores)
}

fn read_cpu_model() -> String {
    let Ok(s) = std::fs::read_to_string("/proc/cpuinfo") else {
        return String::new();
    };
    for prefix in ["model name", "Hardware", "Model", "Processor"] {
        for line in s.lines() {
            if let Some((k, v)) = line.split_once(':')
                && k.trim() == prefix
                && !v.trim().is_empty()
            {
                return v.trim().to_string();
            }
        }
    }
    String::new()
}

fn read_meminfo() -> (u64, u64, u64, u64) {
    let Ok(s) = std::fs::read_to_string("/proc/meminfo") else {
        return (0, 0, 0, 0);
    };
    let mut mem_total = 0u64;
    let mut mem_avail = 0u64;
    let mut swap_total = 0u64;
    let mut swap_free = 0u64;
    for line in s.lines() {
        let mut it = line.split_whitespace();
        let Some(key) = it.next() else { continue };
        let val = it.next().and_then(|v| v.parse::<u64>().ok()).unwrap_or(0) * 1024;
        match key {
            "MemTotal:" => mem_total = val,
            "MemAvailable:" => mem_avail = val,
            "SwapTotal:" => swap_total = val,
            "SwapFree:" => swap_free = val,
            _ => {}
        }
    }
    (
        mem_total.saturating_sub(mem_avail),
        mem_total,
        swap_total.saturating_sub(swap_free),
        swap_total,
    )
}

pub fn list_ifaces() -> Vec<String> {
    let Ok(s) = std::fs::read_to_string("/proc/net/dev") else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for line in s.lines().skip(2) {
        let Some((name_part, _)) = line.split_once(':') else {
            continue;
        };
        let name = name_part.trim();
        if name.is_empty() || name == "lo" {
            continue;
        }
        out.push(name.to_string());
    }
    out
}

fn is_virtual_iface(name: &str) -> bool {
    name == "lo"
        || name.starts_with("docker")
        || name.starts_with("veth")
        || name.starts_with("br-")
        || name.starts_with("virbr")
        || name.starts_with("tun")
        || name.starts_with("tap")
}

fn read_net_dev(preferred: Option<&str>, exclude_virtual: bool) -> (String, u64, u64) {
    let Ok(s) = std::fs::read_to_string("/proc/net/dev") else {
        return ("wlan0".into(), 0, 0);
    };
    let pref = preferred.map(str::trim).filter(|s| !s.is_empty());
    let mut best: Option<(String, u64, u64)> = None;
    let mut default_hit: Option<(String, u64, u64)> = None;
    for line in s.lines().skip(2) {
        let Some((name_part, rest)) = line.split_once(':') else {
            continue;
        };
        let name = name_part.trim();
        if name == "lo" || (exclude_virtual && is_virtual_iface(name)) {
            continue;
        }
        let cols: Vec<u64> = rest.split_whitespace().filter_map(|v| v.parse().ok()).collect();
        if cols.len() < 9 {
            continue;
        }
        let rx = cols[0];
        let tx = cols[8];
        if pref == Some(name) {
            return (name.to_string(), rx, tx);
        }
        if default_hit.is_none() && (name == "wlan0" || name.starts_with("eth") || name.starts_with("en")) {
            default_hit = Some((name.to_string(), rx, tx));
        }
        if best.is_none() {
            best = Some((name.to_string(), rx, tx));
        }
    }
    default_hit.or(best).unwrap_or_else(|| ("lo".into(), 0, 0))
}

fn is_whole_disk(dev: &str) -> bool {
    dev == "mmcblk0"
        || dev == "mmcblk1"
        || dev == "sda"
        || dev == "sdb"
        || dev == "sdc"
        || dev == "vda"
        || dev == "vdb"
        || dev == "xvda"
        || (dev.starts_with("nvme") && dev.ends_with("n1"))
}

pub fn list_disks() -> Vec<String> {
    let Ok(s) = std::fs::read_to_string("/proc/diskstats") else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for line in s.lines() {
        let cols: Vec<&str> = line.split_whitespace().collect();
        if cols.len() < 14 {
            continue;
        }
        if is_whole_disk(cols[2]) {
            out.push(cols[2].to_string());
        }
    }
    out
}

fn read_disk_stats(preferred: Option<&str>) -> (String, u64, u64, u64, u64, u64) {
    let Ok(s) = std::fs::read_to_string("/proc/diskstats") else {
        return (String::new(), 0, 0, 0, 0, 0);
    };
    let pref = preferred.map(str::trim).filter(|s| !s.is_empty());
    let mut first_disk: Option<(String, u64, u64, u64, u64, u64)> = None;
    let mut total_r = 0u64;
    let mut total_w = 0u64;
    let mut total_rc = 0u64;
    let mut total_wc = 0u64;
    let mut total_ms = 0u64;
    for line in s.lines() {
        let cols: Vec<&str> = line.split_whitespace().collect();
        if cols.len() < 14 {
            continue;
        }
        let dev = cols[2];
        if !is_whole_disk(dev) {
            continue;
        }
        let rc = cols[3].parse::<u64>().unwrap_or(0);
        let rs = cols[5].parse::<u64>().unwrap_or(0) * 512;
        let wc = cols[7].parse::<u64>().unwrap_or(0);
        let ws = cols[9].parse::<u64>().unwrap_or(0) * 512;
        let ms = cols[12].parse::<u64>().unwrap_or(0);
        if pref == Some(dev) {
            return (dev.to_string(), rs, ws, rc, wc, ms);
        }
        if first_disk.is_none() {
            first_disk = Some((dev.to_string(), rs, ws, rc, wc, ms));
        }
        total_r += rs;
        total_w += ws;
        total_rc += rc;
        total_wc += wc;
        total_ms += ms;
    }
    if pref.is_none() || pref == Some("ALL") {
        if let Some((name, ..)) = &first_disk {
            let label = if pref == Some("ALL") { "ALL".to_string() } else { name.clone() };
            return (label, total_r, total_w, total_rc, total_wc, total_ms);
        }
    }
    first_disk.unwrap_or_default()
}

#[cfg(unix)]
fn read_mounts() -> Vec<DiskMount> {
    use std::collections::{HashMap, HashSet};
    let mut inodes: HashMap<String, (u64, u64, u64, u8)> = HashMap::new();
    if let Ok(o) = std::process::Command::new("df").args(["-iP"]).output()
        && o.status.success()
    {
        for line in String::from_utf8_lossy(&o.stdout).lines().skip(1) {
            let cols: Vec<&str> = line.split_whitespace().collect();
            if cols.len() >= 6 {
                let it = cols[1].parse::<u64>().unwrap_or(0);
                let iu = cols[2].parse::<u64>().unwrap_or(0);
                let ia = cols[3].parse::<u64>().unwrap_or(0);
                let ip = cols[4].trim_end_matches('%').parse::<u8>().unwrap_or(0);
                inodes.insert(cols[5].to_string(), (it, iu, ia, ip));
            }
        }
    }
    let mut out = Vec::new();
    let mut seen_mount = HashSet::new();
    if let Ok(o) = std::process::Command::new("df").args(["-B1", "-PT"]).output()
        && o.status.success()
    {
        for line in String::from_utf8_lossy(&o.stdout).lines().skip(1) {
            let cols: Vec<&str> = line.split_whitespace().collect();
            if cols.len() < 7 {
                continue;
            }
            let fs_type = cols[1];
            let mount = cols[6];
            if matches!(
                fs_type,
                "tmpfs" | "devtmpfs" | "squashfs" | "overlay" | "proc" | "sysfs" | "cgroup" | "cgroup2" | "nsfs" | "ramfs" | "efivarfs"
            ) {
                continue;
            }
            if mount.starts_with("/snap") || mount.starts_with("/var/lib/docker") {
                continue;
            }
            let total = cols[2].parse::<u64>().unwrap_or(0);
            if total == 0 || !seen_mount.insert(mount.to_string()) {
                continue;
            }
            let used = cols[3].parse::<u64>().unwrap_or(0);
            let avail = cols[4].parse::<u64>().unwrap_or(0);
            let (it, iu, ia, ip) = inodes.get(mount).copied().unwrap_or((0, 0, 0, 0));
            out.push(DiskMount {
                mount: mount.to_string(),
                fs_type: fs_type.to_string(),
                used,
                total,
                avail,
                inodes_total: it,
                inodes_used: iu,
                inodes_avail: ia,
                inode_pct: ip,
            });
        }
    }
    out
}

#[cfg(not(unix))]
fn read_mounts() -> Vec<DiskMount> {
    Vec::new()
}

fn read_loadavg() -> [f64; 3] {
    let Ok(s) = std::fs::read_to_string("/proc/loadavg") else {
        return [0.0; 3];
    };
    let mut it = s.split_whitespace().filter_map(|v| v.parse::<f64>().ok());
    [
        it.next().unwrap_or(0.0),
        it.next().unwrap_or(0.0),
        it.next().unwrap_or(0.0),
    ]
}

fn read_uptime() -> u64 {
    std::fs::read_to_string("/proc/uptime")
        .ok()
        .and_then(|s| s.split_whitespace().next()?.parse::<f64>().ok())
        .map(|v| v as u64)
        .unwrap_or(0)
}

fn read_temp() -> Option<f64> {
    std::fs::read_to_string("/sys/class/thermal/thermal_zone0/temp")
        .ok()
        .and_then(|s| s.trim().parse::<f64>().ok())
        .map(|v| ((v / 100.0).round()) / 10.0)
}

fn read_hostname() -> String {
    std::fs::read_to_string("/etc/hostname")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .or_else(|| std::env::var("HOSTNAME").ok())
        .or_else(|| std::env::var("COMPUTERNAME").ok())
        .unwrap_or_else(|| "localhost".to_string())
}

fn read_os_name() -> String {
    if let Ok(s) = std::fs::read_to_string("/etc/os-release") {
        for line in s.lines() {
            if let Some(val) = line.strip_prefix("PRETTY_NAME=") {
                return val.trim_matches('"').to_string();
            }
        }
    }
    std::env::consts::OS.to_string()
}

#[cfg(unix)]
fn read_root_disk() -> [u64; 2] {
    let out = std::process::Command::new("df")
        .args(["-B1", "--output=used,size", "/"])
        .output();
    if let Ok(o) = out
        && o.status.success()
    {
        let txt = String::from_utf8_lossy(&o.stdout);
        if let Some(line) = txt.lines().nth(1) {
            let mut it = line.split_whitespace().filter_map(|v| v.parse::<u64>().ok());
            if let (Some(used), Some(total)) = (it.next(), it.next()) {
                return [used, total];
            }
        }
    }
    [0, 0]
}

#[cfg(not(unix))]
fn read_root_disk() -> [u64; 2] {
    [0, 0]
}

#[cfg(unix)]
fn read_primary_ip(iface: &str) -> Option<String> {
    let out = std::process::Command::new("ip")
        .args(["-4", "-o", "addr", "show", "dev", iface])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let txt = String::from_utf8_lossy(&out.stdout);
    let idx = txt.find("inet ")?;
    let rest = &txt[idx + 5..];
    rest.split('/').next().map(|s| s.trim().to_string())
}

#[cfg(not(unix))]
fn read_primary_ip(_iface: &str) -> Option<String> {
    None
}
