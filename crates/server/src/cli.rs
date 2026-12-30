use std::io::{self, BufRead, IsTerminal, Write};
use std::path::Path;
use std::process::Command;

use edgepanel_core::Config;
use edgepanel_store::Store;

const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Handle CLI arguments. Returns `Ok(true)` if a CLI command ran (process should exit),
/// or `Ok(false)` if the HTTP/WebSocket server should start.
pub fn dispatch(args: &[String]) -> anyhow::Result<bool> {
    let interactive_bare =
        args.is_empty() && io::stdin().is_terminal() && io::stdout().is_terminal();

    let cmd = match args.first().map(|s| s.as_str()) {
        Some(c) => c,
        None if interactive_bare => "menu",
        None => return Ok(false),
    };

    match cmd {
        "serve" | "server" => return Ok(false),
        "version" | "-v" | "--version" => {
            println!("edgepanel {VERSION}");
        }
        "help" | "-h" | "--help" => {
            print_help();
        }
        "menu" => {
            maybe_sudo(&["menu".to_string()])?;
            cmd_menu()?;
        }
        "status" => {
            maybe_sudo(args)?;
            cmd_status()?;
        }
        "start" => {
            maybe_sudo(args)?;
            run_systemctl(&["start", "edgepanel.service"])?;
        }
        "stop" => {
            maybe_sudo(args)?;
            run_systemctl(&["stop", "edgepanel.service"])?;
        }
        "restart" => {
            maybe_sudo(args)?;
            run_systemctl(&["restart", "edgepanel.service"])?;
            println!("edgepanel 已重启");
        }
        "logs" => {
            maybe_sudo(args)?;
            cmd_logs(&args[1..])?;
        }
        "info" => {
            maybe_sudo(args)?;
            cmd_info()?;
        }
        "username" => {
            maybe_sudo(args)?;
            cmd_username(args.get(1).map(|s| s.as_str()))?;
        }
        "passwd" | "password" => {
            maybe_sudo(args)?;
            cmd_passwd(args.get(1).map(|s| s.as_str()))?;
        }
        "entry" => {
            maybe_sudo(args)?;
            cmd_entry(args.get(1).map(|s| s.as_str()))?;
        }
        "port" => {
            maybe_sudo(args)?;
            cmd_port(args.get(1).map(|s| s.as_str()))?;
        }
        "lan" => {
            maybe_sudo(args)?;
            cmd_lan(args.get(1).map(|s| s.as_str()))?;
        }
        "backup" => {
            maybe_sudo(args)?;
            cmd_backup()?;
        }
        other => {
            eprintln!("未知命令: {other}\n");
            print_help();
            std::process::exit(2);
        }
    }

    Ok(true)
}

#[cfg(unix)]
fn is_root() -> bool {
    Command::new("id")
        .arg("-u")
        .output()
        .ok()
        .is_some_and(|o| o.status.success() && String::from_utf8_lossy(&o.stdout).trim() == "0")
}

#[cfg(unix)]
fn maybe_sudo(args: &[String]) -> anyhow::Result<()> {
    use std::os::unix::process::CommandExt;

    if is_root() || std::env::var_os("EDGEPANEL_NO_SUDO").is_some() {
        return Ok(());
    }
    let exe = std::env::current_exe().unwrap_or_else(|_| Path::new("edgepanel").to_path_buf());
    let err = Command::new("sudo").arg(exe).args(args).exec();
    Err(anyhow::anyhow!("需要 root 权限，自动调用 sudo 失败: {err}"))
}

#[cfg(not(unix))]
fn maybe_sudo(_args: &[String]) -> anyhow::Result<()> {
    Ok(())
}

