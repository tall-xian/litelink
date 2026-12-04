# 轻联 LiteLink · macOS 与 Linux 平台可行性论证

> 版本：v1.0（评审稿）  
> 日期：2026-12-04  
> 关联文档：`轻联LiteLink-技术路线与架构设计.md`、`轻联LiteLink-产品需求与页面设计方案.md`  
> 论证对象：D 套技术路线在 macOS、Linux 上的可落地性与后续版本迭代空间  
> 状态：待评审

---

## 0. 结论摘要

| 平台 | 能否支撑后续迭代 | 定位 | 关键边界 |
|---|---|---|---|
| **macOS** | **能，第一梯队** | V0.5 第二平台，控制 + 被控（登录后桌面） | 登录窗/锁屏前控制不可行；TCC 权限与签名绑定；不走 App Store |
| **Linux X11** | **能，Tier 1** | V1.5 控制 + 被控，Ubuntu/Fedora/Debian 优先 | 发行版/GPU/打包碎片化；剪贴板/快捷键可用 |
| **Linux Wayland** | **能，但受限** | V2.0 专项，GNOME/KDE 优先 | portal 授权、libei 输入、剪贴板/全局快捷键不完整 |
| **信创 Linux** | **能，但独立立项** | 企业版，不作为消费级免费档 | 麒麟/UOS/openEuler、ARM64、国密/等保，需单独认证 |

**一句话结论**：

> **macOS 不是问题，Linux 的 Wayland 才是问题。D 套的 Rust 核心、ICE、QUIC 跨平台没有问题；真正要补的是平台适配层、支持矩阵和测试成本。**

**建议决策**：

1. **macOS 进入 V0.5**，作为第二个正式平台，控制与被控都做，但只承诺“用户已登录后的桌面”。
2. **Linux 以 Tier 1 进入 V1.5**：先做控制端 + X11 被控（Ubuntu 24.04/Fedora/Debian 12）。
3. **Wayland 被控单列 V2.0 专项**，先 GNOME/KDE，不做“全发行版全 Wayland”承诺。
4. **信创 Linux 独立企业版**，不拖累免费档成本结构。
5. **macOS/Linux 都不承诺登录前/锁屏前控制**；这是 Windows 系统服务/虚拟 HID 的领地。

---

## 1. 论证方法与判断标准

### 1.1 “支持后续迭代”指什么

不是“能跑起来”，而是同时满足以下六条：

| 维度 | 问题 |
|---|---|
| 功能上限 | 能否做到 1080P/60、2K/60、多屏、文件、剪贴板、录制、音频？ |
| 双端角色 | 既能当控制端，也能当被控端？ |
| 权限与合规 | 系统权限、签名、公证、企业预授权是否可解？ |
| 分发与更新 | 安装包、自动更新、回滚是否可持续？ |
| 维护成本 | 测试矩阵、平台工程师、长期回归是否可控？ |
| 市场准入 | 能否进入目标市场（个人/企业/信创）？ |

### 1.2 评分口径

本文的 5 分制是工程判断，不是 benchmark：

- 5 分：API 成熟、行为一致、可承诺长期支持。
- 4 分：可用，但有明确限制或需要额外工程。
- 3 分：可用但碎片化，需要支持矩阵。
- 2 分：受限明显，只能做降级体验。
- 1 分：不可行或不应承诺。

---

## 2. macOS 可行性论证

### 2.1 D 套在 macOS 上的 API 映射

| 层 | macOS 方案 | 成熟度 | 说明 |
|---|---|---|---|
| UI 外壳 | Tauri 2 + WKWebView | 高 | 管理页、设备列表、设置足够；Universal Binary |
| 屏幕采集 | ScreenCaptureKit（macOS 12.3+） | 高 | `SCStream`、`SCContentFilter`、`SCStreamConfiguration`；整屏/窗口/多显示器 |
| 硬件编码 | VideoToolbox（H.264/HEVC） | 高 | 低延迟、关闭 B 帧、按需关键帧；2K/60 可行 |
| 硬件解码 | VideoToolbox | 高 | 硬解优先，软解兜底 |
| 渲染 | Metal + `CAMetalLayer`/NSView + IOSurface | 高 | 零拷贝；Retina 缩放需处理 |
| 输入采集/注入 | CGEvent + Accessibility | 中高 | 登录后桌面可行；需要辅助功能权限 |
| 剪贴板 | NSPasteboard | 高 | 文本/图片/富文本降级 |
| 文件传输 | 应用层 QUIC 流 | 高 | 与平台无关 |
| 录制 | 编码流直接 mux | 高 | 避免二次编码；MP4/fMP4 |
| 打包/更新 | Developer ID + 公证 + Tauri updater | 高 | DMG 直发；不走 App Store |
| 权限 | 屏幕录制 + 辅助功能；新系统可能新增 Remote Desktop 条目 | 中 | 需要预检与引导 |

