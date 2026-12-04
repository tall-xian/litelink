# 轻联 LiteLink · Windows 构建脚本
# 用法：在 Windows 上以 PowerShell 于本目录执行  .\build-windows.ps1
# 产出：target\release\bundle\msi\轻联 LiteLink_0.1.0_x64_en-US.msi
#       target\release\bundle\nsis\轻联 LiteLink_0.1.0_x64-setup.exe
#       target\release\lited-desktop.exe（绿色版可执行文件）
$ErrorActionPreference = "Stop"
Set-Location -Path $PSScriptRoot

Write-Host "==> 检查构建依赖"
$missing = @()
if (-not (Get-Command node -ErrorAction SilentlyContinue)) { $missing += "Node.js (https://nodejs.org/)" }
if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) { $missing += "Rust MSVC 工具链 (https://rustup.rs/, 安装时选择 x86_64-pc-windows-msvc)" }
if ($missing.Count -gt 0) {
    Write-Host "缺少以下依赖，请先安装：" -ForegroundColor Red
    $missing | ForEach-Object { Write-Host "  - $_" }
    exit 1
}

# 检查 MSVC 链接器（Visual Studio Build Tools 的 C++ 组件）
$vswhere = "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe"
if (Test-Path $vswhere) {
    $vc = & $vswhere -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
    if (-not $vc) {
        Write-Host "未检测到 MSVC C++ 生成工具，请安装 Visual Studio Build Tools 的「使用 C++ 的桌面开发」工作负载。" -ForegroundColor Yellow
    }
} else {
    Write-Host "未检测到 Visual Studio Installer；若后续链接失败，请安装 VS Build Tools 的 C++ 组件。" -ForegroundColor Yellow
}

Write-Host "==> 安装前端构建依赖（Tauri CLI）"
if (-not (Test-Path "node_modules")) {
    npm install
}

Write-Host "==> 生成应用图标（如需）"
if (-not (Test-Path "icons\icon.ico")) {
    python make_icon.py
    npx tauri icon icon-source.png
}

Write-Host "==> 开始打包（release）"
npx tauri build

Write-Host ""
Write-Host "==> 完成。产物位置：" -ForegroundColor Green
Write-Host "    target\release\bundle\msi\*.msi"
Write-Host "    target\release\bundle\nsis\*-setup.exe"
Write-Host "    target\release\lited-desktop.exe"
Write-Host ""
Write-Host "说明：Windows 10/11 自带 WebView2 运行时；若目标为 Win7/8，请安装 WebView2 运行时后再运行安装包。"
Write-Host "屏幕采集无需额外授权（DXGI/GDI，Windows Graphics Capture）。"