fn print_help() {
    println!(
        "\
edgepanel {VERSION} - 轻量 Linux 管理面板 CLI

用法: edgepanel [命令] [参数]

服务管理:
  serve                       启动面板服务（systemd / 非交互环境默认执行）
  status                      查看服务状态、端口与内存占用
  start | stop | restart      启动 / 停止 / 重启面板服务
  logs [-n 行数]              查看服务日志（默认 40 行）
  lan <on|off|status>         开启 / 关闭 / 查看局域网监听

面板配置:
  info                        显示当前访问地址、用户名与安全入口
  username [新用户名]         查看或修改管理员用户名
  passwd [新密码|--random]    重置管理员密码（不传参数则交互输入）
  entry [路径|on|off|random]  管理安全入口路径
  port [端口号]               查看或修改监听端口（默认 18888）
  backup                      立即执行一次数据库备份

其他:
  menu                        打开交互式管理菜单（终端直接运行 edgepanel 默认进入）
  version                     显示版本号
  help                        显示此帮助信息

提示: 需要 root 权限的命令会自动调用 sudo（可通过 EDGEPANEL_NO_SUDO=1 关闭）。"
    );
}

fn open_store() -> anyhow::Result<(Config, Store)> {
    let config = Config::from_env();
    let store = Store::open(&config.panel_db, &config.system_db)?;
    Ok((config, store))
}

fn find_admin_user(store: &Store) -> anyhow::Result<edgepanel_store::User> {
    if let Some(user) = store.find_user_by_id(1)? {
        return Ok(user);
    }
    anyhow::bail!("未找到管理员用户（id=1），请先启动一次面板完成初始化");
}

fn detect_bind() -> (String, u16) {
    if let Ok(bind) = std::env::var("EDGEPANEL_BIND")
        && let Some((host, port_str)) = bind.rsplit_once(':')
        && let Ok(port) = port_str.parse::<u16>()
    {
        return (host.trim().to_string(), port);
    }
    for path in [
        "/etc/systemd/system/edgepanel.service.d/bind.conf",
        "/etc/systemd/system/edgepanel.service.d/port.conf",
        "/etc/systemd/system/edgepanel.service",
    ] {
        if let Ok(text) = std::fs::read_to_string(path) {
            for line in text.lines() {
                if let Some(idx) = line.find("EDGEPANEL_BIND=") {
                    let val = line[idx + "EDGEPANEL_BIND=".len()..].trim();
                    if let Some((host, port_str)) = val.rsplit_once(':')
                        && let Ok(port) = port_str.parse::<u16>()
                    {
                        return (host.trim().to_string(), port);
                    }
                }
            }
        }
    }
    ("127.0.0.1".to_string(), 18888)
}

fn is_lan_bind(host: &str) -> bool {
    host == "0.0.0.0" || host == "::" || host == "[::]"
}

fn write_bind(host: &str, port: u16) -> anyhow::Result<()> {
    let svc_dir = Path::new("/etc/systemd/system/edgepanel.service.d");
    std::fs::create_dir_all(svc_dir)?;
    let _ = std::fs::remove_file(svc_dir.join("port.conf"));
    std::fs::write(
        svc_dir.join("bind.conf"),
        format!("[Service]\nEnvironment=EDGEPANEL_BIND={host}:{port}\n"),
    )?;

    // Disable legacy socket proxy units if present to avoid EADDRINUSE conflicts
    for legacy in ["edgepanel-lan.socket", "edgepanel-lan.service"] {
        let _ = Command::new("systemctl")
            .args(["disable", "--now", legacy])
            .status();
        let _ = std::fs::remove_file(format!("/etc/systemd/system/{legacy}"));
    }

    run_systemctl(&["daemon-reload"])?;
    run_systemctl(&["restart", "edgepanel.service"])?;
    Ok(())
}

fn detect_lan_ip() -> String {
    if let Ok(out) = Command::new("hostname").arg("-I").output()
        && out.status.success()
    {
        let s = String::from_utf8_lossy(&out.stdout);
        if let Some(ip) = s.split_whitespace().next() {
            return ip.to_string();
        }
    }
    "127.0.0.1".to_string()
}

fn read_line(prompt: &str) -> anyhow::Result<String> {
    print!("{prompt}");
    io::stdout().flush()?;
    let mut line = String::new();
    io::stdin().lock().read_line(&mut line)?;
    Ok(line.trim().to_string())
}

fn run_systemctl(args: &[&str]) -> anyhow::Result<()> {
    let status = Command::new("systemctl").args(args).status()?;
    if !status.success() {
        anyhow::bail!("systemctl {} 执行失败", args.join(" "));
    }
    Ok(())
}

