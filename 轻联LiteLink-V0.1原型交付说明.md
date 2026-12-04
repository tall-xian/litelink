# 轻联 LiteLink · V0.1 可运行原型交付说明

> 交付日期：2026-12-04
> 依据文档：《轻联LiteLink-研发启动包》《轻联LiteLink-产品需求与页面设计方案》《轻联LiteLink-技术路线与架构设计》
> 交付形态：单机可运行原型（Rust 工作区 + Web 控制台）

---

## 1. 交付概览

本版交付**第一版可运行原型**，核心目标是打通"**采集 → 编码 → ICE 选路 → 画质自适应 → 事件协议 → 界面呈现**"整条链路，
并验证 D 套技术路线中**可离线验证**的部分（协议、安全、传输选路逻辑、媒体策略、会话状态机）。

| 交付项 | 状态 | 说明 |
|---|---|---|
| Rust 工作区（6 个 crate + 2 个可执行） | ✅ | `prototype/`，`cargo build`/`cargo test` 全绿 |
| 信令服务 + Web 控制台 | ✅ | `lited-signaling`，REST + WebSocket + 静态托管 |
| 被控端模拟器 | ✅ | `lited-sessiond`，无界面端到端自检 |
| 自动化测试 | ✅ | **95 个单元测试全部通过** |
| 端到端联调 | ✅ | 浏览器/WS 收帧、选路切换、画质降级、权限变更均验证通过 |

一句话结论：**方案具备可实施性，D 套路线在原型层面跑通，可按里程碑替换真实平台实现。**

---

## 2. 可行性评估结论（文档评审摘要）

对三份文档的合理性、技术可行性与实现完整性做了审查，结论如下：

### 2.1 需求定义（产品文档）
- **合理**：免费档 1080P/30 不限时长作为核心承诺，Pro 档 1080P/60 + 2K/60 作为权益上限，指引清晰、可实现。
- **无冲突**：画质权限上限（`Plan::ceiling`）与画质阶梯（`QualityProfile`）在实现中已做约束，免费档无法越权到 60fps（见 `lited-core` 测试 `free_plan_never_exceeds_ceiling_after_recovery`）。
- **完整**：连接码 3-3-3 分组、临时密码 6 位、失败锁定 5 次/5 分钟等细节均有明确规则，可直接落地。

### 2.2 页面设计方案（产品文档）
- 5 个核心页面（工作台 / 设备 / 会话 / 文件 / 设置）信息架构清晰，本版已全部实现基础界面与交互。
- 会话页的"链路徽章（直连绿/中继琥珀）+ 统计面板 + 画质原因"设计，与后端事件协议一一对应，实现无歧义。

### 2.3 技术路线与架构（技术文档）
- **硬约束可执行**：视频不走 WebView、NAT 不自研、MVP 不同时赌四个变量，均在架构中贯彻（媒体面独立于 UI、选路用 ICE 模型、MVP 先做单一场景）。
- **通道划分正确且关键**：§5.3"输入与视频绝不共用可靠有序流"在 `Channel` 中固化为不变式并测试保护。
- **画质自适应策略自洽**：§6.5"先降帧率 → 再降分辨率 → 最后降码率 + 滞回防震荡"已实现并测试（交替采样 200 次零抖动）。
- **安全架构可实现**：Ed25519 / X25519 / AES-256-GCM / SHA-256 审计链为真实实现；PAKE 为文档要求的正式方案，原型以加盐迭代 KDF 代替并已标注边界。
- **风险**：真实 UDP 打洞、QUIC 握手、GPU 硬编与零拷贝依赖平台 API，无法在无屏幕权限/单机环境验证，**以确定性模型 + 合成数据替代，接口与正式版一致**。

**结论**：方案具备可实施性，无阻断性需求冲突，进入开发。

---

## 3. 如何运行

工作目录：`prototype/`

```bash
# 1) 启动信令服务 + Web 控制台（默认 127.0.0.1:8080）
cargo run -p lited-signaling
#   启动日志会打印本机连接码与临时密码，例如：
#   连接码   887 135 325
#   临时密码 9B7D4G

# 2) 浏览器打开控制台，输入上面的连接码与密码即可体验
open http://127.0.0.1:8080

# 3)（可选）无界面端到端自检：打印完整会话轨迹
cargo run -p lited-sessiond

# 4) 全量测试
cargo test --workspace
```

> 控制台"工作台"页的"本机设备"卡片提供「填入」按钮，可一键把连接码/密码填入，实现单机自连演示。

---

## 4. 功能说明（已可操作）

