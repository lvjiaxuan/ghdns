# ghdns：基于 Tauri 2 的 Windows 桌面版（Rust 重写核心）

## Context

`dnspick`（fork）解决的场景：公司内网不能科学上网，GFW 对部分 IP 抖动限流，需要换 DNS 拿到不同 IP，挑 443 可达且延迟最低的 IP 固定到 hosts，并定时重测。CLI 用起来要敲命令、看终端表格，hosts 写入失败也不直观。

目标：新建独立项目 **`ghdns`**（`D:\Repos_gh\ghdns`，GitHub `lvjiaxuan/ghdns`），用 Tauri 2 做 Windows 桌面应用，**核心逻辑用 Rust 重写**（不依赖 dnspick 二进制、不共享代码，dnspick 仅作功能参考）。v1 覆盖 fork 的四个 feature：端口连通性面板、hosts 写入/查看/清除、轮询自动测试、配置可视化编辑；系统托盘常驻；整个应用以管理员运行；界面仅中文，深色为主可切浅色。

## 架构

```
┌────────────────────────── WebView2 (React + TS + UnoCSS + shadcn/ui) ──────────────────────────┐
│ pages: 仪表盘 / DNS 服务器 / 域名 / hosts / 设置                                              │
│ 订阅 Rust 事件（round:* / poll:state / hosts:updated），调用 invoke 命令                      │
└──────────────────────────────────┬────────────────────────────────────────────────────────────┘
                                   │ Tauri commands + events
┌──────────────────────────────────┴────────────────────────────────────────────────────────────┐
│ src-tauri：AppState、轮询调度(tokio)、托盘、通知、日志、配置读写、提权清单                       │
│                                                                                                  │
│ crates/ghdns-core（纯库，无 tauri 依赖，可单测）                                                  │
│   dns.rs   hickory-proto 0.25：UDP / DoT / DoH / DoH3 查询，超时、预热、连续失败熔断            │
│   ports.rs TCP connect 延迟测试（信号量限并发）                                                   │
│   hosts.rs ghdns 区块构建/剥离/原子写入/回读校验，顺带清理 dnspick 旧区块，ipconfig /flushdns   │
│   sysdns.rs ipconfig crate 读取系统 DNS                                                           │
│   config.rs TOML 配置与设置                                                                       │
└──────────────────────────────────────────────────────────────────────────────────────────────────┘
```

## 关键依赖（已核对文档）

- **hickory-proto `=0.25`**，features `tokio, tls-ring, https-ring, quic-ring, h3-ring, webpki-roots, rustls-platform-verifier`。注意 0.26 已把传输层拆出该 crate，必须锁 0.25；各连接的构造签名在实现时以 docs.rs 0.25 为准（`UdpClientConnection` / `TlsClientConnection` / `HttpsClientConnection` / `QuicClientConnection` / `H3ClientConnection` + `TokioAsyncClient`，流式传输用 `DnsMultiplexer`）。
- **ipconfig 0.3**：`get_adapters()` → 过滤 Up 状态 → `dns_servers()` 取 IPv4，替代 PowerShell。
- Tauri 2：core `TrayIconBuilder`（托盘+菜单）、`tauri-plugin-single-instance`、`tauri-plugin-notification`、`tauri-plugin-opener`；CLI 用 npm 包 `@tauri-apps/cli`（免 cargo install）。
- 管理员运行：`build.rs` 中 `tauri_build::WindowsAttributes::new().app_manifest(MANIFEST)`，清单 = Tauri 默认清单（保留 Common-Controls、DPI 感知）+ `requestedExecutionLevel level="requireAdministrator"`。
- 前端：Vite + React 19 + TS；`unocss` + `@unocss/preset-wind3` + `unocss-preset-shadcn` + `unocss-preset-animations` + `@unocss/reset`；shadcn/ui 走 `components.json`（`cssVariables: true`，`style: new-york`）；`lucide-react`、`zustand`、`@tanstack/react-table`、`clsx` + `tailwind-merge`。实现前端前先加载 `modern-web-guidance` skill。

## 项目结构

