# ghdns

基于 [Tauri 2](https://tauri.app) 的 Windows 桌面应用：更换 DNS 解析 GitHub 系域名，从解析出的 IP 里挑 **443 端口可达且延迟最低** 的，写入 hosts，并定时重测。

核心逻辑用 Rust 重写，不依赖 dnspick 二进制；dnspick（fork）仅作功能参考。

## 功能

- **端口连通性面板**：每轮测试并行查询各 DNS 服务器（UDP / DoT / DoH / DoH3），汇总唯一 IP，对 `IP × 端口` 做 TCP 连接测速，表格支持按域名 / 端口 / 仅可达筛选与延迟排序。
- **最优 IP**：每个域名取可达且延迟最低的 IP（延迟相同取数值更小的 IP），与上一轮比对并在界面上标出变化。
- **hosts 写入 / 查看 / 清除**：只维护 `# --- ghdns start ---` … `# --- ghdns end ---` 区块，文件其余内容原样保留；写入采用临时文件替换并回读校验，再执行 `ipconfig /flushdns`。顺带清理 dnspick 的旧区块。轮询自动写入仅在 IP 集合变化时才改文件。
- **轮询**：Rust 侧定时任务，窗口隐藏到托盘后继续运行；支持停止、立即执行、修改间隔。
- **系统托盘**：左键显示窗口，菜单提供立即测试 / 开始·停止轮询 / 写入 hosts / 退出；图标三态（空闲灰、运行中青绿、上轮无可达 IP 红）。
- **配置可视化编辑**：DNS 服务器、域名、设置都在界面里改，保存在 `%APPDATA%\ghdns\`。

## 环境要求

- Windows 10 / 11，WebView2 Runtime（安装包内置引导程序）
- [Rust 工具链](https://rustup.rs)（stable-msvc）
- Visual Studio 2022 Build Tools（勾选“使用 C++ 的桌面开发”工作负载，含 MSVC 与 Windows SDK）
- Node.js + pnpm

## 开发

```powershell
pnpm install
pnpm tauri dev      # 开发模式；或 powershell -ExecutionPolicy Bypass -File scripts\build.ps1 -Dev
```

`tauri dev` 同样以管理员身份运行（清单要求 `requireAdministrator`），启动时会弹出 UAC。

> 在 Git Bash 里直接运行 `cargo` 时，PATH 中的 `link.exe` 可能被 Git 自带的 coreutils `link` 抢占，
> 导致 `link: extra operand` 之类的错误。请把 MSVC 的 `bin\Hostx64\x64` 目录放到 PATH 最前面，或改用 PowerShell / `scripts\build.ps1`。

## 构建与测试

```powershell
cargo test -p ghdns-core             # 核心库单元测试
pnpm tsc --noEmit                    # 前端类型检查
powershell -ExecutionPolicy Bypass -File scripts\build.ps1   # 测试 + 类型检查 + tauri build
```

产物为 `src-tauri\target\release\bundle\nsis\ghdns_x.y.z_x64-setup.exe`。安装包未签名，首次安装会出现 SmartScreen 提示。

crates.io 在部分网络下无法直连，项目通过 `.cargo/config.toml` 使用中科大镜像；不需要时删除该文件即可。

## 配置文件

目录：`%APPDATA%\ghdns\`

| 文件 | 内容 |
| --- | --- |
| `config.toml` | `[[servers]]`（name / address / protocol）与 `[[domains]]`（name / category）。默认导入东京 / 香港 / 澳门 / 台湾 4 台 UDP 服务器、阿里 DoH / 腾讯 DoH / 百度 UDP 3 台公共 DNS 预设和 8 个 GitHub 系域名 |
| `settings.toml` | 轮询间隔、端口、每域名查询次数、超时、并发、自动写入、变化通知、包含系统 DNS、关闭到托盘、主题 |
| `history.jsonl` | 每次写入 / 清除 hosts 的记录，可在 hosts 页恢复 |

日志：`%LOCALAPPDATA%\ghdns\logs\ghdns.log.YYYY-MM-DD`。

## 一轮测试的流程

1. 每台 DNS 服务器一个任务（信号量限并发），先对第一个域名预热一次（不计分），再依次对每个域名查询 N 次 A 记录；连续 5 次失败判定不可达，跳过剩余查询。
2. 合并所有服务器返回的唯一 IP，对每个 `IP × 端口` 做一次 TCP connect，记录耗时。
3. 每个域名选出最优 IP，与上一轮比较生成变化列表；按设置决定是否自动写入 hosts、是否通知。

## 项目结构

```
crates/ghdns-core      纯 Rust 库：dns（hickory 0.25）/ ports / hosts / sysdns / config / round
src-tauri              Tauri 应用：state / runner / polling / tray / hosts_ops / commands
src                    React 19 + TypeScript + UnoCSS + shadcn/ui
```

## 说明

- 整个应用以管理员运行（写 hosts、`ipconfig /flushdns` 需要），每次启动一次 UAC。
- DoH3 / QUIC 在部分网络会被封锁，面板会如实显示为不可达。
- 暂不包含：自动更新、开机自启、手动固定 IP、历史延迟曲线、多语言。
