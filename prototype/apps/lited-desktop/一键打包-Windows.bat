@echo off
setlocal enabledelayedexpansion
chcp 65001 >nul
cd /d "%~dp0"
title 轻联 LiteLink - Windows 一键打包

echo ==================================================
echo    轻联 LiteLink  Windows 一键打包
echo ==================================================
echo.

REM ---------- 1. 检查 Node.js ----------
where node >nul 2>nul
if errorlevel 1 (
  echo [缺失] 未检测到 Node.js
  echo        请先安装 Node.js LTS：https://nodejs.org/
  goto :fail
)
echo [OK] Node.js 已安装

REM ---------- 2. 检查 Rust ----------
where cargo >nul 2>nul
if errorlevel 1 (
  echo [缺失] 未检测到 Rust
  echo        请先安装 Rust：https://rustup.rs/
  echo        安装时务必选择 x86_64-pc-windows-msvc 工具链
  goto :fail
)
echo [OK] Rust 已安装

REM ---------- 3. 检查 MSVC / VS 生成工具 ----------
set "VSPATH="
set "VSWHERE=%ProgramFiles(x86)%\Microsoft Visual Studio\Installer\vswhere.exe"
if exist "%VSWHERE%" (
  for /f "usebackq tokens=*" %%i in (`"%VSWHERE%" -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath`) do set "VSPATH=%%i"
)
if not defined VSPATH (
  echo [缺失] 未检测到 MSVC C++ 生成工具
  echo        请安装 Visual Studio Build Tools，勾选「使用 C++ 的桌面开发」
  echo        下载：https://visualstudio.microsoft.com/visual-cpp-build-tools/
  goto :fail
)
echo [OK] MSVC C++ 生成工具已安装

REM ---------- 4. 安装 Tauri CLI ----------
if not exist node_modules (
  echo.
  echo ==^> 安装前端构建依赖 ^(Tauri CLI^) ...
  call npm install || goto :fail
)

REM ---------- 5. 打包 ----------
echo.
echo ==^> 开始打包 Windows 安装包 ...
echo    首次编译较慢，请耐心等待（约几分钟）
echo.
call npx tauri build || goto :fail

set "OUT=%CD%\..\..\target\release\bundle"
echo.
echo ==================================================
echo    打包完成！安装包位置：
echo    MSI : %OUT%\msi\
echo    EXE : %OUT%\nsis\
echo    绿色版: %CD%\..\..\target\release\lited-desktop.exe
echo ==================================================
echo.
start "" "%OUT%"
pause
exit /b 0

:fail
echo.
echo --------------------------------------------------
echo    打包未完成，请按上面的提示安装缺失组件后重试。
echo --------------------------------------------------
echo.
pause
exit /b 1
