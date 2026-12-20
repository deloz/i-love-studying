# 我爱学习（i-love-studying）

[![CI](https://github.com/deloz/i-love-studying/actions/workflows/ci.yml/badge.svg)](https://github.com/deloz/i-love-studying/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/deloz/i-love-studying?include_prereleases)](https://github.com/deloz/i-love-studying/releases)
[![Rust](https://img.shields.io/badge/Rust-1.100.1%2B-orange)](https://www.rust-lang.org/)
[![License](https://img.shields.io/badge/license-AGPL--3.0-blue)](LICENSE)

基于 Rust、GPUI 与 `wry` 的 51vj 企业学院桌面学习客户端，支持 Windows、macOS 与 Linux。右侧内嵌原生 WebView 承载学院页面，左侧由 GPUI 渲染原生控制面板，扫码登录后自动轮换播放未完成课件，并保留本地 HTTP 控制桥用于状态查询与脚本联动。

[核心功能](#核心功能) · [快速开始](#快速开始) · [配置与数据](#配置与数据) · [本地 HTTP 控制桥](#本地-http-控制桥) · [从源码构建](#从源码构建) · [项目结构](#项目结构) · [参与贡献](#参与贡献)

## 核心功能

### 自动学习与防护
- 自动轮换：静音起播、续播上次进度、自动确认“你还在屏幕前吗”弹窗，达到 100% 后自动切换下一课件或课程。
- 手动选课完成后自动恢复全局轮换。
- 状态感知与护栏：识别考试阻塞、冲突弹窗与手动暂停；检测高频 `record` 计时请求风暴并自动重载、暂停。

### 进度总览与课程视图
- 总览展示学员、部门、个人总得分、还可学习、可学课程、总学时、今日学时与已完成课程。
- 提供课程、章节、目录视图：课程支持筛选、排序和分页；章节可展开查看课件进度并直接播放；目录按页展示可学课程。
- 当前播放视频实时显示 `MM:SS / MM:SS · 秒数 · 百分比`。
- 在线状态每分钟自动刷新；课程进度默认每 5 秒增量同步，可在设置中调整为 `0 / 5 / 15 / 30 / 60` 秒（`0` 为关闭）。
- 自动巡检新课并开播：登录后与学完后默认每 15 分钟全量同步并自动开播（可在设置中调整为 `0 / 5 / 15 / 30 / 60` 分钟，`0` 为关闭）；系统唤醒后自动补检，手动暂停或异常暂停时不会抢播。

### 原生桌面与系统集成
- 首次启动若未检测到企业配置，自动弹出配置窗口引导填写 `corpid` 与 `appid`，保存后进入企业微信扫码登录流程。
- 关闭窗口时隐藏到系统托盘继续学习：Windows 不再残留任务栏图标并提供自绘悬浮状态卡片，macOS 隐藏应用窗口，macOS 与 Linux 在托盘菜单中实时展示学习状态与进度。
- 单实例保护：Windows 使用会话级互斥体，macOS / Linux 使用基于用户 UID 的文件锁与 Unix Domain Socket，重复启动时自动唤醒已运行窗口。

### 日志与外部控制
- 内置可折叠的运行日志面板，展开后实时滚动，按日轮转持久化。
- 提供仅监听 `127.0.0.1` 的本地 HTTP 控制桥，支持读取状态、日志与下发控制命令。

## 快速开始

### 下载预编译版本

前往 [GitHub Releases](https://github.com/deloz/i-love-studying/releases) 下载对应平台产物，并可配合 `SHA256SUMS.txt` 校验完整性：

| 平台 | 架构 | 产物格式 | 依赖与运行方式 |
| --- | --- | --- | --- |
| Windows | `x64` | `.zip` | 静态链接 MSVC CRT 与 `WebView2LoaderStatic.lib`，无需安装 VC++ 运行库；默认使用系统 WebView2 Runtime |
| macOS | `arm64` / `x64` | `.app`（`.zip`） | 最低支持 macOS 13.0，仅链接系统内置 Framework，无第三方 dylib |
| Linux | `x64` | `.AppImage` | 基于 Ubuntu 24.04（glibc 2.39）构建的自包含单文件，内置 GTK 3、WebKitGTK 4.1、libsoup3、glib-networking TLS、GStreamer 插件与纯 Rust `ksni` 托盘，无需 `apt install` |

### 平台运行说明

- **Windows (x64)**：解压后直接运行 `i-love-studying.exe`。Windows 11 与常规更新的 Windows 10 已内置 Microsoft Edge WebView2 Runtime；若旧版 Windows 10 / LTSC 未安装，可将 Fixed Version Runtime 解压至 `i-love-studying.exe` 同目录的 `webview2-runtime/`，或通过环境变量 `ILS_WEBVIEW2_RUNTIME_DIR` 指定路径，程序会自动优先加载。
- **macOS (arm64 / x64)**：Release 包采用 ad-hoc 签名（未公证）。首次启动若提示无法验证开发者，请在 Finder 中右键点击「打开」，或执行：
  ```bash
  xattr -cr i-love-studying.app
  ```
- **Linux (x64)**：赋予可执行权限后直接启动：
  ```bash
  chmod +x i-love-studying-*.AppImage
  ./i-love-studying-*.AppImage
  ```
  支持 X11 / XWayland 单窗内嵌模式与纯 Wayland 独立浏览器窗口模式（可通过 `ILS_DISPLAY_BACKEND=wayland|x11` 显式指定），底层启用 SQLite Cookie 持久化并关闭 ITP。

### 首次配置与登录

1. 首次启动在引导窗口中填入企业 `corpid` 与 `appid` 并保存。
2. 在右侧内置浏览器中使用企业微信扫码登录；会话会持久化到本地存储，后续启动自动恢复。
3. 需要结束运行时，请通过系统托盘菜单点击「退出」，以便会话完整写回磁盘，避免直接强杀进程。

## 配置与数据

### `config.json` 配置项

```json
{
  "corpid": "",
  "appid": "",
  "courseAppid": "35",
  "autoRefreshSec": 5,
  "autoAdvance": true,
  "mutedAutoplay": true
}
```

- 设置面板中 `corpid`、`appid`、`courseAppid` 默认脱敏只读展示，点击「修改」可直接在界面编辑保存（也可直接编辑对应路径下的 `config.json`）。
- 点击「恢复默认」仅重置 `autoRefreshSec`、`autoAdvance`、`mutedAutoplay` 与 `courseAppid`（默认 `"35"`），保留已配置的 `corpid` 与 `appid`。
- `autoRefreshSec` 允许值为 `0`、`5`、`15`、`30`、`60`（`0` 表示关闭定时增量同步）。

### 环境变量

| 变量 | 适用平台 | 说明 |
| --- | --- | --- |
| `ILS_WEBVIEW2_RUNTIME_DIR` | Windows | 指定便携版 WebView2 Fixed Version Runtime 目录，优先于同目录 `webview2-runtime/` 与系统 Runtime |
| `ILS_DISPLAY_BACKEND` | Linux | 显式指定显示后端：`wayland`（独立浏览器窗口）或 `x11`（单窗内嵌） |
| `GDK_BACKEND` | Linux | GTK 显示后端覆盖（未设置时由程序根据探测结果自动设置） |
| `RUST_LOG` | 全平台 | 日志过滤级别，遵循 `tracing-subscriber` `EnvFilter` 语法（默认 `info`） |
| `GPUI_FXC_PATH` | Windows（构建期） | Release 构建找不到 Windows SDK `fxc.exe` 时显式指定其路径 |

### 数据目录

| 平台 | 配置 (`config.json`) | 运行日志（按日 `logs/`） | 会话保险库 (`session_cookies.dat`) | WebView 会话/缓存 |
| --- | --- | --- | --- | --- |
| Windows | `%LOCALAPPDATA%\i-love-studying\config.json` | `%LOCALAPPDATA%\i-love-studying\logs\study-YYYY-MM-DD.log` | `%LOCALAPPDATA%\i-love-studying\session_cookies.dat`（DPAPI 加密） | `%LOCALAPPDATA%\i-love-studying\webview2\` |
| macOS | `~/Library/Application Support/i-love-studying/config.json` | `~/Library/Logs/i-love-studying/study-YYYY-MM-DD.log` | `~/Library/Application Support/i-love-studying/session_cookies.dat`（`0600` 权限） | 系统托管 `WKWebsiteDataStore`（固定标识，不额外创建目录） |
| Linux | `$XDG_CONFIG_HOME/i-love-studying/config.json`（默认 `~/.config/...`） | `$XDG_STATE_HOME/i-love-studying/logs/study-YYYY-MM-DD.log`（默认 `~/.local/state/...`） | `$XDG_STATE_HOME/i-love-studying/session_cookies.dat`（默认 `~/.local/state/...`，`0600` 权限） | `$XDG_DATA_HOME/i-love-studying/webview/`（默认 `~/.local/share/...`，含 `cookies.sqlite`） |

## 本地 HTTP 控制桥

应用启动后默认监听 `127.0.0.1:17863`；若端口被占用则依次回退至 `17864`、`17865`。当前实际端口可通过 `GET /health` 或 `get_state` 响应中的 `desktop.bridgePort` 获取。

### 接口一览

| 接口 | 说明 |
| --- | --- |
| `GET /health` | 存活检查，返回 `app`、`version`、`port` |
| `GET /logs?limit=N` | 读取最近的日志条目 |
| `POST /log` | 追加日志，请求体：`{"level":"info","message":"...","source":"external"}` |
| `POST /clear` | 清空日志文件 |
| `POST /command` | 下发控制命令，请求体：`{"action":"...","params":{...}}` |

### 调用示例

```bash
# 健康检查
curl -s http://127.0.0.1:17863/health

# 查询当前状态
curl -s -X POST http://127.0.0.1:17863/command \
  -H 'Content-Type: application/json' \
  -d '{"action":"get_state","params":{}}'

# 更新播放与刷新设置
curl -s -X POST http://127.0.0.1:17863/command \
  -H 'Content-Type: application/json' \
  -d '{"action":"update_settings","params":{"config":{"autoRefreshSec":15,"courseCheckIntervalMin":15,"autoAdvance":true,"mutedAutoplay":true}}}'
```

### `POST /command` 支持的 `action`

| `action` | 参数 (`params`) | 说明 |
| --- | --- | --- |
| `get_state` | 无 | 返回 `config` / `snapshot` / `learningRun` / `logs` / `ui` / `page` / `desktop` |
| `sync` | 无 | 立即全量同步学习数据 |
| `start_learning_run` | 无 | 启动自动轮换 |
| `pause_learning_run` | 无 | 暂停自动轮换 |
| `launch_course` | `{"studyPlanId": 1001, "coursewareId": 4001}`（`coursewareId` 可选） | 手动学习指定课程 |
| `focus_study_tab` | 无 | 占位兼容命令 |
| `close_dialog` | 无 | 占位兼容命令 |
| `set_logs_expanded` | `{"expanded": true}` | 展开或折叠运行日志面板 |
| `clear_logs` | 无 | 清空日志 |
| `open_settings` | 无 | 打开设置面板 |
| `update_settings` | `{"config": {"autoRefreshSec": 15, "courseCheckIntervalMin": 15, "autoAdvance": true, "mutedAutoplay": true}}` | 更新配置 |
| `append_log` | `{"message": "...", "level": "info"}` | 追加日志条目 |

响应统一格式：
- 成功：`{"ok": true, "id": "...", "result": {...}}`
- 失败：`{"ok": false, "id": "...", "error": {"code": "...", "message": "..."}}`

## 从源码构建

需要 Rust stable 工具链（`workspace.package.rust-version = "1.100.1"`，Edition `2024`）。

### 平台构建依赖

- **Windows**：Visual Studio C++ 生成工具与 Windows 10/11 SDK（Release 构建需要 `fxc.exe`，无法自动定位时设置 `GPUI_FXC_PATH`）。
- **macOS**：Xcode 及 Metal 工具链（如缺失可执行 `xcodebuild -downloadComponent MetalToolchain`）。
- **Linux (Ubuntu/Debian)**：
  ```bash
  sudo apt-get install -y \
    build-essential pkg-config libssl-dev libfontconfig1-dev libfreetype6-dev \
    libgtk-3-dev libwebkit2gtk-4.1-dev libsoup-3.0-dev \
    libx11-dev libx11-xcb-dev libxcb1-dev libxcb-render0-dev libxcb-shape0-dev \
    libxcb-xfixes0-dev libxkbcommon-dev libxkbcommon-x11-dev libwayland-dev libvulkan1 libasound2-dev
  ```

### 常用命令

```bash
cargo xtask check                                # 格式 + 测试布局 + clippy + 工作区测试
cargo test --workspace --locked                  # 工作区单元测试
cargo build -p i-love-studying --locked          # debug 构建
cargo build --release -p i-love-studying --locked # release 构建（target/release/i-love-studying[.exe]）
```

在 Linux 上完成 Release 构建后，可运行 [build-appimage.sh](packaging/linux/build-appimage.sh) 打包并校验自包含 `.AppImage`：

```bash
bash packaging/linux/build-appimage.sh \
  target/release/i-love-studying \
  dist/i-love-studying-local-linux-x64.AppImage
```

## 项目结构

```text
.
├── .github/
│   ├── actions/       复用的构建环境准备与打包 Composite Actions
│   └── workflows/     CI 与 Release GitHub Actions 工作流
├── assets/icons/      应用与托盘图标
├── crates/
│   ├── ils-domain/    纯领域模型、解析、进度聚合与调度策略
│   ├── ils-storage/   路径发现、原子配置、轮转日志与 Cookie 保险库
│   ├── ils-engine/    事件驱动自动化引擎与 ArcSwap 快照发布
│   ├── ils-bridge/    本地 HTTP 控制桥（127.0.0.1:17863..17865）
│   ├── ils-platform/  显示模式探测、单实例 IPC 与跨平台托盘
│   ├── ils-webview/   WebView2 / WKWebView / WebKitGTK 宿主与 agent.js
│   ├── ils-ui/        纯原生 GPUI 0.3.0 界面与视图组件
│   └── ils-app/       二进制入口（包名与产物名仍为 i-love-studying）
├── packaging/         macOS Info.plist、Linux .desktop 与 AppImage 打包脚本
├── xtask/             工作区格式、测试布局与静态检查工具
├── Cargo.toml
├── Cargo.lock
├── LICENSE
└── README.md
```

## CI 与发布

- **CI（`.github/workflows/ci.yml`）**：在 `push`（`main`）、`pull_request` 或手动触发时，并行在 `ubuntu-24.04` 上运行 `fmt / test-layout / clippy` 门禁（`cargo fmt --all -- --check`、`cargo xtask check-test-layout`、`cargo clippy --workspace --all-targets --locked -- -D warnings`），以及在 `windows-latest`（`x64`）、`macos-latest`（`arm64`）、`ubuntu-24.04`（`x64`）上运行工作区测试与 Release 构建，执行零依赖校验（Windows `dumpbin /DEPENDENTS`、macOS `otool -L`、Linux AppImage 解包与 `ldd`），并上传 Artifact（保留 14 天）。
- **Release（`.github/workflows/release.yml`）**：推送 `v*` Tag 或手动触发时，校验 Tag 与 `Cargo.toml` 版本一致后，并行构建 Windows（`x64` `.zip`）、macOS（`arm64` / `x64` `.app.zip`）、Linux（`x64` `.AppImage`）四个产物，生成 `SHA256SUMS.txt` 并发布到 GitHub Release。包含 `-` 后缀的 Tag（如 `v0.1.1-beta.1`）会自动标记为预发布（prerelease）。

```bash
# 1. 更新 Cargo.toml 中的 version（例如 "0.1.1"）并提交
# 2. 打 Tag 并推送
git tag v0.1.1
git push origin main v0.1.1
```

## 注意事项与已知限制

- Windows 单实例机制仅对带该机制的新版可执行文件生效：升级前请先在旧版托盘菜单中点击「退出」。
- 不要在多端或多个实例上同时播放同一账号的同一课件，以免进度累计互相干扰。
- 请始终通过托盘菜单「退出」正常关闭应用，确保登录会话写回磁盘。
- 本项目仅用于个人学习辅助与技术交流，请遵守所在企业与平台的使用规定。

## 参与贡献

欢迎提交 Issue 与 Pull Request。仓库协作与代码规范见 [AGENTS.md](AGENTS.md)，提交改动前请确保以下门禁通过：

```bash
cargo xtask check
```

主要约定：
- 所有测试模块使用同级 `tests.rs` 文件（`#[cfg(test)] mod tests;`），禁止内联测试块。
- 工作区禁止 `unwrap`、`expect`、`todo`、`unimplemented` 与切片下标访问（`indexing_slicing`），Clippy 以 `-D warnings` 运行。

## 许可证

本项目基于 GNU Affero General Public License v3.0（`AGPL-3.0-only`）开源，详见 [LICENSE](LICENSE)。
