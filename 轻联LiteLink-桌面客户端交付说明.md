# 轻联 LiteLink · 桌面客户端交付说明（Windows / macOS）

> 交付日期：2026-12-04
> 交付形态：**Tauri 2 跨平台桌面应用**（一套 Rust 代码，打包 Windows 与 macOS）
> 参考形态：UU 远程 / RustDesk —— 每台设备同时是「被控端」与「主控端」
> 依据文档：《轻联LiteLink-技术路线与架构设计》§4.3 / §6.2、D 套技术路线（Tauri 2 作为管理壳）

---

## 1. 这一版交付了什么

把上一版「Web 控制台原型」升级为**可安装的桌面软件**：双击图标即运行，界面为原生窗口，
画面来源改为**真实屏幕采集**（macOS ScreenCaptureKit / Windows Graphics Capture）。

| 交付项 | 状态 | 位置 |
|---|---|---|
| 桌面客户端工程（Tauri 2 + 复用既有 Rust 内核） | ✅ | `prototype/apps/lited-desktop/` |
| 真实屏幕采集（xcap 0.9.11 跨平台封装） | ✅ | `src/capture.rs` |
| Tauri 应用入口 + IPC 命令 + 会话线程 | ✅ | `src/main.rs` |
| 桌面端界面（5 视图，Tauri IPC 版） | ✅ | `ui/{index.html,styles.css,app.js}` |
| 应用图标（png / icns / ico） | ✅ | `icons/` |
| **macOS 可运行包** | ✅ 已验证 | `target/release/bundle/macos/轻联 LiteLink.app` |
| **macOS 安装包（DMG）** | ✅ | `target/release/bundle/dmg/轻联 LiteLink_0.1.0_aarch64.dmg` |
| Windows 构建脚本（需在 Windows 机器执行） | ✅ | `build-windows.ps1` |
| macOS 一键构建脚本 | ✅ | `build-macos.sh` |

一句话：**macOS 上可以直接双击运行；Windows 上执行一条脚本即可产出安装包。**

---

## 2. 快速开始

### 2.1 macOS（本机已验证）

```bash
# 方式 A：直接用已打好的包
open "prototype/target/release/bundle/macos/轻联 LiteLink.app"
# 或双击 DMG 安装
open "prototype/target/release/bundle/dmg/轻联 LiteLink_0.1.0_aarch64.dmg"

# 方式 B：从源码重新构建
cd prototype/apps/lited-desktop
./build-macos.sh
```

> ⚠️ **首次运行必须授权屏幕录制**：`系统设置 → 隐私与安全性 → 屏幕录制` 勾选「轻联 LiteLink」，
> 然后**退出并重新打开**应用，否则采集到的是黑屏。这是 macOS 对屏幕捕获的强制要求，非缺陷。

### 2.2 Windows（在 Windows 机器上执行）

```powershell
# 前置：安装 Rust（选 x86_64-pc-windows-msvc）、Node.js、VS Build Tools 的「使用 C++ 的桌面开发」
cd prototype\apps\lited-desktop
.\build-windows.ps1
```

产物：
- `target\release\bundle\msi\轻联 LiteLink_0.1.0_x64_en-US.msi`
- `target\release\bundle\nsis\轻联 LiteLink_0.1.0_x64-setup.exe`
- `target\release\lited-desktop.exe`（绿色版）

> Windows 10/11 自带 WebView2 运行时；屏幕采集通过 **Windows Graphics Capture（WGC，DXGI 加速）**，
> 无需额外授权。

### 2.3 使用方式（单机自连演示）

桌面端每台设备同时是"被控端 + 主控端"，本版为**单机自连演示**（无真实 P2P，见 §5 边界）：

1. 打开应用 → **工作台**页显示本机连接码（3-3-3 分组）与临时密码；
2. 点「连接本机（自连演示）」→ 或把连接码/密码填入右侧表单再点「连接」；
3. 进入**会话**页：看到**本机真实屏幕**推流、连接状态机、链路徽章、实时统计、画质切换、权限矩阵、网络模拟。

---

## 3. 界面与功能（桌面版）

| 视图 | 功能 |
|---|---|
| **工作台** | 本机连接码 + 临时密码（可刷新）；采集后端与显示器信息；发起连接 |
| **设备** | 本机设备卡片 + 各显示器卡片（分辨率/主副屏/缩放比） |
| **会话**（核心） | 真实屏幕画面、6 步状态机、直连/中继徽章、实时统计（帧率/码率/RTT/抖动/丢包）、画质切换与降级原因、权限矩阵、网络模拟、断开汇总 |
| **文件** | 拖拽入口（受"文件传输"权限门禁，原型占位） |
| **设置** | 默认画质、安全能力清单、采集后端、关于 |

与上一版 Web 控制台相比，桌面版差异：
- 画面来自**真实屏幕**而非合成桌面；
- "服务信息"卡片改为**采集后端**卡片，展示检测到的显示器与平台权限提示；
- 通过 Tauri IPC（`window.__TAURI__`）通信，前端完全离线、无本地 HTTP 服务。

---

## 4. 已实现模块清单

### 4.1 桌面应用（`prototype/apps/lited-desktop/`）