```
D:\Repos_gh\ghdns\
├── package.json / vite.config.ts / tsconfig.json / uno.config.ts / index.html
├── src/
│   ├── lib/tauri.ts            # 命令封装 + 事件订阅（带类型）
│   ├── lib/types.ts            # 与 Rust model 对应的 TS 类型
│   ├── stores/                 # zustand：round、poll、hosts、settings
│   ├── components/ui/          # shadcn 组件
│   ├── components/layout/      # Sidebar（左下角：轮询状态灯 + 版本）、ThemeToggle
│   ├── components/dashboard/   # RoundStatusBar、DomainBestCard、IpTable、LatencyBadge
│   └── pages/                  # Dashboard、Servers、Domains、Hosts、Settings
├── crates/ghdns-core/src/      # model.rs dns.rs ports.rs hosts.rs sysdns.rs config.rs
├── src-tauri/
│   ├── build.rs / tauri.conf.json / capabilities/default.json
│   ├── windows/app.manifest    # requireAdministrator
│   ├── icons/                  # app icon + tray-idle / tray-active / tray-error
│   └── src/                    # main.rs state.rs commands.rs polling.rs tray.rs
├── scripts/build.ps1           # cargo test + tauri build
└── README.md
```

## 核心行为（与 fork 对齐 + 改进）

1. **一轮测试**：每个 DNS 服务器一个 tokio 任务（信号量限并发），任务内顺序查询各域名 N 次，首次预热不计分，连续 5 次失败判定不可达跳过剩余；每完成一次查询发 `round:progress`。汇总所有服务器解析出的唯一 IP，对 `IP × 端口` 做 TCP `connect_timeout`，得到延迟。
2. **最优 IP**：每个域名取可达且延迟最低的 IP（相同延迟按 IP 字典序），输出 `best[]`，并与上一轮比对生成 `changes[]`（界面显示 ↑↓、触发通知）。
3. **hosts 写入**（`%SystemRoot%\System32\drivers\etc\hosts`）：剥离 `# --- ghdns start/end ---` 与 `# --- dnspick start/end ---` 区块，追加新区块（`# latency 50ms` + `IP 域名`），写临时文件→rename→回读校验，再 `ipconfig /flushdns`（`CREATE_NO_WINDOW`）。**改进**：轮询自动写入时仅当 IP 集合变化才写，避免每轮无意义改文件；手动点击"写入"则总是写。
4. **清除**：仅剥离上述两种区块，其它内容原样保留（按行处理，兼容 CRLF）。
5. **系统 DNS**：作为 `is_system` 服务器自动加入（设置里可关），名称"系统 DNS 1/2"。
6. **轮询**：Rust 侧 tokio 定时任务（不依赖前端页面是否显示），支持停止/立即执行/改间隔；窗口隐藏到托盘后继续运行。

## Tauri 层

