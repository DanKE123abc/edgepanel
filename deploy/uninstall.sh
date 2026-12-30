#!/bin/bash
set -euo pipefail

# edgepanel uninstaller
# By default, preserves /opt/edgepanel/data, wwwroot, wwwlogs, backup, and /var/lib/edgepanel-backup.
# Pass --purge to remove all data as well.

ASSUME_YES=0
PURGE=0

while [ $# -gt 0 ]; do
    case "$1" in
        -y|--yes)
            ASSUME_YES=1
            ;;
        --purge)
            PURGE=1
            ;;
        -h|--help)
            cat <<EOF
用法: bash uninstall.sh [选项]

选项:
  -y, --yes   跳过确认提示
      --purge 同时删除数据库、站点、日志、备份与 /root/edgepanel-login
  -h, --help  显示帮助
EOF
            exit 0
            ;;
        *)
            echo "未知参数: $1" >&2
            exit 1
            ;;
    esac
    shift
done

[ "$(id -u)" -eq 0 ] || { echo "请使用 root 权限运行" >&2; exit 1; }

if [ "$ASSUME_YES" -ne 1 ]; then
    if [ "$PURGE" -eq 1 ]; then
        read -r -p "警告：--purge 将永久删除所有面板数据与站点文件！确定继续吗？(y/n): " ans
    else
        read -r -p "确定要卸载 edgepanel 服务与程序吗（保留数据目录）？(y/n): " ans
    fi
    case "$ans" in
        y|Y|yes|YES) ;;
        *) echo "已取消卸载"; exit 0 ;;
    esac
fi

echo "正在停止并禁用 systemd 服务..."
for unit in edgepanel-lan.socket edgepanel-lan.service edgepanel-backup.timer edgepanel-backup.service edgepanel.service; do
    systemctl disable --now "$unit" 2>/dev/null || true
    systemctl reset-failed "$unit" 2>/dev/null || true
done

rm -f /etc/systemd/system/edgepanel{.service,-lan.service,-lan.socket,-backup.service,-backup.timer}
rm -rf /etc/systemd/system/edgepanel{.service,-lan.service,-lan.socket,-backup.service,-backup.timer}.d
rm -rf /usr/local/lib/edgepanel
rm -f /usr/local/bin/edgepanel
systemctl daemon-reload

rm -f /opt/edgepanel/edgepanel
rm -rf /opt/edgepanel/ui /opt/edgepanel/deploy

if [ "$PURGE" -eq 1 ]; then
    rm -rf /opt/edgepanel /var/lib/edgepanel-backup /root/edgepanel-login
    echo "edgepanel 及所有数据已彻底删除。"
else
    echo "edgepanel 程序与服务已卸载，数据保留在 /opt/edgepanel/data 与 /var/lib/edgepanel-backup。"
    echo "如需彻底清除，请重新运行: bash uninstall.sh --purge"
fi
