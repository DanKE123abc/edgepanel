#!/bin/bash
set -euo pipefail

# edgepanel one-click online installer
# Reference style: https://github.com/DanKE123abc/BTpanel7.7

DEFAULT_REPO="DanKE123abc/edgepanel"
DEFAULT_PORT="18888"
INSTALL_DIR="/opt/edgepanel"

REPO="${EDGEPANEL_REPO:-$DEFAULT_REPO}"
VERSION="${EDGEPANEL_VERSION:-latest}"
PORT="${EDGEPANEL_PORT:-$DEFAULT_PORT}"
ENABLE_LAN=0
ASSUME_YES=0
CONFIGURE_FIREWALL=1
PUBLIC_HOST="${EDGEPANEL_PUBLIC_HOST:-}"

START_TIME=$(date +%s)
TMP_DIR=""

RED='\033[0;31m'
GREEN='\033[0;32m'
YELLOW='\033[1;33m'
NC='\033[0m'

info() { echo -e "${GREEN}[INFO]${NC} $*"; }
warn() { echo -e "${YELLOW}[WARN]${NC} $*"; }
err()  { echo -e "${RED}[ERROR]${NC} $*" >&2; exit 1; }

cleanup() {
    if [ -n "$TMP_DIR" ] && [ -d "$TMP_DIR" ]; then
        rm -rf "$TMP_DIR"
    fi
}
trap cleanup EXIT

usage() {
    cat <<EOF
用法: bash install.sh [选项]

选项:
  -y, --yes              跳过确认提示（非交互安装）
      --lan              开启局域网/公网监听（0.0.0.0:<port>）
      --port <端口>      指定监听端口（默认: ${DEFAULT_PORT}）
      --version <标签>   安装指定版本，如 v0.5.0（默认: latest）
      --public-host <IP> 指定外网面板地址中显示的主机或 IP
      --no-firewall      不自动放行防火墙端口
  -h, --help             显示此帮助信息

环境变量:
  EDGEPANEL_REPO         GitHub 仓库（默认: ${DEFAULT_REPO}）
  EDGEPANEL_VERSION      指定版本标签（等同 --version）
  EDGEPANEL_PORT         监听端口（等同 --port）
  EDGEPANEL_PUBLIC_HOST  外网显示主机/IP（等同 --public-host）
EOF
}

parse_args() {
    while [ $# -gt 0 ]; do
        case "$1" in
            -y|--yes)
                ASSUME_YES=1
                ;;
            --lan)
                ENABLE_LAN=1
                ;;
            --port)
                [ $# -ge 2 ] || err "--port 需要一个端口号"
                PORT="$2"
                shift
                ;;
            --version)
                [ $# -ge 2 ] || err "--version 需要一个版本标签（例如 v0.5.0）"
                VERSION="$2"
                shift
                ;;
            --public-host)
                [ $# -ge 2 ] || err "--public-host 需要一个主机名或 IP"
                PUBLIC_HOST="$2"
                shift
                ;;
            --no-firewall)
                CONFIGURE_FIREWALL=0
                ;;
            -h|--help)
                usage
                exit 0
                ;;
            *)
                err "未知参数: $1（使用 --help 查看说明）"
                ;;
        esac
        shift
    done

    if ! [[ "$PORT" =~ ^[0-9]+$ ]] || [ "$PORT" -lt 1 ] || [ "$PORT" -gt 65535 ]; then
        err "无效端口号: $PORT（应为 1-65535）"
    fi
}

check_system() {
    [ "$(id -u)" -eq 0 ] || err "请使用 root 权限运行此脚本（例如: sudo bash install.sh）"
    [ "$(uname -s)" = "Linux" ] || err "仅支持 Linux 系统"
    [ -d /run/systemd/system ] || err "未检测到运行中的 systemd，edgepanel 当前依赖 systemd 管理服务"

    local machine
    machine=$(uname -m)
    case "$machine" in
        x86_64|amd64)
            ARCH="amd64"
            ;;
        aarch64|arm64)
            ARCH="arm64"
            ;;
        armv7l|armv7)
            ARCH="armv7"
            ;;
        armv6l|armv6)
            ARCH="armv6"
            ;;
        i386|i486|i586|i686|x86)
            ARCH="386"
            ;;
        riscv64)
            ARCH="riscv64"
            ;;
        loongarch64)
            ARCH="loong64"
            ;;
        ppc64le|powerpc64le)
            ARCH="ppc64le"
            ;;
        *)
            err "暂不支持的架构: ${machine}（支持: x86_64/amd64、aarch64/arm64、armv7、armv6、i686/386、riscv64、loongarch64、ppc64le）"
            ;;
    esac
}

