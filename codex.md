# Codex Meter 开发接力手册

> 面向在 macOS 上继续维护本项目的人和 Codex。更新于 2026-08-30。
> 产品介绍与用户用法看 `README.md`；本文件记录开发约束、架构、验证方式和发布边界。

## 1. 当前基线

- 主分支：`main`
- 当前源码版本：以根目录 `Cargo.toml` 的 `[package].version` 为唯一准确信息
- 当前实现：Rust 2024 edition，最低 Rust 1.85
- 桌面端：Tauri 2 + TypeScript + Vite，Node.js 24 与 CI 一致
- 支持平台：Linux x86_64、macOS arm64/x86_64、Windows x86_64
- macOS 最低版本：12.0
- Python v0.15 已冻结在 `v0.15.0` Tag 和 `legacy-python-v0.15` 分支；不要把旧运行时重新复制回 `main`
- `document.md` 是早期产品需求草稿，不是当前实现或测试的权威来源
- Homebrew 公式跟随最新稳定版，不应自动指向 Beta；因此它的版本可能暂时低于 `main`

开始工作前先执行：

```bash
git status --short --branch
git fetch --prune origin
git rev-list --left-right --count HEAD...origin/main
```

不要覆盖已有未提交改动。正常接手时应使用 `git pull --ff-only`，避免意外生成合并提交。

## 2. 从 Linux 转到 Mac

### 2.1 只迁移源码（推荐）

以 GitHub 为交接面，不要复制 Linux 的 `target/`、`desktop/node_modules/`、`desktop/dist/` 或其他构建缓存：

```bash
git clone https://github.com/DelicateNorman/codex-meter.git
cd codex-meter
git switch main
git pull --ff-only
```

当前 Linux 工作区在交接前应满足：

```bash
git status --short
git rev-parse HEAD
git rev-parse origin/main
```

第一条应无输出，后两条应一致。若存在未提交改动，应先明确审阅、提交和推送，不能只复制工作目录到 Mac。

### 2.2 是否迁移统计数据

开发代码不依赖旧机器的统计数据库。Mac 会读取自己的 `~/.codex/sessions`，并在自己的
`~/.codex-meter` 中建立数据库。默认建议保留两台机器各自的数据，不迁移原始
`~/.codex`，因为其中包含实际对话与项目内容。

如果 Mac 需要查看 Linux/远程服务器的历史，优先在 **Mac 本机** 配置可用的 SSH alias，随后运行：

```bash
ssh <alias> 'python3 --version && test -d ~/.codex/sessions'
codex-meter remote add <alias>
codex-meter remote sync
```

`remote add` 必须从准备查看数据的 Mac 执行，而不是登录远程服务器以后再执行。远程同步要求服务器有
Python 3，用它在服务器端删除 prompt、response、reasoning、命令、工具输出、Header 和凭据，只把统计元数据传回 Mac。

只有确实需要把现有 Meter 数据库整体带到 Mac 时，才迁移 `~/.codex-meter`：

1. 退出 CLI、桌面应用和所有同步任务。
2. 备份 Mac 已有的 `~/.codex-meter`，不要直接覆盖。
3. 将源机器的整个目录作为一个快照传输，包括 `meter.db`、可能存在的 `meter.db-wal`/`meter.db-shm`、`config.toml` 和 `pricing.json`。
4. 在 Mac 上运行 `codex-meter doctor` 和 `codex-meter summary --period all` 验证。

数据库中的 Linux 项目路径仍会以原路径显示；这是来源信息，不应批量改写。

## 3. macOS 开发环境

### 3.1 安装工具链

先安装 Xcode Command Line Tools 和 Homebrew，然后准备与 CI 一致的 Node.js 24：

```bash
xcode-select --install
brew install git node@24
echo 'export PATH="$(brew --prefix node@24)/bin:$PATH"' >> ~/.zshrc
exec zsh
```

通过 rustup 安装 Rust，并补齐格式化与静态检查组件：

```bash
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
source "$HOME/.cargo/env"
rustup default stable
rustup component add rustfmt clippy
```

