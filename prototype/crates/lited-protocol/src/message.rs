//! 通道定义、控制消息，以及原型阶段的会话事件协议。
//!
//! [`Channel`] 对齐技术文档 §5.3；[`ServerEvent`] / [`ClientCommand`] 是
//! 本原型中"控制端 UI ↔ 被控端模拟器（sessiond）"的 WebSocket 文本帧协议，
//! 同时充当未来 Tauri IPC 事件的原型。

use serde::{Deserialize, Serialize};

use crate::ids::{DeviceId, SessionId};
use crate::quality::{QualityMode, QualityProfile};

/// 会话内的逻辑通道。技术文档 §5.3 的关键约束：
/// **输入与视频绝不共用一条可靠有序流**，否则一个视频包重传会卡住鼠标。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Channel {
    Control,
    Input,
    Video,
    Audio,
    File,
    Clipboard,
}

impl Channel {
    pub fn reliable(&self) -> bool {
        matches!(self, Channel::Control | Channel::File | Channel::Clipboard)
    }

    pub fn ordered(&self) -> bool {
        self.reliable()
    }

    /// 调度优先级，数字越小越优先。
    pub fn priority(&self) -> u8 {
        match self {
            Channel::Control => 0,
            Channel::Input => 1,
            Channel::Video => 2,
            Channel::Audio => 3,
            Channel::Clipboard => 4,
            Channel::File => 5,
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
            Channel::Control => "控制",
            Channel::Input => "输入",
            Channel::Video => "视频",
            Channel::Audio => "音频",
            Channel::File => "文件",
            Channel::Clipboard => "剪贴板",
        }
    }
}

/// 链路类型：直连或中继（产品文档 §6.1：直连绿 / 中继琥珀）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LinkType {
    Direct,
    Relay,
}

impl LinkType {
    pub fn label(&self) -> &'static str {
        match self {
            LinkType::Direct => "直连",
            LinkType::Relay => "中继",
        }
    }
}

/// 会话连接状态机（产品文档 §6.5「连接状态机」）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SessionPhase {
    /// 空闲
    Idle,
    /// 解析地址
    Resolve,
    /// 等待对方确认
    Confirm,
    /// 加密握手
    Handshake,
    /// 打洞 / 中继
    Punch,
    /// 首帧
    FirstFrame,
    /// 会话中
    Active,
    /// 重连中
    Reconnecting,
    /// 已结束
    Ended,
    /// 失败（附错误码）
    Failed,
}

impl SessionPhase {
    pub fn label(&self) -> &'static str {
        match self {
            SessionPhase::Idle => "空闲",
            SessionPhase::Resolve => "解析地址",
            SessionPhase::Confirm => "等待对方确认",
            SessionPhase::Handshake => "安全握手",
            SessionPhase::Punch => "建立链路",
            SessionPhase::FirstFrame => "等待首帧",
            SessionPhase::Active => "会话中",
            SessionPhase::Reconnecting => "重连中",
            SessionPhase::Ended => "已结束",
            SessionPhase::Failed => "连接失败",
        }
    }

    pub fn is_terminal(&self) -> bool {
        matches!(self, SessionPhase::Ended | SessionPhase::Failed)
    }
}

/// 权限开关的三态（产品文档 §6.7「权限矩阵」：允许/询问/禁止）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PermissionState {
    Allow,
    Ask,
    Deny,
}

impl PermissionState {
    pub fn label(&self) -> &'static str {
        match self {
            PermissionState::Allow => "允许",
            PermissionState::Ask => "询问",
            PermissionState::Deny => "禁止",
        }
    }
}

/// 可授权的会话能力。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PermissionKey {
    Input,
    Clipboard,
    File,
    Audio,
    Record,
    Wake,
}

impl PermissionKey {
    pub const ALL: [PermissionKey; 6] = [
        PermissionKey::Input,
        PermissionKey::Clipboard,
        PermissionKey::File,
        PermissionKey::Audio,
        PermissionKey::Record,
        PermissionKey::Wake,
    ];

    pub fn label(&self) -> &'static str {
        match self {
            PermissionKey::Input => "键鼠控制",
            PermissionKey::Clipboard => "剪贴板",
            PermissionKey::File => "文件传输",
            PermissionKey::Audio => "系统音频",
            PermissionKey::Record => "会话录制",
            PermissionKey::Wake => "远程唤醒",
        }
    }

    /// 默认权限模板：键鼠/剪贴板/文件/录制允许，音频与唤醒默认关闭。
    pub fn default_state(&self) -> PermissionState {
        match self {
            PermissionKey::Input | PermissionKey::Clipboard | PermissionKey::File
            | PermissionKey::Record => PermissionState::Allow,
            PermissionKey::Audio | PermissionKey::Wake => PermissionState::Deny,
        }
    }
}

/// 被控端设备摘要。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeviceInfo {
    pub id: DeviceId,
    pub name: String,
    pub os: String,
    pub version: String,
    pub width: u32,
    pub height: u32,
    pub monitors: u32,
    pub online: bool,
    pub last_seen_ms: Option<u64>,
    pub group: Option<String>,
    pub tags: Vec<String>,
}

/// ICE 选路结果。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SelectedPath {
    pub link: LinkType,
    pub local: String,
    pub remote: String,
    pub rtt_ms: u32,
    /// 为什么走了中继（直连时为 None）。
    pub relay_reason: Option<String>,
}

