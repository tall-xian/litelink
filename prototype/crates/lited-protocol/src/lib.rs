//! # lited-protocol
//!
//! 轻联 LiteLink 协议层：连接码、设备/会话标识、通道定义、画质阶梯、控制消息、
//! 错误码，以及原型阶段"控制端 UI ↔ 被控端模拟器"的会话事件协议。
//!
//! 对应技术文档 §4.3（crate 划分）与 §5.3（通道划分）、§6.3（码率阶梯）。
//! 本 crate 是所有其他 crate 的公共依赖，不反向依赖任何模块。

pub mod error;
pub mod ids;
pub mod message;
pub mod quality;

pub use error::{ErrorCode, LitedError, Result};
pub use ids::{DeviceId, SessionId};
pub use message::{
    AuditEvent, Channel, ClientCommand, DeviceInfo, LinkType, PermissionState, SelectedPath,
    ServerEvent, SessionPhase, StatsSnapshot,
};
pub use quality::{Plan, QualityLadder, QualityMode, QualityProfile};