验证环境：

```bash
uname -m                 # Apple Silicon 应为 arm64；Intel 应为 x86_64
xcode-select -p
rustc --version          # 必须 >= 1.85
cargo --version
node --version           # 建议 v24.x
npm --version
```

不要用 `sudo cargo` 或 `sudo npm`。Apple Silicon 的 Homebrew 通常位于 `/opt/homebrew`，Intel 通常位于
`/usr/local`；不要在脚本里写死其中一个路径。

### 3.2 首次验证 CLI

```bash
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --all-targets --locked
cargo build --release --locked
./target/release/codex-meter --version
./target/release/codex-meter --no-color demo
./target/release/codex-meter doctor
```

平时开发优先直接运行 `target/debug/codex-meter` 或 `target/release/codex-meter`，避免它与 Homebrew、
`~/.local/bin` 或旧版程序互相遮蔽。出现版本不一致时检查：

```bash
type -a codex-meter
command -v codex-meter
codex-meter --version
./target/release/codex-meter --version
```

如需隔离开发数据库，不污染真实历史：

```bash
export CODEX_METER_HOME="$PWD/target/dev-meter-home"
cargo run -- doctor
cargo run -- summary --period all
```

保留默认 `CODEX_HOME` 即可读取 Mac 的 `~/.codex/sessions`；也可以显式设置一个测试目录。

### 3.3 首次验证桌面端

```bash
cd desktop
npm ci
npm run build
npx playwright install chromium
npm run test:e2e
npm run tauri dev
```

`tauri dev` 会继承启动它的终端环境。若希望桌面调试使用隔离数据库：

```bash
cd desktop
CODEX_METER_HOME="$PWD/../target/dev-desktop-home" npm run tauri dev
```

构建原生应用和 DMG：

```bash
cd desktop
npm run tauri -- build --bundles app,dmg
```

产物位置：

```text
desktop/src-tauri/target/release/bundle/macos/Codex Meter.app
desktop/src-tauri/target/release/bundle/dmg/*.dmg
```

Finder 启动的 App 不一定继承交互式 shell 的 `PATH`。程序已经搜索 Homebrew、Cargo、Volta、FNM、NVM、
npm-global 和 `~/.local/bin` 的常见路径；如果周额度显示“找不到 Codex”，仍应先在 Terminal 验证
`command -v codex` 和 `codex --version`。

## 4. 架构地图

### 4.1 Rust 核心

| 路径 | 职责 |
|---|---|
| `src/main.rs`、`src/cli.rs` | CLI 入口、参数和子命令编排 |
| `src/collector.rs` | 发现并增量解析 Codex Rollout JSONL |
| `src/storage.rs` | SQLite schema、迁移、查询、聚合与价格回填 |
| `src/models.rs` | Session、Turn、LLM Call、Tool Call 数据模型 |
| `src/pricing.rs` | 内置/本地价格目录、校验和与在线更新 |
| `src/quota.rs` | 通过 Codex App Server 读取真实周额度 |
| `src/remote.rs` | SSH 发现、服务器端脱敏、压缩元数据同步和进度 |
| `src/analytics.rs` | 缓存、重试、延迟、吞吐与成本分析 |
| `src/interactive.rs`、`src/tui.rs` | 键盘交互和终端渲染 |
| `src/network.rs`、`src/proxy.rs` | 不保存正文的网络诊断与显式 TLS 诊断 |
| `src/otlp.rs`、`src/app_server.rs` | 实时数据适配器 |
| `src/desktop.rs` | CLI/桌面共享的应用服务层 |

数据库继续按照 `Session → Turn → LLM Call / Tool Call` 建模。不能退化成只有 Turn 总量，否则 TTFT、
吞吐、重试、缓存和多次模型调用都会失真。

### 4.2 macOS 桌面端