fn systemctl_output(args: &[&str]) -> Option<String> {
    let out = Command::new("systemctl").args(args).output().ok()?;
    let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if s.is_empty() { None } else { Some(s) }
}

fn service_active(unit: &str) -> bool {
    Command::new("systemctl")
        .args(["is-active", "--quiet", unit])
        .status()
        .is_ok_and(|s| s.success())
}

fn cmd_status() -> anyhow::Result<()> {
    let (host, port) = detect_bind();
    println!("edgepanel {VERSION}");
    println!("监听地址: {host}:{port}");

    for (label, unit) in [
        ("主服务", "edgepanel.service"),
        ("自动备份定时器", "edgepanel-backup.timer"),
    ] {
        let state = systemctl_output(&["is-active", unit]).unwrap_or_else(|| "unknown".into());
        println!("  {label} ({unit}): {state}");
    }
    println!(
        "  局域网/公网监听: {}",
        if is_lan_bind(&host) { "已开启" } else { "已关闭（仅本机）" }
    );

    if let Some(pid) = systemctl_output(&["show", "-p", "MainPID", "--value", "edgepanel.service"])
        && pid != "0"
    {
        let status_path = format!("/proc/{pid}/status");
        if let Ok(proc_status) = std::fs::read_to_string(status_path)
            && let Some(rss) = proc_status.lines().find(|l| l.starts_with("VmRSS:"))
        {
            println!("  PID: {pid}  |  {}", rss.trim());
        }
    }
    Ok(())
}

fn cmd_logs(args: &[String]) -> anyhow::Result<()> {
    let mut lines = "40".to_string();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "-n" | "--lines" => {
                if let Some(val) = args.get(i + 1) {
                    lines = val.clone();
                    i += 1;
                }
            }
            v if v.chars().all(|c| c.is_ascii_digit()) => {
                lines = v.to_string();
            }
            _ => {}
        }
        i += 1;
    }

    let status = Command::new("journalctl")
        .args(["-u", "edgepanel", "-n", &lines, "--no-pager"])
        .status()?;
    if !status.success() {
        anyhow::bail!("journalctl 执行失败");
    }
    Ok(())
}

fn cmd_info() -> anyhow::Result<()> {
    let (config, store) = open_store()?;
    let user = find_admin_user(&store)?;
    let (host, port) = detect_bind();
    let prefix = store.safe_prefix();
    let enabled = store
        .get_option_json("force_safe_path")
        .get("open")
        .and_then(|v| v.as_bool())
        .unwrap_or(true);
    let lan_ip = detect_lan_ip();
    let lan_on = is_lan_bind(&host);

    println!("========================================");
    println!("  edgepanel {VERSION}");
    println!("========================================");
    println!("本机地址: http://127.0.0.1:{port}{prefix}");
    if lan_on {
        println!("局域网地址: http://{lan_ip}:{port}{prefix} (已开启)");
    } else {
        println!("局域网监听: 未开启（可用 edgepanel lan on 开启）");
    }
    println!("管理员用户名: {}", user.name);
    println!(
        "安全入口: {} ({})",
        if prefix.is_empty() { "未设置" } else { &prefix },
        if enabled { "已启用" } else { "已关闭" }
    );
    println!("数据目录: {}", config.data_dir.display());
    println!("密码提示: 密码以 bcrypt 哈希存储，忘记请执行 edgepanel passwd");
    println!("========================================");
    Ok(())
}

fn cmd_username(arg: Option<&str>) -> anyhow::Result<()> {
    let (_config, store) = open_store()?;
    let user = find_admin_user(&store)?;

    let new_name = match arg {
        Some(name) => name.trim().to_string(),
        None => {
            println!("当前管理员用户名: {}", user.name);
            let input = read_line("请输入新用户名（留空取消）: ")?;
            if input.is_empty() {
                return Ok(());
            }
            input
        }
    };

    if new_name.len() < 3 {
        anyhow::bail!("用户名至少需要 3 个字符");
    }
    store.update_username(user.id, &new_name)?;
    let _ = store.write_log("面板设置", &format!("CLI 修改管理员用户名为: {new_name}"), user.id);
    println!("管理员用户名已更新为: {new_name}");
    if service_active("edgepanel.service") {
        run_systemctl(&["restart", "edgepanel.service"])?;
        println!("已重启 edgepanel 服务使会话生效");
    }
    Ok(())
}