**关键结论**：macOS 是 D 套映射最干净的平台之一。除了输入权限和登录窗限制，采集/编码/渲染都有官方、稳定、硬件加速的路径。

### 2.2 控制端与被控端

**macOS 作为控制端**：

- Tauri 管理 UI + 原生 Metal 会话窗口。
- VideoToolbox 解码 + Metal 渲染，Retina 下清晰度可控。
- `CGEventTap` 采集本地键鼠；注意事件 mask 要覆盖 moved/down/up/dragged/scroll，不能只监听 moved。
- 文件/剪贴板/多屏切换与 Windows 共用会话层。

**macOS 作为被控端**：

- ScreenCaptureKit 采集，VideoToolbox 编码。
- `CGEvent.post(tap: .cghidEventTap)` 注入键鼠；需要辅助功能权限。
- 屏幕录制权限（Screen Recording）是硬前置；`CGPreflightScreenCaptureAccess()` 预检，失败时引导到系统设置。
- 新版本系统如果增加独立的“Remote Desktop”权限，需要单独校验；不能假设“屏幕录制”权限覆盖一切。

**结论**：双端角色都能做，但被控端必须把“权限引导”当成核心流程，而不是错误提示。

### 2.3 能支撑的后续迭代

| 能力 | 判断 | 说明 |
|---|---|---|
| 1080P/60 | 支持 | VideoToolbox 硬编，Apple Silicon 轻松；Intel 需实测 |
| 2K/60 | 支持 | Apple Silicon 可行；Intel 机型按性能分档 |
| 多显示器 | 支持 | ScreenCaptureKit 枚举显示器/窗口；切换需重配流 |
| 文件传输 | 支持 | 应用层，无平台障碍 |
| 剪贴板 | 支持 | NSPasteboard；图片/文本格式映射 |
| 会话录制 | 支持 | 编码流 mux；本地优先 |
| 系统音频 | 可支持 | ScreenCaptureKit 可采集系统音频；V1.5 评估 |
| 企业 MDM/PPPC | 支持 | 可预授权屏幕录制/辅助功能；需企业签名与配置 |
| 水印/审计 | 支持 | 应用层 |
| 远程唤醒 | 有限 | Wake on LAN 依赖机型/网络；关机状态不保证；登录前仍不可控 |

### 2.4 硬边界

1. **登录窗/锁屏前控制不可行**。macOS 用户级应用无法在登录界面注入键鼠；特权 helper 也受 Apple 安全模型限制。macOS 的“无人值守”只能覆盖“用户已登录、屏幕锁定”的场景，不能承诺重启后直接连。
2. **TCC 权限与签名绑定**。更换签名证书、重装方式不当，权限可能重置；发布流程必须稳定，签名身份不能随意变。
3. **App Store 不适合**。屏幕采集与输入注入和沙盒限制冲突；走官网 DMG + 公证。
4. **AV1 编码不普及**。H.264/HEVC 是主力；AV1 只在支持的硬件上做可选，不作为承诺。
5. **Intel Mac 的 2K/60 要设门槛**。不能对所有机型承诺同一画质；按芯片/GPU 分档。
6. **远程唤醒不保证**。Mac 的 Wake on LAN 行为受机型、电源、网络影响；不能把它当作核心卖点。

### 2.5 打包、权限与 CI

- **签名**：Developer ID Application + Installer；hardened runtime；公证（notarization）。
- **分发**：DMG 直发；企业 MDM 分发；不做 Mac App Store。
- **更新**：Tauri updater；签名校验；灰度 + 回滚。
- **权限**：首次启动预检屏幕录制/辅助功能；提供“一键跳转系统设置”；权限变化时提示重启应用。
- **CI**：macOS runner 构建 arm64/x64；公证在 CI 完成；真机 lab 覆盖 Intel/Apple Silicon、双屏、Retina。
- **最低版本**：产品建议 **macOS 12.3+**（ScreenCaptureKit 起点）。PRD 写的 macOS 12+ 需要收紧到 12.3；12.0–12.2 占比极低，不值得为 CGDisplayStream 兜底。

