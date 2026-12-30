#!/bin/bash
set -eu
umask 077
assets=$(cd "$(dirname "$0")" && pwd)

mkdir -p /opt/edgepanel/{data,logs,wwwroot,wwwlogs,backup,recycle_bin,ui}
chmod 700 /opt/edgepanel/data /opt/edgepanel/logs

install -m644 "$assets"/edgepanel{.service,-backup.service,-backup.timer} /etc/systemd/system/
mkdir -p /usr/local/lib/edgepanel
install -m644 "$assets/backup.py" /usr/local/lib/edgepanel/backup.py
if [ -x /opt/edgepanel/edgepanel ]; then
    ln -sf /opt/edgepanel/edgepanel /usr/local/bin/edgepanel
fi

# Clean up legacy socket-proxy units (0.0.0.0:port conflicts with 127.0.0.1:port on Linux)
for legacy in edgepanel-lan.socket edgepanel-lan.service; do
    systemctl disable --now "$legacy" 2>/dev/null || true
    systemctl reset-failed "$legacy" 2>/dev/null || true
    rm -f "/etc/systemd/system/${legacy}"
    rm -rf "/etc/systemd/system/${legacy}.d"
done

panel_port="${EDGEPANEL_PORT:-18888}"
bind_conf=/etc/systemd/system/edgepanel.service.d/bind.conf
mkdir -p /etc/systemd/system/edgepanel.service.d
rm -f /etc/systemd/system/edgepanel.service.d/port.conf

if [ "${1:-}" = --lan ]; then
    printf '[Service]\nEnvironment=EDGEPANEL_BIND=0.0.0.0:%s\n' "$panel_port" > "$bind_conf"
    chmod 644 "$bind_conf"
elif [ ! -f "$bind_conf" ]; then
    printf '[Service]\nEnvironment=EDGEPANEL_BIND=127.0.0.1:%s\n' "$panel_port" > "$bind_conf"
    chmod 644 "$bind_conf"
fi

systemctl daemon-reload
systemctl enable edgepanel.service
systemctl restart edgepanel.service
systemctl enable --now edgepanel-backup.timer

raw_login=/opt/edgepanel/data/initial-login
display_login=/root/edgepanel-login

for _ in $(seq 1 50); do
    [ -f "$raw_login" ] && break
    sleep 0.2
done

# Older installs kept only the raw three-line credential file at /root.
# Move it into the data directory so the display file can be regenerated.
if [ ! -f "$raw_login" ] && [ -r "$display_login" ] && ! grep -q '^username: ' "$display_login"; then
    install -m600 "$display_login" "$raw_login"
fi

detect_public_host() {
    if [ -n "${EDGEPANEL_PUBLIC_HOST:-}" ]; then
        printf '%s' "$EDGEPANEL_PUBLIC_HOST"
        return 0
    fi
    local endpoint value
    for endpoint in https://ifconfig.me/ip https://ipinfo.io/ip https://api.ipify.org; do
        value=$(curl -fsS --max-time 3 "$endpoint" 2>/dev/null | tr -d '[:space:]' || true)
        if [ -n "$value" ] && printf '%s' "$value" | grep -Eq '^([0-9]{1,3}\.){3}[0-9]{1,3}$'; then
            printf '%s' "$value"
            return 0
        fi
    done
}

write_login_display() {
    [ -r "$raw_login" ] || return 0

    local username password auth_path panelPort="${EDGEPANEL_PORT:-18888}" LOCAL_IP getIpAddress
    username=$(sed -n '1p' "$raw_login")
    password=$(sed -n '2p' "$raw_login")
    auth_path=$(sed -n '3p' "$raw_login")
    [ -n "$username" ] && [ -n "$password" ] && [ -n "$auth_path" ] || return 0
    auth_path="/${auth_path#/}"

    LOCAL_IP=$(hostname -I 2>/dev/null | awk '{print $1}')
    [ -n "$LOCAL_IP" ] || LOCAL_IP=$(hostname -i 2>/dev/null | awk '{print $1}')
    [ -n "$LOCAL_IP" ] || LOCAL_IP=127.0.0.1

    getIpAddress=$(detect_public_host)
    [ -n "$getIpAddress" ] || getIpAddress="$LOCAL_IP"

    local tmp
    tmp=$(mktemp /root/.edgepanel-login.XXXXXX)
    {
        echo  "外网面板地址: http://${getIpAddress}:${panelPort}${auth_path}"
        echo  "内网面板地址: http://${LOCAL_IP}:${panelPort}${auth_path}"
        echo -e "username: $username"
        echo -e "password: $password"
    } > "$tmp"
    chmod 600 "$tmp"
    mv -f "$tmp" "$display_login"
}

write_login_display
cat "$display_login" 2>/dev/null || true