/// 链路与媒体统计快照（技术文档 §10.1）。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StatsSnapshot {
    pub ts_ms: u64,
    pub link: LinkType,
    pub rtt_ms: u32,
    pub jitter_ms: u32,
    pub loss_pct: f32,
    pub fps: u32,
    pub mbps: f32,
    pub encode_ms: f32,
    pub decode_ms: f32,
    pub dropped_frames: u64,
    pub bytes: u64,
    pub profile: QualityProfile,
}

/// 审计事件（技术文档 §9.4：客户端签名后上报，服务端哈希链追加）。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuditEvent {
    pub ts_ms: u64,
    pub kind: String,
    pub actor: String,
    pub detail: String,
    /// 本条事件的哈希（hex）。
    pub hash: String,
    /// 上一条事件的哈希（hex），构成防篡改链。
    pub prev_hash: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NoticeLevel {
    Info,
    Warn,
    Error,
}

/// 服务端 → 控制端 UI 的事件。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ServerEvent {
    /// 连接建立后首包：设备信息
    Hello {
        session_id: SessionId,
        device: DeviceInfo,
        plan: String,
        server_time_ms: u64,
    },
    /// 状态机推进
    Phase {
        phase: SessionPhase,
        at_ms: u64,
        detail: String,
    },
    /// ICE 候选交换与选路结果
    Candidates {
        local: Vec<String>,
        remote: Vec<String>,
        selected: SelectedPath,
    },
    /// 一帧画面（原型用 base64 JPEG；正式版走原生 D3D11/Metal 表面）
    Frame {
        seq: u64,
        ts_ms: u64,
        width: u32,
        height: u32,
        codec: String,
        data: String,
    },
    /// 统计快照
    Stats(StatsSnapshot),
    /// 画质变更（用户手动或自动降级）
    Quality {
        mode: QualityMode,
        profile: QualityProfile,
        width: u32,
        height: u32,
        fps: u32,
        target_kbps: u32,
        reason: String,
    },
    /// 权限变更
    Permission {
        key: PermissionKey,
        value: PermissionState,
        by_peer: bool,
    },
    /// 审计事件
    Audit(AuditEvent),
    /// 提示条（顶部横幅 / Toast）
    Notice {
        level: NoticeLevel,
        text: String,
    },
    /// 会话结束
    Ended {
        reason: String,
        duration_ms: u64,
        avg_rtt_ms: f32,
        bytes: u64,
        frames: u64,
    },
}

/// 控制端 UI → 服务端的指令。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ClientCommand {
    /// 发起连接（对应产品文档 §6.8 首次连接流程）
    Connect {
        code: String,
        password: String,
    },
    /// 切换画质模式
    SetQuality { mode: QualityMode },
    /// 修改权限（会话内权限面板）
    SetPermission {
        key: PermissionKey,
        value: PermissionState,
    },
    /// 注入网络劣化，用于演示弱网降级与中继回退
    Simulate { kind: SimKind, value: f32 },
    /// 重新协商连接（模拟重连）
    Reconnect,
    /// 主动断开
    Disconnect,
    /// 心跳
    Ping { ts_ms: u64 },
}

/// 可注入的网络劣化类型（用于演示，不参与正式链路）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SimKind {
    /// 丢包率 0.0–1.0
    PacketLoss,
    /// 额外 RTT 毫秒
    Latency,
    /// 强制走中继
    ForceRelay,
    /// 恢复默认
    Reset,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn input_and_video_are_never_reliable_ordered() {
        // 技术文档 §5.3 的硬约束
        assert!(!Channel::Input.reliable() && !Channel::Input.ordered());
        assert!(!Channel::Video.reliable() && !Channel::Video.ordered());
        assert!(Channel::Control.reliable() && Channel::Control.ordered());
        assert!(Channel::File.reliable());
    }

    #[test]
    fn control_has_highest_priority() {
        assert!(Channel::Control.priority() < Channel::Input.priority());
        assert!(Channel::Input.priority() < Channel::Video.priority());
        assert!(Channel::Video.priority() < Channel::File.priority());
    }

    #[test]
    fn default_permissions_match_policy() {
        assert_eq!(PermissionKey::File.default_state(), PermissionState::Allow);
        assert_eq!(PermissionKey::Audio.default_state(), PermissionState::Deny);
        assert_eq!(PermissionKey::Input.default_state(), PermissionState::Allow);
    }

    #[test]
    fn server_event_serializes_with_type_tag() {
        let ev = ServerEvent::Notice {
            level: NoticeLevel::Warn,
            text: "已使用中继 · 延迟可能略高".into(),
        };
        let json = serde_json::to_value(&ev).unwrap();
        assert_eq!(json["type"], "notice");
        assert_eq!(json["level"], "warn");
    }

    #[test]
    fn client_command_parses_connect() {
        let raw = r#"{"type":"connect","code":"123 456 789","password":"8K2F9Q"}"#;
        match serde_json::from_str::<ClientCommand>(raw).unwrap() {
            ClientCommand::Connect { code, password } => {
                assert_eq!(code, "123 456 789");
                assert_eq!(password, "8K2F9Q");
            }
            other => panic!("unexpected: {other:?}"),
        }
    }

    #[test]
    fn phase_terminal_detection() {
        assert!(SessionPhase::Ended.is_terminal());
        assert!(SessionPhase::Failed.is_terminal());
        assert!(!SessionPhase::Active.is_terminal());
    }
}