### 2.6 macOS spike（1–2 周）

| 项 | 内容 | 通过门槛 |
|---|---|---|
| S-M1 | ScreenCaptureKit 采集 1080P/60 + 多屏 | 60fps 稳定，切换显示器不崩 |
| S-M2 | VideoToolbox HEVC 硬编 + 低延迟参数 | 1080P/60 编码 ≤10ms/帧；2K/60 可编 |
| S-M3 | VideoToolbox 解码 + Metal/IOSurface 渲染 | 端到端 ≤80ms；Retina 清晰 |
| S-M4 | CGEvent 注入 + 辅助功能权限 | 键鼠/滚轮/组合键正确；权限预检可用 |
| S-M5 | 公证 + DMG + 自动更新 | 新机安装无 Gatekeeper 阻断；更新可回滚 |

**Go/No-Go**：S-M1～S-M4 任一不达标，macOS 被控延后；S-M5 不达标，macOS 只做控制端。

### 2.7 macOS 评分

| 维度 | 分数 | 说明 |
|---|---|---|
| 采集 | 5/5 | ScreenCaptureKit 官方、稳定 |
| 编码 | 5/5 | VideoToolbox 硬编 |
| 渲染 | 5/5 | Metal/IOSurface 零拷贝 |
| 输入 | 4/5 | CGEvent 可用，但权限/安全输入有限制 |
| 剪贴板 | 5/5 | NSPasteboard 成熟 |
| 打包/更新 | 4/5 | 公证/更新成熟，但不能走 App Store |
| 维护成本 | 中 | 版本 × 架构矩阵，可控 |
| **总判断** | **第一梯队** | 适合 V0.5，控制 + 被控 |

---

## 3. Linux 可行性论证

### 3.1 先分清 X11 与 Wayland

Linux 桌面正在从 X11 迁移到 Wayland。Ubuntu 24.04、Fedora、KDE Plasma 6 默认 Wayland。**如果只做 X11，Linux 支持范围会越来越窄；如果只做 Wayland，老发行版和部分企业环境覆盖不了。** 所以必须分层。

| 能力 | X11 | Wayland |
|---|---|---|
| 采集 | XShm/XDamage/XComposite，成熟 | PipeWire + xdg-desktop-portal ScreenCast，需授权 |
| 编码 | VA-API / NVENC | 同左，但 DMA-BUF/驱动差异更大 |
| 渲染 | OpenGL/EGL，成熟 | EGL/GBM/DMA-BUF；NVIDIA/Wayland 有坑 |
| 输入注入 | XTest，简单可靠 | RemoteDesktop portal / libei；uinput 需 root |
| 剪贴板 | X selection，成熟 | **无统一后台剪贴板协议**，桌面环境差异大 |
| 全局快捷键 | XGrabKey，成熟 | GlobalShortcuts portal，支持度不一 |
| 多显示器 | XRandR，成熟 | portal 选择显示器/窗口；虚拟显示器支持不一 |
| 打包 | deb/rpm/AppImage | 同左，但 WebKitGTK/更新更麻烦 |

### 3.2 采集、编码、渲染

**采集**

- X11：`XShm` + `XDamage` + `XComposite`，1080P/60 可行；多屏用 XRandR 枚举。
- Wayland：`org.freedesktop.portal.ScreenCast` 返回 PipeWire stream；用户选择屏幕/窗口；支持 restore token（因桌面环境而异）。
- Wayland 下不能假设“静默采集”；首次/每次可能弹授权，UX 与 Windows/macOS 完全不同。

**编码**

- Intel/AMD：VA-API（H.264/HEVC/AV1 取决于 GPU/驱动）。
- NVIDIA：NVENC。
- AMD 的 AMF 在 Linux 不是主路径；不要按 Windows 的 AMF 方案照搬。
- H.264 是兼容底线；HEVC/AV1 不能对所有 GPU 承诺。
- 软编兜底要考虑 CPU 成本和专利/许可证。

**渲染**

