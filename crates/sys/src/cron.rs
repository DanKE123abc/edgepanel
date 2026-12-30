use edgepanel_store::CrontabJob;

/// Build a standard 5-field cron schedule expression from panel job fields.
pub fn schedule_expr(job: &CrontabJob) -> String {
    let m = job.where_minute.clamp(0, 59);
    let h = job.where_hour.clamp(0, 23);
    let w = job.where1.trim();
    match job.cron_type.as_str() {
        "minute-n" => format!("*/{} * * * *", w.parse::<i64>().unwrap_or(5).clamp(1, 59)),
        "hour" => format!("{m} * * * *"),
        "hour-n" => format!("{m} */{} * * *", w.parse::<i64>().unwrap_or(1).clamp(1, 23)),
        "day" => format!("{m} {h} * * *"),
        "day-n" => format!("{m} {h} */{} * *", w.parse::<i64>().unwrap_or(1).clamp(1, 31)),
        "week" => format!("{m} {h} * * {}", w.parse::<i64>().unwrap_or(0).clamp(0, 6)),
        "month" => format!("{m} {h} {} * *", w.parse::<i64>().unwrap_or(1).clamp(1, 31)),
        _ => format!("{m} {h} * * *"),
    }
}

pub fn safe_echo(job: &CrontabJob) -> String {
    job.echo
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
        .collect()
}

fn sh_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

/// Build POSIX shell body for any supported crontab job type.
pub fn job_script_body(job: &CrontabJob) -> String {
    let target = if !job.sname.trim().is_empty() {
        job.sname.trim()
    } else {
        job.sbody.trim()
    };
    let keep = job.save.clamp(1, 365);
    match job.stype.as_str() {
        "toUrl" => format!(
            "curl -fsS --max-time 30 {}\n",
            sh_quote(job.url_address.trim())
        ),
        "rememory" => {
            "sync\n[ -w /proc/sys/vm/drop_caches ] && echo 3 > /proc/sys/vm/drop_caches\necho \"Memory caches dropped at $(date)\"\n".to_string()
        }
        "backupSite" => {
            let src = if target.is_empty() || target == "ALL" {
                "/opt/edgepanel/wwwroot"
            } else {
                target
            };
            format!(
                "DEST=\"/opt/edgepanel/backup/site\"\nmkdir -p \"$DEST\"\nTS=$(date +%Y%m%d-%H%M%S)\nNAME=\"site_$(basename {})_$TS.tar.gz\"\ntar -czf \"$DEST/$NAME\" -C \"$(dirname {})\" \"$(basename {})\"\necho \"Backed up {} -> $DEST/$NAME\"\nls -1t \"$DEST\"/site_$(basename {})_*.tar.gz 2>/dev/null | tail -n +{} | xargs -r rm -f\n",
                sh_quote(src),
                sh_quote(src),
                sh_quote(src),
                sh_quote(src),
                sh_quote(src),
                keep + 1
            )
        }
        "backupDir" => {
            if target.is_empty() {
                "echo 'backupDir: target path is empty' >&2; exit 1\n".to_string()
            } else {
                format!(
                    "DEST=\"/opt/edgepanel/backup/path\"\nmkdir -p \"$DEST\"\nTS=$(date +%Y%m%d-%H%M%S)\nNAME=\"dir_$(basename {})_$TS.tar.gz\"\ntar -czf \"$DEST/$NAME\" -C \"$(dirname {})\" \"$(basename {})\"\necho \"Backed up {} -> $DEST/$NAME\"\nls -1t \"$DEST\"/dir_$(basename {})_*.tar.gz 2>/dev/null | tail -n +{} | xargs -r rm -f\n",
                    sh_quote(target),
                    sh_quote(target),
                    sh_quote(target),
                    sh_quote(target),
                    sh_quote(target),
                    keep + 1
                )
            }
        }
        "logsCut" => {
            let log_dir = if target.is_empty() {
                "/opt/edgepanel/wwwlogs"
            } else {
                target
            };
            format!(
                "if [ -d {} ]; then\n  TS=$(date +%Y%m%d-%H%M%S)\n  for f in {}/*.log; do\n    [ -f \"$f\" ] || continue\n    [ -s \"$f\" ] || continue\n    cp \"$f\" \"${{f}}.$TS\"\n    : > \"$f\"\n    echo \"Rotated $f\"\n    ls -1t \"${{f}}\".* 2>/dev/null | tail -n +{} | xargs -r rm -f\n  done\nelse\n  echo \"Log directory not found: {}\"\nfi\n",
                sh_quote(log_dir),
                sh_quote(log_dir),
                keep + 1,
                sh_quote(log_dir)
            )
        }
        _ => format!("{}\n", job.sbody),
    }
}

/// Sync all enabled edgepanel crontab jobs to `/etc/cron.d/edgepanel`.
#[cfg(unix)]
pub fn sync_crontab(jobs: &[CrontabJob], log_dir: &std::path::Path) -> std::io::Result<()> {
    let mut content = String::from("# Managed by edgepanel. Do not edit manually.\nPATH=/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin\n");
    let cron_scripts_dir = log_dir.join("cron");
    std::fs::create_dir_all(&cron_scripts_dir)?;

    for job in jobs {
        if job.status != 1 {
            continue;
        }
        let expr = schedule_expr(job);
        let safe = safe_echo(job);
        if safe.is_empty() {
            continue;
        }
        let script_path = cron_scripts_dir.join(format!("{safe}.sh"));
        let log_path = cron_scripts_dir.join(format!("{safe}.log"));
        let body = format!("#!/bin/sh\n{}", job_script_body(job));
        std::fs::write(&script_path, body)?;
        let _ = std::process::Command::new("chmod")
            .args(["700", &script_path.to_string_lossy()])
            .status();
        content.push_str(&format!(
            "{expr} root /bin/sh '{}' >> '{}' 2>&1\n",
            script_path.to_string_lossy().replace('\'', "'\\''"),
            log_path.to_string_lossy().replace('\'', "'\\''"),
        ));
    }

    let tmp = "/etc/cron.d/.edgepanel.tmp";
    if std::path::Path::new("/etc/cron.d").is_dir() {
        std::fs::write(tmp, content)?;
        let _ = std::process::Command::new("chmod").args(["644", tmp]).status();
        std::fs::rename(tmp, "/etc/cron.d/edgepanel")?;
    }
    Ok(())
}

#[cfg(not(unix))]
pub fn sync_crontab(_jobs: &[CrontabJob], _log_dir: &std::path::Path) -> std::io::Result<()> {
    Ok(())
}
