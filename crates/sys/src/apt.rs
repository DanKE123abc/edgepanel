use serde::{Deserialize, Serialize};
#[cfg(unix)]
use std::process::Command;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AptPackage {
    pub name: String,
    pub version: String,
    pub description: String,
    pub installed: bool,
}

pub fn is_valid_pkg_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 128
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'+'))
}

#[cfg(unix)]
fn is_pkg_installed(pkg: &str) -> bool {
    Command::new("dpkg-query")
        .args(["-W", "-f=${Status}", pkg])
        .output()
        .map(|o| o.status.success() && String::from_utf8_lossy(&o.stdout).contains("install ok installed"))
        .unwrap_or(false)
}

pub fn list_installed_apt(query: &str, limit: usize) -> Vec<AptPackage> {
    #[cfg(unix)]
    {
        let q = query.trim().to_lowercase();
        let out = Command::new("dpkg-query")
            .args(["-W", "-f=${Package}\t${Version}\t${Status}\t${binary:Summary}\n"])
            .output();
        let Ok(out) = out else {
            return Vec::new();
        };
        let txt = String::from_utf8_lossy(&out.stdout);
        let mut items = Vec::new();
        for line in txt.lines() {
            let mut cols = line.splitn(4, '\t');
            let (Some(name), Some(version), Some(status), desc) =
                (cols.next(), cols.next(), cols.next(), cols.next().unwrap_or(""))
            else {
                continue;
            };
            if !status.contains("install ok installed") {
                continue;
            }
            if !q.is_empty() && !name.to_lowercase().contains(&q) && !desc.to_lowercase().contains(&q) {
                continue;
            }
            items.push(AptPackage {
                name: name.to_string(),
                version: version.to_string(),
                description: desc.to_string(),
                installed: true,
            });
            if items.len() >= limit {
                break;
            }
        }
        items
    }
    #[cfg(not(unix))]
    {
        let _ = (query, limit);
        Vec::new()
    }
}

pub fn search_apt(query: &str, limit: usize) -> Vec<AptPackage> {
    #[cfg(unix)]
    {
        let q = query.trim();
        if q.is_empty() {
            return list_installed_apt("", limit);
        }
        let out = Command::new("apt-cache").args(["search", q]).output();
        let Ok(out) = out else {
            return Vec::new();
        };
        let txt = String::from_utf8_lossy(&out.stdout);
        let mut items = Vec::new();
        for line in txt.lines().take(limit) {
            if let Some((name, desc)) = line.split_once(" - ") {
                let name = name.trim();
                items.push(AptPackage {
                    name: name.to_string(),
                    version: String::new(),
                    description: desc.trim().to_string(),
                    installed: is_pkg_installed(name),
                });
            }
        }
        items
    }
    #[cfg(not(unix))]
    {
        let _ = (query, limit);
        Vec::new()
    }
}