- X11：OpenGL/EGL + Composite，成熟。
- Wayland：EGL/GBM + DMA-BUF；NVIDIA proprietary + Wayland 组合问题较多，需要实测。
- 分数缩放（125%/150%）在 Wayland 下与 XWayland 应用不一致；坐标映射要单独测。

### 3.3 输入、剪贴板、快捷键

**输入注入**

- X11：XTest 扩展，简单可靠。
- Wayland：`org.freedesktop.portal.RemoteDesktop` + libei/EIS；需要 compositor 支持；老版本 GNOME/KDE 可能没有。
- `uinput` 可作为兜底，但需要 root/udev 规则，不适合普通用户默认路径。
- Flatpak/Snap 沙盒会进一步限制输入注入，远程控制类应用优先 deb/rpm/AppImage。

**剪贴板**

- X11：X selection，成熟，双向同步容易。
- Wayland：**没有统一、稳定的后台剪贴板读写协议**。常见做法是 compositor 特定协议（如 `wlr-data-control`）或用户主动操作；GNOME/KDE 支持不一致。
- 结论：Linux Wayland 的剪贴板同步不能承诺与 Windows/macOS 完全对等；产品要准备“受限模式”说明。

**全局快捷键**

- X11：XGrabKey，成熟。
- Wayland：GlobalShortcuts portal，支持度因桌面环境而异；不能假设所有快捷键都能全局注册。

### 3.4 打包、发行版与 Tauri

- Tauri 2 在 Linux 使用 WebKitGTK 4.1；不同发行版版本差异会影响 UI 渲染/性能。
- 打包：deb、rpm、AppImage；Flatpak/Snap 因沙盒权限，不适合作为远程控制主分发格式。
- 自动更新：AppImage 自更新 / 仓库包更新；比 Windows/macOS 更分散，需要明确策略。
- 代码签名：Linux 没有统一体系；仓库用 GPG，AppImage 可签名，企业分发用 deb/rpm + 仓库。
- 托盘/全局菜单：依赖 AppIndicator/桌面环境扩展；GNOME 默认体验需额外验证。
- 测试矩阵：发行版 × 显示服务器 × GPU × 桌面环境，成本明显高于 macOS。

### 3.5 能支撑的后续迭代

| 能力 | Linux 判断 | 说明 |
|---|---|---|
| 控制端 | 支持 | Tauri + WebKitGTK；解码/渲染/输入采集 |
| 被控端 X11 | 支持 | 采集/编码/XTEST；Tier 1 |
| 被控端 Wayland | 受限支持 | portal + libei；GNOME/KDE 优先 |
| 1080P/60 | X11 可行；Wayland 视 portal/GPU | 需实测 |
| 2K/60 | 视 GPU/驱动 | 不能全机型承诺 |
| 多显示器 | X11 成熟；Wayland 受限 | portal 选择显示器/窗口 |
| 文件传输 | 支持 | 应用层 |
| 剪贴板 | X11 支持；Wayland 受限 | 无统一后台协议 |
| 全局快捷键 | X11 支持；Wayland 受限 | portal 支持度不一 |
| 录制 | 支持 | 编码流 mux；音频走 PipeWire |
| 系统音频 | 可支持 | PipeWire/PulseAudio；V1.5 |
| 信创/国产 OS | 独立立项 | 麒麟/UOS/openEuler、ARM64、国密/等保 |

### 3.6 硬边界

1. **不能承诺“全发行版、全 Wayland”**。Linux 的支持范围必须写成矩阵，而不是一句“支持 Linux”。
2. **Wayland 剪贴板/全局快捷键不完整**。这是桌面环境协议问题，不是应用层努力就能完全抹平。
3. **Wayland 输入注入依赖 portal/libei**，老 compositor 不一定支持；`uinput` 需要 root。
4. **硬件编码碎片化**：VA-API/NVENC 因 GPU/驱动而异；H.264 保底，HEVC/AV1 不承诺全机型。
5. **打包/更新/签名成本高**：AppImage、deb、rpm 各一套；企业环境还要仓库/镜像。
6. **登录窗/锁屏前控制不可行**：需要特权 helper；Wayland greeter 更难。和 macOS 一样，只承诺登录后桌面。
7. **信创是另一条产品线**：麒麟/UOS/openEuler、ARM64、国密、等保，需要独立认证与测试，不应混在消费级免费档里。

