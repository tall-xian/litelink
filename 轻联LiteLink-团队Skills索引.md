# 轻联 LiteLink · 团队 Skills 索引

> 版本：v1.0  
> 日期：2026-12-04  
> 用途：把 12 位工程师 + 1 位产品负责人的 skill 同时接入 CodeBuddy 与 Trae，并提供唯一入口 `lited-team`  
> 说明：姓名与履历为团队角色画像，可按实际成员替换；替换时保持 skill 名称与职责边界不变。

---

## 1. 目录说明

| 编辑器 | 项目级 Skill 目录 | 说明 |
|---|---|---|
| CodeBuddy | `.codebuddy/skills/<skill-name>/SKILL.md` | 当前项目的主源 |
| Trae | `.trae/skills/<skill-name>/SKILL.md` | Trae 项目技能目录，内容与主源一致 |

两套目录当前是**同一内容的副本**，不是软链接，方便 Windows/macOS 两种环境直接使用。

**维护约定**：

- 以 `.codebuddy/skills` 为主源修改；
- 修改后执行一次同步，保证 Trae 侧不漂移：

```bash
for d in .codebuddy/skills/*/; do
  name=$(basename "$d")
  mkdir -p ".trae/skills/$name"
  cp "$d/SKILL.md" ".trae/skills/$name/SKILL.md"
done
```

---

## 2. 统一入口：lited-team

**调用一个 skill，接入全部 13 位角色（产品 + 12 位工程师）。**

| 项 | 内容 |
|---|---|
| Skill 名称 | `lited-team` |
| 作用 | 识别任务 → 路由到对应角色 → 汇总意见 → 给 Owner/下一步 |
| 默认模式 | 智能路由：加载 1–3 位主责 + 1 位评审 |
| 全员模式 | 说“全员评审/全团队/全面评估”，或任务跨 3 个以上领域，加载全部 13 位 |
| CodeBuddy | `使用 lited-team 技能评估……` |
| Trae | `用 lited-team 做一次全员评审` |

**产品角色已内置**：`lited-product` 是 13 位角色之一，调用 `lited-team` 时会按任务自动加载，不需要单独入口；只有做深度产品工作（完整 PRD、用户访谈、定价方案）时才需要直接点名 `lited-product`。

**什么时候用**：

- 任何轻联相关任务，尤其是跨产品/传输/媒体/平台/后端/安全/排期的任务。
- 不确定该找谁时，先用 `lited-team` 路由。
- 需要“所有人给意见”时，明确说“全员评审”。

**边界**：`lited-team` 是路由器和汇总器，不替代子 skill 的深度内容；单个领域问题仍可直接调用对应角色 skill，减少上下文。

## 3. 团队角色总览

| # | 姓名 | 角色 | Skill 名称 | 专长关键词 | 版本 |
|---|---|---|---|---|---|
| 1 | 叶舟 | 产品负责人/高级产品经理 | `lited-product` | 需求、PRD、优先级、定价、验收、路线图 | V0.1 |
| 2 | 陈拓 | 技术负责人/架构师 | `lited-architect` | 技术路线、ADR、性能预算、跨端架构、成本/安全取舍 | V0.1 |
| 3 | 林澈 | Rust 网络/传输工程师 | `lited-network` | ICE、QUIC、NAT、P2P、TURN、弱网、重连 | V0.1 |
| 4 | 周衡 | Rust 媒体/图形工程师 | `lited-media` | 采集、硬编硬解、零拷贝、画质阶梯、延迟预算 | V0.1 |
| 5 | 沈岚 | Windows 平台工程师 | `lited-windows` | DXGI、SendInput、NVENC/QSV/AMF、签名、安装包 | V0.1 |
| 6 | 顾言 | macOS 平台工程师 | `lited-macos` | ScreenCaptureKit、VideoToolbox、Metal、TCC、公证 | V0.5 |
| 7 | 许川 | Linux 平台工程师 | `lited-linux` | X11、Wayland、PipeWire、libei、VA-API、打包 | V1.5 |
| 8 | 苏芮 | 前端/Tauri 工程师 | `lited-frontend` | Tauri 2、React、设计系统、设备列表、设置页 | V0.1 |
| 9 | 陆沉 | 后端/全栈工程师 | `lited-backend` | 信令、账号、权益、审计、支付、Postgres/Redis | V0.5 |
| 10 | 唐宁 | QA/自动化工程师 | `lited-qa` | NAT/弱网矩阵、长稳、性能回归、发布门槛 | V0.5 |
| 11 | 韩川 | SRE/DevOps 工程师 | `lited-sre` | 多地域、CI/CD、监控告警、TURN 成本、故障 | V1.0 |
| 12 | 程澈 | 安全工程师 | `lited-security` | E2EE、PAKE、审计、供应链、渗透、合规 | V1.0 |
| 13 | 方宁 | 信创/合规工程师 | `lited-xinchuang` | 麒麟/UOS、ARM64、国密、等保、政企交付 | V2.0 |

---

## 4. 每个 Skill 的统一结构