ensure_deps() {
    local missing=()
    command -v curl >/dev/null 2>&1 || command -v wget >/dev/null 2>&1 || missing+=(curl)
    command -v tar >/dev/null 2>&1 || missing+=(tar)
    command -v gzip >/dev/null 2>&1 || missing+=(gzip)
    command -v sha256sum >/dev/null 2>&1 || missing+=(coreutils)
    command -v python3 >/dev/null 2>&1 || missing+=(python3)

    if [ "${#missing[@]}" -eq 0 ]; then
        return 0
    fi

    info "正在安装基础依赖: ${missing[*]}"
    if command -v apt-get >/dev/null 2>&1; then
        export DEBIAN_FRONTEND=noninteractive
        apt-get update -y >/dev/null
        apt-get install -y --no-install-recommends ca-certificates "${missing[@]}"
    elif command -v dnf >/dev/null 2>&1; then
        dnf install -y ca-certificates "${missing[@]}"
    elif command -v yum >/dev/null 2>&1; then
        yum install -y ca-certificates "${missing[@]}"
    else
        err "缺少依赖 (${missing[*]})，且未识别的包管理器，请手动安装后重试"
    fi
}

download_file() {
    local url="$1"
    local dest="$2"
    if command -v curl >/dev/null 2>&1; then
        curl -fSL --retry 3 --retry-delay 2 --connect-timeout 15 -o "$dest" "$url"
    else
        wget -q --tries=3 --timeout=15 -O "$dest" "$url"
    fi
}

fetch_text() {
    local url="$1"
    if command -v curl >/dev/null 2>&1; then
        curl -fsSL --retry 2 --connect-timeout 15 "$url"
    else
        wget -qO- --tries=2 --timeout=15 "$url"
    fi
}

resolve_version() {
    if [ "$VERSION" != "latest" ]; then
        TAG="$VERSION"
        return 0
    fi

    info "正在查询最新版本 (${REPO})..."
    local effective tag=""
    # Preferred: follow HTTP redirect on /releases/latest (avoids GitHub API rate limits)
    if command -v curl >/dev/null 2>&1; then
        effective=$(curl -fsSLI -o /dev/null -w '%{url_effective}' --connect-timeout 15 \
            "https://github.com/${REPO}/releases/latest" 2>/dev/null || true)
        if [[ "$effective" == */releases/tag/* ]]; then
            tag="${effective##*/releases/tag/}"
            tag="${tag%%[?#]*}"
        fi
    fi

    # Fallback: GitHub REST API
    if [ -z "$tag" ]; then
        local api_json
        api_json=$(fetch_text "https://api.github.com/repos/${REPO}/releases/latest" 2>/dev/null || true)
        if [ -n "$api_json" ]; then
            tag=$(printf '%s' "$api_json" | python3 -c 'import json,sys; print(json.load(sys.stdin).get("tag_name",""))' 2>/dev/null || true)
        fi
    fi

    [ -n "$tag" ] || err "无法获取最新版本标签。请检查网络连接，或尝试加 --version <tag> 重试"
    TAG="$tag"
}

show_banner() {
    cat <<EOF
+----------------------------------------------------------------------+
|                   edgepanel Linux 管理面板安装脚本                   |
+----------------------------------------------------------------------+
|  架构: ${ARCH}    端口: ${PORT}    安装目录: ${INSTALL_DIR}
|  模式: $([ "$ENABLE_LAN" -eq 1 ] && echo "局域网/公网监听 (0.0.0.0:${PORT})" || echo "仅本机监听 (127.0.0.1:${PORT})")
|  仓库: ${REPO}
+----------------------------------------------------------------------+
EOF
}

confirm_install() {
    if [ "$ASSUME_YES" -eq 1 ]; then
        return 0
    fi

    local answer=""
    if [ -t 0 ]; then
        read -r -p "确定要安装/更新 edgepanel 到 ${INSTALL_DIR} 吗？(y/n): " answer
    elif [ -r /dev/tty ]; then
        read -r -p "确定要安装/更新 edgepanel 到 ${INSTALL_DIR} 吗？(y/n): " answer < /dev/tty || true
    else
        warn "检测到非交互环境，自动继续安装（可用 -y 跳过此提示）"
        return 0
    fi

    case "$answer" in
        y|Y|yes|YES)
            ;;
        *)
            info "已取消安装"
            exit 0
            ;;
    esac
}