### 3.7 Linux spike（2 周）

| 项 | 内容 | 通过门槛 |
|---|---|---|
| S-L1 | X11 采集 + XTEST 输入 + VA-API/NVENC 编码 | 1080P/60 稳定；输入延迟可接受 |
| S-L2 | Wayland ScreenCast portal + PipeWire + DMA-BUF | 1080P/30 可用；授权/恢复令牌流程跑通 |
| S-L3 | Wayland RemoteDesktop/libei 输入注入 | GNOME/KDE 至少一个可用；失败有降级说明 |
| S-L4 | 剪贴板/全局快捷键 | X11 完整；Wayland 明确支持/不支持清单 |
| S-L5 | AppImage/deb 打包 + 自动更新 | 新机安装可运行；更新可回滚 |

**Go/No-Go**：

- S-L1 不达标：Linux 被控不进 V1.5。
- S-L2/S-L3 不达标：Linux 只做控制端 + X11 被控，Wayland 被控延后 V2.0。
- S-L4 不达标：产品文档明确“Wayland 剪贴板/快捷键受限”，不做虚假承诺。

### 3.8 Linux 评分

| 维度 | X11 | Wayland |
|---|---|---|
| 采集 | 5/5 | 3/5 |
| 编码 | 3/5 | 3/5 |
| 渲染 | 4/5 | 3/5 |
| 输入 | 4/5 | 2/5 |
| 剪贴板 | 5/5 | 2/5 |
| 打包/更新 | 3/5 | 2/5 |
| 维护成本 | 中高 | 高 |
| **总判断** | **Tier 1，可进 V1.5** | **受限，V2.0 专项** |

---

## 4. 对 D 套技术方案的影响

### 4.1 核心不需要改

- **ICE + QUIC 与操作系统无关**：macOS/Linux 只是换 UDP 栈、权限和网络接口。
- **Rust 核心共享**：会话状态机、协议、安全、文件、剪贴板逻辑复用。
- **Tauri UI 共享**：管理页/设备列表/设置复用；平台差异在 WebView 和原生 surface。
- **平台差异收敛**：`lited-capture`、`lited-codec`、`lited-render`、`lited-input` 四个 crate 各自实现。

```text
lited-core
├─ lited-capture
│  ├─ windows (DXGI)
│  ├─ macos (ScreenCaptureKit)
│  └─ linux (X11 / PipeWire)
├─ lited-codec
│  ├─ windows (NVENC/QSV/AMF)
│  ├─ macos (VideoToolbox)
│  └─ linux (VA-API/NVENC)
├─ lited-render
│  ├─ windows (D3D11)
│  ├─ macos (Metal)
│  └─ linux (OpenGL/EGL/GBM)
└─ lited-input
   ├─ windows (SendInput)
   ├─ macos (CGEvent)
   └─ linux (XTEST / libei / uinput)
```

### 4.2 需要新增的工程

| 工程 | macOS | Linux |
|---|---|---|
| 原生视频表面 | Metal/NSView | EGL/GBM/DMA-BUF |
| 权限引导 | 屏幕录制/辅助功能/Remote Desktop | portal 授权/udev/组权限 |
| 硬件编码适配 | VideoToolbox | VA-API/NVENC |
| 打包/更新 | 公证 + DMG + updater | deb/rpm/AppImage + 更新策略 |
| 测试矩阵 | 版本 × 架构 | 发行版 × 显示服务器 × GPU × 桌面环境 |
| 企业能力 | MDM/PPPC | 信创认证/国密/ARM64 |

### 4.3 能力协商必须按平台降级

产品 UI 不能假装三个平台功能完全对等。建议在会话建立时交换能力位：

```text
capabilities = {
  capture: true,
  encode: ["h264", "hevc"],
  max_fps: 60,
  max_resolution: "2560x1440",
  clipboard: "full" | "limited" | "off",
  global_hotkeys: true/false,
  login_screen_control: false,
  multi_monitor: "full" | "limited",
  wake_on_lan: true/false
}
```

UI 根据能力位显示/隐藏入口；不支持的项给出明确说明，而不是点击后报错。

### 4.4 团队与 QA 成本