| 路径 | 职责 |
|---|---|
| `desktop/src/main.ts` | Overview、History、Insights、Sessions、Settings 的状态和交互 |
| `desktop/src/styles.css` | macOS 风格、毛玻璃、响应式、浅色/深色与无障碍样式 |
| `desktop/src-tauri/src/lib.rs` | Tauri commands、后台刷新、远程并发与取消 |
| `desktop/src-tauri/tauri.conf.json` | 窗口、权限、Bundle、图标和 macOS 目标配置 |
| `desktop/e2e/desktop.spec.ts` | 快捷键、筛选、账户开关、无障碍与截图回归 |

桌面端和 CLI 必须共享同一 Rust collector、privacy filter、pricing catalog、SQLite schema 和 SSH
synchronizer，不能在 TypeScript 中复制一套统计逻辑。

## 5. 不可破坏的产品约束

### 5.1 隐私

Codex Meter 只能持久化统计元数据。以下内容绝不能进入数据库、WAL、日志、远程缓存、导出文件或错误信息：

- prompt、response、reasoning 正文
- 源代码、shell 命令、工具输入/输出
- Authorization/Header、Cookie、API Key、Token 和认证文件

抓包默认只记录目标、方向、包长/字节数和时间，不做 TLS 解密。TLS 诊断必须继续要求
`--acknowledge-sensitive`，不得暗中扩大权限。

### 5.2 数据安全

- 安装、升级、回滚和首次启动不得删除或重建用户的 `~/.codex-meter`。
- schema 变更必须使用向前迁移，并对旧数据库副本做升级测试。
- 测试默认使用临时目录或 `target/` 下的隔离 Home；不要拿真实用户数据库做写入测试。
- 修改历史价格回填时，必须分别验证 day/week/month/all，避免“所有时间与本月价格异常接近”的回归。
- `N/A` 必须区分缺少模型名、官方未公布价格和暂不支持；历史估价必须明确标识。

### 5.3 兼容性与体验

- Linux/macOS 使用原生 PTY；Windows 使用原生 Console/ConPTY，退出时必须恢复终端状态。
- `/` 面板允许输入，`Esc` 先关闭面板；面板内的 `q` 不得直接退出程序。
- Project 默认 All projects，项目列表按最近使用时间排序。
- 启动先显示缓存数据库结果，再后台更新本地 Rollout、周额度和远程来源。
- 多远程来源并行同步且可取消；失败不能使已有本地数据不可用。
- 桌面快捷键至少保留 `⌘R`、`⌘,`、`⌘1`/`⌘2`/`⌘3`。

## 6. 修改后的验证矩阵

### 6.1 所有 Rust 修改

```bash
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --all-targets --locked
cargo build --release --locked
```

涉及启动、导入或内存的修改再执行：

```bash
python3 tests/performance_budget.py \
  --binary target/release/codex-meter \
  --enforce \
  --output target/performance-budget.json
```

这里的 Python 只是测试驱动器，不是产品运行时依赖。

### 6.2 TUI、键盘或终端渲染修改

```bash
python3 tests/interactive_pty_smoke.py target/release/codex-meter
```

至少手工在 macOS Terminal 中检查：上下左右、Enter、Space、`/`、输入过滤、`Esc`、`q`、窗口缩放和短窗口裁剪。

### 6.3 桌面修改

```bash
cd desktop
npm ci
npm run build
npm run test:e2e
cd ..
cargo clippy --manifest-path desktop/src-tauri/Cargo.toml \
  --all-targets --locked -- -D warnings
```

有意修改视觉后才运行 `npm run test:e2e:update`，并人工审阅浅色和深色截图，不能为了让 CI 变绿而盲目更新基线。

原生功能还要执行 App/DMG 构建，并验证：

```bash
sh tests/desktop_first_launch.sh \
  "desktop/src-tauri/target/release/bundle/macos/Codex Meter.app/Contents/MacOS/codex-meter-desktop"
```

### 6.4 安装、数据库或发布修改

- 执行 `tests/install_unix_acceptance.sh` 对应流程。
- 对升级前后的历史 manifest 做精确比较。
- 校验损坏下载会被 SHA-256 拒绝，回滚能恢复旧程序。
- 推送前确认 GitHub 的 Rust、macOS desktop、Homebrew 工作流全部通过。