fn cmd_passwd(arg: Option<&str>) -> anyhow::Result<()> {
    let (_config, store) = open_store()?;
    let user = find_admin_user(&store)?;

    let (new_pass, generated) = match arg {
        Some("--random") | Some("-r") => (edgepanel_core::security::random_token(8), true),
        Some(p) => (p.to_string(), false),
        None => {
            let input = read_line("请输入新密码（至少 6 位，留空自动生成随机密码）: ")?;
            if input.is_empty() {
                (edgepanel_core::security::random_token(8), true)
            } else {
                (input, false)
            }
        }
    };

    if new_pass.len() < 6 {
        anyhow::bail!("密码至少需要 6 个字符");
    }

    let hash = edgepanel_core::auth::hash_password(&new_pass)?;
    store.update_password(user.id, &hash)?;
    let _ = store.write_log("面板设置", "CLI 重置了管理员密码", user.id);

    println!("管理员 ({}) 密码已重置。", user.name);
    if generated {
        println!("新随机密码: {new_pass}");
    }
    if service_active("edgepanel.service") {
        run_systemctl(&["restart", "edgepanel.service"])?;
        println!("已重启 edgepanel 服务使旧会话失效");
    }
    Ok(())
}

fn cmd_entry(arg: Option<&str>) -> anyhow::Result<()> {
    let (_config, store) = open_store()?;
    let current_path = store.get_option_or("admin_path", "");
    let enabled = store
        .get_option_json("force_safe_path")
        .get("open")
        .and_then(|v| v.as_bool())
        .unwrap_or(true);

    let Some(action) = arg else {
        println!(
            "安全入口: {} ({})",
            if current_path.is_empty() {
                "未设置".to_string()
            } else {
                format!("/{}", current_path.trim_matches('/'))
            },
            if enabled { "已启用" } else { "已关闭" }
        );
        return Ok(());
    };

    match action {
        "off" | "disable" => {
            store.set_option("force_safe_path", r#"{"open":false}"#, "common")?;
            let _ = store.write_log("面板设置", "CLI 关闭了安全入口限制", 1);
            println!("安全入口已关闭");
        }
        "on" | "enable" => {
            if current_path.trim_matches('/').is_empty() {
                let entry = edgepanel_core::security::random_token(6);
                store.set_option("admin_path", &entry, "common")?;
                store.set_option("force_safe_path", r#"{"open":true}"#, "common")?;
                println!("安全入口已启用: /{entry}");
            } else {
                store.set_option("force_safe_path", r#"{"open":true}"#, "common")?;
                println!("安全入口已启用: /{}", current_path.trim_matches('/'));
            }
            let _ = store.write_log("面板设置", "CLI 开启了安全入口限制", 1);
        }
        "random" => {
            let entry = edgepanel_core::security::random_token(6);
            store.set_option("admin_path", &entry, "common")?;
            store.set_option("force_safe_path", r#"{"open":true}"#, "common")?;
            let _ = store.write_log("面板设置", "CLI 重新生成了安全入口", 1);
            println!("安全入口已更新为: /{entry}");
        }
        raw => {
            let clean = raw.trim().trim_matches('/');
            if clean.is_empty()
                || clean.contains('/')
                || clean.contains(' ')
                || !clean
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
            {
                anyhow::bail!("安全入口只能包含字母、数字、- 和 _，且不能包含斜杠");
            }
            store.set_option("admin_path", clean, "common")?;
            store.set_option("force_safe_path", r#"{"open":true}"#, "common")?;
            let _ = store.write_log("面板设置", &format!("CLI 修改安全入口为: /{clean}"), 1);
            println!("安全入口已更新为: /{clean}");
        }
    }
    Ok(())
}

fn cmd_port(arg: Option<&str>) -> anyhow::Result<()> {
    let (host, current) = detect_bind();
    let Some(raw) = arg else {
        println!("当前监听地址: {host}:{current}");
        return Ok(());
    };

    let port: u16 = raw
        .parse()
        .ok()
        .filter(|p| *p >= 1)
        .ok_or_else(|| anyhow::anyhow!("无效端口号: {raw}（应为 1-65535）"))?;

    write_bind(&host, port)?;

    println!("监听地址已修改为: {host}:{port}");
    println!("提示: 如启用了防火墙或云服务器安全组，请同步放行 TCP 端口 {port}");
    Ok(())
}

fn cmd_lan(arg: Option<&str>) -> anyhow::Result<()> {
    let (host, port) = detect_bind();
    match arg.unwrap_or("status") {
        "on" | "enable" => {
            write_bind("0.0.0.0", port)?;
            let ip = detect_lan_ip();
            println!("局域网/公网监听已开启: http://{ip}:{port}");
        }
        "off" | "disable" => {
            write_bind("127.0.0.1", port)?;
            println!("局域网/公网监听已关闭（仅保留 127.0.0.1:{port} 本机访问）");
        }
        "status" => {
            let state = if is_lan_bind(&host) { "已开启" } else { "已关闭" };
            println!("局域网/公网监听: {state} ({host}:{port})");
        }
        other => anyhow::bail!("未知参数: {other}（支持 on / off / status）"),
    }
    Ok(())
}

fn cmd_backup() -> anyhow::Result<()> {
    println!("正在执行数据库备份...");
    run_systemctl(&["start", "edgepanel-backup.service"])?;
    let status = Command::new("journalctl")
        .args(["-u", "edgepanel-backup.service", "-n", "5", "--no-pager"])
        .status();
    if status.is_err() {
        println!("备份任务已执行");
    }
    Ok(())
}

fn cmd_menu() -> anyhow::Result<()> {
    loop {
        println!();
        println!("+--------------------------------------+");
        println!("|       edgepanel {VERSION} 管理菜单         |");
        println!("+--------------------------------------+");
        println!("  1) 查看服务状态       6) 修改管理员用户名");
        println!("  2) 重启面板服务       7) 重置管理员密码");
        println!("  3) 查看面板地址信息   8) 管理安全入口");
        println!("  4) 修改监听端口       9) 立即备份数据库");
        println!("  5) 开关局域网监听    10) 查看最近日志");
        println!("  0) 退出");
        println!("+--------------------------------------+");

        let choice = read_line("请输入编号: ")?;
        let res = match choice.as_str() {
            "1" => cmd_status(),
            "2" => run_systemctl(&["restart", "edgepanel.service"])
                .inspect(|_| println!("edgepanel 已重启")),
            "3" => cmd_info(),
            "4" => {
                let p = read_line("请输入新端口号 (1-65535，留空取消): ")?;
                if p.is_empty() { Ok(()) } else { cmd_port(Some(&p)) }
            }
            "5" => {
                let act = if is_lan_bind(&detect_bind().0) {
                    read_line("当前已开启，是否关闭？(y/n): ")?
                        .eq_ignore_ascii_case("y")
                        .then_some("off")
                } else {
                    read_line("当前已关闭，是否开启？(y/n): ")?
                        .eq_ignore_ascii_case("y")
                        .then_some("on")
                };
                if let Some(a) = act { cmd_lan(Some(a)) } else { Ok(()) }
            }
            "6" => cmd_username(None),
            "7" => cmd_passwd(None),
            "8" => {
                let _ = cmd_entry(None);
                let act = read_line("输入新路径 / on / off / random（留空取消）: ")?;
                if act.is_empty() { Ok(()) } else { cmd_entry(Some(&act)) }
            }
            "9" => cmd_backup(),
            "10" => cmd_logs(&[]),
            "0" | "q" | "exit" => return Ok(()),
            _ => {
                println!("无效编号");
                Ok(())
            }
        };
        if let Err(e) = res {
            eprintln!("操作失败: {e}");
        }
    }
}