| 平台 | 平台工程师 | QA | 首次交付 | 长期回归占比 |
|---|---|---|---|---|
| macOS | 1 | 0.5 | 6–8 周 | 20–25% |
| Linux X11 | 1 | 1 | 8–12 周 | 30–35% |
| Linux Wayland | +1 | +0.5 | +6–8 周 | +10–15% |
| 信创 | 独立团队 | 独立 | 3–6 个月 + 认证 | 独立产品线 |

**结论**：macOS 是“加一个平台”，Linux 是“加一个平台 + 一套支持矩阵 + 一条企业线”。预算和排期要按后者算。

---

## 5. 平台支持矩阵（建议对外口径）

| 平台 | 控制端 | 被控端 | 1080P/60 | 2K/60 | 剪贴板 | 全局快捷键 | 登录前控制 | 版本 |
|---|---|---|---|---|---|---|---|---|
| Windows 10 22H2/11 | ✓ | ✓ | ✓ | ✓ | 完整 | ✓ | 后续系统服务 | V0.1 |
| macOS 12.3+（Intel/Apple Silicon） | ✓ | ✓（登录后） | ✓ | 按机型 | 完整 | ✓ | ✗ | V0.5 |
| Ubuntu 24.04 X11 | ✓ | ✓ | ✓ | 按 GPU | 完整 | ✓ | ✗ | V1.5 |
| Ubuntu 24.04 Wayland | ✓ | 受限 | 视 portal/GPU | 视 GPU | 受限 | 受限 | ✗ | V2.0 |
| Fedora GNOME Wayland | ✓ | 受限 | 视 portal/GPU | 视 GPU | 受限 | 受限 | ✗ | V2.0 |
| KDE Plasma 6 Wayland | ✓ | 受限 | 视 portal/GPU | 视 GPU | 受限 | 受限 | ✗ | V2.0 |
| 麒麟/UOS/openEuler | ✓ | 按项目 | 按项目 | 按项目 | 按项目 | 按项目 | ✗ | 企业版 |

**对外文案**：

- macOS：“支持 macOS 12.3+，控制与被控，登录后桌面。”
- Linux：“支持 Ubuntu 24.04/Fedora/Debian 12 的 X11；Wayland 逐步支持，以支持矩阵为准。”
- 不写“支持所有 Linux 发行版”“支持锁屏控制”。

---

## 6. 版本迭代建议

| 版本 | macOS | Linux |
|---|---|---|
| V0.1–V0.3 | 不做 | 不做 |
| V0.5 | 控制 + 被控（登录后），1080P/60、2K/60、TCC 引导、公证 | 不做 |
| V1.0 | 多屏、文件/剪贴板、录制、音频、MDM 预授权 | 不做 |
| V1.5 | 企业版、水印、审计、无人值守（登录后） | 控制端 + X11 被控（Ubuntu/Fedora Tier 1），AppImage/deb |
| V2.0 | 持续优化 | Wayland 被控（portal/libei，GNOME/KDE 优先）；信创独立线 |

**不建议**在 V1.0 承诺 Linux 全量支持。Linux 的“控制端 + X11 被控”先落地，Wayland 被控作为 V1.5/V2.0 的明确专项，否则会被发行版兼容性拖死。

---

## 7. 风险清单

| 风险 | 平台 | 可能性 | 影响 | 应对 |
|---|---|---|---|---|
| TCC 权限重置/签名变更 | macOS | 中 | 高 | 稳定签名；权限预检；引导修复 |
| 登录窗无法控制 | macOS | 高 | 中 | 明确只支持登录后；不承诺重启直连 |
| App Store 不可用 | macOS | 高 | 中 | DMG 直发 + 公证 |
| Intel Mac 性能不足 | macOS | 中 | 中 | 按机型分档；2K/60 仅高性能机型 |
| AV1 编码缺失 | macOS | 高 | 低 | H.264/HEVC 为主；AV1 可选 |
| Wayland 采集/输入碎片化 | Linux | 高 | 高 | portal/libei；GNOME/KDE 优先；支持矩阵 |
| Wayland 剪贴板受限 | Linux | 高 | 中 | 明确受限模式；X11 完整 |
| Wayland 全局快捷键受限 | Linux | 中 | 中 | portal；不支持时隐藏入口 |
| NVIDIA + Wayland 兼容性 | Linux | 高 | 中 | 实测；X11 兜底；文档说明 |
| 硬件编码不统一 | Linux | 高 | 中 | H.264 保底；按 GPU 分档 |
| 打包/更新碎片化 | Linux | 高 | 中 | deb/rpm/AppImage；明确策略 |
| 信创认证周期 | Linux | 中 | 高 | 独立立项；提前准备 |
| 测试矩阵成本 | Linux | 高 | 中 | Tier 分级；自动化 + 真机 lab |

