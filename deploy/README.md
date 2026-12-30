# edgepanel 部署说明

适用于 **amd64 / arm64 / armv7 / armv6 / 386 / riscv64 / loong64 / ppc64le Linux**、`systemd` 与 Debian/Ubuntu 软件源环境。目录、监听地址与 SSH 目标均不含设备专用配置。

## 目录布局

- `/opt/edgepanel/edgepanel` — 单文件静态二进制（按目标架构构建）
- `/opt/edgepanel/ui` — 预压缩前端资源（`.br` / `.gz`）
- `/opt/edgepanel/data` — SQLite 数据库（`panel.db` / `system.db`）
- `/opt/edgepanel/logs` — 日志与计划任务脚本/输出
- `/opt/edgepanel/wwwroot`、`wwwlogs`、`backup`、`recycle_bin` — 站点、日志、备份与回收站
- `/opt/edgepanel/data/initial-login` — 机器可读的初始凭据（用户名、密码、安全入口各一行）
- `/root/edgepanel-login` — 友好显示文件（外网/内网面板地址、username、password），供安装脚本与 `Panel.ps1 -ShowLogin` 查看

## 服务单元

- `edgepanel.service` — 主服务（默认监听 `127.0.0.1:18888`，启用 `--lan` 时通过 `/etc/systemd/system/edgepanel.service.d/bind.conf` 设置 `EDGEPANEL_BIND=0.0.0.0:18888` 直连监听，不再依赖 `systemd-socket-proxyd`）
- `edgepanel-backup.timer` / `edgepanel-backup.service` — 每日自动备份 `panel.db` 与 `system.db` 到 `/var/lib/edgepanel-backup/`（使用系统 Python 3，保留最近 7 天）

## 安装、卸载与日常维护

```sh
sudo bash deploy/install.sh            # 仅监听 127.0.0.1:18888（可配合 SSH 隧道或 Panel.ps1 -Target <ssh-host> 访问）
sudo bash deploy/install.sh --lan      # 直接监听 0.0.0.0:18888（局域网/公网可访问）
sudo bash deploy/uninstall.sh          # 卸载程序与服务（保留数据目录）
sudo bash deploy/uninstall.sh --purge  # 彻底删除程序、服务与全部数据
edgepanel                              # 打开 CLI 交互式管理菜单（自动 sudo）
edgepanel help                         # 查看全部 CLI 子命令
systemctl status edgepanel edgepanel-backup.timer
journalctl -u edgepanel -n 40
```

如需从 GitHub Release 在线一键安装或升级，请使用仓库根目录的 [install.sh](../install.sh)。

安装脚本重启服务后会生成并打印 `/root/edgepanel-login`：外网/内网面板地址、初始用户名与密码。内容由 `/opt/edgepanel/data/initial-login` 的原始凭据生成；若之后在面板内修改过账号或密码，以面板设置为准。公网出口 IP 会依次尝试 `ifconfig.me`、`ipinfo.io`、`api.ipify.org`，也可通过 `EDGEPANEL_PUBLIC_HOST` 指定；全部失败时回退为本机内网 IP。

关闭局域网入口：`edgepanel lan off`（或修改 `/etc/systemd/system/edgepanel.service.d/bind.conf` 为 `127.0.0.1:18888` 后重载重启）。

如需只在一个地址上暴露入口，例如 `192.168.1.10:18888`：

```sh
mkdir -p /etc/systemd/system/edgepanel.service.d
printf '[Service]\nEnvironment=EDGEPANEL_BIND=192.168.1.10:18888\n' \
  > /etc/systemd/system/edgepanel.service.d/bind.conf
systemctl daemon-reload && systemctl restart edgepanel.service
```