CI 是跨平台事实来源；仅在 Apple Silicon 本机通过，不代表 Intel Mac、Linux 或 Windows 已通过。

## 7. 版本与发布

根 `Cargo.toml` 是版本号唯一来源。修改版本后运行：

```bash
node scripts/sync-versions.mjs --write
node scripts/sync-versions.mjs --check
```

该脚本同步桌面 `package.json`/lockfile、桌面 Cargo、Tauri 配置以及 Unix/PowerShell 安装器。不要手动留下多个不同版本号。

正式发版顺序：

1. 更新根 `Cargo.toml`、`CHANGELOG.md` 和对应的 `release-notes/vX.Y.Z.md`。
2. 运行版本同步和完整测试；确认工作区只包含预期改动。
3. 提交并推送 `main`，等待所有必需 CI 通过。
4. 只有在明确获得“对外发布”授权后，才创建并推送 `vX.Y.Z` Tag；Tag 会触发公开 GitHub Release。
5. Release 完成后，用真实公开文件执行安装与首次启动验证。
6. 稳定版发布成功并取得最终 SHA-256 后，再更新本仓库 Homebrew formula 和独立的
   `DelicateNorman/homebrew-codex-meter` Tap。

不要让 Homebrew 先引用尚不存在的 Release，也不要把预发布版悄悄标成稳定版。

## 8. 签名、公证和 Mac App Store 边界

本地开发可以生成 ad-hoc signed App/DMG，但浏览器下载的公开版本只有经过 Developer ID 签名与 Apple
公证后，才能正常通过 Gatekeeper。稳定 Tag 的工作流会在签名材料缺失时失败，这是故意的发布保护。

GitHub Actions 需要以下 Apple secrets：

- `APPLE_CERTIFICATE`
- `APPLE_CERTIFICATE_PASSWORD`
- `APPLE_ID`
- `APPLE_PASSWORD`
- `APPLE_TEAM_ID`

Windows 对外发布需要：

- `WINDOWS_CERTIFICATE`
- `WINDOWS_CERTIFICATE_PASSWORD`

证书、`.p12`、`.pfx`、密码和临时 keychain 绝不能提交到仓库。具体步骤看 `docs/release-signing.md`。

当前桌面配置使用透明窗口、Overlay title bar、`windowBackground` 和 `macOSPrivateApi`。如果未来提交 Mac
App Store，必须另做兼容性与审核评估，不能把 Developer ID 公证等同于 App Store 合规。

## 9. 当前重点与已知边界

- 优先在真实 Mac 上继续打磨桌面端，而不是重写 Rust 核心。
- 重点观察 Finder 启动 PATH、周额度 App Server、SSH alias、休眠/唤醒后的刷新和浅色/深色切换。
- 价格目录变化快；只采用可核验的官方价格，没有官方价格的模型继续显示清楚的 N/A 原因。
- Codex Rollout/App Server 字段可能变化；解析器应忽略未知字段并通过能力检测降级，不应因一个新字段导致全部导入失败。
- Homebrew Tap 与主仓库是两个仓库；更新公式时要在两个位置校验版本、URL 和 SHA-256。
- 任何性能优化都不能以删除功能、隐私检查、回滚能力或跨平台支持为代价。

## 10. 每次交付前的最短清单

```text
[ ] git diff 已人工审阅，没有覆盖用户改动
[ ] Rust fmt / clippy / test 通过
[ ] 相关桌面 build / e2e / screenshot / accessibility 通过
[ ] 使用隔离数据验证，不损坏 ~/.codex-meter
[ ] 敏感文本没有写入数据库、WAL、日志和同步产物
[ ] day/week/month/all 与项目/账号筛选结果保持一致
[ ] 版本号由 Cargo.toml 同步，无重复漂移
[ ] macOS arm64/x86_64 与其他平台 CI 均通过
[ ] 未经明确授权，没有创建 Tag、Release 或发布安装包
```

发生文档冲突时，优先级为：实际代码与测试 → CI workflow → 本文件 → `README.md`/用户指南 → 早期 `document.md`。
