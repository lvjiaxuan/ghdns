# 构建脚本：cargo test → tauri build（NSIS 安装包）。
# 用法：powershell -ExecutionPolicy Bypass -File scripts\build.ps1 [-SkipTests] [-Dev]
param(
  [switch]$SkipTests,
  [switch]$Dev
)

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root

if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) {
  Write-Error "未找到 cargo，请先安装 Rust 工具链（https://rustup.rs）"
}

if ($Dev) {
  pnpm tauri dev
  exit $LASTEXITCODE
}

if (-not $SkipTests) {
  Write-Host "==> cargo test -p ghdns-core"
  cargo test -p ghdns-core
  if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
}

Write-Host "==> pnpm tsc --noEmit"
pnpm tsc --noEmit
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

Write-Host "==> pnpm tauri build"
pnpm tauri build
exit $LASTEXITCODE