verify_checksum() {
    local tarball="$1"
    local sums_file="$2"
    local expected actual
    expected=$(awk -v f="$tarball" '$2 == f || $2 == "*"f {print $1; exit}' "$sums_file")
    [ -n "$expected" ] || err "SHA256SUMS.txt 中未找到 ${tarball} 的校验记录"
    actual=$(sha256sum "$tarball" | awk '{print $1}')
    [ "$expected" = "$actual" ] || err "校验失败！期望 ${expected}，实际 ${actual}"
    info "SHA256 校验通过"
}

configure_systemd_overrides() {
    local proxyd=""
    if [ -x /lib/systemd/systemd-socket-proxyd ]; then
        proxyd="/lib/systemd/systemd-socket-proxyd"
    elif [ -x /usr/lib/systemd/systemd-socket-proxyd ]; then
        proxyd="/usr/lib/systemd/systemd-socket-proxyd"
    fi

    if [ "$PORT" != "$DEFAULT_PORT" ]; then
        mkdir -p /etc/systemd/system/edgepanel.service.d
        cat > /etc/systemd/system/edgepanel.service.d/port.conf <<EOF
[Service]
Environment=EDGEPANEL_BIND=127.0.0.1:${PORT}
EOF

        mkdir -p /etc/systemd/system/edgepanel-lan.socket.d
        cat > /etc/systemd/system/edgepanel-lan.socket.d/port.conf <<EOF
[Socket]
ListenStream=
ListenStream=0.0.0.0:${PORT}
EOF
    else
        rm -f /etc/systemd/system/edgepanel.service.d/port.conf
        rm -f /etc/systemd/system/edgepanel-lan.socket.d/port.conf
    fi

    if [ "$PORT" != "$DEFAULT_PORT" ] || { [ -n "$proxyd" ] && [ "$proxyd" != "/lib/systemd/systemd-socket-proxyd" ]; }; then
        local target_proxyd="${proxyd:-/lib/systemd/systemd-socket-proxyd}"
        mkdir -p /etc/systemd/system/edgepanel-lan.service.d
        cat > /etc/systemd/system/edgepanel-lan.service.d/port.conf <<EOF
[Service]
ExecStart=
ExecStart=${target_proxyd} 127.0.0.1:${PORT}
EOF
    else
        rm -f /etc/systemd/system/edgepanel-lan.service.d/port.conf
    fi
}

configure_firewall() {
    if [ "$ENABLE_LAN" -ne 1 ] || [ "$CONFIGURE_FIREWALL" -ne 1 ]; then
        return 0
    fi

    if command -v ufw >/dev/null 2>&1 && ufw status 2>/dev/null | grep -q '^Status: active'; then
        info "检测到 ufw 已启用，正在放行 ${PORT}/tcp..."
        ufw allow "${PORT}/tcp" >/dev/null 2>&1 || warn "ufw 放行失败，请手动执行: ufw allow ${PORT}/tcp"
    elif command -v firewall-cmd >/dev/null 2>&1 && firewall-cmd --state >/dev/null 2>&1; then
        info "检测到 firewalld 已启用，正在放行 ${PORT}/tcp..."
        firewall-cmd --permanent --add-port="${PORT}/tcp" >/dev/null 2>&1 || true
        firewall-cmd --reload >/dev/null 2>&1 || warn "firewalld 放行失败，请手动放行 ${PORT}/tcp"
    fi
}