| 文件 | 职责 | 说明 |
|---|---|---|
| `src/main.rs` | Tauri 入口、IPC 命令、会话线程 | `host_info` / `send_command` / `refresh_password` 三个命令；`lited-session` / `lited-host` 两个事件 |
| `src/capture.rs` | 真实屏幕采集 | 实现 `FrameSource`，经 `screen_factory` 注入 `SessionFabric`；含缩放/转换工具与单测 |
| `ui/index.html` | 界面结构 | 5 个视图 |
| `ui/styles.css` | 设计 Token + 组件 | 与 Web 版一致 |
| `ui/app.js` | 交互逻辑 | Tauri IPC 调用、事件监听、帧渲染、状态机渲染、网络模拟 |
| `make_icon.py` | 图标源图生成 | 输出 `icon-source.png` |
| `icons/` | 应用图标 | 32/128/128@2x/256/512 png + `icon.icns` + `icon.ico` |
| `build-macos.sh` / `build-windows.ps1` | 平台构建脚本 | 依赖检查 → 图标 → 打包 |
| `tauri.conf.json` / `capabilities/default.json` | Tauri 2 配置 | 窗口、bundle、权限 |

### 4.2 复用的既有 Rust 内核（未改动）

`lited-protocol` / `lited-security` / `lited-transport` / `lited-media` / `lited-core` 原样复用。
桌面端通过 `lited-core::fabric::SessionFabric::with_factory(...)` 注入采集源，**与信令服务共享同一套**
会话状态机、权限矩阵、画质自适应（滞回）、ICE 选路、统计与审计逻辑。

### 4.3 关键技术点

| 技术点 | 实现 | 说明 |
|---|---|---|
| 跨平台屏幕采集 | `xcap = { version = "0.9", features = ["wgc"] }` | macOS 走 ScreenCaptureKit；Windows 走 WGC（DXGI 加速），未启用 wgc 时回退 GDI |
| Send/Sync 约束 | `MonitorHandle` + `unsafe impl Send/Sync` | Windows 的 `Monitor` 持 `HMONITOR` 裸指针，不满足 `Send + Sync`；包装并加安全说明注释统一跨平台 |
| 采集源注入 | `SourceFactory`（函数工厂） | 合成桌面与真实屏幕共用 `SessionFabric`，连接时选择 |
| 缩放 | `fit_within` 等比缩放到画质档位分辨率 | 保证输出宽高为偶数（编码器友好） |
| IPC | `#[tauri::command]` + `generate_handler!` | 前端 `window.__TAURI__.core.invoke` / `event.listen` |
| 事件推送 | `app.emit(EVENT, payload)` | 会话线程 → 前端 `lited-session` / `lited-host` |

---

## 5. 边界与已知限制（诚实说明）

| 项 | 现状 | 说明 |
|---|---|---|
| 会话范围 | **单机自连演示** | 尚无真实 P2P/ICE 数据面，主控端连接的是本机连接码（与上一版原型一致） |
| 视频编码 | 软件 JPEG | 接口 `VideoEncoder` 与正式版一致，后续替换 NVENC / VideoToolbox |
| 渲染 | WebView `<img>` 展示 JPEG | D 套"视频不走 WebView"是**正式版**约束；本版为原型，达标路径见 §6 |
| 音频/文件/剪贴板 | 占位 | 受权限门禁控制，未接真实数据面 |
| Windows 包 | **未在本机验证** | 当前开发机为 macOS，无法交叉编译；需在 Windows 上跑 `build-windows.ps1` |
| macOS DMG | 用 `hdiutil` 直接生成 | Tauri 内置 `create-dmg` 依赖 Xcode 许可证（`sudo xcodebuild -license`），本机未接受，故改用 `hdiutil` |

---

## 6. 后续迭代计划

### P0（打通真实数据面）
1. 接入真实 ICE（str0m / webrtc-rs）：UDP 打洞 + STUN/TURN，替换选路模型。
2. 接入 QUIC（quinn + rustls）：多通道复用，落实"输入/视频分离"。
3. 硬件编码首个目标：**Windows NVENC / macOS VideoToolbox**，替换软件 JPEG。

### P1（质量与体验）
4. 播放侧解码 + 原生渲染（D3D11 / Metal 零拷贝纹理），替代 WebView 展示。
5. 输入注入（Windows SendInput / macOS CGEvent）：键鼠事件通道端到端。
6. 真实帧加密链路（AES-256-GCM）接入数据面。

### P2（产品化）
7. 账号 / 设备目录 / 订阅权益 / 审计上报服务端。
8. PAKE 替换口令认证；OS keychain（含 TPM / Secure Enclave）持久化设备身份。
9. 安装包签名与公证（Windows ≤ 60MB、macOS 公证 + Universal Binary）。
10. Linux 平台（X11/PipeWire + VA-API）。

### 待对齐
- 首帧预算 3.0s 与握手轮次关系需真机标定；
- TURN 中继成本模型与中继占比 ≤20% 目标需实测；
- Windows 包需在真机验证 MSVC 链接与安装包签名。

---

## 7. 目录速览（新增部分）

```
prototype/apps/lited-desktop/
├── Cargo.toml                 # Tauri 2 + xcap(wgc) + 复用内核
├── build.rs                   # tauri_build::build()
├── tauri.conf.json            # 窗口 / bundle / 图标
├── capabilities/default.json  # 权限（core:default）
├── src/
│   ├── main.rs                # 入口 + IPC + 会话线程
│   └── capture.rs             # 真实屏幕采集 FrameSource
├── ui/                        # 桌面端界面（5 视图）
│   ├── index.html
│   ├── styles.css
│   └── app.js
├── icons/                     # 应用图标（png/icns/ico）
├── icon-source.png            # 图标源图
├── make_icon.py               # 图标生成脚本
├── build-macos.sh             # macOS 构建
└── build-windows.ps1          # Windows 构建
```
