#!/usr/bin/env bash
# 轻联 LiteLink · macOS 构建脚本
# 用法：在 macOS 上于本目录执行  ./build-macos.sh
# 产出：target/release/bundle/macos/轻联 LiteLink.app
#       target/release/bundle/dmg/轻联 LiteLink_0.1.0_*.dmg
set -euo pipefail

cd "$(dirname "$0")"

echo "==> 检查构建依赖"
command -v node >/dev/null 2>&1 || { echo "缺少 Node.js（https://nodejs.org/），请先安装"; exit 1; }
command -v cargo >/dev/null 2>&1 || { echo "缺少 Rust（https://rustup.rs/），请先安装"; exit 1; }
xcode-select -p >/dev/null 2>&1 || { echo "缺少 Xcode 命令行工具，请执行: xcode-select --install"; exit 1; }

echo "==> 安装前端构建依赖（Tauri CLI）"
if [ ! -d node_modules ]; then
  npm install
fi

echo "==> 生成应用图标（如需）"
if [ ! -f icons/icon.icns ]; then
  python3 make_icon.py
  npx tauri icon icon-source.png
fi

echo "==> 开始打包（release）"
npx tauri build

echo
echo "==> 完成。产物位置："
echo "    target/release/bundle/macos/轻联 LiteLink.app"
echo "    target/release/bundle/dmg/*.dmg"
echo
echo "首次运行请在「系统设置 → 隐私与安全性 → 屏幕录制」中为「轻联 LiteLink」授权，否则画面为黑屏。"