### 工作台
- 展示本机连接码（3-3-3 自动分组）与临时密码，支持**刷新密码**。
- 发起连接：连接码输入自动分组、密码输入、画质模式（自动/清晰/流畅）选择。

### 会话（核心）
- **实时画面**：接收被控端推流帧并在画布呈现（原型为 JPEG；正式版替换为原生 GPU 表面）。
- **连接状态机**：解析地址 → 等待确认 → 安全握手 → 建立链路 → 等待首帧 → 会话中，逐步高亮。
- **链路徽章**：直连（绿）/ 中继（琥珀），中继时展示**原因**（如"当前网络禁用了 UDP，无法打洞"）。
- **实时统计**：帧率、码率、RTT、抖动、丢包、编码耗时、累计流量、接收帧数。
- **画质切换**：手动切换自动/清晰/流畅；自动档随网络升降档并展示**降级原因**。
- **权限矩阵**：键鼠/剪贴板/文件/音频/录制/唤醒，三态（允许/询问/禁止）实时切换并回传。
- **网络模拟**：注入丢包、额外延迟、强制中继、恢复默认，用于现场演示弱网降级与中继回退。
- **会话控制**：重连、断开（断开返回时长、帧数、流量汇总）。

### 设备
- 设备卡片列表（本机 + 模拟远端），在线状态、系统、分组、标签；一键"填入连接码"。

### 文件
- 拖拽入口，受"文件传输"权限门禁控制；原型为占位，不实际上传。

### 设置
- 默认画质、安全能力清单（Ed25519/ECDH/AES-GCM/审计链/临时密码锁定）、服务信息、关于。

---

## 5. 已实现模块清单

### 5.1 Crate 结构（对应技术文档 §4.3）

| Crate | 职责 | 关键文件 | 测试 |
|---|---|---|---|
| `lited-protocol` | 连接码/标识、通道、画质阶梯、控制消息与事件协议、错误码 | `ids.rs` `quality.rs` `message.rs` `error.rs` | 16 |
| `lited-security` | Ed25519 身份与指纹、X25519 ECDH + AES-256-GCM、临时/固定密码与限流、审计哈希链 | `identity.rs` `e2ee.rs` `auth.rs` `audit.rs` | 20 |
| `lited-transport` | ICE 候选与选路、NAT 连通性判定、按优先级通道调度、链路统计（EWMA） | `ice.rs` `channel.rs` `stats.rs` | 21 |
| `lited-media` | 采集抽象、编码抽象、静止检测、合成桌面源 | `frame.rs` `source.rs` `encoder.rs` | 14 |
| `lited-core` | 会话状态机、权限矩阵、画质自适应（滞回）、统计与审计编排 | `session.rs` `adaptive.rs` | 16 |
| `lited-signaling` | 会话织物（被控端）+ REST/WebSocket 服务 + 前端托管 | `demo.rs` `main.rs` `lib.rs` | 8 |
| `lited-sessiond` | 被控端模拟器（无界面自检） | `main.rs` | — |

**合计 95 个单元测试，全部通过。**

### 5.2 前端（`prototype/web/`）

| 文件 | 说明 |
|---|---|
| `index.html` | 5 个页面（工作台/设备/会话/文件/设置）的界面结构 |
| `styles.css` | 设计 Token（色彩/圆角/阴影）+ 组件样式（卡片、徽章、分段控件、步进器、Toast） |
| `app.js` | 路由、REST 调用、WebSocket 事件处理、帧渲染（解码节流）、权限与模拟交互 |

### 5.3 关键实现点（与文档条款对应）

| 文档条款 | 实现位置 | 验证 |
|---|---|---|
| §5.3 输入/视频不共用可靠有序流 | `Channel::reliable/ordered/priority` | `lited-transport` 测试 |
| §6.3 画质阶梯（5 档） | `QualityProfile` | `lited-protocol` 测试 |
| §6.5 降级顺序 + 滞回 | `AdaptiveController` | `lited-core` 测试（交替采样零抖动） |
| §9.2 设备身份/E2EE | `DeviceIdentity` `SessionKeys` | `lited-security` 测试 |
| §9.4 审计哈希链 | `AuditChain` | `lited-security` 测试 |
| §4.1 临时密码 + 5 次锁定 | `TempPassword` `AttemptGuard` | `lited-security` 测试 |
| §10.1 统计快照 | `StatsSnapshot` | 端到端验证 |

---

## 6. 验证结果

### 6.1 单元测试

