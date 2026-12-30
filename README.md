# edgepanel

面向 Linux 服务器的轻量统一管理面板。采用 **Rust（Axum + Tokio + rusqlite + portable-pty）单静态二进制** + **TypeScript + Monaco Editor + xterm.js 6.0（原生 WebSocket PTY）**，保留宝塔面板风格。不绑定特定硬件或设备型号，可在任何满足依赖的 Linux 机器上构建和部署。

## 参考资源占用

以下为低内存 ARM64 设备上的实测数据，实际取决于硬件、内核与系统负载：

| 指标                      | edgepanel（Rust）                      |
| ----------------------- | ------------------------------------:|
| 磁盘总占用（`/opt/edgepanel`） | **12 MB**（静态二进制 **4.7 MB** + 预压缩 UI） |
| 运行内存（`VmRSS`）           | **~3.8 MiB**（实测 `3,868 kB`）          |
| 冷启动耗时                   | **26 ms**                            |
| 终端通道                    | **原生 WebSocket 双向 PTY**（多标签、目录联动）    |
| 编辑器                     | **Monaco Editor**（懒加载，Brotli 858 KB） |
| 软件管理                    | **Debian `apt` + 实时任务输出流**           |

## 一键安装（推荐）

支持 **amd64 / arm64 / armv7 / armv6 / 386 / riscv64 / loong64 / ppc64le**、运行 `systemd` 的 Linux（Debian / Ubuntu 等），自动识别架构、下载 Release 静态二进制并校验 `SHA256SUMS.txt`。升级时自动保留 `/opt/edgepanel/data` 全部数据。

```sh
curl -fsSL https://raw.githubusercontent.com/DanKE123abc/edgepanel/master/install.sh | sudo bash -s -- --lan
```

常用参数：

```sh
-y, --yes              # 跳过确认提示
--lan                  # 开启局域网/公网监听（0.0.0.0:<port>）并自动放行 ufw/firewalld
--port <端口>          # 自定义端口（默认 18888）
--version <标签>       # 安装指定 Release，如 v0.5.3（默认 latest）
--public-host <IP>     # 指定外网面板地址中显示的主机或 IP
--no-firewall          # 不自动修改防火墙规则
```

> 若只需本机 `127.0.0.1:18888` 访问（配合 SSH 隧道），去掉 `--lan` 即可。

**卸载：**

```sh
sudo bash /opt/edgepanel/deploy/uninstall.sh          # 保留数据目录
sudo bash /opt/edgepanel/deploy/uninstall.sh --purge  # 彻底删除程序、配置与数据
```

## CLI 命令行工具

安装后自动链接为 `/usr/local/bin/edgepanel`（与服务共用同一个静态二进制，不占用额外磁盘空间）。终端直接运行 `edgepanel` 会自动进入交互式菜单，需要 root 权限的命令会自动调用 `sudo`：

```sh
edgepanel                      # 在终端中默认进入交互式管理菜单
edgepanel menu                 # 交互式管理菜单
edgepanel info                 # 查看访问地址、管理员用户名与安全入口
edgepanel status               # 查看服务状态、监听地址与 RSS 内存
edgepanel start|stop|restart   # 启停/重启面板服务
edgepanel logs [-n 行数]       # 查看最近日志（默认 40 行）
edgepanel username [新用户名]  # 查看或修改管理员用户名
edgepanel passwd [新密码|--random]    # 重置管理员密码（交互输入或随机生成）
edgepanel entry [路径|on|off|random]  # 管理安全入口路径
edgepanel port [端口号]        # 查看或修改监听端口
edgepanel lan <on|off|status>  # 开关/查看局域网监听
edgepanel backup               # 立即执行一次数据库备份
```

## 目录结构

```text
├── .github/workflows/
│   └── build-release.yml # GitHub Actions 多架构编译与 Release 工作流
├── Cargo.toml
├── install.sh            # 一键在线安装/升级脚本
├── crates/
│   ├── core/    # 配置、错误码、bcrypt、Session、CSRF、一次性滑块验证
│   ├── store/   # SQLite（panel.db / system.db）
│   ├── sys/     # /proc 指标、portable-pty、systemctl/journalctl、crontab、防火墙、apt
│   ├── fs/      # 文件管理、原子写入、GBK/BIG5/UTF-8 编码、流式上传下载、回收站、压缩解压
│   └── server/  # Axum REST /api/v1/*、多路复用 /ws、内置 CLI（自动 sudo）、安全路径前缀与预压缩资源托管
├── ui/          # 统一 TypeScript SPA（esbuild + Monaco + xterm.js 6.0 + SVG 图表 + .br/.gz 预压缩）
└── deploy/      # systemd 服务单元、备份、本地安装/卸载与 SSH 隧道脚本
```

## 构建与发布

运行时依赖 Linux、`systemd` 与 `/proc`；软件管理使用 Debian/Ubuntu 的 `apt`，防火墙识别 `ufw` / `nftables`。构建前准备 Rust 工具链与 Node.js。

推送 `v*` 标签（例如 `git tag v0.5.3 && git push origin v0.5.3`）会触发 [.github/workflows/build-release.yml](.github/workflows/build-release.yml)，自动完成前端构建、单元测试、8 架构（`amd64` / `arm64` / `armv7` / `armv6` / `386` / `riscv64` / `loong64` / `ppc64le`）musl 静态编译、打包、`SHA256SUMS.txt` 生成并发布 GitHub Release。

```sh
# 1. 构建并预压缩前端
cd ui && npm install && npm run build && cd ..

# 2. 运行 Rust 单元测试
cargo test --workspace

# 3a. 在目标机器上本机编译（自动匹配本机架构）
cargo build --release -p edgepanel

# 3b. 可选：交叉编译静态二进制（示例：x86 主机编译 ARM64，推荐 WSL + cargo-zigbuild）
cargo zigbuild --release --target aarch64-unknown-linux-musl -p edgepanel

# 3c. 可选：交叉编译 x86_64 静态二进制
cargo zigbuild --release --target x86_64-unknown-linux-musl -p edgepanel
```

## 手动部署

`deploy/` 中的 systemd 单元与脚本不包含设备专用主机名、固定局域网 IP、网卡绑定或设备序列号，可复制到任意 Debian/Ubuntu 机器使用。详细说明见 [deploy/README.md](deploy/README.md)。

将目标架构的 `edgepanel` 二进制放到 `/opt/edgepanel/edgepanel`，并将 `ui/dist/` 内容放到 `/opt/edgepanel/ui/`，然后在仓库检出的机器上以 root 执行：

```sh
sudo bash deploy/install.sh          # 仅监听 127.0.0.1:18888，可配合 SSH 隧道访问
sudo bash deploy/install.sh --lan    # 直接监听 0.0.0.0:18888，供局域网/公网访问
```

数据目录位于 `/opt/edgepanel/data/`（含 `panel.db` 与 `system.db`）。监听地址可通过 `EDGEPANEL_BIND` 修改，数据、站点、日志等目录可通过服务单元中的 `EDGEPANEL_*_DIR` 环境变量调整，具体见部署说明。