---

## 8. 最终判断

| 问题 | 答案 |
|---|---|
| macOS 能否支撑后续迭代？ | **能。第一梯队，V0.5 进入；控制 + 被控（登录后），2K/60、多屏、文件、剪贴板、录制、音频都可迭代。** |
| Linux 能否支撑后续迭代？ | **能，但必须分层。X11 是 V1.5 的 Tier 1；Wayland 被控是 V2.0 专项；信创是独立企业线。** |
| 是否要改 D 套技术方案？ | **不需要。Rust/ICE/QUIC/Tauri 都跨平台；要补的是平台适配层、能力协商和支持矩阵。** |
| 最大风险是什么？ | **macOS 是登录窗与 TCC；Linux 是 Wayland 的采集/输入/剪贴板碎片化。** |
| 推荐节奏？ | **macOS V0.5；Linux X11 V1.5；Wayland V2.0；信创企业版单列。** |

**一句话**：

> **macOS 可以按“第一梯队平台”投入；Linux 可以按“分层支持”投入。两者都能支撑 D 套的后续迭代，但不能用同一句“支持”对外承诺。**

---

## 附录 A：关键 API 与权限

### macOS

- 采集：ScreenCaptureKit（`SCShareableContent`、`SCContentFilter`、`SCStream`、`SCStreamConfiguration`）。
- 权限：Screen Recording（`CGPreflightScreenCaptureAccess`/`CGRequestScreenCaptureAccess`）、Accessibility（`CGPreflightPostEventAccess`）；新系统可能新增 Remote Desktop 权限。
- 编码：VideoToolbox（`VTCompressionSession`、`kVTCompressionPropertyKey_RealTime`、`AllowFrameReordering=false`）。
- 解码：VideoToolbox（`VTDecompressionSession`）。
- 渲染：Metal + `CAMetalLayer` + IOSurface/CVPixelBuffer。
- 输入：`CGEvent.post(tap: .cghidEventTap)`；`CGEventTap` 采集。
- 剪贴板：`NSPasteboard`。
- 打包：Developer ID、hardened runtime、notarization、Tauri updater。

### Linux

- X11 采集：XShm/XDamage/XComposite；多屏 XRandR。
- X11 输入：XTest。
- Wayland 采集：PipeWire + `org.freedesktop.portal.ScreenCast`；restore token。
- Wayland 输入：`org.freedesktop.portal.RemoteDesktop` + libei/EIS；`uinput` 兜底（需 root）。
- 编码：VA-API（Intel/AMD）、NVENC（NVIDIA）。
- 渲染：OpenGL/EGL/GBM/DMA-BUF。
- 剪贴板：X11 selection；Wayland 依赖 compositor 特定协议或用户主动操作。
- 打包：deb/rpm/AppImage；Flatpak/Snap 受沙盒限制。
- 更新：AppImage 自更新 / 仓库包更新。

## 附录 B：测试矩阵建议

| 维度 | macOS | Linux |
|---|---|---|
| OS | 当前主版本 + 前两个大版本 | Ubuntu 24.04/22.04、Fedora 40+、Debian 12 |
| 架构 | Apple Silicon / Intel | x86_64；ARM64 企业版单列 |
| 显示 | 单屏/双屏/Retina/缩放 | X11/Wayland、单屏/双屏、125%/150% 缩放 |
| GPU | Apple Silicon / Intel / AMD | Intel/AMD/NVIDIA；NVIDIA+Wayland 单列 |
| 桌面 | — | GNOME/KDE/XFCE |
| 网络 | 与 Windows 共用弱网/NAT 矩阵 | 同左 |
| 权限 | 屏幕录制/辅助功能/Remote Desktop | portal/udev/组权限 |
| 长稳 | 8 小时、睡眠唤醒 | 8 小时、锁屏/解锁、网络切换 |

---

*本文为平台可行性评审稿。所有“支持/不支持”结论需在目标机型、目标发行版、目标桌面环境上实测后对外承诺。*