```
lited-protocol  16 passed
lited-security  20 passed
lited-transport 21 passed
lited-media     14 passed
lited-core      16 passed
lited-signaling  8 passed   (会话织物)
--------------------------------
合计            95 passed / 0 failed
```

### 6.2 端到端联调（WebSocket）

一次完整会话实测：
- 阶段推进：`resolve → confirm → handshake → punch → first_frame → active` 全 6 步；
- 选路：初始直连 → 强制中继，均下发 `candidates` 且中继附带原因；
- 画质：注入 30% 丢包后 `1080P/30 → 1080P/20 → 720P/30`，降级原因逐条下发；
- 权限：`audio → allow` 事件回传；
- 画面：约 10fps 稳定收帧（**96 帧/13s**）。

结论：`E2E: PASS`。

---

## 7. 原型边界（替代项 vs 真实实现）

| 能力 | 本原型 | 正式版（后续替换） |
|---|---|---|
| 屏幕采集 | 软件光栅化合成桌面（`SyntheticDesktop`） | DXGI Desktop Duplication / ScreenCaptureKit / PipeWire |
| 视频编码 | 软件 JPEG（`JpegEncoder`） | NVENC/QSV/AMF / VideoToolbox / VA-API 硬编 |
| 渲染 | 浏览器 `<img>` | D3D11 / Metal / EGL 零拷贝纹理 |
| NAT 穿透 | ICE 选路**模型**（确定性判定） | str0m / webrtc-rs 真实 ICE，UDP 打洞 + STUN/TURN |
| 传输 | WebSocket 事件流 | QUIC（quinn + rustls）数据面，多通道复用 |
| 口令认证 | 加盐迭代 KDF + 常量时间比较 | PAKE（SRP-6a / OPAQUE） |
| 身份持久化 | 内存 | OS keychain / TPM / Secure Enclave |

> **接口一致**：`FrameSource` / `VideoEncoder` 等抽象与正式版一致，替换实现不改变上层调用。

---

## 8. 开发任务分解与里程碑

| 阶段 | 内容 | 状态 |
|---|---|---|
| M0 评审 | 三份文档可行性评估，识别风险与冲突 | ✅ 完成 |
| M1 协议与安全 | `lited-protocol` + `lited-security`（真实密码学） | ✅ 完成 |
| M2 传输与媒体 | `lited-transport` + `lited-media`（选路模型 + 合成采集/JPEG） | ✅ 完成 |
| M3 会话核心 | `lited-core`（状态机 + 画质自适应滞回） | ✅ 完成 |
| M4 服务与前端 | 信令服务 + Web 控制台 5 页 | ✅ 完成 |
| M5 联调与交付 | 端到端验证 + 本说明文档 | ✅ 完成 |

---

## 9. 后续迭代计划

### P0（打通真实数据面）
1. 接入真实 ICE（str0m/webrtc-rs）：UDP 打洞 + STUN/TURN，替换选路模型。
2. 接入 QUIC（quinn + rustls）：多通道复用，落实"输入/视频分离"。
3. 平台采集与硬编首个目标：**Windows DXGI + NVENC**，跑通 1080P/30。

### P1（质量与体验）
4. 真实帧加密链路（AES-256-GCM）接入数据面。
5. 播放侧解码与渲染（D3D11/Metal 零拷贝），首帧 P95 ≤ 3.0s 达标。
6. 输入注入（SendInput）：键鼠事件通道端到端。

### P2（产品化）
7. 账号/设备目录/订阅权益/审计上报服务端。
8. PAKE 替换口令认证；OS keychain 持久化设备身份。
9. 多平台（macOS ScreenCaptureKit + VideoToolbox，Linux PipeWire + VA-API）。
10. 安装包与签名（Windows ≤ 60MB）、灰度与监控。

### 需要进一步对齐的问题
- 首帧预算 3.0s 与握手交互轮次的关系，需真机标定；
- TURN 中继成本模型与中继占比 ≤20% 目标需实测；
- PAKE 选型（SRP-6a vs OPAQUE）需安全评审定稿；
- 信创适配（国密 SM2/3/4）与主链路密码学套件的切换策略。

---

## 10. 目录速览

```
prototype/
├── Cargo.toml                 # workspace
├── crates/
│   ├── lited-protocol/        # 协议层
│   ├── lited-security/        # 安全层
│   ├── lited-transport/       # 传输层
│   ├── lited-media/           # 媒体层
│   └── lited-core/            # 会话核心
├── services/signaling/        # 信令服务 + 会话织物
├── apps/sessiond/             # 被控端模拟器
└── web/                       # 控制台前端（5 页）
```