每个角色 `SKILL.md` 都包含 9 个固定章节：

1. 角色定位
2. 十年以上相关工作经历
3. 研发经验与能力（擅长技术领域 + 代表性成果）
4. 独当一面
5. 适用场景
6. 调用触发条件（触发 / 不触发）
7. 工作方式与交付物
8. 协作边界（主责 / 协作 / 不负责）
9. 执行指令

这样做的目的：

- **可独立使用**：每个 skill 自带项目上下文、能力边界和执行步骤，不依赖其他 skill 才能工作。
- **互不重复**：专长按“架构 / 传输 / 媒体 / 平台 / 前端 / 后端 / QA / SRE / 安全 / 信创”切开。
- **可路由**：description 里写清触发词，CodeBuddy/Trae 都能按语义匹配。
- **可维护**：统一结构，替换真实成员时只改姓名/履历，不改职责边界。

---

## 5. 调用方式

### CodeBuddy

- 项目级技能自动从 `.codebuddy/skills` 发现；
- **推荐先调用统一入口**：`使用 lited-team 技能评估 ICE + QUIC 方案`；
- 单个领域问题也可直接点名，例如：`使用 lited-network 技能评审 ICE + QUIC 方案`；
- 触发词见每个 skill 的 `description` 与第 6 节（调用触发条件）。

### Trae

- 项目级技能放在 `.trae/skills/<skill-name>/SKILL.md`；
- Trae 会读取 `SKILL.md` 的 `name` / `description`，按语义匹配自动加载；
- **推荐先调用统一入口**：`用 lited-team 做一次全员评审`；
- 单个领域问题也可显式点名，例如：`用 lited-macos 检查 TCC 权限流程`；
- 全局技能可放到 `~/.trae/skills`（macOS/Linux）或 `%userprofile%/.trae/skills`（Windows）。

**统一入口的价值**：你不需要记住 13 个角色 skill 名称，只要调用 `lited-team`；它会按任务加载对应角色。需要全员意见时，直接说“全员评审”或“全团队看一下”。

---

## 6. 推荐使用顺序

| 任务 | 先用 | 再用 |
|---|---|---|
| 任何轻联任务（不确定找谁） | `lited-team` | 按路由加载对应角色 |
| 全员评审/跨 3+ 领域 | `lited-team`（全员模式） | 产品对齐目标，架构师汇总裁决 |
| 需求/PRD/优先级/验收 | `lited-product` | `lited-architect` 看可行性、`lited-qa` 看验收 |
| MVP 范围/定价/增长/留存 | `lited-product` | `lited-backend`/`lited-sre` 看数据与成本 |
| 技术路线/架构评审 | `lited-architect` | 对应领域工程师 |
| ICE/QUIC/NAT 问题 | `lited-network` | `lited-qa` 做弱网验证 |
| 画质/延迟/编码问题 | `lited-media` | 对应平台工程师 |
| Windows 黑屏/输入/安装 | `lited-windows` | `lited-qa` |
| macOS 权限/公证/Retina | `lited-macos` | `lited-qa` |
| Linux/Wayland/打包 | `lited-linux` | `lited-qa` |
| 设备列表/设置/交互 | `lited-frontend` | `lited-architect` 看边界 |
| 信令/账号/权益/审计 | `lited-backend` | `lited-security` |
| 发布质量/测试 | `lited-qa` | `lited-sre` |
| 部署/监控/成本 | `lited-sre` | `lited-backend` |
| 加密/审计/渗透 | `lited-security` | `lited-architect` |
| 信创/国密/等保 | `lited-xinchuang` | `lited-linux` |

---

## 7. 文件清单

```text
.codebuddy/skills/
├── lited-team/SKILL.md          # 统一入口
├── lited-product/SKILL.md       # 产品负责人
├── lited-architect/SKILL.md
├── lited-network/SKILL.md
├── lited-media/SKILL.md
├── lited-windows/SKILL.md
├── lited-macos/SKILL.md
├── lited-linux/SKILL.md
├── lited-frontend/SKILL.md
├── lited-backend/SKILL.md
├── lited-qa/SKILL.md
├── lited-sre/SKILL.md
├── lited-security/SKILL.md
└── lited-xinchuang/SKILL.md

.trae/skills/
└── （与上表同名目录，内容一致）
```

---

## 8. 配套交付物

| 文档 | 用途 |
|---|---|
| `轻联LiteLink-研发启动包.md` | 产品给研发的开工包：决策、范围、指标、Owner、里程碑、启动清单 |
| `轻联LiteLink-产品需求与页面设计方案.md` | 完整 PRD、功能规则、验收标准、5 个核心页面与响应式 |
| `轻联LiteLink-技术路线与架构设计.md` | D 套技术路线、架构、传输/媒体/安全、spike 与 ADR |
| `轻联LiteLink-macOS与Linux平台可行性论证.md` | 平台能力、支持矩阵、版本边界 |

---

*本文为团队 skill 索引；具体技术结论以《技术路线与架构设计》《macOS 与 Linux 平台可行性论证》为准。*