- **事件**：`round:started{round,servers,domains,total}`、`round:progress{domain,completed,total}`、`round:log{level,message}`、`round:finished{report}`、`round:cancelled`、`round:failed{message}`、`poll:state{running,interval_min,next_run_at}`、`hosts:updated{block,entries,updated_at}`。
- **命令**：`run_round(opts)`、`cancel_round()`、`start_polling(min)`、`stop_polling()`、`get_state()`、`get_config()/save_config()/reset_config()`、`get_settings()/save_settings()`、`get_hosts()`、`write_hosts()`、`clear_hosts()`、`flush_dns()`、`get_history()/restore_history(id)`、`open_hosts_file()/open_config_dir()`。
- **配置**（`%APPDATA%\ghdns\`）：
  - `config.toml`：`[[servers]] name/address/protocol(udp|dot|doh|doh3)`，默认导入你现在的东京/香港/澳门/台湾 4 台；`[[domains]] name/category`，默认 github 系 9 个域名。
  - `settings.toml`：`poll_interval_min=5`、`ports=[443]`、`queries_per_domain=3`、`timeout_ms=2000`、`concurrency=16`、`auto_write_hosts=false`、`notify_on_change=true`、`include_system_dns=true`、`close_to_tray=true`、`theme="dark"`。
  - `history.jsonl`：每次写入/清除记录条目，支持恢复上一版。
- **托盘**：左键显示窗口；菜单：显示主窗口 / 立即测试 / 开始·停止轮询 / 写入 hosts / 退出；图标三态（空闲灰、轮询中绿、异常红），tooltip 显示状态与下次执行时间。关闭窗口默认隐藏到托盘（设置可改）。
- **通知**：Rust 侧发 Windows toast（最优 IP 变化、hosts 已更新）。若提权进程 toast 不显示，回退为托盘 tooltip + 任务栏闪烁。
- **其它**：单实例（二次启动聚焦已有窗口）；`tracing` 滚动日志到 `%LOCALAPPDATA%\ghdns\logs`。

## 前端设计

- 整体：左侧导航（仪表盘/DNS 服务器/域名/hosts/设置），左下角状态灯 + 版本；内容区卡片式，圆角、细边框，强调色青绿。
- **仪表盘**：顶部状态条（空闲/测试中/轮询中、进度条、下次执行倒计时、立即测试/取消）；KPI（可达 IP 数、平均最优延迟、hosts 条目数、本轮耗时）；每个域名一张"最优 IP"卡片（IP 等宽字体、延迟徽标、端口 chips、较上轮变化、复制/写入 hosts）；下方 IP 明细表（域名、IP、端口、延迟、状态、来源 DNS，支持按域名/端口/仅可达筛选与延迟排序）。延迟着色：<80ms 绿、<200ms 黄、其余红，失败灰。
- **DNS 服务器**：表格（启用、名称、地址、协议徽标、系统标记、最近成功率/平均延迟）+ 添加/编辑对话框（按协议给出地址格式提示）。
- **域名**：列表（分类 chip、启用开关、增删）。
- **hosts**：文件路径、当前区块预览、写入最优 IP / 清除 ghdns 区块 / 打开文件 / 刷新 DNS 缓存、历史记录与恢复。
- **设置**：轮询间隔、端口、查询次数/超时/并发、自动写入、变化通知、包含系统 DNS、关闭到托盘、主题（深色/浅色/跟随系统，切换 `.dark` class）。

## 实施步骤

0. **环境（需你确认后执行）**：`winget install Microsoft.VisualStudio.2022.BuildTools`（含 `Microsoft.VisualStudio.Workload.VCTools`）→ `winget install Rustlang.Rustup` → 验证 `cargo -V`、`pnpm -V`（Node 26 已有，pnpm 通过 corepack 启用）。
1. **脚手架**：`D:\Repos_gh\ghdns` 下 `pnpm create tauri-app`（react-ts），接入 UnoCSS + shadcn/ui，生成图标（`pnpm tauri icon`），`git init`。不自动创建远程仓库。
2. **ghdns-core**：model → config → dns → ports → hosts → sysdns，每个模块带单测（hosts 剥离含 dnspick 旧区块与 CRLF；最优 IP 选取；配置往返）。
3. **src-tauri**：state/commands → polling → tray → 通知 → 日志 → 提权清单 → 单实例。
4. **前端**：布局与主题 → 仪表盘 → 服务器/域名 → hosts → 设置。
5. **构建验证**：`cargo test -p ghdns-core` → `pnpm tauri dev` 跑通 → `pnpm tauri build` 产出 NSIS 安装包（未签名，首次安装会有 SmartScreen 提示）。
6. README；远程仓库（`gh repo create lvjiaxuan/ghdns`）在你确认后再创建并推送。

## 验证

- 单测：`cargo test -p ghdns-core` 全绿；`pnpm tsc --noEmit` 无错误。
- 手动 E2E（管理员运行）：用默认 4 台东亚服务器 + 系统 DNS、github 域名、端口 443,22 跑一轮 → 进度条实时推进、表格出现延迟着色 → 点击"写入 hosts" → 检查 hosts 区块、`ipconfig /flushdns` 成功、`ping github.com` 解析到写入的 IP → 清除后区块消失 → 开启 1 分钟轮询 + 自动写入，改窗口到托盘，确认仍按时执行且 toast 正常 → 托盘菜单各项可用、关闭窗口隐藏、再次启动聚焦原实例 → 安装包安装后启动出现 UAC 并正常工作。

## 风险与说明

- hickory 0.25 各传输的构造签名与 0.24 有差异，实现时以 docs.rs 0.25 为准；首次编译 hickory/rustls/quinn 耗时数分钟。
- DoH3/QUIC 在公司网络可能被封，面板会如实显示为不可达（这正是测试目的）。
- 整个应用提权运行：每次启动一次 UAC；拖放文件到窗口不可用（本应用不需要）。
- 不在 v1：自动更新、开机自启（提权应用需计划任务）、手动固定 IP 覆盖最优、历史延迟曲线、多语言。