//! # lited-core
//!
//! 轻联 LiteLink 会话核心：把协议、安全、传输、媒体串成一次可运行的会话。
//!
//! - [`session::SessionEngine`]：会话状态机、权限矩阵、统计与审计编排。
//! - [`adaptive::AdaptiveController`]：画质自适应（滞回防震荡）。
//! - [`fabric::SessionFabric`]：把采集 → 编码 → 选路 → 自适应串成一次会话，
//!   采集源可注入（合成桌面 / 真实屏幕采集）。
//!
//! 对应技术文档 §5/§6/§8/§10：它消费传输层统计与媒体层帧，产出
//! [`lited_protocol::message::ServerEvent`] 供 UI 展示。

pub mod adaptive;
pub mod fabric;
pub mod session;

pub use adaptive::{
    AdaptiveAction, AdaptiveController, AdaptiveThresholds, EffectiveQuality, NetworkSample,
};
pub use fabric::{synthetic_factory, DemoDevice, SessionFabric, SourceFactory};
pub use session::SessionEngine;