print_summary() {
    local elapsed=$(( $(date +%s) - START_TIME ))
    echo ""
    echo "=================================================================="
    echo "  edgepanel ${TAG} (${ARCH}) 安装完成！耗时 ${elapsed}s"
    echo "=================================================================="
    if [ -r /root/edgepanel-login ]; then
        cat /root/edgepanel-login
        echo "------------------------------------------------------------------"
    fi
    if [ "$ENABLE_LAN" -eq 1 ]; then
        echo -e "${YELLOW}注意: 若使用云服务器，请在安全组中放行 TCP 端口 ${PORT}${NC}"
    else
        echo "提示: 当前仅监听 127.0.0.1:${PORT}，可通过 SSH 端口转发访问，"
        echo "      或执行 systemctl enable --now edgepanel-lan.socket 开启局域网访问。"
    fi
    echo "管理菜单: edgepanel menu  （查看帮助: edgepanel help）"
    echo "查看信息: edgepanel info"
    echo "查看状态: edgepanel status"
    echo "查看日志: edgepanel logs"
    echo "卸载命令: bash ${INSTALL_DIR}/deploy/uninstall.sh"
    echo "=================================================================="
}

main() {
    parse_args "$@"
    check_system
    show_banner
    confirm_install
    ensure_deps
    resolve_version

    local tarball="edgepanel-${TAG}-linux-${ARCH}.tar.gz"
    local base_url="https://github.com/${REPO}/releases/download/${TAG}"
    TMP_DIR=$(mktemp -d /tmp/edgepanel-install.XXXXXX)

    info "正在下载 ${tarball} ..."
    download_file "${base_url}/${tarball}" "${TMP_DIR}/${tarball}"
    info "正在下载 SHA256SUMS.txt ..."
    download_file "${base_url}/SHA256SUMS.txt" "${TMP_DIR}/SHA256SUMS.txt"

    (cd "$TMP_DIR" && verify_checksum "$tarball" "SHA256SUMS.txt")

    info "正在解压安装包..."
    tar -xzf "${TMP_DIR}/${tarball}" -C "$TMP_DIR"
    local pkg_dir="${TMP_DIR}/edgepanel-${TAG}-linux-${ARCH}"
    [ -f "${pkg_dir}/edgepanel" ] || err "安装包结构异常: 缺少 edgepanel 可执行文件"
    [ -d "${pkg_dir}/ui" ] || err "安装包结构异常: 缺少 ui 目录"
    [ -f "${pkg_dir}/deploy/install.sh" ] || err "安装包结构异常: 缺少 deploy/install.sh"

    local is_upgrade=0
    if [ -f "${INSTALL_DIR}/data/panel.db" ]; then
        is_upgrade=1
        info "检测到已有数据 (${INSTALL_DIR}/data/panel.db)，将保留全部数据并升级程序"
        systemctl stop edgepanel-lan.service 2>/dev/null || true
        systemctl stop edgepanel.service 2>/dev/null || true
    fi

    mkdir -p "${INSTALL_DIR}"/{data,logs,wwwroot,wwwlogs,backup,recycle_bin,ui,deploy}
    chmod 700 "${INSTALL_DIR}/data" "${INSTALL_DIR}/logs"

    install -m755 "${pkg_dir}/edgepanel" "${INSTALL_DIR}/edgepanel"

    # Replace UI cleanly without touching data directories
    rm -rf "${INSTALL_DIR}/ui.new" "${INSTALL_DIR}/ui.old"
    cp -r "${pkg_dir}/ui" "${INSTALL_DIR}/ui.new"
    if [ -d "${INSTALL_DIR}/ui" ]; then
        mv "${INSTALL_DIR}/ui" "${INSTALL_DIR}/ui.old"
    fi
    mv "${INSTALL_DIR}/ui.new" "${INSTALL_DIR}/ui"
    rm -rf "${INSTALL_DIR}/ui.old"

    # Keep deploy scripts for later maintenance/uninstall
    cp -r "${pkg_dir}/deploy/." "${INSTALL_DIR}/deploy/"
    chmod 755 "${INSTALL_DIR}/deploy/"*.sh

    configure_systemd_overrides

    info "正在配置并启动 systemd 服务..."
    local deploy_args=()
    [ "$ENABLE_LAN" -eq 1 ] && deploy_args+=(--lan)
    EDGEPANEL_PORT="$PORT" EDGEPANEL_PUBLIC_HOST="$PUBLIC_HOST" \
        bash "${INSTALL_DIR}/deploy/install.sh" "${deploy_args[@]}" >/dev/null

    configure_firewall

    if [ "$is_upgrade" -eq 1 ]; then
        info "升级完成，原有数据与登录凭据已保留"
    fi
    print_summary
}

main "$@"
